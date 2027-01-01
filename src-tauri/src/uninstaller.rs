use crate::library_sync::normalize_path_key;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const APP_IDENTIFIER: &str = "com.streamvault.desktop";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallKind {
    Nsis,
    Portable,
    DevBuild,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallItem {
    pub id: String,
    pub label: String,
    pub path: String,
    pub total_bytes: u64,
    pub exists: bool,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallActiveBlocker {
    pub active_recordings: usize,
    pub finalizing_sessions: usize,
    pub starting_recordings: usize,
    pub active_editor_export: bool,
    pub active_analysis: bool,
    #[serde(default)]
    pub active_cloud_uploads: bool,
    #[serde(default)]
    pub active_vod_downloads: bool,
}

impl UninstallActiveBlocker {
    pub fn has_any(&self) -> bool {
        self.active_recordings > 0
            || self.finalizing_sessions > 0
            || self.starting_recordings > 0
            || self.active_editor_export
            || self.active_analysis
            || self.active_cloud_uploads
            || self.active_vod_downloads
    }

    pub fn message(&self) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        if self.active_recordings > 0 {
            parts.push(format!("{} phiên ghi hình đang chạy", self.active_recordings));
        }
        if self.starting_recordings > 0 {
            parts.push(format!("{} phiên đang khởi động", self.starting_recordings));
        }
        if self.finalizing_sessions > 0 {
            parts.push(format!(
                "{} phiên đang đóng gói MP4",
                self.finalizing_sessions
            ));
        }
        if self.active_cloud_uploads {
            parts.push("tác vụ tải lên Google Drive".to_string());
        }
        if self.active_vod_downloads {
            parts.push("tác vụ tải video lẻ (VOD)".to_string());
        }
        if self.active_editor_export {
            parts.push("tác vụ xuất video trong hàng đợi".to_string());
        }
        if self.active_analysis {
            parts.push("tác vụ phân tích video (Smart Cut)".to_string());
        }
        if parts.is_empty() {
            None
        } else {
            Some(format!(
                "Không thể xóa StreamVault lúc này vì còn {}. Vui lòng dừng toàn bộ tác vụ trên trước khi tiếp tục.",
                parts.join(", ")
            ))
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallPreviewReport {
    pub install_kind: InstallKind,
    pub current_exe_path: String,
    pub uninstaller_path: Option<String>,
    pub remove_items: Vec<UninstallItem>,
    pub keep_items: Vec<UninstallItem>,
    pub total_remove_bytes: u64,
    pub blockers: UninstallActiveBlocker,
    pub can_proceed: bool,
    pub blocker_message: Option<String>,
    pub channel_count: usize,
    pub video_dirs_checked: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallLaunchResult {
    pub install_kind: InstallKind,
    pub scheduled: bool,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct UninstallScriptConfig {
    pub target_pid: u32,
    pub install_kind: InstallKind,
    pub current_exe_path: PathBuf,
    pub uninstaller_path: Option<PathBuf>,
    pub remove_dirs: Vec<PathBuf>,
    pub remove_files: Vec<PathBuf>,
    pub start_menu_dir: Option<PathBuf>,
}

pub fn is_dev_build_exe(exe_path: &Path) -> bool {
    let norm = exe_path.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    norm.contains("/src-tauri/target/debug/") || norm.contains("/src-tauri/target/release/")
}

pub fn detect_install_kind(exe_path: &Path, uninstaller_path: Option<&Path>) -> InstallKind {
    if is_dev_build_exe(exe_path) {
        InstallKind::DevBuild
    } else if uninstaller_path.is_some() {
        InstallKind::Nsis
    } else {
        InstallKind::Portable
    }
}

pub fn is_streamvault_root_temp_file(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    if lower.starts_with('.') && lower.contains(".tmp.") && lower.ends_with(".mp4") {
        return true;
    }
    if lower.ends_with(".sv_tmp") || lower.ends_with(".streamvault.tmp") {
        return true;
    }
    if lower.starts_with("part_") && (lower.ends_with(".tmp") || lower.ends_with(".tmp.mp4")) {
        return true;
    }
    false
}

pub fn collect_video_roots(save_dir: &str, default_video_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut roots: Vec<PathBuf> = Vec::new();
    let push_if_new = |p: PathBuf, seen: &mut HashSet<String>, roots: &mut Vec<PathBuf>| {
        let s = p.to_string_lossy();
        if s.trim().is_empty() {
            return;
        }
        let key = normalize_path_key(&p);
        if !key.is_empty() && seen.insert(key) {
            roots.push(p);
        }
    };

    let trimmed = save_dir.trim();
    if !trimmed.is_empty() {
        push_if_new(PathBuf::from(trimmed), &mut seen, &mut roots);
    }
    if let Some(def) = default_video_dir {
        push_if_new(def.to_path_buf(), &mut seen, &mut roots);
    }
    roots
}

fn scan_dir_bytes(path: &Path, depth: u8) -> u64 {
    if depth > 16 || !path.exists() {
        return 0;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        total = total.saturating_add(scan_dir_bytes(&entry.path(), depth + 1));
    }
    total
}

fn parse_uninstall_exe_from_value(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let extracted = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next()?
    } else {
        trimmed.split_whitespace().next()?
    };
    let candidate = PathBuf::from(extracted.trim());
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

pub fn find_nsis_uninstaller(exe_path: &Path) -> Option<PathBuf> {
    if let Some(parent) = exe_path.parent() {
        let parent_name = parent
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.to_ascii_lowercase())
            .unwrap_or_default();
        // Only treat a sibling uninstall.exe as ours if its folder clearly belongs to StreamVault;
        // otherwise require a matching HKCU Uninstall registry entry with DisplayName == "StreamVault".
        if parent_name.contains("streamvault") {
            let sibling = parent.join("uninstall.exe");
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }

    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let uninstall_root = hkcu
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall")
            .ok()?;
        let exe_dir_key = exe_path.parent().map(normalize_path_key);

        for subkey_name in uninstall_root.enum_keys().flatten() {
            let Ok(sub) = uninstall_root.open_subkey(&subkey_name) else {
                continue;
            };
            let display_name: String = sub.get_value("DisplayName").unwrap_or_default();
            let install_loc: String = sub.get_value("InstallLocation").unwrap_or_default();
            let name_matches = display_name.trim().eq_ignore_ascii_case("StreamVault");
            if !name_matches {
                continue;
            }
            let loc_matches = !install_loc.trim().is_empty()
                && exe_dir_key
                    .as_deref()
                    .map(|k| normalize_path_key(Path::new(install_loc.trim())) == k)
                    .unwrap_or(false);
            if let Ok(uninst_str) = sub.get_value::<String, _>("UninstallString") {
                if let Some(p) = parse_uninstall_exe_from_value(&uninst_str) {
                    let uninst_dir_matches = p
                        .parent()
                        .map(normalize_path_key)
                        .zip(exe_dir_key.as_deref())
                        .map(|(a, b)| a.as_str() == b)
                        .unwrap_or(false);
                    if loc_matches || uninst_dir_matches {
                        return Some(p);
                    }
                }
            }
        }
    }

    None
}

fn collect_app_data_dirs(app_data_dir: &Path) -> (PathBuf, Option<PathBuf>) {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|base| !base.is_empty())
        .map(|base| PathBuf::from(base).join(APP_IDENTIFIER))
        .filter(|p| normalize_path_key(p) != normalize_path_key(app_data_dir));
    (app_data_dir.to_path_buf(), local_app_data)
}

fn collect_shortcut_candidates() -> (Vec<PathBuf>, Option<PathBuf>) {
    let mut files = Vec::new();
    let mut start_menu_dir = None;

    #[cfg(windows)]
    {
        if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            files.push(PathBuf::from(profile).join("Desktop").join("StreamVault.lnk"));
        }
        if let Some(roaming) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            let programs = PathBuf::from(roaming)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs");
            files.push(programs.join("StreamVault.lnk"));
            let folder = programs.join("StreamVault");
            files.push(folder.join("StreamVault.lnk"));
            start_menu_dir = Some(folder);
        }
    }

    (files, start_menu_dir)
}

fn collect_video_temp_targets(video_roots: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut dirs = Vec::new();
    let mut files = Vec::new();

    for root in video_roots {
        if !root.is_dir() {
            continue;
        }
        for sub in [".tmp_sessions", ".tmp_editor"] {
            let p = root.join(sub);
            if p.exists() {
                dirs.push(p);
            }
        }
        if let Ok(entries) = std::fs::read_dir(root) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                        if is_streamvault_root_temp_file(name) {
                            files.push(p);
                        }
                    }
                }
            }
        }
        let edited_dir = root.join("Edited");
        if edited_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&edited_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file() {
                        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                            if is_streamvault_root_temp_file(name) {
                                files.push(p);
                            }
                        }
                    }
                }
            }
        }
    }

    let temp_proxies = std::env::temp_dir().join("streamvault_proxies");
    if temp_proxies.exists() {
        dirs.push(temp_proxies);
    }

    (dirs, files)
}

