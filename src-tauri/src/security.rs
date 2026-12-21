use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

pub trait RwLockExt<T> {
    fn read_unpoisoned(&self) -> RwLockReadGuard<'_, T>;
    fn write_unpoisoned(&self) -> RwLockWriteGuard<'_, T>;
}

impl<T> RwLockExt<T> for RwLock<T> {
    fn read_unpoisoned(&self) -> RwLockReadGuard<'_, T> {
        self.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write_unpoisoned(&self) -> RwLockWriteGuard<'_, T> {
        self.write().unwrap_or_else(|e| e.into_inner())
    }
}

/// Validates an entity/session/token identifier: 1..=64 ASCII alphanumeric, `-`, or `_`.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Safely joins a single validated ID segment under `base`, preventing path traversal.
pub fn safe_join_under(base: &Path, segment: &str) -> Result<PathBuf, String> {
    if !is_valid_id(segment) {
        return Err("Định danh không hợp lệ.".to_string());
    }
    let seg_path = Path::new(segment);
    let mut comps = seg_path.components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(base.join(segment)),
        _ => Err("Định danh chứa thành phần đường dẫn không hợp lệ.".to_string()),
    }
}

/// Validates a plain file name without directory separators or traversal components.
pub fn is_safe_filename(name: &str) -> bool {
    if name.is_empty() || name.len() > 128 {
        return false;
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") || name.contains('\0') {
        return false;
    }
    let mut comps = Path::new(name).components();
    matches!((comps.next(), comps.next()), (Some(Component::Normal(_)), None))
}

fn strip_unc_prefix(p: &Path) -> PathBuf {
    let raw = p.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        if let Some(unc_rest) = rest.strip_prefix("UNC\\") {
            return PathBuf::from(format!(r"\\{}", unc_rest));
        }
        return PathBuf::from(rest);
    }
    p.to_path_buf()
}

fn normalize_for_containment(p: &Path) -> PathBuf {
    let base = match std::fs::canonicalize(p) {
        Ok(c) => strip_unc_prefix(&c),
        Err(_) => {
            let abs = if p.is_absolute() {
                strip_unc_prefix(p)
            } else if let Ok(cwd) = std::env::current_dir() {
                strip_unc_prefix(&cwd.join(p))
            } else {
                strip_unc_prefix(p)
            };
            let mut out = PathBuf::new();
            for comp in abs.components() {
                match comp {
                    Component::ParentDir => {
                        out.pop();
                    }
                    Component::CurDir => {}
                    other => out.push(other.as_os_str()),
                }
            }
            out
        }
    };
    base
}

/// Checks whether `path` resides inside `dir` at component boundaries.
pub fn is_path_within_dir(path: &Path, dir: &Path) -> bool {
    let p_norm = normalize_for_containment(path);
    let d_norm = normalize_for_containment(dir);
    #[cfg(windows)]
    {
        let p_comps: Vec<String> = p_norm
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
            .collect();
        let d_comps: Vec<String> = d_norm
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
            .collect();
        !d_comps.is_empty() && p_comps.len() >= d_comps.len() && p_comps[..d_comps.len()] == d_comps[..]
    }
    #[cfg(not(windows))]
    {
        p_norm.starts_with(&d_norm)
    }
}

pub fn is_allowed_image_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
    )
}

pub fn is_allowed_video_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4" | "mkv" | "ts" | "flv" | "mov" | "webm" | "m4v" | "avi"
    )
}

