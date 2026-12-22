use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::auth::Password;
use crate::packs::sanitize_disabled;

const KEYS: [&str; 9] = [
    "name",
    "port",
    "max_players",
    "password",
    "game_version",
    "disabled_packs",
    "neighborhoods",
    "dev_mode",
    "announce",
];

pub const TEMPLATE: &str = "\
# Name shown to players (1-64 characters).
name = TS2MP server

# TCP port of the game.
port = 7777

# Number of player slots (1-64).
max_players = 8

# Password needed to join, at most 64 characters; empty means anyone can join. It travels
# unencrypted: do not reuse a real password.
password =

# Version of Sims2EP9.exe the players must run, such as 1.10.7 (required).
game_version =

# Numbers of the packs turned off, separated by commas. 17 and the kits are always on.
disabled_packs =

# Folder sent to the players, relative to this file or absolute.
neighborhoods = Neighborhoods

# true skips the check of the mod file (test builds only).
dev_mode = false

# true adds this server to the public server list in the launcher, which publishes this
# computer's public IP address.
announce = false
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub name: String,
    pub port: u16,
    pub max_players: usize,
    pub password: Password,
    pub game_version: String,
    pub disabled_packs: Vec<u8>,
    pub neighborhoods: PathBuf,
    pub dev_mode: bool,
    pub announce: bool,
}

pub fn parse(text: &str, base_dir: &Path) -> Result<(Config, Vec<String>), String> {
    let mut warnings = Vec::new();
    let settings = read_settings(text, &mut warnings)?;

    let name = setting(&settings, "name", "TS2MP server", |v| {
        if (1..=64).contains(&v.chars().count()) {
            Ok(v.to_string())
        } else {
            Err("name must be 1-64 characters")
        }
    })?;
    let port = setting(&settings, "port", "7777", |v| {
        v.parse::<u16>()
            .ok()
            .filter(|&n| n != 0)
            .ok_or("port must be 1-65535")
    })?;
    let max_players = setting(&settings, "max_players", "8", |v| {
        v.parse::<usize>()
            .ok()
            .filter(|n| (1..=64).contains(n))
            .ok_or("max_players must be 1-64")
    })?;
    let password = setting(&settings, "password", "", |v| {
        if v.chars().count() <= 64 {
            Ok(Password::from(v))
        } else {
            Err("password must be at most 64 characters")
        }
    })?;
    let game_version = setting(&settings, "game_version", "", |v| {
        if v.is_empty() {
            Err("game_version is required")
        } else if is_version(v) {
            Ok(v.to_string())
        } else {
            Err("game_version must look like 1.10.7")
        }
    })?;
    let disabled = setting(&settings, "disabled_packs", "", |v| {
        if v.is_empty() {
            return Ok(Vec::new());
        }
        v.split(',')
            .map(|n| n.trim().parse::<i64>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "disabled_packs must be numbers separated by commas")
    })?;
    let neighborhoods = setting(&settings, "neighborhoods", "Neighborhoods", |v| {
        if v.is_empty() {
            Err("neighborhoods must not be empty")
        } else {
            Ok(base_dir.join(v))
        }
    })?;
    let dev_mode = setting(&settings, "dev_mode", "false", |v| {
        v.parse::<bool>()
            .map_err(|_| "dev_mode must be true or false")
    })?;
    let announce = setting(&settings, "announce", "false", |v| {
        v.parse::<bool>()
            .map_err(|_| "announce must be true or false")
    })?;

    let (disabled_packs, ignored) = sanitize_disabled(&disabled);
    if !ignored.is_empty() {
        let list: Vec<String> = ignored.iter().map(i64::to_string).collect();
        warnings.push(format!(
            "disabled_packs: ignoring {} (always on or not a pack)",
            list.join(", ")
        ));
    }

    let config = Config {
        name,
        port,
        max_players,
        password,
        game_version,
        disabled_packs,
        neighborhoods,
        dev_mode,
        announce,
    };
    Ok((config, warnings))
}

/// `Ok(None)` means the file was missing and has just been written from `TEMPLATE`.
pub fn load_or_create(path: &Path) -> Result<Option<(Config, Vec<String>)>, String> {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text, path.parent().unwrap_or(Path::new(""))).map(Some),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::File::create_new(path)
            .and_then(|mut file| file.write_all(TEMPLATE.as_bytes()))
            .map(|()| None)
            .map_err(|e| format!("cannot create {}: {e}", path.display())),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            Err(format!("cannot read {}: save it as UTF-8", path.display()))
        }
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

