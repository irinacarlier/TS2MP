mod common;

use std::time::{Duration, Instant};

use common::{Client, READ_TIMEOUT, start_server, start_server_in};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use ts2mp_server::auth;
use ts2mp_server::bans::Ban;
use ts2mp_server::console::Console;
use ts2mp_server::packs::expected_packs;
use ts2mp_server::protocol::{Frame, FrameDecoder, encode_json, msg_challenge, msg_welcome};
use ts2mp_server::server::Timeouts;

const MANAGER: (&str, &[u8]) = ("NeighborhoodManager.package", b"m");
const LOT: (&str, &[u8]) = ("N001/Lots/N001_Lot1.package", b"lot");

async fn welcomed(port: u16, nickname: &str) -> Client {
    let mut c = Client::connect(port).await;
    c.hello(nickname).await;
    c.recv_type("welcome").await;
    c
}

#[tokio::test]
async fn full_download_matches_files() {
    let big = vec![7u8; 600 * 1024]; // 3 chunks
    let (s, _d) = start_server(
        &[("N001/a.package", &big), ("N001/empty", b""), MANAGER],
        "",
        Timeouts::default(),
    )
    .await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello("Élodie").await;
    assert_eq!(c.recv().await.unwrap()["type"], "welcome");
    let files = c.download_all().await;
    assert_eq!(
        (files["N001/a.package"].len(), files["N001/empty"].len()),
        (big.len(), 0)
    );
    assert_eq!(files["NeighborhoodManager.package"], b"m");
    assert_eq!(s.hood_summary(), (3, big.len() as u64 + 1));
}

#[tokio::test]
async fn welcome_carries_the_server_name() {
    let (s, _d) = start_server(&[LOT], "name = Les Lilas\n", Timeouts::default()).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello("Bob").await;
    assert_eq!(c.recv_type("welcome").await["server_name"], "Les Lilas");
}

#[tokio::test]
async fn each_kick_reason() {
    let cfg = "disabled_packs = 1\nmax_players = 1\n";
    let (s, _d) = start_server(&[LOT], cfg, Timeouts::default()).await;
    for (reason, key, value) in [
        ("protocol", "protocol", json!(1)),
        ("mod_version", "mod_version", json!("0.0.3")),
        ("mod_version", "mod_sha256", json!("00")),
        ("game_version", "game_version", json!("1.10.8")),
        ("identity", "key", json!("00")),
        ("packs", "packs", json!(expected_packs(&[]))),
        ("nickname", "nickname", json!("ab")),
        ("nickname", "nickname", json!("Bob\nAlice")),
    ] {
        let mut c = Client::connect(s.tcp_port()).await;
        c.hello_with(|h| h[key] = value).await;
        c.expect_kick(reason).await;
    }
    assert_eq!(s.players().count(), 0);
    welcomed(s.tcp_port(), "Bob").await;
}

#[tokio::test]
async fn malformed_hello_is_kicked_for_protocol() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.send(&json!({"type": "hello", "protocol": 2})).await;
    c.expect_kick("protocol").await;
}

#[tokio::test]
async fn dev_mode_accepts_any_sha() {
    let (s, _d) = start_server(&[LOT], "dev_mode = true\n", Timeouts::default()).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello_with(|h| h["mod_sha256"] = "00".into()).await;
    c.recv_type("welcome").await;
}

#[tokio::test]
async fn same_nickname_twice_then_after_leave() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut a = welcomed(s.tcp_port(), "Bob").await;
    let mut b = Client::connect(s.tcp_port()).await;
    b.hello("bob").await;
    b.expect_kick("nickname").await;
    a.send(&json!({"type": "bye"})).await;
    drop(a);
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let mut c = Client::connect(s.tcp_port()).await;
        c.hello("Bob").await;
        let reply = c.recv().await.unwrap();
        if reply["type"] == "welcome" {
            break;
        }
        assert_eq!(reply, json!({"type": "kick", "reason": "nickname"}));
        assert!(Instant::now() < deadline, "Bob still taken after 1 s");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn server_full() {
    let (s, _d) = start_server(&[LOT], "max_players = 1\n", Timeouts::default()).await;
    let _a = welcomed(s.tcp_port(), "Alice").await;
    let mut b = Client::connect(s.tcp_port()).await;
    b.hello("Bob").await;
    b.expect_kick("full").await;
}

