use std::net::Ipv4Addr;
use std::time::Duration;

use serde::Deserialize;

pub const REGISTRY_URL: &str = "https://masterlist.ts2mp.workers.dev";
const REGISTRY_ENV: &str = "TS2MP_REGISTRY_URL";
const TIMEOUT: Duration = Duration::from_secs(5);
pub const MAX_SERVERS: usize = 1000;

#[derive(Deserialize)]
struct List {
    v: u32,
    servers: Vec<serde_json::Value>,
}

pub fn base_url() -> String {
    std::env::var(REGISTRY_ENV)
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| REGISTRY_URL.to_string())
}

/// `None` when the body is not `{"v":1,"servers":[...]}`; entries that are not IPv4 strings are skipped.
pub fn parse_list(body: &[u8]) -> Option<Vec<Ipv4Addr>> {
    let list: List = serde_json::from_slice(body).ok()?;
    if list.v != 1 {
        return None;
    }
    let mut out: Vec<Ipv4Addr> = Vec::new();
    for ip in list.servers.iter().filter_map(|v| v.as_str()?.parse::<Ipv4Addr>().ok()) {
        if out.len() == MAX_SERVERS {
            break;
        }
        if !out.contains(&ip) {
            out.push(ip);
        }
    }
    Some(out)
}

/// `None` means the registry is unavailable: timeout, non-200 answer, or a body that is not the v1 list.
pub async fn fetch_list() -> Option<Vec<Ipv4Addr>> {
    fetch_list_from(&base_url()).await
}

async fn fetch_list_from(base: &str) -> Option<Vec<Ipv4Addr>> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("ts2mp-launcher/", env!("CARGO_PKG_VERSION")))
        .timeout(TIMEOUT)
        .build()
        .ok()?;
    let url = format!("{}/v1/servers", base.trim_end_matches('/'));
    let res = client.get(url).send().await.ok()?;
    if res.status() != reqwest::StatusCode::OK {
        return None;
    }
    parse_list(&res.bytes().await.ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_list_reads_v1_and_skips_non_ipv4() {
        let body = br#"{"v":1,"servers":["203.0.113.4","2001:db8::1",42,"nope","198.51.100.7","203.0.113.4"]}"#;
        let got = parse_list(body).unwrap();
        assert_eq!(got, ["203.0.113.4".parse::<Ipv4Addr>().unwrap(), "198.51.100.7".parse().unwrap()]);
    }

    #[test]
    fn parse_list_refuses_other_shapes() {
        assert!(parse_list(br#"{"v":2,"servers":[]}"#).is_none());
        assert!(parse_list(br#"{"error":"not_found"}"#).is_none());
        assert!(parse_list(b"<html>error 1027</html>").is_none());
    }

    /// Serves one raw HTTP response and returns the base URL.
    async fn serve_once(response: &'static str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await;
            sock.write_all(response.as_bytes()).await.unwrap();
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn fetch_reads_list_from_registry() {
        let body = r#"{"v":1,"servers":["203.0.113.4"]}"#;
        let resp: &'static str = Box::leak(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .into_boxed_str(),
        );
        let base = serve_once(resp).await;
        assert_eq!(fetch_list_from(&base).await.unwrap(), ["203.0.113.4".parse::<Ipv4Addr>().unwrap()]);
    }

    #[tokio::test]
    async fn fetch_treats_error_page_as_unavailable() {
        let base = serve_once("HTTP/1.1 503 Service Unavailable\r\nContent-Length: 4\r\nConnection: close\r\n\r\n1027").await;
        assert!(fetch_list_from(&base).await.is_none());
    }

    #[test]
    fn parse_list_keeps_at_most_1000() {
        let ips: Vec<String> = (0..1200u32).map(|i| format!("\"10.{}.{}.1\"", i / 256, i % 256)).collect();
        let body = format!(r#"{{"v":1,"servers":[{}]}}"#, ips.join(","));
        assert_eq!(parse_list(body.as_bytes()).unwrap().len(), MAX_SERVERS);
    }
}