type Settings<'a> = HashMap<&'a str, (usize, &'a str)>;

fn read_settings<'a>(text: &'a str, warnings: &mut Vec<String>) -> Result<Settings<'a>, String> {
    let mut settings = Settings::new();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (number, line) in (1..).zip(text.lines()) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {number}: expected key = value"))?;
        let key = key.trim();
        if !KEYS.contains(&key) {
            // A mistyped `password` line carries the secret after the first word.
            let word = key.split_whitespace().next().unwrap_or_default();
            warnings.push(format!("line {number}: unknown key {word}"));
        } else if settings.insert(key, (number, value.trim())).is_some() {
            warnings.push(format!("line {number}: {key} is set twice, using this one"));
        }
    }
    Ok(settings)
}

fn setting<T>(
    settings: &Settings,
    key: &str,
    default: &str,
    read: impl Fn(&str) -> Result<T, &'static str>,
) -> Result<T, String> {
    match settings.get(key) {
        Some(&(number, value)) => read(value).map_err(|e| format!("line {number}: {e}")),
        None => read(default).map_err(String::from),
    }
}

fn is_version(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(text: &str) -> String {
        parse(text, Path::new(".")).unwrap_err()
    }

    #[test]
    fn minimal_config_uses_defaults() {
        let (c, w) = parse("game_version = 1.10.7\n", Path::new("/srv")).unwrap();
        assert_eq!(
            (
                c.name.as_str(),
                c.port,
                c.max_players,
                c.dev_mode,
                c.announce
            ),
            ("TS2MP server", 7777, 8, false, false)
        );
        assert_eq!(c.game_version, "1.10.7");
        assert!(c.disabled_packs.is_empty());
        assert_eq!(c.neighborhoods, Path::new("/srv").join("Neighborhoods"));
        assert!(w.is_empty());
    }

    #[test]
    fn windows_file_with_bom_crlf_and_comments() {
        let t = "\u{feff}# comment\r\nname =  Quartier des Lilas \r\ngame_version=1.10.7\r\ndisabled_packs = 1, 4\r\n";
        let (c, _) = parse(t, Path::new(".")).unwrap();
        assert_eq!(
            (c.name.as_str(), c.disabled_packs.clone()),
            ("Quartier des Lilas", vec![1, 4])
        );
    }

    #[test]
    fn every_key_is_read() {
        let t = "name = a=b\nport = 65535\nmax_players = 64\ngame_version = 1.0.0\npassword = s3cret\n\
                 disabled_packs =\nneighborhoods = Hoods\ndev_mode = true\nannounce = true\n";
        let (c, w) = parse(t, Path::new("base")).unwrap();
        assert_eq!(
            c,
            Config {
                name: "a=b".into(),
                port: 65535,
                max_players: 64,
                password: "s3cret".into(),
                game_version: "1.0.0".into(),
                disabled_packs: vec![],
                neighborhoods: Path::new("base").join("Hoods"),
                dev_mode: true,
                announce: true,
            }
        );
        assert!(w.is_empty());
    }

    #[test]
    fn absolute_neighborhoods_ignores_base_dir() {
        let dir = std::env::temp_dir();
        let t = format!("game_version = 1.10.7\nneighborhoods = {}\n", dir.display());
        assert_eq!(parse(&t, Path::new("base")).unwrap().0.neighborhoods, dir);
    }

    #[test]
    fn missing_game_version_is_an_error() {
        assert_eq!(error("name = x\n"), "game_version is required");
        assert_eq!(
            error("name = x\ngame_version =\n"),
            "line 2: game_version is required"
        );
    }

    #[test]
    fn bad_values_are_errors() {
        let long_name = format!("name = {}", "é".repeat(65));
        for (line, message) in [
            ("name =", "name must be 1-64 characters"),
            (long_name.as_str(), "name must be 1-64 characters"),
            ("port = 0", "port must be 1-65535"),
            ("port = 65536", "port must be 1-65535"),
            ("max_players = 0", "max_players must be 1-64"),
            ("max_players = 65", "max_players must be 1-64"),
            ("game_version = 1.10", "game_version must look like 1.10.7"),
            (
                "game_version = 1.10.7.1",
                "game_version must look like 1.10.7",
            ),
            ("game_version = 1..7", "game_version must look like 1.10.7"),
            (
                "game_version = 1.+1.7",
                "game_version must look like 1.10.7",
            ),
            (
                "disabled_packs = 1, two",
                "disabled_packs must be numbers separated by commas",
            ),
            (
                "disabled_packs = 1,",
                "disabled_packs must be numbers separated by commas",
            ),
            ("neighborhoods =", "neighborhoods must not be empty"),
            ("dev_mode = yes", "dev_mode must be true or false"),
            ("announce = 1", "announce must be true or false"),
            ("port 7777", "expected key = value"),
        ] {
            let text = format!("# settings\ngame_version = 1.10.7\n{line}\n");
            assert_eq!(error(&text), format!("line 3: {message}"), "{line}");
        }
    }

    #[test]
    fn name_length_counts_characters() {
        let t = format!("game_version = 1.10.7\nname = {}\n", "é".repeat(64));
        assert!(parse(&t, Path::new(".")).is_ok());
    }

    #[test]
    fn password_defaults_to_empty() {
        for t in [
            "game_version = 1.10.7\n",
            "game_version = 1.10.7\npassword =\n",
        ] {
            assert_eq!(parse(t, Path::new(".")).unwrap().0.password, "", "{t}");
        }
    }

    #[test]
    fn password_keeps_inner_spaces_hash_and_equals() {
        let t = "game_version = 1.10.7\n  password = a b#c=d é  \n";
        let (c, w) = parse(t, Path::new(".")).unwrap();
        assert_eq!(c.password, "a b#c=d é");
        assert!(!format!("{c:?}").contains("b#c"));
        assert!(w.is_empty());
    }

    #[test]
    fn password_over_64_chars_is_an_error() {
        let fits = format!("game_version = 1.10.7\npassword = {}\n", "é".repeat(64));
        assert!(parse(&fits, Path::new(".")).is_ok());
        let long = format!("game_version = 1.10.7\npassword = {}\n", "é".repeat(65));
        assert_eq!(
            error(&long),
            "line 2: password must be at most 64 characters"
        );
    }

    #[test]
    fn ignored_packs_and_unknown_keys_warn() {
        let (c, w) = parse(
            "game_version = 1.10.7\ndisabled_packs = 17, 9, 2\ncolour = red\n",
            Path::new("."),
        )
        .unwrap();
        assert_eq!(c.disabled_packs, vec![2]);
        assert_eq!(
            w,
            [
                "line 3: unknown key colour",
                "disabled_packs: ignoring 17, 9 (always on or not a pack)"
            ]
        );
    }

    #[test]
    fn unknown_key_warning_never_echoes_past_the_first_word() {
        let (_, w) = parse(
            "game_version = 1.10.7\npassword ab=cd\n= x\n",
            Path::new("."),
        )
        .unwrap();
        assert_eq!(w, ["line 2: unknown key password", "line 3: unknown key "]);
    }

    #[test]
    fn last_duplicate_wins_with_a_warning() {
        let (c, w) = parse(
            "game_version = 1.10.7\nport = zero\nport = 8000\n",
            Path::new("."),
        )
        .unwrap();
        assert_eq!(c.port, 8000);
        assert_eq!(w, ["line 3: port is set twice, using this one"]);
    }

    #[test]
    fn template_only_lacks_the_game_version() {
        assert!(error(TEMPLATE).ends_with(": game_version is required"));
        let filled = TEMPLATE.replace("game_version =", "game_version = 1.10.7");
        let (c, w) = parse(&filled, Path::new(".")).unwrap();
        assert!(w.is_empty());
        let (defaults, _) = parse("game_version = 1.10.7", Path::new(".")).unwrap();
        assert_eq!(c, defaults);
        for key in KEYS {
            assert!(TEMPLATE.contains(&format!("\n{key} =")), "{key}");
        }
    }

    #[test]
    fn example_file_is_the_template_with_a_version() {
        let example = include_str!("../server.cfg.example");
        parse(example, Path::new(".")).unwrap();
        let filled = TEMPLATE.replace("game_version =", "game_version = 1.10.7");
        assert!(example.lines().eq(filled.lines()));
    }

    #[test]
    fn missing_file_is_created_from_template() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("server.cfg");
        assert!(load_or_create(&p).unwrap().is_none());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), TEMPLATE);
    }

    #[test]
    fn existing_file_is_read_relative_to_its_folder() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("server.cfg");
        std::fs::write(&p, "game_version = 1.10.7\n").unwrap();
        let (c, _) = load_or_create(&p).unwrap().unwrap();
        assert_eq!(c.neighborhoods, d.path().join("Neighborhoods"));
    }

    #[test]
    fn unreadable_file_is_an_error_and_is_kept() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("server.cfg");
        std::fs::write(&p, b"name = \xc9lodie\n").unwrap();
        assert_eq!(
            load_or_create(&p).unwrap_err(),
            format!("cannot read {}: save it as UTF-8", p.display())
        );
        assert_eq!(std::fs::read(&p).unwrap(), b"name = \xc9lodie\n");
    }
}
