use crate::models::{
    AppSettings, EngineStatus, NetworkDiagnosticReport, Platform, SiteDiagnosticResult,
    SiteDiagnosticStatus,
};
use chrono::Utc;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::time::Instant;
use sysinfo::Disks;
use tokio::io::AsyncWriteExt;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x08000000;

pub fn apply_no_window_std(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

pub fn apply_no_window_tokio(cmd: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

#[cfg(windows)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ExplorerOpenAction {
    SelectFile(String),
    OpenDirectory(String),
}

#[cfg(windows)]
pub(crate) fn normalize_windows_explorer_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_unc = if let Some(rest) = trimmed.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = trimmed.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        trimmed.to_string()
    };
    let normalized = without_unc.replace('/', "\\").replace('"', "");
    if normalized == r"\\" {
        return normalized;
    }
    let trimmed_end = normalized.trim_end_matches('\\');
    if trimmed_end.len() == 2 && trimmed_end.as_bytes()[1] == b':' {
        format!(r"{}\", trimmed_end)
    } else {
        trimmed_end.to_string()
    }
}

#[cfg(windows)]
pub(crate) fn resolve_explorer_open_action(raw_path: &str) -> Result<ExplorerOpenAction, String> {
    let clean = normalize_windows_explorer_path(raw_path);
    if clean.is_empty() {
        return Err("Đường dẫn tệp không hợp lệ.".to_string());
    }

    let path = Path::new(&clean);
    if path.is_file() {
        return Ok(ExplorerOpenAction::SelectFile(clean));
    }
    if path.is_dir() {
        return Ok(ExplorerOpenAction::OpenDirectory(clean));
    }
    if path.exists() {
        return Ok(ExplorerOpenAction::SelectFile(clean));
    }

    for ancestor in path.ancestors().skip(1) {
        if ancestor.is_dir() {
            let dir_str = normalize_windows_explorer_path(&ancestor.to_string_lossy());
            if !dir_str.is_empty() {
                return Ok(ExplorerOpenAction::OpenDirectory(dir_str));
            }
        }
    }

    Err(format!("Không tìm thấy tệp hoặc thư mục: {}", clean))
}

/// Opens `raw_path` in the OS file manager, selecting the file when it exists
/// or opening its nearest existing ancestor directory.
pub fn open_in_file_explorer(raw_path: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        let action = resolve_explorer_open_action(raw_path)?;
        let action_path = match &action {
            ExplorerOpenAction::SelectFile(p) | ExplorerOpenAction::OpenDirectory(p) => p.as_str(),
        };
        if action_path.starts_with('/')
            || action_path.starts_with('-')
            || action_path.starts_with(r"\\")
        {
            return Err("Không cho phép mở đường dẫn mạng UNC hoặc tham số không hợp lệ.".to_string());
        }
        let mut cmd = std::process::Command::new("explorer.exe");
        match action {
            ExplorerOpenAction::SelectFile(file_path) => {
                // Keep `/select,` unquoted and quote only the path; passing `/select,<path>`
                // to `Command::arg` quotes the whole token when `<path>` contains spaces,
                // causing explorer.exe to ignore `/select,` and fall back to Documents.
                cmd.raw_arg(format!("/select,\"{}\"", file_path));
            }
            ExplorerOpenAction::OpenDirectory(dir_path) => {
                cmd.arg(dir_path);
            }
        }
        apply_no_window_std(&mut cmd);
        cmd.spawn()
            .map_err(|e| format!("Không mở được Explorer: {}", e))?;
    }

    #[cfg(not(windows))]
    {
        let _ = raw_path;
    }

    Ok(())
}

fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn resolve_ffmpeg_path(settings: &AppSettings, app_data_dir: &Path) -> Option<PathBuf> {
    if let Some(ref ov) = settings.ffmpeg_path_override {
        let trimmed = ov.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let local_bin = app_data_dir.join("tools").join("ffmpeg.exe");
    if local_bin.is_file() {
        return Some(local_bin);
    }
    find_in_path(&["ffmpeg.exe", "ffmpeg"])
}

pub fn resolve_ytdlp_path(settings: &AppSettings, app_data_dir: &Path) -> Option<PathBuf> {
    if let Some(ref ov) = settings.ytdlp_path_override {
        let trimmed = ov.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let local_bin = app_data_dir.join("tools").join("yt-dlp.exe");
    if local_bin.is_file() {
        return Some(local_bin);
    }
    find_in_path(&["yt-dlp.exe", "yt-dlp"])
}

pub fn resolve_streamlink_path(settings: &AppSettings, app_data_dir: &Path) -> Option<PathBuf> {
    if let Some(ref ov) = settings.streamlink_path_override {
        let trimmed = ov.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let local_bin = app_data_dir.join("tools").join("streamlink.exe");
    if local_bin.is_file() {
        return Some(local_bin);
    }
    find_in_path(&["streamlink.exe", "streamlink"])
}

pub fn resolve_ffprobe_path_from_ffmpeg(ffmpeg_path: &Path) -> Option<PathBuf> {
    if let Some(parent) = ffmpeg_path.parent() {
        for name in ["ffprobe.exe", "ffprobe"] {
            let candidate = parent.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    find_in_path(&["ffprobe.exe", "ffprobe"])
}

fn normalize_proxy_entry(raw: &str, default_scheme: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("{}://{}", default_scheme, trimmed)
    };
    reqwest::Url::parse(&with_scheme).ok()?;
    Some(with_scheme)
}

pub fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains('=') || trimmed.contains(';') {
        let mut https_val: Option<String> = None;
        let mut http_val: Option<String> = None;
        let mut socks_val: Option<String> = None;
        for part in trimmed.split(';') {
            let entry = part.trim();
            if entry.is_empty() {
                continue;
            }
            if let Some((proto, addr)) = entry.split_once('=') {
                match proto.trim().to_ascii_lowercase().as_str() {
                    "https" => https_val = normalize_proxy_entry(addr, "http"),
                    "http" => http_val = normalize_proxy_entry(addr, "http"),
                    "socks" | "socks5" => socks_val = normalize_proxy_entry(addr, "socks5h"),
                    _ => {}
                }
            } else if http_val.is_none() {
                http_val = normalize_proxy_entry(entry, "http");
            }
        }
        return https_val.or(http_val).or(socks_val);
    }
    normalize_proxy_entry(trimmed, "http")
}

pub fn detect_system_proxy() -> Option<String> {
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Ok(val) = std::env::var(key) {
            if let Some(norm) = normalize_proxy_entry(&val, "http") {
                return Some(norm);
            }
        }
    }

    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(inet) =
            hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        {
            let enabled: u32 = inet.get_value("ProxyEnable").unwrap_or(0);
            if enabled == 1 {
                if let Ok(server) = inet.get_value::<String, _>("ProxyServer") {
                    if let Some(parsed) = parse_windows_proxy_server(&server) {
                        return Some(parsed);
                    }
                }
            }
        }
    }

    None
}

pub fn resolve_effective_proxy(settings: &AppSettings, platform: Platform) -> Option<String> {
    if let Some(p_proxy) = settings
        .platforms
        .get(&platform)
        .and_then(|c| c.proxy_url.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(p_proxy.to_string());
    }
    if platform.is_adult() {
        if let Some(a_proxy) = settings
            .adult_proxy_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(a_proxy.to_string());
        }
    }
    if let Some(g_proxy) = settings
        .global_proxy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(g_proxy.to_string());
    }
    if settings.use_system_proxy {
        return detect_system_proxy();
    }
    None
}

async fn get_binary_first_line(bin: &Path, arg: &str) -> Option<String> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.arg(arg).kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);
    let output = tokio::time::timeout(std::time::Duration::from_secs(5), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().next().map(|s| s.trim().to_string())
}

pub fn query_disk_space(save_dir: &str) -> (u64, u64) {
    let disks = Disks::new_with_refreshed_list();
    let target = PathBuf::from(save_dir);
    let target_norm = target.to_string_lossy().to_lowercase();

    let mut best_match_len = 0usize;
    let mut best_free = 0u64;
    let mut best_total = 0u64;

    for disk in disks.list() {
        let mount = disk.mount_point().to_string_lossy().to_lowercase();
        if target_norm.starts_with(&mount) && mount.len() >= best_match_len {
            best_match_len = mount.len();
            best_free = disk.available_space();
            best_total = disk.total_space();
        }
    }

    if best_match_len == 0 {
        if let Some(first) = disks.list().first() {
            return (first.available_space(), first.total_space());
        }
    }

    (best_free, best_total)
}

pub async fn query_disk_space_async(save_dir: &str) -> (u64, u64) {
    let owned = save_dir.to_string();
    tokio::task::spawn_blocking(move || query_disk_space(&owned))
        .await
        .unwrap_or((0, 0))
}

pub fn is_completed_video_file(path: &Path) -> bool {
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower_name = file_name.to_ascii_lowercase();
    if lower_name.starts_with('.')
        || lower_name.contains(".tmp.")
        || lower_name.ends_with(".tmp")
        || lower_name.ends_with(".part")
        || lower_name.ends_with(".partial")
    {
        return false;
    }
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4" | "mkv" | "ts" | "flv" | "mov" | "webm" | "m4v" | "avi"
    )
}

