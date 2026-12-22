mod common;

use std::time::{Duration, Instant};

use common::{Client, start_server};
use serde_json::json;
use ts2mp_server::protocol::{Frame, encode_json};
use ts2mp_server::server::Timeouts;

const SHORT: Timeouts = Timeouts {
    hello: Duration::from_millis(300),
    silence: Duration::from_secs(1),
    password_window: Duration::from_secs(60),
};
const LOT: (&str, &[u8]) = ("N001/Lots/N001_Lot1.package", b"lot");

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

#[tokio::test]
async fn no_hello_closed() {
    let (s, _d) = start_server(&[LOT], "", SHORT).await;
    let started = Instant::now();
    let mut c = Client::connect(s.tcp_port()).await;
    c.expect_closed().await;
    assert_closed_at_hello_timeout(started.elapsed());
}

fn assert_closed_at_hello_timeout(elapsed: Duration) {
    assert!(
        elapsed >= Duration::from_millis(250),
        "closed after {elapsed:?}"
    );
    assert!(elapsed < Duration::from_secs(2), "closed after {elapsed:?}");
}

#[tokio::test]
async fn trickled_hello_closed_at_hello_timeout() {
    let (s, _d) = start_server(&[LOT], "", SHORT).await;
    let started = Instant::now();
    let mut c = Client::connect(s.tcp_port()).await;
    let frame = encode_json(&c.default_hello());
    let bytes = frame.iter().map(|&b| vec![b]);
    assert!(
        !c.send_slowly(bytes, Duration::from_millis(20)).await,
        "hello completed"
    );
    assert_closed_at_hello_timeout(started.elapsed());
}

#[tokio::test]
async fn messages_before_hello_do_not_extend_the_hello_timeout() {
    let (s, _d) = start_server(&[LOT], "", SHORT).await;
    let started = Instant::now();
    let mut c = Client::connect(s.tcp_port()).await;
    let chats = std::iter::repeat_with(|| encode_json(&json!({"type": "chat"}))).take(100);
    assert!(
        !c.send_slowly(chats, Duration::from_millis(50)).await,
        "still open after 5 s"
    );
    assert_closed_at_hello_timeout(started.elapsed());
}

#[tokio::test]
async fn frame_slower_than_silence_keeps_the_player() {
    let folder = "Long_folder_name_".repeat(9);
    let names: Vec<String> = (0..5000)
        .map(|i| format!("N001/{folder}/{folder}/{folder}/{i:05}"))
        .collect();
    let hood: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"lot"[..])).collect();
    let (s, _d) = start_server(&hood, "", SHORT).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello("Bob").await;
    c.recv_type("welcome").await;
    let started = Instant::now();
    c.set_read_rate(Some(1024 * 1024));
    let manifest = c.recv_type("manifest").await;
    c.set_read_rate(None);
    assert!(
        started.elapsed() > Duration::from_secs(2),
        "too fast: {:?}",
        started.elapsed()
    );
    let path = manifest["files"][0]["path"].clone();
    c.send(&json!({"type": "get", "files": [{"id": 1, "path": path}]}))
        .await;
    let Some(Frame::Data { id: 1, payload }) = c.next_frame().await else {
        panic!("no file data")
    };
    assert_eq!(payload, b"lot");
    assert_eq!(s.players().count(), 1);
}

#[tokio::test]
async fn silent_player_closed_and_removed() {
    let (s, _d) = start_server(&[LOT], "", SHORT).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello("Bob").await;
    c.recv_type("welcome").await;
    c.recv_type("manifest").await;
    let started = Instant::now();
    c.expect_closed().await;
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(900),
        "closed after {elapsed:?}"
    );
    assert!(elapsed < Duration::from_secs(4), "closed after {elapsed:?}");
    assert_eq!(s.players().count(), 0);
}

#[tokio::test]
async fn pinging_player_stays() {
    let (s, _d) = start_server(&[LOT], "", SHORT).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello("Bob").await;
    c.recv_type("welcome").await;
    c.recv_type("manifest").await;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(3) {
        tokio::time::sleep(Duration::from_millis(300)).await;
        c.send(&json!({"type": "ping"})).await;
        c.recv_type("pong").await;
    }
    assert_eq!(s.players().count(), 1);
}

#[tokio::test]
async fn slow_download_longer_than_silence_succeeds() {
    let big = pattern(4 * 1024 * 1024);
    let (s, _d) = start_server(&[("N001/big.package", &big)], "", SHORT).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello("Bob").await;
    c.recv_type("welcome").await;
    let started = Instant::now();
    let files = c.read_slowly(1024 * 1024).await;
    assert!(
        started.elapsed() > Duration::from_secs(3),
        "too fast: {:?}",
        started.elapsed()
    );
    assert_eq!(files["N001/big.package"], big);
    assert_eq!(s.players().count(), 1);
}

#[tokio::test]
async fn stalled_reader_closed() {
    let big = pattern(64 * 1024 * 1024);
    let (s, _d) = start_server(&[("N001/big.package", &big)], "", SHORT).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello("Bob").await;
    c.recv_type("welcome").await;
    c.recv_type("manifest").await;
    c.send(&json!({"type": "get", "files": [{"id": 1, "path": "N001/big.package"}]}))
        .await;
    assert!(matches!(
        c.next_frame().await,
        Some(Frame::Data { id: 1, .. })
    ));
    let socket = c.stop_reading();
    let started = Instant::now();
    while s.players().count() != 0 {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "still connected after 5 s"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    socket.expect_closed().await;
}

#[tokio::test]
async fn messages_do_not_keep_a_stalled_reader() {
    let big = pattern(64 * 1024 * 1024);
    let (s, _d) = start_server(&[("N001/big.package", &big)], "", SHORT).await;
    let mut c = Client::connect(s.tcp_port()).await;
    c.hello("Bob").await;
    c.recv_type("welcome").await;
    c.recv_type("manifest").await;
    c.send(&json!({"type": "get", "files": [{"id": 1, "path": "N001/big.package"}]}))
        .await;
    let started = Instant::now();
    let unknown = encode_json(&json!({"type": "x"}));
    while s.players().count() != 0 {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "still connected after 5 s"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
        let _ = c.try_send_raw(&unknown).await;
    }
    assert!(
        started.elapsed() >= Duration::from_millis(1900),
        "closed after {:?}",
        started.elapsed()
    );
}
