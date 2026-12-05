//! Pairing helpers: random codes and keys, and slowing down wrong codes.

use base64::Engine as _;
use sha2::{Digest, Sha256};

/// How long a pairing code works (ms).
pub const CODE_LIFE_MS: i64 = 10 * 60_000;
/// Wrong codes allowed per minute before pairing pauses.
const WRONG_PER_MINUTE: usize = 5;

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).expect("the system has a random source");
    b
}

/// A six-digit pairing code.
pub fn new_code() -> String {
    let n = u32::from_le_bytes(random_bytes::<4>()) % 1_000_000;
    format!("{n:06}")
}

/// A new key: 32 random bytes, base64url.
pub fn new_key() -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random_bytes::<32>())
}

/// What the Hub stores for a key (never the key itself).
pub fn key_hash(key: &str) -> Vec<u8> {
    Sha256::digest(key.as_bytes()).to_vec()
}

/// A random password for devices to log in to the MQTT broker.
pub fn new_password() -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random_bytes::<18>())
}

/// Remembers wrong pairing codes; after five in a minute, pairing waits.
#[derive(Debug, Default)]
pub struct Throttle {
    wrong: Vec<i64>,
}

impl Throttle {
    /// True when a pairing attempt may be checked now.
    pub fn allow(&mut self, now: i64) -> bool {
        self.wrong.retain(|t| now - t < 60_000);
        self.wrong.len() < WRONG_PER_MINUTE
    }

    pub fn wrong(&mut self, now: i64) {
        self.wrong.push(now);
    }
}
