//! Error types.

use std::fmt;
use std::time::Duration;

use reqwest::header::HeaderMap;
use serde::Deserialize;
use serde_json::Value;

/// Result alias used throughout the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong when talking to SMSMAX.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The client was configured incorrectly (missing API key, bad base URL, ...).
    #[error("invalid client configuration: {0}")]
    Config(String),

    /// A field breaks a documented limit. Nothing was sent.
    #[error("invalid field `{field}`: {reason}")]
    Validation {
        /// The offending field, as the API names it.
        field: String,
        /// Human-readable reason.
        reason: String,
    },

    /// SMSMAX answered with a non-2xx status.
    #[error("{0}")]
    Api(Box<ApiError>),

    /// The HTTP exchange did not complete (DNS, TLS, timeout, ...). The URL is
    /// removed, because it can hold a phone number.
    #[error("HTTP transport error: {0}")]
    Http(#[source] reqwest::Error),

    /// SMSMAX answered 2xx but the body did not have the documented shape.
    #[error("could not decode SMSMAX response (HTTP {status}): {source}")]
    Decode {
        /// HTTP status of the response.
        status: u16,
        /// Underlying JSON error.
        source: serde_json::Error,
    },
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Error::Http(e.without_url())
    }
}

impl Error {
    pub(crate) fn validation(field: impl Into<String>, reason: impl Into<String>) -> Self {
        Error::Validation {
            field: field.into(),
            reason: reason.into(),
        }
    }

    /// The API error, if this is [`Error::Api`].
    pub fn as_api(&self) -> Option<&ApiError> {
        match self {
            Error::Api(e) => Some(e),
            _ => None,
        }
    }

    /// The API's error code, if it answered with one.
    pub fn code(&self) -> Option<&ErrorCode> {
        self.as_api().and_then(|e| e.code.as_ref())
    }

    /// How long to wait before trying again, from the `retry-after` header.
    pub fn retry_after(&self) -> Option<Duration> {
        self.as_api().and_then(|e| e.retry_after)
    }

    /// Whether the same call may succeed later: a transport failure, 429, or a
    /// 5xx answer. Wait for [`retry_after`](Error::retry_after) when it is set,
    /// otherwise back off.
    ///
    /// What a retry does depends on the call:
    ///
    /// * reads: always safe;
    /// * [`MessagesApi::send`](crate::messages::MessagesApi::send): safe **only
    ///   with the same idempotency key and the same request**;
    /// * [`OtpApi::send`](crate::otp::OtpApi::send): sends a **new** code, and
    ///   the earlier one may still arrive;
    /// * [`OtpApi::verify`](crate::otp::OtpApi::verify): may use another of the
    ///   five attempts.
    pub fn is_retryable(&self) -> bool {
        match self {
            Error::Http(e) => !e.is_builder(),
            Error::Api(e) => e.is_retryable(),
            _ => false,
        }
    }

    /// Whether SMSMAX may have acted on the request even though the call
    /// failed: a timeout or dropped connection, an unreadable answer, or a 5xx
    /// that does not say otherwise.
    ///
    /// `false` means nothing was sent or charged by this call. When it is
    /// `true` after sending SMS, repeat the exact request with the same
    /// idempotency key to get the original answer.
    pub fn is_outcome_unknown(&self) -> bool {
        match self {
            Error::Http(e) => !(e.is_builder() || e.is_connect()),
            Error::Decode { .. } => true,
            Error::Api(e) => {
                (e.status == 408 || e.status >= 500)
                    && !matches!(
                        e.code,
                        Some(ErrorCode::OtpSendFailed | ErrorCode::Maintenance)
                    )
            }
            Error::Config(_) | Error::Validation { .. } => false,
        }
    }
}

string_enum! {
    /// The stable error code in `error.code`. Branch on this, never on the message.
    ErrorCode {
        /// 400: the request could not be read.
        BadRequest = "BAD_REQUEST",
        /// 401: no key, or the key is wrong, revoked or expired.
        Unauthenticated = "UNAUTHENTICATED",
        /// 402: not enough available credits.
        InsufficientCredits = "INSUFFICIENT_CREDITS",
        /// 403: the key lacks the scope, or OTP is off (or OTP-only) for the account.
        Forbidden = "FORBIDDEN",
        /// 403: the account is not verified yet, or is suspended.
        TenantInactive = "TENANT_INACTIVE",
        /// 404: no such item on the account.
        NotFound = "NOT_FOUND",
        /// 409: cannot send now; see [`ApiError::conflict_reason`].
        Conflict = "CONFLICT",
        /// 409: the idempotency key was already used with a different body.
        IdempotencyKeyReused = "IDEMPOTENCY_KEY_REUSED",
        /// 422: invalid input; see [`ApiError::field_errors`].
        ValidationFailed = "VALIDATION_FAILED",
        /// 422: the message has refused words; see [`ApiError::blocked_words`].
        ContentBlocked = "CONTENT_BLOCKED",
        /// 422: the shared demo sender may not carry links; see [`ApiError::blocked_links`].
        DemoSenderLink = "DEMO_SENDER_LINK",
        /// 429: too many requests, or more than 5 OTPs to one number in 10 minutes.
        RateLimited = "RATE_LIMITED",
        /// 500: something went wrong at SMSMAX.
        Internal = "INTERNAL",
        /// 502: the OTP could not be sent; nothing was charged.
        OtpSendFailed = "OTP_SEND_FAILED",
        /// 503: closed for maintenance; nothing was sent or charged.
        Maintenance = "MAINTENANCE",
        /// 504: no answer in time. The code may still arrive (send), or could
        /// not be checked yet (verify, not counted as a wrong attempt).
        OtpOutcomeUnknown = "OTP_OUTCOME_UNKNOWN",
    }
}

