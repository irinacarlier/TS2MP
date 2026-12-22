use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const QUEUED_LINES: usize = 4096;
const ROTATE_AT: u64 = 10 * 1024 * 1024;

/// What a line is about: its tag on screen and in the log file, and its color on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Join,
    Leave,
    Kick,
    Ban,
    Warn,
    Error,
}

impl Level {
    fn tag(self) -> &'static str {
        match self {
            Level::Info => "INFO",
            Level::Join => "JOIN",
            Level::Leave => "LEAVE",
            Level::Kick => "KICK",
            Level::Ban => "BAN",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }

    fn color(self) -> &'static str {
        match self {
            Level::Info => "36",
            Level::Join => "32",
            Level::Leave => "90",
            Level::Kick => "33",
            Level::Ban => "35",
            Level::Warn => "1;33",
            Level::Error => "1;31",
        }
    }
}

const GRAY: &str = "90";

struct Record {
    secs: u64,
    level: Level,
    text: String,
}

impl Record {
    fn now(level: Level, text: String) -> Self {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Self { secs, level, text }
    }
}

/// `2026-12-22 19:42:07 JOIN  text`, in UTC.
fn file_line(record: &Record) -> String {
    format!(
        "{} {:<5} {}\n",
        timestamp(record.secs),
        record.level.tag(),
        record.text
    )
}

/// Formats lines for the console: the UTC date once per day, then `[19:42:07] JOIN  text`.
struct Screen {
    color: bool,
    day: Option<u64>,
}

impl Screen {
    fn new(color: bool) -> Self {
        Self { color, day: None }
    }

    fn format(&mut self, record: &Record) -> String {
        let stamp = timestamp(record.secs);
        let (date, time) = stamp.split_at(10);
        let mut out = String::new();
        let day = record.secs / 86_400;
        if self.day != Some(day) {
            self.day = Some(day);
            out.push_str(&self.paint(GRAY, &format!("──── {date} (UTC) ────")));
            out.push('\n');
        }
        let level = record.level;
        let text = match level {
            Level::Warn | Level::Error => self.paint(level.color(), &record.text),
            _ => record.text.clone(),
        };
        out.push_str(&format!(
            "{} {} {text}\n",
            self.paint(GRAY, &format!("[{}]", time.trim_start())),
            self.paint(level.color(), &format!("{:<5}", level.tag()))
        ));
        out
    }

    fn paint(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }
}

/// Colors only on a terminal that shows them, and never with `NO_COLOR` set.
fn console_colors() -> bool {
    io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() && enable_ansi()
}

#[cfg(windows)]
fn enable_ansi() -> bool {
    use windows_sys::Win32::System::Console::{
        ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE,
        SetConsoleMode,
    };
    // SAFETY: plain Win32 calls on this process's standard output handle.
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0;
        GetConsoleMode(handle, &raw mut mode) != 0
            && (mode & ENABLE_VIRTUAL_TERMINAL_PROCESSING != 0
                || SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0)
    }
}

#[cfg(not(windows))]
fn enable_ansi() -> bool {
    true
}

enum Message {
    Line(Record),
    Flush(Sender<()>),
}
/// Lines waiting for the log thread; a line that finds the queue full is dropped and counted.
struct Queue {
    sender: SyncSender<Message>,
    dropped: AtomicU64,
}

impl Queue {
    fn new(sender: SyncSender<Message>) -> Self {
        Self {
            sender,
            dropped: AtomicU64::new(0),
        }
    }

    fn push(&self, record: Record) {
        let dropped = self.dropped.swap(0, Ordering::Relaxed);
        if dropped > 0
            && self
                .sender
                .try_send(Message::Line(dropped_notice(dropped)))
                .is_err()
        {
            self.dropped.fetch_add(dropped + 1, Ordering::Relaxed);
            return;
        }
        if let Err(TrySendError::Full(_)) = self.sender.try_send(Message::Line(record)) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn flush(&self) {
        let dropped = self.dropped.swap(0, Ordering::Relaxed);
        if dropped > 0 {
            let _ = self.sender.send(Message::Line(dropped_notice(dropped)));
        }
        let (done, written) = mpsc::channel();
        if self.sender.send(Message::Flush(done)).is_ok() {
            let _ = written.recv();
        }
    }
}

fn dropped_notice(count: u64) -> Record {
    Record::now(Level::Warn, format!("{count} log lines dropped"))
}

static WRITER: OnceLock<Queue> = OnceLock::new();

/// Starts the thread that writes every later `line` to standard output and appends it to
/// `dir/logs/server.log`, moved to `server.log.1` past 10 MiB. A second call keeps the first file.
pub fn init(dir: &Path) -> Result<(), String> {
    let folder = dir.join("logs");
    let path = folder.join("server.log");
    let file = fs::create_dir_all(&folder)
        .and_then(|()| LogFile::open(&path, ROTATE_AT))
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    if WRITER.get().is_some() {
        return Ok(());
    }
    let screen = Screen::new(console_colors());
    let (sender, receiver) = mpsc::sync_channel(QUEUED_LINES);
    thread::Builder::new()
        .name("log".into())
        .spawn(move || write_lines(&receiver, file, screen))
        .map_err(|e| format!("cannot start the log: {e}"))?;
    let _ = WRITER.set(Queue::new(sender));
    Ok(())
}

struct LogFile {
    path: PathBuf,
    file: File,
    size: u64,
    limit: u64,
}

impl LogFile {
    fn open(path: &Path, limit: u64) -> io::Result<Self> {
        let file = Self::append(path)?;
        let size = file.metadata()?.len();
        Ok(Self {
            path: path.to_owned(),
            file,
            size,
            limit,
        })
    }

