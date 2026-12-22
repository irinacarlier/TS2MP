use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls_platform_verifier::BuilderVerifierExt;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::{MissedTickBehavior, timeout};

use crate::identity::SERVER_VERSION;

pub const REGISTRY_URL: &str = "https://masterlist.ts2mp.workers.dev";
pub const URL_VARIABLE: &str = "TS2MP_REGISTRY_URL";
pub const INTERVAL: Duration = Duration::from_secs(5 * 60);
const ANNOUNCE_TIMEOUT: Duration = Duration::from_secs(10);
const WITHDRAW_TIMEOUT: Duration = Duration::from_secs(2);
const IN_FLIGHT_GRACE: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Listed,
    Blocked,
    NotIpv4,
    Unavailable(String),
}

pub fn registry_url(variable: Option<&str>) -> (String, bool) {
    match variable.map(str::trim).filter(|v| !v.is_empty()) {
        Some(url) => (url.trim_end_matches('/').to_owned(), true),
        None => (REGISTRY_URL.to_owned(), false),
    }
}

/// Registry contract v1 for `POST /v1/announce`: 204 stored, 429 too_soon (announced less than
/// 60 s ago, still listed), 403 blocked, 400 ipv4_only.
pub fn outcome(answer: Result<u16, String>) -> Outcome {
    match answer {
        Ok(204 | 429) => Outcome::Listed,
        Ok(403) => Outcome::Blocked,
        Ok(400) => Outcome::NotIpv4,
        Ok(status) => Outcome::Unavailable(format!("HTTP {status}")),
        Err(error) => Outcome::Unavailable(error),
    }
}

#[derive(Debug, Default)]
pub struct Status {
    last: Option<Outcome>,
    listed_once: bool,
}

impl Status {
    pub fn update(&mut self, outcome: Outcome) -> Option<String> {
        let same = match (&self.last, &outcome) {
            (Some(Outcome::Unavailable(_)), Outcome::Unavailable(_)) => true,
            (Some(last), now) => last == now,
            (None, _) => false,
        };
        let line = (!same).then(|| match &outcome {
            Outcome::Listed if self.listed_once => "Back on the public server list".to_owned(),
            Outcome::Listed => "Listed on the public server list".to_owned(),
            Outcome::Blocked => "Warning: the maintainer of the public server list blocked this \
                                 IP address, the server stays off the list"
                .to_owned(),
            Outcome::NotIpv4 => "Warning: the public server list saw an IPv6 or unknown source \
                              address and only lists IPv4 servers, the server stays off the list"
                .to_owned(),
            Outcome::Unavailable(detail) => format!(
                "Warning: the public server list is unavailable ({detail}), \
                 the server keeps trying"
            ),
        });
        self.listed_once |= outcome == Outcome::Listed;
        self.last = Some(outcome);
        line
    }
}

#[derive(Clone)]
pub struct Registry {
    client: reqwest::Client,
    base: String,
}

impl Registry {
    pub fn new(base: &str) -> Result<Self, String> {
        // ring builds with a plain C compiler for the musl target; aws-lc needs more tooling.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .and_then(|builder| builder.with_platform_verifier())
            .map_err(|e| format!("cannot set up HTTPS: {e}"))?
            .with_no_client_auth();
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            // The registry lists the IPv4 source address of the announce; the launcher only
            // queries IPv4.
            .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
            .user_agent(format!("ts2mp-server/{SERVER_VERSION}"))
            .no_proxy()
            .build()
            .map_err(|e| format!("cannot set up HTTPS: {e}"))?;
        Ok(Self {
            client,
            base: base.trim_end_matches('/').to_owned(),
        })
    }

    pub async fn announce(&self) -> Outcome {
        outcome(self.post("/v1/announce", ANNOUNCE_TIMEOUT).await)
    }

    /// `true` when the registry confirmed it; never waits more than 2 s.
    pub async fn withdraw(&self) -> bool {
        timeout(
            WITHDRAW_TIMEOUT,
            self.post("/v1/withdraw", WITHDRAW_TIMEOUT),
        )
        .await
            == Ok(Ok(204))
    }

    async fn post(&self, path: &str, limit: Duration) -> Result<u16, String> {
        let response = self
            .client
            .post(format!("{}{path}", self.base))
            .timeout(limit)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    "no answer".to_owned()
                } else if e.is_connect() {
                    "cannot connect".to_owned()
                } else {
                    "request failed".to_owned()
                }
            })?;
        Ok(response.status().as_u16())
    }
}

pub struct Announcer {
    registry: Registry,
    task: JoinHandle<()>,
    stop: Arc<Notify>,
}

