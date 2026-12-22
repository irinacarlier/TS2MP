use std::collections::VecDeque;
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{mpsc, watch};

use crate::auth::{self, Password, PasswordLimiter};
use crate::bans::{Bans, RecentPlayers};
use crate::checks::{CheckContext, check_client, check_player};
use crate::hood::Hood;
use crate::log::{self, Throttle, sanitize_for_log};
use crate::players::{Control, PlayerId, PlayerState, Players};
use crate::protocol::{
    ClientMessage, Frame, FrameDecoder, GetItem, Hello, MAX_DATA, MAX_JSON, MAX_JSON_BEFORE_HELLO,
    ProtocolError, encode_data_header, encode_json, msg_challenge, msg_file_error, msg_kick,
    msg_manifest, msg_pong, msg_welcome, parse_client,
};
use crate::server::{PendingSlot, Timeouts};

const READ_BUFFER: usize = 64 * 1024;
const QUEUE: usize = 8;
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
const LIVENESS_EVERY: Duration = Duration::from_secs(1);
// Lets the client read the kick before the socket is dropped: closing with unread input sends a reset.
const LINGER: Duration = Duration::from_secs(3);
const SHORT_LINGER: Duration = Duration::from_secs(1);
const KICK_STALL: Duration = Duration::from_secs(3);
const SHUTDOWN: &str = "shutdown";
const DATA_HEADER: usize = 9;
// Windows takes a whole non-blocking send, however large, while its send backlog has room: bounded
// pieces keep the bytes the client has not received yet small, and each accepted piece shows progress.
const WRITE_PIECE: usize = 64 * 1024;

/// What every session of a server reads.
pub(crate) struct Shared {
    pub server_name: String,
    pub checks: CheckContext,
    pub hood: Hood,
    pub players: Players,
    pub bans: Arc<Mutex<Bans>>,
    pub recent_players: Arc<Mutex<RecentPlayers>>,
    /// Empty: anyone may join.
    pub password: Password,
    pub password_failures: Mutex<PasswordLimiter>,
    pub timeouts: Timeouts,
    /// For the connections that are never admitted.
    pub unadmitted_log: Mutex<Throttle>,
}

/// Resolves once the server stops, or is dropped.
pub(crate) async fn stopped(stopping: &mut watch::Receiver<bool>) {
    let _ = stopping.wait_for(|&stop| stop).await;
}

enum End {
    Close(String),
    Kick {
        reason: String,
        text: Option<String>,
        detail: String,
    },
}

impl End {
    fn close(why: impl Into<String>) -> End {
        End::Close(why.into())
    }

    fn kick(reason: &str, text: Option<String>, detail: String) -> End {
        End::Kick {
            reason: reason.to_owned(),
            text,
            detail,
        }
    }
}

enum Outgoing {
    Json(Value),
    Files(Vec<GetItem>),
}

struct Admission {
    id: PlayerId,
    players: Players,
}

impl Drop for Admission {
    fn drop(&mut self) {
        self.players.remove(self.id);
    }
}

