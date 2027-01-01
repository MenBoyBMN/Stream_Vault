use crate::models::{AppSettings, AuthSessionStatus, Platform, PlatformConfig};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const AUTH_COOKIES_DIR: &str = "auth_cookies";
pub const AUTH_WEBVIEWS_DIR: &str = "auth_webviews";
pub const AUTH_LOGIN_WINDOW_PREFIX: &str = "auth-login-";

pub fn auth_cookie_file_path(app_data_dir: &Path, platform: Platform) -> PathBuf {
    app_data_dir
        .join(AUTH_COOKIES_DIR)
        .join(format!("{}.txt", platform.as_str()))
}

pub fn auth_webview_data_dir(app_data_dir: &Path, platform: Platform) -> PathBuf {
    app_data_dir
        .join(AUTH_WEBVIEWS_DIR)
        .join(platform.as_str())
}

pub fn login_window_label(platform: Platform) -> String {
    format!("{}{}", AUTH_LOGIN_WINDOW_PREFIX, platform.as_str())
}

pub fn platform_display_label(platform: Platform) -> String {
    crate::platform::supported_platform_specs()
        .into_iter()
        .find(|spec| spec.id == platform)
        .map(|spec| spec.label)
        .unwrap_or_else(|| platform.as_str().to_string())
}

pub fn platform_login_url(platform: Platform) -> Option<&'static str> {
    match platform {
        Platform::TikTok => Some("https://www.tiktok.com/login"),
        Platform::YouTube => {
            Some("https://accounts.google.com/ServiceLogin?service=youtube&continue=https://www.youtube.com/")
        }
        Platform::Twitch => Some("https://www.twitch.tv/login"),
        Platform::Kick => Some("https://kick.com/"),
        Platform::Facebook => Some("https://www.facebook.com/login/"),
        Platform::Chaturbate => Some("https://chaturbate.com/auth/login/"),
        Platform::Stripchat => Some("https://stripchat.com/"),
        Platform::BongaCams => Some("https://bongacams.com/"),
        Platform::Cam4 => Some("https://www.cam4.com/"),
        Platform::CamSoda => Some("https://www.camsoda.com/"),
        Platform::MyFreeCams => Some("https://www.myfreecams.com/"),
        Platform::SinParty => Some("https://sinparty.com/"),
        Platform::Bigo => Some("https://www.bigo.tv/"),
        Platform::Bilibili => Some("https://passport.bilibili.com/login"),
        Platform::TwitCasting => Some("https://twitcasting.tv/"),
        Platform::DirectStream | Platform::Generic => None,
    }
}

pub fn platform_allowed_cookie_domains(platform: Platform) -> &'static [&'static str] {
    match platform {
        Platform::TikTok => &["tiktok.com", "tiktokv.com", "tiktokcdn.com"],
        Platform::YouTube => &["youtube.com", "google.com", "googlevideo.com", "ytimg.com"],
        Platform::Twitch => &["twitch.tv", "jtvnw.net", "ttvnw.net"],
        Platform::Kick => &["kick.com"],
        Platform::Facebook => &["facebook.com", "fb.com", "fbcdn.net", "meta.com"],
        Platform::Chaturbate => &["chaturbate.com", "mmcdn.com"],
        Platform::Stripchat => &["stripchat.com", "doppiocdn.com", "doppiocdn.net"],
        Platform::BongaCams => &["bongacams.com", "bongacdn.com"],
        Platform::Cam4 => &["cam4.com", "cam4s.com"],
        Platform::CamSoda => &["camsoda.com"],
        Platform::MyFreeCams => &["myfreecams.com", "mfcimg.com"],
        Platform::SinParty => &["sinparty.com", "sincam.com", "naiadsystems.com"],
        Platform::Bigo => &["bigo.tv", "bigolive.tv", "bigo.sg"],
        Platform::Bilibili => &["bilibili.com", "bilivideo.com", "hdslb.com"],
        Platform::TwitCasting => &["twitcasting.tv", "moi.st"],
        Platform::DirectStream | Platform::Generic => &[],
    }
}

pub fn filter_cookies_for_platform(
    cookies: Vec<ExportableCookie>,
    platform: Platform,
) -> Vec<ExportableCookie> {
    let allowed = platform_allowed_cookie_domains(platform);
    if allowed.is_empty() {
        return cookies;
    }
    cookies
        .into_iter()
        .filter(|c| {
            let host = c
                .domain
                .trim_start_matches('.')
                .trim_end_matches('.')
                .to_ascii_lowercase();
            allowed
                .iter()
                .any(|d| host == *d || host.ends_with(&format!(".{}", d)))
        })
        .collect()
}

