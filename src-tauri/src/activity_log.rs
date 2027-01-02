use crate::models::EngineStatus;
use chrono::{DateTime, Duration, Local, Utc};
use regex::Regex;
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{Arc, OnceLock, RwLock};
use tauri::{AppHandle, Emitter};

const RETENTION_DAYS: i64 = 7;
const MAX_LOG_ROWS: i64 = 50_000;
const WRITER_CHANNEL_CAPACITY: usize = 4096;
const BATCH_FLUSH_LIMIT: usize = 64;
const BATCH_FLUSH_MS: u64 = 120;
const PRUNE_EVERY_N_WRITES: usize = 500;
const MAX_COMMAND_LEN: usize = 4000;
const MAX_DETAILS_LEN: usize = 16000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "debug" => LogLevel::Debug,
            "warn" | "warning" => LogLevel::Warn,
            "error" | "err" => LogLevel::Error,
            _ => LogLevel::Info,
        }
    }

    pub fn upper_tag(&self) -> &'static str {
        match self {
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LogCategory {
    Signal,
    Recording,
    Finalize,
    Editor,
    Library,
    System,
}

impl LogCategory {
    pub const ALL: &'static [LogCategory] = &[
        LogCategory::Signal,
        LogCategory::Recording,
        LogCategory::Finalize,
        LogCategory::Editor,
        LogCategory::Library,
        LogCategory::System,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            LogCategory::Signal => "signal",
            LogCategory::Recording => "recording",
            LogCategory::Finalize => "finalize",
            LogCategory::Editor => "editor",
            LogCategory::Library => "library",
            LogCategory::System => "system",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "signal" => LogCategory::Signal,
            "recording" => LogCategory::Recording,
            "finalize" => LogCategory::Finalize,
            "editor" => LogCategory::Editor,
            "library" => LogCategory::Library,
            _ => LogCategory::System,
        }
    }

    pub fn label_vi(&self) -> &'static str {
        match self {
            LogCategory::Signal => "Nhận tín hiệu",
            LogCategory::Recording => "Ghi hình",
            LogCategory::Finalize => "Tạo MP4 & Khôi phục",
            LogCategory::Editor => "Chỉnh sửa & Xuất",
            LogCategory::Library => "Thư viện & Bảo trì",
            LogCategory::System => "Hệ thống & Công cụ",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActivityLogInput {
    pub level: LogLevel,
    pub category: LogCategory,
    pub stage: String,
    pub summary: String,
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    pub platform: Option<String>,
    pub session_id: Option<String>,
    pub job_id: Option<String>,
    pub error_code: Option<String>,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<i64>,
    pub command: Option<String>,
    pub details: Option<String>,
}

impl ActivityLogInput {
    pub fn new(
        level: LogLevel,
        category: LogCategory,
        stage: impl Into<String>,
        summary: impl Into<String>,
    ) -> Self {
        Self {
            level,
            category,
            stage: stage.into(),
            summary: summary.into(),
            channel_id: None,
            channel_name: None,
            platform: None,
            session_id: None,
            job_id: None,
            error_code: None,
            exit_code: None,
            duration_ms: None,
            command: None,
            details: None,
        }
    }

    pub fn channel(
        mut self,
        id: impl Into<String>,
        name: impl Into<String>,
        platform: impl Into<String>,
    ) -> Self {
        self.channel_id = Some(id.into());
        self.channel_name = Some(name.into());
        self.platform = Some(platform.into());
        self
    }

    pub fn channel_opt(
        mut self,
        id: Option<String>,
        name: Option<String>,
        platform: Option<String>,
    ) -> Self {
        self.channel_id = id;
        self.channel_name = name;
        self.platform = platform;
        self
    }

    pub fn session(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    #[allow(dead_code)]
    pub fn session_opt(mut self, session_id: Option<String>) -> Self {
        self.session_id = session_id;
        self
    }

    pub fn job(mut self, job_id: impl Into<String>) -> Self {
        self.job_id = Some(job_id.into());
        self
    }

    #[allow(dead_code)]
    pub fn job_opt(mut self, job_id: Option<String>) -> Self {
        self.job_id = job_id;
        self
    }

    pub fn error_code(mut self, code: impl Into<String>) -> Self {
        self.error_code = Some(code.into());
        self
    }

    #[allow(dead_code)]
    pub fn exit_code(mut self, code: i32) -> Self {
        self.exit_code = Some(code);
        self
    }

    pub fn exit_code_opt(mut self, code: Option<i32>) -> Self {
        self.exit_code = code;
        self
    }

    pub fn duration_ms(mut self, ms: i64) -> Self {
        self.duration_ms = Some(ms.max(0));
        self
    }

    pub fn command(mut self, cmd: impl Into<String>) -> Self {
        self.command = Some(cmd.into());
        self
    }

    pub fn details(mut self, details: impl Into<String>) -> Self {
        self.details = Some(details.into());
        self
    }

    pub fn details_opt(mut self, details: Option<String>) -> Self {
        self.details = details;
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityLogEntry {
    pub id: i64,
    pub ts: String,
    pub level: LogLevel,
    pub category: LogCategory,
    pub stage: String,
    pub summary: String,
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    pub platform: Option<String>,
    pub session_id: Option<String>,
    pub job_id: Option<String>,
    pub error_code: Option<String>,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<i64>,
    pub command: Option<String>,
    pub details: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityLogQuery {
    pub category: Option<LogCategory>,
    pub levels: Option<Vec<LogLevel>>,
    pub channel_id: Option<String>,
    pub session_id: Option<String>,
    pub job_id: Option<String>,
    pub error_code: Option<String>,
    pub search: Option<String>,
    pub limit: Option<u32>,
    pub before_id: Option<i64>,
    pub since_ts: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityLogPage {
    pub entries: Vec<ActivityLogEntry>,
    pub total_matched: u64,
    pub has_more: bool,
    pub debug_mode: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryCounts {
    pub category: LogCategory,
    pub total: u64,
    pub errors: u64,
    pub warns: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueCluster {
    pub category: LogCategory,
    pub stage: String,
    pub error_code: String,
    pub latest_level: LogLevel,
    pub count: u64,
    pub latest_ts: String,
    pub latest_entry_id: i64,
    pub sample_summary: String,
    pub affected_channels: Vec<String>,
    pub sample_channel_id: Option<String>,
    pub sample_platform: Option<String>,
    pub sample_details: Option<String>,
    pub sample_session_id: Option<String>,
    pub sample_job_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityLogSummary {
    pub total_entries: u64,
    pub error_count_24h: u64,
    pub warn_count_24h: u64,
    pub latest_error_id: i64,
    pub debug_mode: bool,
    pub category_counts: Vec<CategoryCounts>,
    pub issue_clusters: Vec<IssueCluster>,
    pub active_recordings: usize,
    pub finalizing_sessions: usize,
    pub pending_approvals: usize,
    pub active_export_jobs: usize,
    pub global_monitoring_paused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExportLogFormat {
    Markdown,
    Json,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExportLogScope {
    Filtered,
    All,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportActivityLogsRequest {
    pub file_path: String,
    pub format: ExportLogFormat,
    pub scope: ExportLogScope,
    pub filter: Option<ActivityLogQuery>,
    pub mask_identity: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportActivityLogsResult {
    pub file_path: String,
    pub exported_count: usize,
    pub file_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportEnvironmentSnapshot {
    pub exported_at: String,
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub ffmpeg_available: bool,
    pub ffmpeg_version: Option<String>,
    pub ytdlp_available: bool,
    pub ytdlp_version: Option<String>,
    pub streamlink_available: bool,
    pub streamlink_version: Option<String>,
    pub disk_free_bytes: u64,
    pub disk_total_bytes: u64,
    pub save_dir_used_bytes: u64,
    pub save_dir: String,
    pub total_channels: usize,
    pub enabled_channels: usize,
    pub recording_channels: usize,
    pub issue_channels: usize,
    pub max_concurrent_recordings: u32,
    pub poll_interval_secs: u64,
    pub grace_period_secs: u64,
    pub force_ipv4: bool,
    pub use_system_proxy: bool,
    pub proxy_configured: bool,
    pub debug_mode: bool,
    pub masked_identity: bool,
}

type ActivitySummaryTuple = (u64, u64, u64, i64, Vec<CategoryCounts>, Vec<IssueCluster>);

enum WriterMsg {
    Record(Box<ActivityLogEntry>),
    Flush(mpsc::SyncSender<()>),
}

struct ActivityLogRuntime {
    db_path: PathBuf,
    tx: SyncSender<WriterMsg>,
    debug_mode: Arc<AtomicBool>,
    app_handle: Arc<RwLock<Option<AppHandle>>>,
}

static ACTIVITY_LOG: OnceLock<ActivityLogRuntime> = OnceLock::new();

pub fn redact_secrets(input: &str) -> String {
    static RE_PROXY_AUTH: OnceLock<Regex> = OnceLock::new();
    static RE_HEADER_SECRET: OnceLock<Regex> = OnceLock::new();
    static RE_QUERY_SECRET: OnceLock<Regex> = OnceLock::new();
    static RE_COOKIE_CLI: OnceLock<Regex> = OnceLock::new();

    if input.is_empty() {
        return String::new();
    }

    let re_proxy = RE_PROXY_AUTH.get_or_init(|| {
        Regex::new(r"([a-zA-Z][a-zA-Z0-9+.-]*://)([^:@/\s]+):([^@/\s]+)@")
            .expect("valid proxy auth regex")
    });
    let re_header = RE_HEADER_SECRET.get_or_init(|| {
        Regex::new(r#"(?i)\b(Cookie|Set-Cookie|Authorization|Proxy-Authorization|X-Auth-Token|X-Api-Key|X-CSRF-Token)\s*[:=]\s*[^\r\n"']+"#)
            .expect("valid header secret regex")
    });
    let re_query = RE_QUERY_SECRET.get_or_init(|| {
        Regex::new(r"(?i)([?&](?:token|sig|sv_sig|signature|auth|key|apikey|api_key|pass|password|cookie|session|jwt|access_token|refresh_token|client_secret|id_token|x-amz-signature|x-amz-security-token|hdnts|wmsAuthSign)=)[^&\s'\x22\]]+")
            .expect("valid query secret regex")
    });
    let re_cookie_cli = RE_COOKIE_CLI.get_or_init(|| {
        Regex::new(r#"(?i)(--(?:cookies(?:-from-browser)?|http-cookie)(?:\s+|=))(?:"[^"]+"|\S+)"#)
            .expect("valid cookie cli regex")
    });
    static RE_BEARER: OnceLock<Regex> = OnceLock::new();
    static RE_JSON_TOKEN: OnceLock<Regex> = OnceLock::new();
    static RE_TELEGRAM_BOT: OnceLock<Regex> = OnceLock::new();
    static RE_DISCORD_WEBHOOK: OnceLock<Regex> = OnceLock::new();
    let re_bearer = RE_BEARER.get_or_init(|| {
        Regex::new(r"(?i)\b(Bearer\s+)[A-Za-z0-9._~+/=-]{8,}")
            .expect("valid bearer regex")
    });
    let re_json_token = RE_JSON_TOKEN.get_or_init(|| {
        Regex::new(r#"(?i)("(?:access_token|refresh_token|client_secret|id_token|bot_token)"\s*:\s*")[^"]+(")"#)
            .expect("valid json token regex")
    });
    let re_tg = RE_TELEGRAM_BOT.get_or_init(|| {
        Regex::new(r"(?i)(https?://api\.telegram\.org/bot)\d+:[A-Za-z0-9_-]+")
            .expect("valid telegram bot regex")
    });
    let re_discord = RE_DISCORD_WEBHOOK.get_or_init(|| {
        Regex::new(r"(?i)(https?://(?:[\w-]+\.)?discord(?:app)?\.com/api/webhooks/\d+)/[A-Za-z0-9_-]+")
            .expect("valid discord webhook regex")
    });

    let step1 = re_proxy.replace_all(input, "$1***:***@");
    let step2 = re_header.replace_all(&step1, "$1: [REDACTED]");
    let step3 = re_query.replace_all(&step2, "$1[REDACTED]");
    let step4 = re_cookie_cli.replace_all(&step3, "$1[REDACTED]");
    let step4b = re_bearer.replace_all(&step4, "$1[REDACTED]");
    let step4c = re_json_token.replace_all(&step4b, "$1[REDACTED]$2");
    let step5 = re_tg.replace_all(&step4c, "$1[REDACTED]");
    re_discord.replace_all(&step5, "$1/[REDACTED]").into_owned()
}

fn truncate_str(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… [truncated]", &s[..end])
}

pub fn format_command_preview(program: &str, args: &[String]) -> String {
    let joined = std::iter::once(program.to_string())
        .chain(args.iter().map(|a| {
            if a.contains(' ') || a.contains('"') {
                format!("\"{}\"", a.replace('"', "\\\""))
            } else {
                a.clone()
            }
        }))
        .collect::<Vec<_>>()
        .join(" ");
    truncate_str(&redact_secrets(&joined), MAX_COMMAND_LEN)
}

fn open_and_init_schema(db_path: &Path) -> Result<Connection, String> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Không tạo được thư mục activity log DB: {}", e))?;
    }
    let conn = Connection::open(db_path)
        .map_err(|e| format!("Không mở được activity_logs.db: {}", e))?;
    init_schema_on_conn(&conn)?;
    Ok(conn)
}

fn init_schema_on_conn(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;
         PRAGMA auto_vacuum = INCREMENTAL;
         CREATE TABLE IF NOT EXISTS activity_logs (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             ts TEXT NOT NULL,
             level TEXT NOT NULL,
             category TEXT NOT NULL,
             stage TEXT NOT NULL,
             summary TEXT NOT NULL,
             channel_id TEXT,
             channel_name TEXT,
             platform TEXT,
             session_id TEXT,
             job_id TEXT,
             error_code TEXT,
             exit_code INTEGER,
             duration_ms INTEGER,
             command TEXT,
             details TEXT
         );
         CREATE INDEX IF NOT EXISTS idx_activity_logs_ts ON activity_logs(ts DESC);
         CREATE INDEX IF NOT EXISTS idx_activity_logs_cat_id ON activity_logs(category, id DESC);
         CREATE INDEX IF NOT EXISTS idx_activity_logs_level_id ON activity_logs(level, id DESC);
         CREATE INDEX IF NOT EXISTS idx_activity_logs_channel_id ON activity_logs(channel_id, id DESC);
         CREATE INDEX IF NOT EXISTS idx_activity_logs_session_id ON activity_logs(session_id, id ASC);
         CREATE INDEX IF NOT EXISTS idx_activity_logs_job_id ON activity_logs(job_id, id ASC);
         CREATE INDEX IF NOT EXISTS idx_activity_logs_error_code ON activity_logs(error_code);",
    )
    .map_err(|e| format!("Lỗi tạo schema activity_logs: {}", e))
}

fn open_read_conn(db_path: &Path) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Không mở đọc activity_logs.db: {}", e))?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(5000));
    Ok(conn)
}

fn prune_old_rows(conn: &Connection, now_utc: DateTime<Utc>) {
    let cutoff = (now_utc - Duration::days(RETENTION_DAYS)).to_rfc3339();
    let _ = conn.execute("DELETE FROM activity_logs WHERE ts < ?1", params![cutoff]);
    let _ = conn.execute(
        "DELETE FROM activity_logs WHERE id <= (
            SELECT id FROM activity_logs ORDER BY id DESC LIMIT 1 OFFSET ?1
         )",
        params![MAX_LOG_ROWS],
    );
    let _ = conn.execute_batch("PRAGMA incremental_vacuum(200);");
}

fn insert_batch(
    conn: &mut Connection,
    batch: &mut Vec<ActivityLogEntry>,
) -> Result<Vec<ActivityLogEntry>, String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let mut inserted = Vec::with_capacity(batch.len());
    {
        let mut stmt = tx
            .prepare_cached(
                "INSERT INTO activity_logs (
                    ts, level, category, stage, summary,
                    channel_id, channel_name, platform,
                    session_id, job_id, error_code, exit_code,
                    duration_ms, command, details
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            )
            .map_err(|e| e.to_string())?;
        for entry in batch.iter() {
            stmt.execute(params![
                entry.ts,
                entry.level.as_str(),
                entry.category.as_str(),
                entry.stage,
                entry.summary,
                entry.channel_id,
                entry.channel_name,
                entry.platform,
                entry.session_id,
                entry.job_id,
                entry.error_code,
                entry.exit_code,
                entry.duration_ms,
                entry.command,
                entry.details,
            ])
            .map_err(|e| e.to_string())?;
            let mut copy = entry.clone();
            copy.id = tx.last_insert_rowid();
            inserted.push(copy);
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    batch.clear();
    Ok(inserted)
}

fn spawn_writer_thread(
    db_path: PathBuf,
    rx: mpsc::Receiver<WriterMsg>,
    app_handle: Arc<RwLock<Option<AppHandle>>>,
) {
    let _ = std::thread::Builder::new()
        .name("activity-log-writer".to_string())
        .spawn(move || {
            let mut conn = match open_and_init_schema(&db_path) {
                Ok(c) => c,
                Err(_) => return,
            };
            prune_old_rows(&conn, Utc::now());

            let mut pending: Vec<ActivityLogEntry> = Vec::with_capacity(BATCH_FLUSH_LIMIT);
            let mut writes_since_prune: usize = 0;

            loop {
                let mut flush_ack: Option<mpsc::SyncSender<()>> = None;
                let first = match rx.recv() {
                    Ok(msg) => msg,
                    Err(_) => break,
                };
                match first {
                    WriterMsg::Record(entry) => pending.push(*entry),
                    WriterMsg::Flush(ack) => flush_ack = Some(ack),
                }

                if flush_ack.is_none() {
                    let deadline =
                        std::time::Instant::now() + std::time::Duration::from_millis(BATCH_FLUSH_MS);
                    while pending.len() < BATCH_FLUSH_LIMIT {
                        let remaining =
                            deadline.saturating_duration_since(std::time::Instant::now());
                        if remaining.is_zero() {
                            break;
                        }
                        match rx.recv_timeout(remaining) {
                            Ok(WriterMsg::Record(entry)) => pending.push(*entry),
                            Ok(WriterMsg::Flush(ack)) => {
                                flush_ack = Some(ack);
                                break;
                            }
                            Err(RecvTimeoutError::Timeout) => break,
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    }
                }

                if !pending.is_empty() {
                    let count = pending.len();
                    let batch_res = match insert_batch(&mut conn, &mut pending) {
                        Ok(inserted) => Ok(inserted),
                        Err(_) => {
                            // Retry once on transient SQLITE_BUSY before discarding
                            std::thread::sleep(std::time::Duration::from_millis(100));
                            if pending.is_empty() {
                                Err(())
                            } else {
                                insert_batch(&mut conn, &mut pending).map_err(|_| ())
                            }
                        }
                    };
                    match batch_res {
                        Ok(inserted) => {
                            writes_since_prune += count;
                            if writes_since_prune >= PRUNE_EVERY_N_WRITES {
                                writes_since_prune = 0;
                                prune_old_rows(&conn, Utc::now());
                            }
                            if let Ok(guard) = app_handle.read() {
                                if let Some(ref app) = *guard {
                                    if !inserted.is_empty() {
                                        let _ = app.emit("activity-log-batch", &inserted);
                                    }
                                }
                            }
                        }
                        Err(_) => {
                            pending.clear();
                        }
                    }
                }

                if let Some(ack) = flush_ack {
                    let _ = conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
                    let _ = ack.send(());
                }
            }
        });
}

pub fn init(app_data_dir: &Path) {
    if ACTIVITY_LOG.get().is_some() {
        return;
    }
    let db_path = app_data_dir.join("activity_logs.db");
    // Ensure schema exists synchronously before any immediate query on startup.
    let _ = open_and_init_schema(&db_path);

    let (tx, rx) = mpsc::sync_channel::<WriterMsg>(WRITER_CHANNEL_CAPACITY);
    let debug_mode = Arc::new(AtomicBool::new(false));
    let app_handle = Arc::new(RwLock::new(None));

    spawn_writer_thread(db_path.clone(), rx, Arc::clone(&app_handle));

    let _ = ACTIVITY_LOG.set(ActivityLogRuntime {
        db_path,
        tx,
        debug_mode,
        app_handle,
    });
}

pub fn attach_app_handle(app: AppHandle) {
    if let Some(rt) = ACTIVITY_LOG.get() {
        if let Ok(mut guard) = rt.app_handle.write() {
            *guard = Some(app);
        }
    }
}

/// Flushes queued activity log records synchronously and checkpoints the WAL before app exit.
pub fn flush_and_shutdown() {
    if let Some(rt) = ACTIVITY_LOG.get() {
        let (ack_tx, ack_rx) = mpsc::sync_channel::<()>(1);
        if rt.tx.send(WriterMsg::Flush(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(std::time::Duration::from_secs(2));
        }
    }
}

pub fn is_debug_enabled() -> bool {
    ACTIVITY_LOG
        .get()
        .map(|rt| rt.debug_mode.load(Ordering::Relaxed))
        .unwrap_or(false)
}

pub fn set_debug_enabled(enabled: bool) -> bool {
    if let Some(rt) = ACTIVITY_LOG.get() {
        rt.debug_mode.store(enabled, Ordering::Relaxed);
    }
    enabled
}

pub fn record(input: ActivityLogInput) {
    if input.level == LogLevel::Debug && !is_debug_enabled() {
        return;
    }

    let summary = redact_secrets(&input.summary);
    let command = input
        .command
        .map(|c| truncate_str(&redact_secrets(&c), MAX_COMMAND_LEN))
        .filter(|s| !s.trim().is_empty());
    let details = input
        .details
        .map(|d| truncate_str(&redact_secrets(&d), MAX_DETAILS_LEN))
        .filter(|s| !s.trim().is_empty());

    let mut raw_msg = format!("[{}:{}] {}", input.category.as_str(), input.stage, summary);
    if let Some(ref ch_name) = input.channel_name {
        raw_msg.push_str(&format!(" | ch={}", ch_name));
    }
    if let Some(ref code) = input.error_code {
        raw_msg.push_str(&format!(" | code={}", code));
    }
    if let Some(exit) = input.exit_code {
        raw_msg.push_str(&format!(" | exit={}", exit));
    }
    crate::logger::write_file_only(input.level.upper_tag(), &raw_msg);

    let Some(rt) = ACTIVITY_LOG.get() else {
        return;
    };

    let entry = ActivityLogEntry {
        id: 0,
        ts: Utc::now().to_rfc3339(),
        level: input.level,
        category: input.category,
        stage: input.stage,
        summary,
        channel_id: input.channel_id,
        channel_name: input.channel_name,
        platform: input.platform,
        session_id: input.session_id,
        job_id: input.job_id,
        error_code: input.error_code,
        exit_code: input.exit_code,
        duration_ms: input.duration_ms,
        command,
        details,
    };

    // Never block caller thread if writer queue is saturated.
    let _ = rt.tx.try_send(WriterMsg::Record(Box::new(entry)));
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<ActivityLogEntry> {
    let level_raw: String = row.get(2)?;
    let cat_raw: String = row.get(3)?;
    Ok(ActivityLogEntry {
        id: row.get(0)?,
        ts: row.get(1)?,
        level: LogLevel::from_str_lossy(&level_raw),
        category: LogCategory::from_str_lossy(&cat_raw),
        stage: row.get(4)?,
        summary: row.get(5)?,
        channel_id: row.get(6)?,
        channel_name: row.get(7)?,
        platform: row.get(8)?,
        session_id: row.get(9)?,
        job_id: row.get(10)?,
        error_code: row.get(11)?,
        exit_code: row.get(12)?,
        duration_ms: row.get(13)?,
        command: row.get(14)?,
        details: row.get(15)?,
    })
}

fn build_where_clause(
    filter: &ActivityLogQuery,
    include_before_id: bool,
) -> (String, Vec<rusqlite::types::Value>) {
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<rusqlite::types::Value> = Vec::new();

    if let Some(cat) = filter.category {
        clauses.push("category = ?".to_string());
        values.push(rusqlite::types::Value::Text(cat.as_str().to_string()));
    }
    if let Some(ref levels) = filter.levels {
        if !levels.is_empty() {
            let placeholders = vec!["?"; levels.len()].join(", ");
            clauses.push(format!("level IN ({})", placeholders));
            for lvl in levels {
                values.push(rusqlite::types::Value::Text(lvl.as_str().to_string()));
            }
        }
    }
    if let Some(ref cid) = filter.channel_id {
        let trimmed = cid.trim();
        if !trimmed.is_empty() {
            clauses.push("channel_id = ?".to_string());
            values.push(rusqlite::types::Value::Text(trimmed.to_string()));
        }
    }
    if let Some(ref sid) = filter.session_id {
        let trimmed = sid.trim();
        if !trimmed.is_empty() {
            clauses.push("session_id = ?".to_string());
            values.push(rusqlite::types::Value::Text(trimmed.to_string()));
        }
    }
    if let Some(ref jid) = filter.job_id {
        let trimmed = jid.trim();
        if !trimmed.is_empty() {
            clauses.push("job_id = ?".to_string());
            values.push(rusqlite::types::Value::Text(trimmed.to_string()));
        }
    }
    if let Some(ref ec) = filter.error_code {
        let trimmed = ec.trim();
        if !trimmed.is_empty() {
            clauses.push("error_code = ?".to_string());
            values.push(rusqlite::types::Value::Text(trimmed.to_string()));
        }
    }
    if let Some(ref since_ts) = filter.since_ts {
        let trimmed = since_ts.trim();
        if !trimmed.is_empty() {
            clauses.push("ts >= ?".to_string());
            values.push(rusqlite::types::Value::Text(trimmed.to_string()));
        }
    }
    if let Some(ref q) = filter.search {
        let trimmed = q.trim();
        if !trimmed.is_empty() {
            let pat = format!("%{}%", trimmed.to_lowercase());
            clauses.push(
                "(LOWER(summary) LIKE ? OR LOWER(COALESCE(details, '')) LIKE ? OR LOWER(COALESCE(command, '')) LIKE ? OR LOWER(COALESCE(channel_name, '')) LIKE ? OR LOWER(COALESCE(error_code, '')) LIKE ? OR LOWER(stage) LIKE ?)".to_string(),
            );
            for _ in 0..6 {
                values.push(rusqlite::types::Value::Text(pat.clone()));
            }
        }
    }
    if include_before_id {
        if let Some(before_id) = filter.before_id {
            clauses.push("id < ?".to_string());
            values.push(rusqlite::types::Value::Integer(before_id));
        }
    }

    if clauses.is_empty() {
        (String::new(), values)
    } else {
        (format!("WHERE {}", clauses.join(" AND ")), values)
    }
}

pub fn query_logs_from_conn(
    conn: &Connection,
    filter: &ActivityLogQuery,
    debug_mode: bool,
) -> Result<ActivityLogPage, String> {
    let limit = filter.limit.unwrap_or(200).clamp(1, 1000) as usize;
    let (count_where, count_vals) = build_where_clause(filter, false);
    let count_sql = format!("SELECT COUNT(*) FROM activity_logs {}", count_where);
    let total_matched: u64 = conn
        .query_row(
            &count_sql,
            rusqlite::params_from_iter(count_vals.iter()),
            |r| r.get::<_, i64>(0),
        )
        .map_err(|e| e.to_string())?
        .max(0) as u64;

    let (page_where, mut page_vals) = build_where_clause(filter, true);
    let sql = format!(
        "SELECT id, ts, level, category, stage, summary,
                channel_id, channel_name, platform, session_id, job_id,
                error_code, exit_code, duration_ms, command, details
         FROM activity_logs
         {}
         ORDER BY id DESC
         LIMIT ?",
        page_where
    );
    page_vals.push(rusqlite::types::Value::Integer((limit + 1) as i64));

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let mut rows = stmt
        .query_map(rusqlite::params_from_iter(page_vals.iter()), row_to_entry)
        .map_err(|e| e.to_string())?
        .flatten()
        .collect::<Vec<_>>();

    let has_more = rows.len() > limit;
    if has_more {
        rows.truncate(limit);
    }

    Ok(ActivityLogPage {
        entries: rows,
        total_matched,
        has_more,
        debug_mode,
    })
}

pub fn query_logs(filter: &ActivityLogQuery) -> Result<ActivityLogPage, String> {
    let Some(rt) = ACTIVITY_LOG.get() else {
        return Ok(ActivityLogPage {
            entries: Vec::new(),
            total_matched: 0,
            has_more: false,
            debug_mode: false,
        });
    };
    let conn = open_read_conn(&rt.db_path)?;
    query_logs_from_conn(&conn, filter, is_debug_enabled())
}

pub fn get_trace_from_conn(
    conn: &Connection,
    session_id: Option<&str>,
    job_id: Option<&str>,
) -> Result<Vec<ActivityLogEntry>, String> {
    let sid = session_id.map(str::trim).filter(|s| !s.is_empty());
    let jid = job_id.map(str::trim).filter(|s| !s.is_empty());
    if sid.is_none() && jid.is_none() {
        return Ok(Vec::new());
    }

    let (sql, vals): (&str, Vec<rusqlite::types::Value>) = match (sid, jid) {
        (Some(s), Some(j)) => (
            "SELECT id, ts, level, category, stage, summary,
                    channel_id, channel_name, platform, session_id, job_id,
                    error_code, exit_code, duration_ms, command, details
             FROM activity_logs
             WHERE session_id = ? OR job_id = ?
             ORDER BY id ASC
             LIMIT 1000",
            vec![
                rusqlite::types::Value::Text(s.to_string()),
                rusqlite::types::Value::Text(j.to_string()),
            ],
        ),
        (Some(s), None) => (
            "SELECT id, ts, level, category, stage, summary,
                    channel_id, channel_name, platform, session_id, job_id,
                    error_code, exit_code, duration_ms, command, details
             FROM activity_logs
             WHERE session_id = ?
             ORDER BY id ASC
             LIMIT 1000",
            vec![rusqlite::types::Value::Text(s.to_string())],
        ),
        (None, Some(j)) => (
            "SELECT id, ts, level, category, stage, summary,
                    channel_id, channel_name, platform, session_id, job_id,
                    error_code, exit_code, duration_ms, command, details
             FROM activity_logs
             WHERE job_id = ?
             ORDER BY id ASC
             LIMIT 1000",
            vec![rusqlite::types::Value::Text(j.to_string())],
        ),
        (None, None) => unreachable!(),
    };

    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(vals.iter()), row_to_entry)
        .map_err(|e| e.to_string())?
        .flatten()
        .collect::<Vec<_>>();
    Ok(rows)
}

pub fn get_trace(
    session_id: Option<&str>,
    job_id: Option<&str>,
) -> Result<Vec<ActivityLogEntry>, String> {
    let Some(rt) = ACTIVITY_LOG.get() else {
        return Ok(Vec::new());
    };
    let conn = open_read_conn(&rt.db_path)?;
    get_trace_from_conn(&conn, session_id, job_id)
}

pub fn compute_db_summary_from_conn(
    conn: &Connection,
    since_hours: u32,
) -> Result<ActivitySummaryTuple, String> {
    let since_ts = (Utc::now() - Duration::hours(since_hours.max(1) as i64)).to_rfc3339();

    let total_entries: u64 = conn
        .query_row("SELECT COUNT(*) FROM activity_logs", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0)
        .max(0) as u64;

    let error_count_24h: u64 = conn
        .query_row(
            "SELECT COUNT(*) FROM activity_logs WHERE level = 'error' AND ts >= ?1",
            params![since_ts],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        .max(0) as u64;

    let warn_count_24h: u64 = conn
        .query_row(
            "SELECT COUNT(*) FROM activity_logs WHERE level = 'warn' AND ts >= ?1",
            params![since_ts],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        .max(0) as u64;

    let latest_error_id: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(id), 0) FROM activity_logs WHERE level = 'error'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0);

    let mut cat_map: HashMap<LogCategory, CategoryCounts> = HashMap::new();
    for cat in LogCategory::ALL {
        cat_map.insert(
            *cat,
            CategoryCounts {
                category: *cat,
                total: 0,
                errors: 0,
                warns: 0,
            },
        );
    }

    {
        let mut stmt = conn
            .prepare(
                "SELECT category,
                        COUNT(*) as total,
                        SUM(CASE WHEN level = 'error' THEN 1 ELSE 0 END) as errors,
                        SUM(CASE WHEN level = 'warn' THEN 1 ELSE 0 END) as warns
                 FROM activity_logs
                 GROUP BY category",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let cat_str: String = row.get(0)?;
                let total: i64 = row.get(1)?;
                let errors: i64 = row.get(2)?;
                let warns: i64 = row.get(3)?;
                Ok((cat_str, total, errors, warns))
            })
            .map_err(|e| e.to_string())?;

        for (cat_str, total, errors, warns) in rows.flatten() {
            let cat = LogCategory::from_str_lossy(&cat_str);
            if let Some(entry) = cat_map.get_mut(&cat) {
                entry.total = total.max(0) as u64;
                entry.errors = errors.max(0) as u64;
                entry.warns = warns.max(0) as u64;
            }
        }
    }

    let category_counts = LogCategory::ALL
        .iter()
        .filter_map(|c| cat_map.get(c).cloned())
        .collect::<Vec<_>>();

    // Aggregate recent errors/warns into actionable clusters for debugging
    #[derive(Default)]
    struct ClusterAcc {
        category: Option<LogCategory>,
        stage: String,
        error_code: String,
        latest_level: Option<LogLevel>,
        count: u64,
        latest_ts: String,
        latest_entry_id: i64,
        sample_summary: String,
        channels_seen: HashSet<String>,
        affected_channels: Vec<String>,
        sample_channel_id: Option<String>,
        sample_platform: Option<String>,
        sample_details: Option<String>,
        sample_session_id: Option<String>,
        sample_job_id: Option<String>,
    }

    let mut clusters_map: HashMap<(String, String, String), ClusterAcc> = HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, ts, level, category, stage,
                        COALESCE(NULLIF(error_code, ''), UPPER(level) || '_' || UPPER(stage)),
                        summary, channel_id, channel_name, platform, session_id, job_id, details
                 FROM activity_logs
                 WHERE level IN ('error', 'warn') AND ts >= ?1
                 ORDER BY id DESC
                 LIMIT 2000",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![since_ts], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                    row.get::<_, Option<String>>(11)?,
                    row.get::<_, Option<String>>(12)?,
                ))
            })
            .map_err(|e| e.to_string())?;

        for (id, ts, level_str, cat_str, stage, code, summary, ch_id, ch_name, platform, sid, jid, details) in
            rows.flatten()
        {
            let level = LogLevel::from_str_lossy(&level_str);
            let key = (cat_str.clone(), stage.clone(), code.clone());
            let acc = clusters_map.entry(key).or_insert_with(|| ClusterAcc {
                category: Some(LogCategory::from_str_lossy(&cat_str)),
                stage: stage.clone(),
                error_code: code.clone(),
                latest_level: Some(level),
                count: 0,
                latest_ts: ts.clone(),
                latest_entry_id: id,
                sample_summary: summary.clone(),
                channels_seen: HashSet::new(),
                affected_channels: Vec::new(),
                sample_channel_id: ch_id.clone(),
                sample_platform: platform.clone(),
                sample_details: details.clone(),
                sample_session_id: sid.clone(),
                sample_job_id: jid.clone(),
            });
            acc.count += 1;
            if let Some(ch) = ch_name {
                if !ch.trim().is_empty() && acc.channels_seen.insert(ch.clone()) && acc.affected_channels.len() < 12 {
                    acc.affected_channels.push(ch);
                }
            }
            if acc.sample_channel_id.is_none() && ch_id.is_some() {
                acc.sample_channel_id = ch_id;
            }
            if acc.sample_platform.is_none() && platform.is_some() {
                acc.sample_platform = platform;
            }
            if acc.sample_details.is_none() && details.is_some() {
                acc.sample_details = details;
            }
            if acc.sample_session_id.is_none() && sid.is_some() {
                acc.sample_session_id = sid;
            }
            if acc.sample_job_id.is_none() && jid.is_some() {
                acc.sample_job_id = jid;
            }
        }
    }

    let mut issue_clusters = clusters_map
        .into_values()
        .map(|acc| IssueCluster {
            category: acc.category.unwrap_or(LogCategory::System),
            stage: acc.stage,
            error_code: acc.error_code,
            latest_level: acc.latest_level.unwrap_or(LogLevel::Warn),
            count: acc.count,
            latest_ts: acc.latest_ts,
            latest_entry_id: acc.latest_entry_id,
            sample_summary: acc.sample_summary,
            affected_channels: acc.affected_channels,
            sample_channel_id: acc.sample_channel_id,
            sample_platform: acc.sample_platform,
            sample_details: acc.sample_details,
            sample_session_id: acc.sample_session_id,
            sample_job_id: acc.sample_job_id,
        })
        .collect::<Vec<_>>();

    issue_clusters.sort_by(|a, b| {
        let sev = |l: LogLevel| match l {
            LogLevel::Error => 0u8,
            LogLevel::Warn => 1u8,
            _ => 2u8,
        };
        sev(a.latest_level)
            .cmp(&sev(b.latest_level))
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| b.latest_entry_id.cmp(&a.latest_entry_id))
    });
    issue_clusters.truncate(40);

    Ok((
        total_entries,
        error_count_24h,
        warn_count_24h,
        latest_error_id,
        category_counts,
        issue_clusters,
    ))
}

pub fn get_db_summary(since_hours: u32) -> Result<ActivitySummaryTuple, String> {
    let Some(rt) = ACTIVITY_LOG.get() else {
        let empty_cats = LogCategory::ALL
            .iter()
            .map(|c| CategoryCounts {
                category: *c,
                total: 0,
                errors: 0,
                warns: 0,
            })
            .collect();
        return Ok((0, 0, 0, 0, empty_cats, Vec::new()));
    };
    let conn = open_read_conn(&rt.db_path)?;
    compute_db_summary_from_conn(&conn, since_hours)
}

pub fn clear_logs(category: Option<LogCategory>) -> Result<u64, String> {
    let Some(rt) = ACTIVITY_LOG.get() else {
        return Ok(0);
    };
    // Flush queued writer entries BEFORE deleting so buffered logs don't reappear.
    let (ack_tx, ack_rx) = mpsc::sync_channel::<()>(1);
    if rt.tx.send(WriterMsg::Flush(ack_tx)).is_ok() {
        let _ = ack_rx.recv_timeout(std::time::Duration::from_secs(2));
    }
    let conn = open_and_init_schema(&rt.db_path)?;
    let deleted = match category {
        Some(cat) => conn
            .execute(
                "DELETE FROM activity_logs WHERE category = ?1",
                params![cat.as_str()],
            )
            .map_err(|e| e.to_string())?,
        None => conn
            .execute("DELETE FROM activity_logs", [])
            .map_err(|e| e.to_string())?,
    };
    Ok(deleted as u64)
}

fn user_home_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)([A-Za-z]:[\\/]Users[\\/][^\\/\s'\x22]+|/home/[^/\s'\x22]+)")
            .expect("valid user home regex")
    })
}

struct IdentityMasker {
    channel_aliases: HashMap<String, String>,
    next_index: usize,
    save_dir: String,
    user_home_re: &'static Regex,
}

impl IdentityMasker {
    fn new(save_dir: &str) -> Self {
        Self {
            channel_aliases: HashMap::new(),
            next_index: 1,
            save_dir: save_dir.trim().to_string(),
            user_home_re: user_home_regex(),
        }
    }

    fn mask_entry(&mut self, entry: &ActivityLogEntry) -> ActivityLogEntry {
        let alias = self.alias_for(entry.channel_id.as_deref(), entry.channel_name.as_deref());
        ActivityLogEntry {
            id: entry.id,
            ts: entry.ts.clone(),
            level: entry.level,
            category: entry.category,
            stage: entry.stage.clone(),
            summary: self.mask_text(&entry.summary, entry.channel_name.as_deref(), alias.as_deref()),
            channel_id: entry
                .channel_id
                .as_ref()
                .map(|_| alias.clone().unwrap_or_else(|| "Channel #?".to_string())),
            channel_name: alias.clone().or_else(|| entry.channel_name.clone()),
            platform: entry.platform.clone(),
            session_id: entry.session_id.clone(),
            job_id: entry.job_id.clone(),
            error_code: entry.error_code.clone(),
            exit_code: entry.exit_code,
            duration_ms: entry.duration_ms,
            command: entry.command.as_ref().map(|c| {
                self.mask_text(c, entry.channel_name.as_deref(), alias.as_deref())
            }),
            details: entry.details.as_ref().map(|d| {
                self.mask_text(d, entry.channel_name.as_deref(), alias.as_deref())
            }),
        }
    }

    fn alias_for(&mut self, channel_id: Option<&str>, channel_name: Option<&str>) -> Option<String> {
        let key = channel_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                channel_name
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })?;
        if let Some(existing) = self.channel_aliases.get(&key) {
            return Some(existing.clone());
        }
        let alias = format!("Channel #{}", self.next_index);
        self.next_index += 1;
        self.channel_aliases.insert(key, alias.clone());
        if let Some(name) = channel_name.map(str::trim).filter(|s| !s.is_empty()) {
            self.channel_aliases
                .entry(name.to_string())
                .or_insert_with(|| alias.clone());
        }
        Some(alias)
    }

    fn mask_text(&self, input: &str, channel_name: Option<&str>, alias: Option<&str>) -> String {
        static RE_HTTP_URL: OnceLock<Regex> = OnceLock::new();
        let re_url = RE_HTTP_URL
            .get_or_init(|| Regex::new(r"https?://[^\s'\x22>)\]]+").expect("valid url regex"));

        let mut out = input.to_string();
        if !self.save_dir.is_empty() {
            let norm_fwd = self.save_dir.replace('\\', "/");
            let norm_back = self.save_dir.replace('/', "\\");
            out = out.replace(&self.save_dir, "<SAVE_DIR>");
            out = out.replace(&norm_fwd, "<SAVE_DIR>");
            out = out.replace(&norm_back, "<SAVE_DIR>");
        }
        out = self
            .user_home_re
            .replace_all(&out, "<USER_HOME>")
            .into_owned();
        out = re_url.replace_all(&out, "[URL_HIDDEN]").into_owned();

        if let (Some(name), Some(al)) = (channel_name, alias) {
            let trimmed = name.trim();
            if !trimmed.is_empty() && trimmed.len() >= 2 {
                out = out.replace(trimmed, al);
            }
        }
        out
    }
}

#[cfg(test)]
pub fn mask_entry_for_export(
    entry: &ActivityLogEntry,
    save_dir: &str,
    existing_aliases: &mut HashMap<String, String>,
) -> ActivityLogEntry {
    let mut masker = IdentityMasker::new(save_dir);
    masker.channel_aliases = std::mem::take(existing_aliases);
    masker.next_index = masker.channel_aliases.values().collect::<HashSet<_>>().len() + 1;
    let masked = masker.mask_entry(entry);
    *existing_aliases = masker.channel_aliases;
    masked
}

fn prepare_export_payload(
    entries: Vec<ActivityLogEntry>,
    clusters: Vec<IssueCluster>,
    mut env: ExportEnvironmentSnapshot,
    mask_identity: bool,
) -> (Vec<ActivityLogEntry>, Vec<IssueCluster>, ExportEnvironmentSnapshot) {
    if !mask_identity {
        return (entries, clusters, env);
    }
    let save_dir_orig = env.save_dir.clone();
    env.save_dir = "<SAVE_DIR>".to_string();
    env.masked_identity = true;

    let mut masker = IdentityMasker::new(&save_dir_orig);
    let masked_entries = entries
        .iter()
        .map(|e| masker.mask_entry(e))
        .collect::<Vec<_>>();

    let masked_clusters = clusters
        .into_iter()
        .map(|mut cl| {
            let mut masked_channels = Vec::with_capacity(cl.affected_channels.len());
            for ch in &cl.affected_channels {
                if let Some(a) = masker.alias_for(None, Some(ch)) {
                    masked_channels.push(a);
                }
            }
            cl.sample_summary = masker.mask_text(&cl.sample_summary, None, None);
            if let Some(ref det) = cl.sample_details {
                let mut masked_det = masker.mask_text(det, cl.sample_channel_id.as_deref(), None);
                for ch in &cl.affected_channels {
                    if let Some(a) = masker.channel_aliases.get(ch) {
                        masked_det = masked_det.replace(ch, a);
                    }
                }
                cl.sample_details = Some(masked_det);
            }
            for ch in &cl.affected_channels {
                if let Some(a) = masker.channel_aliases.get(ch) {
                    cl.sample_summary = cl.sample_summary.replace(ch, a);
                }
            }
            if let Some(ref cid) = cl.sample_channel_id {
                cl.sample_channel_id = masker.alias_for(Some(cid), None);
            }
            cl.affected_channels = masked_channels;
            cl
        })
        .collect();

    (masked_entries, masked_clusters, env)
}

fn format_gb(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

pub fn render_export_content(
    format: ExportLogFormat,
    entries: &[ActivityLogEntry],
    clusters: &[IssueCluster],
    env: &ExportEnvironmentSnapshot,
) -> Result<String, String> {
    match format {
        ExportLogFormat::Json => {
            #[derive(Serialize)]
            #[serde(rename_all = "camelCase")]
            struct JsonExportBundle<'a> {
                environment: &'a ExportEnvironmentSnapshot,
                issue_summary: &'a [IssueCluster],
                exported_count: usize,
                entries: &'a [ActivityLogEntry],
            }
            serde_json::to_string_pretty(&JsonExportBundle {
                environment: env,
                issue_summary: clusters,
                exported_count: entries.len(),
                entries,
            })
            .map_err(|e| format!("Không serialize được JSON log: {}", e))
        }
        ExportLogFormat::Markdown => {
            let mut out = String::new();
            out.push_str("# StreamVault — Báo cáo chẩn đoán hệ thống\n\n");
            out.push_str("## 1. Môi trường & Tình trạng công cụ\n");
            out.push_str(&format!("- **Thời điểm xuất:** `{}`\n", env.exported_at));
            out.push_str(&format!(
                "- **Phiên bản:** `StreamVault v{}` ({} / {})\n",
                env.app_version, env.os, env.arch
            ));
            out.push_str(&format!(
                "- **FFmpeg:** {} {}\n",
                if env.ffmpeg_available { "Sẵn sàng" } else { "Thiếu" },
                env.ffmpeg_version
                    .as_deref()
                    .map(|v| format!("(`{}`)", v))
                    .unwrap_or_default()
            ));
            out.push_str(&format!(
                "- **yt-dlp:** {} {}\n",
                if env.ytdlp_available { "Sẵn sàng" } else { "Thiếu" },
                env.ytdlp_version
                    .as_deref()
                    .map(|v| format!("(`{}`)", v))
                    .unwrap_or_default()
            ));
            out.push_str(&format!(
                "- **Streamlink:** {} {}\n",
                if env.streamlink_available { "Sẵn sàng" } else { "Không có" },
                env.streamlink_version
                    .as_deref()
                    .map(|v| format!("(`{}`)", v))
                    .unwrap_or_default()
            ));
            out.push_str(&format!(
                "- **Lưu trữ:** Thư mục `{}` | Trống `{}` / `{}` | Đã dùng `{}`\n",
                env.save_dir,
                format_gb(env.disk_free_bytes),
                format_gb(env.disk_total_bytes),
                format_gb(env.save_dir_used_bytes)
            ));
            out.push_str(&format!(
                "- **Kênh:** Tổng `{}` | Bật `{}` | Đang quay `{}` | Có sự cố `{}`\n",
                env.total_channels,
                env.enabled_channels,
                env.recording_channels,
                env.issue_channels
            ));
            out.push_str(&format!(
                "- **Cấu hình quét/mạng:** maxConcurrent=`{}`, poll=`{}s`, grace=`{}s`, forceIPv4=`{}`, systemProxy=`{}`, proxyConfigured=`{}`, debugMode=`{}`, maskedIdentity=`{}`\n\n",
                env.max_concurrent_recordings,
                env.poll_interval_secs,
                env.grace_period_secs,
                env.force_ipv4,
                env.use_system_proxy,
                env.proxy_configured,
                env.debug_mode,
                env.masked_identity
            ));

            out.push_str("## 2. Tổng hợp cụm sự cố (24h gần nhất)\n");
            if clusters.is_empty() {
                out.push_str("_Không ghi nhận lỗi hoặc cảnh báo nào trong 24h gần nhất._\n\n");
            } else {
                out.push_str("| Luồng | Mã lỗi | Giai đoạn | Số lần | Kênh ảnh hưởng | Tóm tắt gần nhất |\n");
                out.push_str("|---|---|---|---|---|---|\n");
                for cl in clusters.iter().take(25) {
                    let ch_list = if cl.affected_channels.is_empty() {
                        "—".to_string()
                    } else {
                        cl.affected_channels.join(", ")
                    };
                    let summary_safe = cl.sample_summary.replace('|', "\\|").replace('\n', " ");
                    out.push_str(&format!(
                        "| {} | `{}` | `{}` | {} | {} | {} |\n",
                        cl.category.label_vi(),
                        cl.error_code,
                        cl.stage,
                        cl.count,
                        ch_list,
                        summary_safe
                    ));
                }
                out.push('\n');
            }

            out.push_str(&format!("## 3. Chi tiết nhật ký ({} dòng)\n\n", entries.len()));
            for entry in entries {
                let ch_tag = entry
                    .channel_name
                    .as_deref()
                    .map(|n| format!(" [{}]", n))
                    .unwrap_or_default();
                let code_tag = entry
                    .error_code
                    .as_deref()
                    .map(|c| format!(" `{}`", c))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "- **{}** `[{}]` `{}/{}`{}{}: {}\n",
                    entry.ts,
                    entry.level.upper_tag(),
                    entry.category.as_str(),
                    entry.stage,
                    ch_tag,
                    code_tag,
                    entry.summary
                ));
                let mut meta_parts: Vec<String> = Vec::new();
                if let Some(ref sid) = entry.session_id {
                    meta_parts.push(format!("session=`{}`", sid));
                }
                if let Some(ref jid) = entry.job_id {
                    meta_parts.push(format!("job=`{}`", jid));
                }
                if let Some(exit) = entry.exit_code {
                    meta_parts.push(format!("exitCode=`{}`", exit));
                }
                if let Some(ms) = entry.duration_ms {
                    meta_parts.push(format!("duration=`{}ms`", ms));
                }
                if !meta_parts.is_empty() {
                    out.push_str(&format!("  - Meta: {}\n", meta_parts.join(" | ")));
                }
                if let Some(ref cmd) = entry.command {
                    out.push_str(&format!("  - Command: `{}`\n", cmd));
                }
                if let Some(ref details) = entry.details {
                    out.push_str("  ```text\n");
                    for line in details.lines() {
                        out.push_str("  ");
                        out.push_str(line);
                        out.push('\n');
                    }
                    out.push_str("  ```\n");
                }
            }
            Ok(out)
        }
        ExportLogFormat::Text => {
            let mut out = String::new();
            out.push_str("=== StreamVault Diagnostic Log Export ===\n");
            out.push_str(&format!(
                "ExportedAt: {} | Version: {} ({}/{}) | Masked: {}\n",
                env.exported_at, env.app_version, env.os, env.arch, env.masked_identity
            ));
            out.push_str(&format!(
                "Tools: FFmpeg={} ({}) | yt-dlp={} ({}) | Streamlink={} ({})\n",
                env.ffmpeg_available,
                env.ffmpeg_version.as_deref().unwrap_or("-"),
                env.ytdlp_available,
                env.ytdlp_version.as_deref().unwrap_or("-"),
                env.streamlink_available,
                env.streamlink_version.as_deref().unwrap_or("-"),
            ));
            out.push_str(&format!(
                "DiskFree: {} / {} | SaveDirUsed: {} | Channels: {}/{} enabled, {} rec, {} issues\n",
                format_gb(env.disk_free_bytes),
                format_gb(env.disk_total_bytes),
                format_gb(env.save_dir_used_bytes),
                env.enabled_channels,
                env.total_channels,
                env.recording_channels,
                env.issue_channels,
            ));
            out.push_str(&format!(
                "IssueClusters(24h): {} | EntriesExported: {}\n",
                clusters.len(),
                entries.len()
            ));
            out.push_str("==========================================\n\n");

            for entry in entries {
                out.push_str(&format!(
                    "[{}] [{}] [{}:{}] {}",
                    entry.ts,
                    entry.level.upper_tag(),
                    entry.category.as_str(),
                    entry.stage,
                    entry.summary
                ));
                if let Some(ref ch) = entry.channel_name {
                    out.push_str(&format!(" | channel={}", ch));
                }
                if let Some(ref code) = entry.error_code {
                    out.push_str(&format!(" | code={}", code));
                }
                if let Some(exit) = entry.exit_code {
                    out.push_str(&format!(" | exit={}", exit));
                }
                if let Some(ms) = entry.duration_ms {
                    out.push_str(&format!(" | durationMs={}", ms));
                }
                if let Some(ref sid) = entry.session_id {
                    out.push_str(&format!(" | session={}", sid));
                }
                if let Some(ref jid) = entry.job_id {
                    out.push_str(&format!(" | job={}", jid));
                }
                out.push('\n');
                if let Some(ref cmd) = entry.command {
                    out.push_str(&format!("  CMD: {}\n", cmd));
                }
                if let Some(ref details) = entry.details {
                    for line in details.lines() {
                        out.push_str(&format!("  | {}\n", line));
                    }
                }
            }
            Ok(out)
        }
    }
}

