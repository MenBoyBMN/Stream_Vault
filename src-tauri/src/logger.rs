use chrono::Local;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_BACKUPS: usize = 3;
const DEDUP_WINDOW_INFO_WARN: Duration = Duration::from_secs(30);
const DEDUP_WINDOW_ERROR: Duration = Duration::from_secs(5);
const DEDUP_MAX_KEYS: usize = 512;

struct FileLogger {
    log_path: PathBuf,
}

static LOGGER: OnceLock<Mutex<FileLogger>> = OnceLock::new();

pub fn init(app_data_dir: &Path) {
    let logs_dir = app_data_dir.join("logs");
    let _ = fs::create_dir_all(&logs_dir);
    let log_path = logs_dir.join("streamvault.log");
    let _ = LOGGER.set(Mutex::new(FileLogger { log_path }));
}

pub fn log_dir_path() -> Option<PathBuf> {
    let guard = LOGGER.get()?.lock().ok()?;
    guard.log_path.parent().map(|p| p.to_path_buf())
}

fn rotate_if_needed(log_path: &Path) {
    let Ok(meta) = fs::metadata(log_path) else {
        return;
    };
    if meta.len() < MAX_LOG_BYTES {
        return;
    }
    for idx in (1..=MAX_BACKUPS).rev() {
        let src = if idx == 1 {
            log_path.to_path_buf()
        } else {
            PathBuf::from(format!("{}.{}", log_path.display(), idx - 1))
        };
        let dst = PathBuf::from(format!("{}.{}", log_path.display(), idx));
        if dst.exists() {
            let _ = fs::remove_file(&dst);
        }
        if src.exists() {
            let _ = fs::rename(&src, &dst);
        }
    }
}

fn write_line(level: &str, msg: &str) {
    let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let sanitized = crate::activity_log::redact_secrets(msg);
    let line = format!("[{}] [{}] {}\n", ts, level, sanitized);

    #[cfg(debug_assertions)]
    {
        eprint!("{}", line);
    }

    if let Some(lock) = LOGGER.get() {
        if let Ok(guard) = lock.lock() {
            rotate_if_needed(&guard.log_path);
            if let Ok(mut f) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&guard.log_path)
            {
                let _ = f.write_all(line.as_bytes());
            }
        }
    }
}

pub fn write_file_only(level: &str, msg: &str) {
    write_line(level, msg);
}

fn infer_category(msg: &str) -> crate::activity_log::LogCategory {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("tool '")
        || lower.contains("ready:")
        || lower.contains("auto_update")
        || lower.contains("chẩn đoán mạng")
        || lower.contains("network_diagnostic")
        || lower.contains("updater")
        || lower.contains("self_heal")
    {
        crate::activity_log::LogCategory::System
    } else if lower.contains("probe")
        || lower.contains("yt-dlp probe")
        || lower.contains("streamlink")
    {
        crate::activity_log::LogCategory::Signal
    } else if lower.contains("hls relay") || lower.contains("ffmpeg") || lower.contains("segment") {
        crate::activity_log::LogCategory::Recording
    } else if lower.contains("finalize") || lower.contains("orphan") || lower.contains("remux") {
        crate::activity_log::LogCategory::Finalize
    } else if lower.contains("export") || lower.contains("editor") {
        crate::activity_log::LogCategory::Editor
    } else if lower.contains("library") || lower.contains("sync") || lower.contains("clean") {
        crate::activity_log::LogCategory::Library
    } else if lower.contains("yt-dlp") {
        crate::activity_log::LogCategory::System
    } else {
        crate::activity_log::LogCategory::System
    }
}

fn normalize_dedup_key(level: &str, msg: &str) -> String {
    let mut out = String::with_capacity(level.len() + 1 + msg.len().min(140));
    out.push_str(level);
    out.push(':');
    let mut prev_digit = false;
    for ch in msg.trim().chars() {
        if out.len() >= 148 {
            break;
        }
        if ch.is_ascii_digit() {
            if !prev_digit {
                out.push('#');
                prev_digit = true;
            }
        } else {
            prev_digit = false;
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

fn should_forward_to_activity_log_with_map(
    map: &mut HashMap<String, Instant>,
    level: &str,
    msg: &str,
    window: Duration,
    now: Instant,
) -> bool {
    if map.len() > DEDUP_MAX_KEYS {
        map.retain(|_, ts| now.saturating_duration_since(*ts) < DEDUP_WINDOW_INFO_WARN);
    }
    let key = normalize_dedup_key(level, msg);
    if let Some(last) = map.get(&key) {
        if now.saturating_duration_since(*last) < window {
            return false;
        }
    }
    map.insert(key, now);
    true
}

fn should_forward_to_activity_log(level: &str, msg: &str, window: Duration) -> bool {
    static DEDUP_MAP: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    let lock = DEDUP_MAP.get_or_init(|| Mutex::new(HashMap::new()));
    let Ok(mut map) = lock.lock() else {
        return true;
    };
    should_forward_to_activity_log_with_map(&mut map, level, msg, window, Instant::now())
}

pub fn info(msg: &str) {
    if !should_forward_to_activity_log("INFO", msg, DEDUP_WINDOW_INFO_WARN) {
        write_file_only("INFO", msg);
        return;
    }
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Info,
        infer_category(msg),
        "general",
        msg,
    ));
}

pub fn warn(msg: &str) {
    if !should_forward_to_activity_log("WARN", msg, DEDUP_WINDOW_INFO_WARN) {
        write_file_only("WARN", msg);
        return;
    }
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Warn,
        infer_category(msg),
        "general",
        msg,
    ));
}

pub fn error(msg: &str) {
    if !should_forward_to_activity_log("ERROR", msg, DEDUP_WINDOW_ERROR) {
        write_file_only("ERROR", msg);
        return;
    }
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Error,
        infer_category(msg),
        "general",
        msg,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity_log::LogCategory;

    #[test]
    fn infer_category_classifies_tool_ready_as_system() {
        assert_eq!(
            infer_category("Tool 'ffmpeg' ready: C:\\Users\\test\\ffmpeg.exe"),
            LogCategory::System
        );
        assert_eq!(
            infer_category("Tool 'yt-dlp' ready: C:\\Users\\test\\yt-dlp.exe"),
            LogCategory::System
        );
        assert_eq!(
            infer_category("Chẩn đoán mạng: 1/5 nền tảng bị chặn"),
            LogCategory::System
        );
        assert_eq!(
            infer_category("ffmpeg exited unexpectedly with code 1"),
            LogCategory::Recording
        );
    }

    #[test]
    fn dedup_suppresses_repeated_warnings_within_window() {
        let mut map = HashMap::new();
        let t0 = Instant::now();
        assert!(should_forward_to_activity_log_with_map(
            &mut map,
            "WARN",
            "Retry #1 failed for stream",
            Duration::from_secs(30),
            t0
        ));
        assert!(!should_forward_to_activity_log_with_map(
            &mut map,
            "WARN",
            "Retry #2 failed for stream",
            Duration::from_secs(30),
            t0 + Duration::from_secs(5)
        ));
        assert!(should_forward_to_activity_log_with_map(
            &mut map,
            "WARN",
            "Completely different warning",
            Duration::from_secs(30),
            t0 + Duration::from_secs(5)
        ));
        assert!(should_forward_to_activity_log_with_map(
            &mut map,
            "WARN",
            "Retry #3 failed for stream",
            Duration::from_secs(30),
            t0 + Duration::from_secs(31)
        ));
    }
}
