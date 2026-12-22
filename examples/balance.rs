//! Check that a key works. Changes nothing and spends nothing.
//!
//! SMSMAX_API_KEY=sk_live_... cargo run --example balance

use smsmax::Client;

#[tokio::main]
async fn main() -> smsmax::Result<()> {
    let client = Client::from_env()?;
    let balance = client.balance().await?;
    println!(
        "available {} (balance {}, reserved {})",
        balance.available, balance.balance, balance.reserved
    );
    let status = client.status().await?;
    println!("platform {} (can send: {})", status.status, status.can_send);
    Ok(())
}
