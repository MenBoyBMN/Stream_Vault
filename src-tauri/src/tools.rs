use crate::models::{
    AppSettings, EngineStatus, NetworkDiagnosticReport, Platform, SiteDiagnosticResult,
    SiteDiagnosticStatus, ToolAutoUpdateStatus,
};
use chrono::Utc;
use futures_util::StreamExt;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use std::time::Instant;
use sysinfo::Disks;
use tokio::io::AsyncWriteExt;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x08000000;
#[cfg(windows)]
pub const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x00004000;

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

pub fn apply_low_priority_no_window_tokio(cmd: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

/// Terminates a spawned process and all of its descendants (e.g., PyInstaller Python workers
/// spawned by `yt-dlp.exe` / `streamlink.exe` on Windows), with bounded timeouts on every wait.
pub async fn kill_process_tree(child: &mut tokio::process::Child) {
    #[cfg(windows)]
    {
        if let Some(pid) = child.id() {
            let mut tk = tokio::process::Command::new("taskkill");
            tk.args(["/F", "/T", "/PID", &pid.to_string()])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true);
            apply_no_window_tokio(&mut tk);
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), tk.status()).await;
        }
    }
    let _ = child.kill().await;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), child.wait()).await;
}

#[cfg(windows)]
mod win_job {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::OnceLock;

    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
    const JOB_OBJECT_LIMIT_BREAKAWAY_OK: u32 = 0x0000_0800;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
    const PROCESS_SET_QUOTA: u32 = 0x0100;
    const PROCESS_TERMINATE: u32 = 0x0001;

    #[repr(C)]
    #[derive(Default)]
    pub struct JobObjectBasicLimitInformation {
        pub per_process_user_time_limit: i64,
        pub per_job_user_time_limit: i64,
        pub limit_flags: u32,
        pub minimum_working_set_size: usize,
        pub maximum_working_set_size: usize,
        pub active_process_limit: u32,
        pub affinity: usize,
        pub priority_class: u32,
        pub scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct IoCounters {
        pub read_operation_count: u64,
        pub write_operation_count: u64,
        pub other_operation_count: u64,
        pub read_transfer_count: u64,
        pub write_transfer_count: u64,
        pub other_transfer_count: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct JobObjectExtendedLimitInformation {
        pub basic_limit_information: JobObjectBasicLimitInformation,
        pub io_info: IoCounters,
        pub process_memory_limit: usize,
        pub job_memory_limit: usize,
        pub peak_process_memory_used: usize,
        pub peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(lp_job_attributes: *mut c_void, lp_name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(
            h_job: *mut c_void,
            job_object_info_class: i32,
            lp_job_object_info: *const c_void,
            cb_job_object_info_length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(h_job: *mut c_void, h_process: *mut c_void) -> i32;
        fn OpenProcess(
            dw_desired_access: u32,
            b_inherit_handle: i32,
            dw_process_id: u32,
        ) -> *mut c_void;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    struct JobHandle(usize);

    pub(crate) fn get_app_job_handle() -> Option<*mut c_void> {
        static APP_JOB: OnceLock<Option<JobHandle>> = OnceLock::new();
        let entry = APP_JOB.get_or_init(|| unsafe {
            let handle = CreateJobObjectW(ptr::null_mut(), ptr::null());
            if handle.is_null() {
                return None;
            }
            let mut info = JobObjectExtendedLimitInformation::default();
            info.basic_limit_information.limit_flags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
            let ok = SetInformationJobObject(
                handle,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                (&info as *const JobObjectExtendedLimitInformation).cast(),
                std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
            );
            if ok == 0 {
                CloseHandle(handle);
                return None;
            }
            Some(JobHandle(handle as usize))
        });
        entry.as_ref().map(|h| h.0 as *mut c_void)
    }

    pub fn assign_pid(pid: u32) -> bool {
        let Some(job) = get_app_job_handle() else {
            return false;
        };
        unsafe {
            let proc_handle = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if proc_handle.is_null() {
                return false;
            }
            let ok = AssignProcessToJobObject(job, proc_handle) != 0;
            CloseHandle(proc_handle);
            ok
        }
    }

    #[cfg(test)]
    pub fn extended_limit_size() -> usize {
        std::mem::size_of::<JobObjectExtendedLimitInformation>()
    }
}

/// Assigns a spawned child PID to StreamVault's Windows Job Object so that even an abrupt
/// app crash or Task Manager termination reaps all child & grandchild worker processes.
pub fn assign_pid_to_app_job(pid: u32) -> bool {
    #[cfg(windows)]
    {
        win_job::assign_pid(pid)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        false
    }
}

pub fn assign_child_to_app_job(child: &tokio::process::Child) {
    if let Some(pid) = child.id() {
        let _ = assign_pid_to_app_job(pid);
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

#[derive(Default, Clone)]
struct VerifiedToolCache {
    ffmpeg: Option<(String, PathBuf, PathBuf)>,
    ytdlp: Option<(String, PathBuf, PathBuf)>,
    streamlink: Option<(String, PathBuf, PathBuf)>,
    ffmpeg_missing: Option<(String, PathBuf, std::time::Instant)>,
    ytdlp_missing: Option<(String, PathBuf, std::time::Instant)>,
    streamlink_missing: Option<(String, PathBuf, std::time::Instant)>,
}

const TOOL_NEGATIVE_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(60);

static VERIFIED_TOOL_CACHE: OnceLock<RwLock<VerifiedToolCache>> = OnceLock::new();

fn verified_tool_cache() -> &'static RwLock<VerifiedToolCache> {
    VERIFIED_TOOL_CACHE.get_or_init(|| RwLock::new(VerifiedToolCache::default()))
}

fn is_usable_binary_file(path: &Path) -> bool {
    path.is_file()
        && std::fs::metadata(path)
            .map(|m| m.len() > 0)
            .unwrap_or(false)
}

fn push_unique_dir(dirs: &mut Vec<PathBuf>, seen: &mut HashSet<String>, dir: PathBuf) {
    let raw = dir.to_string_lossy();
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return;
    }
    let clean = PathBuf::from(trimmed);
    if !clean.is_dir() {
        return;
    }
    #[cfg(windows)]
    let key = clean
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    #[cfg(not(windows))]
    let key = clean
        .to_string_lossy()
        .trim_end_matches('/')
        .to_string();
    if seen.insert(key) {
        dirs.push(clean);
    }
}

#[cfg(windows)]
fn expand_windows_env_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let var_name: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                if !var_name.is_empty() {
                    let resolved = std::env::var(&var_name).ok().or_else(|| {
                        std::env::vars()
                            .find(|(k, _)| k.eq_ignore_ascii_case(&var_name))
                            .map(|(_, v)| v)
                    });
                    if let Some(val) = resolved {
                        out.push_str(&val);
                        i = i + 1 + rel_end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

#[cfg(windows)]
fn read_windows_registry_path_dirs() -> Vec<PathBuf> {
    use winreg::enums::*;
    use winreg::RegKey;

    let mut dirs = Vec::new();
    let sources: [(winreg::HKEY, &str); 2] = [
        (HKEY_CURRENT_USER, r"Environment"),
        (
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
    ];

    for (hive, subkey) in sources {
        let root = RegKey::predef(hive);
        let Ok(key) = root.open_subkey(subkey) else {
            continue;
        };
        let Ok(raw_path): Result<String, _> = key.get_value("Path") else {
            continue;
        };
        let expanded = expand_windows_env_vars(&raw_path);
        for segment in expanded.split(';') {
            let trimmed = segment.trim().trim_matches('"').trim();
            if !trimmed.is_empty() {
                dirs.push(PathBuf::from(trimmed));
            }
        }
    }
    dirs
}

#[cfg(windows)]
fn read_windows_app_paths(exe_names: &[&str]) -> Vec<PathBuf> {
    use winreg::enums::*;
    use winreg::RegKey;

    let mut out = Vec::new();
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let root = RegKey::predef(hive);
        for exe in exe_names {
            let subkey = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}", exe);
            if let Ok(key) = root.open_subkey(&subkey) {
                if let Ok(val) = key.get_value::<String, _>("") {
                    let clean = expand_windows_env_vars(val.trim().trim_matches('"'));
                    if !clean.is_empty() {
                        out.push(PathBuf::from(clean));
                    }
                }
            }
        }
    }
    out
}

#[cfg(windows)]
fn collect_python_scripts_dirs() -> Vec<PathBuf> {
    use winreg::enums::*;
    use winreg::RegKey;

    let mut dirs = Vec::new();
    let mut python_roots = Vec::new();

    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        python_roots.push(PathBuf::from(&local).join("Programs").join("Python"));
        dirs.push(PathBuf::from(&local).join("pipx").join("venvs").join("yt-dlp").join("Scripts"));
        dirs.push(PathBuf::from(&local).join("miniconda3").join("Scripts"));
        dirs.push(PathBuf::from(&local).join("anaconda3").join("Scripts"));
    }
    if let Ok(roaming) = std::env::var("APPDATA") {
        python_roots.push(PathBuf::from(&roaming).join("Python"));
        dirs.push(PathBuf::from(&roaming).join("uv").join("tools").join("yt-dlp").join("Scripts"));
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        dirs.push(PathBuf::from(&profile).join(".local").join("bin"));
        dirs.push(PathBuf::from(&profile).join("miniconda3").join("Scripts"));
        dirs.push(PathBuf::from(&profile).join("anaconda3").join("Scripts"));
        dirs.push(PathBuf::from(&profile).join("miniforge3").join("Scripts"));
    }
    for env_key in ["ProgramFiles", "ProgramFiles(x86)", "ProgramData"] {
        if let Ok(base) = std::env::var(env_key) {
            python_roots.push(PathBuf::from(&base));
            dirs.push(PathBuf::from(&base).join("miniconda3").join("Scripts"));
            dirs.push(PathBuf::from(&base).join("anaconda3").join("Scripts"));
        }
    }

    for root in python_roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with("python") && entry.path().is_dir() {
                dirs.push(entry.path().join("Scripts"));
            }
        }
    }

    let reg_paths: [(winreg::HKEY, &str); 3] = [
        (HKEY_CURRENT_USER, r"SOFTWARE\Python\PythonCore"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Python\PythonCore"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Python\PythonCore"),
    ];
    for (hive, subkey) in reg_paths {
        let root = RegKey::predef(hive);
        let Ok(core) = root.open_subkey(subkey) else {
            continue;
        };
        for ver in core.enum_keys().flatten() {
            if let Ok(install_key) = core.open_subkey(format!(r"{}\InstallPath", ver)) {
                if let Ok(inst_dir) = install_key.get_value::<String, _>("") {
                    let trimmed = inst_dir.trim().trim_matches('"');
                    if !trimmed.is_empty() {
                        dirs.push(PathBuf::from(trimmed).join("Scripts"));
                    }
                }
            }
        }
    }

    dirs
}

#[cfg(windows)]
fn collect_winget_package_binaries(
    packages_dir: &Path,
    pkg_prefixes: &[&str],
    exe_names: &[&str],
) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(packages_dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let pkg_dir = entry.path();
        if !pkg_dir.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !pkg_prefixes.iter().any(|p| dir_name.contains(p)) {
            continue;
        }
        // Check depth 0..=2 inside the matching WinGet package directory
        let mut stack: Vec<(PathBuf, u8)> = vec![(pkg_dir, 0)];
        while let Some((cur, depth)) = stack.pop() {
            for exe in exe_names {
                let direct = cur.join(exe);
                if is_usable_binary_file(&direct) {
                    found.push(direct);
                }
            }
            if depth < 2 {
                if let Ok(sub_entries) = std::fs::read_dir(&cur) {
                    for sub in sub_entries.flatten() {
                        let p = sub.path();
                        if p.is_dir() {
                            stack.push((p, depth + 1));
                        }
                    }
                }
            }
        }
    }
    found
}

fn collect_common_windows_dirs(pkg_name: &str) -> Vec<PathBuf> {
    #[cfg(not(windows))]
    {
        let _ = pkg_name;
        Vec::new()
    }
    #[cfg(windows)]
    {
        let mut dirs = Vec::new();
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(PathBuf::from(&local).join("Microsoft").join("WinGet").join("Links"));
            dirs.push(PathBuf::from(&local).join("Microsoft").join("WindowsApps"));
            dirs.push(PathBuf::from(&local).join(pkg_name));
            dirs.push(PathBuf::from(&local).join(pkg_name).join("bin"));
        }
        if let Ok(roaming) = std::env::var("APPDATA") {
            dirs.push(PathBuf::from(&roaming).join(pkg_name));
        }
        if let Ok(scoop) = std::env::var("SCOOP") {
            dirs.push(PathBuf::from(&scoop).join("shims"));
            dirs.push(PathBuf::from(&scoop).join("apps").join(pkg_name).join("current"));
            dirs.push(PathBuf::from(&scoop).join("apps").join(pkg_name).join("current").join("bin"));
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            dirs.push(PathBuf::from(&profile).join("scoop").join("shims"));
            dirs.push(PathBuf::from(&profile).join("scoop").join("apps").join(pkg_name).join("current"));
            dirs.push(PathBuf::from(&profile).join("scoop").join("apps").join(pkg_name).join("current").join("bin"));
        }
        if let Ok(choco) = std::env::var("ChocolateyInstall") {
            dirs.push(PathBuf::from(&choco).join("bin"));
        }
        if let Ok(pdata) = std::env::var("ProgramData") {
            dirs.push(PathBuf::from(&pdata).join("chocolatey").join("bin"));
            dirs.push(PathBuf::from(&pdata).join("scoop").join("shims"));
        }
        for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(pf) = std::env::var(env_key) {
                dirs.push(PathBuf::from(&pf).join(pkg_name));
                dirs.push(PathBuf::from(&pf).join(pkg_name).join("bin"));
            }
        }
        let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
        for root in [format!("{}\\", sys_drive), "C:\\".to_string()] {
            let r = PathBuf::from(root);
            dirs.push(r.join(pkg_name));
            dirs.push(r.join(pkg_name).join("bin"));
            dirs.push(r.join("tools"));
            dirs.push(r.join("bin"));
        }
        if pkg_name.eq_ignore_ascii_case("yt-dlp") {
            dirs.extend(collect_python_scripts_dirs());
        }
        dirs
    }
}

