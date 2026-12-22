use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;

pub const DISCOVERY_PORT: u16 = 47777;
pub const PROTOCOL_VERSION: u32 = 1;
pub const DISCOVER_TIMEOUT: Duration = Duration::from_millis(1500);
const REQUEST: &[u8] = br#"{"ts2mp":"discover","v":1}"#;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerInfo {
    pub name: String,
    pub addr: String,
    pub players: u32,
    pub max_players: u32,
    pub game_version: String,
    pub mod_version: String,
    pub disabled_packs: Vec<u8>,
    pub ping_ms: u32,
    /// Found through the online list rather than on the local network.
    #[serde(default)]
    pub online: bool,
    /// The server asks for a password before letting a player in.
    #[serde(default)]
    pub password: bool,
}

#[derive(Deserialize)]
struct Reply {
    ts2mp: String,
    v: u32,
    name: String,
    port: u16,
    players: u32,
    max_players: u32,
    game_version: String,
    mod_version: String,
    disabled_packs: Vec<serde_json::Value>,
    #[serde(default)]
    password: bool,
}

const MAX_PACK: u64 = 31;

pub fn parse_reply(bytes: &[u8], from: SocketAddr, rtt: Duration) -> Option<ServerInfo> {
    let r: Reply = serde_json::from_slice(bytes).ok()?;
    if r.ts2mp != "server" || r.v != PROTOCOL_VERSION {
        return None;
    }
    Some(ServerInfo {
        name: r.name,
        addr: SocketAddr::new(from.ip(), r.port).to_string(),
        players: r.players,
        max_players: r.max_players,
        game_version: r.game_version,
        mod_version: r.mod_version,
        disabled_packs: r
            .disabled_packs
            .iter()
            .filter_map(|v| v.as_u64())
            .filter(|n| (1..=MAX_PACK).contains(n))
            .map(|n| n as u8)
            .collect(),
        ping_ms: (rtt.as_secs_f64() * 1000.0).round() as u32,
        online: false,
        password: r.password,
    })
}

/// Windows sends 255.255.255.255 out of a single adapter, so each IPv4 subnet also gets its own broadcast.
pub(crate) fn broadcast_targets(ifaces: &[(Ipv4Addr, Ipv4Addr)], port: u16) -> Vec<SocketAddr> {
    let mut out = vec![SocketAddr::from((Ipv4Addr::BROADCAST, port))];
    for (ip, mask) in ifaces {
        if ip.is_loopback() {
            continue;
        }
        let bcast = Ipv4Addr::from(u32::from(*ip) | !u32::from(*mask));
        let addr = SocketAddr::from((bcast, port));
        if !out.contains(&addr) {
            out.push(addr);
        }
    }
    out
}

fn local_ipv4s() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(v4) => Some((v4.ip, v4.netmask)),
            _ => None,
        })
        .collect()
}

pub async fn discover_lan(timeout: Duration) -> Vec<ServerInfo> {
    discover_at(&broadcast_targets(&local_ipv4s(), DISCOVERY_PORT), timeout).await
}

async fn discover_at(targets: &[SocketAddr], timeout: Duration) -> Vec<ServerInfo> {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0").await else { return Vec::new() };
    if sock.set_broadcast(true).is_err() {
        return Vec::new();
    }
    let mut sent = false;
    for t in targets {
        sent |= sock.send_to(REQUEST, t).await.is_ok();
    }
    if !sent {
        return Vec::new();
    }
    let start = Instant::now();
    let mut found: HashMap<String, ServerInfo> = HashMap::new();
    let mut buf = [0u8; 2048];
    while let Some(left) = timeout.checked_sub(start.elapsed()) {
        match tokio::time::timeout(left, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => {
                if let Some(info) = parse_reply(&buf[..n], from, start.elapsed()) {
                    found.entry(info.addr.clone()).or_insert(info);
                }
            }
            Ok(Err(_)) => continue,
            Err(_) => break,
        }
    }
    dedupe(found.into_values().collect())
}

/// A host with several adapters answers once per adapter; same name, port and versions means the same server.
fn dedupe(mut list: Vec<ServerInfo>) -> Vec<ServerInfo> {
    list.sort_by_key(|s| s.ping_ms);
    let mut seen = std::collections::HashSet::new();
    list.retain(|s| {
        let port = s.addr.rsplit_once(':').map(|(_, p)| p).unwrap_or("");
        seen.insert((s.name.clone(), port.to_string(), s.game_version.clone(), s.mod_version.clone()))
    });
    list
}

/// Asks each listed host directly and keeps replies from listed addresses only. No name-based merge:
/// two internet servers with the same name and port are different servers.
pub async fn discover_online(ips: &[Ipv4Addr], timeout: Duration) -> Vec<ServerInfo> {
    discover_hosts(ips, DISCOVERY_PORT, timeout).await
}

