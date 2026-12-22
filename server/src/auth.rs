use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::hood::hex as hex_text;

/// Signed bytes of a proof: this prefix, then the 32 nonce bytes.
pub const PROOF_PREFIX: &[u8] = b"TS2MP-auth-v2";
const MAX_PASSWORD_CHARS: usize = 64;
const PASSWORD_FAILURES: usize = 5;
const PASSWORD_ADDRESSES: usize = 4096;

/// A password; `Debug` never shows it.
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Password(String);

impl Password {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the password a client sent opens a server protected by this one.
    pub fn accepts(&self, given: &Password) -> bool {
        given.0.chars().count() <= MAX_PASSWORD_CHARS && given.0.trim() == self.0
    }
}

impl From<&str> for Password {
    fn from(text: &str) -> Self {
        Password(text.to_owned())
    }
}

impl PartialEq<&str> for Password {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(<redacted>)")
    }
}

/// Wrong passwords by address: `PASSWORD_FAILURES` within `window` block the address for `window`.
pub struct PasswordLimiter {
    window: Duration,
    addresses: HashMap<IpAddr, Failures>,
}

#[derive(Default)]
struct Failures {
    times: VecDeque<Instant>,
    blocked_until: Option<Instant>,
}

impl PasswordLimiter {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            addresses: HashMap::new(),
        }
    }

    pub fn is_blocked(&self, ip: IpAddr, now: Instant) -> bool {
        self.addresses
            .get(&ip)
            .is_some_and(|failures| failures.is_blocked(now))
    }

    pub fn failed(&mut self, ip: IpAddr, now: Instant) {
        if !self.addresses.contains_key(&ip) && self.addresses.len() >= PASSWORD_ADDRESSES {
            self.make_room(now);
        }
        let window = self.window;
        let failures = self.addresses.entry(ip).or_default();
        failures
            .times
            .retain(|&time| now.saturating_duration_since(time) < window);
        failures.times.push_back(now);
        if failures.times.len() >= PASSWORD_FAILURES {
            failures.times.clear();
            failures.blocked_until = Some(now + window);
        }
    }

    /// Addresses with recent failures or blocked.
    pub fn tracked(&self) -> usize {
        self.addresses.len()
    }

    /// Forgets the expired addresses, else the unblocked one whose last failure is the oldest.
    fn make_room(&mut self, now: Instant) {
        let window = self.window;
        self.addresses
            .retain(|_, failures| !failures.is_expired(now, window));
        if self.addresses.len() < PASSWORD_ADDRESSES {
            return;
        }
        let oldest = self
            .addresses
            .iter()
            .min_by_key(|(_, failures)| (failures.is_blocked(now), failures.latest()))
            .map(|(&ip, _)| ip);
        if let Some(ip) = oldest {
            self.addresses.remove(&ip);
        }
    }
}

impl Failures {
    fn is_blocked(&self, now: Instant) -> bool {
        self.blocked_until.is_some_and(|until| now < until)
    }

    fn is_expired(&self, now: Instant, window: Duration) -> bool {
        !self.is_blocked(now)
            && self
                .times
                .back()
                .is_none_or(|&last| now.saturating_duration_since(last) >= window)
    }

    fn latest(&self) -> Option<Instant> {
        self.blocked_until.max(self.times.back().copied())
    }
}

pub fn new_nonce() -> [u8; 32] {
    let mut nonce = [0; 32];
    getrandom::fill(&mut nonce).expect("the system random source failed");
    nonce
}

/// Lowercase hex only, as on the wire.
pub fn parse_key(hex: &str) -> Option<VerifyingKey> {
    VerifyingKey::from_bytes(&decode_hex(hex)?).ok()
}

pub fn verify_proof(key: &VerifyingKey, nonce: &[u8; 32], signature_hex: &str) -> bool {
    let Some(signature) = decode_hex::<64>(signature_hex) else {
        return false;
    };
    let message = [PROOF_PREFIX, nonce].concat();
    key.verify_strict(&message, &Signature::from_bytes(&signature))
        .is_ok()
}

/// What hosts see of a key: the first 8 hex characters of the SHA-256 of its 32 bytes.
pub fn fingerprint(key: &VerifyingKey) -> String {
    hex_text(&Sha256::digest(key.as_bytes())[..4])
}