/// Sums the byte size of completed video files under `save_dir`, skipping hidden/temp dirs (`.tmp_sessions`, `.tmp_editor`, etc.).
pub fn query_save_dir_video_bytes(save_dir: &str) -> u64 {
    let trimmed = save_dir.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let root = PathBuf::from(trimmed);
    if !root.is_dir() {
        return 0;
    }

    let mut total: u64 = 0;
    let mut stack = vec![root];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                stack.push(path);
            } else if ft.is_file() && is_completed_video_file(&path) {
                if let Ok(meta) = entry.metadata() {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }

    total
}

pub async fn query_save_dir_video_bytes_async(save_dir: &str) -> u64 {
    let owned = save_dir.to_string();
    tokio::task::spawn_blocking(move || query_save_dir_video_bytes(&owned))
        .await
        .unwrap_or(0)
}

pub fn format_bytes_gb(bytes: u64) -> String {
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 100.0 {
        format!("{:.0} GB", gb)
    } else {
        format!("{:.2} GB", gb)
    }
}

pub async fn check_engine_status(settings: &AppSettings, app_data_dir: &Path) -> EngineStatus {
    let ffmpeg_path = resolve_ffmpeg_path(settings, app_data_dir);
    let ytdlp_path = resolve_ytdlp_path(settings, app_data_dir);
    let streamlink_path = resolve_streamlink_path(settings, app_data_dir);

    let ffmpeg_version = match &ffmpeg_path {
        Some(p) => get_binary_first_line(p, "-version").await,
        None => None,
    };

    let ytdlp_version = match &ytdlp_path {
        Some(p) => get_binary_first_line(p, "--version").await,
        None => None,
    };

    let streamlink_version = match &streamlink_path {
        Some(p) => get_binary_first_line(p, "--version").await,
        None => None,
    };

    let ffprobe_available = ffmpeg_path
        .as_ref()
        .and_then(|p| resolve_ffprobe_path_from_ffmpeg(p))
        .is_some();

    let save_dir_owned = settings.save_dir.clone();
    let (disk_free_bytes, disk_total_bytes) = query_disk_space_async(&save_dir_owned).await;
    let save_dir_used_bytes = query_save_dir_video_bytes_async(&save_dir_owned).await;

    EngineStatus {
        ffmpeg_available: ffmpeg_path.is_some() && ffmpeg_version.is_some(),
        ffmpeg_path: ffmpeg_path.map(|p| p.to_string_lossy().to_string()),
        ffmpeg_version,
        ffprobe_available,
        ytdlp_available: ytdlp_path.is_some() && ytdlp_version.is_some(),
        ytdlp_path: ytdlp_path.map(|p| p.to_string_lossy().to_string()),
        ytdlp_version,
        streamlink_available: streamlink_path.is_some() && streamlink_version.is_some(),
        streamlink_path: streamlink_path.map(|p| p.to_string_lossy().to_string()),
        streamlink_version,
        disk_free_bytes,
        disk_total_bytes,
        save_dir_used_bytes,
    }
}

fn parse_sha256_for_filename(sums_text: &str, filename: &str) -> Option<String> {
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let name = name_raw.trim_start_matches('*');
        if name.eq_ignore_ascii_case(filename)
            && hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn build_tool_http_client(proxy_url: Option<&str>, timeout_secs: u64) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .user_agent("StreamVault/0.1")
        .timeout(std::time::Duration::from_secs(timeout_secs));
    if let Some(p) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        let proxy = reqwest::Proxy::all(p)
            .map_err(|e| format!("Cấu hình Proxy không hợp lệ: {}", e))?;
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|e| format!("Lỗi khởi tạo HTTP client: {}", e))
}