pub(crate) async fn run(
    stream: TcpStream,
    addr: SocketAddr,
    pending: PendingSlot,
    shared: Arc<Shared>,
    mut stopping: watch::Receiver<bool>,
) {
    let _ = stream.set_nodelay(true);
    let (read, mut write) = stream.into_split();
    let mut reader = Reader::new(read);
    let (control_tx, control) = mpsc::unbounded_channel();
    let admitted = admit(
        &mut reader,
        &mut write,
        addr,
        &shared,
        &mut stopping,
        control_tx,
    )
    .await;
    let mut pending = Some(pending);
    let mut who = None;
    let mut unsent = Vec::new();
    let mut linger = SHORT_LINGER;
    let end = match admitted {
        Err(end) => end,
        Ok(Admitted {
            id,
            nickname,
            fingerprint,
        }) => {
            let admission = Admission {
                id,
                players: shared.players.clone(),
            };
            pending = None;
            reader.decoder.set_max_json(MAX_JSON);
            let name = who.insert(format!("{addr} {}", sanitize_for_log(&nickname)));
            log::at(
                log::Level::Join,
                &format!("{name} [{fingerprint}] connected"),
            );
            let (out_tx, out_rx) = mpsc::channel(QUEUE);
            let activity = Activity::new();
            let mut writer = Writer {
                sink: Sink {
                    half: &mut write,
                    control,
                    stopping,
                    activity: &activity,
                    unsent: Vec::new(),
                    stalled: false,
                },
                shared: &shared,
                id,
                who: name,
                buffer: vec![0; DATA_HEADER + MAX_DATA],
            };
            let end = tokio::select! {
                end = read_loop(&mut reader, out_tx, &shared.players, id, &activity) => end,
                end = writer.run(out_rx) => end,
                end = watchdog(&activity, shared.timeouts.silence) => end,
            };
            unsent = std::mem::take(&mut writer.sink.unsent);
            if !writer.sink.stalled {
                linger = LINGER;
            }
            drop(admission);
            end
        }
    };
    let outcome = match &end {
        End::Close(why) => format!("closed ({why})"),
        End::Kick { reason, detail, .. } if detail.is_empty() => format!("kicked ({reason})"),
        End::Kick { reason, detail, .. } => format!("kicked ({reason}: {detail})"),
    };
    let level = match &end {
        End::Close(_) if who.is_some() => log::Level::Leave,
        End::Close(_) => log::Level::Info,
        End::Kick { reason, .. } if reason == "banned" => log::Level::Ban,
        End::Kick { reason, .. } if reason == SHUTDOWN => log::Level::Leave,
        End::Kick { .. } => log::Level::Kick,
    };
    match &who {
        Some(who) => log::at(level, &format!("{who} {outcome}")),
        None => {
            let mut throttle = shared
                .unadmitted_log
                .lock()
                .expect("unadmitted log lock poisoned");
            log::throttled(
                &mut throttle,
                level,
                &format!("{addr} connected, then {outcome}"),
            );
        }
    }
    if let End::Kick { reason, text, .. } = &end {
        if reason == SHUTDOWN {
            linger = SHORT_LINGER;
        }
        kick_and_close(
            &mut write,
            &mut reader,
            &unsent,
            linger,
            reason,
            text.as_deref(),
        )
        .await;
    }
    drop(pending);
}

struct Admitted {
    id: PlayerId,
    nickname: String,
    fingerprint: String,
}

async fn admit(
    reader: &mut Reader,
    write: &mut OwnedWriteHalf,
    addr: SocketAddr,
    shared: &Shared,
    stopping: &mut watch::Receiver<bool>,
    control: mpsc::UnboundedSender<Control>,
) -> Result<Admitted, End> {
    let deadline = tokio::time::Instant::now() + shared.timeouts.hello;
    let hello = before(
        deadline,
        stopping,
        End::close("no hello"),
        wait_hello(reader),
    )
    .await?;
    let detail = |reason| refusal_detail(reason, &hello, &shared.checks);
    let key = check_client(&hello, &shared.checks)
        .map_err(|reason| End::kick(reason, None, detail(reason)))?;

    let nonce = auth::new_nonce();
    let sent = tokio::time::timeout_at(deadline, write.write_all(&msg_challenge(&nonce))).await;
    if !matches!(sent, Ok(Ok(()))) {
        return Err(End::close("cannot send the challenge"));
    }
    let signature = before(
        deadline,
        stopping,
        identity_kick("no proof"),
        wait_proof(reader),
    )
    .await?;
    if !auth::verify_proof(&key, &nonce, &signature) {
        return Err(identity_kick("wrong proof"));
    }

    let fingerprint = auth::fingerprint(&key);
    let refuse = |reason: &'static str, text: Option<String>, detail: String| {
        End::kick(
            reason,
            text,
            format!("[{fingerprint}] {detail}").trim_end().to_owned(),
        )
    };
    let ip = addr.ip();
    if let Some(text) = ban_text(&shared.bans, &hello.key, ip) {
        return Err(refuse("banned", text, String::new()));
    }
    if !shared.password.is_empty() {
        let now = Instant::now();
        let mut failures = shared
            .password_failures
            .lock()
            .expect("password failures lock poisoned");
        if failures.is_blocked(ip, now) {
            return Err(refuse("password", None, "too many wrong passwords".into()));
        }
        if !shared.password.accepts(&hello.password) {
            failures.failed(ip, now);
            return Err(refuse("password", None, "wrong password".into()));
        }
    }
    let nickname = check_player(&hello, &shared.checks)
        .map_err(|reason| refuse(reason, None, detail(reason)))?;
    let id = join(
        &shared.players,
        &shared.bans,
        &nickname,
        addr,
        &hello.key,
        control,
    )
    .map_err(|refusal| match refusal {
        Refusal::Banned(text) => refuse("banned", text, String::new()),
        Refusal::Other(reason) => refuse(reason, None, detail(reason)),
    })?;
    shared
        .recent_players
        .lock()
        .expect("recent players lock poisoned")
        .note(&hello.key, &nickname, ip);
    Ok(Admitted {
        id,
        nickname,
        fingerprint,
    })
}

