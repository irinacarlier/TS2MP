#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};
use ts2mp_server::auth::{self, PROOF_PREFIX};
use ts2mp_server::bans::Bans;
use ts2mp_server::config;
use ts2mp_server::identity::{ACCEPTED_MOD_SHA256, ACCEPTED_MOD_VERSION};
use ts2mp_server::packs::expected_packs;
use ts2mp_server::protocol::{Frame, FrameDecoder, encode_json};
use ts2mp_server::server::{Server, ServerOptions, Timeouts};

pub const READ_TIMEOUT: Duration = Duration::from_secs(5);
const RECV_BUFFER: u32 = 64 * 1024;
const READ_BUFFER: usize = 64 * 1024;
const PACED_READ: usize = 16 * 1024;
const SEND_BUFFER: usize = 64 * 1024;

/// Packs each test server expects, by TCP port, so the default hello matches its config.
static EXPECTED_PACKS: Mutex<Vec<(u16, Vec<u8>)>> = Mutex::new(Vec::new());

pub async fn start_server(
    hood: &[(&str, &[u8])],
    cfg_extra: &str,
    timeouts: Timeouts,
) -> (Server, TempDir) {
    start_server_in(tempfile::tempdir().unwrap(), hood, cfg_extra, timeouts).await
}

/// Starts a server on the folder of an earlier one, which keeps its neighborhoods and bans.
pub async fn start_server_in(
    dir: TempDir,
    hood: &[(&str, &[u8])],
    cfg_extra: &str,
    timeouts: Timeouts,
) -> (Server, TempDir) {
    for (path, content) in hood {
        let path = dir.path().join("Neighborhoods").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let text = format!("game_version = 1.10.7\n{cfg_extra}");
    let (config, _) = config::parse(&text, dir.path()).unwrap();
    let packs = expected_packs(&config.disabled_packs);
    let options = ServerOptions {
        config,
        tcp_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
        udp_addr: Some(SocketAddr::from(([127, 0, 0, 1], 0))),
        timeouts,
        send_buffer: Some(SEND_BUFFER),
        bans: Bans::load(&dir.path().join("bans.json")).unwrap(),
    };
    let (server, _) = Server::start(options).await.unwrap();
    let port = server.tcp_port();
    let mut expected = EXPECTED_PACKS.lock().unwrap();
    expected.retain(|(p, _)| *p != port);
    expected.push((port, packs));
    drop(expected);
    (server, dir)
}

/// Plays the DLL side of the game protocol.
pub struct Client {
    stream: TcpStream,
    decoder: FrameDecoder,
    frames: VecDeque<Frame>,
    packs: Vec<u8>,
    buffer: Vec<u8>,
    pace: Option<Pace>,
    /// Speak protocol 2: send the key in hello and answer challenges.
    pub v2: bool,
    /// With `v2`, answer each challenge in `next_frame` instead of returning it.
    pub answer_challenges: bool,
    pub key: SigningKey,
}

struct Pace {
    bytes_per_sec: usize,
    started: Instant,
    read: u64,
}

/// A connection that stays open and is not read until `expect_closed`.
pub struct RawSocket(TcpStream);

impl RawSocket {
    /// Drains what the server sent and sees the connection end (EOF or reset) within 5 s.
    pub async fn expect_closed(mut self) {
        let mut buffer = vec![0; READ_BUFFER];
        let drained = tokio::time::timeout(READ_TIMEOUT, async {
            while self.0.read(&mut buffer).await.is_ok_and(|n| n > 0) {}
        })
        .await;
        assert!(drained.is_ok(), "connection still open after 5 s");
    }
}

impl Client {
    pub async fn connect(port: u16) -> Client {
        let socket = TcpSocket::new_v4().unwrap();
        // A small window keeps little data in flight, so a kick is seen soon after it is sent.
        socket.set_recv_buffer_size(RECV_BUFFER).unwrap();
        let stream = socket
            .connect(SocketAddr::from(([127, 0, 0, 1], port)))
            .await
            .unwrap();
        let packs = EXPECTED_PACKS
            .lock()
            .unwrap()
            .iter()
            .find(|(p, _)| *p == port)
            .map(|(_, packs)| packs.clone())
            .unwrap_or_else(|| expected_packs(&[]));
        Client {
            stream,
            decoder: FrameDecoder::new(),
            frames: VecDeque::new(),
            packs,
            buffer: vec![0; READ_BUFFER],
            pace: None,
            v2: true,
            answer_challenges: true,
            key: SigningKey::from_bytes(&auth::new_nonce()),
        }
    }

    pub async fn send(&mut self, message: &Value) {
        self.send_raw(&encode_json(message)).await;
    }

    pub async fn send_raw(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).await.unwrap();
    }

    /// `false` once the server closed the connection.
    pub async fn try_send_raw(&mut self, bytes: &[u8]) -> bool {
        self.stream.write_all(bytes).await.is_ok()
    }

    pub async fn hello(&mut self, nickname: &str) {
        self.hello_with(|h| h["nickname"] = nickname.into()).await;
    }

    /// Sends the default valid hello (nickname "Bob") after `edit` changed it.
    pub async fn hello_with(&mut self, edit: impl FnOnce(&mut Value)) {
        let mut hello = self.default_hello();
        edit(&mut hello);
        self.send(&hello).await;
    }

    /// The default valid hello (nickname "Bob").
    pub fn default_hello(&self) -> Value {
        let mut hello = json!({
            "type": "hello",
            "protocol": 1,
            "nickname": "Bob",
            "mod_version": ACCEPTED_MOD_VERSION,
            "mod_sha256": ACCEPTED_MOD_SHA256,
            "game_version": "1.10.7",
            "packs": self.packs,
            "launcher_version": "0.0.2",
        });
        if self.v2 {
            hello["protocol"] = 2.into();
            hello["key"] = hex(self.key.verifying_key().as_bytes()).into();
            hello["password"] = "".into();
        }
        hello
    }

    /// The proof answering the `nonce` of a challenge.
    pub fn proof(&self, nonce: &str) -> Value {
        let mut message = PROOF_PREFIX.to_vec();
        message.extend(
            (0..nonce.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&nonce[at..at + 2], 16).expect("nonce is hex")),
        );
        json!({"type": "proof", "signature": hex(&self.key.sign(&message).to_bytes())})
    }

    /// The public key, as sent in hello.
    pub fn key_hex(&self) -> String {
        hex(self.key.verifying_key().as_bytes())
    }

    /// Sends the hello, stops answering challenges and returns the nonce of the challenge.
    pub async fn hello_until_challenge(&mut self, edit: impl FnOnce(&mut Value)) -> String {
        self.answer_challenges = false;
        self.hello_with(edit).await;
        let challenge = self.recv_type("challenge").await;
        challenge["nonce"].as_str().unwrap().to_owned()
    }

    /// Whether the server sent nothing, and did not close, within `wait`.
    pub async fn is_silent_for(&mut self, wait: Duration) -> bool {
        if !self.frames.is_empty() {
            return false;
        }
        let read = tokio::time::timeout(wait, self.stream.read(&mut self.buffer)).await;
        match read {
            Err(_) => true,
            Ok(Ok(n)) if n > 0 => {
                let frames = self.decoder.feed(&self.buffer[..n]).expect("bad frame");
                self.frames.extend(frames);
                false
            }
            Ok(_) => false,
        }
    }

    /// Sends each chunk `every` apart; `false` as soon as the server closed the connection.
    pub async fn send_slowly(
        &mut self,
        chunks: impl IntoIterator<Item = Vec<u8>>,
        every: Duration,
    ) -> bool {
        for chunk in chunks {
            if self.stream.write_all(&chunk).await.is_err() {
                return false;
            }
            match tokio::time::timeout(every, self.stream.read(&mut self.buffer)).await {
                Err(_) => {}
                Ok(Ok(0) | Err(_)) => return false,
                Ok(Ok(n)) => {
                    self.frames.extend(
                        self.decoder
                            .feed(&self.buffer[..n])
                            .expect("bad frame from server"),
                    );
                }
            }
        }
        true
    }

    /// The next frame, or `None` once the server closed the connection. A `v2` client answers
    /// challenges here and does not return them.
    pub async fn next_frame(&mut self) -> Option<Frame> {
        loop {
            if let Some(frame) = self.frames.pop_front() {
                if self.v2 && self.answer_challenges && self.answer_challenge(&frame).await {
                    continue;
                }
                return Some(frame);
            }
            let max = if self.pace.is_some() {
                PACED_READ
            } else {
                READ_BUFFER
            };
            let read =
                tokio::time::timeout(READ_TIMEOUT, self.stream.read(&mut self.buffer[..max]))
                    .await
                    .expect("server sent nothing for 5 s");
            let n = match read {
                Ok(0) | Err(_) => return None,
                Ok(n) => n,
            };
            self.frames.extend(
                self.decoder
                    .feed(&self.buffer[..n])
                    .expect("bad frame from server"),
            );
            if let Some(pace) = &mut self.pace {
                pace.read += n as u64;
                let due = Duration::from_secs_f64(pace.read as f64 / pace.bytes_per_sec as f64);
                tokio::time::sleep_until((pace.started + due).into()).await;
            }
        }
    }

    async fn answer_challenge(&mut self, frame: &Frame) -> bool {
        let Frame::Json(json) = frame else {
            return false;
        };
        let message: Value = serde_json::from_slice(json).unwrap();
        if message["type"] != "challenge" {
            return false;
        }
        let proof = self.proof(message["nonce"].as_str().unwrap());
        self.try_send_raw(&encode_json(&proof)).await;
        true
    }

    /// The next JSON message; panics on a data frame.
    pub async fn recv(&mut self) -> Option<Value> {
        match self.next_frame().await? {
            Frame::Json(json) => Some(serde_json::from_slice(&json).unwrap()),
            Frame::Data { id, .. } => panic!("unexpected data frame for file {id}"),
        }
    }

    pub async fn recv_type(&mut self, kind: &str) -> Value {
        let message = self
            .recv()
            .await
            .unwrap_or_else(|| panic!("closed while waiting for {kind}"));
        assert_eq!(message["type"], kind, "{message}");
        message
    }

    /// Like `download_all`, reading at most `bytes_per_sec` from the socket.
    pub async fn read_slowly(&mut self, bytes_per_sec: usize) -> HashMap<String, Vec<u8>> {
        self.set_read_rate(Some(bytes_per_sec));
        let files = self.download_all().await;
        self.set_read_rate(None);
        files
    }

    /// Reads at most `bytes_per_sec` from the socket from now on; `None`: as fast as it comes.
    pub fn set_read_rate(&mut self, bytes_per_sec: Option<usize>) {
        self.pace = bytes_per_sec.map(|bytes_per_sec| Pace {
            bytes_per_sec,
            started: Instant::now(),
            read: 0,
        });
    }

    /// Keeps the connection open without ever reading it again.
    pub fn stop_reading(self) -> RawSocket {
        RawSocket(self.stream)
    }

    /// Reads the manifest, asks for every file and checks each one against its SHA-256.
    pub async fn download_all(&mut self) -> HashMap<String, Vec<u8>> {
        let manifest = self.recv_type("manifest").await;
        let entries = manifest["files"].as_array().unwrap().clone();
        let get: Vec<Value> = (1..)
            .zip(&entries)
            .map(|(id, e)| json!({"id": id, "path": e["path"]}))
            .collect();
        self.send(&json!({"type": "get", "files": get})).await;
        let mut data: Vec<Vec<u8>> = vec![Vec::new(); entries.len()];
        let size = |at: usize| entries[at]["size"].as_u64().unwrap() as usize;
        let mut left = (0..entries.len()).filter(|&at| size(at) > 0).count();
        while left > 0 {
            match self.next_frame().await.expect("closed during download") {
                Frame::Data { id, payload } => {
                    assert!(!payload.is_empty(), "empty data frame");
                    let at = id as usize - 1;
                    data[at].extend_from_slice(&payload);
                    assert!(data[at].len() <= size(at), "too much data for file {id}");
                    if data[at].len() == size(at) {
                        left -= 1;
                    }
                }
                Frame::Json(json) => {
                    panic!("unexpected message {}", String::from_utf8_lossy(&json))
                }
            }
        }
        entries
            .iter()
            .zip(data)
            .map(|(entry, bytes)| {
                let sha = hex(&Sha256::digest(&bytes));
                assert_eq!(entry["sha256"], sha.as_str(), "{}", entry["path"]);
                (entry["path"].as_str().unwrap().to_string(), bytes)
            })
            .collect()
    }

    /// Skips data and other messages until a kick, then sees the connection closed.
    pub async fn expect_kick(&mut self, reason: &str) {
        loop {
            match self
                .next_frame()
                .await
                .unwrap_or_else(|| panic!("closed without kick {reason}"))
            {
                Frame::Data { .. } => {}
                Frame::Json(json) => {
                    let message: Value = serde_json::from_slice(&json).unwrap();
                    assert_ne!(
                        message["type"], "welcome",
                        "welcomed instead of kick {reason}"
                    );
                    if message["type"] == "kick" {
                        assert_eq!(message["reason"], reason, "{message}");
                        break;
                    }
                }
            }
        }
        self.expect_closed().await;
    }

    pub async fn expect_closed(&mut self) {
        while let Some(frame) = self.next_frame().await {
            if let Frame::Json(json) = frame {
                panic!("expected close, got {}", String::from_utf8_lossy(&json));
            }
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
