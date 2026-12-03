//! Compact thread-safe application logger writing to an in-memory console buffer
//! and a dedicated session log file (`logs/latest.log`) for easy human & AI inspection.

use std::collections::{HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_UI_ENTRIES: usize = 1500;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB hard safety cap per session

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERR ",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub time: String,
    pub level: Level,
    pub tag: &'static str,
    pub msg: String,
}

struct FileSink {
    writer: BufWriter<File>,
    bytes_written: u64,
    capped: bool,
}

impl FileSink {
    fn write_line(&mut self, line: &str) {
        if self.bytes_written < MAX_FILE_BYTES {
            if self.writer.write_all(line.as_bytes()).is_ok() {
                self.bytes_written += line.len() as u64;
                let _ = self.writer.flush();
            }
        } else if !self.capped {
            self.capped = true;
            let cap_line = "---- ---- WARN  [logger] session log size limit reached; further entries in memory console only\n";
            let _ = self.writer.write_all(cap_line.as_bytes());
            let _ = self.writer.flush();
        }
    }
}

struct LoggerState {
    log_path: Option<PathBuf>,
    sink: Option<FileSink>,
    entries: VecDeque<LogEntry>,
    warn_total: usize,
    err_total: usize,
    once_keys: HashSet<String>,
}

impl LoggerState {
    fn new() -> Self {
        Self {
            log_path: None,
            sink: None,
            entries: VecDeque::with_capacity(256),
            warn_total: 0,
            err_total: 0,
            once_keys: HashSet::new(),
        }
    }
}

static LOGGER: OnceLock<Mutex<LoggerState>> = OnceLock::new();

fn state() -> &'static Mutex<LoggerState> {
    LOGGER.get_or_init(|| Mutex::new(LoggerState::new()))
}

fn format_utc_hms_ms() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = dur.as_secs() % 86_400;
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    let ms = dur.subsec_millis();
    format!("{h:02}:{m:02}:{s:02}.{ms:03}")
}

fn sanitize_single_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(512));
    let mut prev_space = false;
    for ch in s.chars() {
        let mapped = match ch {
            '\r' | '\n' | '\t' => ' ',
            c if c.is_control() => ' ',
            c => c,
        };
        if mapped == ' ' {
            if !prev_space {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(mapped);
            prev_space = false;
        }
        if out.len() >= 900 {
            out.push_str("...");
            break;
        }
    }
    out.trim().to_string()
}

/// Initialize or re-bind the session log file inside `logs_dir` (`<logs_dir>/latest.log`).
/// Moves any previous non-empty `latest.log` to `prev.log` so each session stays compact.
pub fn init(logs_dir: &Path) -> PathBuf {
    let _ = fs::create_dir_all(logs_dir);
    let latest = logs_dir.join("latest.log");
    let prev = logs_dir.join("prev.log");
    if let Ok(meta) = fs::metadata(&latest) {
        if meta.len() > 0 {
            let _ = fs::remove_file(&prev);
            let _ = fs::rename(&latest, &prev);
        }
    }
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&latest)
        .ok();
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    st.log_path = Some(latest.clone());
    st.sink = file.map(|f| FileSink {
        writer: BufWriter::new(f),
        bytes_written: 0,
        capped: false,
    });
    // Flush any entries logged before init() into the newly opened file
    let buffered: Vec<LogEntry> = st.entries.iter().cloned().collect();
    if let Some(ref mut sink) = st.sink {
        for e in buffered {
            let line = format!("{} {} [{}] {}\n", e.time, e.level.label(), e.tag, e.msg);
            sink.write_line(&line);
        }
    }
    latest
}

pub fn log_path() -> Option<PathBuf> {
    state().lock().ok().and_then(|s| s.log_path.clone())
}

pub fn log(level: Level, tag: &'static str, msg: impl AsRef<str>) {
    let time = format_utc_hms_ms();
    let clean = sanitize_single_line(msg.as_ref());
    if clean.is_empty() {
        return;
    }
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    match level {
        Level::Warn => st.warn_total += 1,
        Level::Error => st.err_total += 1,
        Level::Info => {}
    }
    let line = format!("{time} {} [{tag}] {clean}\n", level.label());
    let entry = LogEntry {
        time,
        level,
        tag,
        msg: clean,
    };
    if st.entries.len() >= MAX_UI_ENTRIES {
        st.entries.pop_front();
    }
    st.entries.push_back(entry);

    if let Some(ref mut sink) = st.sink {
        sink.write_line(&line);
    }
}

pub fn info(tag: &'static str, msg: impl AsRef<str>) {
    log(Level::Info, tag, msg);
}

pub fn warn(tag: &'static str, msg: impl AsRef<str>) {
    log(Level::Warn, tag, msg);
}

pub fn error(tag: &'static str, msg: impl AsRef<str>) {
    log(Level::Error, tag, msg);
}

pub fn warn_once(key: impl Into<String>, tag: &'static str, msg: impl AsRef<str>) {
    let k = key.into();
    {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        if !st.once_keys.insert(k) {
            return;
        }
    }
    log(Level::Warn, tag, msg);
}

pub fn snapshot() -> (Vec<LogEntry>, usize, usize) {
    let st = state().lock().unwrap_or_else(|e| e.into_inner());
    (st.entries.iter().cloned().collect(), st.warn_total, st.err_total)
}

pub fn counts() -> (usize, usize) {
    let st = state().lock().unwrap_or_else(|e| e.into_inner());
    (st.warn_total, st.err_total)
}

pub fn clear_ui() {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    st.entries.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logger_writes_compact_file_and_dedups_once() {
        let tmp = std::env::temp_dir().join(format!(
            "koirustsu_log_test_{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        let lp = init(&tmp);
        info("test", "hello\nworld");
        warn_once("dup_k", "test", "first warn");
        warn_once("dup_k", "test", "second warn skipped");
        error("test", "broken card");

        let content = fs::read_to_string(&lp).unwrap();
        assert!(content.contains("INFO [test] hello world"), "got: {content}");
        assert!(content.contains("WARN [test] first warn"), "got: {content}");
        assert!(!content.contains("second warn skipped"), "dup should be skipped: {content}");
        assert!(content.contains("ERR  [test] broken card"), "got: {content}");

        let (entries, _, _) = snapshot();
        assert!(entries.iter().any(|e| e.tag == "test" && e.msg == "broken card"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