    fn append(path: &Path) -> io::Result<File> {
        OpenOptions::new().create(true).append(true).open(path)
    }

    fn write(&mut self, bytes: &[u8]) {
        if self.size > 0 && self.size + bytes.len() as u64 > self.limit {
            self.rotate();
        }
        if self.file.write_all(bytes).is_ok() {
            self.size += bytes.len() as u64;
        }
    }

    /// Keeps writing to the same file when it cannot be moved, until the limit is passed again.
    fn rotate(&mut self) {
        let _ = self.file.flush();
        let mut old = OsString::from(self.path.as_os_str());
        old.push(".1");
        let moved =
            fs::rename(&self.path, PathBuf::from(old)).and_then(|()| Self::append(&self.path));
        if let Ok(file) = moved {
            self.file = file;
        }
        self.size = 0;
    }

    fn flush(&mut self) {
        let _ = self.file.flush();
    }
}

fn write_lines(messages: &Receiver<Message>, mut file: LogFile, mut screen: Screen) {
    for message in messages {
        match message {
            Message::Line(record) => {
                let _ = io::stdout().write_all(screen.format(&record).as_bytes());
                file.write(file_line(&record).as_bytes());
            }
            Message::Flush(done) => {
                let _ = io::stdout().flush();
                file.flush();
                let _ = done.send(());
            }
        }
    }
}

/// Reads a leading "Warning: " as the warn level.
fn classify(text: &str) -> (Level, &str) {
    match text
        .strip_prefix("Warning: ")
        .or_else(|| text.strip_prefix("warning: "))
    {
        Some(rest) => (Level::Warn, rest),
        None => (Level::Info, text),
    }
}

/// One line at the info level, or the warn level when it starts with "Warning: ".
pub fn line(text: &str) {
    let (level, text) = classify(text);
    at(level, text);
}

/// One line stamped with the UTC time, on standard output and in the log file. Never waits for
/// the writes; a line is dropped and counted while 4096 lines wait.
pub fn at(level: Level, text: &str) {
    let record = Record::now(level, text.to_owned());
    match WRITER.get() {
        Some(queue) => queue.push(record),
        None => print!("{}", file_line(&record)),
    }
}

/// Waits until every earlier line is written.
pub fn flush() {
    if let Some(queue) = WRITER.get() {
        queue.flush();
    }
}

/// Writes `text` unless `throttle` holds it back, with the count of lines held back since the
/// last one.
pub fn throttled(throttle: &mut Throttle, level: Level, text: &str) {
    if let Some(skipped) = throttle.allow(Instant::now()) {
        if skipped == 0 {
            at(level, text);
        } else {
            at(
                level,
                &format!("{text} ({skipped} more since the last one)"),
            );
        }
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

pub(crate) fn timestamp(unix_secs: u64) -> String {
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

    fn text_of(message: Message) -> String {
        match message {
            Message::Line(record) => record.text,
            Message::Flush(_) => panic!("unexpected flush"),
        }
    }

    #[test]
    fn full_queue_drops_and_counts_then_says_so() {
        let (sender, receiver) = mpsc::sync_channel(2);
        let queue = Queue::new(sender);
        for n in 0..5 {
            queue.push(record(&format!("line {n}")));
        }
        assert_eq!(queue.dropped.load(Ordering::Relaxed), 3);
        let first: Vec<String> = receiver.try_iter().map(text_of).collect();
        assert_eq!(first, ["line 0", "line 1"]);
        queue.push(record("after"));
        let next: Vec<String> = receiver.try_iter().map(text_of).collect();
        assert_eq!(next.len(), 2, "{next:?}");
        assert!(next[0].ends_with("3 log lines dropped"), "{}", next[0]);
        assert_eq!(next[1], "after");
        assert_eq!(queue.dropped.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn lines_dropped_while_the_notice_cannot_be_queued_are_counted() {
        let (sender, receiver) = mpsc::sync_channel(1);
        let queue = Queue::new(sender);
        for n in 0..3 {
            queue.push(record(&format!("line {n}")));
        }
        assert_eq!(queue.dropped.load(Ordering::Relaxed), 2);
        queue.push(record("still full"));
        assert_eq!(queue.dropped.load(Ordering::Relaxed), 3);
        assert_eq!(text_of(receiver.try_recv().unwrap()), "line 0");
        queue.push(record("after"));
        assert!(
            text_of(receiver.try_recv().unwrap()).ends_with("3 log lines dropped"),
            "notice not first"
        );
        assert_eq!(queue.dropped.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn flush_writes_the_dropped_notice_first() {
        let (sender, receiver) = mpsc::sync_channel(1);
        let queue = Queue::new(sender);
        queue.push(record("kept"));
        queue.push(record("dropped"));
        let reader = thread::spawn(move || {
            let mut lines = Vec::new();
            for message in receiver {
                match message {
                    Message::Line(record) => lines.push(record.text),
                    Message::Flush(done) => {
                        let _ = done.send(());
                        return lines;
                    }
                }
            }
            lines
        });
        queue.flush();
        let lines = reader.join().unwrap();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0], "kept");
        assert!(lines[1].ends_with("1 log lines dropped"), "{}", lines[1]);
        assert_eq!(queue.dropped.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn log_file_rotates_past_the_limit_keeping_one_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("server.log");
        let old = dir.path().join("server.log.1");
        std::fs::write(&path, "0123456789\n").unwrap();
        let mut file = LogFile::open(&path, 20).unwrap();
        file.write(b"abcdefgh\n");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "0123456789\nabcdefgh\n"
        );
        assert!(!old.exists());
        file.write(b"second\n");
        file.flush();
        assert_eq!(
            std::fs::read_to_string(&old).unwrap(),
            "0123456789\nabcdefgh\n"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second\n");
        file.write(b"third line!!\n");
        file.write(b"fourth\n");
        file.flush();
        assert_eq!(
            std::fs::read_to_string(&old).unwrap(),
            "second\nthird line!!\n"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "fourth\n");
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
        let stamp = new.strip_suffix(" INFO  hello Élodie").unwrap();
        assert_eq!(stamp.len(), "2026-12-22 10:00:00".len(), "{new}");
    }

    fn record(text: &str) -> Record {
        Record {
            secs: 0,
            level: Level::Info,
            text: text.to_owned(),
        }
    }

    const NOON: u64 = 1_798_545_600;

    fn at(secs: u64, level: Level, text: &str) -> Record {
        Record {
            secs,
            level,
            text: text.to_owned(),
        }
    }

    #[test]
    fn file_lines_carry_the_full_date_and_a_padded_level() {
        assert_eq!(
            file_line(&at(NOON, Level::Join, "Alice connected")),
            "2026-12-29 12:00:00 JOIN  Alice connected\n"
        );
        assert_eq!(
            file_line(&at(NOON, Level::Error, "boom")),
            "2026-12-29 12:00:00 ERROR boom\n"
        );
    }

    #[test]
    fn the_screen_shows_the_date_once_per_day_then_only_the_time() {
        let mut screen = Screen::new(false);
        assert_eq!(
            screen.format(&at(NOON, Level::Info, "started")),
            "──── 2026-12-29 (UTC) ────\n[12:00:00] INFO  started\n"
        );
        assert_eq!(
            screen.format(&at(NOON + 5, Level::Leave, "Alice left")),
            "[12:00:05] LEAVE Alice left\n"
        );
        assert_eq!(
            screen.format(&at(NOON + 43_200, Level::Info, "next day")),
            "──── 2026-12-30 (UTC) ────\n[00:00:00] INFO  next day\n"
        );
    }

    #[test]
    fn colors_paint_the_time_the_level_and_warning_text() {
        let mut screen = Screen::new(true);
        screen.format(&at(NOON, Level::Info, "first"));
        assert_eq!(
            screen.format(&at(NOON, Level::Join, "Alice")),
            "\x1b[90m[12:00:00]\x1b[0m \x1b[32mJOIN \x1b[0m Alice\n"
        );
        assert_eq!(
            screen.format(&at(NOON, Level::Warn, "careful")),
            "\x1b[90m[12:00:00]\x1b[0m \x1b[1;33mWARN \x1b[0m \x1b[1;33mcareful\x1b[0m\n"
        );
    }

    #[test]
    fn warning_prefixes_become_the_warn_level() {
        assert_eq!(classify("Warning: list down"), (Level::Warn, "list down"));
        assert_eq!(
            classify("warning: file changed"),
            (Level::Warn, "file changed")
        );
        assert_eq!(classify("Listening"), (Level::Info, "Listening"));
    }
}
