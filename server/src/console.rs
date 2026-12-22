use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, BufReader};

use crate::auth;
use crate::bans::{Ban, Bans, RecentPlayers, today};
use crate::log::{self, sanitize_for_log};
use crate::players::{PlayerInfo, PlayerState, Players};

const HELP: [&str; 8] = [
    "list                             show the players",
    "kick <nickname> [text]           disconnect a player",
    "ban <nickname> [reason]          ban a connected or recent player's PC",
    "ban-ip <nickname> [reason]       ban the PC and its IP address",
    "unban <nickname or fingerprint>  lift a ban",
    "bans                             show the bans",
    "stop                             stop the server",
    "help                             show this help",
];

const KICK_USAGE: &str = "Usage: kick <nickname> [text]";
const BAN_USAGE: &str = "Usage: ban <nickname> [reason]";
const BAN_IP_USAGE: &str = "Usage: ban-ip <nickname> [reason]";
const UNBAN_USAGE: &str = "Usage: unban <nickname or fingerprint>";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    List,
    /// What follows `kick`: a nickname, which may contain spaces, then an optional text.
    Kick(String),
    /// What follows `ban`: a nickname, then an optional reason.
    Ban(String),
    BanIp(String),
    Unban(String),
    Bans,
    Stop,
    Help,
    Empty,
    Unknown(String),
}

pub fn parse(line: &str) -> Command {
    let line = line.trim();
    let (word, rest) = line
        .split_once(char::is_whitespace)
        .map_or((line, ""), |(word, rest)| (word, rest.trim_start()));
    match word.to_lowercase().as_str() {
        "" => Command::Empty,
        "list" => Command::List,
        "stop" => Command::Stop,
        "help" => Command::Help,
        "kick" => Command::Kick(rest.to_owned()),
        "ban" => Command::Ban(rest.to_owned()),
        "ban-ip" => Command::BanIp(rest.to_owned()),
        "unban" => Command::Unban(rest.to_owned()),
        "bans" => Command::Bans,
        _ => Command::Unknown(word.to_owned()),
    }
}

/// The connected nickname equal to the longest run of leading words of `args` (case and spacing
/// ignored), and the words after it as the kick text.
pub fn split_kick(args: &str, nicknames: &[String]) -> Option<(String, Option<String>)> {
    let words: Vec<&str> = args.split_whitespace().collect();
    let normal =
        |words: &mut dyn Iterator<Item = &str>| words.collect::<Vec<_>>().join(" ").to_lowercase();
    (1..=words.len()).rev().find_map(|count| {
        let wanted = normal(&mut words[..count].iter().copied());
        let nickname = nicknames
            .iter()
            .find(|nickname| normal(&mut nickname.split_whitespace()) == wanted)?;
        let last = words[count - 1];
        let end = last.as_ptr() as usize - args.as_ptr() as usize + last.len();
        let text = args[end..].trim();
        Some((
            nickname.clone(),
            (!text.is_empty()).then(|| text.to_owned()),
        ))
    })
}

pub fn format_list(players: &[PlayerInfo], max: usize) -> String {
    let mut line = format!("{}/{max} players", players.len());
    let mut separator = ": ";
    for player in players {
        let state = match player.state {
            PlayerState::Playing => "playing".to_owned(),
            PlayerState::Downloading { sent, total } => {
                let percent = sent.saturating_mul(100).checked_div(total).unwrap_or(0);
                format!("downloading {percent}%")
            }
        };
        line.push_str(&format!(
            "{separator}{} ({}, {state})",
            player.nickname,
            player.addr.ip()
        ));
        separator = ", ";
    }
    line
}

/// What the console acts on.
pub struct Console {
    pub players: Players,
    pub max: usize,
    pub bans: Arc<Mutex<Bans>>,
    pub recent_players: Arc<Mutex<RecentPlayers>>,
}