#[derive(Debug, PartialEq)]
enum Refusal {
    /// With the host's reason, when set.
    Banned(Option<String>),
    Other(&'static str),
}

/// `Some` with the host's reason, when set, if the key or the address is banned.
fn ban_text(bans: &Mutex<Bans>, key: &str, ip: IpAddr) -> Option<Option<String>> {
    bans.lock()
        .expect("bans lock poisoned")
        .find(key, ip)
        .map(|ban| (!ban.reason.is_empty()).then(|| ban.reason.clone()))
}

/// Enters the roster, then checks the bans again: the console bans a key before it kicks the
/// connected players with it.
fn join(
    players: &Players,
    bans: &Mutex<Bans>,
    nickname: &str,
    addr: SocketAddr,
    key: &str,
    control: mpsc::UnboundedSender<Control>,
) -> Result<PlayerId, Refusal> {
    let id = players
        .admit(nickname, addr, key, control)
        .map_err(Refusal::Other)?;
    if let Some(text) = ban_text(bans, key, addr.ip()) {
        players.remove(id);
        return Err(Refusal::Banned(text));
    }
    Ok(id)
}

/// `step`, unless the server stops or `deadline` passes first (then `late`).
async fn before<T>(
    deadline: tokio::time::Instant,
    stopping: &mut watch::Receiver<bool>,
    late: End,
    step: impl Future<Output = Result<T, End>>,
) -> Result<T, End> {
    tokio::select! {
        done = tokio::time::timeout_at(deadline, step) => done.unwrap_or(Err(late)),
        () = stopped(stopping) => Err(shutdown_kick()),
    }
}

fn identity_kick(detail: &str) -> End {
    End::kick("identity", None, detail.to_owned())
}

async fn wait_proof(reader: &mut Reader) -> Result<String, End> {
    match reader.next().await? {
        Frame::Json(json) => match parse_client(&json) {
            Ok(ClientMessage::Proof(signature)) => Ok(signature),
            _ => Err(identity_kick("message instead of proof")),
        },
        Frame::Data { .. } => Err(identity_kick("data frame instead of proof")),
    }
}

async fn wait_hello(reader: &mut Reader) -> Result<Hello, End> {
    loop {
        let Frame::Json(json) = reader.next().await? else {
            return Err(End::close("data frame from client"));
        };
        match parse_client(&json) {
            Ok(ClientMessage::Hello(hello)) => return Ok(hello),
            Ok(ClientMessage::Unknown(_)) => {}
            Err(ProtocolError::BadHello) => {
                return Err(End::kick("protocol", None, "malformed hello".into()));
            }
            Ok(_) => return Err(End::close("message before hello")),
            Err(_) => return Err(End::close("invalid message")),
        }
    }
}

/// The value received for a failed check, for the log.
fn refusal_detail(reason: &str, hello: &Hello, checks: &CheckContext) -> String {
    let safe = sanitize_for_log;
    match reason {
        "protocol" => format!("protocol {}", hello.protocol),
        "mod_version" => format!(
            "mod {} sha256 {}",
            safe(&hello.mod_version),
            safe(&hello.mod_sha256)
        ),
        "game_version" => format!(
            "game {}, expected {}",
            safe(&hello.game_version),
            checks.game_version
        ),
        "packs" => format!(
            "packs {}, expected {:?}",
            safe(&format!("{:?}", hello.packs)),
            checks.expected_packs
        ),
        "nickname" => format!("nickname \"{}\"", safe(&hello.nickname)),
        _ => String::new(),
    }
}

async fn read_loop(
    reader: &mut Reader,
    out: mpsc::Sender<Outgoing>,
    players: &Players,
    id: PlayerId,
    activity: &Activity,
) -> End {
    loop {
        let frame = match reader.next().await {
            Ok(frame) => frame,
            Err(end) => return end,
        };
        activity.touch();
        let Frame::Json(json) = frame else {
            return End::close("data frame from client");
        };
        let queued = match parse_client(&json) {
            Err(_) => return End::close("invalid message"),
            Ok(ClientMessage::Hello(_)) => return End::close("second hello"),
            Ok(ClientMessage::Proof(_)) => return End::close("unexpected proof"),
            Ok(ClientMessage::Bye) => return End::close("bye"),
            Ok(ClientMessage::Get(items)) => out.send(Outgoing::Files(items)).await,
            Ok(ClientMessage::Ping) => out.send(Outgoing::Json(msg_pong())).await,
            Ok(ClientMessage::Ready) => {
                players.set_state(id, PlayerState::Playing);
                Ok(())
            }
            Ok(ClientMessage::Pong | ClientMessage::Unknown(_)) => Ok(()),
        };
        if queued.is_err() {
            return End::close("writer stopped");
        }
    }
}

/// When the last frame was received or the last write was taken by the system, whichever is
/// later, and how long the bytes being sent have waited for the system to take any.
struct Activity {
    since: Instant,
    last_ms: AtomicU64,
    /// 0 while nothing is being sent, else 1 + the time of the send start or last progress.
    send_mark: AtomicU64,
}

impl Activity {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            last_ms: AtomicU64::new(0),
            send_mark: AtomicU64::new(0),
        }
    }

    fn now_ms(&self) -> u64 {
        self.since.elapsed().as_millis() as u64
    }

    fn touch(&self) {
        self.last_ms.fetch_max(self.now_ms(), Ordering::Relaxed);
    }

    fn start_send(&self) {
        self.send_mark.store(self.now_ms() + 1, Ordering::Relaxed);
    }

    fn sent(&self) {
        self.touch();
        self.start_send();
    }

    fn end_send(&self) {
        self.send_mark.store(0, Ordering::Relaxed);
    }

    fn idle(&self) -> Duration {
        Duration::from_millis(
            self.now_ms()
                .saturating_sub(self.last_ms.load(Ordering::Relaxed)),
        )
    }

    fn send_stalled(&self) -> Duration {
        match self.send_mark.load(Ordering::Relaxed) {
            0 => Duration::ZERO,
            mark => Duration::from_millis(self.now_ms().saturating_sub(mark - 1)),
        }
    }
}

