use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use ts2mp_server::announce::{Announcer, Registry};
use ts2mp_server::identity::SERVER_VERSION;

const WAIT: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_millis(50);

/// A registry answering each request with the next scripted status (the last one repeats)
/// after `delay`; `None` reads the request and never answers. `events` lists each request
/// line when read and `answered` once its answer is written.
struct FakeRegistry {
    url: String,
    requests: UnboundedReceiver<String>,
    events: Arc<Mutex<Vec<String>>>,
}

impl FakeRegistry {
    async fn start(script: &[Option<u16>]) -> Self {
        Self::start_slow(script, Duration::ZERO).await
    }

    async fn start_slow(script: &[Option<u16>], delay: Duration) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (sender, requests) = mpsc::unbounded_channel();
        let script = Arc::new(Mutex::new(script.to_vec()));
        let events = Arc::new(Mutex::new(Vec::new()));
        let logged = events.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let status = {
                    let mut script = script.lock().unwrap();
                    if script.len() > 1 {
                        script.remove(0)
                    } else {
                        script[0]
                    }
                };
                let answering = Answer {
                    status,
                    delay,
                    requests: sender.clone(),
                    events: logged.clone(),
                };
                tokio::spawn(answering.send(stream));
            }
        });
        Self {
            url,
            requests,
            events,
        }
    }

    async fn next_request(&mut self) -> String {
        tokio::time::timeout(WAIT, self.requests.recv())
            .await
            .expect("no request for 5 s")
            .unwrap()
    }
}

struct Answer {
    status: Option<u16>,
    delay: Duration,
    requests: UnboundedSender<String>,
    events: Arc<Mutex<Vec<String>>>,
}

impl Answer {
    async fn send(self, mut stream: TcpStream) {
        let mut head = Vec::new();
        let mut byte = [0; 1];
        while !head.ends_with(b"\r\n\r\n") {
            match stream.read(&mut byte).await {
                Ok(1) => head.push(byte[0]),
                _ => return,
            }
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        let line = head.lines().next().unwrap_or_default().to_owned();
        self.events.lock().unwrap().push(line);
        let _ = self.requests.send(head);
        let Some(status) = self.status else {
            std::future::pending::<()>().await;
            return;
        };
        tokio::time::sleep(self.delay).await;
        let body = match status {
            403 => r#"{"error":"blocked"}"#,
            429 => r#"{"error":"too_soon"}"#,
            400 => r#"{"error":"ipv4_only"}"#,
            _ => "",
        };
        let response = format!(
            "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes()).await;
        let _ = stream.shutdown().await;
        self.events.lock().unwrap().push("answered".to_owned());
    }
}

struct Lines(UnboundedReceiver<String>);

impl Lines {
    fn sink() -> (impl FnMut(String) + Send + 'static, Self) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (
            move |line| {
                let _ = sender.send(line);
            },
            Self(receiver),
        )
    }

    fn drain(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        while let Ok(line) = self.0.try_recv() {
            lines.push(line);
        }
        lines
    }
}

async fn announcer(fake: &FakeRegistry) -> (Announcer, Lines) {
    let (emit, lines) = Lines::sink();
    let registry = Registry::new(&fake.url).unwrap();
    (Announcer::start(registry, EVERY, emit), lines)
}

async fn wait_requests(fake: &mut FakeRegistry, count: usize) -> Vec<String> {
    let mut requests = Vec::new();
    for _ in 0..count {
        requests.push(fake.next_request().await);
    }
    tokio::time::sleep(EVERY / 2).await;
    requests
}

#[tokio::test]
async fn first_success_is_announced_once() {
    let mut fake = FakeRegistry::start(&[Some(204)]).await;
    let (announcer, mut lines) = announcer(&fake).await;
    let requests = wait_requests(&mut fake, 3).await;
    let first = &requests[0];
    assert!(
        first.starts_with("POST /v1/announce HTTP/1.1\r\n"),
        "{first}"
    );
    assert!(
        first
            .to_lowercase()
            .contains(&format!("user-agent: ts2mp-server/{SERVER_VERSION}\r\n")),
        "{first}"
    );
    assert_eq!(lines.drain(), ["Listed on the public server list"]);
    drop(announcer);
}

#[tokio::test]
async fn failure_is_warned_once_then_recovery_is_announced() {
    let script = [Some(204), Some(503), Some(500), Some(503), Some(204)];
    let mut fake = FakeRegistry::start(&script).await;
    let (_announcer, mut lines) = announcer(&fake).await;
    wait_requests(&mut fake, 6).await;
    let lines = lines.drain();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[0], "Listed on the public server list");
    assert!(
        lines[1].starts_with("Warning: the public server list is unavailable"),
        "{}",
        lines[1]
    );
    assert_eq!(lines[2], "Back on the public server list");
}

