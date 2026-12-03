use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::body::Bytes;
use openidconnect::reqwest::{Client, Response, StatusCode, Url};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::sync::{Mutex, OnceCell};

use crate::identity::Account;

const CLIENT: &str = "shiku-authz-check";
const ATTRIBUTE: &str = "shitpool_admin";
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const MAX_AVATAR_BYTES: usize = 512 * 1024;
const FORUM_AVATAR_TTL: Duration = Duration::from_secs(120);
const FORUM_AVATAR_LIMIT: usize = 24;

pub(crate) struct IamDirectory {
    secret: String,
    token_endpoint: Url,
    authority: Url,
    http: Client,
    cached: Mutex<Option<ServiceToken>>,
    forum_avatars: Mutex<HashMap<(String, String), CachedAvatar>>,
}

struct CachedAvatar {
    created: Instant,
    image: Arc<OnceCell<Option<Bytes>>>,
}

struct ServiceToken {
    value: String,
    renew_at: Instant,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

#[derive(Deserialize)]
struct Decision {
    allowed: bool,
}

#[derive(Serialize)]
struct Subject<'a> {
    issuer: &'a str,
    subject: &'a str,
}

impl IamDirectory {
    pub(crate) fn new(issuer: &Url, secret: String, http: Client) -> Self {
        let mut token_endpoint = issuer.clone();
        token_endpoint
            .path_segments_mut()
            .expect("validated OIDC issuer")
            .pop_if_empty()
            .extend(["protocol", "openid-connect", "token"]);
        Self {
            secret,
            token_endpoint,
            authority: issuer
                .join("/v1/authorization/")
                .expect("validated OIDC issuer"),
            http,
            cached: Mutex::new(None),
            forum_avatars: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) async fn admin_allowed(&self, account: &Account) -> Result<bool, ()> {
        let response: Decision = json(
            self.query(
                "check-subject-attribute",
                &account.issuer,
                &account.subject,
                Some(ATTRIBUTE),
            )
            .await?,
        )
        .await?;
        Ok(response.allowed)
    }

    pub(crate) async fn avatar(&self, issuer: &str, subject: &str) -> Result<Option<Bytes>, ()> {
        let response = self.query("subject-avatar", issuer, subject, None).await?;
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        let png = read_body(response, MAX_AVATAR_BYTES).await?;
        if !png.starts_with(PNG_SIGNATURE) {
            return Err(());
        }
        Ok(Some(Bytes::from(png)))
    }

    pub(crate) async fn forum_avatar(
        &self,
        issuer: &str,
        subject: &str,
    ) -> Result<Option<Bytes>, ()> {
        let key = (issuer.to_owned(), subject.to_owned());
        let image = {
            let mut cache = self.forum_avatars.lock().await;
            cache.retain(|_, entry| entry.created.elapsed() < FORUM_AVATAR_TTL);
            if let Some(entry) = cache.get(&key) {
                Arc::clone(&entry.image)
            } else {
                if cache.len() >= FORUM_AVATAR_LIMIT
                    && let Some(oldest) = cache
                        .iter()
                        .min_by_key(|(_, entry)| entry.created)
                        .map(|(key, _)| key.clone())
                {
                    cache.remove(&oldest);
                }
                let image = Arc::new(OnceCell::new());
                cache.insert(
                    key,
                    CachedAvatar {
                        created: Instant::now(),
                        image: Arc::clone(&image),
                    },
                );
                image
            }
        };
        Ok(image
            .get_or_try_init(|| self.avatar(issuer, subject))
            .await?
            .clone())
    }

    async fn query(
        &self,
        endpoint: &str,
        issuer: &str,
        subject: &str,
        key: Option<&str>,
    ) -> Result<Response, ()> {
        #[derive(Serialize)]
        struct Body<'a> {
            subject: Subject<'a>,
            #[serde(skip_serializing_if = "Option::is_none")]
            key: Option<&'a str>,
        }
        let token = self.token().await?;
        let body = serde_json::to_vec(&Body {
            subject: Subject { issuer, subject },
            key,
        })
        .map_err(|_| ())?;
        let response = self
            .http
            .post(self.authority.join(endpoint).map_err(|_| ())?)
            .bearer_auth(token)
            .header("Content-Type", "application/json")
            .body(body)
            .send()
            .await
            .map_err(|_| ())?;
        if !response.status().is_success() {
            return Err(());
        }
        Ok(response)
    }

    async fn token(&self) -> Result<String, ()> {
        let mut cached = self.cached.lock().await;
        if let Some(token) = cached.as_ref()
            && token.renew_at > Instant::now()
        {
            return Ok(token.value.clone());
        }
        let response = self
            .http
            .post(self.token_endpoint.clone())
            .basic_auth(CLIENT, Some(&self.secret))
            .form(&[
                ("grant_type", "client_credentials"),
                ("scope", "authz.check authz.avatar.read"),
            ])
            .send()
            .await
            .map_err(|_| ())?
            .error_for_status()
            .map_err(|_| ())?;
        let response: TokenResponse = json(response).await?;
        if response.access_token.is_empty() || response.expires_in == 0 {
            return Err(());
        }
        *cached = Some(ServiceToken {
            value: response.access_token.clone(),
            renew_at: Instant::now()
                + Duration::from_secs(response.expires_in.min(300).saturating_sub(15)),
        });
        Ok(response.access_token)
    }
}

async fn read_body(mut response: Response, limit: usize) -> Result<Vec<u8>, ()> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if body.len() + chunk.len() > limit {
            return Err(());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn json<T: DeserializeOwned>(response: Response) -> Result<T, ()> {
    serde_json::from_slice(&read_body(response, 64 * 1024).await?).map_err(|_| ())
}
