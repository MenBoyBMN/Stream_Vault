use chrono::Local;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_BACKUPS: usize = 3;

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
    if lower.contains("probe") || lower.contains("yt-dlp probe") || lower.contains("streamlink") {
        crate::activity_log::LogCategory::Signal
    } else if lower.contains("hls relay") || lower.contains("ffmpeg") || lower.contains("segment") {
        crate::activity_log::LogCategory::Recording
    } else if lower.contains("finalize") || lower.contains("orphan") || lower.contains("remux") {
        crate::activity_log::LogCategory::Finalize
    } else if lower.contains("export") || lower.contains("editor") {
        crate::activity_log::LogCategory::Editor
    } else if lower.contains("library") || lower.contains("sync") || lower.contains("clean") {
        crate::activity_log::LogCategory::Library
    } else {
        crate::activity_log::LogCategory::System
    }
}

pub fn info(msg: &str) {
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Info,
        infer_category(msg),
        "general",
        msg,
    ));
}

pub fn warn(msg: &str) {
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Warn,
        infer_category(msg),
        "general",
        msg,
    ));
}

pub fn error(msg: &str) {
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Error,
        infer_category(msg),
        "general",
        msg,
    ));
}
