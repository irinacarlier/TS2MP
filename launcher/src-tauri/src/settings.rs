use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub nickname: String,
    pub language: String,
    pub game_dir: Option<PathBuf>,
    pub favorites: Vec<String>,
    pub no_confirm: Vec<String>,
    /// Last direct-connect addresses that answered, newest first.
    pub recent_hosts: Vec<String>,
    /// Remembered server passwords, by server address.
    pub passwords: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            nickname: String::new(),
            language: "en".into(),
            game_dir: None,
            favorites: Vec::new(),
            no_confirm: Vec::new(),
            recent_hosts: Vec::new(),
            passwords: BTreeMap::new(),
        }
    }
}

pub fn settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("TS2MP").join("settings.json")
}

pub fn load(path: &Path) -> Settings {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, s: &Settings) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    std::fs::rename(&tmp, path)
}

pub const NICKNAME_MIN: usize = 3;
pub const NICKNAME_MAX: usize = 20;

pub fn validate_nickname(n: &str) -> bool {
    (NICKNAME_MIN..=NICKNAME_MAX).contains(&n.trim().chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_missing_file_gives_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let s = load(&tmp.path().join("settings.json"));
        assert_eq!(s.language, "en");
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn load_corrupt_file_gives_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("settings.json");
        std::fs::write(&p, "{not json").unwrap();
        assert_eq!(load(&p), Settings::default());
    }

    #[test]
    fn load_partial_file_keeps_known_fields() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("settings.json");
        std::fs::write(&p, r#"{"nickname":"Bob","language":"en"}"#).unwrap();
        let s = load(&p);
        assert_eq!((s.nickname.as_str(), s.language.as_str()), ("Bob", "en"));
    }

    #[test]
    fn load_ignores_removed_update_checkboxes() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("settings.json");
        std::fs::write(&p, r#"{"nickname":"Bob","check_updates_on_start":false,"include_prereleases":true}"#).unwrap();
        assert_eq!(load(&p).nickname, "Bob");
    }

    #[test]
    fn save_then_load_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("sub").join("settings.json");
        let s = Settings {
            nickname: "Élodie".into(),
            language: "en".into(),
            game_dir: Some(PathBuf::from(r"D:\Games\TS2")),
            favorites: vec!["a:1".into()],
            no_confirm: vec!["b:2".into()],
            recent_hosts: vec!["c:3".into()],
            passwords: BTreeMap::from([("d:4".into(), "secret".into())]),
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p), s);
    }

    #[test]
    fn validate_nickname_bounds() {
        assert!(!validate_nickname("ab"));
        assert!(validate_nickname("abc"));
        assert!(validate_nickname(&"a".repeat(20)));
        assert!(!validate_nickname(&"a".repeat(21)));
        assert!(validate_nickname("Élodie"));
        assert!(validate_nickname(&"é".repeat(20)));
        assert!(!validate_nickname("  ab  "));
    }

    #[test]
    fn settings_path_is_in_appdata() {
        let p = settings_path();
        assert!(p.ends_with(r"TS2MP\settings.json"), "{p:?}");
        assert!(p.starts_with(std::env::var("APPDATA").unwrap()));
    }
}