fn push_unique_candidate(out: &mut Vec<PathBuf>, seen: &mut HashSet<String>, candidate: PathBuf) {
    if !is_usable_binary_file(&candidate) {
        return;
    }
    #[cfg(windows)]
    let key = candidate.to_string_lossy().to_ascii_lowercase();
    #[cfg(not(windows))]
    let key = candidate.to_string_lossy().to_string();
    if seen.insert(key) {
        out.push(candidate);
    }
}

fn collect_tool_candidates(
    override_path: Option<&str>,
    app_data_dir: &Path,
    local_bin_name: &str,
    exe_names: &[&str],
    pkg_name: &str,
    winget_prefixes: &[&str],
    extra_sibling_dirs: &[PathBuf],
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let mut seen_files = HashSet::new();

    if let Some(ov) = override_path {
        let trimmed = ov.trim().trim_matches('"');
        if !trimmed.is_empty() {
            push_unique_candidate(&mut candidates, &mut seen_files, PathBuf::from(trimmed));
        }
    }

    push_unique_candidate(
        &mut candidates,
        &mut seen_files,
        app_data_dir.join("tools").join(local_bin_name),
    );

    let mut search_dirs = Vec::new();
    let mut seen_dirs = HashSet::new();

    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(exe_dir) = cur_exe.parent() {
            push_unique_dir(&mut search_dirs, &mut seen_dirs, exe_dir.to_path_buf());
            push_unique_dir(&mut search_dirs, &mut seen_dirs, exe_dir.join("tools"));
            push_unique_dir(&mut search_dirs, &mut seen_dirs, exe_dir.join("bin"));
        }
    }

    for dir in extra_sibling_dirs {
        push_unique_dir(&mut search_dirs, &mut seen_dirs, dir.clone());
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            push_unique_dir(&mut search_dirs, &mut seen_dirs, dir);
        }
    }

    #[cfg(windows)]
    {
        for dir in read_windows_registry_path_dirs() {
            push_unique_dir(&mut search_dirs, &mut seen_dirs, dir);
        }
    }

    for dir in collect_common_windows_dirs(pkg_name) {
        push_unique_dir(&mut search_dirs, &mut seen_dirs, dir);
    }

    for dir in &search_dirs {
        for name in exe_names {
            push_unique_candidate(&mut candidates, &mut seen_files, dir.join(name));
        }
    }

    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let pkg_root = PathBuf::from(local).join("Microsoft").join("WinGet").join("Packages");
            for bin in collect_winget_package_binaries(&pkg_root, winget_prefixes, exe_names) {
                push_unique_candidate(&mut candidates, &mut seen_files, bin);
            }
        }
        for bin in read_windows_app_paths(exe_names) {
            push_unique_candidate(&mut candidates, &mut seen_files, bin);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = winget_prefixes;
    }

    candidates
}

fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            push_unique_dir(&mut dirs, &mut seen, dir);
        }
    }
    #[cfg(windows)]
    {
        for dir in read_windows_registry_path_dirs() {
            push_unique_dir(&mut dirs, &mut seen, dir);
        }
    }
    for dir in dirs {
        for name in names {
            let candidate = dir.join(name);
            if is_usable_binary_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn override_key(ov: Option<&str>) -> String {
    ov.map(str::trim).unwrap_or("").to_ascii_lowercase()
}

pub fn resolve_ffmpeg_path(settings: &AppSettings, app_data_dir: &Path) -> Option<PathBuf> {
    if let Some(ref ov) = settings.ffmpeg_path_override {
        let trimmed = ov.trim().trim_matches('"');
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if is_usable_binary_file(&p) {
                return Some(p);
            }
        }
    }
    let ov_key = override_key(settings.ffmpeg_path_override.as_deref());
    if let Ok(guard) = verified_tool_cache().read() {
        if let Some((ref k, ref cached_app_dir, ref p)) = guard.ffmpeg {
            if *k == ov_key && cached_app_dir == app_data_dir && is_usable_binary_file(p) {
                return Some(p.clone());
            }
        }
        if let Some((ref k, ref cached_app_dir, ts)) = guard.ffmpeg_missing {
            if *k == ov_key && cached_app_dir == app_data_dir && ts.elapsed() < TOOL_NEGATIVE_CACHE_TTL {
                return None;
            }
        }
    }
    #[cfg(windows)]
    let exe_names = ["ffmpeg.exe"];
    #[cfg(not(windows))]
    let exe_names = ["ffmpeg", "ffmpeg.exe"];

    let found = collect_tool_candidates(
        settings.ffmpeg_path_override.as_deref(),
        app_data_dir,
        "ffmpeg.exe",
        &exe_names,
        "ffmpeg",
        &["ffmpeg", "gyan.ffmpeg", "btbn.ffmpeg"],
        &[],
    )
    .into_iter()
    .next();
    if found.is_none() {
        if let Ok(mut guard) = verified_tool_cache().write() {
            guard.ffmpeg_missing = Some((ov_key, app_data_dir.to_path_buf(), std::time::Instant::now()));
        }
    }
    found
}

pub fn resolve_ytdlp_path(settings: &AppSettings, app_data_dir: &Path) -> Option<PathBuf> {
    if let Some(ref ov) = settings.ytdlp_path_override {
        let trimmed = ov.trim().trim_matches('"');
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if is_usable_binary_file(&p) {
                return Some(p);
            }
        }
    }
    let ov_key = override_key(settings.ytdlp_path_override.as_deref());
    if let Ok(guard) = verified_tool_cache().read() {
        if let Some((ref k, ref cached_app_dir, ref p)) = guard.ytdlp {
            if *k == ov_key && cached_app_dir == app_data_dir && is_usable_binary_file(p) {
                return Some(p.clone());
            }
        }
        if let Some((ref k, ref cached_app_dir, ts)) = guard.ytdlp_missing {
            if *k == ov_key && cached_app_dir == app_data_dir && ts.elapsed() < TOOL_NEGATIVE_CACHE_TTL {
                return None;
            }
        }
    }
    let mut sibling_dirs = Vec::new();
    if let Some(ref fov) = settings.ffmpeg_path_override {
        if let Some(parent) = Path::new(fov.trim()).parent() {
            sibling_dirs.push(parent.to_path_buf());
        }
    }
    #[cfg(windows)]
    let exe_names = ["yt-dlp.exe", "yt-dlp_x86.exe"];
    #[cfg(not(windows))]
    let exe_names = ["yt-dlp", "yt-dlp.exe"];

    let found = collect_tool_candidates(
        settings.ytdlp_path_override.as_deref(),
        app_data_dir,
        "yt-dlp.exe",
        &exe_names,
        "yt-dlp",
        &["yt-dlp", "yt_dlp"],
        &sibling_dirs,
    )
    .into_iter()
    .next();
    if found.is_none() {
        if let Ok(mut guard) = verified_tool_cache().write() {
            guard.ytdlp_missing = Some((ov_key, app_data_dir.to_path_buf(), std::time::Instant::now()));
        }
    }
    found
}

pub fn resolve_streamlink_path(settings: &AppSettings, app_data_dir: &Path) -> Option<PathBuf> {
    if let Some(ref ov) = settings.streamlink_path_override {
        let trimmed = ov.trim().trim_matches('"');
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if is_usable_binary_file(&p) {
                return Some(p);
            }
        }
    }
    let ov_key = override_key(settings.streamlink_path_override.as_deref());
    if let Ok(guard) = verified_tool_cache().read() {
        if let Some((ref k, ref cached_app_dir, ref p)) = guard.streamlink {
            if *k == ov_key && cached_app_dir == app_data_dir && is_usable_binary_file(p) {
                return Some(p.clone());
            }
        }
        if let Some((ref k, ref cached_app_dir, ts)) = guard.streamlink_missing {
            if *k == ov_key && cached_app_dir == app_data_dir && ts.elapsed() < TOOL_NEGATIVE_CACHE_TTL {
                return None;
            }
        }
    }
    #[cfg(windows)]
    let exe_names = ["streamlink.exe"];
    #[cfg(not(windows))]
    let exe_names = ["streamlink", "streamlink.exe"];

    let found = collect_tool_candidates(
        settings.streamlink_path_override.as_deref(),
        app_data_dir,
        "streamlink.exe",
        &exe_names,
        "streamlink",
        &["streamlink"],
        &[],
    )
    .into_iter()
    .next();
    if found.is_none() {
        if let Ok(mut guard) = verified_tool_cache().write() {
            guard.streamlink_missing = Some((ov_key, app_data_dir.to_path_buf(), std::time::Instant::now()));
        }
    }
    found
}

