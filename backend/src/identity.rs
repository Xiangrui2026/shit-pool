use std::time::Duration;

use openidconnect::{
    AuthorizationCode, ClientId, ClientSecret, CsrfToken, IssuerUrl, Nonce, PkceCodeChallenge,
    PkceCodeVerifier, RedirectUrl, Scope, TokenResponse,
    core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata},
    reqwest::{self, Url},
};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::{config::optional_var, iam_directory::IamDirectory};

pub(crate) struct Provider {
    issuer: IssuerUrl,
    client_id: ClientId,
    client_secret: ClientSecret,
    callback: RedirectUrl,
    http: reqwest::Client,
    pub origin: String,
    pub secure: bool,
    pub directory: Option<IamDirectory>,
}

#[derive(sqlx::FromRow)]
pub(crate) struct LoginAttempt {
    pub state: String,
    pub return_to: String,
    nonce: String,
    verifier: String,
}

#[derive(Clone, sqlx::FromRow)]
pub(crate) struct Account {
    pub issuer: String,
    pub subject: String,
    pub username: Option<String>,
}

impl Provider {
    pub(crate) fn accepts(&self, account: &Account) -> bool {
        account.issuer == self.issuer.as_str()
    }

    pub(crate) fn account_portal_url(&self) -> Url {
        self.issuer.url().join("/").expect("validated issuer URL")
    }

    pub(crate) fn from_env() -> Result<Option<Self>, Box<dyn std::error::Error>> {
        let issuer = optional_var("SHIT_POOL_OIDC_ISSUER")?;
        let origin = optional_var("SHIT_POOL_WEB_ORIGIN")?;
        let id = optional_var("SHIT_POOL_OIDC_CLIENT_ID")?;
        let secret = optional_var("SHIT_POOL_OIDC_CLIENT_SECRET")?;
        match (issuer, origin, id, secret) {
            (None, None, None, None) => Ok(None),
            (Some(issuer), Some(origin), Some(id), Some(secret)) => {
                let mut provider = Self::new(issuer, origin, id, secret)?;
                if let Some(secret) = optional_var("SHIT_POOL_IAM_AUTHZ_CLIENT_SECRET")? {
                    provider.directory = Some(IamDirectory::new(
                        provider.issuer.url(),
                        secret,
                        provider.http.clone(),
                    ));
                }
                Ok(Some(provider))
            }
            _ => Err("Set all four SHIT_POOL OIDC settings together".into()),
        }
    }