pub fn export_logs_to_file_with_conn(
    conn: &Connection,
    request: &ExportActivityLogsRequest,
    env: ExportEnvironmentSnapshot,
) -> Result<ExportActivityLogsResult, String> {
    let mut query = match request.scope {
        ExportLogScope::All => ActivityLogQuery::default(),
        ExportLogScope::Filtered => request.filter.clone().unwrap_or_default(),
    };
    query.before_id = None;
    query.limit = Some(50_000);

    // Fetch up to 50k entries without truncating to UI page size
    let (where_sql, mut vals) = build_where_clause(&query, false);
    let sql = format!(
        "SELECT id, ts, level, category, stage, summary,
                channel_id, channel_name, platform, session_id, job_id,
                error_code, exit_code, duration_ms, command, details
         FROM activity_logs
         {}
         ORDER BY id DESC
         LIMIT ?",
        where_sql
    );
    vals.push(rusqlite::types::Value::Integer(MAX_LOG_ROWS));
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let raw_entries = stmt
        .query_map(rusqlite::params_from_iter(vals.iter()), row_to_entry)
        .map_err(|e| e.to_string())?
        .flatten()
        .collect::<Vec<_>>();

    let (_, _, _, _, _, raw_clusters) = compute_db_summary_from_conn(conn, 24)?;
    let (entries, clusters, final_env) =
        prepare_export_payload(raw_entries, raw_clusters, env, request.mask_identity);

    let content = render_export_content(request.format, &entries, &clusters, &final_env)?;
    let out_path = PathBuf::from(request.file_path.trim());
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Không tạo được thư mục xuất log: {}", e))?;
    }
    let tmp_path = out_path.with_extension("tmp_export");
    std::fs::write(&tmp_path, content.as_bytes())
        .map_err(|e| format!("Không ghi được file log tạm: {}", e))?;
    if out_path.exists() {
        let _ = std::fs::remove_file(&out_path);
    }
    std::fs::rename(&tmp_path, &out_path)
        .map_err(|e| format!("Không lưu được file log xuất: {}", e))?;

    let file_size_bytes = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(content.len() as u64);

    Ok(ExportActivityLogsResult {
        file_path: out_path.to_string_lossy().to_string(),
        exported_count: entries.len(),
        file_size_bytes,
    })
}