#[tokio::test]
async fn get_unknown_path_gets_file_error() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut c = welcomed(s.tcp_port(), "Bob").await;
    c.recv_type("manifest").await;
    c.send(&json!({"type": "get", "files": [{"id": 1, "path": "../x"}]}))
        .await;
    assert_eq!(
        c.recv().await.unwrap(),
        json!({"type": "file_error", "id": 1, "reason": "not_found"})
    );
}

#[tokio::test]
async fn file_error_skips_the_rest_of_the_batch() {
    let (s, _d) = start_server(&[LOT, MANAGER], "", Timeouts::default()).await;
    let mut c = welcomed(s.tcp_port(), "Bob").await;
    c.recv_type("manifest").await;
    let files = json!([
        {"id": 1, "path": "nope"},
        {"id": 2, "path": "NeighborhoodManager.package"},
    ]);
    c.send(&json!({"type": "get", "files": files})).await;
    assert_eq!(
        c.recv().await.unwrap(),
        json!({"type": "file_error", "id": 1, "reason": "not_found"})
    );
    c.send(&json!({"type": "ping"})).await;
    c.recv_type("pong").await;
}

#[tokio::test]
async fn changed_file_gets_file_error() {
    let (s, d) = start_server(&[LOT], "", Timeouts::default()).await;
    std::fs::write(d.path().join("Neighborhoods").join(LOT.0), b"longer").unwrap();
    let mut c = welcomed(s.tcp_port(), "Bob").await;
    c.recv_type("manifest").await;
    c.send(&json!({"type": "get", "files": [{"id": 4, "path": LOT.0}]}))
        .await;
    assert_eq!(
        c.recv().await.unwrap(),
        json!({"type": "file_error", "id": 4, "reason": "changed"})
    );
}

#[tokio::test]
async fn admin_kick_mid_download_arrives_between_chunks() {
    let big: Vec<u8> = (0..64 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    let (s, _d) = start_server(&[("N001/big.package", &big)], "", Timeouts::default()).await;
    let mut c = welcomed(s.tcp_port(), "Bob").await;
    c.recv_type("manifest").await;
    c.send(&json!({"type": "get", "files": [{"id": 1, "path": "N001/big.package"}]}))
        .await;
    assert!(matches!(
        c.next_frame().await,
        Some(Frame::Data { id: 1, .. })
    ));
    assert!(s.players().kick("Bob", None));
    let mut more = 0;
    loop {
        match c.next_frame().await.expect("closed before the kick") {
            Frame::Data { payload, .. } => more += payload.len(),
            Frame::Json(json) => {
                let message: serde_json::Value = serde_json::from_slice(&json).unwrap();
                assert_eq!(message, json!({"type": "kick", "reason": "admin"}));
                break;
            }
        }
        assert!(
            more < 4 * 1024 * 1024,
            "kick still not sent after {more} more bytes"
        );
    }
    c.expect_closed().await;
    assert_eq!(s.players().count(), 0);
}

#[tokio::test]
async fn admin_kick_text_is_sent() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut c = welcomed(s.tcp_port(), "Bob").await;
    assert!(s.players().kick("bob", Some("see you".into())));
    let mut message = c.recv().await.unwrap();
    if message["type"] == "manifest" {
        message = c.recv().await.unwrap();
    }
    assert_eq!(
        message,
        json!({"type": "kick", "reason": "admin", "text": "see you"})
    );
    c.expect_closed().await;
    assert_eq!(s.players().count(), 0);
}

#[tokio::test]
async fn stop_kicks_everyone_with_shutdown() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut a = welcomed(s.tcp_port(), "Alice").await;
    let mut b = welcomed(s.tcp_port(), "Bob").await;
    let mut waiting = Client::connect(s.tcp_port()).await;
    let started = Instant::now();
    let stop = tokio::spawn(s.stop());
    a.expect_kick("shutdown").await;
    b.expect_kick("shutdown").await;
    waiting.expect_kick("shutdown").await;
    stop.await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[tokio::test]