pub fn escape_ps_single_quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 8);
    for ch in value.chars() {
        // Windows PowerShell 5.1 treats ASCII `'` and Unicode curly/low single quotes as delimiters.
        if matches!(ch, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(ch);
            out.push(ch);
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn build_cleanup_powershell_script(cfg: &UninstallScriptConfig) -> String {
    let dirs_literal = if cfg.remove_dirs.is_empty() {
        "@()".to_string()
    } else {
        let items: Vec<String> = cfg
            .remove_dirs
            .iter()
            .map(|p| format!("'{}'", escape_ps_single_quoted(&p.to_string_lossy())))
            .collect();
        format!("@(\n  {}\n)", items.join(",\n  "))
    };

    let files_literal = if cfg.remove_files.is_empty() {
        "@()".to_string()
    } else {
        let items: Vec<String> = cfg
            .remove_files
            .iter()
            .map(|p| format!("'{}'", escape_ps_single_quoted(&p.to_string_lossy())))
            .collect();
        format!("@(\n  {}\n)", items.join(",\n  "))
    };

    let exe_lit = escape_ps_single_quoted(&cfg.current_exe_path.to_string_lossy());
    let uninst_lit = cfg
        .uninstaller_path
        .as_ref()
        .map(|p| format!("'{}'", escape_ps_single_quoted(&p.to_string_lossy())))
        .unwrap_or_else(|| "$null".to_string());
    let start_menu_lit = cfg
        .start_menu_dir
        .as_ref()
        .map(|p| format!("'{}'", escape_ps_single_quoted(&p.to_string_lossy())))
        .unwrap_or_else(|| "$null".to_string());
    let kind_str = match cfg.install_kind {
        InstallKind::Nsis => "nsis",
        InstallKind::Portable => "portable",
        InstallKind::DevBuild => "dev",
    };

    format!(
        r#"$ErrorActionPreference = 'SilentlyContinue'
$targetPid = {pid}
$installKind = '{kind}'
$exePath = '{exe}'
$uninstallerPath = {uninst}
$startMenuDir = {start_menu}
$appId = '{app_id}'

$removeDirs = {dirs}
$removeFiles = {files}

# 1. Wait for StreamVault main process to exit cleanly
for ($i = 0; $i -lt 40; $i++) {{
  $proc = Get-Process -Id $targetPid -ErrorAction SilentlyContinue
  if (-not $proc) {{ break }}
  Start-Sleep -Milliseconds 500
}}
Start-Sleep -Milliseconds 700

# 2. Stop any lingering WebView2 helper locked onto StreamVault's user data folder
try {{
  Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" -ErrorAction SilentlyContinue |
    Where-Object {{ $_.CommandLine -and $_.CommandLine -like "*$appId*" }} |
    ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }}
}} catch {{}}
Start-Sleep -Milliseconds 400

function Remove-PathWithRetry([string]$target) {{
  if (-not $target) {{ return $true }}
  for ($attempt = 0; $attempt -lt 8; $attempt++) {{
    if (-not (Test-Path -LiteralPath $target)) {{ return $true }}
    try {{
      Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction Stop
      return $true
    }} catch {{
      Start-Sleep -Milliseconds 500
    }}
  }}
  return (-not (Test-Path -LiteralPath $target))
}}

$failed = New-Object System.Collections.Generic.List[string]

# 3. Remove Windows autostart registry entries
$regPaths = @(
  'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run',
  'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
)
foreach ($rp in $regPaths) {{
  if (Test-Path -LiteralPath $rp) {{
    Remove-ItemProperty -LiteralPath $rp -Name 'StreamVault' -ErrorAction SilentlyContinue
  }}
}}

# 4. Remove app data, WebView2 cache, and StreamVault temp folders
foreach ($d in $removeDirs) {{
  if (-not (Remove-PathWithRetry $d)) {{
    $failed.Add($d)
  }}
}}

# 5. Remove StreamVault root temp files and shortcuts
foreach ($f in $removeFiles) {{
  if (Test-Path -LiteralPath $f) {{
    if (-not (Remove-PathWithRetry $f)) {{
      $failed.Add($f)
    }}
  }}
}}

# 6. Remove empty Start Menu folder for StreamVault
if ($startMenuDir -and (Test-Path -LiteralPath $startMenuDir)) {{
  $remaining = Get-ChildItem -LiteralPath $startMenuDir -Force -ErrorAction SilentlyContinue
  if (-not $remaining) {{
    Remove-Item -LiteralPath $startMenuDir -Force -ErrorAction SilentlyContinue
  }}
}}

# 7. Uninstall NSIS package or delete portable executable only
$extraNote = ''
if ($installKind -eq 'nsis' -and $uninstallerPath -and (Test-Path -LiteralPath $uninstallerPath)) {{
  try {{
    Start-Process -FilePath $uninstallerPath -ArgumentList '/S' -Wait -WindowStyle Hidden
  }} catch {{
    $failed.Add($uninstallerPath)
  }}
}} elseif ($installKind -eq 'portable' -and $exePath -and (Test-Path -LiteralPath $exePath)) {{
  if (-not (Remove-PathWithRetry $exePath)) {{
    $failed.Add($exePath)
  }}
}} elseif ($installKind -eq 'dev') {{
  $extraNote = "`n`nLưu ý: Đang chạy từ thư mục mã nguồn (dev) nên file exe trong source code được giữ nguyên."
}}

# 8. Show brief Windows completion popup
try {{
  $shell = New-Object -ComObject WScript.Shell
  if ($failed.Count -eq 0) {{
    $msg = "Đã xóa hoàn toàn StreamVault và toàn bộ dữ liệu liên quan. Các video đã lưu của bạn vẫn được giữ nguyên.$extraNote"
    [void]$shell.Popup($msg, 12, 'StreamVault', 64)
  }} else {{
    $sample = ($failed | Select-Object -First 3) -join "`n- "
    $msg = "Đã gỡ hầu hết dữ liệu StreamVault, nhưng một số mục vẫn đang bị khóa:`n- $sample`n`nVui lòng xóa thủ công sau khi khởi động lại máy.$extraNote"
    [void]$shell.Popup($msg, 18, 'StreamVault', 48)
  }}
}} catch {{}}

# 9. Self-delete script
if ($PSCommandPath -and (Test-Path -LiteralPath $PSCommandPath)) {{
  Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
}}
"#,
        pid = cfg.target_pid,
        kind = kind_str,
        exe = exe_lit,
        uninst = uninst_lit,
        start_menu = start_menu_lit,
        app_id = APP_IDENTIFIER,
        dirs = dirs_literal,
        files = files_literal,
    )
}

