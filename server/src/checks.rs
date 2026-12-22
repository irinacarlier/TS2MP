use crate::identity::{ACCEPTED_MOD_SHA256, ACCEPTED_MOD_VERSION};
use crate::protocol::Hello;

const PROTOCOL: i64 = 1;
const NICKNAME_CHARS: std::ops::RangeInclusive<usize> = 3..=20;

pub struct CheckContext {
    pub game_version: String,
    pub expected_packs: Vec<u8>,
    pub dev_mode: bool,
}

/// The trimmed nickname, or the kick reason of the first failed check.
pub fn check_hello(h: &Hello, ctx: &CheckContext) -> Result<String, &'static str> {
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

    fn good() -> Hello {
        Hello {
            protocol: 1,
            nickname: "Bob".into(),
            mod_version: ACCEPTED_MOD_VERSION.into(),
            mod_sha256: ACCEPTED_MOD_SHA256.into(),
            game_version: "1.10.7".into(),
            packs: expected_packs(&[1]).into_iter().map(i64::from).collect(),
            launcher_version: "0.0.2".into(),
            key: String::new(),
            password: String::new(),
        }
    }

    #[test]
    fn good_hello_passes_and_trims() {
        let mut h = good();
        h.nickname = "  Élodie ".into();
        assert_eq!(check_hello(&h, &ctx()), Ok("Élodie".into()));
    }

    #[test]
    fn each_reason_in_order() {
        let mut h = good();
        h.nickname = "ab".into();
        assert_eq!(check_hello(&h, &ctx()), Err("nickname"));
        h.packs.push(1);
        assert_eq!(check_hello(&h, &ctx()), Err("packs"));
        h.game_version = "1.10.8".into();
        assert_eq!(check_hello(&h, &ctx()), Err("game_version"));
        h.mod_sha256 = "00".into();
        assert_eq!(check_hello(&h, &ctx()), Err("mod_version"));
        h.protocol = 2;
        assert_eq!(check_hello(&h, &ctx()), Err("protocol"));

        let mut h = good();
        h.mod_version = "0.0.2".into();
        assert_eq!(check_hello(&h, &ctx()), Err("mod_version"));
    }

    #[test]
    fn dev_mode_skips_sha_only() {
        let mut c = ctx();
        c.dev_mode = true;
        let mut h = good();
        h.mod_sha256 = "00".into();
        assert!(check_hello(&h, &c).is_ok());
        h.mod_version = "9.9.9".into();
        assert_eq!(check_hello(&h, &c), Err("mod_version"));
    }

    #[test]
    fn nickname_length_counts_characters() {
        let mut h = good();
        h.nickname = "é".repeat(20);
        assert!(check_hello(&h, &ctx()).is_ok());
        h.nickname = "é".repeat(21);
        assert_eq!(check_hello(&h, &ctx()), Err("nickname"));
        h.nickname = "🙂🙂🙂".into();
        assert!(check_hello(&h, &ctx()).is_ok());
        h.nickname = "  ab  ".into();
        assert_eq!(check_hello(&h, &ctx()), Err("nickname"));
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
            assert_eq!(check_hello(&h, &ctx()), Err("nickname"), "{bad:?}");
        }
        let mut h = good();
        h.nickname = "Jean Pierre".into();
        assert_eq!(check_hello(&h, &ctx()), Ok("Jean Pierre".into()));
    }

    #[test]
    fn nickname_with_bidi_controls_is_refused() {
        for c in ('\u{202a}'..='\u{202e}').chain('\u{2066}'..='\u{2069}') {
            let mut h = good();
            h.nickname = format!("Bo{c}b");
            assert_eq!(check_hello(&h, &ctx()), Err("nickname"), "{c:?}");
        }
        for ok in ["Bo\u{2029}b", "Bo\u{2065}b", "Bo\u{206a}b", "Zoë"] {
            let mut h = good();
            h.nickname = ok.into();
            assert_eq!(check_hello(&h, &ctx()), Ok(ok.into()), "{ok:?}");
        }
    }

    #[test]
    fn packs_order_and_duplicates_do_not_matter() {
        let mut h = good();
        h.packs.reverse();
        h.packs.push(17);
        assert!(check_hello(&h, &ctx()).is_ok());
    }

    #[test]
    fn out_of_range_pack_values_are_refused() {
        for extra in [-1, 0, 256 + 2] {
            let mut h = good();
            h.packs.push(extra);
            assert_eq!(check_hello(&h, &ctx()), Err("packs"), "{extra}");
        }
    }

    #[test]
    fn sha_case_insensitive() {
        let mut h = good();
        h.mod_sha256 = h.mod_sha256.to_uppercase();
        assert!(check_hello(&h, &ctx()).is_ok());
    }
}
