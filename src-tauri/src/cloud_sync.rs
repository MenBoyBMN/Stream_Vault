use crate::models::{
    CloudFolderLayout, CloudSyncMode, CloudSyncSettings, CloudSyncTrigger, CloudUploadJob,
    CloudUploadJobStatus, Platform, RcloneAuthStatus, RecordingEntry,
};
use crate::monitor::AppCore;
use crate::security::RwLockExt;
use chrono::Utc;
use futures_util::StreamExt;
use regex::Regex;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{Mutex, Semaphore};
use uuid::Uuid;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

const MAX_FINISHED_JOBS: usize = 60;
const COPY_CHUNK_BYTES: usize = 4 * 1024 * 1024;
const RCLONE_WIN_ZIP_URL: &str = "https://downloads.rclone.org/rclone-current-windows-amd64.zip";

fn sanitize_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        if matches!(
            ch,
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
        ) || ch.is_control()
        {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim_matches(|c: char| c == ' ' || c == '.').to_string();
    if trimmed.is_empty() || trimmed == ".." {
        "Unknown".to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

pub fn build_cloud_relative_dir(
    layout: CloudFolderLayout,
    platform: Platform,
    channel_name: &str,
) -> String {
    match layout {
        CloudFolderLayout::Flat => String::new(),
        CloudFolderLayout::ChannelOnly => sanitize_segment(channel_name),
        CloudFolderLayout::PlatformChannel => format!(
            "{}/{}",
            sanitize_segment(platform.as_str()),
            sanitize_segment(channel_name)
        ),
    }
}

pub fn build_rclone_destination(settings: &CloudSyncSettings, rec: &RecordingEntry) -> String {
    let remote = sanitize_remote_name(&settings.remote_name);
    let base = settings
        .remote_base_folder
        .trim()
        .trim_matches('/')
        .replace('\\', "/");
    let rel = build_cloud_relative_dir(settings.folder_layout, rec.platform, &rec.channel_name);
    let mut parts: Vec<&str> = Vec::new();
    if !base.is_empty() {
        for p in base.split('/') {
            let s = p.trim();
            if !s.is_empty() && s != "." && s != ".." {
                parts.push(s);
            }
        }
    }
    let base_clean = parts.join("/");
    let dir = match (base_clean.is_empty(), rel.is_empty()) {
        (true, true) => String::new(),
        (false, true) => base_clean,
        (true, false) => rel,
        (false, false) => format!("{}/{}", base_clean, rel),
    };
    let raw_name = sanitize_segment(&rec.file_name);
    let file_name = if settings.folder_layout == CloudFolderLayout::Flat {
        let slug = sanitize_segment(&rec.channel_name);
        let prefix = format!("{}_{}_", sanitize_segment(rec.platform.as_str()), slug);
        if raw_name.to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase()) {
            raw_name
        } else {
            format!("{}{}", prefix, raw_name)
        }
    } else {
        raw_name
    };
    if dir.is_empty() {
        format!("{}:{}", remote, file_name)
    } else {
        format!("{}:{}/{}", remote, dir, file_name)
    }
}

pub fn build_local_drive_destination(
    base_dir: &Path,
    layout: CloudFolderLayout,
    rec: &RecordingEntry,
) -> PathBuf {
    let rel = build_cloud_relative_dir(layout, rec.platform, &rec.channel_name);
    let mut dst = base_dir.to_path_buf();
    if !rel.is_empty() {
        for seg in rel.split('/') {
            if !seg.is_empty() && seg != "." && seg != ".." {
                dst.push(seg);
            }
        }
    }
    let raw_name = sanitize_segment(&rec.file_name);
    let file_name = if layout == CloudFolderLayout::Flat {
        let slug = sanitize_segment(&rec.channel_name);
        let prefix = format!("{}_{}_", sanitize_segment(rec.platform.as_str()), slug);
        if raw_name.to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase()) {
            raw_name
        } else {
            format!("{}{}", prefix, raw_name)
        }
    } else {
        raw_name
    };
    dst.push(file_name);
    dst
}

pub fn sanitize_remote_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .trim_end_matches(':')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if cleaned.is_empty() {
        "gdrive".to_string()
    } else {
        cleaned
    }
}

pub fn should_auto_upload(settings: &CloudSyncSettings, rec: &RecordingEntry) -> bool {
    if settings.mode == CloudSyncMode::Disabled {
        return false;
    }
    if rec.cloud_synced_at.is_some() {
        return false;
    }
    if settings.mode == CloudSyncMode::LocalDriveFolder
        && settings
            .local_drive_dir
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
    {
        return false;
    }
    match settings.trigger {
        CloudSyncTrigger::EditedOnly => rec.is_edited,
        CloudSyncTrigger::Both => !rec.is_external,
        CloudSyncTrigger::RawOnly => !rec.is_edited && !rec.is_external,
        CloudSyncTrigger::ManualOnly => false,
    }
}

pub fn rclone_config_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("rclone.conf")
}

