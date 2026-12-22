use tokio::io::{AsyncBufReadExt, BufReader};

use crate::log;
use crate::players::{PlayerInfo, PlayerState, Players};

const HELP: [&str; 4] = [
    "list                      show the players",
    "kick <nickname> [text]    disconnect a player",
    "stop                      stop the server",
    "help                      show this help",
];

const KICK_USAGE: &str = "Usage: kick <nickname> [text]";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    List,
    /// What follows `kick`: a nickname, which may contain spaces, then an optional text.
    Kick(String),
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

/// What a command prints; `None` for `stop` and empty lines. Kicks are done here.
fn reply(command: Command, players: &Players, max: usize) -> Option<String> {
    Some(match command {
        Command::List => format_list(&players.list(), max),
        Command::Kick(args) if args.is_empty() => KICK_USAGE.to_owned(),
        Command::Kick(args) => {
            let nicknames: Vec<String> = players.list().into_iter().map(|p| p.nickname).collect();
            let Some((nickname, text)) = split_kick(&args, &nicknames) else {
                let first = args.split_whitespace().next().unwrap_or_default();
                return Some(format!("No player named {first}."));
            };
            if players.kick(&nickname, text) {
                format!("{nickname} kicked (admin)")
            } else {
                format!("No player named {nickname}.")
            }
        }
        Command::Help => HELP.join("\n"),
        Command::Unknown(word) => format!("Unknown command: {word}. Type help."),
        Command::Stop | Command::Empty => return None,
    })
}

/// Runs the host's commands from standard input. Returns on `stop` only: once the input is
/// closed or unreadable, the server runs without a console.
pub async fn run(players: Players, max: usize) {
    let mut lines = BufReader::new(tokio::io::stdin()).split(b'\n');
    while let Ok(Some(bytes)) = lines.next_segment().await {
        let command = parse(&String::from_utf8_lossy(&bytes));
        if command == Command::Stop {
            return;
        }
        if let Some(text) = reply(command, &players, max) {
            text.lines().for_each(log::line);
        }
    }
    std::future::pending::<()>().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::players::{Control, PlayerState};
    use std::net::SocketAddr;
    use tokio::sync::mpsc::unbounded_channel;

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
        let players = Players::new(8);
        let (control, mut kicks) = unbounded_channel();
        players
            .admit("Bob", SocketAddr::from(([10, 0, 0, 1], 1)), "k1", control)
            .unwrap();
        let reply = |line| reply(parse(line), &players, 8);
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
}