/// One entry of `error.details` on [`ErrorCode::ValidationFailed`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct FieldError {
    /// Path of the offending field, e.g. `to`.
    #[serde(default)]
    pub path: String,
    /// Description of the problem.
    #[serde(default)]
    pub message: String,
}

/// Request quota per minute, from the `x-ratelimit-*` headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct RateLimit {
    /// The quota per minute.
    pub limit: u32,
    /// What is left this minute.
    pub remaining: u32,
    /// Time until the quota resets.
    pub reset: Duration,
}

/// A non-2xx answer from SMSMAX.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ApiError {
    /// HTTP status code.
    pub status: u16,
    /// Stable error code. `None` when the answer was not the API's error
    /// format, for example a proxy's HTML page.
    pub code: Option<ErrorCode>,
    /// Message for people; may change. The (shortened) body when `code` is `None`.
    pub message: String,
    /// Extra context; its shape depends on the code. See the accessors.
    pub details: Option<Value>,
    /// Parsed `retry-after` header.
    pub retry_after: Option<Duration>,
    /// Parsed `x-ratelimit-*` headers.
    pub rate_limit: Option<RateLimit>,
}

impl ApiError {
    /// See [`Error::is_retryable`].
    pub fn is_retryable(&self) -> bool {
        matches!(self.status, 429 | 500 | 502 | 503 | 504)
    }

    /// The invalid fields on [`ErrorCode::ValidationFailed`]; otherwise empty.
    pub fn field_errors(&self) -> Vec<FieldError> {
        match &self.details {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(|v| FieldError::deserialize(v).ok())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The refused words on [`ErrorCode::ContentBlocked`]; otherwise empty.
    pub fn blocked_words(&self) -> Vec<&str> {
        self.detail_strings("words")
    }

    /// The refused links on [`ErrorCode::DemoSenderLink`]; otherwise empty.
    pub fn blocked_links(&self) -> Vec<&str> {
        self.detail_strings("links")
    }

    /// `error.details.reason` on [`ErrorCode::Conflict`].
    pub fn conflict_reason(&self) -> Option<&str> {
        self.details.as_ref()?.get("reason")?.as_str()
    }

    fn detail_strings(&self, key: &str) -> Vec<&str> {
        self.details
            .as_ref()
            .and_then(|d| d.get(key))
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default()
    }

    pub(crate) fn from_response(status: u16, headers: &HeaderMap, body: &[u8]) -> Self {
        #[derive(Deserialize)]
        struct Envelope {
            error: Inner,
        }
        #[derive(Deserialize)]
        struct Inner {
            code: ErrorCode,
            #[serde(default)]
            message: String,
            details: Option<Value>,
        }

        let number =
            |name: &str| -> Option<u32> { headers.get(name)?.to_str().ok()?.trim().parse().ok() };
        let seconds = |name: &str| number(name).map(|s| Duration::from_secs(s.into()));
        let rate_limit = match (
            number("x-ratelimit-limit"),
            number("x-ratelimit-remaining"),
            seconds("x-ratelimit-reset"),
        ) {
            (Some(limit), Some(remaining), Some(reset)) => Some(RateLimit {
                limit,
                remaining,
                reset,
            }),
            _ => None,
        };

        let (code, message, details) = match serde_json::from_slice::<Envelope>(body) {
            Ok(Envelope { error: e }) => (Some(e.code), e.message, e.details),
            Err(_) => (None, shorten(&String::from_utf8_lossy(body)), None),
        };
        ApiError {
            status,
            code,
            message,
            details,
            retry_after: seconds("retry-after"),
            rate_limit,
        }
    }
}

/// Keeps the start of a body that is not the API's error format.
fn shorten(body: &str) -> String {
    const MAX_CHARS: usize = 500;
    let body = body.trim();
    match body.char_indices().nth(MAX_CHARS) {
        Some((end, _)) => format!("{}…", &body[..end]),
        None => body.to_owned(),
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SMSMAX API error (HTTP {}", self.status)?;
        if let Some(code) = &self.code {
            write!(f, ", {code}")?;
        }
        write!(f, "): {}", self.message)?;
        for e in self.field_errors() {
            write!(f, " [{}: {}]", e.path, e.message)?;
        }
        Ok(())
    }
}

impl std::error::Error for ApiError {}
