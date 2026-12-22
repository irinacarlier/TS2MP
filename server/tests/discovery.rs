mod common;

use std::net::SocketAddr;
use std::time::Duration;

use common::{Client, start_server};
use serde_json::Value;
use tokio::net::UdpSocket;
use ts2mp_server::server::Timeouts;

const LOT: (&str, &[u8]) = ("N001/Lots/N001_Lot1.package", b"lot");
const DISCOVER: &[u8] = br#"{"ts2mp":"discover","v":1}"#;

async fn discover(socket: &UdpSocket, port: u16) -> Value {
    let server = SocketAddr::from(([127, 0, 0, 1], port));
    socket.send_to(DISCOVER, server).await.unwrap();
    let mut buffer = [0; 2048];
    let (n, from) = tokio::time::timeout(Duration::from_secs(5), socket.recv_from(&mut buffer))
        .await
        .expect("no reply for 5 s")
        .unwrap();
    assert_eq!(from, server);
    serde_json::from_slice(&buffer[..n]).unwrap()
}

#[tokio::test]
async fn udp_reply_counts_players() {
    let (s, _d) = start_server(&[LOT], "disabled_packs = 4, 1\n", Timeouts::default()).await;
    let udp_port = s.udp_port().expect("discovery not started");
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    assert_eq!(discover(&socket, udp_port).await["players"], 0);

    let mut c = Client::connect(s.tcp_port()).await;
    c.hello("Bob").await;
    c.recv_type("welcome").await;
    let reply = discover(&socket, udp_port).await;
    assert_eq!(reply["players"], 1);
    assert_eq!(reply["port"], s.tcp_port());
    assert_eq!(
        reply["mod_version"],
        ts2mp_server::identity::ACCEPTED_MOD_VERSION
    );
    assert_eq!(reply["disabled_packs"], serde_json::json!([1, 4]));
    assert_eq!(reply["password"], false);
}

#[tokio::test]
async fn udp_reply_says_a_password_is_set() {
    let (s, _d) = start_server(&[LOT], "password = s3cret\n", Timeouts::default()).await;
    let udp_port = s.udp_port().expect("discovery not started");
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let reply = discover(&socket, udp_port).await;
    assert_eq!(reply["password"], true);
    assert!(!reply.to_string().contains("s3cret"));
}

#[tokio::test]
async fn bad_datagrams_do_not_stop_discovery() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let udp_port = s.udp_port().expect("discovery not started");
    let server = SocketAddr::from(([127, 0, 0, 1], udp_port));
    // A requester gone before its reply makes Windows report an error on the next receive.
    let gone = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    gone.send_to(DISCOVER, server).await.unwrap();
    drop(gone);
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    socket.send_to(&[b' '; 4000], server).await.unwrap();
    socket.send_to(b"junk", server).await.unwrap();
    assert_eq!(discover(&socket, udp_port).await["ts2mp"], "server");
}

#[tokio::test]
async fn stop_releases_the_udp_port() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let udp_port = s.udp_port().expect("discovery not started");
    s.stop().await;
    UdpSocket::bind(("127.0.0.1", udp_port))
        .await
        .expect("UDP port still in use");
}

#[tokio::test]
async fn replies_to_one_address_are_limited_to_five_per_second() {
    let (s, _d) = start_server(&[LOT], "", Timeouts::default()).await;
    let udp_port = s.udp_port().expect("discovery not started");
    let server = SocketAddr::from(([127, 0, 0, 1], udp_port));
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    for _ in 0..10 {
        socket.send_to(DISCOVER, server).await.unwrap();
    }
    let mut buffer = [0; 2048];
    let mut replies = 0;
    while let Ok(received) =
        tokio::time::timeout(Duration::from_millis(500), socket.recv_from(&mut buffer)).await
    {
        received.unwrap();
        replies += 1;
    }
    assert_eq!(replies, 5);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(discover(&socket, udp_port).await["ts2mp"], "server");
}
