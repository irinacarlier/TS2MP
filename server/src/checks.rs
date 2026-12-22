use ed25519_dalek::VerifyingKey;

use crate::auth;
use crate::identity::{ACCEPTED_MOD_SHA256, ACCEPTED_MOD_VERSION};
use crate::protocol::Hello;

const PROTOCOL: i64 = 2;
const NICKNAME_CHARS: std::ops::RangeInclusive<usize> = 3..=20;

pub struct CheckContext {
    pub game_version: String,
    pub expected_packs: Vec<u8>,
    pub dev_mode: bool,
}

/// The checks made before the challenge: the client's public key, or the kick reason of the
/// first failed check.
pub fn check_client(h: &Hello, ctx: &CheckContext) -> Result<VerifyingKey, &'static str> {
    if h.protocol != PROTOCOL {
        return Err("protocol");
    }
    if h.mod_version != ACCEPTED_MOD_VERSION
        || !(ctx.dev_mode || h.mod_sha256.eq_ignore_ascii_case(ACCEPTED_MOD_SHA256))
    {
        return Err("mod_version");
    }
    if h.game_version != ctx.game_version {
        return Err("game_version");
    }
    auth::parse_key(&h.key).ok_or("identity")
}

/// The checks made once the client proved its key: the trimmed nickname, or the kick reason of
/// the first failed check.
pub fn check_player(h: &Hello, ctx: &CheckContext) -> Result<String, &'static str> {
    let mut packs = h.packs.clone();
    packs.sort_unstable();
    packs.dedup();
    if !packs
        .into_iter()
        .eq(ctx.expected_packs.iter().copied().map(i64::from))
    {
        return Err("packs");
    }
    let nickname = h.nickname.trim();
    if !NICKNAME_CHARS.contains(&nickname.chars().count())
        || nickname
            .chars()
            .any(|c| c.is_control() || is_bidi_control(c))
    {
        return Err("nickname");
    }
    Ok(nickname.to_owned())
}

/// Bidirectional embeddings, overrides and isolates.
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packs::expected_packs;

    fn ctx() -> CheckContext {
        CheckContext {
            game_version: "1.10.7".into(),
            expected_packs: expected_packs(&[1]),
            dev_mode: false,
        }
    }

    fn key_hex(seed: u8) -> String {
        let key = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]).verifying_key();
        crate::hood::hex(key.as_bytes())
    }

    fn good() -> Hello {
        Hello {
            protocol: 2,
            nickname: "Bob".into(),
            mod_version: ACCEPTED_MOD_VERSION.into(),
            mod_sha256: ACCEPTED_MOD_SHA256.into(),
            game_version: "1.10.7".into(),
            packs: expected_packs(&[1]).into_iter().map(i64::from).collect(),
            launcher_version: "0.0.2".into(),
            key: key_hex(1),
            password: Default::default(),
        }
    }

    /// Both stages, as a session runs them around the challenge.
    fn check(h: &Hello, c: &CheckContext) -> Result<String, &'static str> {
        check_client(h, c)?;
        check_player(h, c)
    }

    #[test]
    fn good_hello_passes_and_trims() {
        let mut h = good();
        h.nickname = "  Élodie ".into();
        assert_eq!(check(&h, &ctx()), Ok("Élodie".into()));
        assert_eq!(
            check_client(&h, &ctx()).unwrap().as_bytes(),
            auth::parse_key(&key_hex(1)).unwrap().as_bytes()
        );
    }

    #[test]
    fn each_reason_in_order() {
        let mut h = good();
        h.nickname = "ab".into();
        assert_eq!(check(&h, &ctx()), Err("nickname"));
        h.packs.push(1);
        assert_eq!(check(&h, &ctx()), Err("packs"));
        h.key = key_hex(1).to_uppercase();
        assert_eq!(check(&h, &ctx()), Err("identity"));
        h.game_version = "1.10.8".into();
        assert_eq!(check(&h, &ctx()), Err("game_version"));
        h.mod_sha256 = "00".into();
        assert_eq!(check(&h, &ctx()), Err("mod_version"));
        h.protocol = 1;
        assert_eq!(check(&h, &ctx()), Err("protocol"));

        let mut h = good();
        h.mod_version = "0.0.3".into();
        assert_eq!(check(&h, &ctx()), Err("mod_version"));
    }

    #[test]
    fn packs_and_nickname_wait_for_the_proof() {
        let mut h = good();
        h.packs.clear();
        h.nickname = "ab".into();
        assert!(check_client(&h, &ctx()).is_ok());
    }

    #[test]
    fn malformed_or_missing_key_is_identity() {
        for bad in [
            String::new(),
            key_hex(1)[..62].into(),
            format!("{}00", key_hex(1)),
        ] {
            let mut h = good();
            h.key = bad.clone();
            assert_eq!(check_client(&h, &ctx()).err(), Some("identity"), "{bad:?}");
        }
    }

    #[test]
    fn dev_mode_skips_sha_only() {
        let mut c = ctx();
        c.dev_mode = true;
        let mut h = good();
        h.mod_sha256 = "00".into();
        assert!(check(&h, &c).is_ok());
        h.mod_version = "9.9.9".into();
        assert_eq!(check(&h, &c), Err("mod_version"));
    }

    #[test]
    fn nickname_length_counts_characters() {
        let mut h = good();
        h.nickname = "é".repeat(20);
        assert!(check(&h, &ctx()).is_ok());
        h.nickname = "é".repeat(21);
        assert_eq!(check(&h, &ctx()), Err("nickname"));
        h.nickname = "🙂🙂🙂".into();
        assert!(check(&h, &ctx()).is_ok());
        h.nickname = "  ab  ".into();
        assert_eq!(check(&h, &ctx()), Err("nickname"));
    }

    #[test]
    fn nickname_with_control_characters_is_refused() {
        for bad in [
            "Bob\nAlice",
            "Bob\u{7f}",
            "Bo\u{1b}[2Jb",
            "Bob\u{85}x",
            "Bo\tb",
        ] {
            let mut h = good();
            h.nickname = bad.into();
            assert_eq!(check(&h, &ctx()), Err("nickname"), "{bad:?}");
        }
        let mut h = good();
        h.nickname = "Jean Pierre".into();
        assert_eq!(check(&h, &ctx()), Ok("Jean Pierre".into()));
    }

    #[test]
    fn nickname_with_bidi_controls_is_refused() {
        for c in ('\u{202a}'..='\u{202e}').chain('\u{2066}'..='\u{2069}') {
            let mut h = good();
            h.nickname = format!("Bo{c}b");
            assert_eq!(check(&h, &ctx()), Err("nickname"), "{c:?}");
        }
        for ok in ["Bo\u{2029}b", "Bo\u{2065}b", "Bo\u{206a}b", "Zoë"] {
            let mut h = good();
            h.nickname = ok.into();
            assert_eq!(check(&h, &ctx()), Ok(ok.into()), "{ok:?}");
        }
    }

    #[test]
    fn packs_order_and_duplicates_do_not_matter() {
        let mut h = good();
        h.packs.reverse();
        h.packs.push(17);
        assert!(check(&h, &ctx()).is_ok());
    }

    #[test]
    fn out_of_range_pack_values_are_refused() {
        for extra in [-1, 0, 256 + 2] {
            let mut h = good();
            h.packs.push(extra);
            assert_eq!(check(&h, &ctx()), Err("packs"), "{extra}");
        }
    }

    #[test]
    fn sha_case_insensitive() {
        let mut h = good();
        h.mod_sha256 = h.mod_sha256.to_uppercase();
        assert!(check(&h, &ctx()).is_ok());
    }
}