pub fn resolve_rclone_path(app_data_dir: &Path) -> Option<PathBuf> {
    let local_bin = if cfg!(windows) {
        app_data_dir.join("tools").join("rclone.exe")
    } else {
        app_data_dir.join("tools").join("rclone")
    };
    if local_bin.is_file() {
        if let Ok(m) = std::fs::metadata(&local_bin) {
            if m.len() > 0 {
                return Some(local_bin);
            }
        }
    }
    let bin_name = if cfg!(windows) {
        "rclone.exe"
    } else {
        "rclone"
    };
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(bin_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn hidden_cmd(program: &Path) -> Command {
    let cmd = Command::new(program);
    #[cfg(windows)]
    {
        let mut cmd = cmd;
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(windows))]
    {
        cmd
    }
}

pub async fn check_rclone_auth_status(
    app_data_dir: &Path,
    remote_name: &str,
) -> RcloneAuthStatus {
    let remote = sanitize_remote_name(remote_name);
    let cfg = rclone_config_path(app_data_dir);
    let Some(bin) = resolve_rclone_path(app_data_dir) else {
        return RcloneAuthStatus {
            rclone_available: false,
            rclone_path: None,
            rclone_version: None,
            gdrive_connected: false,
            remote_name: remote,
            config_path: cfg.to_string_lossy().to_string(),
        };
    };

    let version = hidden_cmd(&bin)
        .arg("version")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await
        .ok()
        .and_then(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .map(|l| l.trim().to_string())
        });

    let gdrive_connected = if cfg.is_file() {
        hidden_cmd(&bin)
            .args(["--config", &cfg.to_string_lossy(), "listremotes"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .await
            .ok()
            .map(|out| {
                let target = format!("{}:", remote);
                String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .any(|l| l.trim().eq_ignore_ascii_case(&target))
            })
            .unwrap_or(false)
    } else {
        false
    };

    RcloneAuthStatus {
        rclone_available: true,
        rclone_path: Some(bin.to_string_lossy().to_string()),
        rclone_version: version,
        gdrive_connected,
        remote_name: remote,
        config_path: cfg.to_string_lossy().to_string(),
    }
}

pub async fn download_or_update_rclone(
    app_data_dir: &Path,
    proxy_url: Option<&str>,
) -> Result<String, String> {
    static RCLONE_DL_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _dl_guard = RCLONE_DL_LOCK.get_or_init(|| Mutex::new(())).lock().await;
    let tools_dir = app_data_dir.join("tools");
    tokio::fs::create_dir_all(&tools_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục tools: {}", e))?;

    let tmp_zip = tools_dir.join("rclone_download.tmp.zip");
    let extract_dir = tools_dir.join(format!("_rclone_extract_{}", Uuid::new_v4()));
    let _ = tokio::fs::remove_file(&tmp_zip).await;
    let _ = tokio::fs::remove_dir_all(&extract_dir).await;

    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .user_agent("StreamVault/1.0");
    if let Some(p_str) = proxy_url.filter(|s| !s.trim().is_empty()) {
        let p = reqwest::Proxy::all(p_str).map_err(|e| format!("Lỗi Proxy: {}", e))?;
        builder = builder.proxy(p);
    }
    let client = builder
        .build()
        .map_err(|e| format!("Không khởi tạo được HTTP client: {}", e))?;

    let resp = client
        .get(RCLONE_WIN_ZIP_URL)
        .send()
        .await
        .map_err(|e| format!("Không tải được rclone: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Máy chủ tải rclone trả lỗi HTTP {}", resp.status()));
    }

    let mut file = tokio::fs::File::create(&tmp_zip)
        .await
        .map_err(|e| format!("Không tạo file zip tạm rclone: {}", e))?;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Lỗi tải dữ liệu rclone: {}", e))?;
        file.write_all(&bytes)
            .await
            .map_err(|e| format!("Lỗi ghi file zip rclone: {}", e))?;
    }
    file.flush()
        .await
        .map_err(|e| format!("Lỗi flush file zip rclone: {}", e))?;
    drop(file);

    tokio::fs::create_dir_all(&extract_dir)
        .await
        .map_err(|e| format!("Không tạo thư mục giải nén rclone: {}", e))?;

    #[cfg(windows)]
    {
        let mut cmd = Command::new("powershell");
        cmd.creation_flags(CREATE_NO_WINDOW).args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                tmp_zip.to_string_lossy().replace('\'', "''"),
                extract_dir.to_string_lossy().replace('\'', "''")
            ),
        ]);
        let out = tokio::time::timeout(Duration::from_secs(120), cmd.output())
            .await
            .map_err(|_| "Giải nén rclone quá thời gian chờ.".to_string())?
            .map_err(|e| format!("Lỗi chạy PowerShell giải nén rclone: {}", e))?;
        let _ = tokio::fs::remove_file(&tmp_zip).await;
        if !out.status.success() {
            let _ = tokio::fs::remove_dir_all(&extract_dir).await;
            return Err("Giải nén gói rclone thất bại.".to_string());
        }
    }

    let mut found_exe: Option<PathBuf> = None;
    let mut stack = vec![extract_dir.clone()];
    while let Some(dir) = stack.pop() {
        if let Ok(mut rd) = tokio::fs::read_dir(&dir).await {
            while let Ok(Some(entry)) = rd.next_entry().await {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.eq_ignore_ascii_case("rclone.exe"))
                    .unwrap_or(false)
                {
                    found_exe = Some(p);
                    break;
                }
            }
        }
        if found_exe.is_some() {
            break;
        }
    }

    let Some(src_exe) = found_exe else {
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        return Err("Không tìm thấy rclone.exe sau khi giải nén.".to_string());
    };

    let dst_exe = tools_dir.join("rclone.exe");
    let _ = tokio::fs::remove_file(&dst_exe).await;
    if tokio::fs::rename(&src_exe, &dst_exe).await.is_err() {
        tokio::fs::copy(&src_exe, &dst_exe)
            .await
            .map_err(|e| format!("Không cài được rclone.exe: {}", e))?;
    }
    let _ = tokio::fs::remove_dir_all(&extract_dir).await;

    let status = check_rclone_auth_status(app_data_dir, "gdrive").await;
    let ver = status.rclone_version.unwrap_or_else(|| "OK".to_string());
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Info,
        crate::activity_log::LogCategory::System,
        "rclone_install",
        format!("Đã tải/cập nhật rclone: {}", ver),
    ));
    Ok(ver)
}

pub async fn connect_google_drive_rclone(
    app_data_dir: &Path,
    remote_name: &str,
) -> Result<RcloneAuthStatus, String> {
    let remote = sanitize_remote_name(remote_name);
    let Some(bin) = resolve_rclone_path(app_data_dir) else {
        return Err("Chưa cài đặt rclone. Vui lòng bấm 'Tải rclone' trước.".to_string());
    };
    let cfg = rclone_config_path(app_data_dir);
    let cfg_str = cfg.to_string_lossy().to_string();

    // `rclone config create <name> drive` automatically opens the browser for official Google OAuth
    let mut cmd = hidden_cmd(&bin);
    cmd.args(["--config", &cfg_str, "config", "create", &remote, "drive"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let out = tokio::time::timeout(Duration::from_secs(180), cmd.output())
        .await
        .map_err(|_| {
            "Quá thời gian chờ đăng nhập Google Drive trên trình duyệt (180s).".to_string()
        })?
        .map_err(|e| format!("Không khởi chạy được rclone OAuth: {}", e))?;

    if !out.status.success() {
        return Err(
            "Đăng nhập Google Drive qua rclone thất bại hoặc đã bị hủy trên trình duyệt."
                .to_string(),
        );
    }

    let status = check_rclone_auth_status(app_data_dir, &remote).await;
    if !status.gdrive_connected {
        return Err("Không tìm thấy remote Google Drive sau khi xác thực.".to_string());
    }
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Info,
        crate::activity_log::LogCategory::Library,
        "cloud_auth",
        format!("Đã kết nối Google Drive thành công (remote: {})", remote),
    ));
    Ok(status)
}

pub async fn disconnect_google_drive_rclone(
    app_data_dir: &Path,
    remote_name: &str,
) -> Result<RcloneAuthStatus, String> {
    let remote = sanitize_remote_name(remote_name);
    let cfg = rclone_config_path(app_data_dir);
    if let Some(bin) = resolve_rclone_path(app_data_dir) {
        if cfg.is_file() {
            let _ = hidden_cmd(&bin)
                .args([
                    "--config",
                    &cfg.to_string_lossy(),
                    "config",
                    "delete",
                    &remote,
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
        }
    }
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Info,
        crate::activity_log::LogCategory::Library,
        "cloud_auth",
        format!("Đã ngắt kết nối Google Drive (remote: {})", remote),
    ));
    Ok(check_rclone_auth_status(app_data_dir, &remote).await)
}

