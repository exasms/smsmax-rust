//! Send one SMS and read its progress. Sends a real SMS and spends credits.
//!
//! SMSMAX_API_KEY=sk_live_... cargo run --example send_sms -- <idempotency key> 0812345678 "Hello"

use smsmax::Client;
use smsmax::messages::SendMessage;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    const USAGE: &str = "usage: send_sms <idempotency key> <to> <text>";
    let mut args = std::env::args().skip(1);
    let key = args.next().ok_or(USAGE)?;
    let to = args.next().ok_or(USAGE)?;
    let text = args.next().ok_or(USAGE)?;

    let client = Client::from_env()?;
    let message = SendMessage::new(text).to(to);
    let sent = match client.messages().send(&key, &message).await {
        // The SMS may have gone out: the same key and message are safe to repeat.
        Err(e) if e.is_outcome_unknown() => {
            eprintln!("{e}; asking again with the same key");
            client.messages().send(&key, &message).await?
        }
        result => result?,
    };
    println!("{} {} accepted={}", sent.id, sent.status, sent.accepted);
    for r in &sent.rejected {
        println!("rejected {}: {}", r.to, r.reason);
    }

    let now = client.messages().get(&sent.id).await?;
    println!("{} {} waiting={}", now.code, now.status, now.waiting());
    Ok(())
}
