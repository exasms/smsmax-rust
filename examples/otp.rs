//! Send an OTP, read the code from stdin, verify it. Sends a real SMS and
//! spends credits.
//!
//! SMSMAX_API_KEY=sk_live_... cargo run --example otp -- 0812345678

use std::io::{self, Write};

use smsmax::otp::{SendOtp, VerifyReason};
use smsmax::{Client, Error};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let to = std::env::args().nth(1).ok_or("usage: otp <to>")?;
    let client = Client::from_env()?;
    let otp = client.otp().send(&SendOtp::new(to)).await?;
    println!("Sent. Ref: {}", otp.reference.as_deref().unwrap_or("-"));

    loop {
        print!("Code: ");
        io::stdout().flush()?;
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            return Ok(());
        }
        let check = match client.otp().verify(&otp.id, line.trim()).await {
            Err(Error::Validation { reason, .. }) => {
                println!("The code {reason}.");
                continue;
            }
            result => result?,
        };
        match check.reason {
            _ if check.verified => {
                println!("Verified.");
                return Ok(());
            }
            Some(VerifyReason::Invalid) if check.attempts_left > 0 => {
                println!("Wrong code, {} attempts left.", check.attempts_left);
            }
            reason => {
                println!("Not verified: {reason:?}");
                return Ok(());
            }
        }
    }
}