async fn stop_returns_when_a_client_stops_reading() {
    let big = vec![1u8; 16 * 1024 * 1024];
    let (s, _d) = start_server(&[("N001/big.package", &big)], "", Timeouts::default()).await;
    let mut c = welcomed(s.tcp_port(), "Bob").await;
    c.recv_type("manifest").await;
    c.send(&json!({"type": "get", "files": [{"id": 1, "path": "N001/big.package"}]}))
        .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let started = Instant::now();
    s.stop().await;
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[tokio::test]
async fn bad_frame_closes_without_crashing() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.send_raw(&[1, 0, 0, 0, 9]).await;
    c.expect_closed().await;
    welcomed(s.tcp_port(), "Bob").await;
}

#[tokio::test]
async fn protocol_misuse_closes_the_connection() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let get = json!({"type": "get", "files": []});
    let mut early_get = Client::connect(s.tcp_port()).await;
    early_get.send(&get).await;
    early_get.expect_closed().await;

    let mut twice = welcomed(s.tcp_port(), "Bob").await;
    twice.recv_type("manifest").await;
    twice.hello("Bob").await;
    twice.expect_closed().await;

    let mut data = welcomed(s.tcp_port(), "Carol").await;
    data.recv_type("manifest").await;
    data.send_raw(&[6, 0, 0, 0, 2, 1, 0, 0, 0, 0xff]).await;
    data.expect_closed().await;
    assert_eq!(s.players().count(), 0);
}

#[tokio::test]
async fn unknown_messages_are_ignored() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.send(&json!({"type": "chat"})).await;
    c.hello("Bob").await;
    c.recv_type("welcome").await;
    c.recv_type("manifest").await;
    c.send(&json!({"type": "chat"})).await;
    c.send(&json!({"type": "ping"})).await;
    c.recv_type("pong").await;
}

#[tokio::test]
async fn ping_gets_pong_and_counts() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut c = welcomed(s.tcp_port(), "Bob").await;
    c.recv_type("manifest").await;
    c.send(&json!({"type": "ping"})).await;
    c.recv_type("pong").await;
    assert_eq!(s.players().count(), 1);
    c.send(&json!({"type": "bye"})).await;
    c.expect_closed().await;
    assert_eq!(s.players().count(), 0);
}

#[tokio::test]
async fn state_follows_download_and_ready() {
    use ts2mp_server::players::PlayerState;
    let (s, _d) = start_server(&[LOT, MANAGER], "", Timeouts::default()).await;
    let mut c = welcomed(s.tcp_port(), "Bob").await;
    assert_eq!(
        s.players().list()[0].state,
        PlayerState::Downloading { sent: 0, total: 0 }
    );
    c.download_all().await;
    c.send(&json!({"type": "ping"})).await;
    c.recv_type("pong").await;
    assert_eq!(
        s.players().list()[0].state,
        PlayerState::Downloading { sent: 4, total: 4 }
    );
    c.send(&json!({"type": "ready"})).await;
    c.send(&json!({"type": "ping"})).await;
    c.recv_type("pong").await;
    assert_eq!(s.players().list()[0].state, PlayerState::Playing);
}

#[tokio::test]
async fn bind_error_names_the_address() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let taken = std::net::SocketAddr::from(([127, 0, 0, 1], s.tcp_port()));
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("Neighborhoods/N001")).unwrap();
    std::fs::write(dir.path().join("Neighborhoods/N001/m"), b"m").unwrap();
    let (config, _) = ts2mp_server::config::parse("game_version = 1.10.7\n", dir.path()).unwrap();
    let options = ts2mp_server::server::ServerOptions {
        config,
        tcp_addr: taken,
        udp_addr: None,
        timeouts: Timeouts::default(),
        send_buffer: None,
        bans: ts2mp_server::bans::Bans::load(&dir.path().join("bans.json")).unwrap(),
    };
    let error = ts2mp_server::server::Server::start(options)
        .await
        .err()
        .unwrap();
    assert!(error.contains(&taken.to_string()), "{error}");
}

