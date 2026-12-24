//! Async Rust client for the [SMSMAX](https://smsmax.io/v1/docs.md) API v1:
//! send SMS and one-time codes to Thai mobile numbers.
//!
//! | Endpoint | Method |
//! |---|---|
//! | `POST /v1/messages` | [`MessagesApi::send`](messages::MessagesApi::send) |
//! | `GET /v1/messages?reference=` | [`MessagesApi::find`](messages::MessagesApi::find) |
//! | `GET /v1/messages/{id}` | [`MessagesApi::get`](messages::MessagesApi::get) |
//! | `GET /v1/messages/{id}/recipients` | [`MessagesApi::recipients`](messages::MessagesApi::recipients) |
//! | `GET /v1/balance` | [`Client::balance`] |
//! | `GET /v1/status` | [`Client::status`] |
//! | `GET /v1/blocked-words` | [`Client::blocked_words`] |
//! | `POST /v1/otp/send` | [`OtpApi::send`](otp::OtpApi::send) |
//! | `POST /v1/otp/verify` | [`OtpApi::verify`](otp::OtpApi::verify) |
//! | `GET /v1/otp` | [`OtpApi::list`](otp::OtpApi::list) |
//! | `GET /v1/otp/{id}` | [`OtpApi::get`](otp::OtpApi::get) |
//!
//! Requests are checked against the documented limits before they are sent and
//! fail with [`Error::Validation`] without a network call. The crate never
//! logs and never retries by itself; [`Error::is_retryable`] and
//! [`Error::is_outcome_unknown`] tell the caller what is safe to do. The API
//! key is redacted from `Debug` output, and transport errors never contain the
//! request URL, which can hold a phone number.
//!
//! ```no_run
//! use smsmax::{Client, messages::SendMessage, otp::SendOtp};
//!
//! # async fn run() -> smsmax::Result<()> {
//! let client = Client::from_env()?; // SMSMAX_API_KEY
//!
//! // Changes nothing: a good first call.
//! println!("{} credits", client.balance().await?.available);
//!
//! // Store the key with the order. A retry must use the same key and request.
//! let sent = client
//!     .messages()
//!     .send(
//!         "order-1234",
//!         &SendMessage::new("Your order #1234 has shipped.")
//!             .to("0812345678")
//!             .reference("order-1234"),
//!     )
//!     .await?;
//! println!("{} {}", sent.id, sent.status);
//!
//! let otp = client.otp().send(&SendOtp::new("0812345678")).await?;
//! let check = client.otp().verify(&otp.id, "123456").await?;
//! println!("verified = {}", check.verified);
//! # Ok(()) }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[macro_use]
mod string_enum;

mod account;
mod client;
mod error;
pub mod messages;
pub mod otp;
mod page;
pub mod phone;
pub mod segments;
mod validate;

pub use account::{Balance, BlockedWords, PlatformState, PlatformStatus};
pub use client::{API_KEY_ENV, Client, ClientBuilder, DEFAULT_BASE_URL};
pub use error::{ApiError, Error, ErrorCode, FieldError, RateLimit, Result};
pub use page::Page;
