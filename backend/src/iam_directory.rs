use std::time::{Duration, Instant};

use openidconnect::reqwest::{Client, Response, StatusCode, Url};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::sync::Mutex;

use crate::identity::Account;

const CLIENT: &str = "shiku-authz-check";
const ATTRIBUTE: &str = "shitpool_admin";
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const MAX_AVATAR_BYTES: usize = 512 * 1024;

pub(crate) struct IamDirectory {
    secret: String,
    token_endpoint: Url,
    authority: Url,
    http: Client,
    cached: Mutex<Option<ServiceToken>>,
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
        }
    }

    pub(crate) async fn admin_allowed(&self, account: &Account) -> Result<bool, ()> {
        let response: Decision = json(
            self.query("check-subject-attribute", account, Some(ATTRIBUTE))
                .await?,
        )
        .await?;
        Ok(response.allowed)
    }

    pub(crate) async fn avatar(&self, account: &Account) -> Result<Option<Vec<u8>>, ()> {
        let response = self.query("subject-avatar", account, None).await?;
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        let png = read_body(response, MAX_AVATAR_BYTES).await?;
        if !png.starts_with(PNG_SIGNATURE) {
            return Err(());
        }
        Ok(Some(png))
    }

    async fn query(
        &self,
        endpoint: &str,
        account: &Account,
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
            subject: Subject {
                issuer: &account.issuer,
                subject: &account.subject,
            },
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