pub fn parse_rclone_stats_line(line: &str) -> Option<(f32, u64)> {
    // Guard against matching random percentages inside URLs/filenames/error lines.
    let has_stats_marker = line.contains("Transferred:")
        || line.contains("/s")
        || line.contains("ETA ")
        || line.contains(" B /")
        || line.contains("KiB /")
        || line.contains("MiB /")
        || line.contains("GiB /")
        || line.contains("KB /")
        || line.contains("MB /")
        || line.contains("GB /");
    if !has_stats_marker {
        return None;
    }
    static RE_PCT: OnceLock<Regex> = OnceLock::new();
    static RE_SPEED: OnceLock<Regex> = OnceLock::new();
    let re_pct = RE_PCT.get_or_init(|| Regex::new(r"(\d+(?:\.\d+)?)%").expect("valid pct regex"));
    let re_speed = RE_SPEED.get_or_init(|| {
        Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*(B|KiB|MiB|GiB|KB|MB|GB)/s").expect("valid speed regex")
    });

    let pct = re_pct
        .captures(line)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<f32>().ok())?;
    let speed_bps = re_speed
        .captures(line)
        .and_then(|c| {
            let val = c.get(1)?.as_str().parse::<f64>().ok()?;
            let unit = c.get(2)?.as_str().to_ascii_lowercase();
            let mult = match unit.as_str() {
                "b" => 1.0,
                "kib" => 1024.0,
                "mib" => 1024.0 * 1024.0,
                "gib" => 1024.0 * 1024.0 * 1024.0,
                "kb" => 1000.0,
                "mb" => 1000.0 * 1000.0,
                "gb" => 1000.0 * 1000.0 * 1000.0,
                _ => 1.0,
            };
            Some((val * mult) as u64)
        })
        .unwrap_or(0);
    Some((pct.clamp(0.0, 100.0), speed_bps))
}

fn status_db_str(status: CloudUploadJobStatus) -> &'static str {
    match status {
        CloudUploadJobStatus::Queued => "queued",
        CloudUploadJobStatus::Uploading => "uploading",
        CloudUploadJobStatus::Verifying => "verifying",
        CloudUploadJobStatus::Done => "done",
        CloudUploadJobStatus::Failed => "failed",
        CloudUploadJobStatus::Cancelled => "cancelled",
    }
}

pub fn apply_proxy_env_to_cmd(cmd: &mut Command, proxy_url: Option<&str>) {
    if let Some(p) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.env("HTTP_PROXY", p)
            .env("HTTPS_PROXY", p)
            .env("ALL_PROXY", p)
            .env("http_proxy", p)
            .env("https_proxy", p)
            .env("all_proxy", p);
    }
}