#[tokio::test]
async fn large_frame_before_hello_is_closed_at_once() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let started = Instant::now();
    let mut c = Client::connect(s.tcp_port()).await;
    let mut frame = ((64 * 1024 + 2) as u32).to_le_bytes().to_vec();
    frame.push(1);
    frame.extend_from_slice(&[b' '; 1000]);
    c.send_raw(&frame).await;
    c.expect_closed().await;
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "closed after {:?}",
        started.elapsed()
    );
    welcomed(s.tcp_port(), "Bob").await;
}

#[tokio::test]
async fn fifth_connection_without_hello_from_one_address_is_closed() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut waiting = Vec::new();
    for _ in 0..4 {
        waiting.push(Client::connect(s.tcp_port()).await);
    }
    let started = Instant::now();
    let mut fifth = Client::connect(s.tcp_port()).await;
    fifth.expect_closed().await;
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "closed after {:?}",
        started.elapsed()
    );
    let mut first = waiting.remove(0);
    first.hello("Alice").await;
    first.recv_type("welcome").await;
    welcomed(s.tcp_port(), "Bob").await;
}

async fn stalled_downloader(port: u16) -> common::RawSocket {
    let mut c = welcomed(port, "Bob").await;
    c.recv_type("manifest").await;
    c.send(&json!({"type": "get", "files": [{"id": 1, "path": "N001/big.package"}]}))
        .await;
    assert!(matches!(
        c.next_frame().await,
        Some(Frame::Data { id: 1, .. })
    ));
    let socket = c.stop_reading();
    tokio::time::sleep(Duration::from_millis(500)).await;
    socket
}

#[tokio::test]
async fn admin_kick_frees_the_slot_of_a_stalled_reader() {
    let big = vec![1u8; 64 * 1024 * 1024];
    let (s, _d) = start_server(&[("N001/big.package", &big)], "", Timeouts::default()).await;
    let socket = stalled_downloader(s.tcp_port()).await;
    assert!(s.players().kick("Bob", None));
    let started = Instant::now();
    while s.players().count() != 0 {
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "still connected after 1.5 s"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    socket.expect_closed().await;
}

#[tokio::test]
async fn stop_is_prompt_with_a_stalled_reader() {
    let big = vec![1u8; 64 * 1024 * 1024];
    let (s, _d) = start_server(&[("N001/big.package", &big)], "", Timeouts::default()).await;
    let players = s.players();
    let _socket = stalled_downloader(s.tcp_port()).await;
    let started = Instant::now();
    s.stop().await;
    assert!(
        started.elapsed() < Duration::from_millis(1900),
        "stopped after {:?}",
        started.elapsed()
    );
    assert_eq!(players.count(), 0);
}

#[tokio::test]
async fn admin_kick_reaches_a_slow_reader() {
    let big = vec![1u8; 64 * 1024 * 1024];
    let (s, _d) = start_server(&[("N001/big.package", &big)], "", Timeouts::default()).await;
    let mut c = welcomed(s.tcp_port(), "Bob").await;
    c.recv_type("manifest").await;
    c.send(&json!({"type": "get", "files": [{"id": 1, "path": "N001/big.package"}]}))
        .await;
    c.set_read_rate(Some(150 * 1024));
    assert!(matches!(
        c.next_frame().await,
        Some(Frame::Data { id: 1, .. })
    ));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.players().kick("Bob", Some("bye".into())));
    let started = Instant::now();
    while s.players().count() != 0 {
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "still listed after 500 ms"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    loop {
        match c.next_frame().await.expect("closed before the kick") {
            Frame::Data { .. } => {}
            Frame::Json(json) => {
                let message: serde_json::Value = serde_json::from_slice(&json).unwrap();
                assert_eq!(
                    message,
                    json!({"type": "kick", "reason": "admin", "text": "bye"})
                );
                break;
            }
        }
    }
}

#[tokio::test]
async fn refused_hello_keeps_its_pending_slot_until_closed() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut refused = Vec::new();
    for _ in 0..4 {
        refused.push(Client::connect(s.tcp_port()).await);
    }
    for c in &mut refused {
        c.hello_with(|h| h["protocol"] = json!(1)).await;
    }
    for c in &mut refused {
        c.recv_type("kick").await;
    }
    let started = Instant::now();
    let mut fifth = Client::connect(s.tcp_port()).await;
    fifth.expect_closed().await;
    assert!(
        started.elapsed() < Duration::from_millis(1000),
        "closed after {:?}",
        started.elapsed()
    );
    drop(refused);
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let mut c = Client::connect(s.tcp_port()).await;
        c.hello("Bob").await;
        if c.recv().await.is_some() {
            break;
        }
        assert!(Instant::now() < deadline, "slots still taken after 1 s");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn v2_client_sends_its_key_and_answers_the_challenge() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut client = Client::connect(port).await;
    let (mut server, _) = listener.accept().await.unwrap();
    client.v2 = true;
    client.hello("Bob").await;

    let mut decoder = FrameDecoder::new();
    let hello = read_json(&mut server, &mut decoder).await;
    assert_eq!(hello["protocol"], 2);
    assert_eq!(hello["password"], "");
    let key = auth::parse_key(hello["key"].as_str().unwrap()).unwrap();

    let nonce = auth::new_nonce();
    server.write_all(&msg_challenge(&nonce)).await.unwrap();
    server
        .write_all(&encode_json(&msg_welcome("Home")))
        .await
        .unwrap();
    client.recv_type("welcome").await;

    let proof = read_json(&mut server, &mut decoder).await;
    assert_eq!(proof["type"], "proof");
    let signature = proof["signature"].as_str().unwrap();
    assert!(auth::verify_proof(&key, &nonce, signature));
}