// DLL 0.0.3 sends nothing while it receives data continuously (it pings only after 100 ms without
// data), so an idle connection is dead only when nothing was received and no write completed for
// `silence`. A send the system takes nothing of for twice `silence` ends it whatever is received:
// Linux reports a full socket writable only once about a third of its send buffer drained.
async fn watchdog(activity: &Activity, silence: Duration) -> End {
    let every = LIVENESS_EVERY
        .min(silence / 4)
        .max(Duration::from_millis(1));
    let mut ticks = tokio::time::interval(every);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let stalled = activity.send_stalled();
        if stalled > silence * 2 {
            return End::close(format!("send stalled for {:.1} s", stalled.as_secs_f64()));
        }
        let idle = activity.idle();
        if idle > silence {
            return End::close(format!("silent for {:.1} s", idle.as_secs_f64()));
        }
    }
}

async fn kick_and_close(
    write: &mut OwnedWriteHalf,
    reader: &mut Reader,
    unsent: &[u8],
    linger: Duration,
    reason: &str,
    text: Option<&str>,
) {
    let frame = encode_json(&msg_kick(reason, text));
    let _ = tokio::time::timeout(linger, async {
        if write.write_all(unsent).await.is_err()
            || write.write_all(&frame).await.is_err()
            || write.shutdown().await.is_err()
        {
            return;
        }
        while reader
            .half
            .read(&mut reader.buffer)
            .await
            .is_ok_and(|n| n > 0)
        {}
    })
    .await;
}

struct Reader {
    half: OwnedReadHalf,
    decoder: FrameDecoder,
    buffer: Vec<u8>,
    frames: VecDeque<Frame>,
}