fn friendly_rclone_error(raw: &str, exit_code: i32) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("invalid_grant")
        || lower.contains("token expired")
        || lower.contains("oauth")
            && (lower.contains("expired") || lower.contains("revoked") || lower.contains("refresh"))
    {
        return "Phiên đăng nhập Google Drive đã hết hạn hoặc bị thu hồi (invalid_grant). Vui lòng vào Cài đặt → Đồng bộ Cloud để kết nối lại.".to_string();
    }
    if lower.contains("storagequotaexceeded") || lower.contains("quota exceeded") {
        return "Google Drive đã hết dung lượng lưu trữ (storageQuotaExceeded).".to_string();
    }
    if lower.contains("userratelimitexceeded") || lower.contains("rate limit") || lower.contains("429") {
        return "Google Drive đang giới hạn tốc độ tải lên (429 / rate limit). Hãy thử lại sau ít phút.".to_string();
    }
    if lower.contains("403") && lower.contains("forbidden") {
        return "Google Drive từ chối truy cập (403 Forbidden). Kiểm tra quyền thư mục hoặc đăng nhập lại.".to_string();
    }
    if raw.trim().is_empty() {
        format!("rclone thoát với mã lỗi {}", exit_code)
    } else {
        crate::activity_log::redact_secrets(raw.trim())
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
struct RcloneStatJson {
    #[serde(rename = "Size", default)]
    size: Option<i64>,
    #[serde(rename = "Hashes", default)]
    hashes: Option<HashMap<String, String>>,
}

async fn verify_rclone_remote_integrity(
    bin: &Path,
    cfg: &Path,
    src_path: &Path,
    remote_dst: &str,
    expected_bytes: u64,
    verify_hash: bool,
    proxy_url: Option<&str>,
) -> Result<(), String> {
    let mut stat_cmd = hidden_cmd(bin);
    apply_proxy_env_to_cmd(&mut stat_cmd, proxy_url);
    stat_cmd
        .args([
            "--config",
            &cfg.to_string_lossy(),
            "lsjson",
            "--stat",
            "--hash",
            remote_dst,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let verify_out = tokio::time::timeout(Duration::from_secs(60), stat_cmd.output())
        .await
        .map_err(|_| "Quá thời gian xác minh file trên Google Drive.".to_string())?
        .map_err(|e| format!("Lỗi xác minh file trên Drive: {}", e))?;
    if !verify_out.status.success() {
        return Err("Không xác minh được sự tồn tại của file trên Google Drive.".to_string());
    }
    let stat: RcloneStatJson = serde_json::from_slice(&verify_out.stdout)
        .map_err(|e| format!("Phản hồi xác minh Google Drive không hợp lệ: {}", e))?;
    let remote_size = stat
        .size
        .ok_or_else(|| "Google Drive không trả về kích thước file để đối chiếu.".to_string())?;
    if remote_size < 0 || (expected_bytes > 0 && remote_size as u64 != expected_bytes) {
        return Err(format!(
            "Kích thước file trên Google Drive không khớp (remote={} != local={}). Đã giữ nguyên file local.",
            remote_size, expected_bytes
        ));
    }

    if verify_hash {
        let hashes = stat.hashes.unwrap_or_default();
        let (algo, expected_remote_hash) = if let Some(md5) = hashes
            .get("md5")
            .or_else(|| hashes.get("MD5"))
            .filter(|s| !s.trim().is_empty())
        {
            ("md5", md5.trim().to_ascii_lowercase())
        } else if let Some(sha1) = hashes
            .get("sha1")
            .or_else(|| hashes.get("SHA1"))
            .filter(|s| !s.trim().is_empty())
        {
            ("sha1", sha1.trim().to_ascii_lowercase())
        } else {
            return Err("Google Drive không trả về mã băm (MD5/SHA1) để xác minh trước khi xóa file gốc.".to_string());
        };

        let mut hash_cmd = hidden_cmd(bin);
        hash_cmd
            .args([
                "hashsum",
                algo,
                &src_path.to_string_lossy(),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let hash_out = tokio::time::timeout(Duration::from_secs(300), hash_cmd.output())
            .await
            .map_err(|_| "Quá thời gian tính mã băm file local để đối chiếu Drive.".to_string())?
            .map_err(|e| format!("Lỗi chạy rclone hashsum: {}", e))?;
        if !hash_out.status.success() {
            return Err("Không tính được mã băm file local; đã giữ nguyên file gốc.".to_string());
        }
        let local_hash = String::from_utf8_lossy(&hash_out.stdout)
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if local_hash.is_empty() || local_hash != expected_remote_hash {
            return Err(format!(
                "Mã băm {} không khớp giữa local và Google Drive (đã giữ nguyên file gốc để bảo vệ dữ liệu).",
                algo.to_ascii_uppercase()
            ));
        }
    }
    Ok(())
}

pub struct CloudUploadQueue {
    jobs: Mutex<Vec<CloudUploadJob>>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    semaphore: Arc<Semaphore>,
}

impl CloudUploadQueue {
    pub fn new() -> Self {
        Self {
            jobs: Mutex::new(Vec::new()),
            cancels: Mutex::new(HashMap::new()),
            semaphore: Arc::new(Semaphore::new(2)),
        }
    }

    pub async fn list(&self) -> Vec<CloudUploadJob> {
        self.jobs.lock().await.clone()
    }

    pub async fn has_active_work(&self) -> bool {
        let jobs = self.jobs.lock().await;
        jobs.iter().any(|j| {
            matches!(
                j.status,
                CloudUploadJobStatus::Queued
                    | CloudUploadJobStatus::Uploading
                    | CloudUploadJobStatus::Verifying
            )
        })
    }

    pub async fn active_upload_path_keys(&self) -> HashSet<String> {
        let jobs = self.jobs.lock().await;
        jobs.iter()
            .filter(|j| {
                matches!(
                    j.status,
                    CloudUploadJobStatus::Queued
                        | CloudUploadJobStatus::Uploading
                        | CloudUploadJobStatus::Verifying
                )
            })
            .map(|j| crate::library_sync::normalize_path_key(Path::new(&j.file_path)))
            .filter(|k| !k.is_empty())
            .collect()
    }

    pub async fn remove_job(&self, job_id: &str, db: Option<&crate::db::Database>) {
        {
            let mut jobs = self.jobs.lock().await;
            jobs.retain(|j| j.job_id != job_id);
        }
        if let Some(d) = db {
            let _ = d.delete_cloud_upload_job(job_id);
        }
    }

    pub async fn cancel(&self, job_id: &str, app: Option<&AppHandle>, db: Option<&crate::db::Database>) -> Vec<CloudUploadJob> {
        if let Some(flag) = self.cancels.lock().await.get(job_id) {
            flag.store(true, Ordering::SeqCst);
        }
        let snap = {
            let mut jobs = self.jobs.lock().await;
            if let Some(j) = jobs.iter_mut().find(|j| j.job_id == job_id) {
                if matches!(
                    j.status,
                    CloudUploadJobStatus::Queued
                        | CloudUploadJobStatus::Uploading
                        | CloudUploadJobStatus::Verifying
                ) {
                    j.status = CloudUploadJobStatus::Cancelled;
                    j.finished_at = Some(Utc::now().to_rfc3339());
                    if let Some(d) = db {
                        let _ = d.upsert_cloud_upload_job(
                            &j.job_id,
                            &j.recording_id,
                            &j.file_path,
                            &j.destination_label,
                            status_db_str(j.status),
                            0,
                            j.error.as_deref(),
                            &j.created_at,
                        );
                    }
                }
            }
            jobs.clone()
        };
        if let Some(a) = app {
            let _ = a.emit("cloud-upload-queue-updated", &snap);
        }
        snap
    }

    pub async fn cancel_all_and_wait(&self, timeout_ms: u64) {
        {
            let cancels = self.cancels.lock().await;
            for flag in cancels.values() {
                flag.store(true, Ordering::SeqCst);
            }
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        while Instant::now() < deadline {
            if self.cancels.lock().await.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    pub async fn clear_finished(&self, app: Option<&AppHandle>, db: Option<&crate::db::Database>) -> Vec<CloudUploadJob> {
        let snap = {
            let mut jobs = self.jobs.lock().await;
            jobs.retain(|j| {
                matches!(
                    j.status,
                    CloudUploadJobStatus::Queued
                        | CloudUploadJobStatus::Uploading
                        | CloudUploadJobStatus::Verifying
                )
            });
            jobs.clone()
        };
        if let Some(d) = db {
            let _ = d.clear_finished_cloud_upload_jobs();
        }
        if let Some(a) = app {
            let _ = a.emit("cloud-upload-queue-updated", &snap);
        }
        snap
    }

    pub async fn restore_pending_jobs(self: &Arc<Self>, core: Arc<AppCore>, app: AppHandle) {
        let pending = core.db.list_pending_cloud_upload_jobs().unwrap_or_default();
        if pending.is_empty() {
            return;
        }
        let mode = core.settings.read_unpoisoned().cloud_sync.mode;
        if mode == CloudSyncMode::Disabled {
            return;
        }
        let mut restored = 0usize;
        for (old_job_id, rec_id, _fp, _dst, _retries) in pending {
            let _ = core.db.delete_cloud_upload_job(&old_job_id);
            if let Ok(Some(rec)) = core.db.get_recording(&rec_id) {
                if rec.cloud_synced_at.is_none() && Path::new(&rec.file_path).is_file() {
                    if self.enqueue(Arc::clone(&core), app.clone(), rec, true).await.is_ok() {
                        restored += 1;
                    }
                }
            }
        }
        if restored > 0 {
            crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Info,
                crate::activity_log::LogCategory::Library,
                "cloud_upload_restore",
                format!("Đã khôi phục {} tác vụ tải lên Google Drive từ phiên trước.", restored),
            ));
        }
    }

    async fn emit_snapshot(&self, app: &AppHandle) {
        let snap = self.jobs.lock().await.clone();
        let _ = app.emit("cloud-upload-queue-updated", &snap);
    }

    async fn mutate_job<F: FnOnce(&mut CloudUploadJob)>(
        &self,
        job_id: &str,
        app: &AppHandle,
        f: F,
    ) {
        {
            let mut jobs = self.jobs.lock().await;
            if let Some(j) = jobs.iter_mut().find(|j| j.job_id == job_id) {
                f(j);
            }
            if jobs.len() > MAX_FINISHED_JOBS {
                let mut kept = Vec::with_capacity(jobs.len());
                let mut finished_seen = 0usize;
                for job in jobs.iter().rev() {
                    let is_active = matches!(
                        job.status,
                        CloudUploadJobStatus::Queued
                            | CloudUploadJobStatus::Uploading
                            | CloudUploadJobStatus::Verifying
                    );
                    if is_active || finished_seen < MAX_FINISHED_JOBS {
                        if !is_active {
                            finished_seen += 1;
                        }
                        kept.push(job.clone());
                    }
                }
                kept.reverse();
                *jobs = kept;
            }
        }
        self.emit_snapshot(app).await;
    }

    pub async fn enqueue(
        self: &Arc<Self>,
        core: Arc<AppCore>,
        app: AppHandle,
        rec: RecordingEntry,
        force_manual: bool,
    ) -> Result<CloudUploadJob, String> {
        let settings = core.settings.read_unpoisoned().cloud_sync.clone();
        if settings.mode == CloudSyncMode::Disabled {
            return Err(
                "Chưa bật Đồng bộ Cloud. Hãy vào Cài đặt → Đồng bộ Cloud để cấu hình Google Drive."
                    .to_string(),
            );
        }
        if !force_manual && !should_auto_upload(&settings, &rec) {
            return Err("Video không khớp điều kiện tự động đẩy lên Drive.".to_string());
        }

        let src_path = PathBuf::from(&rec.file_path);
        if !src_path.is_file() {
            return Err("Không tìm thấy file video nguồn trên ổ đĩa.".to_string());
        }

        let file_size_bytes = tokio::fs::metadata(&src_path)
            .await
            .map(|m| m.len())
            .unwrap_or(rec.file_size_bytes);

        let destination_label = match settings.mode {
            CloudSyncMode::RcloneDrive => build_rclone_destination(&settings, &rec),
            CloudSyncMode::LocalDriveFolder => {
                let base = settings
                    .local_drive_dir
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "Chưa chọn thư mục Google Drive Desktop.".to_string())?;
                build_local_drive_destination(Path::new(base), settings.folder_layout, &rec)
                    .to_string_lossy()
                    .to_string()
            }
            CloudSyncMode::Disabled => unreachable!(),
        };

        let job_id = Uuid::new_v4().to_string();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let job = CloudUploadJob {
            job_id: job_id.clone(),
            recording_id: rec.id.clone(),
            file_path: rec.file_path.clone(),
            file_name: rec.file_name.clone(),
            channel_name: rec.channel_name.clone(),
            platform: rec.platform,
            destination_label: destination_label.clone(),
            file_size_bytes,
            uploaded_bytes: 0,
            percent: 0.0,
            speed_bps: 0,
            status: CloudUploadJobStatus::Queued,
            error: None,
            created_at: Utc::now().to_rfc3339(),
            finished_at: None,
            deleted_local: false,
        };

        {
            let mut jobs = self.jobs.lock().await;
            let already_active = jobs.iter().any(|j| {
                j.recording_id == rec.id
                    && matches!(
                        j.status,
                        CloudUploadJobStatus::Queued
                            | CloudUploadJobStatus::Uploading
                            | CloudUploadJobStatus::Verifying
                    )
            });
            if already_active {
                return Err("Video này đang có trong hàng đợi tải lên Drive.".to_string());
            }
            jobs.insert(0, job.clone());
        }
        self.cancels
            .lock()
            .await
            .insert(job_id.clone(), Arc::clone(&cancel_flag));
        let _ = core.db.upsert_cloud_upload_job(
            &job.job_id,
            &job.recording_id,
            &job.file_path,
            &job.destination_label,
            status_db_str(job.status),
            0,
            None,
            &job.created_at,
        );
        self.emit_snapshot(&app).await;

        let effective_proxy = {
            let app_settings = core.settings.read_unpoisoned();
            crate::tools::resolve_effective_proxy(&app_settings, Platform::Generic)
        };

        let job_created_at = job.created_at.clone();
        let queue = Arc::clone(self);
        tokio::spawn(async move {
            let max_conc = settings.max_concurrent_uploads.clamp(1, 2) as usize;
            let _permits = if max_conc == 1 {
                // Acquire 2 permits when user prefers 1 concurrent upload
                queue.semaphore.acquire_many(2).await.ok()
            } else {
                queue.semaphore.acquire_many(1).await.ok()
            };

            if cancel_flag.load(Ordering::SeqCst) {
                queue.cancels.lock().await.remove(&job_id);
                let _ = core.db.upsert_cloud_upload_job(
                    &job_id,
                    &rec.id,
                    &rec.file_path,
                    &destination_label,
                    "cancelled",
                    0,
                    None,
                    &job_created_at,
                );
                return;
            }

            let _ = core.db.upsert_cloud_upload_job(
                &job_id,
                &rec.id,
                &rec.file_path,
                &destination_label,
                "uploading",
                0,
                None,
                &job_created_at,
            );
            queue
                .mutate_job(&job_id, &app, |j| {
                    j.status = CloudUploadJobStatus::Uploading;
                })
                .await;

            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Info,
                    crate::activity_log::LogCategory::Library,
                    "cloud_upload_start",
                    format!(
                        "Bắt đầu đẩy video lên Drive: {} → {}",
                        rec.file_name, destination_label
                    ),
                )
                .channel(
                    rec.channel_id.clone(),
                    rec.channel_name.clone(),
                    rec.platform.as_str(),
                )
                .job(job_id.clone()),
            );

            let res = match settings.mode {
                CloudSyncMode::RcloneDrive => {
                    execute_rclone_upload(
                        &queue,
                        &app,
                        &job_id,
                        &core.app_data_dir,
                        &settings,
                        &src_path,
                        &destination_label,
                        file_size_bytes,
                        effective_proxy.as_deref(),
                        &cancel_flag,
                    )
                    .await
                }
                CloudSyncMode::LocalDriveFolder => {
                    execute_local_drive_copy(
                        &queue,
                        &app,
                        &job_id,
                        &src_path,
                        Path::new(&destination_label),
                        file_size_bytes,
                        &cancel_flag,
                    )
                    .await
                }
                CloudSyncMode::Disabled => Err("Đã tắt đồng bộ Cloud.".to_string()),
            };

            queue.cancels.lock().await.remove(&job_id);

            match res {
                Ok(()) if !cancel_flag.load(Ordering::SeqCst) => {
                    let synced_at = Utc::now().to_rfc3339();
                    let _ = core
                        .db
                        .mark_recording_cloud_synced(&rec.id, &synced_at, &destination_label);
                    let _ = core.db.upsert_cloud_upload_job(
                        &job_id,
                        &rec.id,
                        &rec.file_path,
                        &destination_label,
                        "done",
                        0,
                        None,
                        &job_created_at,
                    );

                    let mut deleted_local = false;
                    if settings.delete_local_after_upload {
                        if settings.mode == CloudSyncMode::LocalDriveFolder {
                            crate::activity_log::record(
                                crate::activity_log::ActivityLogInput::new(
                                    crate::activity_log::LogLevel::Info,
                                    crate::activity_log::LogCategory::Library,
                                    "cloud_sync_skip_delete_local",
                                    format!(
                                        "Giữ nguyên file local cho '{}': Google Drive Desktop đồng bộ bất đồng bộ nên không tự xóa nguồn.",
                                        rec.file_name
                                    ),
                                )
                                .job(job_id.clone()),
                            );
                        } else if can_safely_delete_local(&core, &rec).await
                            && !cancel_flag.load(Ordering::SeqCst)
                        {
                            if tokio::fs::remove_file(&src_path).await.is_ok() {
                                let thumb = crate::preview_server::recording_thumbnail_path(
                                    &core.app_data_dir,
                                    &rec.id,
                                );
                                let _ = tokio::fs::remove_file(&thumb).await;
                                let _ = crate::editor::remove_proxy_for_source(
                                    &core.settings.read_unpoisoned().save_dir,
                                    &src_path,
                                );
                                let _ = core.db.delete_recording(&rec.id);
                                deleted_local = true;
                                crate::activity_log::record(
                                    crate::activity_log::ActivityLogInput::new(
                                        crate::activity_log::LogLevel::Info,
                                        crate::activity_log::LogCategory::Library,
                                        "cloud_sync_delete_local",
                                        format!(
                                            "Đã xóa file local sau khi xác minh kích thước & mã băm lên Drive: {}",
                                            rec.file_name
                                        ),
                                    )
                                    .job(job_id.clone()),
                                );
                            }
                        }
                    }

                    queue
                        .mutate_job(&job_id, &app, |j| {
                            j.status = CloudUploadJobStatus::Done;
                            j.percent = 100.0;
                            j.uploaded_bytes = file_size_bytes;
                            j.speed_bps = 0;
                            j.finished_at = Some(synced_at);
                            j.deleted_local = deleted_local;
                        })
                        .await;
                    core.emit_recordings(&app);

                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Info,
                            crate::activity_log::LogCategory::Library,
                            "cloud_upload_done",
                            format!("Đã đẩy lên Drive hoàn tất: {}", rec.file_name),
                        )
                        .channel(
                            rec.channel_id.clone(),
                            rec.channel_name.clone(),
                            rec.platform.as_str(),
                        )
                        .job(job_id.clone()),
                    );
                }
                Ok(()) => {
                    let _ = core.db.upsert_cloud_upload_job(
                        &job_id,
                        &rec.id,
                        &rec.file_path,
                        &destination_label,
                        "cancelled",
                        0,
                        None,
                        &job_created_at,
                    );
                    queue
                        .mutate_job(&job_id, &app, |j| {
                            j.status = CloudUploadJobStatus::Cancelled;
                            j.error = None;
                            j.speed_bps = 0;
                            j.finished_at = Some(Utc::now().to_rfc3339());
                        })
                        .await;
                }
                Err(err_msg) => {
                    let is_cancelled = cancel_flag.load(Ordering::SeqCst);
                    let _ = core.db.upsert_cloud_upload_job(
                        &job_id,
                        &rec.id,
                        &rec.file_path,
                        &destination_label,
                        if is_cancelled { "cancelled" } else { "failed" },
                        0,
                        if is_cancelled { None } else { Some(err_msg.as_str()) },
                        &job_created_at,
                    );
                    queue
                        .mutate_job(&job_id, &app, |j| {
                            j.status = if is_cancelled {
                                CloudUploadJobStatus::Cancelled
                            } else {
                                CloudUploadJobStatus::Failed
                            };
                            j.error = if is_cancelled {
                                None
                            } else {
                                Some(err_msg.clone())
                            };
                            j.speed_bps = 0;
                            j.finished_at = Some(Utc::now().to_rfc3339());
                        })
                        .await;
                    if !is_cancelled {
                        crate::activity_log::record(
                            crate::activity_log::ActivityLogInput::new(
                                crate::activity_log::LogLevel::Error,
                                crate::activity_log::LogCategory::Library,
                                "cloud_upload_fail",
                                format!("Đẩy lên Drive thất bại ({}): {}", rec.file_name, err_msg),
                            )
                            .channel(
                                rec.channel_id.clone(),
                                rec.channel_name.clone(),
                                rec.platform.as_str(),
                            )
                            .job(job_id.clone())
                            .error_code("CLOUD_UPLOAD_FAIL")
                            .details(err_msg),
                        );
                    }
                }
            }
        });

        Ok(job)
    }
}

pub async fn can_safely_delete_local(core: &AppCore, rec: &RecordingEntry) -> bool {
    if rec.is_pinned {
        return false;
    }
    let key = crate::library_sync::normalize_path_key(Path::new(&rec.file_path));
    if key.is_empty() {
        return false;
    }
    if core.active_write_paths.read_unpoisoned().contains(&key) {
        return false;
    }
    if core
        .editor_export_queue
        .active_source_path_keys()
        .await
        .contains(&key)
    {
        return false;
    }
    true
}

#[allow(clippy::too_many_arguments)]
async fn execute_rclone_upload(
    queue: &Arc<CloudUploadQueue>,
    app: &AppHandle,
    job_id: &str,
    app_data_dir: &Path,
    settings: &CloudSyncSettings,
    src_path: &Path,
    remote_dst: &str,
    total_bytes: u64,
    proxy_url: Option<&str>,
    cancel_flag: &AtomicBool,
) -> Result<(), String> {
    let Some(bin) = resolve_rclone_path(app_data_dir) else {
        return Err("Chưa cài đặt rclone. Hãy vào Cài đặt → Đồng bộ Cloud.".to_string());
    };
    let cfg = rclone_config_path(app_data_dir);
    if !cfg.is_file() {
        return Err("Chưa kết nối tài khoản Google Drive qua rclone.".to_string());
    }

    let mut args = vec![
        "--config".to_string(),
        cfg.to_string_lossy().to_string(),
        "copyto".to_string(),
        src_path.to_string_lossy().to_string(),
        remote_dst.to_string(),
        "--drive-chunk-size".to_string(),
        "64M".to_string(),
        "--low-level-retries".to_string(),
        "10".to_string(),
        "--retries".to_string(),
        "6".to_string(),
        "--retries-sleep".to_string(),
        "15s".to_string(),
        "--drive-pacer-min-sleep".to_string(),
        "100ms".to_string(),
        "--contimeout".to_string(),
        "30s".to_string(),
        "--timeout".to_string(),
        "5m".to_string(),
        "--stats".to_string(),
        "1s".to_string(),
        "--stats-one-line".to_string(),
        "-v".to_string(),
    ];
    if settings.bandwidth_limit_mbps > 0 {
        args.push("--bwlimit".to_string());
        args.push(format!("{}M", settings.bandwidth_limit_mbps));
    }

    let mut cmd = hidden_cmd(&bin);
    apply_proxy_env_to_cmd(&mut cmd, proxy_url);
    let mut child = cmd
        .args(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Không chạy được rclone: {}", e))?;
    crate::tools::assign_child_to_app_job(&child);

    let stderr = child.stderr.take();
    let last_emit = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(2)));
    let stderr_tail: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::with_capacity(32)));

    let reader_task = if let Some(se) = stderr {
        let q = Arc::clone(queue);
        let a = app.clone();
        let jid = job_id.to_string();
        let le = Arc::clone(&last_emit);
        let tail = Arc::clone(&stderr_tail);
        Some(tokio::spawn(async move {
            let mut lines = BufReader::new(se).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some((pct, speed_bps)) = parse_rclone_stats_line(&line) {
                    let mut guard = le.lock().await;
                    if guard.elapsed() >= Duration::from_millis(500) {
                        *guard = Instant::now();
                        drop(guard);
                        let uploaded = ((pct as f64 / 100.0) * total_bytes as f64) as u64;
                        q.mutate_job(&jid, &a, |j| {
                            j.percent = pct;
                            j.uploaded_bytes = uploaded;
                            j.speed_bps = speed_bps;
                        })
                        .await;
                    }
                } else {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        let mut t = tail.lock().await;
                        if t.len() >= 30 {
                            if let Some(pos) = t.iter().position(|l| !l.contains("ERROR") && !l.contains("CRITICAL")) {
                                t.remove(pos);
                            } else {
                                t.pop_front();
                            }
                        }
                        t.push_back(trimmed.to_string());
                    }
                }
            }
        }))
    } else {
        None
    };

    let status = loop {
        if cancel_flag.load(Ordering::SeqCst) {
            crate::tools::kill_process_tree(&mut child).await;
            return Err("Đã hủy tải lên.".to_string());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => tokio::time::sleep(Duration::from_millis(250)).await,
            Err(e) => return Err(format!("Lỗi theo dõi tiến trình rclone: {}", e)),
        }
    };

    if let Some(rt) = reader_task {
        let _ = rt.await;
    }

    if !status.success() {
        let msg = stderr_tail
            .lock()
            .await
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        return Err(friendly_rclone_error(&msg, status.code().unwrap_or(-1)));
    }

    if cancel_flag.load(Ordering::SeqCst) {
        return Err("Đã hủy tải lên.".to_string());
    }

    // Verify remote size (and MD5/SHA1 hash before deleting local source)
    queue
        .mutate_job(job_id, app, |j| {
            j.status = CloudUploadJobStatus::Verifying;
            j.percent = 99.0;
        })
        .await;
    verify_rclone_remote_integrity(
        &bin,
        &cfg,
        src_path,
        remote_dst,
        total_bytes,
        settings.delete_local_after_upload,
        proxy_url,
    )
    .await?;
    if cancel_flag.load(Ordering::SeqCst) {
        return Err("Đã hủy tải lên.".to_string());
    }
    Ok(())
}

