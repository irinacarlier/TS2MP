use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use socket2::SockRef;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};

use crate::auth::PasswordLimiter;
use crate::bans::{Bans, RecentPlayers};
use crate::checks::CheckContext;
use crate::config::Config;
use crate::discovery::{self, DiscoveryInfo};
use crate::hood::Hood;
use crate::identity::ACCEPTED_MOD_VERSION;
use crate::log::{self, Throttle};
use crate::packs::expected_packs;
use crate::players::Players;
use crate::session::{self, Shared};

const STOP_WAIT: Duration = Duration::from_secs(2);
const ACCEPT_RETRY: Duration = Duration::from_millis(100);
const MAX_PENDING: usize = 32;
const MAX_PENDING_PER_IP: usize = 4;
const THROTTLED_LOG_EVERY: Duration = Duration::from_secs(10);
#[cfg(target_os = "linux")]
const NOTSENT_LOWAT: u32 = 128 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    pub hello: Duration,
    pub silence: Duration,
    /// Wrong passwords are counted over this window, and an address that sent too many is
    /// refused for as long.
    pub password_window: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            hello: Duration::from_secs(10),
            silence: Duration::from_secs(15),
            password_window: Duration::from_secs(60),
        }
    }
}

pub struct ServerOptions {
    pub config: Config,
    pub tcp_addr: SocketAddr,
    /// `None`: no discovery.
    pub udp_addr: Option<SocketAddr>,
    pub timeouts: Timeouts,
    /// SO_SNDBUF of each game connection; `None`: the system default.
    pub send_buffer: Option<usize>,
    pub bans: Bans,
}

pub struct Server {
    tcp_port: u16,
    udp_port: Option<u16>,
    players: Players,
    bans: Arc<Mutex<Bans>>,
    recent_players: Arc<Mutex<RecentPlayers>>,
    hood_summary: (usize, u64),
    neighborhoods: usize,
    shutdown: watch::Sender<bool>,
    accept: JoinHandle<()>,
    discovery: Option<JoinHandle<()>>,
}

impl Server {
    /// Scans the neighborhoods folder and opens the sockets; also returns the scan warnings.
    pub async fn start(opts: ServerOptions) -> Result<(Server, Vec<String>), String> {
        let config = opts.config;
        let root = config.neighborhoods.clone();
        let disabled = config.disabled_packs.clone();
        let (hood, warnings) = tokio::task::spawn_blocking(move || Hood::scan(&root, &disabled))
            .await
            .map_err(|e| format!("neighborhoods scan failed: {e}"))??;
        let addr = opts.tcp_addr;
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|e| format!("cannot listen on TCP {addr}: {e}"))?;
        let tcp_port = listener
            .local_addr()
            .map_err(|e| format!("cannot listen on TCP {addr}: {e}"))?
            .port();
        let udp = match opts.udp_addr {
            Some(addr) => Some(bind_udp(addr).await?),
            None => None,
        };
        let udp_port = udp.as_ref().map(|(_, port)| *port);
        let players = Players::new(config.max_players);
        let hood_summary = (hood.manifest().len(), hood.total_bytes());
        let neighborhoods = hood.neighborhood_count();
        let info = DiscoveryInfo {
            name: config.name.clone(),
            port: tcp_port,
            players: 0,
            max_players: config.max_players,
            game_version: config.game_version.clone(),
            mod_version: ACCEPTED_MOD_VERSION.to_owned(),
            disabled_packs: config.disabled_packs.clone(),
            password: !config.password.is_empty(),
        };
        let bans = Arc::new(Mutex::new(opts.bans));
        let recent_players = Arc::default();
        let shared = Arc::new(Shared {
            server_name: config.name,
            checks: CheckContext {
                game_version: config.game_version,
                expected_packs: expected_packs(&config.disabled_packs),
                dev_mode: config.dev_mode,
            },
            hood,
            players: players.clone(),
            bans: Arc::clone(&bans),
            recent_players: Arc::clone(&recent_players),
            password: config.password,
            password_failures: Mutex::new(PasswordLimiter::new(opts.timeouts.password_window)),
            timeouts: opts.timeouts,
            unadmitted_log: Mutex::new(Throttle::new(THROTTLED_LOG_EVERY)),
        });
        let (shutdown, stopping) = watch::channel(false);
        let discovery = udp.map(|(socket, _)| {
            let players = players.clone();
            let live = move || DiscoveryInfo {
                players: players.count(),
                ..info.clone()
            };
            tokio::spawn(discovery::run(socket, live, stopping.clone()))
        });
        let accept = tokio::spawn(accept_loop(listener, opts.send_buffer, shared, stopping));
        let server = Server {
            tcp_port,
            udp_port,
            players,
            bans,
            recent_players,
            hood_summary,
            neighborhoods,
            shutdown,
            accept,
            discovery,
        };
        Ok((server, warnings))
    }

    pub fn tcp_port(&self) -> u16 {
        self.tcp_port
    }

    pub fn udp_port(&self) -> Option<u16> {
        self.udp_port
    }

    pub fn players(&self) -> Players {
        self.players.clone()
    }

    pub fn bans(&self) -> Arc<Mutex<Bans>> {
        Arc::clone(&self.bans)
    }

    /// The last players admitted, for banning one who has left.
    pub fn recent_players(&self) -> Arc<Mutex<RecentPlayers>> {
        Arc::clone(&self.recent_players)
    }

    /// Files and bytes served.
    pub fn hood_summary(&self) -> (usize, u64) {
        self.hood_summary
    }

    /// Top folders of the neighborhoods folder that are served.
    pub fn neighborhood_count(&self) -> usize {
        self.neighborhoods
    }

    /// Kicks everyone with `shutdown` and waits at most `STOP_WAIT` for the connections to close.
    pub async fn stop(self) {
        self.shutdown.send_replace(true);
        self.players.kick_all("shutdown");
        let _ = self.accept.await;
        if let Some(discovery) = self.discovery {
            let _ = discovery.await;
        }
    }
}