#[cfg(test)]
pub fn build_uninstall_preview(
    app_data_dir: &Path,
    save_dir: &str,
    default_video_dir: Option<&Path>,
    current_exe_path: &Path,
    blockers: UninstallActiveBlocker,
    channel_count: usize,
) -> (UninstallPreviewReport, UninstallScriptConfig) {
    build_uninstall_preview_with_extra_roots(
        app_data_dir,
        save_dir,
        &[],
        default_video_dir,
        current_exe_path,
        blockers,
        channel_count,
    )
}

pub fn build_uninstall_preview_with_extra_roots(
    app_data_dir: &Path,
    save_dir: &str,
    extra_temp_roots: &[PathBuf],
    default_video_dir: Option<&Path>,
    current_exe_path: &Path,
    blockers: UninstallActiveBlocker,
    channel_count: usize,
) -> (UninstallPreviewReport, UninstallScriptConfig) {
    let uninstaller_path = find_nsis_uninstaller(current_exe_path);
    let install_kind = detect_install_kind(current_exe_path, uninstaller_path.as_deref());
    let (roaming_dir, local_dir_opt) = collect_app_data_dirs(app_data_dir);
    let video_roots = collect_video_roots(save_dir, default_video_dir);
    let mut temp_roots = video_roots.clone();
    for er in extra_temp_roots {
        let key = crate::library_sync::normalize_path_key(er);
        if !temp_roots
            .iter()
            .any(|existing| crate::library_sync::normalize_path_key(existing) == key)
        {
            temp_roots.push(er.clone());
        }
    }
    let (temp_dirs, temp_files) = collect_video_temp_targets(&temp_roots);
    let (shortcut_candidates, start_menu_dir) = collect_shortcut_candidates();

    let mut remove_items: Vec<UninstallItem> = Vec::new();
    let mut script_dirs: Vec<PathBuf> = Vec::new();
    let mut script_files: Vec<PathBuf> = Vec::new();
    let mut total_remove_bytes = 0u64;

    // 1. Roaming AppData
    let roaming_bytes = scan_dir_bytes(&roaming_dir, 0);
    total_remove_bytes = total_remove_bytes.saturating_add(roaming_bytes);
    remove_items.push(UninstallItem {
        id: "appdata_roaming".to_string(),
        label: "Dữ liệu ứng dụng, database, log, ảnh kênh & công cụ đã tải".to_string(),
        path: roaming_dir.to_string_lossy().to_string(),
        total_bytes: roaming_bytes,
        exists: roaming_dir.exists(),
        kind: "dir".to_string(),
    });
    script_dirs.push(roaming_dir);

    // 2. Local AppData (WebView2 cache)
    if let Some(local_dir) = local_dir_opt {
        let local_bytes = scan_dir_bytes(&local_dir, 0);
        total_remove_bytes = total_remove_bytes.saturating_add(local_bytes);
        remove_items.push(UninstallItem {
            id: "appdata_local".to_string(),
            label: "Cache giao diện WebView2 & dữ liệu phiên trình duyệt nội bộ".to_string(),
            path: local_dir.to_string_lossy().to_string(),
            total_bytes: local_bytes,
            exists: local_dir.exists(),
            kind: "dir".to_string(),
        });
        script_dirs.push(local_dir);
    }

    // 3. Temp dirs (.tmp_sessions, .tmp_editor, %TEMP%\streamvault_proxies)
    for (idx, td) in temp_dirs.iter().enumerate() {
        let bytes = scan_dir_bytes(td, 0);
        total_remove_bytes = total_remove_bytes.saturating_add(bytes);
        let name = td.file_name().and_then(|n| n.to_str()).unwrap_or("temp");
        let label = match name {
            ".tmp_sessions" => "Thư mục phiên ghi hình tạm (.tmp_sessions)".to_string(),
            ".tmp_editor" => "Thư mục tạm trình chỉnh sửa & proxy (.tmp_editor)".to_string(),
            "streamvault_proxies" => "Cache proxy tạm hệ thống (streamvault_proxies)".to_string(),
            _ => format!("Thư mục tạm ({})", name),
        };
        remove_items.push(UninstallItem {
            id: format!("temp_dir_{}", idx),
            label,
            path: td.to_string_lossy().to_string(),
            total_bytes: bytes,
            exists: true,
            kind: "dir".to_string(),
        });
        script_dirs.push(td.clone());
    }

    // 4. Root StreamVault temp files
    if !temp_files.is_empty() {
        let temp_file_bytes: u64 = temp_files
            .iter()
            .map(|f| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0))
            .sum();
        total_remove_bytes = total_remove_bytes.saturating_add(temp_file_bytes);
        remove_items.push(UninstallItem {
            id: "temp_files".to_string(),
            label: format!("{} file tạm nội bộ của StreamVault trong thư mục video", temp_files.len()),
            path: video_roots
                .first()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            total_bytes: temp_file_bytes,
            exists: true,
            kind: "file".to_string(),
        });
        script_files.extend(temp_files);
    }

    // 5. Shortcuts
    for sc in shortcut_candidates {
        if sc.is_file() {
            let b = std::fs::metadata(&sc).map(|m| m.len()).unwrap_or(0);
            total_remove_bytes = total_remove_bytes.saturating_add(b);
            remove_items.push(UninstallItem {
                id: format!("shortcut_{}", remove_items.len()),
                label: "Biểu tượng lối tắt StreamVault (Desktop / Start Menu)".to_string(),
                path: sc.to_string_lossy().to_string(),
                total_bytes: b,
                exists: true,
                kind: "shortcut".to_string(),
            });
        }
        script_files.push(sc);
    }

    // 6. Autostart registry entries
    remove_items.push(UninstallItem {
        id: "registry_autostart".to_string(),
        label: "Khóa Registry tự khởi động cùng Windows (Run & StartupApproved)".to_string(),
        path: r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run\StreamVault".to_string(),
        total_bytes: 0,
        exists: crate::tools::is_windows_autostart_enabled(),
        kind: "registry".to_string(),
    });

    // 7. Executable / NSIS Uninstaller
    match install_kind {
        InstallKind::Nsis => {
            let u_path = uninstaller_path.as_deref().unwrap_or(current_exe_path);
            let app_bytes = current_exe_path
                .parent()
                .map(|d| scan_dir_bytes(d, 0))
                .unwrap_or(0);
            total_remove_bytes = total_remove_bytes.saturating_add(app_bytes);
            remove_items.push(UninstallItem {
                id: "app_nsis".to_string(),
                label: "Gỡ cài đặt StreamVault (chạy trình gỡ NSIS im lặng)".to_string(),
                path: u_path.to_string_lossy().to_string(),
                total_bytes: app_bytes,
                exists: true,
                kind: "installer".to_string(),
            });
        }
        InstallKind::Portable => {
            let exe_bytes = std::fs::metadata(current_exe_path)
                .map(|m| m.len())
                .unwrap_or(0);
            total_remove_bytes = total_remove_bytes.saturating_add(exe_bytes);
            remove_items.push(UninstallItem {
                id: "app_portable".to_string(),
                label: "Xóa file thực thi StreamVault portable (không xóa thư mục cha)".to_string(),
                path: current_exe_path.to_string_lossy().to_string(),
                total_bytes: exe_bytes,
                exists: current_exe_path.exists(),
                kind: "file".to_string(),
            });
        }
        InstallKind::DevBuild => {}
    }

    // Items explicitly KEPT
    let mut keep_items: Vec<UninstallItem> = video_roots
        .iter()
        .map(|root| UninstallItem {
            id: format!("keep_video_{}", normalize_path_key(root)),
            label: "Thư mục lưu video & các file MP4/MKV đã ghi (bao gồm Edited/)".to_string(),
            path: root.to_string_lossy().to_string(),
            total_bytes: 0,
            exists: root.exists(),
            kind: "dir".to_string(),
        })
        .collect();

    if install_kind == InstallKind::DevBuild {
        keep_items.push(UninstallItem {
            id: "keep_dev_exe".to_string(),
            label: "Thư mục mã nguồn & file exe dev (được giữ nguyên để tránh mất source)".to_string(),
            path: current_exe_path.to_string_lossy().to_string(),
            total_bytes: 0,
            exists: current_exe_path.exists(),
            kind: "file".to_string(),
        });
    }

    let blocker_message = blockers.message();
    let can_proceed = !blockers.has_any();
    let video_dirs_checked = video_roots
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();

    let report = UninstallPreviewReport {
        install_kind,
        current_exe_path: current_exe_path.to_string_lossy().to_string(),
        uninstaller_path: uninstaller_path.as_ref().map(|p| p.to_string_lossy().to_string()),
        remove_items,
        keep_items,
        total_remove_bytes,
        blockers,
        can_proceed,
        blocker_message,
        channel_count,
        video_dirs_checked,
    };

    let script_cfg = UninstallScriptConfig {
        target_pid: std::process::id(),
        install_kind,
        current_exe_path: current_exe_path.to_path_buf(),
        uninstaller_path,
        remove_dirs: script_dirs,
        remove_files: script_files,
        start_menu_dir,
    };

    (report, script_cfg)
}

