use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

enum Message {
    Line(String),
    Flush(Sender<()>),
}

static WRITER: OnceLock<Sender<Message>> = OnceLock::new();

/// Starts the thread that writes every later `line` to standard output and appends it to
/// `dir/logs/server.log`. A second call keeps the first file.
pub fn init(dir: &Path) -> Result<(), String> {
    let folder = dir.join("logs");
    let path = folder.join("server.log");
    let file = fs::create_dir_all(&folder)
        .and_then(|()| OpenOptions::new().create(true).append(true).open(&path))
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    if WRITER.get().is_some() {
        return Ok(());
    }
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("log".into())
        .spawn(move || write_lines(&receiver, file))
        .map_err(|e| format!("cannot start the log: {e}"))?;
    let _ = WRITER.set(sender);
    Ok(())
}

fn write_lines(messages: &Receiver<Message>, mut file: File) {
    for message in messages {
        match message {
            Message::Line(line) => {
                let _ = io::stdout().write_all(line.as_bytes());
                let _ = file.write_all(line.as_bytes());
            }
            Message::Flush(done) => {
                let _ = io::stdout().flush();
                let _ = file.flush();
                let _ = done.send(());
            }
        }
    }
}

/// One dated line (UTC) on standard output and in the log file. Never waits for the writes.
pub fn line(text: &str) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let line = format!("{} {text}\n", timestamp(now));
    match WRITER.get() {
        Some(writer) => {
            let _ = writer.send(Message::Line(line));
        }
        None => print!("{line}"),
    }
}

/// Waits until every earlier line is written.
pub fn flush() {
    let Some(writer) = WRITER.get() else {
        return;
    };
    let (done, written) = mpsc::channel();
    if writer.send(Message::Flush(done)).is_ok() {
        let _ = written.recv();
    }
}

/// A value received from a client, made safe for one log line: control characters escaped,
/// cut after `LOGGED_CHARS` characters.
pub fn sanitize_for_log(text: &str) -> String {
    let mut safe = String::new();
    for (count, c) in text.chars().enumerate() {
        if count == LOGGED_CHARS {
            safe.push_str("...");
            break;
        }
        if c.is_control() {
            safe.extend(c.escape_debug());
        } else {
            safe.push(c);
        }
    }
    safe
}

const LOGGED_CHARS: usize = 64;

/// Lets one line through per `every`, counting the others.
pub struct Throttle {
    every: Duration,
    last: Option<Instant>,
    skipped: u64,
}

impl Throttle {
    pub const fn new(every: Duration) -> Self {
        Self {
            every,
            last: None,
            skipped: 0,
        }
    }

    /// `Some(skipped)` when a line may be written at `now`, `skipped` lines having been held back
    /// since the last one.
    pub fn allow(&mut self, now: Instant) -> Option<u64> {
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < self.every)
        {
            self.skipped += 1;
            return None;
        }
        self.last = Some(now);
        Some(std::mem::take(&mut self.skipped))
    }
}

fn timestamp(unix_secs: u64) -> String {
    let (days, secs) = (unix_secs / 86_400, unix_secs % 86_400);
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    let (hour, minute, second) = (secs / 3600, secs / 60 % 60, secs % 60);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_date_and_time() {
        for (secs, text) in [
            (0, "1970-01-01 00:00:00"),
            (951_782_399, "2000-02-28 23:59:59"),
            (951_782_400, "2000-02-29 00:00:00"),
            (1_709_251_199, "2024-02-29 23:59:59"),
            (1_798_761_599, "2026-12-31 23:59:59"),
            (1_798_761_600, "2027-01-01 00:00:00"),
            (4_107_542_400, "2100-03-01 00:00:00"),
        ] {
            assert_eq!(timestamp(secs), text);
        }
    }

    #[test]
    fn client_values_are_escaped_and_cut() {
        assert_eq!(sanitize_for_log("Élodie"), "Élodie");
        assert_eq!(
            sanitize_for_log("0.0.3\n2026-12-22 10:00:00 forged"),
            "0.0.3\\n2026-12-22 10:00:00 forged"
        );
        assert_eq!(
            sanitize_for_log("a\r\u{1b}[2J\u{85}"),
            "a\\r\\u{1b}[2J\\u{85}"
        );
        assert_eq!(sanitize_for_log(&"é".repeat(64)), "é".repeat(64));
        assert_eq!(
            sanitize_for_log(&"é".repeat(4 * 1024 * 1024)),
            format!("{}...", "é".repeat(64))
        );
    }

    #[test]
    fn throttle_lets_one_line_through_per_period() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut t = Throttle::new(Duration::from_secs(10));
        assert_eq!(t.allow(at(0)), Some(0));
        assert_eq!(t.allow(at(1)), None);
        assert_eq!(t.allow(at(9_999)), None);
        assert_eq!(t.allow(at(10_000)), Some(2));
        assert_eq!(t.allow(at(10_001)), None);
        assert_eq!(t.allow(at(30_000)), Some(1));
    }

    // The log file is process wide: only this test may call `init`.
    #[test]
    fn lines_are_appended_to_the_log_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logs").join("server.log");
        std::fs::create_dir(dir.path().join("logs")).unwrap();
        std::fs::write(&path, "old\n").unwrap();
        init(dir.path()).unwrap();
        line("hello Élodie");
        flush();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("old\n"), "{text}");
        let new = text
            .lines()
            .find(|l| l.ends_with(" hello Élodie"))
            .expect("line not written");
        let stamp = new.strip_suffix(" hello Élodie").unwrap();
        assert_eq!(stamp.len(), "2026-12-22 10:00:00".len(), "{new}");
    }
}
