use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::net::UdpSocket;
use tokio::sync::watch;

use crate::session;

// docs/protocole-decouverte.md: the launcher always asks this port.
pub const PORT: u16 = 47777;
const MAX_DATAGRAM: usize = 2048;
const PROTOCOL: i64 = 1;
const RECEIVE_RETRY: Duration = Duration::from_millis(100);
const REPLIES_PER_WINDOW: u32 = 5;
const TOTAL_REPLIES_PER_WINDOW: u32 = 200;
const WINDOW: Duration = Duration::from_secs(1);
const TRACKED_ADDRESSES: usize = 4096;

/// Replies sent to each address in its current one-second window.
#[derive(Default)]
struct ReplyLimit {
    windows: HashMap<IpAddr, (Instant, u32)>,
}

impl ReplyLimit {
    fn allow(&mut self, ip: IpAddr, now: Instant) -> bool {
        if self.windows.len() >= TRACKED_ADDRESSES && !self.windows.contains_key(&ip) {
            self.windows
                .retain(|_, (start, _)| now.saturating_duration_since(*start) < WINDOW);
            if self.windows.len() >= TRACKED_ADDRESSES {
                return false;
            }
        }
        let (start, sent) = self.windows.entry(ip).or_insert((now, 0));
        if now.saturating_duration_since(*start) >= WINDOW {
            (*start, *sent) = (now, 0);
        }
        if *sent >= REPLIES_PER_WINDOW {
            return false;
        }
        *sent += 1;
        true
    }
}

/// Replies sent to all addresses in the current one-second window.
#[derive(Default)]
struct TotalLimit {
    window: Option<(Instant, u32)>,
}

impl TotalLimit {
    fn has_room(&mut self, now: Instant) -> bool {
        let (start, sent) = self.window.get_or_insert((now, 0));
        if now.saturating_duration_since(*start) >= WINDOW {
            (*start, *sent) = (now, 0);
        }
        *sent < TOTAL_REPLIES_PER_WINDOW
    }

    fn take(&mut self) {
        if let Some((_, sent)) = &mut self.window {
            *sent += 1;
        }
    }
}

#[derive(Default)]
struct Limits {
    per_address: ReplyLimit,
    total: TotalLimit,
}

impl Limits {
    fn allow(&mut self, ip: IpAddr, now: Instant) -> bool {
        if !self.total.has_room(now) || !self.per_address.allow(ip, now) {
            return false;
        }
        self.total.take();
        true
    }
}

#[derive(Clone)]
pub struct DiscoveryInfo {
    pub name: String,
    pub port: u16,
    pub players: usize,
    pub max_players: usize,
    pub game_version: String,
    pub mod_version: String,
    pub disabled_packs: Vec<u8>,
    pub password: bool,
}

/// The answer to a discovery request; `None` for any other datagram.
pub fn reply_for(datagram: &[u8], info: &DiscoveryInfo) -> Option<Vec<u8>> {
    if datagram.len() > MAX_DATAGRAM {
        return None;
    }
    let request: Value = serde_json::from_slice(datagram).ok()?;
    if request["ts2mp"] != "discover" || request["v"] != PROTOCOL {
        return None;
    }
    let reply = json!({
        "ts2mp": "server",
        "v": PROTOCOL,
        "name": info.name,
        "port": info.port,
        "players": info.players,
        "max_players": info.max_players,
        "game_version": info.game_version,
        "mod_version": info.mod_version,
        "disabled_packs": info.disabled_packs,
        "password": info.password,
    });
    Some(reply.to_string().into_bytes())
}