async fn read_json(stream: &mut TcpStream, decoder: &mut FrameDecoder) -> Value {
    let mut buffer = [0; 4096];
    loop {
        let n = tokio::time::timeout(READ_TIMEOUT, stream.read(&mut buffer))
            .await
            .expect("peer sent nothing for 5 s")
            .unwrap();
        assert!(n > 0, "closed");
        if let Some(frame) = decoder.feed(&buffer[..n]).unwrap().pop() {
            let Frame::Json(json) = frame else {
                panic!("data frame");
            };
            return serde_json::from_slice(&json).unwrap();
        }
    }
}

fn ban(key: Option<String>, ip: Option<std::net::IpAddr>, reason: &str) -> Ban {
    Ban {
        key,
        ip,
        nickname: "Bob".into(),
        reason: reason.into(),
        date: "2026-12-22".into(),
    }
}

const LOCALHOST: std::net::IpAddr = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
const PASSWORD_CFG: &str = "password = a b#c=d é\n";

#[tokio::test]
async fn v1_hello_is_kicked_with_protocol() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.v2 = false;
    c.hello("Bob").await;
    assert_eq!(
        c.recv().await.unwrap(),
        json!({"type": "kick", "reason": "protocol"})
    );
    c.expect_closed().await;
}

#[tokio::test]
async fn malformed_key_is_kicked_with_identity_before_any_challenge() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let upper = Client::connect(s.tcp_port()).await.key_hex().to_uppercase();
    for bad in [json!(null), json!(""), json!(upper), json!(7)] {
        let mut c = Client::connect(s.tcp_port()).await;
        let missing = bad.is_null();
        c.hello_with(|h| {
            if missing {
                h.as_object_mut().unwrap().remove("key");
            } else {
                h["key"] = bad.clone();
            }
        })
        .await;
        let expected = if bad.is_number() {
            "protocol"
        } else {
            "identity"
        };
        assert_eq!(
            c.recv().await.unwrap(),
            json!({"type": "kick", "reason": expected}),
            "{bad}"
        );
        c.expect_closed().await;
    }
}

#[tokio::test]
async fn wrong_proof_is_kicked_with_identity() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut c = Client::connect(s.tcp_port()).await;
    let nonce = c.hello_until_challenge(|_| {}).await;
    let other = Client::connect(s.tcp_port()).await;
    c.send(&other.proof(&nonce)).await;
    c.expect_kick("identity").await;

    let mut c = Client::connect(s.tcp_port()).await;
    let nonce = c.hello_until_challenge(|_| {}).await;
    let mut flipped = c.proof(&nonce);
    let signature = flipped["signature"].as_str().unwrap().to_owned();
    let last = if signature.ends_with('0') { "1" } else { "0" };
    flipped["signature"] = format!("{}{last}", &signature[..127]).into();
    c.send(&flipped).await;
    c.expect_kick("identity").await;
    assert_eq!(s.players().count(), 0);
}