pub fn spawn_detached_cleanup_script(cfg: &UninstallScriptConfig) -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        const DETACHED_PROCESS: u32 = 0x00000008;

        let script_path =
            std::env::temp_dir().join(format!("streamvault_uninstall_{}.ps1", uuid::Uuid::new_v4()));
        let body = build_cleanup_powershell_script(cfg);

        // Prefix UTF-8 BOM so Windows PowerShell 5.1 parses Vietnamese messages accurately.
        let mut bytes = Vec::with_capacity(3 + body.len());
        bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        bytes.extend_from_slice(body.as_bytes());
        std::fs::write(&script_path, bytes)
            .map_err(|e| format!("Không tạo được script gỡ cài đặt tạm: {}", e))?;

        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&script_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);

        if let Err(e) = cmd.spawn() {
            let _ = std::fs::remove_file(&script_path);
            return Err(format!("Không khởi chạy được tiến trình gỡ cài đặt: {}", e));
        }
        Ok(script_path)
    }

    #[cfg(not(windows))]
    {
        let _ = cfg;
        Err("Tính năng tự gỡ cài đặt chỉ hỗ trợ trên Windows.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_dev_build_nsis_and_portable_install_kinds() {
        let dev_dbg = Path::new(r"D:\repo\src-tauri\target\debug\streamvault.exe");
        assert!(is_dev_build_exe(dev_dbg));
        assert_eq!(detect_install_kind(dev_dbg, None), InstallKind::DevBuild);

        let dev_rel = Path::new(r"D:\repo\src-tauri\target\release\streamvault.exe");
        assert!(is_dev_build_exe(dev_rel));
        assert_eq!(detect_install_kind(dev_rel, None), InstallKind::DevBuild);

        let nsis_exe = Path::new(r"C:\Users\A\AppData\Local\StreamVault\streamvault.exe");
        let nsis_uninst = Path::new(r"C:\Users\A\AppData\Local\StreamVault\uninstall.exe");
        assert_eq!(
            detect_install_kind(nsis_exe, Some(nsis_uninst)),
            InstallKind::Nsis
        );

        let portable = Path::new(r"D:\Apps\StreamVault.exe");
        assert_eq!(detect_install_kind(portable, None), InstallKind::Portable);
    }

    #[test]
    fn matches_only_streamvault_root_temp_files() {
        assert!(is_streamvault_root_temp_file(".my_video.1234abcd.tmp.mp4"));
        assert!(is_streamvault_root_temp_file("part_001.tmp"));
        assert!(is_streamvault_root_temp_file("part_002.tmp.mp4"));
        assert!(is_streamvault_root_temp_file("recording.sv_tmp"));
        assert!(!is_streamvault_root_temp_file("my_download.crdownload"));
        assert!(!is_streamvault_root_temp_file("browser_video.part"));
        assert!(!is_streamvault_root_temp_file("final_video.mp4"));
        assert!(!is_streamvault_root_temp_file("notes.txt"));
    }

    #[test]
    fn collects_and_deduplicates_video_roots() {
        let save = r"C:\Users\Alice\Videos\StreamVault";
        let def = Path::new(r"c:/users/alice/videos/streamvault/");
        let roots = collect_video_roots(save, Some(def));
        #[cfg(windows)]
        assert_eq!(roots.len(), 1);

        let other = Path::new(r"D:\CustomVideos");
        let roots2 = collect_video_roots(save, Some(other));
        assert_eq!(roots2.len(), 2);
    }

    #[test]
    fn escapes_powershell_single_quotes_and_generates_safe_script() {
        assert_eq!(
            escape_ps_single_quoted(r"C:\Users\O'Brien\StreamVault"),
            r"C:\Users\O''Brien\StreamVault"
        );
        assert_eq!(
            escape_ps_single_quoted("John\u{2019}s \u{2018}Clips\u{201A}\u{201B}"),
            "John\u{2019}\u{2019}s \u{2018}\u{2018}Clips\u{201A}\u{201A}\u{201B}\u{201B}"
        );

        let cfg = UninstallScriptConfig {
            target_pid: 4242,
            install_kind: InstallKind::Portable,
            current_exe_path: PathBuf::from(r"C:\Users\O'Brien\Downloads\StreamVault.exe"),
            uninstaller_path: None,
            remove_dirs: vec![
                PathBuf::from(r"C:\Users\O'Brien\AppData\Roaming\com.streamvault.desktop"),
                PathBuf::from(r"D:\Videos\.tmp_sessions"),
            ],
            remove_files: vec![PathBuf::from(r"D:\Videos\.clip.abcd1234.tmp.mp4")],
            start_menu_dir: None,
        };
        let script = build_cleanup_powershell_script(&cfg);
        assert!(script.contains("$targetPid = 4242"));
        assert!(script.contains("$installKind = 'portable'"));
        assert!(script.contains(r"C:\Users\O''Brien\Downloads\StreamVault.exe"));
        assert!(script.contains(r"D:\Videos\.tmp_sessions"));
        assert!(script.contains("StartupApproved\\Run"));
        assert!(script.contains("WScript.Shell"));
        assert!(script.contains("$PSCommandPath"));
        assert!(!script.contains("Downloads'"));
    }

    #[test]
    fn preview_blocks_when_active_work_exists_and_keeps_video_folders() {
        let root = std::env::temp_dir().join(format!("sv_uninst_test_{}", uuid::Uuid::new_v4()));
        let app_data = root.join("appdata");
        let save_dir = root.join("videos");
        let tmp_sess = save_dir.join(".tmp_sessions").join("s1");
        let tmp_edit = save_dir.join(".tmp_editor").join("e1");
        let edited = save_dir.join("Edited");
        std::fs::create_dir_all(&app_data).unwrap();
        std::fs::create_dir_all(&tmp_sess).unwrap();
        std::fs::create_dir_all(&tmp_edit).unwrap();
        std::fs::create_dir_all(&edited).unwrap();
        std::fs::write(app_data.join("streamvault.db"), vec![1u8; 512]).unwrap();
        std::fs::write(tmp_sess.join("seg.ts"), vec![2u8; 1024]).unwrap();
        std::fs::write(tmp_edit.join("chunk.mp4"), vec![3u8; 2048]).unwrap();
        std::fs::write(save_dir.join("good_video.mp4"), vec![4u8; 4096]).unwrap();
        std::fs::write(save_dir.join("other_app.part"), vec![5u8; 256]).unwrap();
        std::fs::write(save_dir.join(".clip.abcd1234.tmp.mp4"), vec![6u8; 300]).unwrap();

        let (blocked_report, _) = build_uninstall_preview(
            &app_data,
            &save_dir.to_string_lossy(),
            None,
            Path::new(r"D:\repo\src-tauri\target\release\streamvault.exe"),
            UninstallActiveBlocker {
                active_recordings: 1,
                finalizing_sessions: 0,
                starting_recordings: 0,
                active_editor_export: true,
                active_analysis: false,
                active_cloud_uploads: false,
                active_vod_downloads: false,
            },
            3,
        );
        assert!(!blocked_report.can_proceed);
        assert!(blocked_report.blocker_message.is_some());
        assert_eq!(blocked_report.install_kind, InstallKind::DevBuild);
        assert_eq!(blocked_report.channel_count, 3);

        let (ok_report, script_cfg) = build_uninstall_preview(
            &app_data,
            &save_dir.to_string_lossy(),
            None,
            Path::new(r"D:\Apps\StreamVault.exe"),
            UninstallActiveBlocker {
                active_recordings: 0,
                finalizing_sessions: 0,
                starting_recordings: 0,
                active_editor_export: false,
                active_analysis: false,
                active_cloud_uploads: false,
                active_vod_downloads: false,
            },
            2,
        );
        assert!(ok_report.can_proceed);
        assert_eq!(ok_report.install_kind, InstallKind::Portable);
        assert!(ok_report.total_remove_bytes >= 512 + 1024 + 2048 + 300);
        // Must NEVER include good_video.mp4, other_app.part, or Edited/ in remove targets
        assert!(!script_cfg
            .remove_files
            .iter()
            .any(|p| p.ends_with("good_video.mp4") || p.ends_with("other_app.part")));
        assert!(!script_cfg.remove_dirs.iter().any(|p| p == &save_dir || p == &edited));
        assert!(script_cfg
            .remove_dirs
            .iter()
            .any(|p| p == &save_dir.join(".tmp_sessions")));
        assert!(script_cfg
            .remove_dirs
            .iter()
            .any(|p| p == &save_dir.join(".tmp_editor")));
        assert!(script_cfg
            .remove_files
            .iter()
            .any(|p| p == &save_dir.join(".clip.abcd1234.tmp.mp4")));

        let _ = std::fs::remove_dir_all(&root);
    }
}