pub async fn download_or_update_ytdlp(
    app_data_dir: &Path,
    proxy_url: Option<&str>,
) -> Result<String, String> {
    let tools_dir = app_data_dir.join("tools");
    tokio::fs::create_dir_all(&tools_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục tools: {}", e))?;

    let target_exe = tools_dir.join("yt-dlp.exe");
    let tmp_exe = tools_dir.join("yt-dlp.exe.tmp");
    let bak_exe = tools_dir.join("yt-dlp.exe.bak");
    let _ = tokio::fs::remove_file(&tmp_exe).await;

    let url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
    let sums_url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS";
    let client = build_tool_http_client(proxy_url, 180)?;

    // 1. Fetch official SHA2-256SUMS manifest before downloading binary
    let sums_resp = client
        .get(sums_url)
        .send()
        .await
        .map_err(|e| format!("Không tải được SHA2-256SUMS của yt-dlp: {}", e))?;
    if !sums_resp.status().is_success() {
        return Err(format!(
            "Không tải được bảng kiểm tra SHA-256 (mã lỗi {})",
            sums_resp.status()
        ));
    }
    let sums_text = sums_resp
        .text()
        .await
        .map_err(|e| format!("Không đọc được SHA2-256SUMS: {}", e))?;
    let expected_sha256 = parse_sha256_for_filename(&sums_text, "yt-dlp.exe")
        .ok_or_else(|| "Không tìm thấy checksum SHA-256 cho yt-dlp.exe.".to_string())?;

    // 2. Stream binary to .tmp while hashing
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Không tải được yt-dlp.exe: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Máy chủ trả về mã lỗi {}", resp.status()));
    }

    let mut file = tokio::fs::File::create(&tmp_exe)
        .await
        .map_err(|e| format!("Không tạo được file tạm: {}", e))?;

    let mut hasher = Sha256::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let data = match chunk {
            Ok(d) => d,
            Err(e) => {
                drop(file);
                let _ = tokio::fs::remove_file(&tmp_exe).await;
                return Err(format!("Lỗi đọc dữ liệu tải về: {}", e));
            }
        };
        hasher.update(&data);
        if let Err(e) = file.write_all(&data).await {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_exe).await;
            return Err(format!("Lỗi ghi file tạm: {}", e));
        }
    }
    if let Err(e) = file.flush().await {
        drop(file);
        let _ = tokio::fs::remove_file(&tmp_exe).await;
        return Err(format!("Lỗi flush file tạm: {}", e));
    }
    drop(file);

    // 3. Verify SHA-256 digest
    let actual_sha256: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect();
    if actual_sha256 != expected_sha256 {
        let _ = tokio::fs::remove_file(&tmp_exe).await;
        return Err("Kiểm tra chữ ký SHA-256 của yt-dlp.exe thất bại — đã hủy cài đặt.".to_string());
    }

    // 4. Safe backup-and-swap replacement
    let had_existing = target_exe.exists();
    if had_existing {
        let _ = tokio::fs::remove_file(&bak_exe).await;
        if let Err(e) = tokio::fs::rename(&target_exe, &bak_exe).await {
            let _ = tokio::fs::remove_file(&tmp_exe).await;
            return Err(format!("Không sao lưu được yt-dlp.exe cũ: {}", e));
        }
    }
    if let Err(e) = tokio::fs::rename(&tmp_exe, &target_exe).await {
        let _ = tokio::fs::remove_file(&tmp_exe).await;
        if had_existing && bak_exe.exists() {
            let _ = tokio::fs::rename(&bak_exe, &target_exe).await;
        }
        return Err(format!("Không thay thế được yt-dlp.exe: {}", e));
    }
    if had_existing {
        let _ = tokio::fs::remove_file(&bak_exe).await;
    }

    let ver = get_binary_first_line(&target_exe, "--version")
        .await
        .ok_or_else(|| "Đã tải xong nhưng không chạy kiểm tra được yt-dlp.exe".to_string())?;

    Ok(ver)
}

fn find_file_recursive(root: &Path, filename: &str) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(filename))
                .unwrap_or(false)
            {
                return Some(p);
            }
        }
    }
    None
}

async fn install_extracted_binary(src: &Path, dst: &Path) -> Result<(), String> {
    let bak = dst.with_extension("exe.bak");
    let had_existing = dst.exists();
    if had_existing {
        let _ = tokio::fs::remove_file(&bak).await;
        tokio::fs::rename(dst, &bak)
            .await
            .map_err(|e| format!("Không sao lưu được {}: {}", dst.display(), e))?;
    }
    let stage = dst.with_extension("exe.stage");
    let _ = tokio::fs::remove_file(&stage).await;
    if let Err(e) = tokio::fs::copy(src, &stage).await {
        if had_existing && bak.exists() {
            let _ = tokio::fs::rename(&bak, dst).await;
        }
        return Err(format!("Không sao chép được {}: {}", dst.display(), e));
    }
    if let Err(e) = tokio::fs::rename(&stage, dst).await {
        let _ = tokio::fs::remove_file(&stage).await;
        if had_existing && bak.exists() {
            let _ = tokio::fs::rename(&bak, dst).await;
        }
        return Err(format!("Không cài đặt được {}: {}", dst.display(), e));
    }
    if had_existing {
        let _ = tokio::fs::remove_file(&bak).await;
    }
    Ok(())
}