impl Reader {
    fn new(half: OwnedReadHalf) -> Self {
        let mut decoder = FrameDecoder::new();
        decoder.set_max_json(MAX_JSON_BEFORE_HELLO);
        Self {
            half,
            decoder,
            buffer: vec![0; READ_BUFFER],
            frames: VecDeque::new(),
        }
    }

    /// Cancel safe.
    async fn next(&mut self) -> Result<Frame, End> {
        loop {
            if let Some(frame) = self.frames.pop_front() {
                return Ok(frame);
            }
            let read = match self.half.read(&mut self.buffer).await {
                Ok(0) => return Err(End::close("connection closed")),
                Ok(read) => read,
                Err(e) => return Err(End::close(format!("connection lost: {e}"))),
            };
            match self.decoder.feed(&self.buffer[..read]) {
                Ok(frames) => self.frames.extend(frames),
                Err(e) => return Err(End::close(format!("invalid frame: {e:?}"))),
            }
        }
    }
}

struct Writer<'a> {
    sink: Sink<'a>,
    shared: &'a Arc<Shared>,
    id: PlayerId,
    who: &'a str,
    /// A data frame header followed by its file bytes.
    buffer: Vec<u8>,
}

/// Writes to the socket until a kick or the server stop interrupts it.
struct Sink<'a> {
    half: &'a mut OwnedWriteHalf,
    control: mpsc::UnboundedReceiver<Control>,
    stopping: watch::Receiver<bool>,
    activity: &'a Activity,
    /// The rest of the frame a kick interrupted, and whether the system had stopped taking it.
    unsent: Vec<u8>,
    stalled: bool,
}

impl Sink<'_> {
    async fn write(&mut self, mut bytes: &[u8]) -> Result<(), End> {
        self.activity.start_send();
        let result = loop {
            if bytes.is_empty() {
                break Ok(());
            }
            let piece = &bytes[..bytes.len().min(WRITE_PIECE)];
            let written = tokio::select! {
                biased;
                control = self.control.recv() => {
                    self.interrupted(bytes);
                    break Err(control_end(control));
                }
                () = stopped(&mut self.stopping) => {
                    self.interrupted(bytes);
                    break Err(shutdown_kick());
                }
                written = self.half.write(piece) => written,
            };
            match written {
                Ok(0) => break Err(End::close("send failed: write zero")),
                Ok(n) => {
                    bytes = &bytes[n..];
                    self.activity.sent();
                }
                Err(e) => break Err(End::close(format!("send failed: {e}"))),
            }
        };
        self.activity.end_send();
        result
    }

    fn interrupted(&mut self, rest: &[u8]) {
        self.unsent = rest.to_vec();
        self.stalled = self.activity.send_stalled() >= KICK_STALL;
    }

    fn check_kick(&mut self) -> Result<(), End> {
        if let Ok(Control::Kick { reason, text }) = self.control.try_recv() {
            return Err(admin_kick(reason, text));
        }
        if *self.stopping.borrow() || self.stopping.has_changed().is_err() {
            return Err(shutdown_kick());
        }
        Ok(())
    }
}

fn control_end(control: Option<Control>) -> End {
    match control {
        Some(Control::Kick { reason, text }) => admin_kick(reason, text),
        None => End::close("player removed"),
    }
}