async fn bind_udp(addr: SocketAddr) -> Result<(UdpSocket, u16), String> {
    let error = |e| format!("cannot listen on UDP {addr}: {e}");
    let socket = UdpSocket::bind(addr).await.map_err(error)?;
    let port = socket.local_addr().map_err(error)?.port();
    Ok((socket, port))
}

#[derive(Default)]
struct PendingCounts {
    total: usize,
    by_ip: HashMap<IpAddr, usize>,
}

/// Counts the connections that are not admitted yet.
#[derive(Clone)]
struct Pending {
    counts: Arc<Mutex<PendingCounts>>,
    max: usize,
    max_per_ip: usize,
}

impl Pending {
    fn new(max: usize, max_per_ip: usize) -> Self {
        Self {
            counts: Arc::default(),
            max,
            max_per_ip,
        }
    }

    /// `None` when `ip`, or the server, already has as many connections waiting as allowed.
    fn enter(&self, ip: IpAddr) -> Option<PendingSlot> {
        let mut counts = self.counts();
        let from_ip = counts.by_ip.get(&ip).copied().unwrap_or(0);
        if counts.total >= self.max || from_ip >= self.max_per_ip {
            return None;
        }
        counts.total += 1;
        counts.by_ip.insert(ip, from_ip + 1);
        Some(PendingSlot {
            pending: self.clone(),
            ip,
        })
    }

    fn counts(&self) -> MutexGuard<'_, PendingCounts> {
        self.counts
            .lock()
            .expect("pending connections lock poisoned")
    }
}

/// Held by a session until it is admitted or closed.
pub(crate) struct PendingSlot {
    pending: Pending,
    ip: IpAddr,
}

impl Drop for PendingSlot {
    fn drop(&mut self) {
        let mut counts = self.pending.counts();
        counts.total -= 1;
        if let Some(from_ip) = counts.by_ip.get_mut(&self.ip) {
            *from_ip -= 1;
            if *from_ip == 0 {
                counts.by_ip.remove(&self.ip);
            }
        }
    }
}

async fn accept_loop(
    listener: TcpListener,
    send_buffer: Option<usize>,
    shared: Arc<Shared>,
    mut stopping: watch::Receiver<bool>,
) {
    let for_sessions = stopping.clone();
    let mut sessions = JoinSet::new();
    let pending = Pending::new(MAX_PENDING, MAX_PENDING_PER_IP);
    let mut refused_log = Throttle::new(THROTTLED_LOG_EVERY);
    let mut accept_error_log = Throttle::new(THROTTLED_LOG_EVERY);
    loop {
        tokio::select! {
            () = session::stopped(&mut stopping) => break,
            accepted = listener.accept() => match accepted {
                Ok((stream, addr)) => {
                    let Some(slot) = pending.enter(addr.ip()) else {
                        drop(stream);
                        log::throttled(
                            &mut refused_log,
                            log::Level::Warn,
                            &format!("{addr} refused: too many connections waiting for their hello or closing"),
                        );
                        continue;
                    };
                    if let Some(size) = send_buffer {
                        let _ = SockRef::from(&stream).set_send_buffer_size(size);
                    }
                    // Linux reports a full socket writable only once about a third of its send buffer drained.
                    #[cfg(target_os = "linux")]
                    let _ = SockRef::from(&stream).set_tcp_notsent_lowat(NOTSENT_LOWAT);
                    let session = session::run(stream, addr, slot, shared.clone(), for_sessions.clone());
                    sessions.spawn(session);
                }
                Err(e) => {
                    log::throttled(&mut accept_error_log, log::Level::Error, &format!("cannot accept a connection: {e}"));
                    tokio::time::sleep(ACCEPT_RETRY).await;
                }
            },
            Some(_) = sessions.join_next(), if !sessions.is_empty() => {}
        }
    }
    drop(listener);
    let _ = tokio::time::timeout(STOP_WAIT, async {
        while sessions.join_next().await.is_some() {}
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(last: u8) -> IpAddr {
        IpAddr::from([10, 0, 0, last])
    }

    #[test]
    fn pending_is_capped_per_address_and_freed_on_drop() {
        let pending = Pending::new(32, 4);
        let mut slots: Vec<_> = (0..4).map(|_| pending.enter(ip(1)).unwrap()).collect();
        assert!(pending.enter(ip(1)).is_none());
        let other = pending.enter(ip(2));
        assert!(other.is_some());
        slots.pop();
        assert!(pending.enter(ip(1)).is_some());
        drop(slots);
        drop(other);
        assert_eq!(pending.counts().total, 0);
        assert!(pending.counts().by_ip.is_empty());
    }

    #[test]
    fn pending_is_capped_for_the_server() {
        let pending = Pending::new(32, 4);
        let slots: Vec<_> = (0..32).map(|n| pending.enter(ip(n / 4)).unwrap()).collect();
        assert!(pending.enter(ip(200)).is_none());
        drop(slots);
        assert!(pending.enter(ip(200)).is_some());
    }
}