async fn discover_hosts(ips: &[Ipv4Addr], port: u16, timeout: Duration) -> Vec<ServerInfo> {
    if ips.is_empty() {
        return Vec::new();
    }
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0").await else { return Vec::new() };
    let start = Instant::now();
    for ip in ips {
        let _ = sock.send_to(REQUEST, SocketAddr::from((*ip, port))).await;
    }
    let mut found: HashMap<String, ServerInfo> = HashMap::new();
    let mut buf = [0u8; 2048];
    while let Some(left) = timeout.checked_sub(start.elapsed()) {
        match tokio::time::timeout(left, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => {
                let listed = matches!(from.ip(), std::net::IpAddr::V4(v4) if ips.contains(&v4));
                if let (true, Some(mut info)) = (listed, parse_reply(&buf[..n], from, start.elapsed())) {
                    info.online = true;
                    found.entry(info.addr.clone()).or_insert(info);
                }
            }
            // On Windows an ICMP port-unreachable from one dead host surfaces as WSAECONNRESET: keep listening.
            Ok(Err(_)) => continue,
            Err(_) => break,
        }
    }
    found.into_values().collect()
}

fn strip_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => h,
        _ => host,
    }
}

pub async fn query(host: &str, timeout: Duration) -> Option<ServerInfo> {
    query_at(host, DISCOVERY_PORT, timeout).await
}