impl Writer<'_> {
    async fn run(&mut self, out: mpsc::Receiver<Outgoing>) -> End {
        match self.serve(out).await {
            Err(end) => end,
        }
    }

    async fn serve(&mut self, mut out: mpsc::Receiver<Outgoing>) -> Result<Infallible, End> {
        self.json(&msg_welcome(&self.shared.server_name)).await?;
        self.sink.check_kick()?;
        self.json(&msg_manifest(self.shared.hood.manifest()))
            .await?;
        loop {
            let item = tokio::select! {
                biased;
                control = self.sink.control.recv() => return Err(control_end(control)),
                () = stopped(&mut self.sink.stopping) => return Err(shutdown_kick()),
                item = out.recv() => item,
            };
            match item {
                Some(Outgoing::Json(message)) => self.json(&message).await?,
                Some(Outgoing::Files(items)) => self.send_files(&items).await?,
                None => return Err(End::close("reader stopped")),
            }
        }
    }

    async fn json(&mut self, message: &Value) -> Result<(), End> {
        self.sink.write(&encode_json(message)).await
    }

    /// Files in the order asked; the first file that cannot be sent ends the batch.
    async fn send_files(&mut self, items: &[GetItem]) -> Result<(), End> {
        let hood = &self.shared.hood;
        let total: u64 = items
            .iter()
            .filter_map(|item| hood.size_of(&item.path))
            .sum();
        let started = Instant::now();
        let mut reported = started;
        let mut sent = 0;
        self.shared
            .players
            .set_state(self.id, PlayerState::Downloading { sent, total });
        for item in items {
            self.sink.check_kick()?;
            let shared = Arc::clone(self.shared);
            let path = item.path.clone();
            let opened = tokio::task::spawn_blocking(move || {
                let file = shared.hood.open(&path)?;
                Ok((file, shared.hood.size_of(&path).unwrap_or(0)))
            })
            .await
            .unwrap_or(Err("changed"));
            let (file, size) = match opened {
                Ok(opened) => opened,
                Err(reason) => return self.file_error(item, reason).await,
            };
            let mut file = tokio::fs::File::from_std(file);
            let mut left = size;
            while left > 0 {
                self.sink.check_kick()?;
                let len = left.min(MAX_DATA as u64) as usize;
                let frame = &mut self.buffer[..DATA_HEADER + len];
                if file.read_exact(&mut frame[DATA_HEADER..]).await.is_err() {
                    return self.file_error(item, "changed").await;
                }
                frame[..DATA_HEADER].copy_from_slice(&encode_data_header(item.id, len));
                self.sink.write(frame).await?;
                left -= len as u64;
                sent += len as u64;
                if reported.elapsed() >= PROGRESS_EVERY {
                    reported = Instant::now();
                    self.shared
                        .players
                        .set_state(self.id, PlayerState::Downloading { sent, total });
                }
            }
        }
        self.shared
            .players
            .set_state(self.id, PlayerState::Downloading { sent, total });
        log::line(&format!(
            "{} downloaded {} files, {sent} bytes in {:.1} s",
            self.who,
            items.len(),
            started.elapsed().as_secs_f64()
        ));
        Ok(())
    }

    async fn file_error(&mut self, item: &GetItem, reason: &str) -> Result<(), End> {
        let path = sanitize_for_log(&item.path);
        if reason == "changed" {
            log::line(&format!(
                "warning: {path} changed since the server started, restart the server to send it"
            ));
        } else {
            log::line(&format!("{} asked for unknown file \"{path}\"", self.who));
        }
        self.json(&msg_file_error(item.id, reason)).await
    }
}

fn admin_kick(reason: String, text: Option<String>) -> End {
    let detail = text.clone().unwrap_or_default();
    End::Kick {
        reason,
        text,
        detail,
    }
}

fn shutdown_kick() -> End {
    End::kick(SHUTDOWN, None, String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bans::Ban;
    use ed25519_dalek::SigningKey;

    fn key_hex(seed: u8) -> String {
        SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .as_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[test]
    fn a_ban_landing_after_the_first_check_still_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let bans = Mutex::new(Bans::load(&dir.path().join("bans.json")).unwrap());
        let players = Players::new(4);
        let addr = SocketAddr::from(([10, 0, 0, 1], 5000));
        let banned = key_hex(1);
        bans.lock()
            .unwrap()
            .add(Ban {
                key: Some(banned.clone()),
                ip: None,
                nickname: "Bob".into(),
                reason: "griefing".into(),
                date: "2026-12-22".into(),
            })
            .unwrap();
        assert!(!players.kick_key(&banned, "banned", None));
        let (control, _kicks) = mpsc::unbounded_channel();
        let refused = join(&players, &bans, "Bob", addr, &banned, control).unwrap_err();
        assert_eq!(refused, Refusal::Banned(Some("griefing".into())));
        assert_eq!(players.count(), 0);

        let (control, _kicks) = mpsc::unbounded_channel();
        let other = key_hex(2);
        assert!(join(&players, &bans, "Alice", addr, &other, control).is_ok());
        let (control, _kicks) = mpsc::unbounded_channel();
        let refused = join(&players, &bans, "alice", addr, &key_hex(3), control).unwrap_err();
        assert_eq!(refused, Refusal::Other("nickname"));
    }
}
