//! Credit balance, platform status and blocked words.

use serde::Deserialize;

/// The account's credits, from [`Client::balance`](crate::Client::balance).
///
/// One credit is one SMS segment. Decide on [`available`](Balance::available):
/// `balance` still includes credits held by sends in progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Balance {
    /// Total credits.
    pub balance: i64,
    /// Credits held by sends still in progress.
    pub reserved: i64,
    /// Credits usable now: `balance - reserved`.
    pub available: i64,
}

string_enum! {
    /// Whether the platform is open.
    PlatformState {
        /// Open.
        Operational = "operational",
        /// Closed for maintenance.
        Maintenance = "maintenance",
    }
}

/// Platform status, from [`Client::status`](crate::Client::status).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PlatformStatus {
    /// Open or closed for maintenance.
    pub status: PlatformState,
    /// Whether SMS can be sent now.
    pub can_send: bool,
    /// Whether an OTP can be sent now.
    pub can_send_otp: bool,
    /// Whether an OTP can be verified. Stays `true` during maintenance.
    pub can_verify_otp: bool,
    /// The SMSMAX team's note while closed.
    pub message: Option<String>,
    /// When it closed (ISO 8601, UTC). `None` while open.
    pub since: Option<String>,
    /// When this answer was made (ISO 8601, UTC).
    pub checked_at: String,
}

/// Words a message may not contain, from
/// [`Client::blocked_words`](crate::Client::blocked_words).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct BlockedWords {
    /// Every blocked word, in alphabetical order.
    pub words: Vec<String>,
    /// How many words there are.
    pub total: u64,
}
