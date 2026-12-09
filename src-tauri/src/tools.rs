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

    let (disk_free_bytes, disk_total_bytes) = query_disk_space(&settings.save_dir);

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
pub fn set_windows_autostart(enabled: bool) -> Result<(), String> {
    use winreg::enums::*;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .map_err(|e| format!("Không mở được Registry Run: {}", e))?;

    if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Không lấy được đường dẫn exe: {}", e))?;
        let value = format!("\"{}\" --minimized", exe.to_string_lossy());
        key.set_value("StreamVault", &value)
            .map_err(|e| format!("Không ghi được Registry AutoStart: {}", e))?;
    } else {
        match key.delete_value("StreamVault") {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Không xóa được Registry AutoStart: {}", e)),
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_windows_autostart(_enabled: bool) -> Result<(), String> {
    Ok(())
}