pub async fn download_or_update_ffmpeg(
    app_data_dir: &Path,
    proxy_url: Option<&str>,
) -> Result<String, String> {
    let tools_dir = app_data_dir.join("tools");
    tokio::fs::create_dir_all(&tools_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục tools: {}", e))?;

    let tmp_zip = tools_dir.join("ffmpeg_download.zip.tmp");
    let extract_dir = tools_dir.join(format!("_ffmpeg_extract_{}", uuid::Uuid::new_v4()));
    let _ = tokio::fs::remove_file(&tmp_zip).await;
    let _ = tokio::fs::remove_dir_all(&extract_dir).await;

    let client = build_tool_http_client(proxy_url, 300)?;
    let urls = [
        "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
        "https://github.com/BtbN/FFmpeg-Builds/releases/latest/download/ffmpeg-master-latest-win64-gpl.zip",
    ];

    let mut downloaded = false;
    let mut last_err = String::new();
    for url in urls {
        crate::logger::info(&format!("Downloading FFmpeg archive from {}", url));
        match client.get(url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let mut file = tokio::fs::File::create(&tmp_zip)
                    .await
                    .map_err(|e| format!("Không tạo được file zip tạm: {}", e))?;
                let mut stream = resp.bytes_stream();
                let mut write_failed: Option<String> = None;
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(data) => {
                            if let Err(e) = file.write_all(&data).await {
                                write_failed = Some(format!("Lỗi ghi file zip: {}", e));
                                break;
                            }
                        }
                        Err(e) => {
                            write_failed = Some(format!("Lỗi đọc dữ liệu tải FFmpeg: {}", e));
                            break;
                        }
                    }
                }
                let _ = file.flush().await;
                drop(file);
                if let Some(err) = write_failed {
                    let _ = tokio::fs::remove_file(&tmp_zip).await;
                    last_err = err;
                    continue;
                }
                downloaded = true;
                break;
            }
            Ok(resp) => {
                last_err = format!("Máy chủ FFmpeg trả về mã {}", resp.status());
            }
            Err(e) => {
                last_err = format!("Không tải được FFmpeg từ {}: {}", url, e);
            }
        }
    }

    if !downloaded {
        let _ = tokio::fs::remove_file(&tmp_zip).await;
        return Err(if last_err.is_empty() {
            "Không thể tải gói FFmpeg.".to_string()
        } else {
            last_err
        });
    }

    tokio::fs::create_dir_all(&extract_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục giải nén FFmpeg: {}", e))?;

    let mut cmd = tokio::process::Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        &format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            tmp_zip.to_string_lossy().replace('\'', "''"),
            extract_dir.to_string_lossy().replace('\'', "''")
        ),
    ])
    .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let extract_out = tokio::time::timeout(std::time::Duration::from_secs(180), cmd.output())
        .await
        .map_err(|_| "Quá thời gian giải nén FFmpeg (180s)".to_string())?
        .map_err(|e| format!("Không chạy được giải nén FFmpeg: {}", e))?;
    let _ = tokio::fs::remove_file(&tmp_zip).await;

    if !extract_out.status.success() {
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        let stderr = String::from_utf8_lossy(&extract_out.stderr).trim().to_string();
        return Err(format!("Giải nén FFmpeg thất bại: {}", stderr));
    }

    let extract_clone = extract_dir.clone();
    let (found_ffmpeg, found_ffprobe) = tokio::task::spawn_blocking(move || {
        (
            find_file_recursive(&extract_clone, "ffmpeg.exe"),
            find_file_recursive(&extract_clone, "ffprobe.exe"),
        )
    })
    .await
    .map_err(|e| e.to_string())?;

    let Some(src_ffmpeg) = found_ffmpeg else {
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        return Err("Không tìm thấy ffmpeg.exe trong gói đã tải về.".to_string());
    };

    let target_ffmpeg = tools_dir.join("ffmpeg.exe");
    if let Err(e) = install_extracted_binary(&src_ffmpeg, &target_ffmpeg).await {
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        return Err(e);
    }

    if let Some(src_ffprobe) = found_ffprobe {
        let target_ffprobe = tools_dir.join("ffprobe.exe");
        let _ = install_extracted_binary(&src_ffprobe, &target_ffprobe).await;
    }

    let _ = tokio::fs::remove_dir_all(&extract_dir).await;

    let ver = get_binary_first_line(&target_ffmpeg, "-version")
        .await
        .ok_or_else(|| "Đã tải FFmpeg xong nhưng không chạy kiểm tra được ffmpeg.exe".to_string())?;

    crate::logger::info(&format!("Installed FFmpeg successfully: {}", ver));
    Ok(ver)
}