async fn query_at(host: &str, port: u16, timeout: Duration) -> Option<ServerInfo> {
    let host = strip_port(host.trim()).to_string();
    tokio::time::timeout(timeout, async move {
        let target = tokio::net::lookup_host((host.as_str(), port)).await.ok()?.find(|a| a.is_ipv4())?;
        let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
        let start = Instant::now();
        sock.send_to(REQUEST, target).await.ok()?;
        let mut buf = [0u8; 2048];
        loop {
            // On Windows an ICMP port-unreachable surfaces here as WSAECONNRESET: no server, give up early.
            let (n, from) = sock.recv_from(&mut buf).await.ok()?;
            if from.ip() == target.ip() {
                if let Some(info) = parse_reply(&buf[..n], from, start.elapsed()) {
                    return Some(info);
                }
            }
        }
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"ts2mp":"server","v":1,"name":"Quartier des Lilas","port":7777,"players":3,"max_players":8,"game_version":"1.10.7","mod_version":"1.4.1","disabled_packs":[1,4]}"#;

    fn from() -> SocketAddr {
        "192.168.1.10:47777".parse().unwrap()
    }

    #[test]
    fn parse_reply_reads_valid_server() {
        let s = parse_reply(SAMPLE.as_bytes(), from(), Duration::from_micros(41_600)).unwrap();
        assert_eq!(s.name, "Quartier des Lilas");
        assert_eq!(s.addr, "192.168.1.10:7777");
        assert_eq!((s.players, s.max_players), (3, 8));
        assert_eq!(s.game_version, "1.10.7");
        assert_eq!(s.mod_version, "1.4.1");
        assert_eq!(s.disabled_packs, vec![1, 4]);
        assert_eq!(s.ping_ms, 42);
        assert!(!s.password, "an older server without the field is open");
    }

    #[test]
    fn parse_reply_reads_password_flag() {
        let raw = SAMPLE.replace("\"disabled_packs\"", "\"password\":true,\"disabled_packs\"");
        assert!(parse_reply(raw.as_bytes(), from(), Duration::ZERO).unwrap().password);
    }

    #[test]
    fn discover_ignores_malformed_replies() {
        let rtt = Duration::from_millis(5);
        assert!(parse_reply(b"hello", from(), rtt).is_none());
        assert!(parse_reply(SAMPLE.replace("\"server\"", "\"discover\"").as_bytes(), from(), rtt).is_none());
        assert!(parse_reply(SAMPLE.replace("\"v\":1", "\"v\":2").as_bytes(), from(), rtt).is_none());
        assert!(parse_reply(br#"{"ts2mp":"server","v":1}"#, from(), rtt).is_none());
    }

    async fn fake_server(reply: &'static str) -> u16 {
        let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = sock.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut buf = [0u8; 512];
            let (n, peer) = sock.recv_from(&mut buf).await.unwrap();
            assert_eq!(&buf[..n], REQUEST);
            sock.send_to(reply.as_bytes(), peer).await.unwrap();
        });
        port
    }

    #[test]
    fn parse_reply_drops_bad_pack_numbers_but_keeps_server() {
        let raw = SAMPLE.replace("[1,4]", "[1,300,-2,1.5,\"x\",4,17,31,32]");
        let s = parse_reply(raw.as_bytes(), from(), Duration::from_millis(1)).unwrap();
        assert_eq!(s.disabled_packs, vec![1, 4, 17, 31]);
    }

    #[test]
    fn broadcast_targets_cover_every_ipv4_subnet() {
        let ifaces = [
            (Ipv4Addr::new(192, 168, 1, 20), Ipv4Addr::new(255, 255, 255, 0)),
            (Ipv4Addr::new(26, 10, 0, 5), Ipv4Addr::new(255, 0, 0, 0)),
            (Ipv4Addr::new(127, 0, 0, 1), Ipv4Addr::new(255, 0, 0, 0)),
            (Ipv4Addr::new(192, 168, 1, 21), Ipv4Addr::new(255, 255, 255, 0)),
        ];
        let got: Vec<String> = broadcast_targets(&ifaces, 47777).iter().map(|a| a.to_string()).collect();
        assert_eq!(got, ["255.255.255.255:47777", "192.168.1.255:47777", "26.255.255.255:47777"]);
    }

    #[tokio::test]
    async fn query_reads_reply_from_fake_server() {
        let port = fake_server(SAMPLE).await;
        let s = query_at("127.0.0.1:7777", port, Duration::from_millis(500)).await.unwrap();
        assert_eq!(s.name, "Quartier des Lilas");
        assert_eq!(s.addr, "127.0.0.1:7777");
    }

    #[tokio::test]
    async fn query_times_out_quietly() {
        let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = silent.local_addr().unwrap().port();
        let start = Instant::now();
        assert!(query_at("127.0.0.1", port, Duration::from_millis(300)).await.is_none());
        let took = start.elapsed();
        assert!(took >= Duration::from_millis(250) && took < Duration::from_millis(1500), "{took:?}");
    }

    #[tokio::test]
    async fn discover_collects_replies_and_skips_garbage() {
        let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let target = sock.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buf = [0u8; 512];
            let (_, peer) = sock.recv_from(&mut buf).await.unwrap();
            sock.send_to(b"garbage", peer).await.unwrap();
            sock.send_to(SAMPLE.as_bytes(), peer).await.unwrap();
            sock.send_to(SAMPLE.as_bytes(), peer).await.unwrap();
        });
        let list = discover_at(&[target], Duration::from_millis(400)).await;
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].addr, "127.0.0.1:7777");
    }

    #[test]
    fn dedupe_merges_one_server_seen_through_two_adapters() {
        let mk = |addr: &str, name: &str, ping: u32| ServerInfo {
            name: name.into(),
            addr: addr.into(),
            players: 2,
            max_players: 8,
            game_version: "1.10.7".into(),
            mod_version: "1.4.1".into(),
            disabled_packs: vec![],
            ping_ms: ping,
            online: false,
            password: false,
        };
        let out = dedupe(vec![mk("10.243.0.2:7777", "A", 3), mk("10.0.2.10:7777", "A", 1), mk("10.0.2.11:7777", "B", 5)]);
        let addrs: Vec<&str> = out.iter().map(|s| s.addr.as_str()).collect();
        assert_eq!(addrs, ["10.0.2.10:7777", "10.0.2.11:7777"]);
    }

    /// Answers one discovery request received on `ip:port`, sending the reply from `reply_from`.
    async fn answer_once(ip: &str, port: u16, reply_from: &str) {
        let sock = UdpSocket::bind((ip, port)).await.unwrap();
        let out = UdpSocket::bind((reply_from, 0)).await.unwrap();
        tokio::spawn(async move {
            let mut buf = [0u8; 512];
            let (_, peer) = sock.recv_from(&mut buf).await.unwrap();
            out.send_to(SAMPLE.as_bytes(), peer).await.unwrap();
        });
    }

    fn free_port() -> u16 {
        std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    #[tokio::test]
    async fn online_keeps_two_servers_with_same_name_and_port() {
        let port = free_port();
        answer_once("127.0.0.1", port, "127.0.0.1").await;
        answer_once("127.0.0.2", port, "127.0.0.2").await;
        let ips = ["127.0.0.1".parse().unwrap(), "127.0.0.2".parse().unwrap()];
        let mut list = discover_hosts(&ips, port, Duration::from_millis(400)).await;
        list.sort_by(|a, b| a.addr.cmp(&b.addr));
        let addrs: Vec<&str> = list.iter().map(|s| s.addr.as_str()).collect();
        assert_eq!(addrs, ["127.0.0.1:7777", "127.0.0.2:7777"]);
        assert!(list.iter().all(|s| s.online));
    }

    #[tokio::test]
    async fn online_ignores_replies_from_unlisted_addresses() {
        let port = free_port();
        answer_once("127.0.0.1", port, "127.0.0.3").await;
        let list = discover_hosts(&["127.0.0.1".parse().unwrap()], port, Duration::from_millis(400)).await;
        assert!(list.is_empty());
    }

    #[tokio::test]
    async fn query_unknown_host_is_none() {
        assert!(query_at("no-such-host.invalid", 1, Duration::from_millis(300)).await.is_none());
    }
}
