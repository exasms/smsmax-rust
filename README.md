# smsmax-rust

[![crates.io](https://img.shields.io/crates/v/smsmax.svg)](https://crates.io/crates/smsmax) [![docs.rs](https://docs.rs/smsmax/badge.svg)](https://docs.rs/smsmax)

Async Rust client for the [SMSMAX](https://smsmax.io/v1/docs.md) API v1: send SMS to Thai mobile numbers, read delivery results, check credits and blocked words, and send and verify OTPs. Validates documented limits before sending, never logs, never retries on its own, and takes the API key from the caller.

```toml
[dependencies]
smsmax = "0.2"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

## Coverage

| Endpoint | Scope | Method |
|---|---|---|
| `POST /v1/messages` | `messages.send` | `client.messages().send(idempotency_key, &SendMessage)` |
| `GET /v1/messages?reference=` | `messages.read` | `client.messages().find(reference, limit)` |
| `GET /v1/messages/{id}` | `messages.read` | `client.messages().get(id)` |
| `GET /v1/messages/{id}/recipients` | `messages.read` | `client.messages().recipients(id, &RecipientQuery)` |
| `GET /v1/balance` | `reports.read` | `client.balance()` |
| `GET /v1/status` | `reports.read` | `client.status()` |
| `GET /v1/blocked-words` | `reports.read` | `client.blocked_words()` |
| `POST /v1/otp/send` | `otp.send` | `client.otp().send(&SendOtp)` |
| `POST /v1/otp/verify` | `otp.send` | `client.otp().verify(id, pin)` |
| `GET /v1/otp` | `otp.read` | `client.otp().list(&OtpQuery)` |
| `GET /v1/otp/{id}` | `otp.read` | `client.otp().get(id)` |

## Client

```rust
use smsmax::Client;

let client = Client::from_env()?;            // reads SMSMAX_API_KEY
let client = Client::new(key)?;              // or pass the key

let client = Client::builder(key)
    .timeout(std::time::Duration::from_secs(10)) // default 30 s
    .build()?;

println!("{} credits", client.balance().await?.available); // changes nothing
```

Use the key on a server only. Anyone holding it can spend your credits.

## Send SMS

```rust
use smsmax::messages::SendMessage;

let message = SendMessage::new("Your order #1234 has shipped.")
    .to("0812345678")                        // or .to_many(numbers), up to 500,000
    .reference("order-1234");                // optional name to find it by
let sent = client.messages().send("order-1234", &message).await?;

for r in &sent.rejected {                    // the other numbers still go out
    println!("{} {}", r.to, r.reason);
}
```

The first argument is the `Idempotency-Key`. The API makes it optional; this crate requires it, because it is the only thing that makes a retry safe. Store it before sending. **To retry, repeat the same key with the same message.** A new key is a new send.

More than 1,000 numbers answer `Preparing`, with `credits_reserved` and `suppressed` still `None`.

### Results

```rust
use smsmax::messages::RecipientQuery;

let detail = client.messages().get(&sent.id).await?;
println!("{} waiting={}", detail.status, detail.waiting());
if detail.status.is_final() { /* stop polling */ }

let mut query = RecipientQuery::new().limit(1000);
loop {
    let page = client.messages().recipients(&sent.id, &query).await?;
    for r in &page.data {
        println!("{} {} {:?}", r.to, r.status, r.error_code);
    }
    match page.next_cursor {
        Some(cursor) => query = query.cursor(cursor),
        None => break,
    }
}
```

SMSMAX has no webhooks. Poll no more often than every 30 seconds; receipts can take up to 48 hours. `Recipient::to` is always E.164, so convert your own numbers with `smsmax::phone::to_e164` before comparing.

### Cost

One credit is one segment. `smsmax::segments::count(text)` estimates it before sending: 160 characters of plain English, or 70 as soon as there is one Thai character or emoji (153 and 67 per segment when split). `credits_reserved` in the answer is the real number.

### Blocked words

```rust
let blocked = client.blocked_words().await?; // changes nothing
if let Some(word) = blocked.words.iter().find(|w| text.contains(w.as_str())) {
    println!("cannot send: {word}");
}
```

The list covers SMS and OTP messages and changes over time: fetch it about once an hour and keep a copy. SMSMAX also catches words that are spaced out or written with look-alike letters, so this check can miss some. Always handle `ErrorCode::ContentBlocked` too; `ApiError::blocked_words()` has the words that were found.

## OTP

```rust
use smsmax::otp::SendOtp;

let otp = client.otp().send(&SendOtp::new("0812345678")).await?;
// keep otp.id, show otp.reference

let check = client.otp().verify(&otp.id, "123456").await?;
if check.verified { /* ... */ } else { println!("{:?}, {} left", check.reason, check.attempts_left); }
```

A wrong code is not an `Err`. OTP has no idempotency key: calling `send` again sends another code.

## Errors

| Variant | When |
|---|---|
| `Error::Validation` | A field breaks a documented limit; nothing was sent |
| `Error::Api` | Non-2xx answer: `code`, `message`, `details`, `retry_after`, `rate_limit` |
| `Error::Http` | Transport failure (DNS, TLS, timeout); the URL is removed |
| `Error::Decode` | 2xx answer with an unexpected body |
| `Error::Config` | Missing key or bad base URL |

Branch on `err.code()`, never on the message:

```rust
match client.messages().send(key, &message).await {
    Ok(sent) => { /* ... */ }
    Err(e) if e.code() == Some(&smsmax::ErrorCode::InsufficientCredits) => { /* top up */ }
    Err(e) if e.is_outcome_unknown() => { /* may have been sent: same key, same message */ }
    Err(e) if e.is_retryable() => { /* wait e.retry_after() or back off: same key, same message */ }
    Err(e) => return Err(e),
}
```

Status and error values the crate does not know yet are kept in each enum's `Other(String)`, so an addition to the API does not break decoding.

## Validated limits

`to` 1–500,000 numbers · `message` 1–120 characters after trimming (an emoji counts as two), no `{{…}}` left · `reference` ≤ 160 · `Idempotency-Key` 1–200 printable ASCII · OTP `template` ≤ 300 with `{code}` · `codeLength` and `refLength` 4–8 · `pin` 1–12 letters or digits · `limit` 1–50 (find), 1–1,000 (recipients), 1–100 (OTPs).

Phone numbers are left to SMSMAX, which lists the ones it cannot use in `rejected`.

## Examples

```bash
export SMSMAX_API_KEY=sk_live_...
cargo run --example balance                                      # free
cargo run --example send_sms -- my-key-1 0812345678 "Hello"      # real SMS, spends credits
cargo run --example otp -- 0812345678                            # real SMS, spends credits
```

## License

MIT
