//! Send SMS and read the results (`/v1/messages`).

use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::client::Client;
use crate::error::{Error, Result};
use crate::page::Page;
use crate::validate;

/// Most numbers in one request. Split a longer list across requests, each with
/// its own idempotency key.
pub const MAX_NUMBERS: usize = 500_000;
/// Longest message, in characters after trimming. An emoji counts as two.
pub const MAX_MESSAGE_LEN: usize = 120;
/// Longest `reference`, in characters.
pub const MAX_REFERENCE_LEN: usize = 160;
/// Longest idempotency key, in characters.
pub const MAX_IDEMPOTENCY_KEY_LEN: usize = 200;

/// SMS endpoints. Get one from [`Client::messages`].
#[derive(Debug, Clone, Copy)]
pub struct MessagesApi<'a> {
    client: &'a Client,
}

impl<'a> MessagesApi<'a> {
    pub(crate) fn new(client: &'a Client) -> Self {
        Self { client }
    }

    /// Sends one message to one or many numbers. **Sends real SMS and spends
    /// credits.** `POST /v1/messages`, scope `messages.send`, 60 per minute.
    ///
    /// `idempotency_key` must be unique to this send; an order number works.
    /// Store it before calling. If the call fails with
    /// [`Error::is_outcome_unknown`], repeat it with the **same key and the same
    /// request**: the first answer comes back and nothing is sent twice. A new
    /// key is a new send. SMSMAX remembers keys for 7 days.
    ///
    /// The answer means "accepted", not "delivered". Numbers that cannot be used
    /// are in [`SentMessage::rejected`] and the rest still go out. Follow the
    /// send with [`get`](Self::get), no more often than every 30 seconds.
    pub async fn send(&self, idempotency_key: &str, message: &SendMessage) -> Result<SentMessage> {
        validate::idempotency_key(idempotency_key)?;
        message.validate()?;
        let request = self
            .client
            .request(Method::POST, "/messages")
            .header("Idempotency-Key", idempotency_key)
            .json(message);
        self.client.data(request).await
    }

    /// Finds sends by their exact `reference`, newest first.
    /// `GET /v1/messages?reference=`, scope `messages.read`.
    ///
    /// `limit` is 1 to 50; the API uses 20 when it is `None`.
    pub async fn find(&self, reference: &str, limit: Option<u32>) -> Result<Vec<MessageSummary>> {
        validate::required("reference", reference)?;
        validate::range("limit", limit, 1..=50)?;
        let mut request = self
            .client
            .request(Method::GET, "/messages")
            .query(&[("reference", reference)]);
        if let Some(limit) = limit {
            request = request.query(&[("limit", limit)]);
        }
        self.client.data(request).await
    }

    /// One send's progress. `GET /v1/messages/{id}`, scope `messages.read`.
    ///
    /// `id` is [`SentMessage::id`] or the campaign code shown in the console,
    /// such as `CMP-000002`. Network receipts can take up to 48 hours.
    pub async fn get(&self, id: &str) -> Result<MessageDetail> {
        validate::path_id("id", id)?;
        self.client
            .data(self.client.request(Method::GET, &format!("/messages/{id}")))
            .await
    }

    /// The outcome for each number in one send, one page at a time.
    /// `GET /v1/messages/{id}/recipients`, scope `messages.read`, 60 per minute.
    ///
    /// ```no_run
    /// # async fn run(client: smsmax::Client, id: &str) -> smsmax::Result<()> {
    /// use smsmax::messages::RecipientQuery;
    ///
    /// let mut query = RecipientQuery::new().limit(1000);
    /// loop {
    ///     let page = client.messages().recipients(id, &query).await?;
    ///     for r in &page.data {
    ///         println!("{} {}", r.to, r.status);
    ///     }
    ///     match page.next_cursor {
    ///         Some(cursor) => query = query.cursor(cursor),
    ///         None => break,
    ///     }
    /// }
    /// # Ok(()) }
    /// ```
    pub async fn recipients(&self, id: &str, query: &RecipientQuery) -> Result<Page<Recipient>> {
        validate::path_id("id", id)?;
        validate::range("limit", query.limit, 1..=1000)?;
        let request = self
            .client
            .request(Method::GET, &format!("/messages/{id}/recipients"))
            .query(query);
        self.client.execute(request).await
    }
}

/// A message to send with [`MessagesApi::send`].
///
/// The sender name comes from the SMSMAX account and cannot be chosen here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SendMessage {
    to: Vec<String>,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<String>,
}