pub fn validate_binary_override(
    raw: Option<&str>,
    allowed_stems: &[&str],
    label: &str,
) -> Result<Option<String>, String> {
    let Some(val) = raw else {
        return Ok(None);
    };
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let path = Path::new(trimmed);
    if !path.is_file() {
        return Err(format!(
            "Đường dẫn {} không tồn tại hoặc không phải tệp tin hợp lệ.",
            label
        ));
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let valid_name = allowed_stems
        .iter()
        .any(|allowed| stem == *allowed || stem.starts_with(&format!("{}-", allowed)) || stem.starts_with(&format!("{}_", allowed)));
    if !valid_name {
        return Err(format!(
            "Tệp {} được chọn không khớp tên công cụ hợp lệ ({}).",
            label,
            allowed_stems.join(", ")
        ));
    }
    Ok(Some(trimmed.to_string()))
}

pub fn is_safe_relay_rel_path(rel_path: &str) -> bool {
    if rel_path.is_empty()
        || rel_path.contains('\0')
        || rel_path.contains('\\')
        || rel_path.contains("://")
    {
        return false;
    }
    !rel_path.split('/').any(|seg| seg == "..")
}

fn is_disallowed_ipv4(ip: Ipv4Addr) -> bool {
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        // CGNAT 100.64.0.0/10
        || (ip.octets()[0] == 100 && (ip.octets()[1] & 0b1100_0000) == 64)
}

fn is_disallowed_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_disallowed_ipv4(v4);
    }
    let segs = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        // Unique local fc00::/7
        || (segs[0] & 0xfe00) == 0xfc00
        // Link-local fe80::/10
        || (segs[0] & 0xffc0) == 0xfe80
}

fn is_disallowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_disallowed_ipv4(v4),
        IpAddr::V6(v6) => is_disallowed_ipv6(v6),
    }
}

pub fn is_public_http_url(raw: &str) -> Result<reqwest::Url, String> {
    let parsed = reqwest::Url::parse(raw)
        .map_err(|_| "URL không hợp lệ.".to_string())?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err("Chỉ hỗ trợ giao thức http/https.".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL thiếu tên miền hoặc địa chỉ máy chủ.".to_string())?;
    let host_clean = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if host_clean.is_empty()
        || host_clean == "localhost"
        || host_clean.ends_with(".localhost")
        || host_clean.ends_with(".local")
        || host_clean.ends_with(".internal")
    {
        return Err("Không cho phép truy cập địa chỉ nội bộ hoặc localhost.".to_string());
    }
    if let Ok(ip) = host_clean.parse::<IpAddr>() {
        if is_disallowed_ip(ip) {
            return Err("Không cho phép truy cập địa chỉ IP nội bộ hoặc loopback.".to_string());
        }
    }
    Ok(parsed)
}

pub fn validate_stream_url_arg(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("URL luồng đang trống.".to_string());
    }
    if trimmed.starts_with('-') || trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err("URL luồng chứa ký tự không hợp lệ.".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("rtmp://")
        || lower.starts_with("rtmps://")
        || lower.starts_with("rtsp://")
        || lower.starts_with("rtsps://"))
    {
        return Err("Giao thức URL luồng không được hỗ trợ.".to_string());
    }
    Ok(())
}

