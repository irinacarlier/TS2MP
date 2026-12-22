use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{self, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::auth;
use crate::log;

const VERSION: u32 = 1;
const RECENT: usize = 50;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ban {
    pub key: Option<String>,
    pub ip: Option<IpAddr>,
    pub nickname: String,
    pub reason: String,
    /// `YYYY-MM-DD`, UTC.
    pub date: String,
}

#[derive(Serialize, Deserialize)]
struct BanFile {
    v: u32,
    bans: Vec<Ban>,
}

pub struct Bans {
    path: PathBuf,
    list: Vec<Ban>,
}

impl Bans {
    /// A missing file means no bans.
    pub fn load(path: &Path) -> Result<Bans, String> {
        let fail = |error: String| format!("cannot read {}: {error}", path.display());
        let list = match fs::read_to_string(path) {
            Ok(text) => parse(&text).map_err(fail)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(fail(error.to_string())),
        };
        Ok(Bans {
            path: path.to_path_buf(),
            list,
        })
    }

    /// A ban on the key wins over one on the address.
    pub fn find(&self, key_hex: &str, ip: IpAddr) -> Option<&Ban> {
        self.list
            .iter()
            .find(|ban| ban.key.as_deref() == Some(key_hex))
            .or_else(|| self.list.iter().find(|ban| ban.ip == Some(ip)))
    }

    /// A ban with an address completes the ban on the same key that has none. The ban holds until
    /// the server stops even when the file cannot be written.
    pub fn add(&mut self, ban: Ban) -> Result<(), String> {
        let key_only = self
            .list
            .iter_mut()
            .find(|old| old.ip.is_none() && old.key.is_some() && old.key == ban.key);
        match key_only {
            Some(old) if ban.ip.is_some() => {
                old.ip = ban.ip;
                if !ban.reason.is_empty() {
                    old.reason = ban.reason;
                }
            }
            _ => self.list.push(ban),
        }
        self.write()
    }

    /// Removes and returns every ban with this nickname or key fingerprint, with the outcome of
    /// writing the file; they are removed until the server stops either way.
    pub fn remove(&mut self, nickname_or_fingerprint: &str) -> (Vec<Ban>, Result<(), String>) {
        let wanted = fold(nickname_or_fingerprint);
        let (removed, kept): (Vec<Ban>, Vec<Ban>) =
            std::mem::take(&mut self.list).into_iter().partition(|ban| {
                fold(&ban.nickname) == wanted
                    || ban
                        .key
                        .as_deref()
                        .and_then(auth::parse_key)
                        .is_some_and(|key| auth::fingerprint(&key) == wanted)
            });
        self.list = kept;
        let written = if removed.is_empty() {
            Ok(())
        } else {
            self.write()
        };
        (removed, written)
    }

    pub fn list(&self) -> &[Ban] {
        &self.list
    }

    fn write(&self) -> Result<(), String> {
        save(&self.path, &self.list)
            .map_err(|error| format!("cannot write {}: {error}", self.path.display()))
    }
}

fn parse(text: &str) -> Result<Vec<Ban>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let file: BanFile = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if file.v != VERSION {
        return Err(format!("unsupported version {}", file.v));
    }
    // A ban without key and address, or with a key that does not parse, would never match anyone.
    for (number, ban) in (1..).zip(&file.bans) {
        if ban.key.is_none() && ban.ip.is_none() {
            return Err(format!("ban {number}: needs a key or an ip"));
        }
        if ban
            .key
            .as_deref()
            .is_some_and(|key| auth::parse_key(key).is_none())
        {
            return Err(format!(
                "ban {number}: key must be 64 lowercase hex characters"
            ));
        }
    }
    Ok(file.bans)
}

fn save(path: &Path, list: &[Ban]) -> io::Result<()> {
    let text = serde_json::to_string_pretty(&BanFile {
        v: VERSION,
        bans: list.to_vec(),
    })?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let mut file = File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)
}