#[tokio::test]
async fn anything_but_a_proof_is_kicked_with_identity() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let ping = encode_json(&json!({"type": "ping"}));
    let chat = encode_json(&json!({"type": "chat"}));
    let bad_proof = encode_json(&json!({"type": "proof"}));
    let hello = encode_json(&Client::connect(s.tcp_port()).await.default_hello());
    let data = vec![6, 0, 0, 0, 2, 1, 0, 0, 0, 0xff];
    for frame in [ping, chat, bad_proof, hello, data] {
        let mut c = Client::connect(s.tcp_port()).await;
        c.hello_until_challenge(|_| {}).await;
        c.send_raw(&frame).await;
        c.expect_kick("identity").await;
    }
    assert_eq!(s.players().count(), 0);
}

#[tokio::test]
async fn replayed_proof_is_refused() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut first = Client::connect(s.tcp_port()).await;
    let nonce = first.hello_until_challenge(|_| {}).await;
    let proof = first.proof(&nonce);
    first.send(&proof).await;
    first.recv_type("welcome").await;
    first.recv_type("manifest").await;
    first.send(&json!({"type": "bye"})).await;
    first.expect_closed().await;

    let mut replay = Client::connect(s.tcp_port()).await;
    replay.key = first.key.clone();
    let fresh = replay.hello_until_challenge(|_| {}).await;
    assert_ne!(fresh, nonce);
    replay.send(&proof).await;
    replay.expect_kick("identity").await;
}

#[tokio::test]
async fn no_proof_within_hello_timeout_is_kicked_with_identity() {
    let timeouts = Timeouts {
        hello: Duration::from_millis(400),
        ..Timeouts::default()
    };
    let (s, _d) = start_server(&[LOT], "", timeouts).await;
    let started = Instant::now();
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello_until_challenge(|_| {}).await;
    c.expect_kick("identity").await;
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(350),
        "kicked after {elapsed:?}"
    );
    assert!(elapsed < Duration::from_secs(2), "kicked after {elapsed:?}");
}

#[tokio::test]
async fn nothing_sent_before_proof() {
    let (s, _d) = start_server(&[LOT, MANAGER], "", Timeouts::default()).await;
    let mut c = Client::connect(s.tcp_port()).await;
    let nonce = c.hello_until_challenge(|_| {}).await;
    assert!(c.is_silent_for(Duration::from_millis(500)).await);
    assert_eq!(s.players().count(), 0);
    c.send(&c.proof(&nonce)).await;
    c.recv_type("welcome").await;
    c.recv_type("manifest").await;
}

#[tokio::test]
async fn banned_key_is_kicked_with_reason_text() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut c = Client::connect(s.tcp_port()).await;
    let b = ban(Some(c.key_hex()), None, "griefing");
    s.bans().lock().unwrap().add(b).unwrap();
    c.hello("Bob").await;
    assert_eq!(
        c.recv().await.unwrap(),
        json!({"type": "kick", "reason": "banned", "text": "griefing"})
    );
    c.expect_closed().await;
    welcomed(s.tcp_port(), "Bob").await;
}

#[tokio::test]
async fn banned_ip_is_kicked() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    s.bans()
        .lock()
        .unwrap()
        .add(ban(None, Some(LOCALHOST), ""))
        .unwrap();
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello("Alice").await;
    assert_eq!(
        c.recv().await.unwrap(),
        json!({"type": "kick", "reason": "banned"})
    );
    c.expect_closed().await;
    assert_eq!(s.players().count(), 0);
}

#[tokio::test]
async fn banned_wins_over_good_password() {
    let (s, _d) = start_server(&[LOT], PASSWORD_CFG, Timeouts::default()).await;
    let mut c = Client::connect(s.tcp_port()).await;
    let b = ban(Some(c.key_hex()), None, "");
    s.bans().lock().unwrap().add(b).unwrap();
    c.hello_with(|h| h["password"] = "a b#c=d é".into()).await;
    c.expect_kick("banned").await;
}