pub async fn diagnose_adult_network(settings: &AppSettings) -> NetworkDiagnosticReport {
    let effective_proxy = resolve_effective_proxy(settings, Platform::Chaturbate);
    let system_proxy = detect_system_proxy();

    let mut builder = reqwest::Client::builder()
        .use_native_tls()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(10));

    if settings.force_ipv4 {
        builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    }

    let mut proxy_build_err: Option<String> = None;
    if let Some(ref p_str) = effective_proxy {
        match reqwest::Proxy::all(p_str) {
            Ok(p) => {
                builder = builder.proxy(p);
            }
            Err(e) => {
                proxy_build_err = Some(format!("Lỗi Proxy '{}': {}", p_str, e));
            }
        }
    }

    let client = builder.build();
    let targets: &[(Platform, &str, &str)] = &[
        (Platform::Chaturbate, "Chaturbate", "https://chaturbate.com/"),
        (Platform::Stripchat, "Stripchat", "https://stripchat.com/"),
        (Platform::BongaCams, "BongaCams", "https://bongacams.com/"),
        (Platform::Cam4, "CAM4", "https://www.cam4.com/"),
        (Platform::CamSoda, "CamSoda", "https://www.camsoda.com/"),
    ];

    let mut results = Vec::with_capacity(targets.len());
    if let Some(err_msg) = proxy_build_err {
        for &(platform, label, url) in targets {
            results.push(SiteDiagnosticResult {
                platform,
                label: label.to_string(),
                url: url.to_string(),
                status: SiteDiagnosticStatus::ProxyError,
                http_status: None,
                latency_ms: 0,
                detail: err_msg.clone(),
            });
        }
    } else if let Err(e) = client {
        let msg = format!("Không khởi tạo được HTTP client: {}", e);
        for &(platform, label, url) in targets {
            results.push(SiteDiagnosticResult {
                platform,
                label: label.to_string(),
                url: url.to_string(),
                status: SiteDiagnosticStatus::ProxyError,
                http_status: None,
                latency_ms: 0,
                detail: msg.clone(),
            });
        }
    } else if let Ok(http) = client {
        let futures = targets.iter().map(|&(platform, label, url)| {
            let c = http.clone();
            async move {
                let started = Instant::now();
                match c.get(url).send().await {
                    Ok(resp) => {
                        let ms = started.elapsed().as_millis() as u64;
                        let code = resp.status().as_u16();
                        let (status, detail) = if code < 400 || code == 403 || code == 503 {
                            let note = if code == 403 || code == 503 {
                                format!(
                                    "Kết nối máy chủ OK (HTTP {} — lớp chống bot Cloudflare, yt-dlp impersonate sẽ xử lý)",
                                    code
                                )
                            } else {
                                format!("Kết nối thông suốt (HTTP {})", code)
                            };
                            (SiteDiagnosticStatus::Ok, note)
                        } else {
                            (
                                SiteDiagnosticStatus::HttpError,
                                format!("Máy chủ trả về HTTP {}", code),
                            )
                        };
                        SiteDiagnosticResult {
                            platform,
                            label: label.to_string(),
                            url: url.to_string(),
                            status,
                            http_status: Some(code),
                            latency_ms: ms,
                            detail,
                        }
                    }
                    Err(e) => {
                        let ms = started.elapsed().as_millis() as u64;
                        let raw = e.to_string();
                        let lower = raw.to_ascii_lowercase();
                        let (status, detail) = if lower.contains("proxy") {
                            (
                                SiteDiagnosticStatus::ProxyError,
                                format!("Lỗi kết nối qua Proxy: {}", raw),
                            )
                        } else if lower.contains("dns")
                            || lower.contains("resolve")
                            || lower.contains("no such host")
                            || lower.contains("failed to lookup")
                        {
                            (
                                SiteDiagnosticStatus::DnsBlocked,
                                "Bị chặn DNS (nhà mạng không phân giải tên miền — hãy bật WARP/VPN hoặc nhập Proxy 18+)".to_string(),
                            )
                        } else {
                            (
                                SiteDiagnosticStatus::SniOrTimeout,
                                format!("Bị ngắt/chặn kết nối TLS/SNI hoặc quá thời gian ({})", raw),
                            )
                        };
                        SiteDiagnosticResult {
                            platform,
                            label: label.to_string(),
                            url: url.to_string(),
                            status,
                            http_status: None,
                            latency_ms: ms,
                            detail,
                        }
                    }
                }
            }
        });
        results = futures_util::future::join_all(futures).await;
    }

    let ok_count = results
        .iter()
        .filter(|r| r.status == SiteDiagnosticStatus::Ok)
        .count();
    let blocked_count = results.len() - ok_count;
    let summary = if blocked_count == 0 {
        format!(
            "Tất cả {}/{} nền tảng 18+ đều thông suốt{}.",
            ok_count,
            results.len(),
            effective_proxy
                .as_deref()
                .map(|p| format!(" (qua Proxy {})", p))
                .unwrap_or_default()
        )
    } else if effective_proxy.is_some() {
        format!(
            "{}/{} nền tảng 18+ đang bị lỗi kết nối hoặc Proxy không thông. Hãy kiểm tra lại Proxy/WARP.",
            blocked_count,
            results.len()
        )
    } else {
        format!(
            "Phát hiện {}/{} nền tảng 18+ bị nhà mạng chặn DNS/SNI. Hãy bật Cloudflare WARP (1.1.1.1) / VPN hoặc nhập Proxy 18+.",
            blocked_count,
            results.len()
        )
    };

    crate::logger::info(&format!("Adult network diagnostic: {}", summary));

    NetworkDiagnosticReport {
        checked_at: Utc::now().to_rfc3339(),
        effective_proxy,
        system_proxy,
        force_ipv4: settings.force_ipv4,
        summary,
        results,
    }
}