impl SendMessage {
    /// Starts a message with this text: 1 to 120 characters, without unfilled
    /// `{{…}}` placeholders. See [`segments::count`](crate::segments::count)
    /// for what it costs.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            to: Vec::new(),
            message: message.into(),
            reference: None,
        }
    }

    /// Adds one Thai mobile number, in any form the API accepts
    /// (`0812345678`, `081-234-5678`, `+66812345678`, `66812345678`).
    pub fn to(mut self, number: impl Into<String>) -> Self {
        self.to.push(number.into());
        self
    }

    /// Adds many numbers. A request takes up to [`MAX_NUMBERS`].
    pub fn to_many<I>(mut self, numbers: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        self.to.extend(numbers.into_iter().map(Into::into));
        self
    }

    /// A name to find the send by, up to 160 characters. It does not prevent
    /// duplicates; the idempotency key does.
    pub fn reference(mut self, reference: impl Into<String>) -> Self {
        self.reference = Some(reference.into());
        self
    }

    /// Checks the documented limits. [`MessagesApi::send`] calls this.
    ///
    /// Phone numbers are not checked: SMSMAX reports the ones it cannot use in
    /// [`SentMessage::rejected`] and still sends to the rest.
    pub fn validate(&self) -> Result<()> {
        if self.to.is_empty() {
            return Err(Error::validation("to", "must have at least one number"));
        }
        if self.to.len() > MAX_NUMBERS {
            return Err(Error::validation(
                "to",
                format!("has {} numbers, maximum is {MAX_NUMBERS}", self.to.len()),
            ));
        }
        validate::required("message", &self.message)?;
        validate::max_len("message", self.message.trim(), MAX_MESSAGE_LEN)?;
        if validate::has_placeholder(&self.message) {
            return Err(Error::validation(
                "message",
                "has an unfilled {{…}} placeholder",
            ));
        }
        if let Some(reference) = &self.reference {
            validate::max_len("reference", reference, MAX_REFERENCE_LEN)?;
        }
        Ok(())
    }
}

string_enum! {
    /// Overall status of a send.
    SendStatus {
        /// Not launched yet (a campaign composed in the console).
        Draft = "draft",
        /// Preparing the list and reserving credits (more than 1,000 numbers).
        Preparing = "preparing",
        /// Scheduled; credits are reserved.
        Scheduled = "scheduled",
        /// Accepted, waiting to start.
        Queued = "queued",
        /// Sending, or sent and waiting for the network's receipts.
        Running = "running",
        /// Paused by the SMSMAX team.
        Paused = "paused",
        /// Finished; unused credits have been returned.
        Completed = "completed",
        /// Cancelled; messages not yet sent are not charged.
        Cancelled = "cancelled",
        /// The content was refused; nothing was sent.
        Rejected = "rejected",
        /// The send could not start; see [`MessageDetail::failure`].
        Failed = "failed",
    }
}

impl SendStatus {
    /// Whether the send is over, so there is no need to keep polling it.
    /// `false` for a status this version does not know.
    pub fn is_final(&self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Cancelled | Self::Rejected | Self::Failed
        )
    }
}

string_enum! {
    /// Status of the message to one number.
    RecipientStatus {
        /// Waiting to be sent.
        Queued = "queued",
        /// Handed to the network, waiting for its receipt.
        Submitted = "submitted",
        /// Reached the handset.
        Delivered = "delivered",
        /// Did not arrive; see [`Recipient::error_code`].
        Failed = "failed",
        /// Refused before it went out; not charged.
        Rejected = "rejected",
        /// No receipt within 48 hours.
        Expired = "expired",
    }
}

string_enum! {
    /// Why the message to one number did not succeed.
    RecipientError {
        /// The network reported the message failed.
        Failed = "FAILED",
        /// No receipt from the network in time.
        Expired = "EXPIRED",
        /// Refused before it went out; not charged.
        Rejected = "REJECTED",
        /// The outcome is not known yet; waiting for confirmation.
        OutcomeUnknown = "OUTCOME_UNKNOWN",
        /// The sending route was temporarily unavailable; not charged.
        RouteUnavailable = "ROUTE_UNAVAILABLE",
        /// The account's sender name could not be used.
        SenderUnavailable = "SENDER_UNAVAILABLE",
        /// The network refused the content.
        ContentBlocked = "CONTENT_BLOCKED",
        /// The number is not valid.
        InvalidNumber = "INVALID_NUMBER",
        /// The recipient hit the day's limit; sending again tomorrow works.
        RecipientDailyLimit = "RECIPIENT_DAILY_LIMIT",
        /// The recipient blocks messages.
        RecipientBlocked = "RECIPIENT_BLOCKED",
        /// The send was cancelled before this number; not charged.
        Cancelled = "CANCELLED",
    }
}

string_enum! {
    /// Why a number in the request could not be used.
    RejectReason {
        /// Not a phone number.
        InvalidFormat = "INVALID_FORMAT",
        /// A landline, or not a Thai mobile.
        NotThaiMobile = "NOT_THAI_MOBILE",
    }
}

string_enum! {
    /// Why a send could not start.
    FailureCode {
        /// Not enough credits when it was prepared.
        InsufficientCredits = "INSUFFICIENT_CREDITS",
        /// Every number was skipped.
        NothingToSend = "NOTHING_TO_SEND",
        /// The platform closed for maintenance before it was prepared; nothing was charged.
        Maintenance = "MAINTENANCE",
        /// It could not be prepared; nothing was charged.
        CommitFailed = "COMMIT_FAILED",
    }
}