pub fn resolve_ffprobe_path_from_ffmpeg(ffmpeg_path: &Path) -> Option<PathBuf> {
    if let Some(parent) = ffmpeg_path.parent() {
        for name in ["ffprobe.exe", "ffprobe"] {
            let candidate = parent.join(name);
            if is_usable_binary_file(&candidate) {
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

async fn get_binary_first_line(bin: &Path, arg: &str, timeout_secs: u64) -> Option<String> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.arg(arg).kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);
    let output = tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().next().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if line.is_some() {
        return line;
    }
    let err_text = String::from_utf8_lossy(&output.stderr);
    err_text.lines().next().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

async fn resolve_and_verify_tool(
    tool_label: &str,
    candidates: Vec<PathBuf>,
    arg: &str,
    timeout_secs: u64,
) -> (Option<PathBuf>, Option<String>) {
    let mut first_found: Option<PathBuf> = None;
    for candidate in candidates.into_iter().take(8) {
        if first_found.is_none() {
            first_found = Some(candidate.clone());
        }
        if let Some(ver) = get_binary_first_line(&candidate, arg, timeout_secs).await {
            crate::logger::info(&format!(
                "Tool '{}' ready: {} ({})",
                tool_label,
                candidate.display(),
                ver
            ));
            return (Some(candidate), Some(ver));
        }
        crate::logger::warn(&format!(
            "Tool '{}' candidate failed version check: {}",
            tool_label,
            candidate.display()
        ));
    }
    (first_found, None)
}

fn normalize_path_for_mount_match(raw: &str) -> String {
    let mut s = raw.trim().replace('/', "\\");
    if let Some(stripped) = s.strip_prefix("\\\\?\\") {
        s = stripped.to_string();
    }
    s.to_ascii_lowercase()
}

pub fn query_disk_space(save_dir: &str) -> (u64, u64) {
    let disks = Disks::new_with_refreshed_list();
    let target_norm = normalize_path_for_mount_match(save_dir);

    let mut best_match_len = 0usize;
    let mut best_free = 0u64;
    let mut best_total = 0u64;

    for disk in disks.list() {
        let mount = normalize_path_for_mount_match(&disk.mount_point().to_string_lossy());
        if mount.is_empty() {
            continue;
        }
        let boundary_ok = mount.ends_with('\\')
            || target_norm.len() == mount.len()
            || target_norm.as_bytes().get(mount.len()) == Some(&b'\\');
        if target_norm.starts_with(&mount) && boundary_ok && mount.len() >= best_match_len {
            best_match_len = mount.len();
            best_free = disk.available_space();
            best_total = disk.total_space();
        }
    }

    // Do NOT silently fall back to C:\ for unmounted drives or UNC paths.
    if best_match_len == 0 {
        return (0, 0);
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
    #[cfg(windows)]
    let (ffmpeg_names, ytdlp_names, streamlink_names) = (
        ["ffmpeg.exe"].as_slice(),
        ["yt-dlp.exe", "yt-dlp_x86.exe"].as_slice(),
        ["streamlink.exe"].as_slice(),
    );
    #[cfg(not(windows))]
    let (ffmpeg_names, ytdlp_names, streamlink_names) = (
        ["ffmpeg", "ffmpeg.exe"].as_slice(),
        ["yt-dlp", "yt-dlp.exe"].as_slice(),
        ["streamlink", "streamlink.exe"].as_slice(),
    );

    let ffmpeg_candidates = collect_tool_candidates(
        settings.ffmpeg_path_override.as_deref(),
        app_data_dir,
        "ffmpeg.exe",
        ffmpeg_names,
        "ffmpeg",
        &["ffmpeg", "gyan.ffmpeg", "btbn.ffmpeg"],
        &[],
    );
    let mut sibling_dirs: Vec<PathBuf> = Vec::new();
    for p in &ffmpeg_candidates {
        if let Some(parent) = p.parent() {
            if !sibling_dirs.iter().any(|d| d == parent) {
                sibling_dirs.push(parent.to_path_buf());
            }
        }
    }
    let ytdlp_candidates = collect_tool_candidates(
        settings.ytdlp_path_override.as_deref(),
        app_data_dir,
        "yt-dlp.exe",
        ytdlp_names,
        "yt-dlp",
        &["yt-dlp", "yt_dlp"],
        &sibling_dirs,
    );
    let streamlink_candidates = collect_tool_candidates(
        settings.streamlink_path_override.as_deref(),
        app_data_dir,
        "streamlink.exe",
        streamlink_names,
        "streamlink",
        &["streamlink"],
        &sibling_dirs,
    );

    let save_dir_owned = settings.save_dir.clone();
    let scratch_active = settings.has_distinct_scratch_dir();
    let scratch_dir_owned = settings.effective_scratch_dir().to_string();
    let (
        (ffmpeg_path, ffmpeg_version),
        (ytdlp_path, ytdlp_version),
        (streamlink_path, streamlink_version),
        (disk_free_bytes, disk_total_bytes),
        (scratch_disk_free_bytes, scratch_disk_total_bytes),
        save_dir_used_bytes,
    ) = tokio::join!(
        resolve_and_verify_tool("ffmpeg", ffmpeg_candidates, "-version", 10),
        resolve_and_verify_tool("yt-dlp", ytdlp_candidates, "--version", 15),
        resolve_and_verify_tool("streamlink", streamlink_candidates, "--version", 15),
        query_disk_space_async(&save_dir_owned),
        async {
            if scratch_active {
                query_disk_space_async(&scratch_dir_owned).await
            } else {
                (0, 0)
            }
        },
        query_save_dir_video_bytes_async(&save_dir_owned),
    );

    if let Ok(mut guard) = verified_tool_cache().write() {
        let app_dir_buf = app_data_dir.to_path_buf();
        guard.ffmpeg = ffmpeg_path
            .as_ref()
            .filter(|_| ffmpeg_version.is_some())
            .map(|p| {
                (
                    override_key(settings.ffmpeg_path_override.as_deref()),
                    app_dir_buf.clone(),
                    p.clone(),
                )
            });
        guard.ytdlp = ytdlp_path
            .as_ref()
            .filter(|_| ytdlp_version.is_some())
            .map(|p| {
                (
                    override_key(settings.ytdlp_path_override.as_deref()),
                    app_dir_buf.clone(),
                    p.clone(),
                )
            });
        guard.streamlink = streamlink_path
            .as_ref()
            .filter(|_| streamlink_version.is_some())
            .map(|p| {
                (
                    override_key(settings.streamlink_path_override.as_deref()),
                    app_dir_buf,
                    p.clone(),
                )
            });
    }

    let ffprobe_available = ffmpeg_path
        .as_ref()
        .and_then(|p| resolve_ffprobe_path_from_ffmpeg(p))
        .is_some();

    let ffmpeg_short_version = ffmpeg_version
        .as_deref()
        .and_then(parse_ffmpeg_short_version);
    let ffmpeg_managed = is_app_managed_tool(
        ffmpeg_path.as_deref(),
        settings.ffmpeg_path_override.as_deref(),
        app_data_dir,
        "ffmpeg.exe",
    );
    let ytdlp_managed = is_app_managed_tool(
        ytdlp_path.as_deref(),
        settings.ytdlp_path_override.as_deref(),
        app_data_dir,
        "yt-dlp.exe",
    );

    EngineStatus {
        ffmpeg_available: ffmpeg_path.is_some() && ffmpeg_version.is_some(),
        ffmpeg_path: ffmpeg_path.map(|p| p.to_string_lossy().to_string()),
        ffmpeg_version,
        ffmpeg_short_version,
        ffmpeg_managed,
        ffprobe_available,
        ytdlp_available: ytdlp_path.is_some() && ytdlp_version.is_some(),
        ytdlp_path: ytdlp_path.map(|p| p.to_string_lossy().to_string()),
        ytdlp_version,
        ytdlp_managed,
        streamlink_available: streamlink_path.is_some() && streamlink_version.is_some(),
        streamlink_path: streamlink_path.map(|p| p.to_string_lossy().to_string()),
        streamlink_version,
        disk_free_bytes,
        disk_total_bytes,
        scratch_disk_free_bytes,
        scratch_disk_total_bytes,
        scratch_dir_active: scratch_active,
        save_dir_used_bytes,
        tool_auto_update: ToolAutoUpdateStatus::default(),
    }
}

fn normalize_tool_path_for_compare(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim().trim_matches('"');
    let without_unc = if let Some(rest) = trimmed.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = trimmed.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        trimmed.to_string()
    };
    #[cfg(windows)]
    {
        without_unc
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        without_unc.trim_end_matches('/').to_string()
    }
}

pub fn is_app_managed_tool(
    resolved_path: Option<&Path>,
    override_path: Option<&str>,
    app_data_dir: &Path,
    expected_filename: &str,
) -> bool {
    if override_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some()
    {
        return false;
    }
    let Some(resolved) = resolved_path else {
        return false;
    };
    let expected = app_data_dir.join("tools").join(expected_filename);
    normalize_tool_path_for_compare(resolved) == normalize_tool_path_for_compare(&expected)
}

pub fn parse_ffmpeg_short_version(raw: &str) -> Option<String> {
    static RE_SEMVER: OnceLock<Regex> = OnceLock::new();
    static RE_DATE: OnceLock<Regex> = OnceLock::new();

    let first_line = raw.lines().next()?.trim();
    let lower = first_line.to_ascii_lowercase();
    let idx = lower.find("ffmpeg version")?;
    let rest = first_line[idx + "ffmpeg version".len()..].trim_start();
    let token = rest.split_whitespace().next()?.trim();
    if token.is_empty() {
        return None;
    }

    let cleaned = if token.starts_with(['n', 'N'])
        && token.as_bytes().get(1).is_some_and(|b| b.is_ascii_digit())
    {
        &token[1..]
    } else {
        token
    };

    let semver_re =
        RE_SEMVER.get_or_init(|| Regex::new(r"^(\d+\.\d+(?:\.\d+)?)").expect("valid semver regex"));
    if let Some(caps) = semver_re.captures(cleaned) {
        return caps.get(1).map(|m| m.as_str().to_string());
    }

    let date_re =
        RE_DATE.get_or_init(|| Regex::new(r"^(\d{4}-\d{2}-\d{2})").expect("valid date regex"));
    if let Some(caps) = date_re.captures(cleaned) {
        return caps.get(1).map(|m| m.as_str().to_string());
    }

    None
}

fn parse_numeric_release_version(raw: &str) -> Option<Vec<u64>> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s.starts_with(['v', 'V', 'n', 'N'])
        && s.as_bytes().get(1).is_some_and(|b| b.is_ascii_digit())
    {
        s = &s[1..];
    }
    if s.contains('-') || s.contains('_') {
        return None;
    }
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() < 2 {
        return None;
    }
    let mut nums = Vec::with_capacity(parts.len());
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        nums.push(part.parse::<u64>().ok()?);
    }
    Some(nums)
}

pub fn compare_tool_versions(local: &str, remote: &str) -> Option<Ordering> {
    let a = parse_numeric_release_version(local)?;
    let b = parse_numeric_release_version(remote)?;
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let av = *a.get(i).unwrap_or(&0);
        let bv = *b.get(i).unwrap_or(&0);
        match av.cmp(&bv) {
            Ordering::Equal => continue,
            ord => return Some(ord),
        }
    }
    Some(Ordering::Equal)
}