#[tokio::test]
async fn wrong_password_is_kicked_with_password() {
    let (s, _d) = start_server(&[LOT], PASSWORD_CFG, Timeouts::default()).await;
    let long = format!("a b#c=d é{}", " ".repeat(60));
    for wrong in [json!(null), json!(""), json!("A b#c=d é"), json!(long)] {
        let mut c = Client::connect(s.tcp_port()).await;
        let missing = wrong.is_null();
        c.hello_with(|h| {
            if missing {
                h.as_object_mut().unwrap().remove("password");
            } else {
                h["password"] = wrong.clone();
            }
        })
        .await;
        c.expect_kick("password").await;
    }
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello_with(|h| h["password"] = " a b#c=d é ".into()).await;
    c.recv_type("welcome").await;
}

#[tokio::test]
async fn sixth_wrong_password_in_a_minute_is_refused_even_if_right() {
    let window = Duration::from_secs(2);
    let timeouts = Timeouts {
        password_window: window,
        ..Timeouts::default()
    };
    let (s, _d) = start_server(&[LOT], PASSWORD_CFG, timeouts).await;
    let attempt = async |password: &str| {
        let mut c = Client::connect(s.tcp_port()).await;
        c.hello_with(|h| h["password"] = password.into()).await;
        c
    };
    for _ in 0..5 {
        attempt("wrong").await.expect_kick("password").await;
    }
    let blocked_at = Instant::now();
    attempt("a b#c=d é").await.expect_kick("password").await;
    tokio::time::sleep_until((blocked_at + window).into()).await;
    attempt("a b#c=d é").await.recv_type("welcome").await;
}

#[tokio::test]
async fn open_server_ignores_password_field() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello_with(|h| h["password"] = "anything".into()).await;
    c.recv_type("welcome").await;
}

#[tokio::test]
async fn same_key_twice_is_refused() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut first = welcomed(s.tcp_port(), "Bob").await;
    first.recv_type("manifest").await;
    let mut second = Client::connect(s.tcp_port()).await;
    second.key = first.key.clone();
    second.hello("Alice").await;
    second.expect_kick("nickname").await;
    first.send(&json!({"type": "ping"})).await;
    first.recv_type("pong").await;
    assert_eq!(s.players().count(), 1);
    assert_eq!(s.players().list()[0].key, first.key_hex());
}

#[tokio::test]
async fn admitted_player_is_noted_in_recent_players() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let c = welcomed(s.tcp_port(), "Élodie").await;
    let noted = s.recent_players().lock().unwrap().find("élodie");
    assert_eq!(noted, Some((c.key_hex(), "Élodie".into(), LOCALHOST)));
    assert_eq!(s.players().list()[0].ip, LOCALHOST);
    assert!(s.recent_players().lock().unwrap().find("Bob").is_none());
}

fn console_of(s: &ts2mp_server::server::Server) -> Console {
    Console {
        players: s.players(),
        max: 8,
        bans: s.bans(),
        recent_players: s.recent_players(),
    }
}

#[tokio::test]
async fn bans_survive_restart() {
    let (s, dir) = start_server(&[LOT], "", Timeouts::default()).await;
    let mut c = welcomed(s.tcp_port(), "Bob").await;
    let reply = console_of(&s).execute("ban bob griefing").unwrap();
    assert!(reply.ends_with("banned, kicked."), "{reply}");
    let mut message = c.recv().await.unwrap();
    if message["type"] == "manifest" {
        message = c.recv().await.unwrap();
    }
    assert_eq!(
        message,
        json!({"type": "kick", "reason": "banned", "text": "griefing"})
    );
    c.expect_closed().await;
    s.stop().await;

    let (s, _dir) = start_server_in(dir, &[], "", Timeouts::default()).await;
    let mut again = Client::connect(s.tcp_port()).await;
    again.key = c.key.clone();
    again.hello("Robert").await;
    assert_eq!(
        again.recv().await.unwrap(),
        json!({"type": "kick", "reason": "banned", "text": "griefing"})
    );
    again.expect_closed().await;
    welcomed(s.tcp_port(), "Bob").await;
}
