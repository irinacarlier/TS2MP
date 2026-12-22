use std::collections::VecDeque;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{mpsc, watch};

use crate::checks::{CheckContext, check_hello};
use crate::hood::Hood;
use crate::log::{self, sanitize_for_log};
use crate::players::{Control, PlayerId, PlayerState, Players};
use crate::protocol::{
    ClientMessage, Frame, FrameDecoder, GetItem, Hello, MAX_DATA, MAX_JSON, MAX_JSON_BEFORE_HELLO,
    ProtocolError, encode_data_header, encode_json, msg_file_error, msg_kick, msg_manifest,
    msg_pong, msg_welcome, parse_client,
};
use crate::server::{PendingSlot, Timeouts};

const READ_BUFFER: usize = 64 * 1024;
const QUEUE: usize = 8;
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
const LIVENESS_EVERY: Duration = Duration::from_secs(1);
// Lets the client read the kick before the socket is dropped: closing with unread input sends a reset.
const LINGER: Duration = Duration::from_secs(1);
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
    pub timeouts: Timeouts,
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
    log::line(&format!("{addr} connected"));
    let (read, mut write) = stream.into_split();
    let mut reader = Reader::new(read);
    let (control_tx, control) = mpsc::unbounded_channel();
    let mut who = addr.to_string();
    let admitted = admit(&mut reader, addr, &shared, &mut stopping, control_tx).await;
    drop(pending);
    let end = match admitted {
        Err(end) => end,
        Ok((id, nickname)) => {
            let admission = Admission {
                id,
                players: shared.players.clone(),
            };
            reader.decoder.set_max_json(MAX_JSON);
            who = format!("{addr} {}", sanitize_for_log(&nickname));
            let (out_tx, out_rx) = mpsc::channel(QUEUE);
            let activity = Activity::new();
            let mut writer = Writer {
                half: &mut write,
                shared: &shared,
                id,
                who: &who,
                control,
                stopping,
                activity: &activity,
                buffer: vec![0; DATA_HEADER + MAX_DATA],
            };
            let end = tokio::select! {
                end = read_loop(&mut reader, out_tx, &shared.players, id, &activity) => end,
                end = writer.run(out_rx) => end,
                end = watchdog(&activity, shared.timeouts.silence) => end,
            };
            drop(admission);
            end
        }
    };
    match end {
        End::Close(why) => log::line(&format!("{who} closed ({why})")),
        End::Kick {
            reason,
            text,
            detail,
        } => {
            let detail = if detail.is_empty() {
                String::new()
            } else {
                format!(": {detail}")
            };
            log::line(&format!("{who} kicked ({reason}{detail})"));
            kick_and_close(&mut write, &mut reader, &reason, text.as_deref()).await;
        }
    }
}

async fn admit(
    reader: &mut Reader,
    addr: SocketAddr,
    shared: &Shared,
    stopping: &mut watch::Receiver<bool>,
    control: mpsc::UnboundedSender<Control>,
) -> Result<(PlayerId, String), End> {
    let hello = tokio::select! {
        hello = tokio::time::timeout(shared.timeouts.hello, wait_hello(reader)) => match hello {
            Ok(hello) => hello?,
            Err(_) => return Err(End::close("no hello")),
        },
        () = stopped(stopping) => return Err(End::kick("shutdown", None, String::new())),
    };
    let refuse = |reason| End::kick(reason, None, refusal_detail(reason, &hello, &shared.checks));
    let nickname = check_hello(&hello, &shared.checks).map_err(refuse)?;
    let id = shared
        .players
        .admit(&nickname, addr, control)
        .map_err(refuse)?;
    Ok((id, nickname))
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

/// When the last frame was received or the last write was taken by the system, whichever is later.
struct Activity {
    since: Instant,
    last_ms: AtomicU64,
}

impl Activity {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            last_ms: AtomicU64::new(0),
        }
    }

    fn touch(&self) {
        self.last_ms
            .fetch_max(self.since.elapsed().as_millis() as u64, Ordering::Relaxed);
    }

    fn idle(&self) -> Duration {
        self.since
            .elapsed()
            .saturating_sub(Duration::from_millis(self.last_ms.load(Ordering::Relaxed)))
    }
}