#[cfg(windows)]
const AUTOSTART_REG_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const STARTUP_APPROVED_REG_PATH: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
#[cfg(windows)]
const AUTOSTART_VALUE_NAME: &str = "StreamVault";

#[cfg(windows)]
fn format_autostart_command(exe: &Path) -> String {
    let raw = exe.to_string_lossy();
    let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    format!("\"{}\" --minimized", clean)
}

#[cfg(windows)]
fn current_autostart_command() -> Result<String, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Không lấy được đường dẫn exe: {}", e))?;
    Ok(format_autostart_command(&exe))
}

#[cfg(windows)]
fn is_startup_approved_disabled(hkcu: &winreg::RegKey) -> bool {
    let Ok(approved_key) = hkcu.open_subkey(STARTUP_APPROVED_REG_PATH) else {
        return false;
    };
    let Ok(val) = approved_key.get_raw_value(AUTOSTART_VALUE_NAME) else {
        return false;
    };
    // Windows 10/11 StartupApproved stores state in byte 0: even (0x02/0x06) = enabled, odd (0x03) = disabled.
    val.bytes.first().map(|b| (b & 1) == 1).unwrap_or(false)
}

#[cfg(windows)]
pub fn is_windows_autostart_enabled() -> bool {
    use winreg::enums::*;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(run_key) = hkcu.open_subkey(AUTOSTART_REG_PATH) else {
        return false;
    };
    let Ok(val): Result<String, _> = run_key.get_value(AUTOSTART_VALUE_NAME) else {
        return false;
    };
    if val.trim().is_empty() {
        return false;
    }
    !is_startup_approved_disabled(&hkcu)
}

#[cfg(not(windows))]
pub fn is_windows_autostart_enabled() -> bool {
    false
}