async fn execute_local_drive_copy(
    queue: &Arc<CloudUploadQueue>,
    app: &AppHandle,
    job_id: &str,
    src_path: &Path,
    dst_path: &Path,
    total_bytes: u64,
    cancel_flag: &AtomicBool,
) -> Result<(), String> {
    if crate::library_sync::normalize_path_key(src_path)
        == crate::library_sync::normalize_path_key(dst_path)
    {
        return Err(
            "Thư mục đích Google Drive Desktop trùng với file nguồn — đã dừng sao chép để tránh mất dữ liệu."
                .to_string(),
        );
    }
    if let Some(parent) = dst_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Không tạo được thư mục đích trên Drive Desktop: {}", e))?;
    }

    let tmp_dst = PathBuf::from(format!("{}.svtmp", dst_path.display()));
    let _ = tokio::fs::remove_file(&tmp_dst).await;

    let mut reader = tokio::fs::File::open(src_path)
        .await
        .map_err(|e| format!("Không mở được file nguồn: {}", e))?;
    let mut writer = tokio::fs::File::create(&tmp_dst)
        .await
        .map_err(|e| format!("Không tạo được file đích tạm: {}", e))?;

    let mut buf = vec![0u8; COPY_CHUNK_BYTES];
    let mut copied: u64 = 0;
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    loop {
        if cancel_flag.load(Ordering::SeqCst) {
            drop(writer);
            let _ = tokio::fs::remove_file(&tmp_dst).await;
            return Err("Đã hủy sao chép.".to_string());
        }
        let n = reader
            .read(&mut buf)
            .await
            .map_err(|e| format!("Lỗi đọc file nguồn: {}", e))?;
        if n == 0 {
            break;
        }
        writer
            .write_all(&buf[..n])
            .await
            .map_err(|e| format!("Lỗi ghi sang thư mục Drive: {}", e))?;
        copied += n as u64;

        if last_emit.elapsed() >= Duration::from_millis(350) {
            last_emit = Instant::now();
            let pct = if total_bytes > 0 {
                ((copied as f64 / total_bytes as f64) * 100.0).clamp(0.0, 99.0) as f32
            } else {
                50.0
            };
            let elapsed = started.elapsed().as_secs_f64().max(0.1);
            let speed = (copied as f64 / elapsed) as u64;
            queue
                .mutate_job(job_id, app, |j| {
                    j.uploaded_bytes = copied;
                    j.percent = pct;
                    j.speed_bps = speed;
                })
                .await;
        }
    }

    writer
        .flush()
        .await
        .map_err(|e| format!("Lỗi flush file đích: {}", e))?;
    writer
        .sync_all()
        .await
        .map_err(|e| format!("Lỗi sync dữ liệu sang thư mục Drive: {}", e))?;
    drop(writer);

    queue
        .mutate_job(job_id, app, |j| {
            j.status = CloudUploadJobStatus::Verifying;
            j.percent = 99.0;
        })
        .await;

    let tmp_len = tokio::fs::metadata(&tmp_dst)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    if total_bytes > 0 && tmp_len != total_bytes {
        let _ = tokio::fs::remove_file(&tmp_dst).await;
        return Err(format!(
            "Kích thước file sau khi copy không khớp ({} != {}).",
            tmp_len, total_bytes
        ));
    }

    let _ = tokio::fs::remove_file(dst_path).await;
    tokio::fs::rename(&tmp_dst, dst_path)
        .await
        .map_err(|e| format!("Không đổi tên được file đích trên Drive: {}", e))?;
    Ok(())
}