fn extract_release_tag_from_location(location: &str) -> Option<String> {
    let marker = "/releases/tag/";
    let idx = location.find(marker)?;
    let after = &location[idx + marker.len()..];
    let tag = after
        .split(['/', '?', '#'])
        .next()?
        .trim();
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_string())
    }
}

fn parse_standalone_sha256(text: &str) -> Option<String> {
    let token = text.split_whitespace().next()?.trim().trim_start_matches('*');
    if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

fn build_tool_http_client_with_redirect(
    proxy_url: Option<&str>,
    read_timeout_secs: u64,
    redirect_policy: reqwest::redirect::Policy,
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .user_agent("StreamVault/0.1")
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(read_timeout_secs))
        .redirect(redirect_policy);
    if let Some(p) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        let proxy = reqwest::Proxy::all(p)
            .map_err(|e| format!("Cấu hình Proxy không hợp lệ: {}", e))?;
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|e| format!("Lỗi khởi tạo HTTP client: {}", e))
}

pub async fn fetch_latest_ytdlp_version(proxy_url: Option<&str>) -> Result<String, String> {
    let latest_url = "https://github.com/yt-dlp/yt-dlp/releases/latest";
    let mut errs: Vec<String> = Vec::new();

    // 1. Lightweight HEAD without following redirects (avoids GitHub REST API rate limits)
    if let Ok(client) =
        build_tool_http_client_with_redirect(proxy_url, 15, reqwest::redirect::Policy::none())
    {
        match tokio::time::timeout(
            std::time::Duration::from_secs(15),
            client.head(latest_url).send(),
        )
        .await
        {
            Ok(Ok(resp)) => {
                if let Some(loc) = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                {
                    if let Some(tag) = extract_release_tag_from_location(loc) {
                        return Ok(tag);
                    }
                }
                errs.push(format!("HEAD: không tìm thấy tag (HTTP {})", resp.status()));
            }
            Ok(Err(e)) => {
                errs.push(format!("HEAD: {}", e));
            }
            Err(_) => {
                errs.push("HEAD: quá thời gian".to_string());
            }
        }
    }

    // 2. Fallback: GET following redirects and inspect final URL path
    if let Ok(client) = build_tool_http_client(proxy_url, 15) {
        match tokio::time::timeout(
            std::time::Duration::from_secs(15),
            client.get(latest_url).send(),
        )
        .await
        {
            Ok(Ok(resp)) => {
                if let Some(tag) = extract_release_tag_from_location(resp.url().path()) {
                    return Ok(tag);
                }
                errs.push(format!(
                    "GET: URL cuối không chứa tag (HTTP {})",
                    resp.status()
                ));
            }
            Ok(Err(e)) => {
                errs.push(format!("GET: {}", e));
            }
            Err(_) => {
                errs.push("GET: quá thời gian".to_string());
            }
        }

        // 3. Fallback: GitHub REST API JSON tag_name
        let api_url = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
        match tokio::time::timeout(
            std::time::Duration::from_secs(15),
            client.get(api_url).send(),
        )
        .await
        {
            Ok(Ok(resp)) if resp.status().is_success() => {
                if let Ok(text) = resp.text().await {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                        if let Some(tag) = val
                            .get("tag_name")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            return Ok(tag.to_string());
                        }
                    }
                }
                errs.push("GitHub API: không có tag_name hợp lệ".to_string());
            }
            Ok(Ok(resp)) => {
                errs.push(format!("GitHub API: HTTP {}", resp.status()));
            }
            Ok(Err(e)) => {
                errs.push(format!("GitHub API: {}", e));
            }
            Err(_) => {
                errs.push("GitHub API: quá thời gian".to_string());
            }
        }
    }

    Err(if errs.is_empty() {
        "Không kiểm tra được phiên bản mới của yt-dlp".to_string()
    } else {
        errs.join("; ")
    })
}

pub async fn fetch_latest_ffmpeg_version(proxy_url: Option<&str>) -> Result<String, String> {
    let url = "https://www.gyan.dev/ffmpeg/builds/release-version";
    let client = build_tool_http_client(proxy_url, 15)?;
    let resp = tokio::time::timeout(std::time::Duration::from_secs(15), client.get(url).send())
        .await
        .map_err(|_| "Quá thời gian kiểm tra phiên bản FFmpeg".to_string())?
        .map_err(|e| format!("Không kiểm tra được phiên bản FFmpeg: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Máy chủ phiên bản FFmpeg trả về mã {}",
            resp.status()
        ));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Không đọc được phiên bản FFmpeg: {}", e))?;
    let ver = text.trim().to_string();
    if parse_numeric_release_version(&ver).is_none() {
        return Err(format!("Phiên bản FFmpeg từ xa không hợp lệ: '{}'", ver));
    }
    Ok(ver)
}

pub(crate) fn parse_sha256_for_filename(sums_text: &str, filename: &str) -> Option<String> {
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
        let name = name_raw.trim_start_matches('*').trim_start_matches("./");
        if name.eq_ignore_ascii_case(filename)
            && hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn build_tool_http_client(
    proxy_url: Option<&str>,
    read_timeout_secs: u64,
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .user_agent("StreamVault/0.1")
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(read_timeout_secs));
    if let Some(p) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        let proxy = reqwest::Proxy::all(p)
            .map_err(|e| format!("Cấu hình Proxy không hợp lệ: {}", e))?;
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|e| format!("Lỗi khởi tạo HTTP client: {}", e))
}

async fn rename_tool_with_retry(from: &Path, to: &Path) -> Result<(), String> {
    let mut last_err = None;
    for attempt in 0..5u32 {
        match tokio::fs::rename(from, to).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 4 {
                    tokio::time::sleep(std::time::Duration::from_millis(120 * (attempt + 1) as u64))
                        .await;
                }
            }
        }
    }
    Err(last_err
        .map(|e| e.to_string())
        .unwrap_or_else(|| "rename failed".to_string()))
}

pub(crate) fn is_ipv6_proxy_url(proxy_url: Option<&str>) -> bool {
    proxy_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|p| reqwest::Url::parse(p).ok())
        .and_then(|u| u.host_str().map(|h| h.starts_with('[') || h.contains(':')))
        .unwrap_or(false)
}

fn invalidate_verified_tool_cache(clear_ffmpeg: bool, clear_ytdlp: bool) {
    if let Ok(mut guard) = verified_tool_cache().write() {
        if clear_ffmpeg {
            guard.ffmpeg = None;
            guard.ffmpeg_missing = None;
        }
        if clear_ytdlp {
            guard.ytdlp = None;
            guard.ytdlp_missing = None;
        }
        guard.streamlink_missing = None;
    }
}

