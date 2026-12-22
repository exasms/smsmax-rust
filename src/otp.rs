//! One-time codes (`/v1/otp`).
//!
//! SMSMAX makes and checks the code. Keep only the [`Otp::id`] that
//! [`OtpApi::send`] returns, then pass it with what the user typed to
//! [`OtpApi::verify`]. OTP works once an SMSMAX admin has switched it on for
//! the account.

use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::client::Client;
use crate::error::{Error, Result};
use crate::page::Page;
use crate::validate;

/// Longest template, in characters.
pub const MAX_TEMPLATE_LEN: usize = 300;
/// Longest code [`OtpApi::verify`] accepts, in characters.
pub const MAX_PIN_LEN: usize = 12;

/// One-time code endpoints. Get one from [`Client::otp`].
#[derive(Debug, Clone, Copy)]
pub struct OtpApi<'a> {
    client: &'a Client,
}

impl<'a> OtpApi<'a> {
    pub(crate) fn new(client: &'a Client) -> Self {
        Self { client }
    }

    /// Makes a one-time code and sends it. **Sends a real SMS and spends
    /// credits.** `POST /v1/otp/send`, scope `otp.send`, 60 per minute, and at
    /// most 5 codes to one number every 10 minutes.
    ///
    /// There is no idempotency key here: calling again sends another code. After
    /// an [`Error::is_outcome_unknown`] failure the first code may still arrive,
    /// but without its id it cannot be verified.
    pub async fn send(&self, otp: &SendOtp) -> Result<Otp> {
        otp.validate()?;
        self.client
            .data(self.client.request(Method::POST, "/otp/send").json(otp))
            .await
    }

    /// Checks the code the user typed. **Uses one of the code's five attempts.**
    /// `POST /v1/otp/verify`, scope `otp.send`, 120 per minute.
    ///
    /// A wrong or expired code is not an `Err`: read [`Verification::verified`].
    /// Input that cannot be a code (not 1 to 12 letters or digits) returns
    /// [`Error::Validation`] without using an attempt.
    pub async fn verify(&self, id: &str, pin: &str) -> Result<Verification> {
        #[derive(Serialize)]
        struct Body<'b> {
            id: &'b str,
            pin: &'b str,
        }

        validate::required("id", id)?;
        if pin.is_empty()
            || pin.len() > MAX_PIN_LEN
            || !pin.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(Error::validation(
                "pin",
                format!("must be 1 to {MAX_PIN_LEN} letters or digits"),
            ));
        }
        let request = self
            .client
            .request(Method::POST, "/otp/verify")
            .json(&Body { id, pin });
        self.client.data(request).await
    }

    /// One OTP's status and details. `GET /v1/otp/{id}`, scope `otp.read`.
    pub async fn get(&self, id: &str) -> Result<Otp> {
        validate::path_id("id", id)?;
        self.client
            .data(self.client.request(Method::GET, &format!("/otp/{id}")))
            .await
    }

    /// OTPs that were sent, newest first, one page at a time.
    /// `GET /v1/otp`, scope `otp.read`.
    pub async fn list(&self, query: &OtpQuery) -> Result<Page<Otp>> {
        validate::range("limit", query.limit, 1..=100)?;
        let request = self.client.request(Method::GET, "/otp").query(query);
        self.client.execute(request).await
    }
}

/// An OTP to send with [`OtpApi::send`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendOtp {
    destination: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    template: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    code_length: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ref_length: Option<u32>,
}

impl SendOtp {
    /// An OTP to a Thai mobile number, in any form the API accepts, with
    /// SMSMAX's default template and lengths.
    pub fn new(destination: impl Into<String>) -> Self {
        Self {
            destination: destination.into(),
            template: None,
            code_length: None,
            ref_length: None,
        }
    }

    /// The message: up to 300 characters, with `{code}` for the code and,
    /// optionally, `{ref}` for the reference.
    pub fn template(mut self, template: impl Into<String>) -> Self {
        self.template = Some(template.into());
        self
    }

    /// Digits in the code, 4 to 8 (the API's default is 6).
    pub fn code_length(mut self, length: u32) -> Self {
        self.code_length = Some(length);
        self
    }