fn fold(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The UTC day of a Unix time, as `YYYY-MM-DD`.
pub fn date(unix_secs: u64) -> String {
    log::timestamp(unix_secs)[..10].to_owned()
}

pub fn today() -> String {
    date(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
}

/// The last players seen, newest first, so a host can ban one who has left.
#[derive(Default)]
pub struct RecentPlayers {
    // (key, nickname, ip)
    players: VecDeque<(String, String, IpAddr)>,
}

impl RecentPlayers {
    pub fn note(&mut self, key_hex: &str, nickname: &str, ip: IpAddr) {
        let name = fold(nickname);
        self.players
            .retain(|(key, known, _)| key != key_hex || fold(known) != name);
        self.players
            .push_front((key_hex.to_owned(), nickname.to_owned(), ip));
        self.players.truncate(RECENT);
    }

    /// `(key, nickname, ip)` of the newest player with this nickname.
    pub fn find(&self, nickname: &str) -> Option<(String, String, IpAddr)> {
        let name = fold(nickname);
        self.players
            .iter()
            .find(|(_, known, _)| fold(known) == name)
            .cloned()
    }

    /// Newest first.
    pub fn nicknames(&self) -> Vec<String> {
        self.players
            .iter()
            .map(|(_, nickname, _)| nickname.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::net::IpAddr;

    use ed25519_dalek::SigningKey;
    use sha2::{Digest, Sha256};

    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn key(seed: u8) -> String {
        hex(SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .as_bytes())
    }

    fn fingerprint_of(seed: u8) -> String {
        let public = SigningKey::from_bytes(&[seed; 32]).verifying_key();
        hex(&Sha256::digest(public.as_bytes())[..4])
    }

    fn ip(last: u8) -> IpAddr {
        IpAddr::from([192, 168, 0, last])
    }

    fn ban(seed: u8, nickname: &str) -> Ban {
        Ban {
            key: Some(key(seed)),
            ip: Some(ip(seed)),
            nickname: nickname.into(),
            reason: "griefing".into(),
            date: "2026-12-22".into(),
        }
    }

    #[test]
    fn missing_bans_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bans.json");
        let bans = Bans::load(&path).unwrap();
        assert!(bans.list().is_empty());
        assert!(!path.exists());
    }

    #[test]
    fn broken_bans_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bans.json");
        let shouted = format!(
            r#"{{"v":1,"bans":[{{"key":"{}","nickname":"a","reason":"","date":""}}]}}"#,
            key(1).to_uppercase()
        );
        for text in [
            "",
            "not json",
            r#"{"v":2,"bans":[]}"#,
            r#"{"v":1}"#,
            r#"{"v":1,"bans":[{"kye":"00","nickname":"a","reason":"","date":""}]}"#,
            shouted.as_str(),
            r#"{"v":1,"bans":[{"nickname":"a","reason":"","date":""}]}"#,
            r#"{"v":1,"bans":[{"key":null,"ip":null,"nickname":"a","reason":"","date":""}]}"#,
        ] {
            fs::write(&path, text).unwrap();
            let error = Bans::load(&path).err().expect(text);
            assert!(error.contains("bans.json"), "{error}");
        }
        fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(Bans::load(&path).err().unwrap().contains("bans.json"));
        let error = Bans::load(dir.path()).err().unwrap();
        assert!(error.contains(&dir.path().display().to_string()), "{error}");
    }

    #[test]
    fn a_byte_order_mark_is_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bans.json");
        fs::write(&path, "\u{feff}{\"v\":1,\"bans\":[]}").unwrap();
        assert!(Bans::load(&path).unwrap().list().is_empty());
    }

    #[test]
    fn add_then_reload_finds_by_key_and_by_ip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bans.json");
        let mut bans = Bans::load(&path).unwrap();
        bans.add(ban(1, "Alice")).unwrap();
        bans.add(Ban {
            key: None,
            ..ban(2, "Bob")
        })
        .unwrap();

        let bans = Bans::load(&path).unwrap();
        assert_eq!(bans.find(&key(1), ip(9)).unwrap().nickname, "Alice");
        assert_eq!(bans.find(&key(9), ip(1)).unwrap().nickname, "Alice");
        assert_eq!(bans.find(&key(9), ip(2)).unwrap().nickname, "Bob");
        // The key names the player better than a shared address does.
        assert_eq!(bans.find(&key(1), ip(2)).unwrap().nickname, "Alice");
        assert!(bans.find(&key(9), ip(9)).is_none());
        assert!(bans.find(&key(2), ip(9)).is_none());
    }

    #[test]
    fn remove_by_nickname_and_by_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bans.json");
        let mut bans = Bans::load(&path).unwrap();
        for (seed, nickname) in [(1, "Élodie"), (2, "Bob"), (3, "Carol"), (4, "bob")] {
            bans.add(ban(seed, nickname)).unwrap();
        }

        let mut remove = |who: &str| {
            let (removed, saved) = bans.remove(who);
            saved.unwrap();
            removed
        };
        assert!(remove("nobody").is_empty());
        assert_eq!(remove(" BOB "), [ban(2, "Bob"), ban(4, "bob")]);
        assert_eq!(remove(&fingerprint_of(3).to_uppercase()), [ban(3, "Carol")]);
        assert_eq!(Bans::load(&path).unwrap().list(), [ban(1, "Élodie")]);
        assert_eq!(remove("élodie"), [ban(1, "Élodie")]);
        assert!(Bans::load(&path).unwrap().list().is_empty());
    }

    #[test]
    fn save_is_atomic_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bans.json");
        let tmp = dir.path().join("bans.json.tmp");
        let mut bans = Bans::load(&path).unwrap();
        bans.add(ban(1, "Alice")).unwrap();
        bans.add(Ban {
            ip: None,
            reason: "said \"no\"\n".into(),
            ..ban(2, "Bob")
        })
        .unwrap();
        assert!(!tmp.exists());
        let written = fs::read_to_string(&path).unwrap();
        let json: serde_json::Value = serde_json::from_str(&written).unwrap();
        assert_eq!(json["v"], 1);
        assert_eq!(json["bans"][0]["ip"], "192.168.0.1");
        assert_eq!(Bans::load(&path).unwrap().list(), bans.list());

        // A directory in the way of the temporary file makes the save fail.
        fs::create_dir(&tmp).unwrap();
        let error = bans.add(ban(3, "Carol")).unwrap_err();
        assert!(error.contains("bans.json"), "{error}");
        assert_eq!(bans.find(&key(3), ip(9)), Some(&ban(3, "Carol")));
        let (removed, saved) = bans.remove("Alice");
        assert_eq!(removed, [ban(1, "Alice")]);
        assert!(saved.unwrap_err().contains("bans.json"));
        assert!(bans.find(&key(1), ip(9)).is_none());
        assert_eq!(fs::read_to_string(&path).unwrap(), written);
    }

    #[test]
    fn dates_are_utc_days() {
        for (secs, text) in [
            (0, "1970-01-01"),
            (951_782_400, "2000-02-29"),
            (1_798_761_599, "2026-12-31"),
            (1_798_761_600, "2027-01-01"),
        ] {
            assert_eq!(date(secs), text);
        }
        assert_eq!(today().len(), 10);
    }

    #[test]
    fn recent_players_keeps_50_newest() {
        let mut recent = RecentPlayers::default();
        for n in 0..60 {
            recent.note(&format!("key{n}"), &format!("player{n}"), ip(n));
        }
        assert!(recent.find("player9").is_none());
        assert_eq!(
            recent.find("PLAYER10"),
            Some(("key10".into(), "player10".into(), ip(10)))
        );
        assert_eq!(recent.find("player59").unwrap().0, "key59");
    }

    #[test]
    fn recent_players_answers_with_the_newest_match() {
        let mut recent = RecentPlayers::default();
        recent.note("old", "Sam", ip(1));
        recent.note("new", "sam", ip(2));
        assert_eq!(recent.find("SAM").unwrap().0, "new");
        recent.note("old", "Sam", ip(3));
        assert_eq!(
            recent.find("sam"),
            Some(("old".into(), "Sam".into(), ip(3)))
        );
    }

    #[test]
    fn rejoining_does_not_push_others_out() {
        let mut recent = RecentPlayers::default();
        recent.note("a", "Alice", ip(1));
        for _ in 0..60 {
            recent.note("b", "Bob", ip(2));
        }
        assert!(recent.find("alice").is_some());
    }
}