pub fn platform_always_requires_cookies(_platform: Platform) -> bool {
    false
}

/// Platforms where an explicit saved cookie (per-platform override or in-app session)
/// should be sent immediately on probe instead of probing anonymously first
/// (e.g. quality gating on Bilibili, bot checks on YouTube/TikTok, hidden rooms on Facebook).
pub fn platform_prefers_explicit_cookies(platform: Platform) -> bool {
    matches!(
        platform,
        Platform::Bilibili
            | Platform::Facebook
            | Platform::TwitCasting
            | Platform::YouTube
            | Platform::TikTok
            | Platform::Bigo
    )
}

/// RAII guard for a per-subprocess copy of a Netscape cookie file.
/// Prevents concurrent `yt-dlp --cookies` invocations from race-overwriting the canonical file.
pub struct TempCookieFileGuard {
    pub path: PathBuf,
}

impl Drop for TempCookieFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub fn clone_cookie_file_for_subprocess(source_path: &Path) -> Option<TempCookieFileGuard> {
    if !source_path.is_file() {
        return None;
    }
    let tmp_path = std::env::temp_dir().join(format!("sv_cookies_{}.txt", uuid::Uuid::new_v4()));
    std::fs::copy(source_path, &tmp_path).ok()?;
    Some(TempCookieFileGuard { path: tmp_path })
}

pub fn copy_cookie_file_into_dir(
    source_path: &Path,
    target_dir: &Path,
    filename: &str,
) -> Option<PathBuf> {
    if !source_path.is_file() {
        return None;
    }
    std::fs::create_dir_all(target_dir).ok()?;
    let dest = target_dir.join(filename);
    std::fs::copy(source_path, &dest).ok()?;
    Some(dest)
}

pub fn platform_webview_caveat(platform: Platform) -> Option<&'static str> {
    match platform {
        Platform::YouTube => Some(
            "Google có thể chặn đăng nhập trực tiếp trong cửa sổ WebView nhúng (báo \"trình duyệt không an toàn\"). Nếu gặp chặn, hãy xuất file cookies.txt (hoặc dùng Firefox) và chọn ở mục Cookie chung dự phòng trong Cài đặt → Tài khoản & Cookie.",
        ),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportableCookie {
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub expires: i64,
    pub name: String,
    pub value: String,
}

fn sanitize_cookie_field(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '\t'))
        .collect()
}

pub(crate) fn is_registrable_apex_domain(domain: &str) -> bool {
    let d = domain
        .trim()
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if d.is_empty() || d.contains(':') || d == "localhost" || d.parse::<std::net::IpAddr>().is_ok() {
        return false;
    }
    let labels: Vec<&str> = d.split('.').collect();
    match labels.as_slice() {
        [_, _] => labels.iter().all(|l| !l.is_empty()),
        [sub, sld, tld] if !sub.is_empty() => {
            matches!(
                *sld,
                "com" | "co" | "org" | "net" | "gov" | "edu"
            ) && matches!(
                *tld,
                "vn" | "uk"
                    | "jp"
                    | "kr"
                    | "tw"
                    | "hk"
                    | "sg"
                    | "au"
                    | "nz"
                    | "br"
                    | "mx"
                    | "in"
                    | "id"
                    | "th"
                    | "ph"
                    | "my"
                    | "za"
                    | "il"
                    | "tr"
                    | "ar"
                    | "pe"
                    | "ua"
                    | "pl"
            )
        }
        _ => false,
    }
}

fn normalize_cookie_domain(raw_domain: &str, cookie_name: &str, force_subdomain: bool) -> String {
    let domain = sanitize_cookie_field(raw_domain.trim());
    if domain.is_empty() {
        return domain;
    }
    if cookie_name.starts_with("__Host-") {
        return domain.trim_start_matches('.').to_string();
    }
    if domain.starts_with('.') {
        return domain;
    }
    if force_subdomain || is_registrable_apex_domain(&domain) {
        return format!(".{}", domain);
    }
    domain
}