pub async fn download_or_update_ytdlp(
    app_data_dir: &Path,
    proxy_url: Option<&str>,
) -> Result<String, String> {
    static YTDLP_DL_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    let _dl_guard = YTDLP_DL_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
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
    let client = build_tool_http_client(proxy_url, 30)?;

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

    // 4. Safe backup-and-swap replacement with Windows lock retries
    let had_existing = target_exe.exists();
    if had_existing {
        let _ = tokio::fs::remove_file(&bak_exe).await;
        if let Err(e) = rename_tool_with_retry(&target_exe, &bak_exe).await {
            let _ = tokio::fs::remove_file(&tmp_exe).await;
            return Err(format!("Không sao lưu được yt-dlp.exe cũ: {}", e));
        }
    }
    if let Err(e) = rename_tool_with_retry(&tmp_exe, &target_exe).await {
        let _ = tokio::fs::remove_file(&tmp_exe).await;
        if had_existing && bak_exe.exists() {
            let _ = rename_tool_with_retry(&bak_exe, &target_exe).await;
        }
        return Err(format!("Không thay thế được yt-dlp.exe: {}", e));
    }
    if had_existing {
        let _ = tokio::fs::remove_file(&bak_exe).await;
    }

    invalidate_verified_tool_cache(false, true);

    let ver = get_binary_first_line(&target_exe, "--version", 25)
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
        rename_tool_with_retry(dst, &bak)
            .await
            .map_err(|e| format!("Không sao lưu được {}: {}", dst.display(), e))?;
    }
    let stage = dst.with_extension("exe.stage");
    let _ = tokio::fs::remove_file(&stage).await;
    if let Err(e) = tokio::fs::copy(src, &stage).await {
        if had_existing && bak.exists() {
            let _ = rename_tool_with_retry(&bak, dst).await;
        }
        return Err(format!("Không sao chép được {}: {}", dst.display(), e));
    }
    if let Err(e) = rename_tool_with_retry(&stage, dst).await {
        let _ = tokio::fs::remove_file(&stage).await;
        if had_existing && bak.exists() {
            let _ = rename_tool_with_retry(&bak, dst).await;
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
    static FFMPEG_DL_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    let _dl_guard = FFMPEG_DL_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let tools_dir = app_data_dir.join("tools");
    tokio::fs::create_dir_all(&tools_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục tools: {}", e))?;

    // Windows PowerShell 5.1 Expand-Archive strictly requires a `.zip` extension.
    let tmp_zip = tools_dir.join("ffmpeg_download.tmp.zip");
    let extract_dir = tools_dir.join(format!("_ffmpeg_extract_{}", uuid::Uuid::new_v4()));
    let _ = tokio::fs::remove_file(&tmp_zip).await;
    let _ = tokio::fs::remove_dir_all(&extract_dir).await;

    let client = build_tool_http_client(proxy_url, 30)?;
    let sources: [(&str, &str, Option<&str>); 2] = [
        (
            "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
            "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip.sha256",
            None,
        ),
        (
            "https://github.com/BtbN/FFmpeg-Builds/releases/latest/download/ffmpeg-master-latest-win64-gpl.zip",
            "https://github.com/BtbN/FFmpeg-Builds/releases/latest/download/checksums.sha256",
            Some("ffmpeg-master-latest-win64-gpl.zip"),
        ),
    ];

    let mut downloaded = false;
    let mut last_err = String::new();
    for (url, sha_url, manifest_filename) in sources {
        crate::logger::info(&format!("Downloading FFmpeg archive from {}", url));

        // Fail closed: require a verified SHA-256 digest before downloading/installing any binary.
        let expected_sha256 = match tokio::time::timeout(
            std::time::Duration::from_secs(15),
            client.get(sha_url).send(),
        )
        .await
        {
            Ok(Ok(sha_resp)) if sha_resp.status().is_success() => match sha_resp.text().await {
                Ok(txt) => {
                    let parsed = match manifest_filename {
                        Some(fname) => parse_sha256_for_filename(&txt, fname),
                        None => parse_standalone_sha256(&txt),
                    };
                    if parsed.is_none() {
                        last_err = format!(
                            "Không phân tích được chữ ký SHA-256 FFmpeg từ {} — bỏ qua nguồn này để bảo đảm an toàn.",
                            sha_url
                        );
                        crate::logger::warn(&last_err);
                        continue;
                    }
                    parsed
                }
                Err(e) => {
                    last_err = format!("Lỗi đọc SHA-256 FFmpeg từ {}: {}", sha_url, e);
                    crate::logger::warn(&last_err);
                    continue;
                }
            },
            Ok(Ok(sha_resp)) => {
                last_err = format!(
                    "Nguồn SHA-256 FFmpeg {} trả HTTP {} — bỏ qua nguồn này.",
                    sha_url,
                    sha_resp.status()
                );
                crate::logger::warn(&last_err);
                continue;
            }
            Ok(Err(e)) => {
                last_err = format!("Không tải được SHA-256 FFmpeg từ {}: {}", sha_url, e);
                crate::logger::warn(&last_err);
                continue;
            }
            Err(_) => {
                last_err = format!("Hết thời gian tải SHA-256 FFmpeg từ {}.", sha_url);
                crate::logger::warn(&last_err);
                continue;
            }
        };

        match client.get(url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let mut file = tokio::fs::File::create(&tmp_zip)
                    .await
                    .map_err(|e| format!("Không tạo được file zip tạm: {}", e))?;
                let mut hasher = Sha256::new();
                let mut stream = resp.bytes_stream();
                let mut write_failed: Option<String> = None;
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(data) => {
                            hasher.update(&data);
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
                if let Some(ref expected) = expected_sha256 {
                    let actual: String = hasher
                        .finalize()
                        .iter()
                        .map(|b| format!("{:02x}", b))
                        .collect();
                    if actual != *expected {
                        let _ = tokio::fs::remove_file(&tmp_zip).await;
                        last_err = format!(
                            "Kiểm tra SHA-256 của gói FFmpeg thất bại (kỳ vọng {}, thực tế {}).",
                            expected, actual
                        );
                        crate::logger::warn(&last_err);
                        continue;
                    }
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
            "Add-Type -AssemblyName System.IO.Compression.FileSystem; $zip = [System.IO.Compression.ZipFile]::OpenRead('{zip}'); try {{ $dest = [System.IO.Path]::GetFullPath('{dest}') + [System.IO.Path]::DirectorySeparatorChar; foreach ($e in $zip.Entries) {{ $target = [System.IO.Path]::GetFullPath((Join-Path $dest $e.FullName)); if (-not $target.StartsWith($dest, [System.StringComparison]::OrdinalIgnoreCase)) {{ throw 'Zip Slip detected: ' + $e.FullName }}; if ([string]::IsNullOrEmpty($e.Name)) {{ New-Item -ItemType Directory -Path $target -Force | Out-Null }} else {{ $parent = Split-Path -Parent $target; if (-not (Test-Path $parent)) {{ New-Item -ItemType Directory -Path $parent -Force | Out-Null }}; [System.IO.Compression.ZipFileExtensions]::ExtractToFile($e, $target, $true) }} }} }} finally {{ $zip.Dispose() }}",
            zip = tmp_zip.to_string_lossy().replace('\'', "''"),
            dest = extract_dir.to_string_lossy().replace('\'', "''")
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
        if let Err(e) = install_extracted_binary(&src_ffprobe, &target_ffprobe).await {
            crate::logger::warn(&format!("Failed to install ffprobe.exe alongside ffmpeg: {}", e));
            let _ = tokio::fs::remove_dir_all(&extract_dir).await;
            return Err(format!("Đã cài ffmpeg.exe nhưng lỗi cài ffprobe.exe: {}", e));
        }
    }

    let _ = tokio::fs::remove_dir_all(&extract_dir).await;

    invalidate_verified_tool_cache(true, false);

    let ver = get_binary_first_line(&target_ffmpeg, "-version", 15)
        .await
        .ok_or_else(|| "Đã tải FFmpeg xong nhưng không chạy kiểm tra được ffmpeg.exe".to_string())?;

    crate::logger::info(&format!("Installed FFmpeg successfully: {}", ver));
    Ok(ver)
}

fn classify_diagnostic_http_response(code: u16) -> (SiteDiagnosticStatus, String) {
    if code < 400 {
        (
            SiteDiagnosticStatus::Ok,
            format!("Kết nối thông suốt (HTTP {})", code),
        )
    } else if matches!(code, 403 | 406 | 418 | 429 | 503) {
        (
            SiteDiagnosticStatus::Ok,
            format!(
                "Kết nối máy chủ OK (HTTP {} — lớp chống bot/WAF, yt-dlp impersonate sẽ xử lý)",
                code
            ),
        )
    } else if code == 451 {
        (
            SiteDiagnosticStatus::HttpError,
            "Máy chủ trả về HTTP 451 (giới hạn khu vực/pháp lý)".to_string(),
        )
    } else {
        (
            SiteDiagnosticStatus::HttpError,
            format!("Máy chủ trả về HTTP {}", code),
        )
    }
}

fn classify_diagnostic_network_error(raw: &str, has_proxy: bool) -> (SiteDiagnosticStatus, String) {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("proxy")
        || (has_proxy
            && (lower.contains("connection refused")
                || lower.contains("actively refused")
                || lower.contains("connect error")
                || lower.contains("reset")))
    {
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
            "Bị chặn DNS (nhà mạng không phân giải tên miền — hãy bật WARP/VPN hoặc nhập Proxy chuyên dụng)".to_string(),
        )
    } else {
        (
            SiteDiagnosticStatus::SniOrTimeout,
            format!("Bị ngắt/chặn kết nối TLS/SNI hoặc quá thời gian ({})", raw),
        )
    }
}

fn build_diagnostic_summary(
    results: &[SiteDiagnosticResult],
    effective_proxy: Option<&str>,
) -> String {
    let total = results.len();
    let ok_count = results
        .iter()
        .filter(|r| r.status == SiteDiagnosticStatus::Ok)
        .count();
    let dns_sni_blocked = results
        .iter()
        .filter(|r| {
            matches!(
                r.status,
                SiteDiagnosticStatus::DnsBlocked | SiteDiagnosticStatus::SniOrTimeout
            )
        })
        .count();
    let proxy_err = results
        .iter()
        .filter(|r| r.status == SiteDiagnosticStatus::ProxyError)
        .count();
    let http_err = results
        .iter()
        .filter(|r| r.status == SiteDiagnosticStatus::HttpError)
        .count();

    if ok_count == total {
        format!(
            "Tất cả {}/{} máy chủ nền tảng mở rộng đều thông suốt{}.",
            ok_count,
            total,
            effective_proxy
                .map(|p| format!(" (qua Proxy {})", p))
                .unwrap_or_default()
        )
    } else if dns_sni_blocked > 0 && effective_proxy.is_none() {
        format!(
            "Phát hiện {}/{} máy chủ nền tảng mở rộng bị nhà mạng chặn DNS/SNI. Hãy bật Cloudflare WARP (1.1.1.1) / VPN hoặc nhập Proxy chuyên dụng.",
            dns_sni_blocked, total
        )
    } else if dns_sni_blocked > 0 || proxy_err > 0 {
        format!(
            "{}/{} máy chủ nền tảng mở rộng đang bị lỗi kết nối hoặc Proxy không thông. Hãy kiểm tra lại Proxy/WARP.",
            dns_sni_blocked + proxy_err,
            total
        )
    } else if http_err > 0 {
        format!(
            "Đã kết nối được tới cả {}/{} máy chủ nền tảng mở rộng, nhưng {}/{} trang trả về mã HTTP/giới hạn khu vực.",
            total, total, http_err, total
        )
    } else {
        format!("{}/{} máy chủ nền tảng mở rộng chưa sẵn sàng.", total - ok_count, total)
    }
}

pub async fn diagnose_adult_network(settings: &AppSettings) -> NetworkDiagnosticReport {
    let effective_proxy = resolve_effective_proxy(settings, Platform::Chaturbate);
    let system_proxy = detect_system_proxy();

    let targets: &[(Platform, &str, &str)] = &[
        (Platform::Chaturbate, "Chaturbate", "https://chaturbate.com/"),
        (Platform::Stripchat, "Stripchat", "https://stripchat.com/"),
        (Platform::BongaCams, "BongaCams", "https://bongacams.com/"),
        (Platform::Cam4, "CAM4", "https://www.cam4.com/"),
        (Platform::CamSoda, "CamSoda", "https://www.camsoda.com/"),
        (Platform::MyFreeCams, "MyFreeCams", "https://www.myfreecams.com/"),
        (Platform::SinParty, "SinParty", "https://sinparty.com/"),
    ];

    let mut client_cache: std::collections::HashMap<Option<String>, Result<reqwest::Client, String>> =
        std::collections::HashMap::new();
    type DiagnosticTargetClient<'a> = (
        Platform,
        &'a str,
        &'a str,
        Option<String>,
        Result<reqwest::Client, String>,
    );
    let mut target_clients: Vec<DiagnosticTargetClient<'_>> =
        Vec::with_capacity(targets.len());

    for &(platform, label, url) in targets {
        let target_proxy = resolve_effective_proxy(settings, platform);
        let client_res = client_cache
            .entry(target_proxy.clone())
            .or_insert_with(|| {
                let mut headers = reqwest::header::HeaderMap::new();
                headers.insert(
                    reqwest::header::ACCEPT,
                    reqwest::header::HeaderValue::from_static(
                        "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
                    ),
                );
                headers.insert(
                    reqwest::header::ACCEPT_LANGUAGE,
                    reqwest::header::HeaderValue::from_static("en-US,en;q=0.9"),
                );
                headers.insert(
                    reqwest::header::HeaderName::from_static("sec-fetch-dest"),
                    reqwest::header::HeaderValue::from_static("document"),
                );
                headers.insert(
                    reqwest::header::HeaderName::from_static("sec-fetch-mode"),
                    reqwest::header::HeaderValue::from_static("navigate"),
                );
                headers.insert(
                    reqwest::header::HeaderName::from_static("sec-fetch-site"),
                    reqwest::header::HeaderValue::from_static("none"),
                );

                let mut builder = reqwest::Client::builder()
                    .use_native_tls()
                    .default_headers(headers)
                    .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
                    .connect_timeout(std::time::Duration::from_secs(8))
                    .timeout(std::time::Duration::from_secs(10));

                if settings.force_ipv4 && !is_ipv6_proxy_url(target_proxy.as_deref()) {
                    builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
                }

                if let Some(ref p_str) = target_proxy {
                    let p = reqwest::Proxy::all(p_str)
                        .map_err(|e| format!("Lỗi Proxy '{}': {}", p_str, e))?;
                    builder = builder.proxy(p);
                } else {
                    builder = builder.no_proxy();
                }

                builder
                    .build()
                    .map_err(|e| format!("Không khởi tạo được HTTP client: {}", e))
            })
            .clone();

        target_clients.push((platform, label, url, target_proxy, client_res));
    }

    let futures = target_clients
        .into_iter()
        .map(|(platform, label, url, target_proxy, client_res)| async move {
            let http = match client_res {
                Ok(c) => c,
                Err(msg) => {
                    return SiteDiagnosticResult {
                        platform,
                        label: label.to_string(),
                        url: url.to_string(),
                        status: SiteDiagnosticStatus::ProxyError,
                        http_status: None,
                        latency_ms: 0,
                        detail: msg,
                    };
                }
            };
            let started = Instant::now();
            match http.get(url).send().await {
                Ok(resp) => {
                    let ms = started.elapsed().as_millis() as u64;
                    let code = resp.status().as_u16();
                    let (status, detail) = classify_diagnostic_http_response(code);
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
                    let (status, detail) =
                        classify_diagnostic_network_error(&raw, target_proxy.is_some());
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
        });
    let results = futures_util::future::join_all(futures).await;
    let summary = build_diagnostic_summary(&results, effective_proxy.as_deref());

    let mut diag_details = String::new();
    for r in &results {
        diag_details.push_str(&format!(
            "[{}] {} ({:?}, HTTP {:?}, {}ms): {}\n",
            r.platform.as_str(),
            r.url,
            r.status,
            r.http_status,
            r.latency_ms,
            r.detail
        ));
    }
    let has_dns_or_sni_block = results.iter().any(|r| {
        matches!(
            r.status,
            SiteDiagnosticStatus::DnsBlocked | SiteDiagnosticStatus::SniOrTimeout
        )
    });
    let has_other_failure = results.iter().any(|r| {
        matches!(
            r.status,
            SiteDiagnosticStatus::ProxyError | SiteDiagnosticStatus::HttpError
        )
    });
    let (diag_level, diag_code) = if has_dns_or_sni_block {
        (crate::activity_log::LogLevel::Warn, Some("NETWORK_DNS_BLOCKED"))
    } else if has_other_failure {
        (crate::activity_log::LogLevel::Warn, Some("NETWORK_DIAGNOSTIC_WARN"))
    } else {
        (crate::activity_log::LogLevel::Info, None)
    };
    let mut diag_input = crate::activity_log::ActivityLogInput::new(
        diag_level,
        crate::activity_log::LogCategory::System,
        "network_diagnostic",
        format!("Chẩn đoán mạng: {}", summary),
    )
    .details(diag_details);
    if let Some(code) = diag_code {
        diag_input = diag_input.error_code(code);
    }
    crate::activity_log::record(diag_input);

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

    #[cfg(windows)]
    #[test]
    fn expand_windows_env_vars_expands_case_insensitively() {
        std::env::set_var("STREAMVAULT_TEST_VAR", r"C:\Tools\Ytdlp");
        assert_eq!(
            expand_windows_env_vars(r"%streamvault_test_var%\bin;%UNSET_SV_VAR%"),
            r"C:\Tools\Ytdlp\bin;%UNSET_SV_VAR%"
        );
        std::env::remove_var("STREAMVAULT_TEST_VAR");
    }

    #[test]
    fn collect_tool_candidates_skips_zero_byte_files_and_picks_valid_sibling() {
        let base = std::env::temp_dir().join(format!(
            "streamvault_tool_cand_{}",
            uuid::Uuid::new_v4()
        ));
        let app_tools = base.join("app").join("tools");
        let sibling = base.join("sibling");
        std::fs::create_dir_all(&app_tools).unwrap();
        std::fs::create_dir_all(&sibling).unwrap();

        // 0-byte corrupt stub in app/tools must be ignored
        let empty_stub = app_tools.join("yt-dlp.exe");
        std::fs::write(&empty_stub, b"").unwrap();
        // Valid binary in sibling dir
        let valid_bin = sibling.join("yt-dlp.exe");
        std::fs::write(&valid_bin, b"MZ-dummy-exe").unwrap();

        let candidates = collect_tool_candidates(
            None,
            &base.join("app"),
            "yt-dlp.exe",
            &["yt-dlp.exe"],
            "yt-dlp",
            &["yt-dlp"],
            std::slice::from_ref(&sibling),
        );
        assert!(
            !candidates.iter().any(|p| p == &empty_stub),
            "0-byte file must be skipped"
        );
        assert!(
            candidates.iter().any(|p| p == &valid_bin),
            "valid sibling binary must be discovered"
        );

        let _ = std::fs::remove_dir_all(&base);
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

    #[test]
    fn diagnostic_http_406_418_429_are_reachable_and_summary_does_not_blame_dns() {
        let (st406, d406) = classify_diagnostic_http_response(406);
        assert_eq!(st406, SiteDiagnosticStatus::Ok);
        assert!(d406.contains("406"));

        let (st418, _) = classify_diagnostic_http_response(418);
        assert_eq!(st418, SiteDiagnosticStatus::Ok);

        let (st429, _) = classify_diagnostic_http_response(429);
        assert_eq!(st429, SiteDiagnosticStatus::Ok);

        let (st451, d451) = classify_diagnostic_http_response(451);
        assert_eq!(st451, SiteDiagnosticStatus::HttpError);
        assert!(d451.contains("451"));

        let results = vec![
            SiteDiagnosticResult {
                platform: Platform::Chaturbate,
                label: "Chaturbate".into(),
                url: "https://chaturbate.com/".into(),
                status: SiteDiagnosticStatus::Ok,
                http_status: Some(200),
                latency_ms: 100,
                detail: "ok".into(),
            },
            SiteDiagnosticResult {
                platform: Platform::Stripchat,
                label: "Stripchat".into(),
                url: "https://stripchat.com/".into(),
                status: SiteDiagnosticStatus::HttpError,
                http_status: Some(451),
                latency_ms: 120,
                detail: "451".into(),
            },
        ];
        let summary = build_diagnostic_summary(&results, None);
        assert!(
            !summary.contains("DNS/SNI"),
            "HTTP-only error must not claim DNS/SNI block: {}",
            summary
        );
    }

    #[test]
    fn mount_match_normalization_handles_forward_slashes_and_unc_prefix() {
        assert_eq!(normalize_path_for_mount_match("D:/Videos/Stream"), "d:\\videos\\stream");
        assert_eq!(normalize_path_for_mount_match("\\\\?\\D:\\Videos"), "d:\\videos");
    }

    #[test]
    fn parse_ffmpeg_short_version_handles_release_n_prefix_and_git_builds() {
        assert_eq!(
            parse_ffmpeg_short_version(
                "ffmpeg version 7.1.1-essentials_build-www.gyan.dev Copyright (c) 2000-2025"
            ),
            Some("7.1.1".to_string())
        );
        assert_eq!(
            parse_ffmpeg_short_version("ffmpeg version 8.0-essentials_build-www.gyan.dev"),
            Some("8.0".to_string())
        );
        assert_eq!(
            parse_ffmpeg_short_version("ffmpeg version n7.1-12-gabcdef1234-20250101"),
            Some("7.1".to_string())
        );
        assert_eq!(
            parse_ffmpeg_short_version("ffmpeg version 2025-12-01-git-1234abcd-essentials_build"),
            Some("2025-12-01".to_string())
        );
        assert_eq!(parse_ffmpeg_short_version("not ffmpeg output"), None);
    }

    #[test]
    fn compare_tool_versions_handles_ytdlp_ffmpeg_and_rejects_git_dates() {
        assert_eq!(
            compare_tool_versions("2026.12.12", "2026.12.25"),
            Some(Ordering::Less)
        );
        assert_eq!(
            compare_tool_versions("2026.01.09", "2026.01.10"),
            Some(Ordering::Less)
        );
        assert_eq!(
            compare_tool_versions("2026.12.12", "2026.12.12.1"),
            Some(Ordering::Less)
        );
        assert_eq!(compare_tool_versions("7.1", "7.1.0"), Some(Ordering::Equal));
        assert_eq!(compare_tool_versions("7.1", "7.1.1"), Some(Ordering::Less));
        assert_eq!(
            compare_tool_versions("8.0.1", "7.1.1"),
            Some(Ordering::Greater)
        );
        assert_eq!(compare_tool_versions("2025-12-01", "8.0.1"), None);
        assert_eq!(compare_tool_versions("n7.1-12-gabc", "8.0.1"), None);
    }

    #[test]
    fn is_app_managed_tool_checks_path_and_override() {
        let app_data = PathBuf::from(r"C:\Users\ASUS\AppData\Roaming\com.streamvault.desktop");
        let managed = app_data.join("tools").join("yt-dlp.exe");
        assert!(is_app_managed_tool(
            Some(&managed),
            None,
            &app_data,
            "yt-dlp.exe"
        ));
        assert!(!is_app_managed_tool(
            Some(&managed),
            Some(r"C:\Users\ASUS\AppData\Roaming\com.streamvault.desktop\tools\yt-dlp.exe"),
            &app_data,
            "yt-dlp.exe"
        ));
        let external = PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe");
        assert!(!is_app_managed_tool(
            Some(&external),
            None,
            &app_data,
            "ffmpeg.exe"
        ));
        assert!(!is_app_managed_tool(None, None, &app_data, "yt-dlp.exe"));
        #[cfg(windows)]
        {
            let unc_lower = PathBuf::from(
                r"\\?\c:/users/asus/appdata/roaming/com.streamvault.desktop/tools/ffmpeg.exe",
            );
            assert!(is_app_managed_tool(
                Some(&unc_lower),
                None,
                &app_data,
                "ffmpeg.exe"
            ));
        }
    }

    #[test]
    fn parse_standalone_sha256_and_release_tag_work() {
        let hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(parse_standalone_sha256(hash), Some(hash.to_string()));
        assert_eq!(
            parse_standalone_sha256(&format!("{} *ffmpeg-release-essentials.zip", hash.to_uppercase())),
            Some(hash.to_string())
        );
        assert_eq!(parse_standalone_sha256("invalid"), None);
        assert_eq!(
            extract_release_tag_from_location("https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.25"),
            Some("2026.12.25".to_string())
        );
        assert_eq!(
            extract_release_tag_from_location("/yt-dlp/yt-dlp/releases/tag/2026.12.25?ref=abc"),
            Some("2026.12.25".to_string())
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_job_object_layout_and_handle_init() {
        #[cfg(target_pointer_width = "64")]
        assert_eq!(win_job::extended_limit_size(), 144);
        #[cfg(target_pointer_width = "32")]
        assert_eq!(win_job::extended_limit_size(), 112);
        assert!(win_job::get_app_job_handle().is_some());
    }
}