    pub(crate) fn new(
        issuer: String,
        origin: String,
        id: String,
        secret: String,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let issuer_url = Url::parse(&issuer)?;
        let site = Url::parse(&origin)?;
        let origin = site.origin().ascii_serialization();
        if site.as_str() != format!("{origin}/")
            || !trusted_transport(&site)
            || !trusted_transport(&issuer_url)
            || issuer_url.query().is_some()
            || issuer_url.fragment().is_some()
        {
            return Err("Configure HTTPS OIDC URLs and a bare web origin".into());
        }
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(8))
            .build()?;
        Ok(Self {
            issuer: IssuerUrl::new(issuer)?,
            client_id: ClientId::new(id),
            client_secret: ClientSecret::new(secret),
            callback: RedirectUrl::new(format!("{origin}/api/compose-auth/callback"))?,
            http,
            origin,
            secure: site.scheme() == "https",
            directory: None,
        })
    }

    async fn metadata(&self) -> Result<CoreProviderMetadata, ()> {
        let metadata = CoreProviderMetadata::discover_async(self.issuer.clone(), &self.http)
            .await
            .map_err(|_| ())?;
        let issuer = self.issuer.url().origin();
        let matches_issuer = |url: &Url| trusted_transport(url) && url.origin() == issuer;
        if !matches_issuer(metadata.authorization_endpoint().url())
            || !metadata
                .token_endpoint()
                .is_some_and(|url| matches_issuer(url.url()))
        {
            return Err(());
        }
        Ok(metadata)
    }

    pub(crate) async fn begin(
        &self,
        return_to: String,
        register: bool,
    ) -> Result<(Url, LoginAttempt), ()> {
        let client = CoreClient::from_provider_metadata(
            self.metadata().await?,
            self.client_id.clone(),
            Some(self.client_secret.clone()),
        )
        .set_redirect_uri(self.callback.clone());
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let request = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .set_pkce_challenge(challenge)
            .add_scope(Scope::new("profile".to_owned()));
        let request = if register {
            request.add_extra_param("prompt", "create")
        } else {
            request
        };
        let (url, state, nonce) = request.url();
        Ok((
            url,
            LoginAttempt {
                state: state.secret().clone(),
                return_to,
                nonce: nonce.secret().clone(),
                verifier: verifier.secret().clone(),
            },
        ))
    }

    pub(crate) async fn verify(&self, code: String, attempt: LoginAttempt) -> Result<Account, ()> {
        let client = CoreClient::from_provider_metadata(
            self.metadata().await?,
            self.client_id.clone(),
            Some(self.client_secret.clone()),
        )
        .set_redirect_uri(self.callback.clone());
        let response = client
            .exchange_code(AuthorizationCode::new(code))
            .map_err(|_| ())?
            .set_pkce_verifier(PkceCodeVerifier::new(attempt.verifier))
            .request_async(&self.http)
            .await
            .map_err(|_| ())?;
        let nonce = Nonce::new(attempt.nonce);
        let claims = response
            .id_token()
            .ok_or(())?
            .claims(&client.id_token_verifier(), &nonce)
            .map_err(|_| ())?;
        let subject = claims.subject().as_str();
        if subject.is_empty()
            || subject.len() > 255
            || claims
                .authorized_party()
                .is_some_and(|party| party != &self.client_id)
        {
            return Err(());
        }
        Ok(Account {
            issuer: self.issuer.as_str().to_owned(),
            subject: subject.to_owned(),
            username: claims
                .preferred_username()
                .map(|name| name.as_str().trim())
                .filter(|name| {
                    !name.is_empty() && name.len() <= 255 && !name.chars().any(char::is_control)
                })
                .map(str::to_owned),
        })
    }
}

fn trusted_transport(url: &Url) -> bool {
    url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && (url.scheme() == "https"
            || url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
}

pub(crate) fn random_token() -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(crate) fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

pub(crate) async fn save_attempt(
    pool: &PgPool,
    browser: &str,
    attempt: LoginAttempt,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM compose_login_attempts WHERE expires_at <= now()")
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO compose_login_attempts (browser_hash, state, nonce, verifier, return_to, expires_at)
         VALUES ($1, $2, $3, $4, $5, now() + interval '5 minutes')",
    )
    .bind(digest(browser).as_slice())
    .bind(attempt.state)
    .bind(attempt.nonce)
    .bind(attempt.verifier)
    .bind(attempt.return_to)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn consume_attempt(
    pool: &PgPool,
    browser: &str,
    state: &str,
) -> Result<Option<LoginAttempt>, sqlx::Error> {
    sqlx::query_as(
        "DELETE FROM compose_login_attempts
         WHERE browser_hash = $1 AND state = $2 AND expires_at > now()
         RETURNING state, nonce, verifier, return_to",
    )
    .bind(digest(browser).as_slice())
    .bind(state)
    .fetch_optional(pool)
    .await
}

pub(crate) async fn save_session(
    pool: &PgPool,
    token: &str,
    account: &Account,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM compose_sessions WHERE expires_at <= now()")
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO compose_sessions (token_hash, issuer, subject, username, expires_at)
         VALUES ($1, $2, $3, $4, now() + interval '2 hours')",
    )
    .bind(digest(token).as_slice())
    .bind(&account.issuer)
    .bind(&account.subject)
    .bind(&account.username)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn session(pool: &PgPool, token: &str) -> Result<Option<Account>, sqlx::Error> {
    sqlx::query_as(
        "SELECT issuer, subject, username FROM compose_sessions WHERE token_hash = $1 AND expires_at > now()",
    )
    .bind(digest(token).as_slice())
    .fetch_optional(pool)
    .await
}

pub(crate) async fn forget_session(pool: &PgPool, token: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM compose_sessions WHERE token_hash = $1")
        .bind(digest(token).as_slice())
        .execute(pool)
        .await?;
    Ok(())
}