impl Console {
    /// What a command line prints; `None` for `stop` and empty lines. Kicks and bans are done here.
    pub fn execute(&self, line: &str) -> Option<String> {
        Some(match parse(line) {
            Command::List => format_list(&self.players.list(), self.max),
            Command::Kick(args) if args.is_empty() => KICK_USAGE.to_owned(),
            Command::Kick(args) => self.kick(&args),
            Command::Ban(args) if args.is_empty() => BAN_USAGE.to_owned(),
            Command::Ban(args) => self.ban(&args, false),
            Command::BanIp(args) if args.is_empty() => BAN_IP_USAGE.to_owned(),
            Command::BanIp(args) => self.ban(&args, true),
            Command::Unban(args) if args.is_empty() => UNBAN_USAGE.to_owned(),
            Command::Unban(args) => self.unban(&args),
            Command::Bans => self.list_bans(),
            Command::Help => HELP.join("\n"),
            Command::Unknown(word) => format!("Unknown command: {word}. Type help."),
            Command::Stop | Command::Empty => return None,
        })
    }

    fn kick(&self, args: &str) -> String {
        let nicknames: Vec<String> = self
            .players
            .list()
            .into_iter()
            .map(|p| p.nickname)
            .collect();
        let Some((nickname, text)) = split_kick(args, &nicknames) else {
            return format!("No player named {}.", first_word(args));
        };
        if self.players.kick(&nickname, text) {
            format!("{nickname} kicked (admin)")
        } else {
            format!("No player named {nickname}.")
        }
    }

    fn ban(&self, args: &str, with_ip: bool) -> String {
        let Some(((key, nickname, ip), text)) = self.target(args) else {
            return format!("No connected or recent player named {}.", first_word(args));
        };
        let who = format!("{nickname} [{}]", fingerprint(Some(&key)));
        let ip = with_ip.then_some(ip);
        let saved = {
            let mut bans = self.bans();
            let known = bans
                .list()
                .iter()
                .any(|ban| ban.key.as_deref() == Some(&key) && (ip.is_none() || ban.ip == ip));
            if known {
                return format!("{who} is already banned.");
            }
            bans.add(Ban {
                key: Some(key.clone()),
                ip,
                nickname,
                reason: text.clone().unwrap_or_default(),
                date: today(),
            })
        };
        let mut reply = format!("{who} banned");
        if let Some(ip) = ip {
            reply.push_str(&format!(" with IP {ip}"));
        }
        if self.players.kick_key(&key, "banned", text.clone()) {
            reply.push_str(", kicked");
        }
        if let Some(ip) = ip {
            let others = self.players.kick_ip(ip, &key, "banned", text);
            if others > 0 {
                reply.push_str(&format!(", {others} more on this IP kicked"));
            }
        }
        reply.push('.');
        if let Err(error) = saved {
            reply.push_str(&format!(
                "\nWarning: not saved, the ban ends when the server stops: {error}"
            ));
        }
        reply
    }

    /// The connected or recent player whose nickname is the longest run of leading words of
    /// `args`, a connected one first, as `(key, nickname, ip)`, and the words after it.
    fn target(&self, args: &str) -> Option<((String, String, IpAddr), Option<String>)> {
        let connected = self.players.list();
        let recent = self
            .recent_players
            .lock()
            .expect("recent players lock poisoned");
        let nicknames: Vec<String> = connected
            .iter()
            .map(|p| p.nickname.clone())
            .chain(recent.nicknames())
            .collect();
        let (nickname, text) = split_kick(args, &nicknames)?;
        let player = match connected.into_iter().find(|p| p.nickname == nickname) {
            Some(p) => (p.key, p.nickname, p.ip),
            None => recent.find(&nickname)?,
        };
        Some((player, text))
    }

    fn unban(&self, args: &str) -> String {
        let (removed, saved) = self.bans().remove(args);
        if removed.is_empty() {
            return format!("No ban matches {args}.");
        }
        let mut lines: Vec<String> = removed
            .iter()
            .map(|ban| {
                format!(
                    "{} [{}] unbanned.",
                    sanitize_for_log(&ban.nickname),
                    fingerprint(ban.key.as_deref())
                )
            })
            .collect();
        if let Err(error) = saved {
            lines.push(format!(
                "Warning: not saved, the ban comes back when the server restarts: {error}"
            ));
        }
        lines.join("\n")
    }