pub fn maybe_trigger_post_recording_pipeline(
    core: Arc<AppCore>,
    app: AppHandle,
    mut rec: RecordingEntry,
) {
    let settings = core.settings.read_unpoisoned().cloud_sync.clone();
    let hook_tpl = settings
        .post_process_command
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let wants_upload = should_auto_upload(&settings, &rec);

    if hook_tpl.is_none() && !wants_upload {
        return;
    }

    // Chain post-process hook -> re-stat -> auto-upload sequentially so rclone never uploads
    // a file while a post-process script is actively rewriting it.
    tokio::spawn(async move {
        if let Some(tpl) = hook_tpl {
            let p = PathBuf::from(&rec.file_path);
            let _guard = crate::library_sync::ActiveWriteGuard::new(
                Arc::clone(&core.active_write_paths),
                &[&p],
            );
            run_post_process_hook(&tpl, &rec).await;
            if let Ok(meta) = tokio::fs::metadata(&p).await {
                rec.file_size_bytes = meta.len();
            }
        }

        if wants_upload {
            let queue = Arc::clone(&core.cloud_upload_queue);
            if let Err(err) = queue.enqueue(Arc::clone(&core), app.clone(), rec.clone(), false).await {
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::Library,
                        "cloud_auto_upload_skipped",
                        format!("Không tự đẩy được '{}' lên Google Drive: {}", rec.file_name, err),
                    )
                    .channel(
                        rec.channel_id.clone(),
                        rec.channel_name.clone(),
                        rec.platform.as_str(),
                    )
                    .error_code("CLOUD_AUTO_UPLOAD_SKIP"),
                );
            }
        }
    });
}