impl Announcer {
    pub fn start(
        registry: Registry,
        every: Duration,
        mut emit: impl FnMut(String) + Send + 'static,
    ) -> Self {
        let announcing = registry.clone();
        let stop = Arc::new(Notify::new());
        let stopped = stop.clone();
        let task = tokio::spawn(async move {
            let mut ticks = tokio::time::interval(every);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
            let mut status = Status::default();
            loop {
                tokio::select! {
                    biased;
                    () = stopped.notified() => return,
                    _ = ticks.tick() => {}
                }
                if let Some(line) = status.update(announcing.announce().await) {
                    emit(line);
                }
            }
        });
        Self {
            registry,
            task,
            stop,
        }
    }

    /// Lets an announce in flight get its answer for at most 1 s, then withdraws; `true` when
    /// the registry confirmed it. Never waits more than 2 s in all.
    pub async fn stop(mut self) -> bool {
        let deadline = Instant::now() + WITHDRAW_TIMEOUT;
        self.stop.notify_one();
        if timeout(IN_FLIGHT_GRACE, &mut self.task).await.is_err() {
            self.task.abort();
        }
        let left = deadline.saturating_duration_since(Instant::now());
        timeout(left, self.registry.post("/v1/withdraw", left)).await == Ok(Ok(204))
    }
}

impl Drop for Announcer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_comes_from_the_variable_without_a_trailing_slash() {
        assert_eq!(registry_url(None), (REGISTRY_URL.to_owned(), false));
        assert_eq!(registry_url(Some("")), (REGISTRY_URL.to_owned(), false));
        assert_eq!(registry_url(Some("  ")), (REGISTRY_URL.to_owned(), false));
        assert_eq!(
            registry_url(Some("http://127.0.0.1:8787/")),
            ("http://127.0.0.1:8787".to_owned(), true)
        );
        assert_eq!(
            registry_url(Some(" http://127.0.0.1:8787 ")),
            ("http://127.0.0.1:8787".to_owned(), true)
        );
    }

    #[test]
    fn statuses_map_to_outcomes() {
        assert_eq!(outcome(Ok(204)), Outcome::Listed);
        assert_eq!(outcome(Ok(429)), Outcome::Listed);
        assert_eq!(outcome(Ok(403)), Outcome::Blocked);
        assert_eq!(outcome(Ok(400)), Outcome::NotIpv4);
        assert_eq!(outcome(Ok(200)), Outcome::Unavailable("HTTP 200".into()));
        assert_eq!(outcome(Ok(503)), Outcome::Unavailable("HTTP 503".into()));
        assert_eq!(
            outcome(Err("timed out".into())),
            Outcome::Unavailable("timed out".into())
        );
    }

    fn lines(outcomes: &[Outcome]) -> Vec<Option<String>> {
        let mut status = Status::default();
        outcomes.iter().map(|o| status.update(o.clone())).collect()
    }

    fn down(detail: &str) -> Outcome {
        Outcome::Unavailable(detail.into())
    }

    const LISTED: &str = "Listed on the public server list";
    const BACK: &str = "Back on the public server list";
    const BLOCKED: &str = "Warning: the maintainer of the public server list blocked this IP \
                           address, the server stays off the list";

    #[test]
    fn success_then_failure_then_recovery() {
        let got = lines(&[
            Outcome::Listed,
            Outcome::Listed,
            down("HTTP 503"),
            down("timed out"),
            Outcome::Listed,
            Outcome::Listed,
        ]);
        assert_eq!(got[0].as_deref(), Some(LISTED));
        assert_eq!(got[1], None);
        assert_eq!(
            got[2].as_deref(),
            Some(
                "Warning: the public server list is unavailable (HTTP 503), \
                 the server keeps trying"
            )
        );
        assert_eq!(got[3], None);
        assert_eq!(got[4].as_deref(), Some(BACK));
        assert_eq!(got[5], None);
    }

    #[test]
    fn first_success_after_failures_is_listed_not_back() {
        let got = lines(&[down("HTTP 500"), Outcome::Listed]);
        assert!(got[0].is_some());
        assert_eq!(got[1].as_deref(), Some(LISTED));
    }

    #[test]
    fn blocked_and_ipv6_are_repeated_only_when_they_change() {
        let got = lines(&[
            Outcome::Blocked,
            Outcome::Blocked,
            down("HTTP 503"),
            Outcome::Blocked,
            Outcome::NotIpv4,
            Outcome::NotIpv4,
        ]);
        assert_eq!(got[0].as_deref(), Some(BLOCKED));
        assert_eq!(got[1], None);
        assert!(got[2].is_some());
        assert_eq!(got[3].as_deref(), Some(BLOCKED));
        assert_eq!(
            got[4].as_deref(),
            Some(
                "Warning: the public server list saw an IPv6 or unknown source address and only \
                 lists IPv4 servers, the server stays off the list"
            )
        );
        assert_eq!(got[5], None);
    }
}