// DLL 0.0.3 sends nothing while it receives data continuously (it pings only after 100 ms without
// data), so a connection is dead only when nothing was received and no write completed for `silence`.
async fn watchdog(activity: &Activity, silence: Duration) -> End {
    let every = LIVENESS_EVERY
        .min(silence / 4)
        .max(Duration::from_millis(1));
    let mut ticks = tokio::time::interval(every);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let idle = activity.idle();
        if idle > silence {
            return End::close(format!("silent for {:.1} s", idle.as_secs_f64()));
        }
    }
}

async fn kick_and_close(
    write: &mut OwnedWriteHalf,
    reader: &mut Reader,
    reason: &str,
    text: Option<&str>,
) {
    let frame = encode_json(&msg_kick(reason, text));
    let _ = tokio::time::timeout(LINGER, async {
        if write.write_all(&frame).await.is_err() || write.shutdown().await.is_err() {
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
    half: &'a mut OwnedWriteHalf,
    shared: &'a Arc<Shared>,
    id: PlayerId,
    who: &'a str,
    control: mpsc::UnboundedReceiver<Control>,
    stopping: watch::Receiver<bool>,
    activity: &'a Activity,
    /// A data frame header followed by its file bytes.
    buffer: Vec<u8>,
}

impl Writer<'_> {
    async fn run(&mut self, out: mpsc::Receiver<Outgoing>) -> End {
        match self.serve(out).await {
            Err(end) => end,
        }
    }

    async fn serve(&mut self, mut out: mpsc::Receiver<Outgoing>) -> Result<Infallible, End> {
        self.json(&msg_welcome(&self.shared.server_name)).await?;
        self.check_kick()?;
        self.json(&msg_manifest(self.shared.hood.manifest()))
            .await?;
        loop {
            let item = tokio::select! {
                biased;
                control = self.control.recv() => match control {
                    Some(Control::Kick { reason, text }) => return Err(admin_kick(reason, text)),
                    None => return Err(End::close("player removed")),
                },
                () = stopped(&mut self.stopping) => return Err(shutdown_kick()),
                item = out.recv() => item,
            };
            match item {
                Some(Outgoing::Json(message)) => self.json(&message).await?,
                Some(Outgoing::Files(items)) => self.send_files(&items).await?,
                None => return Err(End::close("reader stopped")),
            }
        }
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

    async fn json(&mut self, message: &Value) -> Result<(), End> {
        self.write(&encode_json(message)).await
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), End> {
        write_all(self.half, self.activity, bytes).await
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
            self.check_kick()?;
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
                self.check_kick()?;
                let len = left.min(MAX_DATA as u64) as usize;
                let frame = &mut self.buffer[..DATA_HEADER + len];
                if file.read_exact(&mut frame[DATA_HEADER..]).await.is_err() {
                    return self.file_error(item, "changed").await;
                }
                frame[..DATA_HEADER].copy_from_slice(&encode_data_header(item.id, len));
                write_all(self.half, self.activity, frame).await?;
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

async fn write_all(
    half: &mut OwnedWriteHalf,
    activity: &Activity,
    mut bytes: &[u8],
) -> Result<(), End> {
    while !bytes.is_empty() {
        let written = match half.write(&bytes[..bytes.len().min(WRITE_PIECE)]).await {
            Ok(0) => Err(std::io::Error::from(std::io::ErrorKind::WriteZero)),
            written => written,
        };
        let n = written.map_err(|e| End::close(format!("send failed: {e}")))?;
        bytes = &bytes[n..];
        activity.touch();
    }
    Ok(())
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
    End::kick("shutdown", None, String::new())
}