/// Quote-aware argv splitter that never invokes a shell (`cmd /C` or `sh -c`), preventing
/// OS command injection from untrusted livestream titles or channel names.
pub(crate) fn split_hook_command_argv(raw: &str) -> Result<(String, Vec<String>), String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = raw.trim().chars().peekable();
    let mut has_token = false;

    while let Some(ch) = chars.next() {
        match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                has_token = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                has_token = true;
            }
            '\\' if in_double => {
                if let Some(&next) = chars.peek() {
                    if next == '"' || next == '\\' {
                        cur.push(chars.next().unwrap());
                    } else {
                        cur.push('\\');
                    }
                } else {
                    cur.push('\\');
                }
                has_token = true;
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if has_token {
                    tokens.push(std::mem::take(&mut cur));
                    has_token = false;
                }
            }
            c => {
                cur.push(c);
                has_token = true;
            }
        }
    }
    if in_single || in_double {
        return Err("Lệnh hậu kỳ có dấu ngoặc kép chưa đóng.".to_string());
    }
    if has_token {
        tokens.push(cur);
    }
    if tokens.is_empty() {
        return Err("Lệnh hậu kỳ trống.".to_string());
    }
    let program = tokens.remove(0);
    Ok((program, tokens))
}

async fn run_post_process_hook(template: &str, rec: &RecordingEntry) {
    let (program, raw_args) = match split_hook_command_argv(template) {
        Ok(pair) => pair,
        Err(err) => {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::Library,
                    "post_process_hook",
                    format!("Cấu hình script hậu kỳ không hợp lệ: {}", err),
                ),
            );
            return;
        }
    };
    let lower_prog = program.to_ascii_lowercase();
    let base_prog = Path::new(&lower_prog)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&lower_prog);
    if matches!(base_prog, "cmd" | "cmd.exe" | "powershell" | "powershell.exe" | "pwsh" | "sh" | "bash") {
        // Warn when a shell executable is invoked directly (we still pass untrusted fields strictly via env/argv).
        crate::logger::warn(&format!("Post-process hook invokes shell binary directly: {}", program));
    }

    let file_path = Path::new(&rec.file_path);
    let file_dir = file_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let safe_channel = sanitize_segment(&rec.channel_name);
    let safe_title = sanitize_segment(rec.stream_title.as_deref().unwrap_or(&rec.file_name));

    // Substitute placeholders directly into individual argv entries (no shell parsing).
    let args: Vec<String> = raw_args
        .into_iter()
        .map(|arg| {
            arg.replace("{file}", &rec.file_path)
                .replace("{dir}", &file_dir)
                .replace("{filename}", &rec.file_name)
                .replace("{channel}", &safe_channel)
                .replace("{platform}", rec.platform.as_str())
                .replace("{title}", &safe_title)
        })
        .collect();

    let mut cmd = Command::new(&program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.args(&args)
        .env("STREAMVAULT_FILE", &rec.file_path)
        .env("STREAMVAULT_DIR", &file_dir)
        .env("STREAMVAULT_FILENAME", &rec.file_name)
        .env("STREAMVAULT_CHANNEL", &rec.channel_name)
        .env("STREAMVAULT_PLATFORM", rec.platform.as_str())
        .env(
            "STREAMVAULT_TITLE",
            rec.stream_title.as_deref().unwrap_or(&rec.file_name),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Warn,
                crate::activity_log::LogCategory::Library,
                "post_process_hook",
                format!("Không khởi chạy được script hậu kỳ: {}", e),
            ));
            return;
        }
    };
    crate::tools::assign_child_to_app_job(&child);

    match tokio::time::timeout(Duration::from_secs(120), child.wait_with_output()).await {
        Ok(Ok(out)) if out.status.success() => {
            crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Info,
                crate::activity_log::LogCategory::Library,
                "post_process_hook",
                format!("Đã chạy script hậu kỳ thành công cho {}", rec.file_name),
            ));
        }
        Ok(Ok(out)) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::Library,
                    "post_process_hook",
                    format!(
                        "Script hậu kỳ lỗi (exit {}) cho {}",
                        out.status.code().unwrap_or(-1),
                        rec.file_name
                    ),
                )
                .details(err),
            );
        }
        Ok(Err(e)) => {
            crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Warn,
                crate::activity_log::LogCategory::Library,
                "post_process_hook",
                format!("Lỗi chờ script hậu kỳ: {}", e),
            ));
        }
        Err(_) => {
            crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Warn,
                crate::activity_log::LogCategory::Library,
                "post_process_hook",
                format!("Script hậu kỳ quá thời gian chờ (120s): {}", rec.file_name),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rec(is_edited: bool, is_external: bool, is_pinned: bool) -> RecordingEntry {
        RecordingEntry {
            id: "r1".into(),
            channel_id: "c1".into(),
            channel_name: "My:Channel/Test".into(),
            platform: Platform::Twitch,
            streamer_slug: "mychannel".into(),
            file_path: "C:\\Videos\\test.mp4".into(),
            file_name: "video_p1.mp4".into(),
            part_number: 1,
            duration_secs: 60,
            file_size_bytes: 1024,
            resolution: Some("1080p".into()),
            started_at: "2026-12-28T00:00:00Z".into(),
            ended_at: "2026-12-28T00:01:00Z".into(),
            is_edited,
            is_external,
            is_pinned,
            stream_title: None,
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        }
    }

    #[test]
    fn builds_safe_cloud_paths_for_all_layouts() {
        let rec = sample_rec(true, false, false);
        assert_eq!(
            build_cloud_relative_dir(CloudFolderLayout::Flat, rec.platform, &rec.channel_name),
            ""
        );
        assert_eq!(
            build_cloud_relative_dir(
                CloudFolderLayout::ChannelOnly,
                rec.platform,
                &rec.channel_name
            ),
            "My_Channel_Test"
        );
        let settings = CloudSyncSettings {
            mode: CloudSyncMode::RcloneDrive,
            remote_name: "gdrive:".into(),
            remote_base_folder: "/StreamVault/".into(),
            folder_layout: CloudFolderLayout::PlatformChannel,
            ..Default::default()
        };
        assert_eq!(
            build_rclone_destination(&settings, &rec),
            "gdrive:StreamVault/twitch/My_Channel_Test/video_p1.mp4"
        );
    }

    #[test]
    fn trigger_rules_and_dedup_work_as_expected() {
        let edited = sample_rec(true, false, false);
        let raw = sample_rec(false, false, false);
        let ext = sample_rec(false, true, false);
        let mut synced = sample_rec(true, false, false);
        synced.cloud_synced_at = Some("2026-12-28T01:00:00Z".into());

        let mut s = CloudSyncSettings {
            mode: CloudSyncMode::RcloneDrive,
            trigger: CloudSyncTrigger::EditedOnly,
            ..Default::default()
        };
        assert!(should_auto_upload(&s, &edited));
        assert!(!should_auto_upload(&s, &raw));
        assert!(!should_auto_upload(&s, &synced));

        s.trigger = CloudSyncTrigger::Both;
        assert!(should_auto_upload(&s, &edited));
        assert!(should_auto_upload(&s, &raw));
        assert!(!should_auto_upload(&s, &ext));

        s.trigger = CloudSyncTrigger::RawOnly;
        assert!(!should_auto_upload(&s, &edited));
        assert!(should_auto_upload(&s, &raw));

        s.trigger = CloudSyncTrigger::ManualOnly;
        assert!(!should_auto_upload(&s, &edited));
    }

    #[test]
    fn parses_rclone_stats_lines() {
        assert_eq!(
            parse_rclone_stats_line("1.234 GiB / 2.468 GiB, 50%, 12.5 MiB/s, ETA 1m40s"),
            Some((50.0, (12.5 * 1024.0 * 1024.0) as u64))
        );
        assert_eq!(
            parse_rclone_stats_line("Transferred: 100%, 5.0 MB/s"),
            Some((100.0, 5_000_000))
        );
        assert_eq!(parse_rclone_stats_line("no stats here"), None);
    }

    #[test]
    fn builds_local_drive_destination_safely() {
        let rec = sample_rec(true, false, false);
        let base = Path::new(r"G:\My Drive\StreamVault");
        let dst = build_local_drive_destination(base, CloudFolderLayout::PlatformChannel, &rec);
        assert_eq!(
            dst,
            base.join("twitch").join("My_Channel_Test").join("video_p1.mp4")
        );
    }

    #[test]
    fn flat_layout_prefixes_channel_and_safe_argv_prevents_injection() {
        let rec = sample_rec(true, false, false);
        let settings = CloudSyncSettings {
            mode: CloudSyncMode::RcloneDrive,
            remote_name: "gdrive".into(),
            remote_base_folder: "StreamVault".into(),
            folder_layout: CloudFolderLayout::Flat,
            ..Default::default()
        };
        assert_eq!(
            build_rclone_destination(&settings, &rec),
            "gdrive:StreamVault/twitch_My_Channel_Test_video_p1.mp4"
        );
        assert_eq!(
            parse_rclone_stats_line("ERROR: file%20name.mp4 failed"),
            None
        );
        let (prog, args) =
            split_hook_command_argv(r#""C:\Tools\my script.exe" --title {title} --file {file}"#)
                .unwrap();
        assert_eq!(prog, r"C:\Tools\my script.exe");
        assert_eq!(args, vec!["--title", "{title}", "--file", "{file}"]);
        assert!(split_hook_command_argv("\"unclosed arg").is_err());
    }
}