pub fn from_tauri_cookies(cookies: &[tauri::webview::Cookie<'static>]) -> Vec<ExportableCookie> {
    cookies
        .iter()
        .filter_map(|c| {
            let raw_domain = sanitize_cookie_field(c.domain()?.trim());
            let name = sanitize_cookie_field(c.name().trim());
            if raw_domain.is_empty() || name.is_empty() {
                return None;
            }
            let cookie_str = c.to_string();
            let had_leading_dot = cookie_str.split(';').skip(1).any(|attr| {
                let t = attr.trim();
                t.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("domain="))
                    && t.get(7..).is_some_and(|rest| rest.trim_start().starts_with('.'))
            });
            let domain = normalize_cookie_domain(&raw_domain, &name, had_leading_dot);
            let path_raw = c.path().unwrap_or("/").trim();
            let path = if path_raw.is_empty() {
                "/".to_string()
            } else {
                sanitize_cookie_field(path_raw)
            };
            let value = sanitize_cookie_field(c.value());
            let expires = c
                .expires_datetime()
                .map(|dt| dt.unix_timestamp().max(0))
                .unwrap_or(0);
            Some(ExportableCookie {
                domain,
                path,
                secure: c.secure().unwrap_or(false),
                http_only: c.http_only().unwrap_or(false),
                expires,
                name,
                value,
            })
        })
        .collect()
}

/// Formats cookies into Netscape HTTP Cookie File format, deduplicating by `(domain, path, name)`
/// (keeping the last entry for each key).
pub fn format_netscape_cookies_txt(cookies: &[ExportableCookie]) -> (String, usize) {
    let mut order: Vec<(String, String, String)> = Vec::new();
    let mut map: HashMap<(String, String, String), ExportableCookie> = HashMap::new();

    for c in cookies {
        let name = sanitize_cookie_field(c.name.trim());
        let domain = normalize_cookie_domain(&c.domain, &name, false);
        if domain.is_empty() || name.is_empty() {
            continue;
        }
        let path_clean = sanitize_cookie_field(c.path.trim());
        let path = if path_clean.is_empty() {
            "/".to_string()
        } else {
            path_clean
        };
        let value = sanitize_cookie_field(&c.value);
        let key = (domain.to_ascii_lowercase(), path.clone(), name.clone());
        if !map.contains_key(&key) {
            order.push(key.clone());
        }
        map.insert(
            key,
            ExportableCookie {
                domain,
                path,
                secure: c.secure,
                http_only: c.http_only,
                expires: c.expires.max(0),
                name,
                value,
            },
        );
    }

    let mut out = String::from("# Netscape HTTP Cookie File\n# Generated by StreamVault\n\n");
    let mut count = 0usize;
    for key in order {
        if let Some(c) = map.get(&key) {
            let include_subdomains = if c.domain.starts_with('.') {
                "TRUE"
            } else {
                "FALSE"
            };
            let domain_field = if c.http_only {
                format!("#HttpOnly_{}", c.domain)
            } else {
                c.domain.clone()
            };
            let secure_col = if c.secure { "TRUE" } else { "FALSE" };
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                domain_field,
                include_subdomains,
                c.path,
                secure_col,
                c.expires.max(0),
                c.name,
                c.value
            ));
            count += 1;
        }
    }

    (out, count)
}

fn atomic_replace_file(src: &Path, dst: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
        const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
        #[link(name = "kernel32")]
        extern "system" {
            fn MoveFileExW(
                lp_existing_file_name: *const u16,
                lp_new_file_name: *const u16,
                dw_flags: u32,
            ) -> i32;
        }
        let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
        let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
        let ok = unsafe {
            MoveFileExW(
                src_w.as_ptr(),
                dst_w.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok != 0 {
            return Ok(());
        }
        Err(format!(
            "MoveFileExW thất bại: {}",
            std::io::Error::last_os_error()
        ))
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(src, dst).map_err(|e| e.to_string())
    }
}

/// Sweeps orphaned `%TEMP%/sv_cookies_*.txt` files left behind by crashed subprocesses.
pub fn sweep_stale_temp_cookie_files() -> usize {
    let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) else {
        return 0;
    };
    let mut removed = 0usize;
    let cutoff = std::time::SystemTime::now()
        .checked_sub(std::time::Duration::from_secs(600));
    for entry in rd.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("sv_cookies_") || !name_str.ends_with(".txt") {
            continue;
        }
        let is_stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .zip(cutoff)
            .map(|(mtime, cut)| mtime < cut)
            .unwrap_or(false);
        if is_stale && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn write_netscape_cookie_file(
    app_data_dir: &Path,
    platform: Platform,
    cookies: &[ExportableCookie],
) -> Result<(PathBuf, usize), String> {
    let (content, count) = format_netscape_cookies_txt(cookies);
    if count == 0 {
        return Err(
            "Chưa tìm thấy cookie đăng nhập nào. Hãy đảm bảo bạn đã hoàn tất đăng nhập trên trang trước khi bấm Lưu."
                .to_string(),
        );
    }

    let target = auth_cookie_file_path(app_data_dir, platform);
    let parent = target
        .parent()
        .ok_or_else(|| "Không xác định được thư mục lưu cookie.".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Không tạo được thư mục auth_cookies: {}", e))?;

    let tmp_path = parent.join(format!(
        "{}.{}.tmp",
        platform.as_str(),
        uuid::Uuid::new_v4()
    ));
    std::fs::write(&tmp_path, content.as_bytes())
        .map_err(|e| format!("Không ghi được file cookie tạm: {}", e))?;
    if let Err(err) = atomic_replace_file(&tmp_path, &target) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("Không hoàn tất lưu file cookie: {}", err));
    }

    Ok((target, count))
}

