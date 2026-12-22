use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::mpsc::UnboundedSender;

pub type PlayerId = u64;

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerState {
    Downloading { sent: u64, total: u64 },
    Playing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Kick {
        reason: String,
        text: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerInfo {
    pub nickname: String,
    pub addr: SocketAddr,
    pub ip: IpAddr,
    /// The public key, as lowercase hex.
    pub key: String,
    pub state: PlayerState,
}

struct Player {
    id: PlayerId,
    info: PlayerInfo,
    control: UnboundedSender<Control>,
}

impl Player {
    fn is_named(&self, nickname: &str) -> bool {
        self.info.nickname.trim().to_lowercase() == nickname.trim().to_lowercase()
    }

    fn kick(&self, reason: &str, text: Option<String>) {
        let _ = self.control.send(Control::Kick {
            reason: reason.to_owned(),
            text,
        });
    }
}

#[derive(Default)]
struct Roster {
    last_id: PlayerId,
    // In admission order.
    players: Vec<Player>,
}

/// Shared by every clone. A player stays until its session calls `remove`, even once kicked.
#[derive(Clone)]
pub struct Players {
    max: usize,
    roster: Arc<Mutex<Roster>>,
}

impl Players {
    pub fn new(max: usize) -> Self {
        Self {
            max,
            roster: Arc::default(),
        }
    }

    /// Refused with `nickname` when the nickname, or the key, is already connected.
    pub fn admit(
        &self,
        nickname: &str,
        addr: SocketAddr,
        key: &str,
        control: UnboundedSender<Control>,
    ) -> Result<PlayerId, &'static str> {
        let mut roster = self.roster();
        if roster
            .players
            .iter()
            .any(|p| p.is_named(nickname) || p.info.key == key)
        {
            return Err("nickname");
        }
        if roster.players.len() >= self.max {
            return Err("full");
        }
        roster.last_id += 1;
        let id = roster.last_id;
        let state = PlayerState::Downloading { sent: 0, total: 0 };
        let info = PlayerInfo {
            nickname: nickname.to_owned(),
            addr,
            ip: addr.ip(),
            key: key.to_owned(),
            state,
        };
        roster.players.push(Player { id, info, control });
        Ok(id)
    }

    pub fn remove(&self, id: PlayerId) {
        self.roster().players.retain(|p| p.id != id);
    }

    pub fn set_state(&self, id: PlayerId, s: PlayerState) {
        if let Some(player) = self.roster().players.iter_mut().find(|p| p.id == id) {
            player.info.state = s;
        }
    }

    pub fn count(&self) -> usize {
        self.roster().players.len()
    }

    pub fn list(&self) -> Vec<PlayerInfo> {
        self.roster()
            .players
            .iter()
            .map(|p| p.info.clone())
            .collect()
    }

    pub fn kick(&self, nickname: &str, text: Option<String>) -> bool {
        let roster = self.roster();
        let found = roster.players.iter().find(|p| p.is_named(nickname));
        if let Some(player) = found {
            player.kick("admin", text);
        }
        found.is_some()
    }

    pub fn find_by_key(&self, key: &str) -> Option<PlayerInfo> {
        self.roster()
            .players
            .iter()
            .find(|p| p.info.key == key)
            .map(|p| p.info.clone())
    }

    pub fn kick_key(&self, key: &str, reason: &str, text: Option<String>) -> bool {
        let roster = self.roster();
        let found = roster.players.iter().find(|p| p.info.key == key);
        if let Some(player) = found {
            player.kick(reason, text);
        }
        found.is_some()
    }

    /// Kicks every player on `ip` but the one with `except_key`, and returns how many.
    pub fn kick_ip(
        &self,
        ip: IpAddr,
        except_key: &str,
        reason: &str,
        text: Option<String>,
    ) -> usize {
        let roster = self.roster();
        let others = roster
            .players
            .iter()
            .filter(|p| p.info.ip == ip && p.info.key != except_key);
        others.inspect(|p| p.kick(reason, text.clone())).count()
    }

    pub fn kick_all(&self, reason: &str) {
        for player in &self.roster().players {
            player.kick(reason, None);
        }
    }

    fn roster(&self) -> MutexGuard<'_, Roster> {
        self.roster.lock().expect("player list lock poisoned")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    fn addr() -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], 5000))
    }

    fn tx() -> UnboundedSender<Control> {
        unbounded_channel().0
    }

    fn fresh_key() -> String {
        static LAST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        format!(
            "key{}",
            LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        )
    }

    #[test]
    fn same_key_twice_is_refused_as_nickname() {
        let p = Players::new(4);
        p.admit("Bob", addr(), "k1", tx()).unwrap();
        assert_eq!(p.admit("Alice", addr(), "k1", tx()), Err("nickname"));
        assert_eq!(p.count(), 1);
        p.admit("Alice", addr(), "k2", tx()).unwrap();
    }

    #[test]
    fn find_and_kick_by_key() {
        let p = Players::new(4);
        let (t, mut r) = unbounded_channel();
        p.admit("Bob", addr(), "k1", t).unwrap();
        assert_eq!(p.find_by_key("k1").unwrap().nickname, "Bob");
        assert!(p.find_by_key("k2").is_none());
        assert!(p.kick_key("k1", "banned", Some("griefing".into())));
        assert_eq!(kick_of(&mut r), ("banned".into(), Some("griefing".into())));
        assert!(!p.kick_key("k2", "banned", None));
    }

    fn kick_of(r: &mut UnboundedReceiver<Control>) -> (String, Option<String>) {
        let Control::Kick { reason, text } = r.try_recv().unwrap();
        (reason, text)
    }

    #[test]
    fn duplicate_nickname_ignores_case_then_full() {
        let p = Players::new(2);
        p.admit("Élodie", addr(), &fresh_key(), tx()).unwrap();
        assert_eq!(
            p.admit("élodie", addr(), &fresh_key(), tx()),
            Err("nickname")
        );
        p.admit("Bob", addr(), &fresh_key(), tx()).unwrap();
        assert_eq!(p.admit("Carol", addr(), &fresh_key(), tx()), Err("full"));
        assert_eq!(p.admit("BOB", addr(), &fresh_key(), tx()), Err("nickname"));
    }

    #[test]
    fn remove_frees_slot_and_name() {
        let p = Players::new(1);
        let id = p.admit("Bob", addr(), &fresh_key(), tx()).unwrap();
        assert_eq!(id, 1);
        p.remove(id);
        assert_eq!(p.count(), 0);
        assert_eq!(p.admit("bob", addr(), &fresh_key(), tx()), Ok(2));
    }

    #[test]
    fn list_is_ordered_and_follows_state_across_clones() {
        let p = Players::new(4);
        let bob = p.admit("Bob", addr(), "kb", tx()).unwrap();
        p.clone().admit("Alice", addr(), "ka", tx()).unwrap();
        p.set_state(bob, PlayerState::Playing);
        p.set_state(99, PlayerState::Playing);
        p.remove(99);
        assert_eq!(p.count(), 2);
        assert_eq!(
            p.list(),
            vec![
                PlayerInfo {
                    nickname: "Bob".into(),
                    addr: addr(),
                    ip: addr().ip(),
                    key: "kb".into(),
                    state: PlayerState::Playing
                },
                PlayerInfo {
                    nickname: "Alice".into(),
                    addr: addr(),
                    ip: addr().ip(),
                    key: "ka".into(),
                    state: PlayerState::Downloading { sent: 0, total: 0 },
                },
            ]
        );
    }

    #[test]
    fn kick_sends_control() {
        let p = Players::new(4);
        let (t, mut r) = unbounded_channel();
        p.admit("Bob", addr(), &fresh_key(), t).unwrap();
        assert!(p.kick("BOB", Some("bye".into())));
        assert_eq!(kick_of(&mut r), ("admin".into(), Some("bye".into())));
        assert!(!p.kick("nobody", None));
        assert_eq!(p.count(), 1);
    }

    #[test]
    fn kick_all_reaches_everyone_even_past_a_closed_session() {
        let p = Players::new(4);
        p.admit("Gone", addr(), &fresh_key(), tx()).unwrap();
        let (t, mut r) = unbounded_channel();
        p.admit("Bob", addr(), &fresh_key(), t).unwrap();
        p.kick_all("shutdown");
        assert_eq!(kick_of(&mut r), ("shutdown".into(), None));
        assert!(p.kick("gone", None));
        assert_eq!(p.count(), 2);
    }
}