fn decode_hex<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    if hex.len() != 2 * N {
        return None;
    }
    let mut bytes = [0; N];
    for (byte, [high, low]) in bytes.iter_mut().zip(hex.as_bytes().as_chunks().0) {
        *byte = digit(*high)? << 4 | digit(*low)?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
    use sha2::{Digest, Sha256};

    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn sign(signer: &SigningKey, nonce: &[u8; 32]) -> String {
        let mut message = b"TS2MP-auth-v2".to_vec();
        message.extend_from_slice(nonce);
        hex(&signer.sign(&message).to_bytes())
    }

    fn public(seed: u8) -> VerifyingKey {
        parse_key(&hex(key(seed).verifying_key().as_bytes())).unwrap()
    }

    #[test]
    fn proof_from_the_right_key_verifies() {
        let nonce = [7; 32];
        assert!(verify_proof(&public(1), &nonce, &sign(&key(1), &nonce)));
    }

    #[test]
    fn proof_for_another_nonce_fails() {
        assert!(!verify_proof(
            &public(1),
            &[8; 32],
            &sign(&key(1), &[7; 32])
        ));
    }

    #[test]
    fn proof_from_another_key_fails() {
        let nonce = [7; 32];
        assert!(!verify_proof(&public(1), &nonce, &sign(&key(2), &nonce)));
    }

    #[test]
    fn bad_hex_and_lengths_are_rejected() {
        let good = hex(key(1).verifying_key().as_bytes());
        assert!(parse_key(&good).is_some());
        for bad in [
            String::new(),
            good[..63].to_string(),
            format!("{good}0"),
            format!("{good}00"),
            good.to_uppercase(),
            format!("g{}", &good[1..]),
            format!("+{}", &good[1..]),
            format!("é{}", &good[2..]),
        ] {
            assert!(parse_key(&bad).is_none(), "{bad:?}");
        }
        let nonce = [7; 32];
        let signature = sign(&key(1), &nonce);
        for bad in [
            String::new(),
            signature[..127].to_string(),
            format!("{signature}0"),
            format!("{signature}00"),
            signature.to_uppercase(),
            format!("g{}", &signature[1..]),
        ] {
            assert!(!verify_proof(&public(1), &nonce, &bad), "{bad:?}");
        }
    }

    #[test]
    fn fingerprint_is_8_hex_of_sha256() {
        let key = public(1);
        let expected = hex(&Sha256::digest(key.as_bytes())[..4]);
        assert_eq!(fingerprint(&key), expected);
        assert_eq!(expected.len(), 8);
    }

    #[test]
    fn nonces_differ() {
        assert_ne!(new_nonce(), new_nonce());
    }

    #[test]
    fn password_compares_whole_trimmed_and_case_sensitive() {
        let server = Password::from("a b#c=d é");
        for good in ["a b#c=d é", "  a b#c=d é\t"] {
            assert!(server.accepts(&good.into()), "{good:?}");
        }
        for bad in ["", "A b#c=d é", "a b#c=d", "a b#c=d é!", "ab#c=dé"] {
            assert!(!server.accepts(&bad.into()), "{bad:?}");
        }
    }

    #[test]
    fn password_over_64_characters_is_wrong() {
        let server = Password::from("é".repeat(64).as_str());
        assert!(server.accepts(&"é".repeat(64).as_str().into()));
        let padded = format!("{} ", "é".repeat(64));
        assert!(!server.accepts(&padded.as_str().into()));
    }

    #[test]
    fn debug_never_shows_the_password() {
        let shown = format!("{:?}", Password::from("s3cret"));
        assert!(!shown.contains("s3cret"), "{shown}");
    }

    fn ip(n: u32) -> IpAddr {
        IpAddr::from(std::net::Ipv4Addr::from(0x0a00_0000 + n))
    }

    const WINDOW: Duration = Duration::from_secs(60);

    #[test]
    fn fifth_failure_in_a_window_blocks_for_a_window() {
        let start = Instant::now();
        let mut limiter = PasswordLimiter::new(WINDOW);
        for n in 0..4 {
            limiter.failed(ip(1), start + Duration::from_secs(n));
            assert!(!limiter.is_blocked(ip(1), start + Duration::from_secs(n)));
        }
        let fifth = start + Duration::from_secs(10);
        limiter.failed(ip(1), fifth);
        assert!(limiter.is_blocked(ip(1), fifth));
        assert!(!limiter.is_blocked(ip(2), fifth));
        assert!(limiter.is_blocked(ip(1), fifth + WINDOW - Duration::from_millis(1)));
        assert!(!limiter.is_blocked(ip(1), fifth + WINDOW));
    }

    #[test]
    fn failures_older_than_the_window_do_not_count() {
        let start = Instant::now();
        let mut limiter = PasswordLimiter::new(WINDOW);
        for n in 0..4 {
            limiter.failed(ip(1), start + Duration::from_secs(n));
        }
        let later = start + Duration::from_secs(3) + WINDOW;
        limiter.failed(ip(1), later);
        assert!(!limiter.is_blocked(ip(1), later));
    }

    #[test]
    fn addresses_are_bounded_and_expired_ones_pruned() {
        let start = Instant::now();
        let mut limiter = PasswordLimiter::new(WINDOW);
        for n in 0..4096 {
            limiter.failed(ip(n), start);
        }
        assert_eq!(limiter.tracked(), 4096);
        limiter.failed(ip(5000), start + Duration::from_secs(1));
        assert_eq!(limiter.tracked(), 4096);

        let later = start + WINDOW + Duration::from_secs(2);
        limiter.failed(ip(6000), later);
        assert_eq!(limiter.tracked(), 1);
    }

    #[test]
    fn a_full_table_keeps_blocking_blocked_addresses() {
        let start = Instant::now();
        let mut limiter = PasswordLimiter::new(WINDOW);
        for _ in 0..5 {
            limiter.failed(ip(0), start);
        }
        for n in 1..5000 {
            limiter.failed(ip(n), start + Duration::from_millis(u64::from(n)));
        }
        assert!(limiter.tracked() <= 4096);
        assert!(limiter.is_blocked(ip(0), start + Duration::from_secs(6)));
    }
}