/// Answer to [`MessagesApi::send`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SentMessage {
    /// The send's id (UUID), for [`MessagesApi::get`]. Store it.
    pub id: String,
    /// [`SendStatus::Queued`], or [`SendStatus::Preparing`] for more than 1,000 numbers.
    pub status: SendStatus,
    /// Numbers that will be sent to. While preparing: valid unique numbers,
    /// before the blacklist is applied.
    pub accepted: u64,
    /// Credits reserved. `None` while preparing.
    pub credits_reserved: Option<u64>,
    /// Numbers skipped. `None` while preparing.
    pub suppressed: Option<Suppressed>,
    /// Numbers that could not be used.
    pub rejected: Vec<RejectedNumber>,
}

/// How many numbers were skipped, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Suppressed {
    /// Repeated in the request.
    pub duplicates: u64,
    /// On the account's blacklist.
    pub blacklisted: u64,
    /// Opted out.
    pub opted_out: u64,
}

/// A number that could not be used.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct RejectedNumber {
    /// The value as it was sent, not in E.164.
    pub to: String,
    /// Why it was refused.
    pub reason: RejectReason,
}

/// One entry of [`MessagesApi::find`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct MessageSummary {
    /// The send's id (UUID).
    pub id: String,
    /// Campaign code, e.g. `CMP-000002`.
    pub code: String,
    /// Overall status.
    pub status: SendStatus,
    /// Number of recipients.
    pub recipients: u64,
    /// When it was created (ISO 8601, UTC).
    pub created_at: String,
}

/// One send's progress, from [`MessagesApi::get`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct MessageDetail {
    /// The send's id (UUID).
    pub id: String,
    /// The `reference` it was sent with, or the name SMSMAX gave it.
    pub reference: String,
    /// Campaign code shown in the console, e.g. `CMP-000002`.
    pub code: String,
    /// Overall status.
    pub status: SendStatus,
    /// Total recipients.
    pub recipients: u64,
    /// Credits reserved and charged.
    pub credits: Credits,
    /// How many messages are in each state.
    pub counts: Counts,
    /// When it was created (ISO 8601, UTC).
    pub created_at: String,
    /// When it finished (ISO 8601, UTC). `None` until it does.
    pub completed_at: Option<String>,
    /// Why it could not start, when the status is [`SendStatus::Failed`].
    pub failure: Option<Failure>,
}

impl MessageDetail {
    /// Messages without a final result yet:
    /// `recipients - delivered - failed - expired`.
    ///
    /// Do not add `queued + submitted` instead: `submitted` still counts
    /// messages that were delivered.
    pub fn waiting(&self) -> u64 {
        let c = &self.counts;
        self.recipients
            .saturating_sub(c.delivered)
            .saturating_sub(c.failed)
            .saturating_sub(c.expired)
    }
}

/// Credits of one send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Credits {
    /// Credits reserved.
    pub reserved: u64,
    /// Credits charged so far.
    pub consumed: u64,
}

/// Messages in each state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Counts {
    /// Waiting to be sent.
    pub queued: u64,
    /// Handed to the network. Cumulative: includes messages delivered since.
    pub submitted: u64,
    /// Delivered to the handset.
    pub delivered: u64,
    /// Failed.
    pub failed: u64,
    /// No receipt within 48 hours.
    pub expired: u64,
}

/// Why a send could not start.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Failure {
    /// The reason.
    pub code: FailureCode,
}

/// Filters for [`MessagesApi::recipients`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RecipientQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<RecipientStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cursor: Option<String>,
}

impl RecipientQuery {
    /// Every number, 100 per page.
    pub fn new() -> Self {
        Self::default()
    }

    /// Numbers per page, 1 to 1,000.
    pub fn limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Only numbers with this status.
    pub fn status(mut self, status: RecipientStatus) -> Self {
        self.status = Some(status);
        self
    }

    /// Only this number, in any form the API accepts.
    pub fn to(mut self, number: impl Into<String>) -> Self {
        self.to = Some(number.into());
        self
    }

    /// Continue from [`Page::next_cursor`]. Keep the other filters the same.
    pub fn cursor(mut self, cursor: impl Into<String>) -> Self {
        self.cursor = Some(cursor.into());
        self
    }
}

/// The outcome for one number.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Recipient {
    /// The number in E.164, e.g. `+66812345678`.
    pub to: String,
    /// Status of the message to it.
    pub status: RecipientStatus,
    /// Why it did not succeed.
    pub error_code: Option<RecipientError>,
    /// When it was handed to the network (ISO 8601, UTC).
    pub submitted_at: Option<String>,
    /// When it reached the handset (ISO 8601, UTC).
    pub delivered_at: Option<String>,
}
