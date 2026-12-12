use crate::models::{AppSettings, EngineStatus};
use futures_util::StreamExt;
use std::path::{Path, PathBuf};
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

async fn get_binary_first_line(bin: &Path, arg: &str) -> Option<String> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.arg(arg);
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

pub fn is_completed_video_file(path: &Path) -> bool {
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

    let save_dir_owned = settings.save_dir.clone();
    let (disk_free_bytes, disk_total_bytes) = query_disk_space(&save_dir_owned);
    let save_dir_used_bytes = query_save_dir_video_bytes_async(&save_dir_owned).await;

    EngineStatus {
        ffmpeg_available: ffmpeg_path.is_some() && ffmpeg_version.is_some(),
        ffmpeg_path: ffmpeg_path.map(|p| p.to_string_lossy().to_string()),
        ffmpeg_version,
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

pub async fn download_or_update_ytdlp(app_data_dir: &Path) -> Result<String, String> {
    let tools_dir = app_data_dir.join("tools");
    tokio::fs::create_dir_all(&tools_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục tools: {}", e))?;

    let target_exe = tools_dir.join("yt-dlp.exe");
    let tmp_exe = tools_dir.join("yt-dlp.exe.tmp");

    // Always fetch latest official Windows release cleanly to .tmp then atomic rename
    let url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
    let client = reqwest::Client::builder()
        .user_agent("StreamVault/0.1")
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|e| format!("Lỗi khởi tạo HTTP client: {}", e))?;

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

    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let data = chunk.map_err(|e| format!("Lỗi đọc dữ liệu tải về: {}", e))?;
        file.write_all(&data)
            .await
            .map_err(|e| format!("Lỗi ghi file tạm: {}", e))?;
    }
    file.flush()
        .await
        .map_err(|e| format!("Lỗi flush file tạm: {}", e))?;
    drop(file);

    if target_exe.exists() {
        let _ = tokio::fs::remove_file(&target_exe).await;
    }
    tokio::fs::rename(&tmp_exe, &target_exe)
        .await
        .map_err(|e| format!("Không thay thế được yt-dlp.exe: {}", e))?;

    let ver = get_binary_first_line(&target_exe, "--version")
        .await
        .ok_or_else(|| "Đã tải xong nhưng không chạy kiểm tra được yt-dlp.exe".to_string())?;

    Ok(ver)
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
}
