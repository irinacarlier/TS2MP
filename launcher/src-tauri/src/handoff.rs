use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const HANDOFF_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Handoff {
    pub v: u32,
    pub server: String,
    pub nickname: String,
    pub disabled_packs: Vec<u8>,
    pub launcher_version: String,
    /// Server password typed by the player; left out of the file when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
}

/// Next to settings.json, outside the install folder that the uninstaller owns.
pub fn handoff_path() -> PathBuf {
    crate::settings::settings_path().with_file_name("handoff.json")
}

pub fn write_handoff(path: &Path, h: &Handoff) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(h)?)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(server: &str) -> Handoff {
        Handoff {
            v: HANDOFF_VERSION,
            server: server.into(),
            nickname: "Élodie".into(),
            disabled_packs: vec![1, 4],
            launcher_version: "0.1.0".into(),
            password: String::new(),
        }
    }

    #[test]
    fn write_handoff_creates_parent_dir_and_valid_json() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("a").join("b").join("handoff.json");
        write_handoff(&path, &sample("192.168.1.10:7777")).unwrap();
        let back: Handoff = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back, sample("192.168.1.10:7777"));
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn write_handoff_overwrites_previous() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("handoff.json");
        write_handoff(&path, &sample("a:1")).unwrap();
        write_handoff(&path, &sample("b:2")).unwrap();
        let back: Handoff = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back.server, "b:2");
    }

    #[test]
    fn handoff_json_has_exact_keys() {
        let value = serde_json::to_value(sample("a:1")).unwrap();
        let mut keys: Vec<&str> = value.as_object().unwrap().keys().map(|k| k.as_str()).collect();
        keys.sort();
        assert_eq!(keys, ["disabled_packs", "launcher_version", "nickname", "server", "v"]);
    }

    #[test]
    fn handoff_json_carries_password_when_set() {
        let h = Handoff {
            password: "un mot # de=passe é".into(),
            ..sample("a:1")
        };
        let value = serde_json::to_value(&h).unwrap();
        assert_eq!(value["password"], "un mot # de=passe é");
        assert_eq!(value["v"], 1);
    }

    #[test]
    fn handoff_path_sits_next_to_settings_not_in_install_folder() {
        let p = handoff_path();
        assert_eq!(p.parent(), crate::settings::settings_path().parent(), "{p:?}");
        assert!(!p.starts_with(std::env::var("LOCALAPPDATA").unwrap()));
    }
}