/// Answers requests until the server stops.
pub(crate) async fn run(
    socket: UdpSocket,
    info: impl Fn() -> DiscoveryInfo,
    mut stopping: watch::Receiver<bool>,
) {
    // Larger than any UDP datagram: Windows reports a truncated one as an error.
    let mut buffer = vec![0; 64 * 1024];
    let mut limit = Limits::default();
    loop {
        let received = tokio::select! {
            () = session::stopped(&mut stopping) => break,
            received = socket.recv_from(&mut buffer) => received,
        };
        match received {
            Ok((n, from)) => {
                let Some(reply) = reply_for(&buffer[..n], &info()) else {
                    continue;
                };
                if limit.allow(from.ip(), Instant::now()) {
                    let _ = socket.send_to(&reply, from).await;
                }
            }
            // Windows: an earlier reply found no listener.
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
            Err(_) => tokio::time::sleep(RECEIVE_RETRY).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> DiscoveryInfo {
        DiscoveryInfo {
            name: "Lilas".into(),
            port: 7777,
            players: 2,
            max_players: 8,
            game_version: "1.10.7".into(),
            mod_version: "0.0.3".into(),
            disabled_packs: vec![1, 4],
            password: false,
        }
    }

    #[test]
    fn valid_request_gets_full_reply() {
        let r = reply_for(br#"{"ts2mp":"discover","v":1}"#, &info()).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&r).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"ts2mp":"server","v":1,"name":"Lilas","port":7777,"players":2,"max_players":8,"game_version":"1.10.7","mod_version":"0.0.3","disabled_packs":[1,4],"password":false})
        );
        assert!(r.len() <= 2048);
    }

    fn password_in_reply(info: &DiscoveryInfo) -> Value {
        let r = reply_for(br#"{"ts2mp":"discover","v":1}"#, info).unwrap();
        serde_json::from_slice::<Value>(&r).unwrap()["password"].clone()
    }

    #[test]
    fn reply_says_password_true_when_set() {
        let info = DiscoveryInfo {
            password: true,
            ..info()
        };
        assert_eq!(password_in_reply(&info), true);
    }

    #[test]
    fn reply_says_password_false_when_empty() {
        assert_eq!(password_in_reply(&info()), false);
    }

    #[test]
    fn other_datagrams_ignored() {
        for d in [
            &b"junk"[..],
            b"",
            br#"{"ts2mp":"discover","v":2}"#,
            br#"{"ts2mp":"server","v":1}"#,
        ] {
            assert!(reply_for(d, &info()).is_none(), "{d:?}");
        }
    }

    #[test]
    fn datagram_over_the_limit_is_ignored() {
        let mut d = br#"{"ts2mp":"discover","v":1}"#.to_vec();
        d.resize(2048, b' ');
        assert!(reply_for(&d, &info()).is_some());
        d.push(b' ');
        assert!(reply_for(&d, &info()).is_none());
    }

    #[test]
    fn five_replies_per_address_and_second() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let (a, b) = (IpAddr::from([10, 0, 0, 1]), IpAddr::from([10, 0, 0, 2]));
        let mut limit = ReplyLimit::default();
        for ms in 0..5 {
            assert!(limit.allow(a, at(ms)));
        }
        assert!(!limit.allow(a, at(10)));
        assert!(!limit.allow(a, at(999)));
        assert!(limit.allow(b, at(999)));
        assert!(limit.allow(a, at(1000)));
    }

    #[test]
    fn two_hundred_replies_per_second_in_all() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut limit = Limits::default();
        for n in 0..200u32 {
            assert!(limit.allow(IpAddr::from(n.to_be_bytes()), at(u64::from(n))));
        }
        let fresh = IpAddr::from([10, 9, 9, 9]);
        assert!(!limit.allow(fresh, at(500)));
        assert!(!limit.allow(fresh, at(999)));
        assert!(limit.allow(fresh, at(1000)));
        for _ in 0..4 {
            assert!(limit.allow(fresh, at(1001)));
        }
        assert!(!limit.allow(fresh, at(1002)));
    }

    #[test]
    fn tracked_addresses_are_bounded() {
        let start = Instant::now();
        let mut limit = ReplyLimit::default();
        for n in 0..TRACKED_ADDRESSES as u32 {
            assert!(limit.allow(IpAddr::from(n.to_be_bytes()), start));
        }
        let new = IpAddr::from([255, 255, 255, 255]);
        assert!(!limit.allow(new, start));
        assert!(limit.allow(new, start + WINDOW));
        assert!(limit.windows.len() <= TRACKED_ADDRESSES);
    }
}
