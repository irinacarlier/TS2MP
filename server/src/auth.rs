use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::hood::hex as hex_text;

/// Signed bytes of a proof: this prefix, then the 32 nonce bytes.
pub const PROOF_PREFIX: &[u8] = b"TS2MP-auth-v2";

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
}