#[cfg(windows)]
pub fn set_windows_autostart(enabled: bool) -> Result<(), String> {
    use winreg::enums::*;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(AUTOSTART_REG_PATH)
        .map_err(|e| format!("Không mở được Registry Run: {}", e))?;

    if enabled {
        let value = current_autostart_command()?;
        key.set_value(AUTOSTART_VALUE_NAME, &value)
            .map_err(|e| format!("Không ghi được Registry AutoStart: {}", e))?;

        // Clear any Task Manager disabled marker so Windows executes the Run entry on boot
        if let Ok(approved_key) =
            hkcu.open_subkey_with_flags(STARTUP_APPROVED_REG_PATH, KEY_SET_VALUE)
        {
            let _ = approved_key.delete_value(AUTOSTART_VALUE_NAME);
        }
    } else {
        match key.delete_value(AUTOSTART_VALUE_NAME) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Không xóa được Registry AutoStart: {}", e)),
        }
        if let Ok(approved_key) =
            hkcu.open_subkey_with_flags(STARTUP_APPROVED_REG_PATH, KEY_SET_VALUE)
        {
            let _ = approved_key.delete_value(AUTOSTART_VALUE_NAME);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_windows_autostart(_enabled: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn sync_windows_autostart_on_startup(db_auto_start: bool) -> bool {
    use winreg::enums::*;
    use winreg::RegKey;

    if !db_auto_start {
        return false;
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if is_startup_approved_disabled(&hkcu) {
        return false;
    }

    if let Ok(desired) = current_autostart_command() {
        let needs_update = match hkcu.open_subkey(AUTOSTART_REG_PATH) {
            Ok(run_key) => match run_key.get_value::<String, _>(AUTOSTART_VALUE_NAME) {
                Ok(existing) => existing != desired,
                Err(_) => true,
            },
            Err(_) => true,
        };
        if needs_update {
            let _ = set_windows_autostart(true);
        }
    }
    is_windows_autostart_enabled()
}

#[cfg(not(windows))]
pub fn sync_windows_autostart_on_startup(db_auto_start: bool) -> bool {
    db_auto_start
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_save_dir_video_bytes_counts_videos_and_skips_tmp_sessions() {
        let base = std::env::temp_dir().join(format!(
            "streamvault_test_dir_{}",
            uuid::Uuid::new_v4()
        ));
        let vid_dir = base.join("twitch").join("streamer_a");
        let tmp_dir = base.join(".tmp_sessions").join("sess_1");
        std::fs::create_dir_all(&vid_dir).unwrap();
        std::fs::create_dir_all(&tmp_dir).unwrap();

        std::fs::write(vid_dir.join("clip1.mp4"), vec![0u8; 100]).unwrap();
        std::fs::write(vid_dir.join("clip2.MKV"), vec![0u8; 250]).unwrap();
        std::fs::write(vid_dir.join("notes.txt"), vec![0u8; 999]).unwrap();
        std::fs::write(tmp_dir.join("seg_00001.ts"), vec![0u8; 5000]).unwrap();

        let total = query_save_dir_video_bytes(&base.to_string_lossy());
        assert_eq!(total, 350);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn query_save_dir_video_bytes_missing_dir_returns_zero() {
        let missing = std::env::temp_dir().join(format!(
            "streamvault_missing_{}",
            uuid::Uuid::new_v4()
        ));
        assert_eq!(query_save_dir_video_bytes(&missing.to_string_lossy()), 0);
    }

    #[cfg(windows)]
    #[test]
    fn format_autostart_command_strips_unc_prefix_and_adds_minimized_flag() {
        let p = PathBuf::from(r"\\?\C:\Program Files\StreamVault\StreamVault.exe");
        assert_eq!(
            format_autostart_command(&p),
            "\"C:\\Program Files\\StreamVault\\StreamVault.exe\" --minimized"
        );
    }

    #[cfg(windows)]
    #[test]
    fn normalize_windows_explorer_path_handles_unc_slashes_and_trailing_backslash() {
        assert_eq!(
            normalize_windows_explorer_path(
                r"\\?\D:/DEV/Self_Video_Game/Live Record/chaturbate/ginacali/video.mp4"
            ),
            r"D:\DEV\Self_Video_Game\Live Record\chaturbate\ginacali\video.mp4"
        );
        assert_eq!(
            normalize_windows_explorer_path(r"\\?\UNC\server\share\Live Record\"),
            r"\\server\share\Live Record"
        );
        assert_eq!(normalize_windows_explorer_path("D:///"), r"D:\");
    }

    #[cfg(windows)]
    #[test]
    fn resolve_explorer_open_action_selects_existing_file_and_falls_back_to_ancestor_dir() {
        let base = std::env::temp_dir().join(format!(
            "streamvault_explorer_test_{} with spaces",
            uuid::Uuid::new_v4()
        ));
        let nested_dir = base.join("Live Record").join("ginacali");
        std::fs::create_dir_all(&nested_dir).unwrap();
        let file = nested_dir.join("2026-12-11_11-26-12_p1.mp4");
        std::fs::write(&file, b"mp4").unwrap();

        assert_eq!(
            resolve_explorer_open_action(&file.to_string_lossy()).unwrap(),
            ExplorerOpenAction::SelectFile(normalize_windows_explorer_path(
                &file.to_string_lossy()
            ))
        );

        let missing_file = nested_dir.join("missing_clip.mp4");
        assert_eq!(
            resolve_explorer_open_action(&missing_file.to_string_lossy()).unwrap(),
            ExplorerOpenAction::OpenDirectory(normalize_windows_explorer_path(
                &nested_dir.to_string_lossy()
            ))
        );

        let missing_sub = nested_dir.join("deleted_sub").join("missing_clip.mp4");
        assert_eq!(
            resolve_explorer_open_action(&missing_sub.to_string_lossy()).unwrap(),
            ExplorerOpenAction::OpenDirectory(normalize_windows_explorer_path(
                &nested_dir.to_string_lossy()
            ))
        );

        assert!(resolve_explorer_open_action("   ").is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parse_windows_proxy_server_handles_plain_and_per_protocol() {
        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:8080"),
            Some("http://127.0.0.1:8080".to_string())
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:8888;https=127.0.0.1:8889"),
            Some("http://127.0.0.1:8889".to_string())
        );
        assert_eq!(
            parse_windows_proxy_server("socks=127.0.0.1:1080"),
            Some("socks5h://127.0.0.1:1080".to_string())
        );
        assert_eq!(parse_windows_proxy_server("   "), None);
    }

    #[test]
    fn is_completed_video_file_rejects_temp_and_partial_files() {
        assert!(is_completed_video_file(Path::new("stream_p1.mp4")));
        assert!(is_completed_video_file(Path::new("stream_p1.MKV")));
        assert!(!is_completed_video_file(Path::new("stream_p1.tmp.mp4")));
        assert!(!is_completed_video_file(Path::new("stream_p1.tmp.mkv")));
        assert!(!is_completed_video_file(Path::new("stream_p1.mp4.tmp")));
        assert!(!is_completed_video_file(Path::new("stream_p1.mp4.part")));
        assert!(!is_completed_video_file(Path::new("stream_p1.partial")));
        assert!(!is_completed_video_file(Path::new(".hidden.mp4")));
        assert!(!is_completed_video_file(Path::new("notes.txt")));
    }
}