    fn list_bans(&self) -> String {
        let bans = self.bans();
        let list = bans.list();
        if list.is_empty() {
            return "No bans.".to_owned();
        }
        let plural = if list.len() == 1 { "" } else { "s" };
        let mut lines = vec![format!("{} ban{plural}:", list.len())];
        for ban in list {
            let mut line = format!(
                "{} [{}] {}",
                sanitize_for_log(&ban.nickname),
                fingerprint(ban.key.as_deref()),
                sanitize_for_log(&ban.date)
            );
            if let Some(ip) = ban.ip {
                line.push_str(&format!(" IP {ip}"));
            }
            if !ban.reason.is_empty() {
                line.push_str(&format!(": {}", sanitize_for_log(&ban.reason)));
            }
            lines.push(line);
        }
        lines.join("\n")
    }

    fn bans(&self) -> std::sync::MutexGuard<'_, Bans> {
        self.bans.lock().expect("bans lock poisoned")
    }
}

fn fingerprint(key: Option<&str>) -> String {
    key.and_then(auth::parse_key)
        .map_or_else(|| "-".to_owned(), |key| auth::fingerprint(&key))
}

fn first_word(args: &str) -> &str {
    args.split_whitespace().next().unwrap_or_default()
}

/// Runs the host's commands from standard input. Returns on `stop` only: once the input is
/// closed or unreadable, the server runs without a console.
pub async fn run(console: Console) {
    let mut lines = BufReader::new(tokio::io::stdin()).split(b'\n');
    while let Ok(Some(bytes)) = lines.next_segment().await {
        let line = String::from_utf8_lossy(&bytes);
        if parse(&line) == Command::Stop {
            return;
        }
        if let Some(text) = console.execute(&line) {
            text.lines().for_each(log::line);
        }
    }
    std::future::pending::<()>().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::players::{Control, PlayerId, PlayerState};
    use ed25519_dalek::SigningKey;
    use std::net::SocketAddr;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    fn player(nickname: &str, ip: [u8; 4], state: PlayerState) -> PlayerInfo {
        PlayerInfo {
            nickname: nickname.into(),
            addr: SocketAddr::from((ip, 50000)),
            ip: ip.into(),
            key: String::new(),
            state,
        }
    }

    #[test]
    fn parse_commands() {
        assert_eq!(parse("  list "), Command::List);
        assert_eq!(
            parse("kick Élodie stop cheating"),
            Command::Kick("Élodie stop cheating".into())
        );
        assert_eq!(parse("Kick\tBob  "), Command::Kick("Bob".into()));
        assert_eq!(parse("kick"), Command::Kick(String::new()));
        assert_eq!(parse(" kick   "), Command::Kick(String::new()));
        assert_eq!(parse("STOP"), Command::Stop);
        assert_eq!(parse("Help"), Command::Help);
        assert_eq!(parse("dance now"), Command::Unknown("dance".into()));
        assert_eq!(parse(""), Command::Empty);
        assert_eq!(parse("   "), Command::Empty);
    }

    #[test]
    fn kick_matches_the_longest_connected_nickname() {
        let names: Vec<String> = ["Jean Pierre", "Jean", "Bob", "Marie  Claire"]
            .map(String::from)
            .into();
        let split = |args| split_kick(args, &names);
        assert_eq!(
            split("jean pierre go away"),
            Some(("Jean Pierre".into(), Some("go away".into())))
        );
        assert_eq!(split("JEAN\tPIERRE"), Some(("Jean Pierre".into(), None)));
        assert_eq!(
            split("Jean  paul is here"),
            Some(("Jean".into(), Some("paul is here".into())))
        );
        assert_eq!(
            split("marie claire  see  you "),
            Some(("Marie  Claire".into(), Some("see  you".into())))
        );
        assert_eq!(split("Bob"), Some(("Bob".into(), None)));
        assert_eq!(split("Alice hi"), None);
        assert_eq!(split("Pierre"), None);
    }

    #[test]
    fn list_format() {
        let players = [
            player("Élodie", [192, 168, 1, 12], PlayerState::Playing),
            player(
                "Bob",
                [192, 168, 1, 20],
                PlayerState::Downloading {
                    sent: 41,
                    total: 100,
                },
            ),
        ];
        assert_eq!(
            format_list(&players, 8),
            "2/8 players: Élodie (192.168.1.12, playing), Bob (192.168.1.20, downloading 41%)"
        );
        assert_eq!(format_list(&[], 8), "0/8 players");
    }

    #[test]
    fn download_percent_before_and_at_the_end() {
        let at = |sent, total| {
            format_list(
                &[player(
                    "Bob",
                    [10, 0, 0, 1],
                    PlayerState::Downloading { sent, total },
                )],
                1,
            )
        };
        assert_eq!(at(0, 0), "1/1 players: Bob (10.0.0.1, downloading 0%)");
        assert_eq!(at(199, 200), "1/1 players: Bob (10.0.0.1, downloading 99%)");
        assert_eq!(
            at(200, 200),
            "1/1 players: Bob (10.0.0.1, downloading 100%)"
        );
    }

    #[test]
    fn replies_to_commands() {
        let (console, _dir) = console();
        let players = &console.players;
        let (control, mut kicks) = unbounded_channel();
        players
            .admit("Bob", SocketAddr::from(([10, 0, 0, 1], 1)), "k1", control)
            .unwrap();
        let reply = |line| console.execute(line);
        assert_eq!(
            reply("list").unwrap(),
            "1/8 players: Bob (10.0.0.1, downloading 0%)"
        );
        assert_eq!(reply("kick Alice").unwrap(), "No player named Alice.");
        assert_eq!(reply("kick").unwrap(), "Usage: kick <nickname> [text]");
        assert_eq!(reply("kick bob go away").unwrap(), "Bob kicked (admin)");
        assert_eq!(
            kicks.try_recv().unwrap(),
            Control::Kick {
                reason: "admin".into(),
                text: Some("go away".into())
            }
        );
        let (control, mut kicks) = unbounded_channel();
        players
            .admit(
                "Jean Pierre",
                SocketAddr::from(([10, 0, 0, 2], 1)),
                "k2",
                control,
            )
            .unwrap();
        assert_eq!(
            reply("kick jean pierre bye").unwrap(),
            "Jean Pierre kicked (admin)"
        );
        assert_eq!(
            kicks.try_recv().unwrap(),
            Control::Kick {
                reason: "admin".into(),
                text: Some("bye".into())
            }
        );
        assert_eq!(
            reply("Dance").unwrap(),
            "Unknown command: Dance. Type help."
        );
        let help = reply("help").unwrap();
        for command in ["list", "kick <nickname> [text]", "stop"] {
            assert!(help.contains(command), "{help}");
        }
        assert_eq!(reply(""), None);
        assert_eq!(reply("stop"), None);
    }

    fn key_hex(seed: u8) -> String {
        SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .as_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn fp(seed: u8) -> String {
        auth::fingerprint(&auth::parse_key(&key_hex(seed)).unwrap())
    }

    fn console() -> (Console, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let bans = Bans::load(&dir.path().join("bans.json")).unwrap();
        let console = Console {
            players: Players::new(8),
            max: 8,
            bans: Arc::new(Mutex::new(bans)),
            recent_players: Arc::default(),
        };
        (console, dir)
    }

    /// Admits a player as a session does.
    fn join(
        console: &Console,
        nickname: &str,
        seed: u8,
        last: u8,
    ) -> (PlayerId, UnboundedReceiver<Control>) {
        let (control, kicks) = unbounded_channel();
        let ip = IpAddr::from([10, 0, 0, last]);
        let id = console
            .players
            .admit(
                nickname,
                SocketAddr::new(ip, 50000),
                &key_hex(seed),
                control,
            )
            .unwrap();
        console
            .recent_players
            .lock()
            .unwrap()
            .note(&key_hex(seed), nickname, ip);
        (id, kicks)
    }

    fn bans_of(console: &Console) -> Vec<Ban> {
        console.bans.lock().unwrap().list().to_vec()
    }

    fn run(console: &Console, line: &str) -> String {
        console.execute(line).unwrap()
    }

    #[test]
    fn parse_ban_commands() {
        assert_eq!(parse("ban Bob go"), Command::Ban("Bob go".into()));
        assert_eq!(parse("BAN-IP Bob"), Command::BanIp("Bob".into()));
        assert_eq!(parse("unban  1a2b3c4d "), Command::Unban("1a2b3c4d".into()));
        assert_eq!(parse("bans"), Command::Bans);
        assert_eq!(parse("ban"), Command::Ban(String::new()));
    }

    #[test]
    fn ban_kicks_a_connected_player() {
        let (console, _dir) = console();
        let (_, mut kicks) = join(&console, "Jean Pierre", 1, 1);
        assert_eq!(
            run(&console, "ban jean  pierre stop griefing"),
            format!("Jean Pierre [{}] banned, kicked.", fp(1))
        );
        assert_eq!(
            kicks.try_recv().unwrap(),
            Control::Kick {
                reason: "banned".into(),
                text: Some("stop griefing".into())
            }
        );
        assert_eq!(
            bans_of(&console),
            [Ban {
                key: Some(key_hex(1)),
                ip: None,
                nickname: "Jean Pierre".into(),
                reason: "stop griefing".into(),
                date: today(),
            }]
        );

        let (_, mut kicks) = join(&console, "Bob", 2, 2);
        run(&console, "ban Bob");
        assert_eq!(
            kicks.try_recv().unwrap(),
            Control::Kick {
                reason: "banned".into(),
                text: None
            }
        );
        assert_eq!(bans_of(&console)[1].reason, "");
    }

    #[test]
    fn ban_finds_a_recent_player_who_left() {
        let (console, _dir) = console();
        let (id, _kicks) = join(&console, "Carol Ann", 3, 3);
        console.players.remove(id);
        assert_eq!(
            run(&console, "ban carol ann afk"),
            format!("Carol Ann [{}] banned.", fp(3))
        );
        let bans = bans_of(&console);
        assert_eq!(bans[0].key, Some(key_hex(3)));
        assert_eq!(bans[0].reason, "afk");
        assert_eq!(
            run(&console, "ban Carol Ann"),
            format!("Carol Ann [{}] is already banned.", fp(3))
        );
        assert_eq!(bans_of(&console).len(), 1);
    }

    #[test]
    fn ban_ip_stores_key_and_ip() {
        let (console, _dir) = console();
        let (_, mut kicks) = join(&console, "Bob", 2, 7);
        assert_eq!(
            run(&console, "ban-ip bob spam"),
            format!("Bob [{}] banned with IP 10.0.0.7, kicked.", fp(2))
        );
        assert!(kicks.try_recv().is_ok());
        let ban = &bans_of(&console)[0];
        assert_eq!(ban.key, Some(key_hex(2)));
        assert_eq!(ban.ip, Some(IpAddr::from([10, 0, 0, 7])));
        assert_eq!(ban.reason, "spam");
    }

    #[test]
    fn ban_ip_kicks_everyone_else_on_the_address() {
        let (console, _dir) = console();
        let (_, mut bob) = join(&console, "Bob", 2, 7);
        let (_, mut carol) = join(&console, "Carol", 3, 7);
        let (_, mut dan) = join(&console, "Dan", 4, 8);
        assert_eq!(
            run(&console, "ban-ip Bob spam"),
            format!(
                "Bob [{}] banned with IP 10.0.0.7, kicked, 1 more on this IP kicked.",
                fp(2)
            )
        );
        let banned = Control::Kick {
            reason: "banned".into(),
            text: Some("spam".into()),
        };
        assert_eq!(bob.try_recv().unwrap(), banned);
        assert!(bob.try_recv().is_err());
        assert_eq!(carol.try_recv().unwrap(), banned);
        assert!(dan.try_recv().is_err());
    }

    #[test]
    fn ban_leaves_others_on_the_address() {
        let (console, _dir) = console();
        join(&console, "Bob", 2, 7);
        let (_, mut carol) = join(&console, "Carol", 3, 7);
        run(&console, "ban Bob");
        assert!(carol.try_recv().is_err());
    }

    #[test]
    fn ban_ip_after_ban_upgrades_the_entry() {
        let (console, dir) = console();
        join(&console, "Bob", 2, 7);
        run(&console, "ban Bob griefing");
        assert_eq!(
            run(&console, "ban-ip Bob"),
            format!("Bob [{}] banned with IP 10.0.0.7, kicked.", fp(2))
        );
        let expected = [Ban {
            key: Some(key_hex(2)),
            ip: Some(IpAddr::from([10, 0, 0, 7])),
            nickname: "Bob".into(),
            reason: "griefing".into(),
            date: today(),
        }];
        assert_eq!(bans_of(&console), expected);
        let saved = Bans::load(&dir.path().join("bans.json")).unwrap();
        assert_eq!(saved.list(), expected);
        assert_eq!(
            run(&console, "ban Bob"),
            format!("Bob [{}] is already banned.", fp(2))
        );
    }

    #[test]
    fn unban_by_nickname_and_by_fingerprint() {
        let (console, dir) = console();
        join(&console, "Bob", 2, 2);
        join(&console, "Carol", 3, 3);
        run(&console, "ban Bob");
        run(&console, "ban-ip Carol");
        assert_eq!(
            run(&console, "unban BOB"),
            format!("Bob [{}] unbanned.", fp(2))
        );
        assert_eq!(
            run(&console, &format!("unban {}", fp(3).to_uppercase())),
            format!("Carol [{}] unbanned.", fp(3))
        );
        assert_eq!(run(&console, "unban Bob"), "No ban matches Bob.");
        assert!(bans_of(&console).is_empty());
        let saved = Bans::load(&dir.path().join("bans.json")).unwrap();
        assert!(saved.list().is_empty());
    }

    #[test]
    fn bans_lists_nickname_fingerprint_date_reason_ip() {
        let (console, _dir) = console();
        assert_eq!(run(&console, "bans"), "No bans.");
        join(&console, "Bob", 2, 7);
        join(&console, "Carol", 3, 3);
        run(&console, "ban-ip Bob griefing");
        run(&console, "ban Carol");
        console
            .bans
            .lock()
            .unwrap()
            .add(Ban {
                key: None,
                ip: Some(IpAddr::from([10, 0, 0, 9])),
                nickname: "Dan".into(),
                reason: "bot".into(),
                date: "2026-12-01".into(),
            })
            .unwrap();
        assert_eq!(
            run(&console, "bans"),
            format!(
                "3 bans:\nBob [{}] {} IP 10.0.0.7: griefing\nCarol [{}] {}\nDan [-] 2026-12-01 IP 10.0.0.9: bot",
                fp(2),
                today(),
                fp(3),
                today()
            )
        );
    }

    #[test]
    fn ban_unknown_nickname_says_so() {
        let (console, _dir) = console();
        join(&console, "Bob", 2, 2);
        assert_eq!(
            run(&console, "ban Alice be nice"),
            "No connected or recent player named Alice."
        );
        assert_eq!(
            run(&console, "ban-ip Alice"),
            "No connected or recent player named Alice."
        );
        assert!(bans_of(&console).is_empty());
    }

    #[test]
    fn ban_commands_without_arguments_show_usage() {
        let (console, _dir) = console();
        assert_eq!(run(&console, "ban"), "Usage: ban <nickname> [reason]");
        assert_eq!(
            run(&console, "ban-ip "),
            "Usage: ban-ip <nickname> [reason]"
        );
        assert_eq!(
            run(&console, "unban"),
            "Usage: unban <nickname or fingerprint>"
        );
    }

    #[test]
    fn help_lists_the_ban_commands() {
        let (console, _dir) = console();
        let help = run(&console, "help");
        for command in [
            "ban <nickname> [reason]",
            "ban-ip <nickname> [reason]",
            "unban <nickname or fingerprint>",
            "bans ",
        ] {
            assert!(help.contains(command), "{help}");
        }
    }

    #[test]
    fn a_ban_that_cannot_be_saved_holds_for_this_run() {
        let (console, dir) = console();
        std::fs::create_dir(dir.path().join("bans.json.tmp")).unwrap();
        let (_, mut kicks) = join(&console, "Bob", 2, 2);
        let reply = run(&console, "ban Bob");
        let (first, warning) = reply.split_once('\n').unwrap();
        assert_eq!(first, format!("Bob [{}] banned, kicked.", fp(2)));
        assert!(
            warning.starts_with("Warning: not saved, the ban ends when the server stops: "),
            "{warning}"
        );
        assert!(warning.contains("bans.json"), "{warning}");
        assert!(kicks.try_recv().is_ok());
        let ip = IpAddr::from([10, 0, 0, 2]);
        assert!(console.bans.lock().unwrap().find(&key_hex(2), ip).is_some());

        let reply = run(&console, "unban Bob");
        let (first, warning) = reply.split_once('\n').unwrap();
        assert_eq!(first, format!("Bob [{}] unbanned.", fp(2)));
        assert!(
            warning
                .starts_with("Warning: not saved, the ban comes back when the server restarts: "),
            "{warning}"
        );
        assert!(console.bans.lock().unwrap().find(&key_hex(2), ip).is_none());
    }
}