    /// Characters in the reference, 4 to 8 (the API's default is 6).
    pub fn ref_length(mut self, length: u32) -> Self {
        self.ref_length = Some(length);
        self
    }

    /// Checks the documented limits. [`OtpApi::send`] calls this.
    pub fn validate(&self) -> Result<()> {
        validate::required("destination", &self.destination)?;
        if let Some(template) = &self.template {
            validate::max_len("template", template, MAX_TEMPLATE_LEN)?;
            if !template.contains("{code}") {
                return Err(Error::validation("template", "must contain {code}"));
            }
        }
        validate::range("codeLength", self.code_length, 4..=8)?;
        validate::range("refLength", self.ref_length, 4..=8)
    }
}

string_enum! {
    /// Status of an OTP.
    OtpStatus {
        /// Being sent.
        Pending = "PENDING",
        /// Sent; waiting for the user to enter it.
        Sent = "SENT",
        /// Could not be sent; not charged.
        Failed = "FAILED",
        /// No answer in time; the code may still have arrived.
        Unknown = "UNKNOWN",
        /// The user entered the right code.
        Verified = "VERIFIED",
        /// The code has expired.
        Expired = "EXPIRED",
    }
}

string_enum! {
    /// Where an OTP was sent from.
    OtpChannel {
        /// Through the API.
        Api = "API",
        /// From the console.
        Console = "CONSOLE",
    }
}

string_enum! {
    /// Why a code was not accepted.
    VerifyReason {
        /// Wrong code.
        Invalid = "INVALID",
        /// The code has expired.
        Expired = "EXPIRED",
        /// All five attempts are used; send a new code.
        TooManyAttempts = "TOO_MANY_ATTEMPTS",
        /// The code never went out.
        NotSent = "NOT_SENT",
        /// The code was already used.
        AlreadyVerified = "ALREADY_VERIFIED",
    }
}

/// An OTP. It never contains the code itself.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Otp {
    /// Id (UUID), for [`OtpApi::verify`] and [`OtpApi::get`]. Store it.
    pub id: String,
    /// The number in E.164, e.g. `+66812345678`.
    pub destination: String,
    /// The sender name shown on the handset.
    pub sender: String,
    /// The reference printed in the message. Show it so the user can match the
    /// SMS. `None` until sent.
    pub reference: Option<String>,
    /// Status.
    pub status: OtpStatus,
    /// Sent through the API or from the console.
    pub channel: OtpChannel,
    /// The template the code was sent with.
    pub template: String,
    /// Digits in the code.
    pub code_length: u32,
    /// Characters in the reference.
    pub ref_length: u32,
    /// SMS segments the message takes.
    pub segments: u32,
    /// Credits it costs, one per segment.
    pub credits: u32,
    /// When the code expires (ISO 8601, UTC).
    pub expires_at: Option<String>,
    /// Verify attempts used so far, at most 5.
    pub verify_attempts: u32,
    /// When the code was verified (ISO 8601, UTC). `None` until it is.
    pub verified_at: Option<String>,
    /// When it was created (ISO 8601, UTC).
    pub created_at: String,
}

/// Answer to [`OtpApi::verify`].
#[must_use = "a wrong code is not an error: check `verified`"]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Verification {
    /// The OTP's id.
    pub id: String,
    /// Whether the code matches.
    pub verified: bool,
    /// Why not. `None` when verified.
    pub reason: Option<VerifyReason>,
    /// Attempts remaining.
    pub attempts_left: u32,
}

/// Filters for [`OtpApi::list`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OtpQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<OtpStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    destination: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cursor: Option<String>,
}

impl OtpQuery {
    /// Every OTP, 50 per page.
    pub fn new() -> Self {
        Self::default()
    }

    /// Only OTPs with this status.
    pub fn status(mut self, status: OtpStatus) -> Self {
        self.status = Some(status);
        self
    }

    /// Only OTPs to this number, in any form the API accepts.
    pub fn destination(mut self, number: impl Into<String>) -> Self {
        self.destination = Some(number.into());
        self
    }

    /// OTPs per page, 1 to 100.
    pub fn limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Continue from [`Page::next_cursor`]. Keep the other filters the same.
    pub fn cursor(mut self, cursor: impl Into<String>) -> Self {
        self.cursor = Some(cursor.into());
        self
    }
}
