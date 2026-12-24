//! HTTP client and configuration.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderValue};
use reqwest::{Method, RequestBuilder};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::account::{Balance, BlockedWords, PlatformStatus};
use crate::error::{ApiError, Error, Result};
use crate::messages::MessagesApi;
use crate::otp::OtpApi;

/// Production base URL, including the API version.
pub const DEFAULT_BASE_URL: &str = "https://smsmax.io/v1";

/// Environment variable [`Client::from_env`] reads the API key from.
pub const API_KEY_ENV: &str = "SMSMAX_API_KEY";

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Async client for the SMSMAX API v1.
///
/// Cheap to clone; clones share the connection pool. The API key is never
/// printed by `Debug` and this crate never logs.
///
/// Use it from a server only: anyone holding the key can spend your credits.
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

struct Inner {
    http: reqwest::Client,
    base_url: String,
    auth: HeaderValue,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.inner.base_url)
            .field("api_key", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// The `{"data": …}` envelope around a single result.
#[derive(Deserialize)]
struct Envelope<T> {
    data: T,
}

impl Client {
    /// Creates a client with default settings.
    pub fn new(api_key: impl Into<String>) -> Result<Self> {
        Self::builder(api_key).build()
    }

    /// Creates a client with the key in the `SMSMAX_API_KEY` environment variable.
    pub fn from_env() -> Result<Self> {
        let key = std::env::var(API_KEY_ENV)
            .map_err(|_| Error::Config(format!("{API_KEY_ENV} is not set")))?;
        Self::new(key)
    }

    /// Starts building a client.
    pub fn builder(api_key: impl Into<String>) -> ClientBuilder {
        ClientBuilder {
            api_key: api_key.into(),
            base_url: DEFAULT_BASE_URL.to_owned(),
            timeout: DEFAULT_TIMEOUT,
            http: None,
        }
    }

    /// SMS endpoints (`/v1/messages`).
    pub fn messages(&self) -> MessagesApi<'_> {
        MessagesApi::new(self)
    }

    /// One-time code endpoints (`/v1/otp`).
    pub fn otp(&self) -> OtpApi<'_> {
        OtpApi::new(self)
    }

    /// The account's credits. `GET /v1/balance`, scope `reports.read`.
    ///
    /// Changes nothing, so it is a good way to check that a key works.
    pub async fn balance(&self) -> Result<Balance> {
        self.data(self.request(Method::GET, "/balance")).await
    }

    /// Whether the platform is open or closed for maintenance.
    /// `GET /v1/status`, scope `reports.read`. Once a minute is plenty.
    pub async fn status(&self) -> Result<PlatformStatus> {
        self.data(self.request(Method::GET, "/status")).await
    }

    /// Every word an SMS or OTP message may not contain right now, to warn your
    /// users before sending. `GET /v1/blocked-words`, scope `reports.read`.
    ///
    /// The list changes: fetch it about once an hour and keep a copy. A word
    /// counts even inside a longer one, and SMSMAX also catches words that are
    /// spaced out or written with look-alike letters, so a plain comparison can
    /// miss some. Always handle
    /// [`ErrorCode::ContentBlocked`](crate::ErrorCode::ContentBlocked) too.
    pub async fn blocked_words(&self) -> Result<BlockedWords> {
        self.data(self.request(Method::GET, "/blocked-words")).await
    }

    /// Base URL requests are sent to, without a trailing slash.
    pub fn base_url(&self) -> &str {
        &self.inner.base_url
    }

    /// Starts a request to `path`, relative to the base URL.
    pub(crate) fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.inner
            .http
            .request(method, format!("{}{path}", self.inner.base_url))
            .header(AUTHORIZATION, self.inner.auth.clone())
            .header(ACCEPT, HeaderValue::from_static("application/json"))
    }

    /// Runs a request and returns what is inside `data`.
    pub(crate) async fn data<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T> {
        Ok(self.execute::<Envelope<T>>(request).await?.data)
    }

    /// Runs a request and returns the whole body.
    pub(crate) async fn execute<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T> {
        let response = request.send().await?;
        let status = response.status();
        let headers = response.headers().clone();
        let body = response.bytes().await?;
        if status.is_success() {
            serde_json::from_slice(&body).map_err(|source| Error::Decode {
                status: status.as_u16(),
                source,
            })
        } else {
            Err(Error::Api(Box::new(ApiError::from_response(
                status.as_u16(),
                &headers,
                &body,
            ))))
        }
    }
}

/// Builder for [`Client`].
pub struct ClientBuilder {
    api_key: String,
    base_url: String,
    timeout: Duration,
    http: Option<reqwest::Client>,
}

impl fmt::Debug for ClientBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientBuilder")
            .field("api_key", &"<redacted>")
            .field("base_url", &self.base_url)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl ClientBuilder {
    /// Overrides the base URL (default [`DEFAULT_BASE_URL`]), for a proxy or
    /// tests. Include the version path if the target needs one.
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = url.into();
        self
    }

    /// Timeout per request (default 30 s). Ignored when
    /// [`http_client`](Self::http_client) is set.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Uses your own `reqwest::Client` (proxy, custom TLS, shared pool, ...).
    ///
    /// Set a timeout on it, and turn redirects off: following one can turn a
    /// `POST` into a `GET`.
    pub fn http_client(mut self, client: reqwest::Client) -> Self {
        self.http = Some(client);
        self
    }

    /// Checks the configuration and builds the client.
    pub fn build(self) -> Result<Client> {
        let key = self.api_key.trim();
        if key.is_empty() {
            return Err(Error::Config("API key is empty".into()));
        }
        let mut auth = HeaderValue::from_str(&format!("Bearer {key}"))
            .map_err(|_| Error::Config("API key contains invalid characters".into()))?;
        auth.set_sensitive(true);

        let base_url = self.base_url.trim().trim_end_matches('/').to_owned();
        if !(base_url.starts_with("https://") || base_url.starts_with("http://")) {
            return Err(Error::Config(
                "base URL must start with https:// or http://".into(),
            ));
        }

        let http = match self.http {
            Some(client) => client,
            None => reqwest::Client::builder()
                .timeout(self.timeout)
                .redirect(reqwest::redirect::Policy::none())
                .user_agent(concat!("smsmax-rust/", env!("CARGO_PKG_VERSION")))
                .build()?,
        };

        Ok(Client {
            inner: Arc::new(Inner {
                http,
                base_url,
                auth,
            }),
        })
    }
}