#[tokio::test]
async fn blocked_ip_is_warned_once() {
    let mut fake = FakeRegistry::start(&[Some(403)]).await;
    let (_announcer, mut lines) = announcer(&fake).await;
    wait_requests(&mut fake, 3).await;
    assert_eq!(
        lines.drain(),
        [
            "Warning: the maintainer of the public server list blocked this IP address, \
             the server stays off the list"
        ]
    );
}

#[tokio::test]
async fn too_soon_counts_as_listed() {
    let mut fake = FakeRegistry::start(&[Some(429), Some(204)]).await;
    let (_announcer, mut lines) = announcer(&fake).await;
    wait_requests(&mut fake, 3).await;
    assert_eq!(lines.drain(), ["Listed on the public server list"]);
}

#[tokio::test]
async fn unreachable_registry_is_unavailable() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let (emit, mut lines) = Lines::sink();
    let _announcer = Announcer::start(Registry::new(&url).unwrap(), EVERY, emit);
    // Windows retries a refused connection for about 2 s.
    let first = tokio::time::timeout(WAIT, lines.0.recv())
        .await
        .expect("no line for 5 s")
        .unwrap();
    assert_eq!(
        first,
        "Warning: the public server list is unavailable (cannot connect), the server keeps trying"
    );
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(lines.drain(), Vec::<String>::new());
}

#[tokio::test]
async fn stop_withdraws() {
    let mut fake = FakeRegistry::start(&[Some(204)]).await;
    let (announcer, _lines) = announcer(&fake).await;
    wait_requests(&mut fake, 1).await;
    assert!(announcer.stop().await);
    let mut last = fake.next_request().await;
    while last.starts_with("POST /v1/announce ") {
        last = fake.next_request().await;
    }
    assert!(last.starts_with("POST /v1/withdraw HTTP/1.1\r\n"), "{last}");
}

#[tokio::test]
async fn withdraw_gives_up_after_two_seconds() {
    let mut fake = FakeRegistry::start(&[None]).await;
    let registry = Registry::new(&fake.url).unwrap();
    let started = Instant::now();
    assert!(!registry.withdraw().await);
    let elapsed = started.elapsed();
    assert!(
        (Duration::from_millis(1900)..Duration::from_millis(2600)).contains(&elapsed),
        "{elapsed:?}"
    );
    assert!(fake.next_request().await.starts_with("POST /v1/withdraw "));
}

#[tokio::test]
async fn stop_lets_the_announce_in_flight_finish_before_withdrawing() {
    let mut fake = FakeRegistry::start_slow(&[Some(204)], Duration::from_millis(600)).await;
    let (announcer, _lines) = announcer(&fake).await;
    assert!(fake.next_request().await.starts_with("POST /v1/announce "));
    let started = Instant::now();
    assert!(announcer.stop().await);
    assert!(
        started.elapsed() <= Duration::from_millis(2100),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(
        *fake.events.lock().unwrap(),
        [
            "POST /v1/announce HTTP/1.1",
            "answered",
            "POST /v1/withdraw HTTP/1.1",
            "answered"
        ]
    );
}

#[tokio::test]
async fn stop_gives_up_after_two_seconds_when_the_announce_hangs() {
    let mut fake = FakeRegistry::start(&[None]).await;
    let (announcer, _lines) = announcer(&fake).await;
    fake.next_request().await;
    let started = Instant::now();
    assert!(!announcer.stop().await);
    let elapsed = started.elapsed();
    assert!(
        (Duration::from_millis(1900)..Duration::from_millis(2600)).contains(&elapsed),
        "{elapsed:?}"
    );
}

#[tokio::test]
async fn stop_withdraws_even_when_the_announce_in_flight_hangs() {
    let mut fake = FakeRegistry::start(&[None, Some(204)]).await;
    let (announcer, _lines) = announcer(&fake).await;
    assert!(fake.next_request().await.starts_with("POST /v1/announce "));
    let started = Instant::now();
    assert!(announcer.stop().await);
    let elapsed = started.elapsed();
    assert!(elapsed <= Duration::from_millis(2100), "{elapsed:?}");
    assert!(
        fake.next_request()
            .await
            .starts_with("POST /v1/withdraw HTTP/1.1\r\n")
    );
}