pub fn export_logs_to_file(
    request: &ExportActivityLogsRequest,
    env: ExportEnvironmentSnapshot,
) -> Result<ExportActivityLogsResult, String> {
    let Some(rt) = ACTIVITY_LOG.get() else {
        return Err("Hệ thống nhật ký chưa được khởi tạo.".to_string());
    };
    let conn = open_read_conn(&rt.db_path)?;
    export_logs_to_file_with_conn(&conn, request, env)
}

#[allow(clippy::too_many_arguments)]
pub fn build_env_snapshot(
    app_version: String,
    engine: &EngineStatus,
    save_dir: String,
    total_channels: usize,
    enabled_channels: usize,
    recording_channels: usize,
    issue_channels: usize,
    max_concurrent_recordings: u32,
    poll_interval_secs: u64,
    grace_period_secs: u64,
    force_ipv4: bool,
    use_system_proxy: bool,
    proxy_configured: bool,
) -> ExportEnvironmentSnapshot {
    ExportEnvironmentSnapshot {
        exported_at: Local::now().to_rfc3339(),
        app_version,
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        ffmpeg_available: engine.ffmpeg_available,
        ffmpeg_version: engine.ffmpeg_version.clone(),
        ytdlp_available: engine.ytdlp_available,
        ytdlp_version: engine.ytdlp_version.clone(),
        streamlink_available: engine.streamlink_available,
        streamlink_version: engine.streamlink_version.clone(),
        disk_free_bytes: engine.disk_free_bytes,
        disk_total_bytes: engine.disk_total_bytes,
        save_dir_used_bytes: engine.save_dir_used_bytes,
        save_dir,
        total_channels,
        enabled_channels,
        recording_channels,
        issue_channels,
        max_concurrent_recordings,
        poll_interval_secs,
        grace_period_secs,
        force_ipv4,
        use_system_proxy,
        proxy_configured,
        debug_mode: is_debug_enabled(),
        masked_identity: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_env(save_dir: &str) -> ExportEnvironmentSnapshot {
        ExportEnvironmentSnapshot {
            exported_at: "2026-12-18T18:00:00+07:00".to_string(),
            app_version: "0.1.13".to_string(),
            os: "windows".to_string(),
            arch: "x86_64".to_string(),
            ffmpeg_available: true,
            ffmpeg_version: Some("7.1".to_string()),
            ytdlp_available: true,
            ytdlp_version: Some("2026.12.01".to_string()),
            streamlink_available: false,
            streamlink_version: None,
            disk_free_bytes: 120 * 1024 * 1024 * 1024,
            disk_total_bytes: 500 * 1024 * 1024 * 1024,
            save_dir_used_bytes: 12 * 1024 * 1024 * 1024,
            save_dir: save_dir.to_string(),
            total_channels: 42,
            enabled_channels: 38,
            recording_channels: 2,
            issue_channels: 1,
            max_concurrent_recordings: 4,
            poll_interval_secs: 45,
            grace_period_secs: 20,
            force_ipv4: true,
            use_system_proxy: false,
            proxy_configured: true,
            debug_mode: false,
            masked_identity: false,
        }
    }

    #[test]
    fn redacts_proxy_cookies_and_query_tokens() {
        let raw = r#"ffmpeg --proxy http://alice:supersecret@127.0.0.1:8080 --cookies "C:\Users\ASUS\cookies.txt" -headers "Cookie: sessionid=xyz123" -i "https://edge.cdn.example/live.m3u8?token=abc999&hdnts=st=1~hmac=deadbeef&quality=best""#;
        let sanitized = redact_secrets(raw);
        assert!(!sanitized.contains("supersecret"));
        assert!(!sanitized.contains("alice:"));
        assert!(sanitized.contains("http://***:***@127.0.0.1:8080"));
        assert!(!sanitized.contains("cookies.txt"));
        assert!(sanitized.contains("--cookies [REDACTED]"));
        assert!(!sanitized.contains("xyz123"));
        assert!(sanitized.contains("Cookie: [REDACTED]"));
        assert!(!sanitized.contains("abc999"));
        assert!(!sanitized.contains("deadbeef"));
        assert!(sanitized.contains("quality=best"));

        let webhooks = "POST https://api.telegram.org/bot123456:ABCDEF_secretToken99/sendMessage https://discord.com/api/webhooks/987654321/superSecretDiscordTok";
        let redacted_wh = redact_secrets(webhooks);
        assert!(!redacted_wh.contains("ABCDEF_secretToken99"));
        assert!(!redacted_wh.contains("superSecretDiscordTok"));
        assert!(redacted_wh.contains("https://api.telegram.org/bot[REDACTED]/sendMessage"));
        assert!(redacted_wh.contains("https://discord.com/api/webhooks/987654321/[REDACTED]"));

        let sl = r#"streamlink --http-cookie "auth-token=secretTwitchTok" --twitch-api-header "Authorization=OAuth secretTwitchTok" --https://twitch.tv/test best"#;
        let redacted_sl = redact_secrets(sl);
        assert!(!redacted_sl.contains("secretTwitchTok"));
        assert!(redacted_sl.contains("--http-cookie [REDACTED]"));
        assert!(redacted_sl.contains("Authorization=[REDACTED]") || redacted_sl.contains("Authorization= [REDACTED]") || !redacted_sl.contains("OAuth secretTwitchTok"));
    }

    #[test]
    fn masks_channel_identities_and_user_paths_on_export() {
        let mut aliases = HashMap::new();
        let entry = ActivityLogEntry {
            id: 42,
            ts: "2026-12-18T11:00:00Z".to_string(),
            level: LogLevel::Error,
            category: LogCategory::Finalize,
            stage: "remux".to_string(),
            summary: "Đóng gói MP4 thất bại cho idol_xyz tại D:\\Recordings\\idol_xyz\\part1.mp4".to_string(),
            channel_id: Some("ch-123".to_string()),
            channel_name: Some("idol_xyz".to_string()),
            platform: Some("chaturbate".to_string()),
            session_id: Some("sess-9".to_string()),
            job_id: None,
            error_code: Some("FINALIZE_FAIL".to_string()),
            exit_code: Some(1),
            duration_ms: Some(1400),
            command: Some(r#"C:\Users\ASUS\AppData\Local\ffmpeg.exe -i D:\Recordings\.tmp_sessions\sess-9\playlist.m3u8"#.to_string()),
            details: Some("Opening https://chaturbate.com/idol_xyz/ failed".to_string()),
        };

        let masked = mask_entry_for_export(&entry, r"D:\Recordings", &mut aliases);
        assert_eq!(masked.channel_name.as_deref(), Some("Channel #1"));
        assert!(!masked.summary.contains("idol_xyz"));
        assert!(masked.summary.contains("<SAVE_DIR>"));
        assert!(!masked.command.as_deref().unwrap_or("").contains("ASUS"));
        assert!(masked.command.as_deref().unwrap_or("").contains("<USER_HOME>"));
        assert!(!masked.details.as_deref().unwrap_or("").contains("chaturbate.com/idol_xyz"));
    }

    #[test]
    fn persists_queries_traces_clusters_and_enforces_retention() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        init_schema_on_conn(&conn).expect("init schema");

        let old_ts = (Utc::now() - Duration::days(10)).to_rfc3339();
        let now_ts = Utc::now().to_rfc3339();

        let mut batch = vec![
            ActivityLogEntry {
                id: 0,
                ts: old_ts,
                level: LogLevel::Info,
                category: LogCategory::System,
                stage: "old".to_string(),
                summary: "Old entry to prune".to_string(),
                channel_id: None,
                channel_name: None,
                platform: None,
                session_id: None,
                job_id: None,
                error_code: None,
                exit_code: None,
                duration_ms: None,
                command: None,
                details: None,
            },
            ActivityLogEntry {
                id: 0,
                ts: now_ts.clone(),
                level: LogLevel::Info,
                category: LogCategory::Signal,
                stage: "live_detected".to_string(),
                summary: "Phát hiện live".to_string(),
                channel_id: Some("ch-1".to_string()),
                channel_name: Some("StreamerA".to_string()),
                platform: Some("twitch".to_string()),
                session_id: Some("sess-100".to_string()),
                job_id: None,
                error_code: None,
                exit_code: None,
                duration_ms: Some(320),
                command: None,
                details: None,
            },
            ActivityLogEntry {
                id: 0,
                ts: now_ts.clone(),
                level: LogLevel::Error,
                category: LogCategory::Finalize,
                stage: "remux_mp4".to_string(),
                summary: "FFmpeg moov atom error".to_string(),
                channel_id: Some("ch-1".to_string()),
                channel_name: Some("StreamerA".to_string()),
                platform: Some("twitch".to_string()),
                session_id: Some("sess-100".to_string()),
                job_id: None,
                error_code: Some("FINALIZE_FAIL".to_string()),
                exit_code: Some(1),
                duration_ms: Some(900),
                command: Some("ffmpeg -i playlist.m3u8 out.mp4".to_string()),
                details: Some("Invalid data found when processing input".to_string()),
            },
        ];

        insert_batch(&mut conn, &mut batch).expect("insert batch");
        prune_old_rows(&conn, Utc::now());

        let page = query_logs_from_conn(&conn, &ActivityLogQuery::default(), false).expect("query all");
        assert_eq!(page.total_matched, 2);
        assert_eq!(page.entries[0].category, LogCategory::Finalize);

        let trace = get_trace_from_conn(&conn, Some("sess-100"), None).expect("get trace");
        assert_eq!(trace.len(), 2);
        assert_eq!(trace[0].category, LogCategory::Signal);
        assert_eq!(trace[1].category, LogCategory::Finalize);

        let (total, err_24h, _warn_24h, latest_err_id, _cats, clusters) =
            compute_db_summary_from_conn(&conn, 24).expect("summary");
        assert_eq!(total, 2);
        assert_eq!(err_24h, 1);
        assert!(latest_err_id > 0);
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].error_code, "FINALIZE_FAIL");
        assert_eq!(clusters[0].affected_channels, vec!["StreamerA".to_string()]);
    }

    #[test]
    fn exports_markdown_json_and_text_reports() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        init_schema_on_conn(&conn).expect("init schema");
        let mut batch = vec![ActivityLogEntry {
            id: 0,
            ts: Utc::now().to_rfc3339(),
            level: LogLevel::Error,
            category: LogCategory::Editor,
            stage: "export_ffmpeg".to_string(),
            summary: "NVENC unavailable".to_string(),
            channel_id: None,
            channel_name: None,
            platform: None,
            session_id: None,
            job_id: Some("job-77".to_string()),
            error_code: Some("EDITOR_EXPORT_FAIL".to_string()),
            exit_code: Some(1),
            duration_ms: Some(450),
            command: Some("ffmpeg -c:v h264_nvenc".to_string()),
            details: Some("Cannot load nvcuda.dll".to_string()),
        }];
        insert_batch(&mut conn, &mut batch).expect("insert");

        let tmp_dir = std::env::temp_dir().join(format!("sv_log_export_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).expect("mkdir");

        for (fmt, ext, needle) in [
            (ExportLogFormat::Markdown, "md", "# StreamVault — Báo cáo chẩn đoán hệ thống"),
            (ExportLogFormat::Json, "json", "\"exportedCount\": 1"),
            (ExportLogFormat::Text, "txt", "=== StreamVault Diagnostic Log Export ==="),
        ] {
            let out_file = tmp_dir.join(format!("report.{}", ext));
            let res = export_logs_to_file_with_conn(
                &conn,
                &ExportActivityLogsRequest {
                    file_path: out_file.to_string_lossy().to_string(),
                    format: fmt,
                    scope: ExportLogScope::All,
                    filter: None,
                    mask_identity: true,
                },
                sample_env(r"D:\Recordings"),
            )
            .expect("export");
            assert_eq!(res.exported_count, 1);
            let content = std::fs::read_to_string(&out_file).expect("read exported");
            assert!(content.contains(needle));
            assert!(content.contains("EDITOR_EXPORT_FAIL"));
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