/// Repairs legacy Netscape cookie files where registrable apex domains (e.g. `youtube.com`)
/// were saved without a leading `.` and with `include_subdomains = FALSE` due to `Cookie::domain()`
/// stripping leading dots. Returns `true` if the file was modified on disk.
pub fn repair_netscape_cookie_file_if_needed(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return false;
    };
    let mut changed = false;
    let mut out = String::with_capacity(content.len() + 64);

    for line in content.split_inclusive('\n') {
        let (body, ending) = if let Some(stripped) = line.strip_suffix("\r\n") {
            (stripped, "\r\n")
        } else if let Some(stripped) = line.strip_suffix('\n') {
            (stripped, "\n")
        } else {
            (line, "")
        };

        let trimmed = body.trim();
        let is_comment = trimmed.is_empty() || trimmed == "#" || trimmed.starts_with("# ");
        if is_comment {
            out.push_str(body);
            out.push_str(ending);
            continue;
        }

        let cols: Vec<&str> = body.split('\t').collect();
        if cols.len() != 7 {
            out.push_str(body);
            out.push_str(ending);
            continue;
        }

        let (httponly_prefix, raw_domain) = match cols[0].strip_prefix("#HttpOnly_") {
            Some(rest) => ("#HttpOnly_", rest),
            None => ("", cols[0]),
        };
        let include_sub = cols[1];
        let cpath = cols[2];
        let secure = cols[3];
        let expires = cols[4];
        let name = cols[5];
        let value = cols[6];

        let normalized = normalize_cookie_domain(raw_domain, name, false);
        let desired_sub = if normalized.starts_with('.') {
            "TRUE"
        } else {
            "FALSE"
        };

        if normalized != raw_domain || include_sub != desired_sub {
            changed = true;
            out.push_str(&format!(
                "{}{}\t{}\t{}\t{}\t{}\t{}\t{}{}",
                httponly_prefix,
                normalized,
                desired_sub,
                cpath,
                secure,
                expires,
                name,
                value,
                ending
            ));
        } else {
            out.push_str(body);
            out.push_str(ending);
        }
    }

    if !changed {
        return false;
    }

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp_path = parent.join(format!("sv_repair_{}.tmp", uuid::Uuid::new_v4()));
    if std::fs::write(&tmp_path, out.as_bytes()).is_err() {
        return false;
    }
    if atomic_replace_file(&tmp_path, path).is_err() {
        let _ = std::fs::remove_file(&tmp_path);
        return false;
    }
    true
}

/// Normalizes a proxy URL for WebView2 (`http://` and `socks5://`).
/// Converts `socks5h://` to `socks5://`; returns `None` for unsupported schemes or invalid URLs.
pub fn normalize_webview_proxy_url(raw: Option<&str>) -> Option<tauri::Url> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = if trimmed
        .get(..10)
        .is_some_and(|p| p.eq_ignore_ascii_case("socks5h://"))
    {
        format!("socks5://{}", &trimmed[10..])
    } else {
        trimmed.to_string()
    };
    let parsed = tauri::Url::parse(&normalized).ok()?;
    match parsed.scheme().to_ascii_lowercase().as_str() {
        "http" | "socks5" => Some(parsed),
        _ => None,
    }
}