pub fn validate_proxy_url(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(val) = raw else {
        return Ok(None);
    };
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.starts_with('-')
        || trimmed.contains('\0')
        || trimmed.contains('\r')
        || trimmed.contains('\n')
    {
        return Err("Địa chỉ Proxy chứa ký tự không hợp lệ.".to_string());
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|_| {
        "Proxy URL không hợp lệ. Định dạng đúng: http://host:port hoặc socks5://host:port"
            .to_string()
    })?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    if !matches!(
        scheme.as_str(),
        "http" | "https" | "socks5" | "socks5h" | "socks4"
    ) {
        return Err(
            "Proxy chỉ hỗ trợ giao thức http://, https://, socks5://, socks5h:// hoặc socks4://."
                .to_string(),
        );
    }
    if parsed
        .host_str()
        .map(|h| h.trim().is_empty())
        .unwrap_or(true)
    {
        return Err("Proxy URL thiếu địa chỉ máy chủ.".to_string());
    }
    Ok(Some(trimmed.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_join_under_rejects_traversal() {
        let base = Path::new("C:/Users/Test/AppData/channel_images");
        assert!(safe_join_under(base, "..").is_err());
        assert!(safe_join_under(base, "../..").is_err());
        assert!(safe_join_under(base, "abc/def").is_err());
        assert!(safe_join_under(base, r"abc\def").is_err());
        assert!(safe_join_under(base, "").is_err());
        assert_eq!(
            safe_join_under(base, "550e8400-e29b-41d4-a716-446655440000").unwrap(),
            base.join("550e8400-e29b-41d4-a716-446655440000")
        );
    }

    #[test]
    fn relay_rel_path_rejects_traversal_and_schemes() {
        assert!(!is_safe_relay_rel_path(""));
        assert!(!is_safe_relay_rel_path("../secret"));
        assert!(!is_safe_relay_rel_path("a/b/../c.ts"));
        assert!(!is_safe_relay_rel_path(r"a\b.ts"));
        assert!(!is_safe_relay_rel_path("http://127.0.0.1/a.ts"));
        assert!(is_safe_relay_rel_path("live/chunk_01.ts"));
    }

    #[test]
    fn public_http_url_blocks_loopback_and_private_ips() {
        assert!(is_public_http_url("http://127.0.0.1:8080/a.m3u8").is_err());
        assert!(is_public_http_url("http://localhost/test").is_err());
        assert!(is_public_http_url("http://10.0.0.1/test").is_err());
        assert!(is_public_http_url("http://192.168.1.10/test").is_err());
        assert!(is_public_http_url("http://169.254.169.254/latest/meta-data").is_err());
        assert!(is_public_http_url("http://[::1]/test").is_err());
        assert!(is_public_http_url("file:///C:/Windows/win.ini").is_err());
        assert!(is_public_http_url("https://example.com/live/index.m3u8").is_ok());
    }

    #[test]
    fn validate_binary_override_checks_stem_and_file() {
        let tmp = std::env::temp_dir();
        let good = tmp.join("ffmpeg-test-bin.exe");
        let bad = tmp.join("calc.exe");
        std::fs::write(&good, b"x").unwrap();
        std::fs::write(&bad, b"x").unwrap();

        assert!(validate_binary_override(None, &["ffmpeg"], "FFmpeg").unwrap().is_none());
        assert!(validate_binary_override(Some("  "), &["ffmpeg"], "FFmpeg").unwrap().is_none());
        assert!(validate_binary_override(Some(good.to_str().unwrap()), &["ffmpeg"], "FFmpeg").is_ok());
        assert!(validate_binary_override(Some(bad.to_str().unwrap()), &["ffmpeg"], "FFmpeg").is_err());
        assert!(validate_binary_override(Some("Z:/nonexistent/ffmpeg.exe"), &["ffmpeg"], "FFmpeg").is_err());

        let _ = std::fs::remove_file(good);
        let _ = std::fs::remove_file(bad);
    }

    #[test]
    fn validate_stream_url_arg_blocks_flag_injection() {
        assert!(validate_stream_url_arg("--exec=calc.exe").is_err());
        assert!(validate_stream_url_arg("-i").is_err());
        assert!(validate_stream_url_arg("file:///etc/passwd").is_err());
        assert!(validate_stream_url_arg("http://127.0.0.1:9000/hls-relay/abc/playlist.m3u8").is_ok());
        assert!(validate_stream_url_arg("https://twitch.tv/shroud").is_ok());
        assert!(validate_stream_url_arg("rtmp://live.example.com/app/key").is_ok());
        assert!(validate_stream_url_arg("rtsp://cam.example.com/live/stream1").is_ok());
        assert!(validate_stream_url_arg("rtsps://cam.example.com/live/stream1").is_ok());
    }

    #[test]
    fn validate_proxy_url_checks_scheme_and_host() {
        assert_eq!(validate_proxy_url(None).unwrap(), None);
        assert_eq!(validate_proxy_url(Some("   ")).unwrap(), None);
        assert_eq!(
            validate_proxy_url(Some(" http://127.0.0.1:8080 ")).unwrap(),
            Some("http://127.0.0.1:8080".to_string())
        );
        assert_eq!(
            validate_proxy_url(Some("socks5h://127.0.0.1:1080")).unwrap(),
            Some("socks5h://127.0.0.1:1080".to_string())
        );
        assert!(validate_proxy_url(Some("--proxy=bad")).is_err());
        assert!(validate_proxy_url(Some("ftp://127.0.0.1:21")).is_err());
        assert!(validate_proxy_url(Some("127.0.0.1:8080")).is_err());
    }
}