pub async fn cleanup_webview_heavy_caches_after_close(app_data_dir: PathBuf, platform: Platform) {
    tokio::time::sleep(std::time::Duration::from_millis(450)).await;
    let default_dir = auth_webview_data_dir(&app_data_dir, platform)
        .join("EBWebView")
        .join("Default");
    let heavy_dirs = [
        "Cache",
        "Code Cache",
        "GPUCache",
        "GrShaderCache",
        "DawnGraphiteCache",
        "DawnWebGPUCache",
        "Service Worker/CacheStorage",
    ];
    for rel in heavy_dirs {
        let target = default_dir.join(rel);
        if target.exists() {
            let _ = tokio::fs::remove_dir_all(&target).await;
        }
    }
}

pub async fn purge_platform_auth_storage(app_data_dir: PathBuf, platform: Platform) {
    let cookie_file = auth_cookie_file_path(&app_data_dir, platform);
    if cookie_file.exists() {
        let _ = tokio::fs::remove_file(&cookie_file).await;
    }
    let webview_dir = auth_webview_data_dir(&app_data_dir, platform);
    for _ in 0..5 {
        if !webview_dir.exists() {
            break;
        }
        if tokio::fs::remove_dir_all(&webview_dir).await.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CookieSourceKind {
    PerPlatformOverride,
    InAppSession,
    GlobalFallback,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookieCandidate {
    pub kind: CookieSourceKind,
    pub cookies_path: Option<String>,
    pub cookies_from_browser: Option<String>,
}

pub fn build_cookie_candidates(
    settings: &AppSettings,
    app_data_dir: &Path,
    platform: Platform,
) -> Vec<CookieCandidate> {
    let mut out = Vec::new();

    // Priority 1: Per-platform manual override
    if let Some(cfg) = settings.platforms.get(&platform) {
        let mut added_override = false;
        if let Some(ref p) = cfg.cookies_path {
            let trimmed = p.trim();
            if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                out.push(CookieCandidate {
                    kind: CookieSourceKind::PerPlatformOverride,
                    cookies_path: Some(trimmed.to_string()),
                    cookies_from_browser: None,
                });
                added_override = true;
            }
        }
        if !added_override {
            if let Some(ref b) = cfg.cookies_from_browser {
                let trimmed = b.trim();
                if !trimmed.is_empty() {
                    out.push(CookieCandidate {
                        kind: CookieSourceKind::PerPlatformOverride,
                        cookies_path: None,
                        cookies_from_browser: Some(trimmed.to_string()),
                    });
                }
            }
        }
    }

    // Priority 2: Active In-App WebView2 session
    if let Some(sess) = settings.platform_auth_sessions.get(&platform) {
        if sess.status == AuthSessionStatus::Active {
            let cookie_path = auth_cookie_file_path(app_data_dir, platform);
            if cookie_path.is_file() {
                out.push(CookieCandidate {
                    kind: CookieSourceKind::InAppSession,
                    cookies_path: Some(cookie_path.to_string_lossy().to_string()),
                    cookies_from_browser: None,
                });
            }
        }
    }

    // Priority 3: Global fallback cookie (file or default browser)
    let mut added_global = false;
    if let Some(ref p) = settings.global_cookies_path {
        let trimmed = p.trim();
        if !trimmed.is_empty() && Path::new(trimmed).is_file() {
            out.push(CookieCandidate {
                kind: CookieSourceKind::GlobalFallback,
                cookies_path: Some(trimmed.to_string()),
                cookies_from_browser: None,
            });
            added_global = true;
        }
    }
    if !added_global {
        if let Some(ref b) = settings.global_cookies_from_browser {
            let trimmed = b.trim();
            if !trimmed.is_empty() {
                out.push(CookieCandidate {
                    kind: CookieSourceKind::GlobalFallback,
                    cookies_path: None,
                    cookies_from_browser: Some(trimmed.to_string()),
                });
            }
        }
    }

    out
}

pub fn strip_cookies_from_platform_cfg(
    base: Option<&PlatformConfig>,
    platform: Platform,
) -> PlatformConfig {
    let mut cfg = base
        .cloned()
        .unwrap_or_else(|| PlatformConfig::default_for(platform));
    cfg.cookies_path = None;
    cfg.cookies_from_browser = None;
    cfg
}

pub fn apply_candidate_to_platform_cfg(
    base: Option<&PlatformConfig>,
    platform: Platform,
    cand: &CookieCandidate,
) -> PlatformConfig {
    let mut cfg = strip_cookies_from_platform_cfg(base, platform);
    cfg.cookies_path = cand.cookies_path.clone();
    cfg.cookies_from_browser = cand.cookies_from_browser.clone();
    cfg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::PlatformAuthSession;
    use uuid::Uuid;

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sv_auth_test_{}_{}", prefix, Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn unicode_proxy_and_cookie_domain_filter_do_not_panic() {
        // Must not panic when non-ASCII UTF-8 bytes straddle byte index 10.
        assert!(normalize_webview_proxy_url(Some("đại-lý-proxy")).is_none());
        assert!(normalize_webview_proxy_url(Some("tiếngviệt")).is_none());

        let filtered = filter_cookies_for_platform(
            vec![
                ExportableCookie {
                    domain: ".twitch.tv".to_string(),
                    path: "/".to_string(),
                    secure: true,
                    http_only: true,
                    expires: 0,
                    name: "auth-token".to_string(),
                    value: "abc".to_string(),
                },
                ExportableCookie {
                    domain: ".google.com".to_string(),
                    path: "/".to_string(),
                    secure: true,
                    http_only: true,
                    expires: 0,
                    name: "SID".to_string(),
                    value: "secret".to_string(),
                },
            ],
            Platform::Twitch,
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "auth-token");
    }

    #[test]
    fn formats_netscape_cookies_with_httponly_subdomains_sanitization_and_dedup() {
        let cookies = vec![
            ExportableCookie {
                domain: ".facebook.com".to_string(),
                path: "/".to_string(),
                secure: true,
                http_only: true,
                expires: -10,
                name: "c_user".to_string(),
                value: "old\tval\n".to_string(),
            },
            ExportableCookie {
                domain: "www.facebook.com".to_string(),
                path: "".to_string(),
                secure: false,
                http_only: false,
                expires: 1893456000,
                name: "xs".to_string(),
                value: "abc123".to_string(),
            },
            // Duplicate overriding first c_user
            ExportableCookie {
                domain: ".facebook.com".to_string(),
                path: "/".to_string(),
                secure: true,
                http_only: true,
                expires: 1900000000,
                name: "c_user".to_string(),
                value: "new\r\nval".to_string(),
            },
            // Invalid empty name/domain entries should be skipped
            ExportableCookie {
                domain: "".to_string(),
                path: "/".to_string(),
                secure: false,
                http_only: false,
                expires: 0,
                name: "ignored".to_string(),
                value: "x".to_string(),
            },
            ExportableCookie {
                domain: ".example.com".to_string(),
                path: "/".to_string(),
                secure: false,
                http_only: false,
                expires: 0,
                name: "  ".to_string(),
                value: "y".to_string(),
            },
        ];

        let (text, count) = format_netscape_cookies_txt(&cookies);
        assert_eq!(count, 2);
        assert!(text.starts_with("# Netscape HTTP Cookie File\n"));
        assert!(text.contains("#HttpOnly_.facebook.com\tTRUE\t/\tTRUE\t1900000000\tc_user\tnewval\n"));
        assert!(!text.contains("oldval"));
        assert!(text.contains("www.facebook.com\tFALSE\t/\tFALSE\t1893456000\txs\tabc123\n"));
    }

    #[test]
    fn write_netscape_cookie_file_rejects_empty_and_writes_valid_file() {
        let dir = make_temp_dir("write");
        let empty_err = write_netscape_cookie_file(&dir, Platform::Facebook, &[]);
        assert!(empty_err.is_err());

        let (path, count) = write_netscape_cookie_file(
            &dir,
            Platform::Facebook,
            &[ExportableCookie {
                domain: ".facebook.com".to_string(),
                path: "/".to_string(),
                secure: true,
                http_only: true,
                expires: 0,
                name: "c_user".to_string(),
                value: "secret".to_string(),
            }],
        )
        .expect("should write cookie file");
        assert_eq!(count, 1);
        assert!(path.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_cookie_candidates_respects_priority_and_skips_expired_or_missing() {
        let dir = make_temp_dir("cand");
        let override_file = dir.join("override.txt");
        let global_file = dir.join("global.txt");
        let inapp_file = auth_cookie_file_path(&dir, Platform::Facebook);
        std::fs::create_dir_all(inapp_file.parent().unwrap()).unwrap();
        std::fs::write(&override_file, "o").unwrap();
        std::fs::write(&global_file, "g").unwrap();
        std::fs::write(&inapp_file, "i").unwrap();

        let mut settings = AppSettings::default_with_save_dir(dir.to_string_lossy().to_string());
        settings.global_cookies_path = Some(global_file.to_string_lossy().to_string());
        settings.platforms.get_mut(&Platform::Facebook).unwrap().cookies_path =
            Some(override_file.to_string_lossy().to_string());
        settings.platform_auth_sessions.insert(
            Platform::Facebook,
            PlatformAuthSession {
                status: AuthSessionStatus::Active,
                cookie_count: 3,
                updated_at: "2026-12-27T00:00:00Z".to_string(),
                consecutive_auth_failures: 0,
                last_error: None,
            },
        );

        let cands = build_cookie_candidates(&settings, &dir, Platform::Facebook);
        assert_eq!(cands.len(), 3);
        assert_eq!(cands[0].kind, CookieSourceKind::PerPlatformOverride);
        assert_eq!(cands[1].kind, CookieSourceKind::InAppSession);
        assert_eq!(cands[2].kind, CookieSourceKind::GlobalFallback);

        // Expired in-app session and missing override file -> only GlobalFallback remains
        settings.platforms.get_mut(&Platform::Facebook).unwrap().cookies_path =
            Some(dir.join("does_not_exist.txt").to_string_lossy().to_string());
        settings
            .platform_auth_sessions
            .get_mut(&Platform::Facebook)
            .unwrap()
            .status = AuthSessionStatus::Expired;

        let cands2 = build_cookie_candidates(&settings, &dir, Platform::Facebook);
        assert_eq!(cands2.len(), 1);
        assert_eq!(cands2[0].kind, CookieSourceKind::GlobalFallback);

        // Browser fallback works when global file path is not set
        settings.global_cookies_path = None;
        settings.global_cookies_from_browser = Some("firefox".to_string());
        let cands3 = build_cookie_candidates(&settings, &dir, Platform::Facebook);
        assert_eq!(cands3.len(), 1);
        assert_eq!(cands3[0].kind, CookieSourceKind::GlobalFallback);
        assert_eq!(cands3[0].cookies_from_browser.as_deref(), Some("firefox"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalize_webview_proxy_url_handles_supported_and_unsupported_schemes() {
        assert_eq!(
            normalize_webview_proxy_url(Some("http://127.0.0.1:8080"))
                .map(|u| u.to_string()),
            Some("http://127.0.0.1:8080/".to_string())
        );
        assert_eq!(
            normalize_webview_proxy_url(Some("socks5://127.0.0.1:1080"))
                .map(|u| u.to_string()),
            Some("socks5://127.0.0.1:1080".to_string())
        );
        assert_eq!(
            normalize_webview_proxy_url(Some("socks5h://127.0.0.1:1080"))
                .map(|u| u.to_string()),
            Some("socks5://127.0.0.1:1080".to_string())
        );
        assert!(normalize_webview_proxy_url(Some("https://127.0.0.1:8443")).is_none());
        assert!(normalize_webview_proxy_url(Some("socks4://127.0.0.1:1080")).is_none());
        assert!(normalize_webview_proxy_url(Some("not-a-url")).is_none());
        assert!(normalize_webview_proxy_url(None).is_none());
    }

    #[test]
    fn detects_registrable_apex_domains_and_preserves_subdomains() {
        assert!(is_registrable_apex_domain("youtube.com"));
        assert!(is_registrable_apex_domain(".youtube.com"));
        assert!(is_registrable_apex_domain("google.com.vn"));
        assert!(is_registrable_apex_domain("cam4.com.br"));
        assert!(is_registrable_apex_domain("yahoo.co.jp"));
        assert!(!is_registrable_apex_domain("www.facebook.com"));
        assert!(!is_registrable_apex_domain("accounts.google.com"));
        assert!(!is_registrable_apex_domain("myaccount.google.com"));
        assert!(!is_registrable_apex_domain("localhost"));
        assert!(!is_registrable_apex_domain("127.0.0.1"));
    }

    #[test]
    fn promotes_apex_cookies_to_subdomains_and_respects_host_prefix() {
        let cookies = vec![
            ExportableCookie {
                domain: "youtube.com".to_string(),
                path: "/".to_string(),
                secure: true,
                http_only: true,
                expires: 1900000000,
                name: "__Secure-1PSID".to_string(),
                value: "tok1".to_string(),
            },
            ExportableCookie {
                domain: "google.com.vn".to_string(),
                path: "/".to_string(),
                secure: true,
                http_only: false,
                expires: 1900000000,
                name: "SID".to_string(),
                value: "tok2".to_string(),
            },
            ExportableCookie {
                domain: ".accounts.google.com".to_string(),
                path: "/".to_string(),
                secure: true,
                http_only: true,
                expires: 1900000000,
                name: "__Host-GAPS".to_string(),
                value: "tok3".to_string(),
            },
            ExportableCookie {
                domain: "accounts.google.com".to_string(),
                path: "/".to_string(),
                secure: true,
                http_only: true,
                expires: 1900000000,
                name: "LSID".to_string(),
                value: "tok4".to_string(),
            },
        ];

        let (text, count) = format_netscape_cookies_txt(&cookies);
        assert_eq!(count, 4);
        assert!(text.contains("#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1900000000\t__Secure-1PSID\ttok1\n"));
        assert!(text.contains(".google.com.vn\tTRUE\t/\tTRUE\t1900000000\tSID\ttok2\n"));
        assert!(text.contains("#HttpOnly_accounts.google.com\tFALSE\t/\tTRUE\t1900000000\t__Host-GAPS\ttok3\n"));
        assert!(text.contains("#HttpOnly_accounts.google.com\tFALSE\t/\tTRUE\t1900000000\tLSID\ttok4\n"));
    }

    #[test]
    fn repairs_legacy_netscape_cookie_file_idempotently() {
        let dir = make_temp_dir("repair");
        let path = dir.join("youtube.txt");
        let legacy = concat!(
            "# Netscape HTTP Cookie File\n",
            "# Generated by StreamVault\n",
            "\n",
            "youtube.com\tFALSE\t/\tTRUE\t1900000000\t__Secure-1PSID\tabc\n",
            "#HttpOnly_google.com\tFALSE\t/\tTRUE\t1900000000\tSID\tdef\n",
            "google.com.vn\tFALSE\t/\tTRUE\t1900000000\tHSID\tghi\n",
            "accounts.google.com\tFALSE\t/\tTRUE\t1900000000\t__Host-GAPS\tjkl\n",
            "accounts.google.com\tFALSE\t/\tTRUE\t1900000000\tLSID\tmno\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1900000000\tVISITOR_INFO1_LIVE\tpqr\n",
        );
        std::fs::write(&path, legacy).unwrap();

        assert!(repair_netscape_cookie_file_if_needed(&path));
        let fixed = std::fs::read_to_string(&path).unwrap();
        assert!(fixed.contains(".youtube.com\tTRUE\t/\tTRUE\t1900000000\t__Secure-1PSID\tabc\n"));
        assert!(fixed.contains("#HttpOnly_.google.com\tTRUE\t/\tTRUE\t1900000000\tSID\tdef\n"));
        assert!(fixed.contains(".google.com.vn\tTRUE\t/\tTRUE\t1900000000\tHSID\tghi\n"));
        assert!(fixed.contains("accounts.google.com\tFALSE\t/\tTRUE\t1900000000\t__Host-GAPS\tjkl\n"));
        assert!(fixed.contains("accounts.google.com\tFALSE\t/\tTRUE\t1900000000\tLSID\tmno\n"));
        assert!(fixed.contains(".youtube.com\tTRUE\t/\tTRUE\t1900000000\tVISITOR_INFO1_LIVE\tpqr\n"));

        // Second run must be a no-op
        assert!(!repair_netscape_cookie_file_if_needed(&path));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn temp_cookie_file_guard_clones_and_cleans_up_on_drop() {
        let dir = make_temp_dir("clone");
        let src = dir.join("youtube.txt");
        std::fs::write(&src, "# Netscape HTTP Cookie File\n").unwrap();

        let cloned_path = {
            let guard = clone_cookie_file_for_subprocess(&src).expect("should clone");
            assert!(guard.path.is_file());
            assert_ne!(guard.path, src);
            guard.path.clone()
        };
        assert!(!cloned_path.exists());
        assert!(src.is_file());

        let copied = copy_cookie_file_into_dir(&src, &dir.join("sub"), ".ytdlp_cookies.tmp")
            .expect("should copy into dir");
        assert!(copied.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
