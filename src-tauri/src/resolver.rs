use crate::models::{Channel, EnginePreference, Platform, PlatformConfig};
use crate::tools::apply_no_window_tokio;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

const STREAMLINK_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
pub struct ResolvedStream {
    pub stream_url: String,
    pub http_headers: HashMap<String, String>,
    pub audio_url: Option<String>,
    pub audio_headers: HashMap<String, String>,
    pub resolution_label: Option<String>,
    #[allow(dead_code)]
    pub height: Option<u32>,
    pub skip_browser_cookies: bool,
    pub is_hls: bool,
    pub is_dash_segments: bool,
    pub resolved_by_streamlink: bool,
    pub resolved_cookie_path: Option<String>,
    pub resolved_cookie_browser: Option<String>,
    pub stream_title: Option<String>,
    pub viewer_count: Option<u64>,
    pub category: Option<String>,
}

fn extract_stream_metadata(json: &Value) -> (Option<String>, Option<u64>, Option<String>) {
    let raw_title = json
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            json.get("fulltitle")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            json.get("description")
                .and_then(Value::as_str)
                .and_then(|d| d.lines().next())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let stream_title = raw_title.map(|s| s.chars().take(160).collect::<String>().trim().to_string());

    let viewer_count = json
        .get("concurrent_view_count")
        .and_then(Value::as_u64)
        .or_else(|| {
            let is_live = json.get("is_live").and_then(Value::as_bool) == Some(true)
                || json.get("live_status").and_then(Value::as_str) == Some("is_live");
            if is_live {
                json.get("view_count").and_then(Value::as_u64)
            } else {
                None
            }
        });

    let category = json
        .get("categories")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find_map(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            json.get("category")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });

    (stream_title, viewer_count, category)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastRoomStatus {
    Public,
    Private(String),
    Offline,
    Unknown,
}

pub fn supports_fast_room_status(platform: Platform) -> bool {
    matches!(
        platform,
        Platform::Chaturbate
            | Platform::Stripchat
            | Platform::CamSoda
            | Platform::BongaCams
            | Platform::Cam4
            | Platform::MyFreeCams
            | Platform::SinParty
            | Platform::Bilibili
            | Platform::Bigo
    )
}

fn map_cam_status_token(raw: &str) -> FastRoomStatus {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return FastRoomStatus::Unknown;
    }
    if matches!(
        s.as_str(),
        "public" | "online" | "free" | "free_chat" | "live" | "nude" | "full_video"
    ) {
        return FastRoomStatus::Public;
    }
    if matches!(
        s.as_str(),
        "offline" | "off" | "not_found" | "closed" | "stopped" | "disabled" | "deleted" | "banned"
    ) {
        return FastRoomStatus::Offline;
    }
    if s.contains("away") || s == "idle" || s == "paused" || s == "brb" {
        return FastRoomStatus::Private("Streamer đang tạm vắng (Away)".to_string());
    }
    if s.contains("group") {
        return FastRoomStatus::Private("Phòng đang Group Show".to_string());
    }
    if s.contains("ticket")
        || s.contains("club")
        || s.contains("vip")
        || s == "limited"
        || s.contains("gold")
        || s.contains("member")
        || s.contains("exclusive")
    {
        return FastRoomStatus::Private("Phòng đang Ticket / VIP Show".to_string());
    }
    if s.contains("hidden") {
        return FastRoomStatus::Private("Phòng đang ẩn (Hidden)".to_string());
    }
    if s.contains("password") {
        return FastRoomStatus::Private("Phòng yêu cầu mật khẩu".to_string());
    }
    if s.contains("private")
        || s.contains("p2p")
        || s.contains("c2c")
        || s.contains("cam2cam")
        || s.contains("spy")
        || s.contains("voyeur")
        || s == "donotdisturb"
        || s == "invisible"
    {
        return FastRoomStatus::Private("Phòng đang ở chế độ riêng tư (Private)".to_string());
    }
    FastRoomStatus::Unknown
}

pub(crate) fn parse_chaturbate_status_json(json: &Value) -> FastRoomStatus {
    if let Some(rs) = json.get("room_status").and_then(Value::as_str) {
        let mapped = map_cam_status_token(rs);
        if mapped == FastRoomStatus::Public {
            // Confirm an HLS url is actually present when `url` (edge_hls_url_ajax)
            // or `hls_source` (chatvideocontext) field exists.
            if let Some(url) = json
                .get("url")
                .or_else(|| json.get("hls_source"))
                .and_then(Value::as_str)
            {
                if url.trim().is_empty() {
                    return FastRoomStatus::Unknown;
                }
            }
            return FastRoomStatus::Public;
        }
        if mapped != FastRoomStatus::Unknown {
            return mapped;
        }
    }
    FastRoomStatus::Unknown
}

pub(crate) fn parse_stripchat_status_json(json: &Value) -> FastRoomStatus {
    // Check geo-ban flags BEFORE status/isCamAvailable so geo-blocked rooms are never misclassified as Offline.
    let is_geo_banned = json
        .get("user")
        .and_then(|u| u.get("isGeoBanned"))
        .and_then(Value::as_bool)
        .or_else(|| {
            json.get("user")
                .and_then(|u| u.get("user"))
                .and_then(|u| u.get("isGeoBanned"))
                .and_then(Value::as_bool)
        })
        .or_else(|| {
            json.get("cam")
                .and_then(|c| c.get("isGeoBanned"))
                .and_then(Value::as_bool)
        })
        .unwrap_or(false);
    if is_geo_banned {
        return FastRoomStatus::Unknown;
    }

    let user_is_live = json
        .get("user")
        .and_then(|u| u.get("user"))
        .and_then(|u| u.get("isLive"))
        .and_then(Value::as_bool);
    let cam_avail = json
        .get("cam")
        .and_then(|c| c.get("isCamAvailable"))
        .and_then(Value::as_bool);

    let status_opt = json
        .get("user")
        .and_then(|u| u.get("user"))
        .and_then(|u| u.get("status"))
        .and_then(Value::as_str)
        .or_else(|| {
            json.get("user")
                .and_then(|u| u.get("status"))
                .and_then(Value::as_str)
        })
        .or_else(|| {
            json.get("cam")
                .and_then(|c| c.get("status"))
                .and_then(Value::as_str)
        });
    if let Some(st) = status_opt {
        if st.trim().eq_ignore_ascii_case("idle")
            && user_is_live == Some(false)
            && cam_avail == Some(false)
        {
            return FastRoomStatus::Offline;
        }
        let mapped = map_cam_status_token(st);
        if mapped == FastRoomStatus::Public {
            if user_is_live == Some(true) && cam_avail == Some(false) {
                // Transient public<->private or encoder restart; let full probe verify.
                return FastRoomStatus::Unknown;
            }
            if user_is_live == Some(false) || cam_avail == Some(false) {
                return FastRoomStatus::Offline;
            }
        }
        return mapped;
    }
    FastRoomStatus::Unknown
}

pub(crate) fn parse_camsoda_status_json(json: &Value) -> FastRoomStatus {
    if json
        .get("private")
        .and_then(Value::as_bool)
        .or_else(|| {
            json.get("user")
                .and_then(|u| u.get("chat"))
                .and_then(|c| c.get("private"))
                .and_then(Value::as_bool)
        })
        .unwrap_or(false)
    {
        return FastRoomStatus::Private("Phòng đang ở chế độ riêng tư (Private)".to_string());
    }
    if json.get("status").and_then(Value::as_bool) == Some(false) {
        let err_lower = json
            .get("error")
            .or_else(|| json.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if err_lower.contains("geo")
            || err_lower.contains("captcha")
            || err_lower.contains("limit")
            || err_lower.contains("rate")
        {
            return FastRoomStatus::Unknown;
        }
        if err_lower.contains("private") || err_lower.contains("away") {
            return FastRoomStatus::Private("Phòng đang ở chế độ riêng tư (Private)".to_string());
        }
        return FastRoomStatus::Offline;
    }
    let status_opt = json
        .get("status")
        .and_then(Value::as_str)
        .or_else(|| {
            json.get("user")
                .and_then(|u| u.get("chat"))
                .and_then(|c| c.get("status"))
                .and_then(Value::as_str)
        })
        .or_else(|| {
            json.get("user")
                .and_then(|u| u.get("status"))
                .and_then(Value::as_str)
        });
    if let Some(st) = status_opt {
        let mapped = map_cam_status_token(st);
        if mapped == FastRoomStatus::Public {
            if let Some(stream_name) = json
                .get("stream")
                .and_then(|s| s.get("stream_name"))
                .and_then(Value::as_str)
            {
                if stream_name.trim().is_empty() {
                    return FastRoomStatus::Unknown;
                }
            }
        }
        return mapped;
    }
    FastRoomStatus::Unknown
}

pub(crate) fn parse_bongacams_status_json(json: &Value) -> FastRoomStatus {
    if json.get("status").and_then(Value::as_str) == Some("error") {
        let msg = json
            .get("errorMessage")
            .or_else(|| json.get("error").and_then(|e| e.get("message")))
            .or_else(|| json.get("error"))
            .or_else(|| json.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if msg.is_empty() {
            return FastRoomStatus::Unknown;
        }
        if msg.contains("geo")
            || msg.contains("captcha")
            || msg.contains("cloudflare")
            || msg.contains("blocked")
            || msg.contains("limit")
            || msg.contains("rate")
        {
            return FastRoomStatus::Unknown;
        }
        if msg.contains("room is private")
            || msg.contains("private show")
            || msg.contains("in a private")
        {
            return FastRoomStatus::Private("Phòng đang ở chế độ riêng tư (Private)".to_string());
        }
        if msg.contains("performer is away")
            || msg.contains("model is away")
            || msg.contains("is away")
        {
            return FastRoomStatus::Private("Streamer đang tạm vắng (Away)".to_string());
        }
        if msg.contains("offline")
            || msg.contains("not found")
            || msg.contains("closed")
            || msg.contains("not live")
        {
            return FastRoomStatus::Offline;
        }
        return FastRoomStatus::Unknown;
    }
    let video_server_url = json
        .get("localData")
        .and_then(|l| l.get("videoServerUrl"))
        .and_then(Value::as_str);
    let show_type = json
        .get("performerData")
        .and_then(|p| p.get("showType").or_else(|| p.get("show_type")))
        .and_then(Value::as_str)
        .or_else(|| {
            video_server_url
                .filter(|u| !u.trim().is_empty())
                .map(|_| "public")
        });
    if let Some(st) = show_type {
        let mapped = map_cam_status_token(st);
        if mapped == FastRoomStatus::Public
            && video_server_url.map(|u| u.trim().is_empty()).unwrap_or(false)
        {
            return FastRoomStatus::Unknown;
        }
        return mapped;
    }
    FastRoomStatus::Unknown
}

pub(crate) fn parse_cam4_status_json(json: &Value) -> FastRoomStatus {
    if json.get("online").and_then(Value::as_bool) == Some(false) {
        return FastRoomStatus::Offline;
    }
    if let Some(view_mode) = json.get("viewMode").and_then(Value::as_str) {
        let mapped = map_cam_status_token(view_mode);
        if mapped != FastRoomStatus::Public && mapped != FastRoomStatus::Unknown {
            return mapped;
        }
    }
    let can_use_cdn = json.get("canUseCDN").and_then(Value::as_bool) == Some(true);
    let has_cdn_url = json
        .get("cdnURL")
        .and_then(Value::as_str)
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if can_use_cdn && has_cdn_url {
        return FastRoomStatus::Public;
    }
    FastRoomStatus::Unknown
}

pub(crate) fn parse_bilibili_status_json(json: &Value) -> FastRoomStatus {
    if json.get("code").and_then(Value::as_i64) != Some(0) {
        return FastRoomStatus::Unknown;
    }
    match json
        .get("data")
        .and_then(|d| d.get("live_status"))
        .and_then(Value::as_i64)
    {
        Some(1) => FastRoomStatus::Public,
        Some(0) | Some(2) => FastRoomStatus::Offline,
        _ => FastRoomStatus::Unknown,
    }
}

fn is_ipv6_proxy_url(proxy_url: Option<&str>) -> bool {
    proxy_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|p| reqwest::Url::parse(p).ok())
        .and_then(|u| u.host_str().map(|h| h.starts_with('[') || h.contains(':')))
        .unwrap_or(false)
}

fn build_fast_status_client(proxy_url: Option<&str>, force_ipv4: bool) -> Option<reqwest::Client> {
    type FastStatusClientPool =
        std::sync::Mutex<HashMap<(Option<String>, bool), reqwest::Client>>;
    static CLIENTS: std::sync::OnceLock<FastStatusClientPool> = std::sync::OnceLock::new();

    let trimmed_proxy = proxy_url.map(str::trim).filter(|s| !s.is_empty());
    let key = (trimmed_proxy.map(str::to_string), force_ipv4);
    let cache = CLIENTS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));

    if let Ok(guard) = cache.lock() {
        if let Some(existing) = guard.get(&key) {
            return Some(existing.clone());
        }
    }

    let mut fast_headers = reqwest::header::HeaderMap::new();
    fast_headers.insert(
        reqwest::header::ACCEPT_LANGUAGE,
        reqwest::header::HeaderValue::from_static("en-US,en;q=0.9"),
    );

    let mut builder = reqwest::Client::builder()
        .use_native_tls()
        .default_headers(fast_headers)
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(7))
        .pool_idle_timeout(std::time::Duration::from_secs(60))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36");

    if force_ipv4 && !is_ipv6_proxy_url(trimmed_proxy) {
        builder = builder.local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    }
    if let Some(p) = trimmed_proxy {
        // Never silently fall back to a direct connection if proxy parsing fails (prevents IP leak).
        let proxy = match reqwest::Proxy::all(p) {
            Ok(px) => px,
            Err(e) => {
                crate::logger::warn(&format!("Invalid proxy URL '{}': {}", p, e));
                return None;
            }
        };
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    let client = builder.build().ok()?;
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 16 {
            guard.clear();
        }
        guard.insert(key, client.clone());
    }
    Some(client)
}

fn extract_clean_slug(channel: &Channel) -> Option<String> {
    let raw = channel.streamer_slug.trim();
    if !raw.is_empty()
        && raw.len() <= 80
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Some(raw.to_string());
    }
    let parsed = reqwest::Url::parse(&channel.url).ok()?;
    let seg = parsed
        .path_segments()?
        .find(|s| !s.trim().is_empty())?
        .trim();
    if !seg.is_empty()
        && seg.len() <= 80
        && seg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        Some(seg.to_string())
    } else {
        None
    }
}

/// Lightweight (~200-500ms) JSON room-status check for cam platforms.
/// Returns `FastRoomStatus::Unknown` on any network/Cloudflare/parse issue so callers fall back to yt-dlp.
pub async fn check_cam_room_status_fast(
    channel: &Channel,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> FastRoomStatus {
    if !supports_fast_room_status(channel.platform) {
        return FastRoomStatus::Unknown;
    }
    let Some(slug) = extract_clean_slug(channel) else {
        return FastRoomStatus::Unknown;
    };
    let Some(client) = build_fast_status_client(effective_proxy, force_ipv4) else {
        return FastRoomStatus::Unknown;
    };

    match channel.platform {
        Platform::Chaturbate => {
            // Primary: lightweight edge HLS AJAX endpoint returning exact `room_status`
            if let Ok(resp) = client
                .post("https://chaturbate.com/get_edge_hls_url_ajax/")
                .header("Origin", "https://chaturbate.com")
                .header("Referer", format!("https://chaturbate.com/{}/", slug))
                .header("X-Requested-With", "XMLHttpRequest")
                .header("Accept", "application/json, text/javascript, */*; q=0.01")
                .form(&[("room_slug", slug.as_str()), ("bandwidth", "high")])
                .send()
                .await
            {
                if resp.status() == reqwest::StatusCode::NOT_FOUND {
                    return FastRoomStatus::Unknown;
                }
                if resp.status().is_success() {
                    if let Ok(text) = resp.text().await {
                        if let Ok(json) = serde_json::from_str::<Value>(&text) {
                            let parsed = parse_chaturbate_status_json(&json);
                            if parsed != FastRoomStatus::Unknown {
                                return parsed;
                            }
                        }
                    }
                }
            }

            // Secondary: chatvideocontext JSON endpoint
            if let Ok(resp) = client
                .get(format!("https://chaturbate.com/api/chatvideocontext/{}/", slug))
                .header("Origin", "https://chaturbate.com")
                .header("Referer", format!("https://chaturbate.com/{}/", slug))
                .header("X-Requested-With", "XMLHttpRequest")
                .header("Accept", "application/json")
                .send()
                .await
            {
                if resp.status() == reqwest::StatusCode::NOT_FOUND {
                    return FastRoomStatus::Unknown;
                }
                if resp.status().is_success() {
                    if let Ok(text) = resp.text().await {
                        if let Ok(json) = serde_json::from_str::<Value>(&text) {
                            return parse_chaturbate_status_json(&json);
                        }
                    }
                }
            }
            FastRoomStatus::Unknown
        }
        Platform::Stripchat => {
            if let Ok(resp) = client
                .get(format!(
                    "https://stripchat.com/api/front/v2/models/username/{}/cam",
                    slug
                ))
                .header("Origin", "https://stripchat.com")
                .header("Referer", format!("https://stripchat.com/{}", slug))
                .header("Accept", "application/json")
                .send()
                .await
            {
                if resp.status() == reqwest::StatusCode::NOT_FOUND {
                    return FastRoomStatus::Unknown;
                }
                if resp.status().is_success() {
                    if let Ok(text) = resp.text().await {
                        if let Ok(json) = serde_json::from_str::<Value>(&text) {
                            let parsed = parse_stripchat_status_json(&json);
                            if parsed != FastRoomStatus::Unknown {
                                return parsed;
                            }
                        }
                    }
                }
            }
            // Fallback to Stripchat public v4 search API (works even when v2 /cam returns HTTP 418)
            for tag in ["girls", "couples", "men", "trans"] {
                let search_url = format!(
                    "https://stripchat.com/api/front/v4/models/search/group/username?query={}&limit=5&primaryTag={}",
                    slug, tag
                );
                if let Ok(resp) = client
                    .get(&search_url)
                    .header("Origin", "https://stripchat.com")
                    .header("Referer", "https://stripchat.com/")
                    .header("Accept", "application/json")
                    .send()
                    .await
                {
                    if matches!(
                        resp.status(),
                        reqwest::StatusCode::TOO_MANY_REQUESTS
                            | reqwest::StatusCode::IM_A_TEAPOT
                            | reqwest::StatusCode::FORBIDDEN
                    ) {
                        // Back off immediately on WAF/418/429 instead of bursting 3 more queries.
                        return FastRoomStatus::Unknown;
                    }
                    if !resp.status().is_success() {
                        continue;
                    }
                    if let Ok(text) = resp.text().await {
                        if let Ok(json) = serde_json::from_str::<Value>(&text) {
                            if let Some(models) = json.get("models").and_then(Value::as_array) {
                                if let Some(found) = models.iter().find(|m| {
                                    m.get("username")
                                        .and_then(Value::as_str)
                                        .map(|u| u.eq_ignore_ascii_case(&slug))
                                        .unwrap_or(false)
                                }) {
                                    if found.get("isGeoBanned").and_then(Value::as_bool) == Some(true) {
                                        return FastRoomStatus::Unknown;
                                    }
                                    let is_live = found.get("isLive").and_then(Value::as_bool);
                                    let cam_avail = found.get("isCamAvailable").and_then(Value::as_bool);
                                    if let Some(st) = found.get("status").and_then(Value::as_str) {
                                        let mapped = map_cam_status_token(st);
                                        if mapped == FastRoomStatus::Public {
                                            return if is_live == Some(false) || cam_avail == Some(false) {
                                                FastRoomStatus::Offline
                                            } else {
                                                FastRoomStatus::Public
                                            };
                                        }
                                        if mapped != FastRoomStatus::Unknown {
                                            return mapped;
                                        }
                                    }
                                    if is_live == Some(false) {
                                        return FastRoomStatus::Offline;
                                    }
                                    if is_live == Some(true) {
                                        return FastRoomStatus::Public;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            FastRoomStatus::Unknown
        }
        Platform::CamSoda => {
            if let Ok(resp) = client
                .get(format!("https://www.camsoda.com/api/v1/chat/react/{}", slug))
                .header("Origin", "https://www.camsoda.com")
                .header("Referer", format!("https://www.camsoda.com/{}", slug))
                .header("Accept", "application/json")
                .send()
                .await
            {
                if resp.status() == reqwest::StatusCode::NOT_FOUND {
                    return FastRoomStatus::Unknown;
                }
                if resp.status().is_success() {
                    if let Ok(text) = resp.text().await {
                        if let Ok(json) = serde_json::from_str::<Value>(&text) {
                            return parse_camsoda_status_json(&json);
                        }
                    }
                }
            }
            FastRoomStatus::Unknown
        }
        Platform::BongaCams => {
            if let Ok(resp) = client
                .post("https://bongacams.com/tools/amf.php")
                .header("Origin", "https://bongacams.com")
                .header("Referer", format!("https://bongacams.com/{}", slug))
                .header("X-Requested-With", "XMLHttpRequest")
                .header("Accept", "application/json")
                .form(&[
                    ("method", "getRoomData"),
                    ("args[]", slug.as_str()),
                    ("args[]", "false"),
                ])
                .send()
                .await
            {
                if resp.status() == reqwest::StatusCode::NOT_FOUND {
                    return FastRoomStatus::Unknown;
                }
                if resp.status().is_success() {
                    if let Ok(text) = resp.text().await {
                        if let Ok(json) = serde_json::from_str::<Value>(&text) {
                            return parse_bongacams_status_json(&json);
                        }
                    }
                }
            }
            FastRoomStatus::Unknown
        }
        Platform::Cam4 => {
            if let Ok(resp) = client
                .get(format!(
                    "https://www.cam4.com/rest/v1.0/profile/{}/streamInfo",
                    slug
                ))
                .header("Origin", "https://www.cam4.com")
                .header("Referer", format!("https://www.cam4.com/{}", slug))
                .header("Accept", "application/json")
                .send()
                .await
            {
                if resp.status() == reqwest::StatusCode::NO_CONTENT {
                    return FastRoomStatus::Offline;
                }
                if resp.status() == reqwest::StatusCode::NOT_FOUND {
                    return FastRoomStatus::Unknown;
                }
                if resp.status().is_success() {
                    if let Ok(text) = resp.text().await {
                        if let Ok(json) = serde_json::from_str::<Value>(&text) {
                            return parse_cam4_status_json(&json);
                        }
                    }
                }
            }
            FastRoomStatus::Unknown
        }
        Platform::MyFreeCams => {
            crate::mfc::check_mfc_room_status_fast(&slug, effective_proxy, force_ipv4).await
        }
        Platform::SinParty => {
            crate::sinparty::check_sinparty_room_status_fast(channel, effective_proxy, force_ipv4)
                .await
        }
        Platform::Bilibili => {
            if !slug.chars().all(|c| c.is_ascii_digit()) {
                return FastRoomStatus::Unknown;
            }
            if let Ok(resp) = client
                .get(format!(
                    "https://api.live.bilibili.com/room/v1/Room/get_info?room_id={}",
                    slug
                ))
                .header("Referer", "https://live.bilibili.com/")
                .header("Accept", "application/json")
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(text) = resp.text().await {
                        if let Ok(json) = serde_json::from_str::<Value>(&text) {
                            return parse_bilibili_status_json(&json);
                        }
                    }
                }
            }
            FastRoomStatus::Unknown
        }
        Platform::Bigo => {
            if let Ok(resp) = client
                .post("https://ta.bigo.tv/official_website/studio/getInternalStudioInfo")
                .header("Referer", format!("https://www.bigo.tv/{}", slug))
                .header("Accept", "application/json")
                .form(&[("siteId", slug.as_str()), ("verify", "")])
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(text) = resp.text().await {
                        if let Ok(json) = serde_json::from_str::<Value>(&text) {
                            if let Some(data) = json.get("data") {
                                let has_stream = data
                                    .get("hls_src")
                                    .and_then(Value::as_str)
                                    .is_some_and(|s| s.starts_with("http"))
                                    || data
                                        .get("cdn_src")
                                        .and_then(Value::as_array)
                                        .is_some_and(|a| !a.is_empty());
                                if has_stream {
                                    return FastRoomStatus::Public;
                                }
                                if data.get("needLogin").and_then(Value::as_bool) == Some(true) {
                                    return FastRoomStatus::Unknown;
                                }
                                if data.get("alive").and_then(Value::as_i64) == Some(0) {
                                    return FastRoomStatus::Offline;
                                }
                            }
                        }
                    }
                }
            }
            FastRoomStatus::Unknown
        }
        _ => FastRoomStatus::Unknown,
    }
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum ProbeResult {
    Live(ResolvedStream),
    Offline,
    AwayOrPrivate(String),
    RateLimited(String),
    LoginRequired(String),
    GeoBlocked(String),
    Error(String),
}

pub fn is_browser_cookie_db_error(stderr: &str) -> bool {
    let lower = stderr.to_lowercase();
    (lower.contains("could not copy") && lower.contains("cookie database"))
        || (lower.contains("could not find") && lower.contains("cookies database"))
        || (lower.contains("failed to decrypt")
            && (lower.contains("cookie")
                || lower.contains("dpapi")
                || lower.contains("app-bound")))
        || (lower.contains("cookies from browser") && lower.contains("permission"))
}

fn strip_ytdlp_error_prefix(stderr: &str) -> String {
    static PREFIX_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = PREFIX_RE.get_or_init(|| {
        regex::Regex::new(r"(?im)^(?:\s*(?:error|warning):\s*)?(?:\[[^\]]+\]\s+[^:\r\n]+:\s*)")
            .expect("valid regex")
    });
    stderr
        .lines()
        .map(|line| re.replace(line, "").into_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_impersonate_unavailable_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("impersonate")
        && (lower.contains("not available")
            || lower.contains("curl_cffi")
            || lower.contains("unsupported"))
}

fn is_js_runtimes_unsupported_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("--js-runtimes")
        && (lower.contains("no such option") || lower.contains("unrecognized arguments"))
}

fn find_runtime_on_path_or_fallback(
    exe_name: &str,
    fallback_paths: &[std::path::PathBuf],
) -> Option<Option<std::path::PathBuf>> {
    if let Some(path_os) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_os) {
            if dir.join(exe_name).is_file() {
                return Some(None);
            }
        }
    }
    for cand in fallback_paths {
        if cand.is_file() {
            return Some(Some(cand.clone()));
        }
    }
    None
}

pub(crate) fn build_ytdlp_js_runtime_args(platform: Platform, url: &str) -> Vec<String> {
    let is_youtube = platform == Platform::YouTube
        || (platform == Platform::Generic
            && reqwest::Url::parse(url)
                .ok()
                .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
                .map(|h| {
                    h == "youtube.com"
                        || h.ends_with(".youtube.com")
                        || h == "youtu.be"
                })
                .unwrap_or(false));
    if !is_youtube {
        return Vec::new();
    }

    static JS_RUNTIME_ARGS_CACHE: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    JS_RUNTIME_ARGS_CACHE
        .get_or_init(|| {
            let user_profile = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from);
            let mut deno_fallbacks = Vec::new();
            let mut bun_fallbacks = Vec::new();
            if let Some(home) = user_profile {
                deno_fallbacks.push(home.join(".deno").join("bin").join("deno.exe"));
                bun_fallbacks.push(home.join(".bun").join("bin").join("bun.exe"));
            }
            let node_fallbacks = vec![
                std::path::PathBuf::from(r"C:\Program Files\nodejs\node.exe"),
                std::path::PathBuf::from(r"C:\Program Files (x86)\nodejs\node.exe"),
            ];

            let specs: &[(&str, &str, &[std::path::PathBuf])] = &[
                ("deno", "deno.exe", &deno_fallbacks),
                ("node", "node.exe", &node_fallbacks),
                ("bun", "bun.exe", &bun_fallbacks),
                ("quickjs", "qjs.exe", &[]),
            ];

            let mut args = Vec::with_capacity(specs.len() * 2);
            for &(name, exe_name, fallbacks) in specs {
                let value = match find_runtime_on_path_or_fallback(exe_name, fallbacks) {
                    Some(Some(explicit_path)) => format!("{}:{}", name, explicit_path.display()),
                    _ => name.to_string(),
                };
                args.push("--js-runtimes".to_string());
                args.push(value);
            }
            args
        })
        .clone()
}

pub fn classify_probe_error(stderr: &str) -> ProbeResult {
    static AWAY_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RATE_429_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static SPY_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static URL_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();

    let stripped = strip_ytdlp_error_prefix(stderr);
    // Strip URLs before keyword/word-boundary checks so slugs like `cast-away` or `my-offline-tv`
    // inside error messages never misclassify room state.
    let url_re = URL_RE.get_or_init(|| regex::Regex::new(r"https?://\S+").expect("valid regex"));
    let stripped_no_urls = url_re.replace_all(&stripped, " ");
    let lower = stripped_no_urls.to_lowercase();
    let raw_lower = stderr.to_lowercase();

    // 1. Geo-blocked (checked BEFORE generic "blocked")
    if lower.contains("not available in your country")
        || lower.contains("unavailable in your country")
        || lower.contains("country is blocked")
        || lower.contains("geo-restricted")
        || lower.contains("geo restricted")
        || lower.contains("geo blocked")
        || lower.contains("geo-blocked")
        || lower.contains("geo-banned")
        || lower.contains("geobanned")
        || lower.contains("country blocked")
        || lower.contains("region locked")
        || lower.contains("not available in your region")
        || lower.contains("http error 451")
    {
        return ProbeResult::GeoBlocked(
            "Luồng bị giới hạn theo vùng địa lý (hãy thử cấu hình Proxy)".to_string(),
        );
    }

    // 2. Browser cookie database locked/encrypted on Windows
    if is_browser_cookie_db_error(stderr) {
        return ProbeResult::LoginRequired(
            "Không đọc được Cookie trình duyệt (Chrome/Edge đang mở và khóa file). Hãy tắt chọn Cookie trình duyệt hoặc dùng file cookies.txt"
                .to_string(),
        );
    }

    // 2b. Missing impersonate dependency (curl_cffi)
    if is_impersonate_unavailable_error(stderr) {
        return ProbeResult::Error(
            "yt-dlp chưa có module curl_cffi để giả lập trình duyệt (hãy cập nhật yt-dlp hoặc tắt Impersonate)".to_string(),
        );
    }

    // 2b-2. YouTube EJS / JS challenge failure when no JS runtime (Node.js / Deno) is enabled
    if lower.contains("n challenge solving failed")
        || lower.contains("no supported javascript runtime")
    {
        return ProbeResult::Error(
            "yt-dlp không giải được thử thách JS của YouTube (cần cài Node.js hoặc Deno trên máy)".to_string(),
        );
    }

    // 2c. Proxy auth / connectivity errors (407)
    if lower.contains("http error 407")
        || lower.contains("407 proxy authentication")
        || lower.contains("proxyerror")
        || lower.contains("unable to connect to proxy")
    {
        return ProbeResult::Error(
            "Lỗi kết nối hoặc xác thực Proxy (407 — hãy kiểm tra địa chỉ/tài khoản Proxy)".to_string(),
        );
    }

    // 3. Login / Cookie required
    if lower.contains("login required")
        || lower.contains("http error 401")
        || lower.contains("401 unauthorized")
        || lower.contains("sign in to confirm")
        || lower.contains("sign in to watch")
        || lower.contains("you must log in")
        || lower.contains("please log in")
        || lower.contains("log in to continue")
        || lower.contains("members-only")
        || lower.contains("members only")
        || lower.contains("subscriber-only")
        || lower.contains("subscribers-only")
        || lower.contains("only available to subscribers")
        || lower.contains("accounts/login")
        || lower.contains("cookies are needed")
        || lower.contains("use --cookies")
        || lower.contains("requires authentication")
        || lower.contains("this video is only available for registered users")
        || lower.contains("age-restricted")
        || lower.contains("age-gated")
        || lower.contains("18+ only")
        || lower.contains("19+ only")
        || lower.contains("age 19+")
        || lower.contains("adult only")
    {
        return ProbeResult::LoginRequired(
            "Kênh yêu cầu đăng nhập / Cookie trình duyệt (vào Cài đặt để chọn Cookie)".to_string(),
        );
    }

    // 4. Rate-limit / Cloudflare / bot challenge -> never attempt bypass, report cleanly
    let rate_429_re = RATE_429_RE.get_or_init(|| {
        regex::Regex::new(r"\b(?:http error 429|status(?: code)? 429|code 429|429 too many requests)\b")
            .expect("valid regex")
    });
    if rate_429_re.is_match(&lower)
        || lower.contains("too many requests")
        || lower.contains("http error 406")
        || lower.contains("http error 418")
        || lower.contains("cloudflare")
        || lower.contains("captcha")
        || lower.contains("turnstile")
        || lower.contains("bot challenge")
        || lower.contains("security challenge")
    {
        return ProbeResult::RateLimited(
            "Bị giới hạn tốc độ hoặc lớp WAF/chống bot (406/418/429 — hãy kiểm tra Impersonate, Cookie hoặc Proxy)".to_string(),
        );
    }

    // 5. Room states: private, away, group, hidden, ticket, password, club, spy, p2p
    // Checked BEFORE generic HTTP 403 so rooms transitioning to private/away are never misclassified as RateLimited.
    let away_re = AWAY_RE.get_or_init(|| {
        regex::Regex::new(r"\b(?:model|performer|room|broadcaster|streamer)\s+(?:is\s+)?(?:temporarily\s+)?away\b")
            .expect("valid regex")
    });
    let spy_re = SPY_RE
        .get_or_init(|| regex::Regex::new(r"\bspy(?:ing)?\s+(?:show|mode|on)\b").expect("valid regex"));
    let is_room_password = (lower.contains("password protected")
        || lower.contains("password-protected")
        || lower.contains("requires a password")
        || lower.contains("room password"))
        && !lower.contains("proxy");
    if lower.contains("private show")
        || lower.contains("in a private")
        || lower.contains("room is currently private")
        || lower.contains("is private")
        || lower.contains("private mode")
        || lower.contains("group show")
        || lower.contains("ticket show")
        || lower.contains("club show")
        || lower.contains("room is hidden")
        || lower.contains("is hidden")
        || lower.contains("hidden show")
        || is_room_password
        || lower.contains("voyeur")
        || lower.contains("cam2cam")
        || lower.contains("p2p show")
        || lower.contains("p2p mode")
        || lower.contains("p2pvoice")
        || lower.contains("p2p voice")
        || lower.contains("gold show")
        || spy_re.is_match(&lower)
        || lower.contains("performer is away")
        || lower.contains("model is away")
        || lower.contains("temporarily away")
        || away_re.is_match(&lower)
    {
        let reason = if away_re.is_match(&lower) {
            "Streamer đang tạm vắng (Away)".to_string()
        } else if lower.contains("group") {
            "Phòng đang Group Show".to_string()
        } else if lower.contains("ticket") || lower.contains("club") || lower.contains("gold show") {
            "Phòng đang Ticket / VIP Show".to_string()
        } else if lower.contains("private") || lower.contains("p2p") || lower.contains("cam2cam") {
            "Phòng đang ở chế độ riêng tư (Private)".to_string()
        } else {
            "Phòng đang tạm ẩn / yêu cầu quyền xem".to_string()
        };
        return ProbeResult::AwayOrPrivate(reason);
    }

    // 6. Offline / scheduled / not live / ended
    static OFFLINE_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let offline_re = OFFLINE_RE.get_or_init(|| regex::Regex::new(r"\boffline\b").expect("valid regex"));
    if offline_re.is_match(&lower)
        || lower.contains("not live")
        || lower.contains("is not currently live")
        || lower.contains("this channel is not currently live")
        || lower.contains("the channel is not currently live")
        || lower.contains("user is currently not live")
        || lower.contains("the live room is not live")
        || lower.contains("is not live")
        || lower.contains("not broadcasting")
        || lower.contains("is not streaming")
        || lower.contains("not streaming")
        || lower.contains("not online")
        || lower.contains("currently offline")
        || lower.contains("model is offline")
        || lower.contains("model is currently idle")
        || lower.contains("stream is offline")
        || lower.contains("room is offline")
        || lower.contains("channel is offline")
        || lower.contains("room is closed")
        || lower.contains("host is offline")
        || lower.contains("no live stream")
        || lower.contains("no playable streams found")
        || lower.contains("no active streams found")
        || lower.contains("未开播")
        || lower.contains("直播未开始")
        || lower.contains("房间不存在")
        || lower.contains("this live event will begin")
        || lower.contains("upcoming live event")
        || lower.contains("scheduled to start")
        || lower.contains("scheduled broadcast")
        || lower.contains("premieres in")
        || (lower.contains("no video formats")
            && !lower.contains("please report")
            && !raw_lower.contains("[youtube]"))
        || lower.contains("live has ended")
        || lower.contains("live video has ended")
        || lower.contains("this live event has ended")
        || lower.contains("live stream recording is not available")
        || lower.contains("livestream is null")
        || lower.contains("broadcast has ended")
        || lower.contains("stream has ended")
        || lower.contains("no video stream found")
        || lower.contains("live room is closed")
        || lower.contains("room has been closed")
        || lower.contains("anchor is not live")
        || lower.contains("streamer is not live")
        || lower.contains("broadcaster is offline")
        || lower.contains("broadcaster is not online")
        || lower.contains("no live broadcast")
        || lower.contains("broadcast is not available")
        || lower.contains("the room is not broadcasting")
        || lower.contains("this video is a live stream that has not started")
        || lower.contains("is currently offline")
        || (lower.contains("unable to extract") && lower.contains("offline"))
    {
        return ProbeResult::Offline;
    }

    // 6b. Channel / room genuinely not found (404 / deleted / renamed)
    if lower.contains("http error 404")
        || lower.contains("404 not found")
        || lower.contains("does not exist")
        || lower.contains("user not found")
        || lower.contains("channel not found")
        || lower.contains("room not found")
        || lower.contains("account has been terminated")
        || lower.contains("this account doesn't exist")
    {
        return ProbeResult::Error(
            "Không tìm thấy kênh/phòng trên nền tảng (404 — hãy kiểm tra lại URL hoặc tên kênh đã đổi)".to_string(),
        );
    }

    // 7. HTTP 403 / CDN access denied -> back off with accurate explanation
    let is_account_block =
        lower.contains("account is blocked") || lower.contains("broadcaster blocked");
    if lower.contains("http error 403")
        || lower.contains("403 forbidden")
        || lower.contains("access denied")
        || (lower.contains("blocked") && !is_account_block)
    {
        return ProbeResult::RateLimited(
            "Nền tảng hoặc CDN từ chối truy cập (403 Forbidden — kiểm tra VPN/WARP, Proxy chuyên dụng hoặc cập nhật yt-dlp)".to_string(),
        );
    }

    // 8. Transient upstream 500/502/503/504 server errors
    if lower.contains("http error 500")
        || lower.contains("500 internal server error")
        || lower.contains("http error 502")
        || lower.contains("http error 503")
        || lower.contains("http error 504")
        || lower.contains("502 bad gateway")
        || lower.contains("503 service unavailable")
        || lower.contains("504 gateway timeout")
    {
        return ProbeResult::Error(
            "Máy chủ nền tảng tạm thời quá tải (500/502/503/504) — sẽ tự kiểm tra lại".to_string(),
        );
    }

    // 9. ISP DNS / SNI / TLS connection reset blocks
    if raw_lower.contains("getaddrinfo failed")
        || raw_lower.contains("failed to resolve")
        || raw_lower.contains("name or service not known")
        || raw_lower.contains("nodename nor servname")
    {
        return ProbeResult::Error(
            "Không phân giải được tên miền (có thể bị nhà mạng chặn DNS — bật WARP/VPN hoặc cấu hình Proxy chuyên dụng)"
                .to_string(),
        );
    }

    if raw_lower.contains("connection reset")
        || raw_lower.contains("winerror 10054")
        || raw_lower.contains("unexpected_eof")
        || raw_lower.contains("connection aborted")
        || raw_lower.contains("remote end closed connection")
        || raw_lower.contains("ssl:")
        || raw_lower.contains("timed out")
    {
        return ProbeResult::Error(
            "Kết nối bị ngắt hoặc chặn TLS/SNI từ nhà mạng/CDN (hãy thử bật WARP/VPN hoặc nhập Proxy chuyên dụng)"
                .to_string(),
        );
    }

    let summary_line = stderr
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("ERROR:") || l.starts_with("error:"))
        .or_else(|| stderr.lines().map(str::trim).rfind(|l| !l.is_empty()))
        .unwrap_or("Không kiểm tra được trạng thái luồng");

    let shortened: String = summary_line.chars().take(160).collect();
    ProbeResult::Error(shortened)
}

pub fn classify_probe_error_for_platform(
    platform: Platform,
    channel_url: &str,
    stderr: &str,
) -> ProbeResult {
    let base = classify_probe_error(stderr);
    if !matches!(base, ProbeResult::Error(_)) {
        return base;
    }
    let lower = stderr.to_lowercase();
    match platform {
        Platform::YouTube if lower.contains("no video formats") => {
            return ProbeResult::Error(
                "YouTube không trả về định dạng video hợp lệ (cần Node.js/Deno để giải thử thách JS hoặc cập nhật yt-dlp)".to_string(),
            );
        }
        Platform::Stripchat if lower.contains("unable to extract stream host") => {
            return ProbeResult::Error(
                "Lỗi tương thích Stripchat (extractor yt-dlp không trích xuất được stream host — đang chờ bản vá từ yt-dlp)".to_string(),
            );
        }
        Platform::Facebook
            if lower.contains("unsupported url")
                && channel_url
                    .to_ascii_lowercase()
                    .trim_end_matches('/')
                    .ends_with("/live") =>
        {
            return ProbeResult::Offline;
        }
        Platform::Cam4
            if lower.contains("failed to obtain m3u8 url") =>
        {
            return ProbeResult::Offline;
        }
        Platform::Bilibili
            if lower.contains("[bililive]") && lower.contains(": ; please report") =>
        {
            return ProbeResult::Offline;
        }
        _ => {}
    }
    base
}

fn extract_headers(val: &Value) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Some(obj) = val.as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                let clean_k = k.replace(['\0', '\r', '\n'], "");
                let clean_v = s.replace(['\0', '\r', '\n'], "");
                if !clean_k.is_empty() {
                    map.insert(clean_k, clean_v);
                }
            }
        }
    }
    map
}

fn inject_json_cookies(headers: &mut HashMap<String, String>, json: &Value) {
    if headers.keys().any(|k| k.eq_ignore_ascii_case("cookie")) {
        return;
    }
    if let Some(raw) = json.get("cookies").and_then(Value::as_str) {
        let clean = raw.replace(['\0', '\r', '\n'], "").trim().to_string();
        if !clean.is_empty() {
            headers.insert("Cookie".to_string(), clean);
        }
    }
}

fn merge_headers(top: &HashMap<String, String>, fmt: &Value) -> HashMap<String, String> {
    let mut headers = top.clone();
    if let Some(fh) = fmt.get("http_headers") {
        for (k, v) in extract_headers(fh) {
            headers.retain(|existing, _| !existing.eq_ignore_ascii_case(&k));
            headers.insert(k, v);
        }
    }
    inject_json_cookies(&mut headers, fmt);
    headers
}

fn ensure_header_if_absent(headers: &mut HashMap<String, String>, name: &str, value: &str) {
    if !headers.keys().any(|k| k.eq_ignore_ascii_case(name)) {
        headers.insert(name.to_string(), value.to_string());
    }
}

fn platform_origin_referer(platform: Platform, url: &str) -> Option<(String, String)> {
    let default_origin = match platform {
        Platform::Chaturbate => "https://chaturbate.com",
        Platform::Stripchat => "https://stripchat.com",
        Platform::BongaCams => "https://bongacams.com",
        Platform::Cam4 => "https://www.cam4.com",
        Platform::CamSoda => "https://www.camsoda.com",
        Platform::MyFreeCams => "https://www.myfreecams.com",
        Platform::SinParty => "https://sinparty.com",
        Platform::Kick => "https://kick.com",
        Platform::TikTok => "https://www.tiktok.com",
        Platform::Bilibili => "https://live.bilibili.com",
        Platform::Bigo => "https://www.bigo.tv",
        Platform::TwitCasting => "https://twitcasting.tv",
        Platform::Twitch => "https://www.twitch.tv",
        Platform::Facebook => "https://www.facebook.com",
        _ => return None,
    };
    let origin = reqwest::Url::parse(url)
        .ok()
        .and_then(|parsed| {
            let scheme = parsed.scheme();
            if scheme != "http" && scheme != "https" {
                return None;
            }
            let host = parsed.host_str()?;
            Some(format!("{}://{}", scheme, host))
        })
        .unwrap_or_else(|| default_origin.to_string());
    let referer = format!("{}/", origin);
    Some((origin, referer))
}

fn ensure_platform_stream_headers(platform: Platform, headers: &mut HashMap<String, String>) {
    if platform == Platform::Bigo {
        // Bigo Live CDNs may reject unexpected Origin headers; send User-Agent + Referer only.
        ensure_header_if_absent(headers, "User-Agent", STREAMLINK_UA);
        ensure_header_if_absent(headers, "Referer", "https://www.bigo.tv/");
        return;
    }
    let origin = match platform {
        Platform::Chaturbate => "https://chaturbate.com",
        Platform::Stripchat => "https://stripchat.com",
        Platform::BongaCams => "https://bongacams.com",
        Platform::Cam4 => "https://www.cam4.com",
        Platform::CamSoda => "https://www.camsoda.com",
        Platform::MyFreeCams => "https://www.myfreecams.com",
        Platform::SinParty => "https://sinparty.com",
        Platform::Kick => "https://kick.com",
        Platform::TikTok => "https://www.tiktok.com",
        Platform::Bilibili => "https://live.bilibili.com",
        Platform::TwitCasting => "https://twitcasting.tv",
        Platform::Twitch => "https://www.twitch.tv",
        Platform::Facebook => "https://www.facebook.com",
        _ => return,
    };
    ensure_header_if_absent(headers, "Origin", origin);
    ensure_header_if_absent(headers, "Referer", &format!("{}/", origin));
}

fn is_h264_codec(vcodec: &str) -> bool {
    let lower = vcodec.to_lowercase();
    lower.starts_with("avc") || lower.contains("h264") || lower.contains("h.264")
}

fn is_mpegts_incompatible_vcodec(vcodec: &str) -> bool {
    let lower = vcodec.trim().to_ascii_lowercase();
    lower.starts_with("vp8")
        || lower.starts_with("vp9")
        || lower.starts_with("vp09")
        || lower.starts_with("av01")
        || lower.starts_with("av1")
}

fn is_dash_segments_protocol(protocol: &str) -> bool {
    let lower = protocol.trim().to_ascii_lowercase();
    lower.contains("http_dash_segments") || lower == "dash"
}

fn is_hls_format(protocol: &str, url: &str, ext: &str) -> bool {
    let proto_lower = protocol.to_ascii_lowercase();
    let url_lower = url.to_ascii_lowercase();
    let ext_lower = ext.to_ascii_lowercase();
    proto_lower.contains("m3u8") || url_lower.contains(".m3u8") || ext_lower == "m3u8"
}

fn is_tiktok_audio_only_format(platform: Platform, fmt: &Value) -> bool {
    if platform != Platform::TikTok {
        return false;
    }
    let fmt_id = fmt
        .get("format_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if fmt_id == "ao" || fmt_id.ends_with("-ao") || fmt_id.ends_with("_ao") {
        return true;
    }
    let note = fmt
        .get("format_note")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    note.contains("audio only")
}

fn tiktok_video_format_rank(platform: Platform, fmt: &Value, is_m3u8: bool) -> u8 {
    if platform != Platform::TikTok {
        return 0;
    }
    let fmt_id = fmt
        .get("format_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !is_m3u8 {
        if fmt_id.contains("origin")
            || fmt_id.contains("uhd")
            || fmt_id.contains("full_hd")
            || fmt_id.contains("fhd")
        {
            90
        } else if fmt_id == "flv-hd" || (fmt_id.contains("hd") && !fmt_id.contains("hd1") && !fmt_id.contains("sd") && !fmt_id.contains("ld")) {
            85
        } else if fmt_id == "flv-hd1" || fmt_id.contains("hd1") {
            80
        } else if fmt_id.starts_with("flv-sd") || fmt_id.contains("sd") {
            70
        } else if fmt_id.starts_with("flv-ld") || fmt_id.contains("ld") {
            60
        } else {
            55
        }
    } else if fmt_id.contains("origin") || fmt_id.contains("uhd") {
        45
    } else if fmt_id.contains("hd") {
        40
    } else {
        35
    }
}

#[derive(Debug)]
struct CandidateVideo<'a> {
    url: &'a str,
    height: u32,
    fps: f64,
    tbr: f64,
    is_m3u8: bool,
    is_dash_segments: bool,
    is_h264: bool,
    is_mpegts_compatible: bool,
    has_muxed_audio: bool,
    tiktok_rank: u8,
    headers: HashMap<String, String>,
}

#[derive(Debug)]
struct CandidateAudio<'a> {
    url: &'a str,
    abr: f64,
    tbr: f64,
    is_aac: bool,
    is_high_note: bool,
    is_m3u8: bool,
    is_dash_segments: bool,
    headers: HashMap<String, String>,
}

pub fn select_best_stream_from_json(
    json: &Value,
    platform: Platform,
    max_height: u32,
) -> Result<ResolvedStream, String> {
    // Handle playlist responses (e.g. RumbleChannel / YouTube tab) by picking the first live entry
    let is_playlist = json.get("_type").and_then(Value::as_str) == Some("playlist")
        || (json.get("entries").and_then(Value::as_array).is_some()
            && json.get("formats").is_none()
            && json.get("url").is_none());
    if is_playlist {
        let mut top_headers = json
            .get("http_headers")
            .map(extract_headers)
            .unwrap_or_default();
        inject_json_cookies(&mut top_headers, json);
        if let Some(entries) = json.get("entries").and_then(Value::as_array) {
            let mut last_err: Option<String> = None;
            for entry in entries {
                if !entry.is_object() {
                    continue;
                }
                let live_flag = entry.get("is_live").and_then(Value::as_bool) == Some(true)
                    || entry.get("live_status").and_then(Value::as_str) == Some("is_live");
                if live_flag {
                    let mut cloned = entry.clone();
                    let entry_lacks_headers = cloned
                        .get("http_headers")
                        .map(|v| v.is_null())
                        .unwrap_or(true);
                    if entry_lacks_headers && !top_headers.is_empty() {
                        if let Some(obj) = cloned.as_object_mut() {
                            obj.insert(
                                "http_headers".to_string(),
                                json.get("http_headers").cloned().unwrap_or(Value::Null),
                            );
                        }
                    }
                    match select_best_stream_from_json(&cloned, platform, max_height) {
                        Ok(stream) => return Ok(stream),
                        Err(e) => last_err = Some(e),
                    }
                }
            }
            if let Some(err) = last_err {
                return Err(err);
            }
        }
        return Err("__OFFLINE__".to_string());
    }

    // Reject non-live VODs on livestream platforms (allow Generic / DirectStream)
    if !matches!(platform, Platform::Generic | Platform::DirectStream) {
        if let Some(false) = json.get("is_live").and_then(Value::as_bool) {
            return Err("__OFFLINE__".to_string());
        }
        if let Some(live_status) = json.get("live_status").and_then(Value::as_str) {
            if matches!(
                live_status,
                "is_upcoming" | "was_live" | "post_live" | "not_live"
            ) {
                return Err("__OFFLINE__".to_string());
            }
        }
    }

    let (stream_title, viewer_count, category) = extract_stream_metadata(json);
    let mut top_headers = json
        .get("http_headers")
        .map(extract_headers)
        .unwrap_or_default();
    inject_json_cookies(&mut top_headers, json);

    let has_better_compat_format = |formats: &Vec<Value>| -> bool {
        formats.iter().any(|fmt| {
            if is_tiktok_audio_only_format(platform, fmt) {
                return false;
            }
            let Some(url) = fmt.get("url").and_then(Value::as_str) else {
                return false;
            };
            if url.trim().is_empty() {
                return false;
            }
            let vcodec = fmt.get("vcodec").and_then(Value::as_str).unwrap_or("none");
            if vcodec.eq_ignore_ascii_case("none") || is_mpegts_incompatible_vcodec(vcodec) {
                return false;
            }
            let protocol = fmt.get("protocol").and_then(Value::as_str).unwrap_or("");
            if is_dash_segments_protocol(protocol) {
                return false;
            }
            let height = fmt
                .get("height")
                .and_then(Value::as_u64)
                .map(|x| x as u32)
                .unwrap_or(0);
            max_height == 0 || height == 0 || height <= max_height
        })
    };

    // 1. Prefer yt-dlp's own `requested_formats` when `-f` resolved video + audio cleanly
    if let Some(req) = json.get("requested_formats").and_then(Value::as_array) {
        if req.len() >= 2 {
            let mut vid_fmt: Option<&Value> = None;
            let mut aud_fmt: Option<&Value> = None;
            for item in req {
                let vcodec = item.get("vcodec").and_then(Value::as_str).unwrap_or("");
                if vcodec != "none" && vid_fmt.is_none() {
                    vid_fmt = Some(item);
                } else if (vcodec == "none" || vid_fmt.is_some()) && aud_fmt.is_none() {
                    aud_fmt = Some(item);
                }
            }
            if let (Some(v), Some(a)) = (vid_fmt, aud_fmt) {
                let v_codec = v.get("vcodec").and_then(Value::as_str).unwrap_or("");
                let v_proto = v.get("protocol").and_then(Value::as_str).unwrap_or("");
                let v_ext = v.get("ext").and_then(Value::as_str).unwrap_or("");
                let a_proto = a.get("protocol").and_then(Value::as_str).unwrap_or("");
                let a_codec = a
                    .get("acodec")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let v_incompat = is_mpegts_incompatible_vcodec(v_codec)
                    || is_dash_segments_protocol(v_proto)
                    || is_dash_segments_protocol(a_proto)
                    || a_codec.contains("opus");
                let skip_req_for_compat = v_incompat
                    && json
                        .get("formats")
                        .and_then(Value::as_array)
                        .map(has_better_compat_format)
                        .unwrap_or(false);

                if !skip_req_for_compat && !v_codec.eq_ignore_ascii_case("none") {
                    if let (Some(v_url), Some(a_url)) = (
                        v.get("url").and_then(Value::as_str),
                        a.get("url").and_then(Value::as_str),
                    ) {
                        if !v_url.trim().is_empty() && !a_url.trim().is_empty() {
                            let req_height =
                                v.get("height").and_then(Value::as_u64).map(|x| x as u32);
                            let v_fps = v.get("fps").and_then(Value::as_f64).unwrap_or(0.0);

                            // Prefer a single muxed H.264+audio non-DASH stream if one exists at >= the
                            // requested video height & fps (and within max_height) to eliminate dual-input
                            // A/V clock skew and double CDN requests. Never downgrade unknown-height source.
                            if let Some(min_muxed_height) = req_height.filter(|&h| h > 0) {
                                if let Some(formats) = json.get("formats").and_then(Value::as_array) {
                                    let mut muxed_candidates: Vec<CandidateVideo<'_>> = Vec::new();
                                    for fmt in formats {
                                        let Some(url) = fmt.get("url").and_then(Value::as_str) else {
                                            continue;
                                        };
                                        if url.trim().is_empty() {
                                            continue;
                                        }
                                        let protocol =
                                            fmt.get("protocol").and_then(Value::as_str).unwrap_or("");
                                        if is_dash_segments_protocol(protocol) {
                                            continue;
                                        }
                                        let vcodec = fmt
                                            .get("vcodec")
                                            .and_then(Value::as_str)
                                            .unwrap_or("none");
                                        if vcodec.eq_ignore_ascii_case("none") || !is_h264_codec(vcodec) {
                                            continue;
                                        }
                                        let acodec = fmt
                                            .get("acodec")
                                            .and_then(Value::as_str)
                                            .unwrap_or("none");
                                        if acodec.eq_ignore_ascii_case("none")
                                            || acodec.eq_ignore_ascii_case("unknown")
                                            || acodec.to_ascii_lowercase().contains("opus")
                                            || acodec.trim().is_empty()
                                        {
                                            continue;
                                        }
                                        let height = fmt
                                            .get("height")
                                            .and_then(Value::as_u64)
                                            .map(|x| x as u32)
                                            .unwrap_or(0);
                                        if height == 0 || height < min_muxed_height {
                                            continue;
                                        }
                                        if max_height > 0 && height > max_height {
                                            continue;
                                        }
                                        let fps =
                                            fmt.get("fps").and_then(Value::as_f64).unwrap_or(0.0);
                                        if v_fps > 0.0 && fps > 0.0 && fps < v_fps * 0.9 {
                                            continue;
                                        }
                                        let tbr =
                                            fmt.get("tbr").and_then(Value::as_f64).unwrap_or(0.0);
                                        let ext = fmt.get("ext").and_then(Value::as_str).unwrap_or("");
                                        let is_m3u8 = is_hls_format(protocol, url, ext);
                                        let headers = merge_headers(&top_headers, fmt);
                                        muxed_candidates.push(CandidateVideo {
                                            url,
                                            height,
                                            fps,
                                            tbr,
                                            is_m3u8,
                                            is_dash_segments: false,
                                            is_h264: true,
                                            is_mpegts_compatible: true,
                                            has_muxed_audio: true,
                                            tiktok_rank: tiktok_video_format_rank(platform, fmt, is_m3u8),
                                            headers,
                                        });
                                    }
                                    if !muxed_candidates.is_empty() {
                                        muxed_candidates.sort_by(|a, b| {
                                            b.height
                                                .cmp(&a.height)
                                                .then_with(|| b.is_m3u8.cmp(&a.is_m3u8))
                                                .then_with(|| {
                                                    b.fps
                                                        .partial_cmp(&a.fps)
                                                        .unwrap_or(std::cmp::Ordering::Equal)
                                                })
                                                .then_with(|| {
                                                    b.tbr
                                                        .partial_cmp(&a.tbr)
                                                        .unwrap_or(std::cmp::Ordering::Equal)
                                                })
                                        });
                                        let chosen = &muxed_candidates[0];
                                        let mut headers = chosen.headers.clone();
                                        ensure_platform_stream_headers(platform, &mut headers);
                                        return Ok(ResolvedStream {
                                            stream_url: chosen.url.to_string(),
                                            http_headers: headers,
                                            audio_url: None,
                                            audio_headers: HashMap::new(),
                                            resolution_label: Some(format!("{}p", chosen.height)),
                                            height: Some(chosen.height),
                                            skip_browser_cookies: false,
                                            is_hls: chosen.is_m3u8,
                                            is_dash_segments: false,
                                            resolved_by_streamlink: false,
                                            resolved_cookie_path: None,
                                            resolved_cookie_browser: None,
                                            stream_title: stream_title.clone(),
                                            viewer_count,
                                            category: category.clone(),
                                        });
                                    }
                                }
                            }

                            let mut v_headers = merge_headers(&top_headers, v);
                            let mut a_headers = merge_headers(&top_headers, a);
                            ensure_platform_stream_headers(platform, &mut v_headers);
                            ensure_platform_stream_headers(platform, &mut a_headers);
                            let a_proto = a.get("protocol").and_then(Value::as_str).unwrap_or("");
                            // Facebook Live DASH manifests often point both video and audio to the same .mpd URL;
                            // open it ONCE instead of duplicating the manifest input in FFmpeg.
                            let separate_audio = if v_url == a_url {
                                None
                            } else {
                                Some(a_url.to_string())
                            };
                            return Ok(ResolvedStream {
                                stream_url: v_url.to_string(),
                                http_headers: v_headers,
                                audio_url: separate_audio,
                                audio_headers: a_headers,
                                resolution_label: req_height.map(|x| format!("{}p", x)),
                                height: req_height,
                                skip_browser_cookies: false,
                                is_hls: is_hls_format(v_proto, v_url, v_ext),
                                is_dash_segments: is_dash_segments_protocol(v_proto)
                                    || is_dash_segments_protocol(a_proto),
                                resolved_by_streamlink: false,
                                resolved_cookie_path: None,
                                resolved_cookie_browser: None,
                                stream_title: stream_title.clone(),
                                viewer_count,
                                category: category.clone(),
                            });
                        }
                    }
                }
            }
        } else if req.len() == 1 {
            let item = &req[0];
            let v_codec = item.get("vcodec").and_then(Value::as_str).unwrap_or("");
            let a_codec = item.get("acodec").and_then(Value::as_str).unwrap_or("");
            let v_proto = item.get("protocol").and_then(Value::as_str).unwrap_or("");
            let v_ext = item.get("ext").and_then(Value::as_str).unwrap_or("");
            let v_incompat =
                is_mpegts_incompatible_vcodec(v_codec) || is_dash_segments_protocol(v_proto);
            let skip_req_for_compat = v_incompat
                && json
                    .get("formats")
                    .and_then(Value::as_array)
                    .map(has_better_compat_format)
                    .unwrap_or(false);
            let video_only_with_separate_audio = a_codec.eq_ignore_ascii_case("none")
                && json
                    .get("formats")
                    .and_then(Value::as_array)
                    .map(|fmts| {
                        fmts.iter().any(|f| {
                            f.get("vcodec")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .eq_ignore_ascii_case("none")
                                && !f
                                    .get("acodec")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .eq_ignore_ascii_case("none")
                                && f.get("url")
                                    .and_then(Value::as_str)
                                    .map(|u| !u.trim().is_empty())
                                    .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false);
            let item_is_tiktok_ao = is_tiktok_audio_only_format(platform, item);
            let item_url = item.get("url").and_then(Value::as_str).unwrap_or("");
            let skip_tiktok_hls_for_flv = platform == Platform::TikTok
                && is_hls_format(v_proto, item_url, v_ext)
                && json
                    .get("formats")
                    .and_then(Value::as_array)
                    .map(|fmts| {
                        fmts.iter().any(|f| {
                            if is_tiktok_audio_only_format(platform, f) {
                                return false;
                            }
                            let Some(u) = f.get("url").and_then(Value::as_str) else {
                                return false;
                            };
                            if u.trim().is_empty() {
                                return false;
                            }
                            let vc = f.get("vcodec").and_then(Value::as_str).unwrap_or("unknown");
                            if vc.eq_ignore_ascii_case("none") {
                                return false;
                            }
                            let p = f.get("protocol").and_then(Value::as_str).unwrap_or("");
                            let e = f.get("ext").and_then(Value::as_str).unwrap_or("");
                            !is_hls_format(p, u, e) && !is_dash_segments_protocol(p)
                        })
                    })
                    .unwrap_or(false);
            if !skip_req_for_compat
                && !item_is_tiktok_ao
                && !skip_tiktok_hls_for_flv
                && !video_only_with_separate_audio
                && !v_codec.eq_ignore_ascii_case("none")
            {
                if let Some(url) = item.get("url").and_then(Value::as_str) {
                    if !url.trim().is_empty() {
                        let h = item.get("height").and_then(Value::as_u64).map(|x| x as u32);
                        let mut headers = merge_headers(&top_headers, item);
                        ensure_platform_stream_headers(platform, &mut headers);
                        return Ok(ResolvedStream {
                            stream_url: url.to_string(),
                            http_headers: headers,
                            audio_url: None,
                            audio_headers: HashMap::new(),
                            resolution_label: h.map(|x| format!("{}p", x)),
                            height: h,
                            skip_browser_cookies: false,
                            is_hls: is_hls_format(v_proto, url, v_ext),
                            is_dash_segments: is_dash_segments_protocol(v_proto),
                            resolved_by_streamlink: false,
                            resolved_cookie_path: None,
                            resolved_cookie_browser: None,
                            stream_title: stream_title.clone(),
                            viewer_count,
                            category: category.clone(),
                        });
                    }
                }
            }
        }
    }

    // 2. Manual scan of `formats` (preferring H.264 for hls.js & MP4 compatibility)
    let mut video_candidates: Vec<CandidateVideo<'_>> = Vec::new();
    let mut audio_candidates: Vec<CandidateAudio<'_>> = Vec::new();

    if let Some(formats) = json.get("formats").and_then(Value::as_array) {
        let is_non_audio_asset = |fmt: &Value| -> bool {
            let ext = fmt.get("ext").and_then(Value::as_str).unwrap_or("");
            let acodec = fmt.get("acodec").and_then(Value::as_str).unwrap_or("");
            let note = fmt
                .get("format_note")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            ext.eq_ignore_ascii_case("mhtml")
                || note.contains("storyboard")
                || acodec.eq_ignore_ascii_case("none")
        };

        let has_separate_audio_tracks = formats.iter().any(|fmt| {
            let vcodec = fmt.get("vcodec").and_then(Value::as_str).unwrap_or("");
            let url_ok = fmt
                .get("url")
                .and_then(Value::as_str)
                .map(|u| !u.trim().is_empty())
                .unwrap_or(false);
            vcodec.eq_ignore_ascii_case("none") && !is_non_audio_asset(fmt) && url_ok
        });

        for fmt in formats {
            let Some(url) = fmt.get("url").and_then(Value::as_str) else {
                continue;
            };
            if url.trim().is_empty() {
                continue;
            }
            let vcodec = fmt.get("vcodec").and_then(Value::as_str).unwrap_or("unknown");
            let acodec_opt = fmt.get("acodec").and_then(Value::as_str);
            let protocol = fmt.get("protocol").and_then(Value::as_str).unwrap_or("");
            let ext = fmt.get("ext").and_then(Value::as_str).unwrap_or("");
            let is_m3u8 = is_hls_format(protocol, url, ext);
            let is_dash = is_dash_segments_protocol(protocol);
            let format_note = fmt
                .get("format_note")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext.eq_ignore_ascii_case("mhtml")
                || protocol.eq_ignore_ascii_case("mhtml")
                || vcodec.eq_ignore_ascii_case("images")
                || format_note.contains("storyboard")
            {
                continue;
            }
            let headers = merge_headers(&top_headers, fmt);

            if vcodec.eq_ignore_ascii_case("none") {
                if is_non_audio_asset(fmt) {
                    continue;
                }
                let abr = fmt.get("abr").and_then(Value::as_f64).unwrap_or(0.0);
                let tbr = fmt.get("tbr").and_then(Value::as_f64).unwrap_or(0.0);
                let acodec_lower = acodec_opt.unwrap_or("").to_ascii_lowercase();
                let fmt_id_lower = fmt
                    .get("format_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let is_aac = acodec_lower.starts_with("mp4a")
                    || acodec_lower.contains("aac")
                    || fmt_id_lower.contains("aac");
                let note = fmt
                    .get("format_note")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_lowercase();
                audio_candidates.push(CandidateAudio {
                    url,
                    abr,
                    tbr,
                    is_aac,
                    is_high_note: note.contains("high"),
                    is_m3u8,
                    is_dash_segments: is_dash,
                    headers,
                });
                continue;
            }

            if is_tiktok_audio_only_format(platform, fmt) {
                continue;
            }

            let has_muxed_audio = match acodec_opt.map(|s| s.to_ascii_lowercase()).as_deref() {
                Some("none") => false,
                Some("unknown") | Some("") | None => is_m3u8 || !has_separate_audio_tracks,
                Some(_) => true,
            };

            let height = fmt
                .get("height")
                .and_then(Value::as_u64)
                .map(|h| h as u32)
                .unwrap_or(0);
            let fps = fmt.get("fps").and_then(Value::as_f64).unwrap_or(0.0);
            let tbr = fmt.get("tbr").and_then(Value::as_f64).unwrap_or(0.0);

            video_candidates.push(CandidateVideo {
                url,
                height,
                fps,
                tbr,
                is_m3u8,
                is_dash_segments: is_dash,
                is_h264: is_h264_codec(vcodec),
                is_mpegts_compatible: !is_mpegts_incompatible_vcodec(vcodec),
                has_muxed_audio,
                tiktok_rank: tiktok_video_format_rank(platform, fmt, is_m3u8),
                headers,
            });
        }
    }

    if !audio_candidates.is_empty() {
        audio_candidates.sort_by(|a, b| {
            a.is_dash_segments
                .cmp(&b.is_dash_segments)
                .then_with(|| b.is_aac.cmp(&a.is_aac))
                .then_with(|| b.is_high_note.cmp(&a.is_high_note))
                .then_with(|| {
                    b.abr
                        .partial_cmp(&a.abr)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| {
                    b.tbr
                        .partial_cmp(&a.tbr)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| b.is_m3u8.cmp(&a.is_m3u8))
        });
    }

    if !video_candidates.is_empty() {
        let mut within_cap: Vec<&CandidateVideo<'_>> = video_candidates
            .iter()
            .filter(|c| max_height == 0 || c.height == 0 || c.height <= max_height)
            .collect();

        let has_audio_fallback = !audio_candidates.is_empty();
        let chosen: &CandidateVideo<'_> = if within_cap.is_empty() {
            video_candidates.sort_by(|a, b| {
                let a_playable = a.has_muxed_audio || has_audio_fallback;
                let b_playable = b.has_muxed_audio || has_audio_fallback;
                b_playable
                    .cmp(&a_playable)
                    .then_with(|| b.is_mpegts_compatible.cmp(&a.is_mpegts_compatible))
                    .then_with(|| a.is_dash_segments.cmp(&b.is_dash_segments))
                    .then_with(|| a.height.cmp(&b.height))
                    .then_with(|| b.has_muxed_audio.cmp(&a.has_muxed_audio))
                    .then_with(|| b.is_h264.cmp(&a.is_h264))
                    .then_with(|| b.tiktok_rank.cmp(&a.tiktok_rank))
                    .then_with(|| b.is_m3u8.cmp(&a.is_m3u8))
            });
            &video_candidates[0]
        } else {
            within_cap.sort_by(|a, b| {
                let a_playable = a.has_muxed_audio || has_audio_fallback;
                let b_playable = b.has_muxed_audio || has_audio_fallback;
                let fb_prefer_hls = |c: &CandidateVideo<'_>| {
                    platform == Platform::Facebook && c.is_m3u8 && c.has_muxed_audio
                };
                b_playable
                    .cmp(&a_playable)
                    .then_with(|| fb_prefer_hls(b).cmp(&fb_prefer_hls(a)))
                    .then_with(|| b.is_mpegts_compatible.cmp(&a.is_mpegts_compatible))
                    .then_with(|| a.is_dash_segments.cmp(&b.is_dash_segments))
                    .then_with(|| b.height.cmp(&a.height))
                    .then_with(|| b.is_h264.cmp(&a.is_h264))
                    .then_with(|| b.has_muxed_audio.cmp(&a.has_muxed_audio))
                    .then_with(|| b.tiktok_rank.cmp(&a.tiktok_rank))
                    .then_with(|| b.is_m3u8.cmp(&a.is_m3u8))
                    .then_with(|| {
                        b.fps
                            .partial_cmp(&a.fps)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .then_with(|| {
                        b.tbr
                            .partial_cmp(&a.tbr)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
            });
            within_cap[0]
        };

        let (audio_url, mut audio_headers, audio_is_dash) = if !chosen.has_muxed_audio {
            if let Some(best_a) = audio_candidates.first() {
                (
                    Some(best_a.url.to_string()),
                    best_a.headers.clone(),
                    best_a.is_dash_segments,
                )
            } else {
                (None, HashMap::new(), false)
            }
        } else {
            (None, HashMap::new(), false)
        };

        let mut video_headers = chosen.headers.clone();
        ensure_platform_stream_headers(platform, &mut video_headers);
        if audio_url.is_some() {
            ensure_platform_stream_headers(platform, &mut audio_headers);
        }

        let label = if chosen.height > 0 {
            Some(format!("{}p", chosen.height))
        } else {
            None
        };

        return Ok(ResolvedStream {
            stream_url: chosen.url.to_string(),
            http_headers: video_headers,
            audio_url,
            audio_headers,
            resolution_label: label,
            height: if chosen.height > 0 {
                Some(chosen.height)
            } else {
                None
            },
            skip_browser_cookies: false,
            is_hls: chosen.is_m3u8,
            is_dash_segments: chosen.is_dash_segments || audio_is_dash,
            resolved_by_streamlink: false,
            resolved_cookie_path: None,
            resolved_cookie_browser: None,
            stream_title: stream_title.clone(),
            viewer_count,
            category: category.clone(),
        });
    }

    // 3. Fallback to top-level url (reject audio-only top-level streams)
    let top_vcodec = json.get("vcodec").and_then(Value::as_str).unwrap_or("");
    if !top_vcodec.eq_ignore_ascii_case("none") {
        if let Some(url) = json.get("url").and_then(Value::as_str) {
        if !url.trim().is_empty() {
            let h = json
                .get("height")
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            let top_proto = json.get("protocol").and_then(Value::as_str).unwrap_or("");
            let top_ext = json.get("ext").and_then(Value::as_str).unwrap_or("");
            let mut headers = top_headers;
            ensure_platform_stream_headers(platform, &mut headers);
            return Ok(ResolvedStream {
                stream_url: url.to_string(),
                http_headers: headers,
                audio_url: None,
                audio_headers: HashMap::new(),
                resolution_label: h.map(|v| format!("{}p", v)),
                height: h,
                skip_browser_cookies: false,
                is_hls: is_hls_format(top_proto, url, top_ext),
                is_dash_segments: is_dash_segments_protocol(top_proto),
                resolved_by_streamlink: false,
                resolved_cookie_path: None,
                resolved_cookie_browser: None,
                stream_title,
                viewer_count,
                category,
            });
        }
    }
    }

    Err("Không tìm thấy luồng video hợp lệ trong phản hồi yt-dlp".to_string())
}

pub fn streamlink_quality_chain(max_height: u32) -> &'static str {
    match max_height {
        0 => "best",
        1..=360 => "360p60,360p50,360p30,360p,240p,source,best",
        361..=480 => "480p60,480p50,480p30,480p,360p60,360p50,360p30,360p,source,best",
        481..=720 => "720p60,720p50,720p30,720p,480p60,480p50,480p30,480p,360p,source,best",
        _ => "1080p60,1080p50,1080p30,1080p,720p60,720p50,720p30,720p,480p,source,best",
    }
}

enum YtdlpAttemptError {
    Stderr(String),
    Message(String),
}

pub fn build_ytdlp_format_spec(max_height: u32, prefer_muxed: bool) -> String {
    if max_height == 0 {
        if prefer_muxed {
            return "b[vcodec^=avc]/b[vcodec^=h264]/b[vcodec!^=vp][vcodec!^=av01][vcodec!^=av1]/b/best".to_string();
        }
        return "bv[vcodec^=avc]+ba[acodec^=mp4a]/bv[vcodec^=h264]+ba[acodec^=mp4a]/bv[vcodec^=avc]+ba/bv[vcodec^=h264]+ba/bv[vcodec!^=vp][vcodec!^=av01][vcodec!^=av1]+ba[acodec^=mp4a]/bv[vcodec!^=vp][vcodec!^=av01][vcodec!^=av1]+ba/bv+ba[acodec^=mp4a]/bv+ba/b[vcodec^=avc]/b[vcodec^=h264]/b[vcodec!^=vp][vcodec!^=av01][vcodec!^=av1]/b/best".to_string();
    }
    if prefer_muxed {
        format!(
            "b[height<=?{0}][vcodec^=avc]/b[height<=?{0}][vcodec^=h264]/b[height<=?{0}][vcodec!^=vp][vcodec!^=av01][vcodec!^=av1]/b[height<=?{0}]/best[height<=?{0}]/best",
            max_height
        )
    } else {
        // Prefer H.264 (avc/h264) + AAC (mp4a), then non-VP/AV1 + AAC within cap for maximum hls.js & MP4 compatibility
        format!(
            "bv[height<=?{0}][vcodec^=avc]+ba[acodec^=mp4a]/bv[height<=?{0}][vcodec^=h264]+ba[acodec^=mp4a]/bv[height<=?{0}][vcodec^=avc]+ba/bv[height<=?{0}][vcodec^=h264]+ba/bv[height<=?{0}][vcodec!^=vp][vcodec!^=av01][vcodec!^=av1]+ba[acodec^=mp4a]/bv[height<=?{0}][vcodec!^=vp][vcodec!^=av01][vcodec!^=av1]+ba/bv[height<=?{0}]+ba[acodec^=mp4a]/bv[height<=?{0}]+ba/b[height<=?{0}][vcodec^=avc]/b[height<=?{0}][vcodec^=h264]/b[height<=?{0}][vcodec!^=vp][vcodec!^=av01][vcodec!^=av1]/b[height<=?{0}]/best[height<=?{0}]/best",
            max_height
        )
    }
}

pub fn build_ytdlp_common_network_args(
    platform: Platform,
    channel_url: &str,
    platform_cfg: Option<&PlatformConfig>,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
    allow_browser_cookies: bool,
) -> (Vec<String>, bool) {
    let mut args = Vec::new();

    if force_ipv4 && !is_ipv6_proxy_url(effective_proxy) {
        args.push("-4".to_string());
    }

    // Enable JS runtimes (node/deno/bun/quickjs) for YouTube EJS n-challenge solving.
    args.extend(build_ytdlp_js_runtime_args(platform, channel_url));

    let use_impersonate = platform_cfg
        .map(|c| c.impersonate_browser)
        .unwrap_or_else(|| platform.default_impersonate());
    if use_impersonate {
        args.push("--impersonate".to_string());
        args.push("chrome".to_string());
    }

    if let Some((origin, referer)) = platform_origin_referer(platform, channel_url) {
        args.push("--add-headers".to_string());
        args.push(format!("Origin:{}", origin));
        args.push("--add-headers".to_string());
        args.push(format!("Referer:{}", referer));
    }

    let mut used_browser_cookies = false;
    let mut applied_cookie_file = false;
    if let Some(cfg) = platform_cfg {
        if let Some(ref cookies) = cfg.cookies_path {
            let trimmed = cookies.trim();
            if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                args.push("--cookies".to_string());
                args.push(trimmed.to_string());
                applied_cookie_file = true;
            }
        }
        if !applied_cookie_file && allow_browser_cookies {
            if let Some(ref browser) = cfg.cookies_from_browser {
                let b = browser.trim().to_lowercase();
                if matches!(
                    b.as_str(),
                    "chrome" | "edge" | "firefox" | "brave" | "opera" | "vivaldi" | "chromium" | "safari"
                ) {
                    args.push("--cookies-from-browser".to_string());
                    args.push(b);
                    used_browser_cookies = true;
                }
            }
        }
    }

    if let Some(proxy) = effective_proxy.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--proxy".to_string());
        args.push(proxy.to_string());
    } else {
        // Prevent yt-dlp from implicitly picking up OS/env proxy when direct mode is selected.
        args.push("--proxy".to_string());
        args.push(String::new());
    }

    (args, used_browser_cookies)
}

pub fn build_ytdlp_format_spec_for_platform(
    platform: Platform,
    max_height: u32,
    prefer_muxed: bool,
) -> String {
    if platform == Platform::TikTok {
        if max_height == 0 {
            return "b[format_id!$=ao][format_id^=flv][protocol!=m3u8_native]/b[format_id!$=ao][protocol!=m3u8_native]/b[format_id!$=ao]/best[format_id!$=ao]/best".to_string();
        }
        return format!(
            "b[format_id!$=ao][height<=?{0}][format_id^=flv][protocol!=m3u8_native]/b[format_id!$=ao][height<=?{0}][protocol!=m3u8_native]/b[format_id!$=ao][height<=?{0}]/b[format_id!$=ao][format_id^=flv][protocol!=m3u8_native]/b[format_id!$=ao]/best[format_id!$=ao]/best",
            max_height
        );
    }
    build_ytdlp_format_spec(max_height, prefer_muxed)
}

fn build_ytdlp_probe_args(
    channel: &Channel,
    max_height: u32,
    platform_cfg: Option<&PlatformConfig>,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
    allow_browser_cookies: bool,
) -> (Vec<String>, bool) {
    let format_spec = build_ytdlp_format_spec_for_platform(channel.platform, max_height, false);
    let lower_url = channel.url.to_ascii_lowercase();
    let is_youtube_playlist =
        channel.platform == Platform::YouTube && lower_url.contains("/playlist");
    let use_playlist_end = is_youtube_playlist;

    let mut args = vec![
        "--dump-single-json".to_string(),
        "--no-warnings".to_string(),
        "--socket-timeout".to_string(),
        "15".to_string(),
        "-f".to_string(),
        format_spec,
    ];
    if use_playlist_end {
        args.push("--playlist-end".to_string());
        args.push("5".to_string());
    } else {
        args.insert(1, "--no-playlist".to_string());
    }

    let (net_args, used_browser_cookies) = build_ytdlp_common_network_args(
        channel.platform,
        &channel.url,
        platform_cfg,
        effective_proxy,
        force_ipv4,
        allow_browser_cookies,
    );
    args.extend(net_args);

    args.push("--".to_string());
    args.push(channel.url.clone());
    (args, used_browser_cookies)
}

async fn read_pipe_capped<R: tokio::io::AsyncRead + Unpin>(
    mut reader: R,
    max_bytes: usize,
) -> Vec<u8> {
    use tokio::io::AsyncReadExt;
    let mut out = Vec::with_capacity(max_bytes.min(8192));
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if out.len() < max_bytes {
                    let take = n.min(max_bytes - out.len());
                    out.extend_from_slice(&chunk[..take]);
                }
                // Keep draining after cap so the child never deadlocks on a full pipe buffer.
            }
        }
    }
    out
}

async fn run_command_with_tree_kill(
    mut cmd: tokio::process::Command,
    timeout_secs: u64,
    max_stdout_bytes: usize,
    max_stderr_bytes: usize,
) -> Result<Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>), ()>, std::io::Error> {
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let mut child = cmd.spawn()?;
    crate::tools::assign_child_to_app_job(&child);
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let out_task = tokio::spawn(async move {
        match stdout_pipe {
            Some(p) => read_pipe_capped(p, max_stdout_bytes).await,
            None => Vec::new(),
        }
    });
    let err_task = tokio::spawn(async move {
        match stderr_pipe {
            Some(p) => read_pipe_capped(p, max_stderr_bytes).await,
            None => Vec::new(),
        }
    });

    match tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), child.wait()).await {
        Ok(Ok(status)) => {
            let stdout = tokio::time::timeout(std::time::Duration::from_secs(2), out_task)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            let stderr = tokio::time::timeout(std::time::Duration::from_secs(2), err_task)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            Ok(Ok((status, stdout, stderr)))
        }
        Ok(Err(e)) => {
            crate::tools::kill_process_tree(&mut child).await;
            out_task.abort();
            err_task.abort();
            Err(e)
        }
        Err(_) => {
            crate::tools::kill_process_tree(&mut child).await;
            out_task.abort();
            err_task.abort();
            Ok(Err(()))
        }
    }
}

async fn execute_ytdlp_probe(ytdlp_path: &Path, args: &[String]) -> Result<Value, YtdlpAttemptError> {
    let mut cmd = tokio::process::Command::new(ytdlp_path);
    cmd.args(args);

    let (status, stdout_bytes, stderr_bytes) =
        match run_command_with_tree_kill(cmd, 40, 16 * 1024 * 1024, 512 * 1024).await {
            Ok(Ok(res)) => res,
            Ok(Err(())) => {
                return Err(YtdlpAttemptError::Message(
                    "Quá thời gian kiểm tra kênh (40s)".to_string(),
                ));
            }
            Err(e) => {
                return Err(YtdlpAttemptError::Message(format!(
                    "Không chạy được yt-dlp: {}",
                    e
                )));
            }
        };

    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr_bytes).to_string();
        return Err(YtdlpAttemptError::Stderr(stderr));
    }

    let stdout = String::from_utf8_lossy(&stdout_bytes);
    serde_json::from_str(&stdout)
        .map_err(|e| YtdlpAttemptError::Message(format!("Lỗi phân tích JSON luồng: {}", e)))
}

fn json_to_probe_result(json: &Value, platform: Platform, max_height: u32) -> ProbeResult {
    match select_best_stream_from_json(json, platform, max_height) {
        Ok(stream) => ProbeResult::Live(stream),
        Err(msg) if msg == "__OFFLINE__" => ProbeResult::Offline,
        Err(msg) => ProbeResult::Error(msg),
    }
}

async fn probe_via_ytdlp(
    ytdlp_path: &Path,
    channel: &Channel,
    max_height: u32,
    platform_cfg: Option<&PlatformConfig>,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> ProbeResult {
    if let Err(err) = crate::security::validate_stream_url_arg(&channel.url) {
        return ProbeResult::Error(err);
    }
    let started_inst = std::time::Instant::now();
    // Clone cookie file per yt-dlp invocation so concurrent probes never race-overwrite the canonical file.
    let mut _temp_cookie_guard: Option<crate::auth_sessions::TempCookieFileGuard> = None;
    let cloned_cfg_owned: Option<PlatformConfig> = platform_cfg.and_then(|cfg| {
        let orig = cfg.cookies_path.as_deref()?.trim();
        if orig.is_empty() {
            return None;
        }
        let guard = crate::auth_sessions::clone_cookie_file_for_subprocess(Path::new(orig))?;
        let mut cloned = cfg.clone();
        cloned.cookies_path = Some(guard.path.to_string_lossy().to_string());
        _temp_cookie_guard = Some(guard);
        Some(cloned)
    });
    let effective_platform_cfg = cloned_cfg_owned.as_ref().or(platform_cfg);
    let (args, used_browser_cookies) = build_ytdlp_probe_args(
        channel,
        max_height,
        effective_platform_cfg,
        effective_proxy,
        force_ipv4,
        true,
    );
    let ytdlp_str = ytdlp_path.to_string_lossy().to_string();
    let cmd_preview = crate::activity_log::format_command_preview(&ytdlp_str, &args);

    match execute_ytdlp_probe(ytdlp_path, &args).await {
        Ok(json) => {
            let res = json_to_probe_result(&json, channel.platform, max_height);
            let dur_ms = started_inst.elapsed().as_millis() as i64;
            match &res {
                ProbeResult::Live(stream) => {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Debug,
                            crate::activity_log::LogCategory::Signal,
                            "ytdlp_probe",
                            format!(
                                "yt-dlp phát hiện live ({})",
                                stream.resolution_label.as_deref().unwrap_or("gốc")
                            ),
                        )
                        .channel(channel.id.clone(), channel.display_name.clone(), channel.platform.as_str())
                        .duration_ms(dur_ms)
                        .command(cmd_preview),
                    );
                }
                ProbeResult::Error(msg) => {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Warn,
                            crate::activity_log::LogCategory::Signal,
                            "ytdlp_probe",
                            format!("yt-dlp không lấy được luồng hợp lệ: {}", msg),
                        )
                        .channel(channel.id.clone(), channel.display_name.clone(), channel.platform.as_str())
                        .error_code("PROBE_PARSE_FAIL")
                        .duration_ms(dur_ms)
                        .command(cmd_preview),
                    );
                }
                _ => {}
            }
            res
        }
        Err(YtdlpAttemptError::Message(msg)) => {
            let dur_ms = started_inst.elapsed().as_millis() as i64;
            let code = if msg.contains("Quá thời gian") {
                "PROBE_TIMEOUT"
            } else {
                "PROBE_EXEC_FAIL"
            };
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::Signal,
                    "ytdlp_probe",
                    format!("yt-dlp probe lỗi: {}", msg),
                )
                .channel(channel.id.clone(), channel.display_name.clone(), channel.platform.as_str())
                .error_code(code)
                .duration_ms(dur_ms)
                .command(cmd_preview)
                .details(msg.clone()),
            );
            ProbeResult::Error(msg)
        }
        Err(YtdlpAttemptError::Stderr(mut stderr)) => {
            // Keep stripped flags across sequential retries so fallbacks stay cumulative.
            let mut current_args = args.clone();
            let strip_flag_with_value = |input: &[String], flag: &str| -> Vec<String> {
                let mut out: Vec<String> = Vec::with_capacity(input.len());
                let mut skip_next = false;
                for a in input {
                    if skip_next {
                        skip_next = false;
                        continue;
                    }
                    if a == flag {
                        skip_next = true;
                        continue;
                    }
                    out.push(a.clone());
                }
                out
            };
            // Fallback once without `--js-runtimes` on older yt-dlp builds
            if is_js_runtimes_unsupported_error(&stderr)
                && current_args.iter().any(|a| a == "--js-runtimes")
            {
                current_args = strip_flag_with_value(&current_args, "--js-runtimes");
                match execute_ytdlp_probe(ytdlp_path, &current_args).await {
                    Ok(json_val) => {
                        return json_to_probe_result(&json_val, channel.platform, max_height);
                    }
                    Err(YtdlpAttemptError::Stderr(retry_stderr)) => {
                        stderr = retry_stderr;
                    }
                    Err(YtdlpAttemptError::Message(msg)) => {
                        return ProbeResult::Error(msg);
                    }
                }
            }
            // Fallback once without `--impersonate chrome` when yt-dlp build lacks `curl_cffi`
            if is_impersonate_unavailable_error(&stderr)
                && current_args.iter().any(|a| a == "--impersonate")
            {
                crate::logger::warn(&format!(
                    "yt-dlp lacks curl_cffi impersonate support; retrying [{}] without --impersonate",
                    channel.display_name
                ));
                current_args = strip_flag_with_value(&current_args, "--impersonate");
                match execute_ytdlp_probe(ytdlp_path, &current_args).await {
                    Ok(json_val) => {
                        return json_to_probe_result(&json_val, channel.platform, max_height);
                    }
                    Err(YtdlpAttemptError::Stderr(retry_stderr)) => {
                        stderr = retry_stderr;
                    }
                    Err(YtdlpAttemptError::Message(msg)) => {
                        return ProbeResult::Error(msg);
                    }
                }
            }
            if used_browser_cookies && is_browser_cookie_db_error(&stderr) {
                let retry_args = strip_flag_with_value(&current_args, "--cookies-from-browser");
                let retry_cmd_preview = crate::activity_log::format_command_preview(&ytdlp_str, &retry_args);
                return match execute_ytdlp_probe(ytdlp_path, &retry_args).await {
                    Ok(json_val) => {
                        let mut res = json_to_probe_result(&json_val, channel.platform, max_height);
                        if let ProbeResult::Live(ref mut stream) = res {
                            stream.skip_browser_cookies = true;
                        }
                        res
                    }
                    Err(YtdlpAttemptError::Message(msg)) => {
                        crate::activity_log::record(
                            crate::activity_log::ActivityLogInput::new(
                                crate::activity_log::LogLevel::Warn,
                                crate::activity_log::LogCategory::Signal,
                                "ytdlp_probe_retry",
                                format!("yt-dlp thử lại (không cookie trình duyệt) lỗi: {}", msg),
                            )
                            .channel(channel.id.clone(), channel.display_name.clone(), channel.platform.as_str())
                            .error_code("PROBE_RETRY_FAIL")
                            .duration_ms(started_inst.elapsed().as_millis() as i64)
                            .command(retry_cmd_preview),
                        );
                        ProbeResult::Error(msg)
                    }
                    Err(YtdlpAttemptError::Stderr(retry_stderr)) => {
                        let mapped = match classify_probe_error_for_platform(
                            channel.platform,
                            &channel.url,
                            &retry_stderr,
                        ) {
                            ProbeResult::LoginRequired(_) => ProbeResult::LoginRequired(
                                "Trình duyệt đang khóa file Cookie — hãy đóng trình duyệt hoặc dùng file cookies.txt trong Cài đặt".to_string(),
                            ),
                            other => other,
                        };
                        let code = match &mapped {
                            ProbeResult::RateLimited(_) => "YTDLP_RATE_LIMIT",
                            ProbeResult::LoginRequired(_) => "LOGIN_REQUIRED",
                            ProbeResult::GeoBlocked(_) => "GEO_BLOCKED",
                            ProbeResult::AwayOrPrivate(_) => "PRIVATE_ROOM",
                            ProbeResult::Offline => "OFFLINE",
                            _ => "PROBE_FAIL",
                        };
                        if !matches!(mapped, ProbeResult::Offline | ProbeResult::AwayOrPrivate(_)) {
                            let last_line = retry_stderr.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("");
                            crate::activity_log::record(
                                crate::activity_log::ActivityLogInput::new(
                                    crate::activity_log::LogLevel::Warn,
                                    crate::activity_log::LogCategory::Signal,
                                    "ytdlp_probe_retry",
                                    format!("yt-dlp thử lại thất bại: {}", last_line),
                                )
                                .channel(channel.id.clone(), channel.display_name.clone(), channel.platform.as_str())
                                .error_code(code)
                                .duration_ms(started_inst.elapsed().as_millis() as i64)
                                .command(retry_cmd_preview)
                                .details(retry_stderr),
                            );
                        }
                        mapped
                    }
                };
            }
            let dur_ms = started_inst.elapsed().as_millis() as i64;
            let last_line = stderr.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("");
            let res = classify_probe_error_for_platform(channel.platform, &channel.url, &stderr);
            if !matches!(res, ProbeResult::Offline | ProbeResult::AwayOrPrivate(_)) {
                let code = match &res {
                    ProbeResult::RateLimited(_) => "YTDLP_RATE_LIMIT",
                    ProbeResult::LoginRequired(_) => "LOGIN_REQUIRED",
                    ProbeResult::GeoBlocked(_) => "GEO_BLOCKED",
                    _ => "PROBE_FAIL",
                };
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::Signal,
                        "ytdlp_probe",
                        format!("yt-dlp probe lỗi: {}", last_line),
                    )
                    .channel(channel.id.clone(), channel.display_name.clone(), channel.platform.as_str())
                    .error_code(code)
                    .duration_ms(dur_ms)
                    .command(cmd_preview)
                    .details(stderr),
                );
            }
            res
        }
    }
}

pub(crate) fn parse_streamlink_cookies_from_netscape(
    content: &str,
    channel_url: &str,
    platform: Platform,
    now_ts: i64,
) -> (Vec<(String, String)>, Option<String>) {
    let host_lower = reqwest::Url::parse(channel_url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .unwrap_or_default();
    let mut cookie_pairs = Vec::new();
    let mut twitch_oauth: Option<String> = None;

    for line in content.lines() {
        let raw = line.trim();
        if raw.is_empty() {
            continue;
        }
        // Preserve Netscape `#HttpOnly_` cookies (cf_clearance, sessionid, auth_token).
        let t = if raw
            .get(..10)
            .is_some_and(|p| p.eq_ignore_ascii_case("#HttpOnly_"))
        {
            raw[10..].trim()
        } else if raw.starts_with('#') {
            continue;
        } else {
            raw
        };
        let parts: Vec<&str> = t.split('\t').collect();
        if parts.len() >= 7 {
            let expires = parts[4].trim().parse::<i64>().unwrap_or(0);
            if expires > 0 && expires < now_ts {
                continue;
            }
            let domain = parts[0].trim_start_matches('.').to_ascii_lowercase();
            if host_lower.is_empty()
                || host_lower == domain
                || host_lower.ends_with(&format!(".{}", domain))
            {
                let k = parts[5].trim();
                let v = parts[6].trim();
                if !k.is_empty() {
                    if platform == Platform::Twitch && k == "auth-token" && !v.is_empty() {
                        twitch_oauth = Some(v.to_string());
                    }
                    cookie_pairs.push((k.to_string(), v.to_string()));
                }
            }
        }
    }

    (cookie_pairs, twitch_oauth)
}

async fn probe_via_streamlink(
    streamlink_path: &Path,
    channel: &Channel,
    max_height: u32,
    platform_cfg: Option<&PlatformConfig>,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> ProbeResult {
    if let Err(err) = crate::security::validate_stream_url_arg(&channel.url) {
        return ProbeResult::Error(err);
    }
    let started_inst = std::time::Instant::now();
    let quality = streamlink_quality_chain(max_height);
    let mut sl_args = vec![
        "--stream-url".to_string(),
        "--http-timeout".to_string(),
        "15".to_string(),
    ];
    if force_ipv4 && !is_ipv6_proxy_url(effective_proxy) {
        sl_args.push("--ipv4".to_string());
    }
    let mut headers = HashMap::new();
    sl_args.push("--http-header".to_string());
    sl_args.push(format!("User-Agent={}", STREAMLINK_UA));
    headers.insert("User-Agent".to_string(), STREAMLINK_UA.to_string());
    if let Some((origin, referer)) = platform_origin_referer(channel.platform, &channel.url) {
        sl_args.push("--http-header".to_string());
        sl_args.push(format!("Origin={}", origin));
        sl_args.push("--http-header".to_string());
        sl_args.push(format!("Referer={}", referer));
        headers.insert("Origin".to_string(), origin);
        headers.insert("Referer".to_string(), referer);
    }
    if let Some(cfg) = platform_cfg {
        if let Some(ref cpath) = cfg.cookies_path {
            let trimmed = cpath.trim();
            if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                if let Ok(content) = std::fs::read_to_string(trimmed) {
                    let (cookie_pairs, twitch_oauth) = parse_streamlink_cookies_from_netscape(
                        &content,
                        &channel.url,
                        channel.platform,
                        chrono::Utc::now().timestamp(),
                    );
                    if !cookie_pairs.is_empty() {
                        let header_pairs: Vec<String> = cookie_pairs
                            .iter()
                            .map(|(k, v)| {
                                sl_args.push("--http-cookie".to_string());
                                sl_args.push(format!("{}={}", k, v));
                                format!("{}={}", k, v)
                            })
                            .collect();
                        headers.insert("Cookie".to_string(), header_pairs.join("; "));
                    }
                    if let Some(oauth) = twitch_oauth {
                        sl_args.push("--twitch-api-header".to_string());
                        sl_args.push(format!("Authorization=OAuth {}", oauth));
                    }
                }
            }
        }
    }
    if let Some(proxy) = effective_proxy.map(str::trim).filter(|s| !s.is_empty()) {
        sl_args.push("--http-proxy".to_string());
        sl_args.push(proxy.to_string());
    }
    sl_args.push("--".to_string());
    sl_args.push(channel.url.clone());
    sl_args.push(quality.to_string());

    let cmd_preview = crate::activity_log::format_command_preview(
        &streamlink_path.to_string_lossy(),
        &sl_args,
    );

    let mut cmd = tokio::process::Command::new(streamlink_path);
    cmd.args(&sl_args);

    let (status, stdout_bytes, stderr_bytes) =
        match run_command_with_tree_kill(cmd, 25, 2 * 1024 * 1024, 512 * 1024).await {
            Ok(Ok(res)) => res,
            Err(e) => {
                let msg = format!("Không chạy được Streamlink: {}", e);
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::Signal,
                        "streamlink_probe",
                        msg.clone(),
                    )
                    .channel(channel.id.clone(), channel.display_name.clone(), channel.platform.as_str())
                    .error_code("STREAMLINK_EXEC_FAIL")
                    .duration_ms(started_inst.elapsed().as_millis() as i64)
                    .command(cmd_preview),
                );
                return ProbeResult::Error(msg);
            }
            Ok(Err(())) => {
                let msg = "Streamlink quá thời gian kiểm tra (25s)".to_string();
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::Signal,
                        "streamlink_probe",
                        msg.clone(),
                    )
                    .channel(channel.id.clone(), channel.display_name.clone(), channel.platform.as_str())
                    .error_code("PROBE_TIMEOUT")
                    .duration_ms(started_inst.elapsed().as_millis() as i64)
                    .command(cmd_preview),
                );
                return ProbeResult::Error(msg);
            }
        };

    let stdout = String::from_utf8_lossy(&stdout_bytes).trim().to_string();
    let stderr = String::from_utf8_lossy(&stderr_bytes).trim().to_string();

    if status.success() && !stdout.is_empty() {
        let valid_url = stdout.lines().rev().find_map(|l| {
            let t = l.trim();
            if t.starts_with("http://")
                || t.starts_with("https://")
                || t.starts_with("rtmp://")
                || t.starts_with("rtmps://")
            {
                Some(t.to_string())
            } else {
                None
            }
        });

        if let Some(stream_url) = valid_url {
            ensure_platform_stream_headers(channel.platform, &mut headers);
            let (resolution_label, height) = if max_height == 0 {
                (Some("Gốc".to_string()), None)
            } else {
                (Some(format!("≤{}p", max_height)), Some(max_height))
            };
            let is_hls = is_hls_format("", &stream_url, "");
            return ProbeResult::Live(ResolvedStream {
                stream_url,
                http_headers: headers,
                audio_url: None,
                audio_headers: HashMap::new(),
                resolution_label,
                height,
                skip_browser_cookies: false,
                is_hls,
                is_dash_segments: false,
                resolved_by_streamlink: true,
                resolved_cookie_path: None,
                resolved_cookie_browser: None,
                stream_title: None,
                viewer_count: None,
                category: None,
            });
        }
    }

    let combined = if stderr.is_empty() {
        stdout
    } else if stdout.is_empty() {
        stderr
    } else {
        format!("{}\n{}", stdout, stderr)
    };
    let res = classify_probe_error_for_platform(channel.platform, &channel.url, &combined);
    if !matches!(res, ProbeResult::Offline | ProbeResult::AwayOrPrivate(_)) {
        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Warn,
                crate::activity_log::LogCategory::Signal,
                "streamlink_probe",
                format!(
                    "Streamlink không lấy được luồng: {}",
                    combined.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("")
                ),
            )
            .channel(channel.id.clone(), channel.display_name.clone(), channel.platform.as_str())
            .error_code("STREAMLINK_FAIL")
            .duration_ms(started_inst.elapsed().as_millis() as i64)
            .command(cmd_preview)
            .details(combined),
        );
    }
    res
}

async fn probe_direct_stream(
    channel: &Channel,
    ffmpeg_path: Option<&Path>,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> ProbeResult {
    if let Err(err) = crate::security::validate_stream_url_arg(&channel.url) {
        return ProbeResult::Error(err);
    }
    let lower_url = channel.url.trim().to_ascii_lowercase();
    let is_http = lower_url.starts_with("http://") || lower_url.starts_with("https://");

    if is_http {
        let Some(client) = build_fast_status_client(effective_proxy, force_ipv4) else {
            return ProbeResult::Error(
                "Cấu hình Proxy không hợp lệ cho luồng trực tiếp".to_string(),
            );
        };
        let mut resp = match client.get(channel.url.trim()).send().await {
            Ok(r) => r,
            Err(e) => {
                let raw = e.to_string().to_ascii_lowercase();
                if raw.contains("dns")
                    || raw.contains("resolve")
                    || raw.contains("lookup")
                    || raw.contains("no such host")
                {
                    return ProbeResult::Error(
                        "Không phân giải được tên miền luồng trực tiếp (kiểm tra URL hoặc DNS/Proxy)"
                            .to_string(),
                    );
                }
                if raw.contains("refused") || raw.contains("timed out") || raw.contains("timeout") {
                    return ProbeResult::Error(
                        "Không kết nối được luồng trực tiếp (hết thời gian chờ hoặc bị từ chối)"
                            .to_string(),
                    );
                }
                return ProbeResult::Error(format!("Lỗi kết nối luồng trực tiếp: {}", e));
            }
        };

        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::GONE {
            return ProbeResult::Offline;
        }
        if status == reqwest::StatusCode::FORBIDDEN
            || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        {
            return ProbeResult::RateLimited(format!(
                "Luồng trực tiếp từ chối truy cập (HTTP {})",
                status.as_u16()
            ));
        }
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return ProbeResult::LoginRequired(
                "Luồng trực tiếp yêu cầu xác thực (HTTP 401)".to_string(),
            );
        }
        if !status.is_success() {
            return ProbeResult::Error(format!(
                "Máy chủ luồng trực tiếp trả về HTTP {}",
                status.as_u16()
            ));
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_hls = lower_url.contains(".m3u8") || content_type.contains("mpegurl");

        if is_hls {
            let mut buf = Vec::new();
            while buf.len() < 65536 {
                match tokio::time::timeout(std::time::Duration::from_secs(5), resp.chunk()).await {
                    Ok(Ok(Some(chunk))) => {
                        let remaining = 65536 - buf.len();
                        buf.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
                    }
                    _ => break,
                }
            }
            if !buf.windows(4).any(|w| w == b"#EXT") {
                return ProbeResult::Offline;
            }
            let text_preview = String::from_utf8_lossy(&buf);
            if text_preview.contains("#EXT-X-ENDLIST")
                || (!text_preview.contains("#EXTINF:")
                    && !text_preview.contains("#EXT-X-STREAM-INF:"))
            {
                return ProbeResult::Offline;
            }
        }
        drop(resp);

        return ProbeResult::Live(ResolvedStream {
            stream_url: channel.url.trim().to_string(),
            http_headers: HashMap::new(),
            audio_url: None,
            audio_headers: HashMap::new(),
            resolution_label: Some("Gốc".to_string()),
            height: None,
            skip_browser_cookies: false,
            is_hls,
            is_dash_segments: false,
            resolved_by_streamlink: false,
            resolved_cookie_path: None,
            resolved_cookie_browser: None,
            stream_title: None,
            viewer_count: None,
            category: None,
        });
    }

    // rtmp://, rtmps://, rtsp://, rtsps://
    let ffprobe_opt =
        ffmpeg_path.and_then(crate::tools::resolve_ffprobe_path_from_ffmpeg);
    let Some(ffprobe) = ffprobe_opt else {
        return ProbeResult::Live(ResolvedStream {
            stream_url: channel.url.trim().to_string(),
            http_headers: HashMap::new(),
            audio_url: None,
            audio_headers: HashMap::new(),
            resolution_label: Some("Gốc".to_string()),
            height: None,
            skip_browser_cookies: false,
            is_hls: false,
            is_dash_segments: false,
            resolved_by_streamlink: false,
            resolved_cookie_path: None,
            resolved_cookie_browser: None,
            stream_title: None,
            viewer_count: None,
            category: None,
        });
    };

    let mut cmd = tokio::process::Command::new(&ffprobe);
    cmd.args(["-v", "error"]);
    if lower_url.starts_with("rtsp://") || lower_url.starts_with("rtsps://") {
        cmd.args(["-rtsp_transport", "tcp", "-timeout", "8000000"]);
    } else {
        cmd.args(["-rw_timeout", "8000000"]);
    }
    cmd.args(["-show_entries", "stream=codec_type,height", "-of", "json"])
        .arg(channel.url.trim());

    let (status, stdout_bytes, stderr_bytes) =
        match run_command_with_tree_kill(cmd, 10, 2 * 1024 * 1024, 256 * 1024).await {
            Ok(Ok(o)) => o,
            Err(e) => {
                return ProbeResult::Error(format!("Không chạy được ffprobe kiểm tra luồng: {}", e));
            }
            Ok(Err(())) => {
                return ProbeResult::Error(
                    "Quá thời gian kiểm tra luồng trực tiếp (10s)".to_string(),
                );
            }
        };

    if status.success() {
        if let Ok(json) = serde_json::from_slice::<Value>(&stdout_bytes) {
            if let Some(streams) = json.get("streams").and_then(Value::as_array) {
                if !streams.is_empty() {
                    let height = streams
                        .iter()
                        .filter(|s| s.get("codec_type").and_then(Value::as_str) == Some("video"))
                        .filter_map(|s| s.get("height").and_then(Value::as_u64))
                        .map(|h| h as u32)
                        .find(|&h| h > 0);
                    return ProbeResult::Live(ResolvedStream {
                        stream_url: channel.url.trim().to_string(),
                        http_headers: HashMap::new(),
                        audio_url: None,
                        audio_headers: HashMap::new(),
                        resolution_label: height
                            .map(|h| format!("{}p", h))
                            .or_else(|| Some("Gốc".to_string())),
                        height,
                        skip_browser_cookies: false,
                        is_hls: false,
                        is_dash_segments: false,
                        resolved_by_streamlink: false,
                        resolved_cookie_path: None,
                        resolved_cookie_browser: None,
                        stream_title: None,
                        viewer_count: None,
                        category: None,
                    });
                }
            }
        }
        return ProbeResult::Offline;
    }

    let stderr = String::from_utf8_lossy(&stderr_bytes);
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("404")
        || lower.contains("not found")
        || lower.contains("server returned 404")
    {
        return ProbeResult::Offline;
    }
    if lower.contains("refused")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("end of file")
        || lower.contains("i/o error")
        || lower.contains("failed to connect")
        || lower.contains("failed to resolve")
        || lower.contains("name or service not known")
    {
        return ProbeResult::Error(
            "Không kết nối được luồng trực tiếp (DNS/timeout/từ chối kết nối)".to_string(),
        );
    }
    let last_line = stderr
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or("Không kết nối được luồng trực tiếp");
    ProbeResult::Error(last_line.chars().take(160).collect())
}

#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub async fn probe_channel(
    ytdlp_path: Option<&Path>,
    streamlink_path: Option<&Path>,
    ffmpeg_path: Option<&Path>,
    channel: &Channel,
    max_height: u32,
    platform_cfg: Option<&PlatformConfig>,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> ProbeResult {
    probe_channel_inner(
        ytdlp_path,
        streamlink_path,
        ffmpeg_path,
        channel,
        max_height,
        platform_cfg,
        effective_proxy,
        force_ipv4,
        false,
    )
    .await
}

/// Same as `probe_channel`, skipping `check_cam_room_status_fast` when caller already ran it.
#[allow(clippy::too_many_arguments)]
pub async fn probe_channel_skip_fast_precheck(
    ytdlp_path: Option<&Path>,
    streamlink_path: Option<&Path>,
    ffmpeg_path: Option<&Path>,
    channel: &Channel,
    max_height: u32,
    platform_cfg: Option<&PlatformConfig>,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> ProbeResult {
    probe_channel_inner(
        ytdlp_path,
        streamlink_path,
        ffmpeg_path,
        channel,
        max_height,
        platform_cfg,
        effective_proxy,
        force_ipv4,
        true,
    )
    .await
}

pub(crate) fn parse_hls_master_variant(
    master_url: &str,
    body: &str,
    max_height: u32,
) -> Option<(String, Option<u32>)> {
    let base = reqwest::Url::parse(master_url).ok()?;
    let lines: Vec<&str> = body.lines().map(str::trim).collect();
    let mut best: Option<(String, u32, u64)> = None;
    let mut pending_res: Option<u32> = None;
    let mut pending_bw: u64 = 0;

    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            pending_res = rest
                .split(',')
                .find_map(|part| part.trim().strip_prefix("RESOLUTION="))
                .and_then(|res| res.split('x').nth(1))
                .and_then(|h| h.parse::<u32>().ok());
            pending_bw = rest
                .split(',')
                .find_map(|part| part.trim().strip_prefix("BANDWIDTH="))
                .and_then(|bw| bw.parse::<u64>().ok())
                .unwrap_or(0);
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some(h) = pending_res.take() {
            let bw = pending_bw;
            pending_bw = 0;
            let resolved_url = base.join(line).ok().map(|u| u.to_string()).unwrap_or_else(|| line.to_string());
            let within = max_height == 0 || h <= max_height;
            let take = match &best {
                None => true,
                Some((_, best_h, best_bw)) => {
                    let best_within = max_height == 0 || *best_h <= max_height;
                    if within && !best_within {
                        true
                    } else if within == best_within {
                        if within {
                            (h, bw) > (*best_h, *best_bw)
                        } else {
                            (h, std::cmp::Reverse(bw)) < (*best_h, std::cmp::Reverse(*best_bw))
                        }
                    } else {
                        false
                    }
                }
            };
            if take {
                best = Some((resolved_url, h, bw));
            }
        }
    }

    best.map(|(url, h, _)| (url, Some(h)))
}

/// Native CAM4 resolver backed directly by `/rest/v1.0/profile/<user>/streamInfo`.
/// Works cleanly even for `/u/<user>` URLs or when yt-dlp's `[CAM4]` extractor fails to parse JSON.
async fn probe_cam4_native(
    channel: &Channel,
    max_height: u32,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> Option<ProbeResult> {
    let raw_user = reqwest::Url::parse(&channel.url)
        .ok()
        .and_then(|u| {
            u.path_segments()
                .and_then(|mut segs| segs.rfind(|s| !s.is_empty()).map(|s| s.to_string()))
        })
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("u"))
        .unwrap_or_else(|| channel.streamer_slug.clone());
    if raw_user.is_empty() {
        return None;
    }

    // Reuse pooled client and hard-fail on invalid proxy URL (never silently leak real IP).
    let Some(client) = build_fast_status_client(effective_proxy, force_ipv4) else {
        return Some(ProbeResult::Error(
            "Cấu hình Proxy không hợp lệ cho CAM4".to_string(),
        ));
    };

    let api_url = format!(
        "https://www.cam4.com/rest/v1.0/profile/{}/streamInfo",
        raw_user
    );
    let resp = client
        .get(&api_url)
        .header("Origin", "https://www.cam4.com")
        .header("Referer", format!("https://www.cam4.com/{}", raw_user))
        .header("Accept", "application/json")
        .send()
        .await
        .ok()?;

    if resp.status() == reqwest::StatusCode::NO_CONTENT {
        return Some(ProbeResult::Offline);
    }
    if !resp.status().is_success() {
        return None;
    }
    let text = resp.text().await.ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    let mut candidates = Vec::new();
    for key in ["cdnURL", "edgeURL"] {
        if let Some(u) = json.get(key).and_then(Value::as_str).map(str::trim) {
            if !u.is_empty() && !candidates.iter().any(|existing: &String| existing == u) {
                candidates.push(u.to_string());
            }
        }
    }
    if candidates.is_empty() {
        return Some(match parse_cam4_status_json(&json) {
            FastRoomStatus::Private(reason) => ProbeResult::AwayOrPrivate(reason),
            _ => ProbeResult::Offline,
        });
    }

    let mut chosen: Option<(String, Option<u32>)> = None;
    for playlist_url in &candidates {
        if let Ok(pl_resp) = client
            .get(playlist_url)
            .header("Origin", "https://www.cam4.com")
            .header("Referer", "https://www.cam4.com/")
            .send()
            .await
        {
            if pl_resp.status().is_success() {
                let final_pl_url = pl_resp.url().to_string();
                if let Ok(body) = pl_resp.text().await {
                    if body.contains("#EXTM3U") {
                        if let Some((variant_url, h)) =
                            parse_hls_master_variant(&final_pl_url, &body, max_height)
                        {
                            chosen = Some((variant_url, h));
                        } else {
                            chosen = Some((final_pl_url, None));
                        }
                        break;
                    }
                }
            }
        }
    }
    let (chosen_url, chosen_height) = chosen.unwrap_or_else(|| (candidates[0].clone(), None));

    let mut headers = HashMap::new();
    headers.insert("User-Agent".to_string(), STREAMLINK_UA.to_string());
    headers.insert("Origin".to_string(), "https://www.cam4.com".to_string());
    headers.insert("Referer".to_string(), "https://www.cam4.com/".to_string());

    Some(ProbeResult::Live(ResolvedStream {
        stream_url: chosen_url,
        http_headers: headers,
        audio_url: None,
        audio_headers: HashMap::new(),
        resolution_label: chosen_height.map(|h| format!("{}p", h)),
        height: chosen_height,
        skip_browser_cookies: false,
        is_hls: true,
        is_dash_segments: false,
        resolved_by_streamlink: false,
        resolved_cookie_path: None,
        resolved_cookie_browser: None,
        stream_title: None,
        viewer_count: None,
        category: None,
    }))
}

pub(crate) fn parse_bigo_studio_info_json(json: &Value) -> Option<ProbeResult> {
    let data = json.get("data")?;
    let hls_url = data
        .get("hls_src")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
        .or_else(|| {
            data.get("cdn_src")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter().find_map(|v| {
                        v.as_str()
                            .map(str::trim)
                            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
                    })
                })
        });

    if let Some(stream_url) = hls_url {
        let mut headers = HashMap::new();
        headers.insert("User-Agent".to_string(), STREAMLINK_UA.to_string());
        headers.insert("Referer".to_string(), "https://www.bigo.tv/".to_string());
        let stream_title = data
            .get("roomTopic")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                data.get("nick_name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .map(str::to_string);
        let is_hls = stream_url.to_ascii_lowercase().contains(".m3u8");
        return Some(ProbeResult::Live(ResolvedStream {
            stream_url: stream_url.to_string(),
            http_headers: headers,
            audio_url: None,
            audio_headers: HashMap::new(),
            resolution_label: None,
            height: None,
            skip_browser_cookies: false,
            is_hls,
            is_dash_segments: false,
            resolved_by_streamlink: false,
            resolved_cookie_path: None,
            resolved_cookie_browser: None,
            stream_title,
            viewer_count: None,
            category: None,
        }));
    }

    if data.get("needLogin").and_then(Value::as_bool) == Some(true) {
        return Some(ProbeResult::LoginRequired(
            "Bigo Live yêu cầu đăng nhập để xem luồng này — vào Cài đặt → Tài khoản & Cookie để đăng nhập Bigo".to_string(),
        ));
    }

    if data.get("alive").and_then(Value::as_i64) == Some(0) {
        return Some(ProbeResult::Offline);
    }

    None
}

async fn probe_bigo_native(
    channel: &Channel,
    platform_cfg: Option<&PlatformConfig>,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> Option<ProbeResult> {
    let site_id = reqwest::Url::parse(&channel.url)
        .ok()
        .and_then(|u| {
            u.path_segments()
                .and_then(|mut segs| segs.rfind(|s| !s.is_empty()).map(|s| s.to_string()))
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| channel.streamer_slug.clone());
    if site_id.is_empty() {
        return None;
    }

    // Reuse pooled client and hard-fail on invalid proxy URL (never silently leak real IP).
    let Some(client) = build_fast_status_client(effective_proxy, force_ipv4) else {
        return Some(ProbeResult::Error(
            "Cấu hình Proxy không hợp lệ cho Bigo Live".to_string(),
        ));
    };

    let mut req = client
        .post("https://ta.bigo.tv/official_website/studio/getInternalStudioInfo")
        .header("Origin", "https://www.bigo.tv")
        .header("Referer", format!("https://www.bigo.tv/{}", site_id))
        .header("Accept", "application/json")
        .form(&[("siteId", site_id.as_str()), ("verify", "")]);

    let has_cookies_path = platform_cfg
        .and_then(|c| c.cookies_path.as_deref())
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let has_browser_cookies = platform_cfg
        .and_then(|c| c.cookies_from_browser.as_deref())
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());

    if let Some(path_str) = platform_cfg
        .and_then(|c| c.cookies_path.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Ok(content) = std::fs::read_to_string(path_str) {
            let now = chrono::Utc::now().timestamp();
            let (pairs, _) = parse_streamlink_cookies_from_netscape(
                &content,
                &channel.url,
                Platform::Bigo,
                now,
            );
            if !pairs.is_empty() {
                let cookie_hdr = pairs
                    .iter()
                    .map(|(k, v)| format!("{}={}", k, v))
                    .collect::<Vec<_>>()
                    .join("; ");
                req = req.header("Cookie", cookie_hdr);
            }
        }
    }

    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = resp.text().await.ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    let parsed = parse_bigo_studio_info_json(&json)?;
    if matches!(parsed, ProbeResult::LoginRequired(_))
        && !has_cookies_path
        && has_browser_cookies
    {
        return None;
    }
    Some(parsed)
}

#[derive(Debug, Clone)]
struct FacebookLiveCandidate {
    stream_url: String,
    is_hls: bool,
    is_dash: bool,
    stream_title: Option<String>,
    viewer_count: Option<u64>,
    height: Option<u32>,
    score: u8,
}

fn clean_fb_title(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let truncated: String = trimmed.chars().take(160).collect();
    let final_s = truncated.trim().to_string();
    if final_s.is_empty() {
        None
    } else {
        Some(final_s)
    }
}

fn extract_fb_stream_from_node(
    obj: &serde_json::Map<String, Value>,
    max_height: u32,
) -> Option<FacebookLiveCandidate> {
    let legacy = obj.get("videoDeliveryLegacyFields").and_then(Value::as_object);
    let resp_result = obj
        .get("videoDeliveryResponseFragment")
        .and_then(|v| v.get("videoDeliveryResponseResult"))
        .and_then(Value::as_object);

    let get_http_str = |map: Option<&serde_json::Map<String, Value>>, key: &str| -> Option<String> {
        let s = map?.get(key)?.as_str()?.trim();
        if s.starts_with("http://") || s.starts_with("https://") {
            Some(s.to_string())
        } else {
            None
        }
    };

    let (stream_url, is_hls, is_dash, score) = if let Some(u) =
        get_http_str(legacy, "hls_manifest_url").or_else(|| get_http_str(Some(obj), "hls_manifest_url"))
    {
        (u, true, false, 4)
    } else if let Some(u) =
        get_http_str(legacy, "dash_manifest_url").or_else(|| get_http_str(Some(obj), "dash_manifest_url"))
    {
        (u, false, true, 3)
    } else if let Some(u) = get_http_str(legacy, "browser_native_hd_url")
        .or_else(|| get_http_str(legacy, "browser_native_sd_url"))
        .or_else(|| get_http_str(Some(obj), "browser_native_hd_url"))
        .or_else(|| get_http_str(Some(obj), "browser_native_sd_url"))
        .filter(|s| {
            let l = s.to_ascii_lowercase();
            l.contains(".m3u8") || l.contains(".mpd")
        })
    {
        let l = u.to_ascii_lowercase();
        let hls = l.contains(".m3u8");
        (u, hls, !hls, 2)
    } else {
        let u = get_http_str(resp_result, "manifest_url")?;
        let l = u.to_ascii_lowercase();
        let hls = l.contains(".m3u8");
        let dash = l.contains(".mpd") || !hls;
        (u, hls, dash, 1)
    };

    let stream_title = obj
        .get("savable_title")
        .and_then(|v| v.get("text"))
        .and_then(Value::as_str)
        .and_then(clean_fb_title)
        .or_else(|| {
            obj.get("message")
                .and_then(|v| v.get("text"))
                .and_then(Value::as_str)
                .and_then(clean_fb_title)
        })
        .or_else(|| {
            obj.get("title")
                .and_then(|v| v.get("text"))
                .and_then(Value::as_str)
                .and_then(clean_fb_title)
        })
        .or_else(|| {
            obj.get("name")
                .and_then(Value::as_str)
                .and_then(clean_fb_title)
        });

    let viewer_count = obj
        .get("liveViewerCount")
        .and_then(Value::as_u64)
        .or_else(|| obj.get("live_viewer_count").and_then(Value::as_u64))
        .or_else(|| obj.get("concurrent_view_count").and_then(Value::as_u64));

    let dash_xml = legacy
        .and_then(|l| l.get("dash_manifest_xml_string"))
        .and_then(Value::as_str)
        .or_else(|| obj.get("dash_manifest_xml_string").and_then(Value::as_str));

    let height = dash_xml
        .and_then(|xml| crate::preview_server::select_dash_best_video_height(xml, max_height))
        .or_else(|| {
            obj.get("height")
                .and_then(Value::as_u64)
                .map(|h| h as u32)
                .filter(|&h| h > 0)
        });

    Some(FacebookLiveCandidate {
        stream_url,
        is_hls,
        is_dash,
        stream_title,
        viewer_count,
        height,
        score,
    })
}

fn walk_facebook_json_node(
    val: &Value,
    max_height: u32,
    saw_currently_live_null: &mut bool,
    saw_non_live_video: &mut bool,
    best_live: &mut Option<FacebookLiveCandidate>,
) {
    match val {
        Value::Object(map) => {
            if let Some(clv) = map.get("currently_live_video") {
                if clv.is_null() {
                    *saw_currently_live_null = true;
                }
            }

            let is_live_flag = map.get("is_live_streaming").and_then(Value::as_bool);
            let broadcast_status = map
                .get("broadcast_status")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_uppercase());

            let explicit_non_live = is_live_flag == Some(false)
                || broadcast_status
                    .as_deref()
                    .map(|s| {
                        matches!(
                            s,
                            "VOD_READY" | "SEALED" | "STOPPED" | "OFFLINE" | "VOD" | "POST_LIVE"
                        )
                    })
                    .unwrap_or(false);
            if explicit_non_live
                && (map.contains_key("videoDeliveryLegacyFields")
                    || map.contains_key("dash_manifest_url")
                    || map.contains_key("hls_manifest_url")
                    || map.contains_key("broadcast_status"))
            {
                *saw_non_live_video = true;
            }

            let explicit_live = !explicit_non_live
                && (is_live_flag == Some(true)
                    || broadcast_status.as_deref() == Some("LIVE"));
            if explicit_live {
                if let Some(cand) = extract_fb_stream_from_node(map, max_height) {
                    let take = match best_live {
                        None => true,
                        Some(existing) => cand.score > existing.score,
                    };
                    if take {
                        *best_live = Some(cand);
                    }
                }
            }

            for child in map.values() {
                walk_facebook_json_node(
                    child,
                    max_height,
                    saw_currently_live_null,
                    saw_non_live_video,
                    best_live,
                );
            }
        }
        Value::Array(arr) => {
            for item in arr {
                walk_facebook_json_node(
                    item,
                    max_height,
                    saw_currently_live_null,
                    saw_non_live_video,
                    best_live,
                );
            }
        }
        _ => {}
    }
}

fn extract_html_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let gt = lower[start..].find('>')?;
    let inner_start = start + gt + 1;
    let end_rel = lower[inner_start..].find("</title>")?;
    let title = html[inner_start..inner_start + end_rel].trim();
    if title.is_empty() {
        None
    } else {
        Some(title.to_string())
    }
}

pub(crate) fn parse_facebook_live_html(
    html: &str,
    channel_url: &str,
    max_height: u32,
) -> Option<ProbeResult> {
    let mut saw_currently_live_null = false;
    let mut saw_non_live_video = false;
    let mut best_live: Option<FacebookLiveCandidate> = None;

    let mut pos = 0usize;
    let bytes = html.as_bytes();
    while pos < html.len() {
        let Some(rel) = html[pos..].find("<script") else {
            break;
        };
        let tag_start = pos + rel;
        let after_name = tag_start + 7;
        if after_name >= bytes.len()
            || !matches!(bytes[after_name], b' ' | b'\t' | b'\r' | b'\n' | b'>')
        {
            pos = after_name;
            continue;
        }
        let Some(gt_rel) = html[after_name..].find('>') else {
            break;
        };
        let tag_end = after_name + gt_rel;
        let open_tag = &html[tag_start..=tag_end];
        let content_start = tag_end + 1;
        let Some(close_rel) = html[content_start..].find("</script>") else {
            break;
        };
        let content_end = content_start + close_rel;
        pos = content_end + 9;

        if !open_tag.to_ascii_lowercase().contains("application/json") {
            continue;
        }
        let body = html[content_start..content_end].trim();
        if body.is_empty() {
            continue;
        }
        let interesting = body.contains("\"currently_live_video\"")
            || body.contains("\"dash_manifest_url\"")
            || body.contains("\"hls_manifest_url\"")
            || body.contains("\"videoDeliveryLegacyFields\"")
            || body.contains("\"videoDeliveryResponseFragment\"")
            || body.contains("\"is_live_streaming\"")
            || body.contains("\"broadcast_status\"");
        if !interesting {
            continue;
        }
        let Ok(json) = serde_json::from_str::<Value>(body) else {
            continue;
        };
        walk_facebook_json_node(
            &json,
            max_height,
            &mut saw_currently_live_null,
            &mut saw_non_live_video,
            &mut best_live,
        );
    }

    if let Some(cand) = best_live {
        let mut headers = HashMap::new();
        headers.insert("User-Agent".to_string(), STREAMLINK_UA.to_string());
        headers.insert("Origin".to_string(), "https://www.facebook.com".to_string());
        headers.insert("Referer".to_string(), "https://www.facebook.com/".to_string());
        let resolution_label = cand.height.map(|h| format!("{}p", h));
        return Some(ProbeResult::Live(ResolvedStream {
            stream_url: cand.stream_url,
            http_headers: headers,
            audio_url: None,
            audio_headers: HashMap::new(),
            resolution_label,
            height: cand.height,
            skip_browser_cookies: false,
            is_hls: cand.is_hls,
            is_dash_segments: !cand.is_hls && cand.is_dash,
            resolved_by_streamlink: false,
            resolved_cookie_path: None,
            resolved_cookie_browser: None,
            stream_title: cand.stream_title,
            viewer_count: cand.viewer_count,
            category: None,
        }));
    }

    if saw_currently_live_null || saw_non_live_video {
        return Some(ProbeResult::Offline);
    }

    if channel_url
        .to_ascii_lowercase()
        .trim_end_matches('/')
        .ends_with("/live")
    {
        let has_owner_as_page = html.contains("\"owner_as_page\"");
        let title_opt = extract_html_title(html);
        if let Some(ref title) = title_opt {
            let t_lower = title.to_ascii_lowercase();
            let is_login_title = t_lower.starts_with("log into facebook")
                || t_lower.starts_with("log in to facebook")
                || t_lower.starts_with("đăng nhập facebook");
            if is_login_title && !has_owner_as_page {
                return Some(ProbeResult::LoginRequired(
                    "Facebook yêu cầu đăng nhập để truy cập trang này — vào Cài đặt → Tài khoản & Cookie để đăng nhập Facebook".to_string(),
                ));
            }
            if has_owner_as_page || (!t_lower.eq("facebook") && !is_login_title) {
                return Some(ProbeResult::Offline);
            }
        } else if has_owner_as_page {
            return Some(ProbeResult::Offline);
        }
    }

    None
}

fn build_facebook_http_client(proxy_url: Option<&str>, force_ipv4: bool) -> Option<reqwest::Client> {
    type FbClientPool = std::sync::Mutex<HashMap<(Option<String>, bool), reqwest::Client>>;
    static CLIENTS: std::sync::OnceLock<FbClientPool> = std::sync::OnceLock::new();

    let trimmed_proxy = proxy_url.map(str::trim).filter(|s| !s.is_empty());
    let key = (trimmed_proxy.map(str::to_string), force_ipv4);
    let cache = CLIENTS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));

    if let Ok(guard) = cache.lock() {
        if let Some(existing) = guard.get(&key) {
            return Some(existing.clone());
        }
    }

    let mut builder = reqwest::Client::builder()
        .use_native_tls()
        .redirect(reqwest::redirect::Policy::limited(6))
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(15))
        .pool_idle_timeout(std::time::Duration::from_secs(60))
        .user_agent(STREAMLINK_UA);

    if force_ipv4 && !is_ipv6_proxy_url(trimmed_proxy) {
        builder = builder.local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    }
    if let Some(p) = trimmed_proxy {
        // Never silently fall back to a direct connection if proxy parsing fails (prevents IP leak).
        let proxy = match reqwest::Proxy::all(p) {
            Ok(px) => px,
            Err(e) => {
                crate::logger::warn(&format!("Invalid proxy URL for Facebook '{}': {}", p, e));
                return None;
            }
        };
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    let client = builder.build().ok()?;
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 16 {
            guard.clear();
        }
        guard.insert(key, client.clone());
    }
    Some(client)
}

async fn probe_facebook_native(
    channel: &Channel,
    max_height: u32,
    platform_cfg: Option<&PlatformConfig>,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> Option<ProbeResult> {
    if crate::security::validate_stream_url_arg(&channel.url).is_err() {
        return None;
    }
    let started_inst = std::time::Instant::now();
    let Some(client) = build_facebook_http_client(effective_proxy, force_ipv4) else {
        return Some(ProbeResult::Error(
            "Cấu hình Proxy không hợp lệ cho Facebook Live".to_string(),
        ));
    };

    let mut req = client
        .get(&channel.url)
        .header("User-Agent", STREAMLINK_UA)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
        )
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Sec-Fetch-Dest", "document")
        .header("Sec-Fetch-Mode", "navigate")
        .header("Sec-Fetch-Site", "none")
        .header("Sec-Fetch-User", "?1")
        .header("Upgrade-Insecure-Requests", "1");

    let has_cookies_path = platform_cfg
        .and_then(|c| c.cookies_path.as_deref())
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let has_browser_cookies = platform_cfg
        .and_then(|c| c.cookies_from_browser.as_deref())
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());

    if let Some(path_str) = platform_cfg
        .and_then(|c| c.cookies_path.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Ok(content) = std::fs::read_to_string(path_str) {
            let now = chrono::Utc::now().timestamp();
            let (pairs, _) = parse_streamlink_cookies_from_netscape(
                &content,
                &channel.url,
                Platform::Facebook,
                now,
            );
            if !pairs.is_empty() {
                let cookie_hdr = pairs
                    .iter()
                    .map(|(k, v)| format!("{}={}", k, v))
                    .collect::<Vec<_>>()
                    .join("; ");
                req = req.header("Cookie", cookie_hdr);
            }
        }
    }

    let mut resp = req.send().await.ok()?;
    let final_path = resp.url().path().to_ascii_lowercase();
    if final_path.starts_with("/login") || final_path.starts_with("/checkpoint") {
        if !has_cookies_path && has_browser_cookies {
            return None;
        }
        return Some(ProbeResult::LoginRequired(
            "Facebook yêu cầu đăng nhập để xem livestream này — vào Cài đặt → Tài khoản & Cookie để đăng nhập Facebook".to_string(),
        ));
    }

    let status = resp.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Some(ProbeResult::RateLimited(
            "Facebook giới hạn tần suất truy cập (HTTP 429)".to_string(),
        ));
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Some(ProbeResult::Offline);
    }
    if !status.is_success() {
        return None;
    }

    const MAX_FB_HTML_BYTES: usize = 6 * 1024 * 1024;
    let mut buf: Vec<u8> = Vec::with_capacity(256 * 1024);
    while let Ok(Some(chunk)) = resp.chunk().await {
        let remaining = MAX_FB_HTML_BYTES.saturating_sub(buf.len());
        if remaining == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
    }
    let html = String::from_utf8_lossy(&buf);

    let parsed = parse_facebook_live_html(&html, &channel.url, max_height)?;
    if matches!(parsed, ProbeResult::LoginRequired(_))
        && !has_cookies_path
        && has_browser_cookies
    {
        return None;
    }
    if let ProbeResult::Live(ref stream) = parsed {
        let dur_ms = started_inst.elapsed().as_millis() as i64;
        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Debug,
                crate::activity_log::LogCategory::Signal,
                "facebook_native_probe",
                format!(
                    "Facebook native phát hiện live ({})",
                    stream.resolution_label.as_deref().unwrap_or("gốc")
                ),
            )
            .channel(
                channel.id.clone(),
                channel.display_name.clone(),
                channel.platform.as_str(),
            )
            .duration_ms(dur_ms),
        );
    }
    Some(parsed)
}

#[allow(clippy::too_many_arguments)]
async fn probe_channel_inner(
    ytdlp_path: Option<&Path>,
    streamlink_path: Option<&Path>,
    ffmpeg_path: Option<&Path>,
    channel: &Channel,
    max_height: u32,
    platform_cfg: Option<&PlatformConfig>,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
    skip_fast_precheck: bool,
) -> ProbeResult {
    let pref = channel.engine_override.unwrap_or(EnginePreference::Auto);

    // 1. Direct FFmpeg / raw stream URL
    if channel.platform == Platform::DirectStream || pref == EnginePreference::DirectFfmpeg {
        return probe_direct_stream(channel, ffmpeg_path, effective_proxy, force_ipv4).await;
    }

    // 2. Explicit Streamlink override
    if pref == EnginePreference::Streamlink {
        return match streamlink_path {
            Some(sl) => {
                probe_via_streamlink(
                    sl,
                    channel,
                    max_height,
                    platform_cfg,
                    effective_proxy,
                    force_ipv4,
                )
                .await
            }
            None => ProbeResult::Error(
                "Kênh đang chọn Streamlink nhưng máy chưa cài streamlink.exe".to_string(),
            ),
        };
    }

    // 2b. MyFreeCams uses a native WebSocket + HLS resolver (yt-dlp has no MFC extractor)
    if channel.platform == Platform::MyFreeCams
        && matches!(pref, EnginePreference::Auto | EnginePreference::YtDlp)
    {
        return crate::mfc::probe_myfreecams_native(
            channel,
            max_height,
            effective_proxy,
            force_ipv4,
        )
        .await;
    }

    // 2c. SinParty uses a native BlackLabel (NaiadSystems) / SinCam resolver (yt-dlp has no extractor)
    if channel.platform == Platform::SinParty
        && matches!(pref, EnginePreference::Auto | EnginePreference::YtDlp)
    {
        return crate::sinparty::probe_sinparty_native(
            channel,
            max_height,
            effective_proxy,
            force_ipv4,
        )
        .await;
    }

    // Fast (~300ms) native room-status pre-check for supported cam platforms:
    // resolves Offline / Private / Away / Hidden without spawning yt-dlp.
    let use_fast_precheck = !skip_fast_precheck
        && matches!(pref, EnginePreference::Auto | EnginePreference::YtDlp)
        && supports_fast_room_status(channel.platform);
    if use_fast_precheck {
        match check_cam_room_status_fast(channel, effective_proxy, force_ipv4).await {
            FastRoomStatus::Offline => return ProbeResult::Offline,
            FastRoomStatus::Private(reason) => return ProbeResult::AwayOrPrivate(reason),
            FastRoomStatus::Public | FastRoomStatus::Unknown => {}
        }
    }

    // 3. Explicit yt-dlp override
    if channel.platform == Platform::Cam4 && matches!(pref, EnginePreference::Auto | EnginePreference::YtDlp) {
        if let Some(native_res) =
            probe_cam4_native(channel, max_height, effective_proxy, force_ipv4).await
        {
            return native_res;
        }
    }

    if channel.platform == Platform::Bigo && matches!(pref, EnginePreference::Auto | EnginePreference::YtDlp) {
        if let Some(native_res) =
            probe_bigo_native(channel, platform_cfg, effective_proxy, force_ipv4).await
        {
            return native_res;
        }
    }

    if channel.platform == Platform::Facebook
        && matches!(pref, EnginePreference::Auto | EnginePreference::YtDlp)
    {
        if let Some(native_res) =
            probe_facebook_native(channel, max_height, platform_cfg, effective_proxy, force_ipv4)
                .await
        {
            return native_res;
        }
    }

    if pref == EnginePreference::YtDlp {
        let res = match ytdlp_path {
            Some(yt) => {
                probe_via_ytdlp(yt, channel, max_height, platform_cfg, effective_proxy, force_ipv4).await
            }
            None => ProbeResult::Error(
                "Chưa có yt-dlp.exe (vào Cài đặt để tải tự động)".to_string(),
            ),
        };
        return recheck_403_via_fast_status(res, channel, effective_proxy, force_ipv4).await;
    }

    // 4. Auto mode: smart routing + fallback
    if channel.platform.prefers_streamlink_first() {
        if let Some(sl) = streamlink_path {
            let res = probe_via_streamlink(
                sl,
                channel,
                max_height,
                platform_cfg,
                effective_proxy,
                force_ipv4,
            )
            .await;
            if !matches!(res, ProbeResult::Error(_)) {
                return res;
            }
        }
    }

    if let Some(yt) = ytdlp_path {
        let res = probe_via_ytdlp(yt, channel, max_height, platform_cfg, effective_proxy, force_ipv4).await;
        let res = recheck_403_via_fast_status(res, channel, effective_proxy, force_ipv4).await;
        let try_streamlink_fallback = match &res {
            ProbeResult::Error(_) => true,
            ProbeResult::RateLimited(m) => m.contains("403"),
            _ => false,
        };
        if try_streamlink_fallback && channel.platform.supports_streamlink() {
            if let Some(sl) = streamlink_path {
                let sl_res = probe_via_streamlink(
                    sl,
                    channel,
                    max_height,
                    platform_cfg,
                    effective_proxy,
                    force_ipv4,
                )
                .await;
                if !matches!(sl_res, ProbeResult::Error(_)) {
                    return sl_res;
                }
            }
        }
        res
    } else if let Some(sl) = streamlink_path {
        probe_via_streamlink(
            sl,
            channel,
            max_height,
            platform_cfg,
            effective_proxy,
            force_ipv4,
        )
        .await
    } else {
        ProbeResult::Error("Chưa có yt-dlp.exe hoặc streamlink.exe".to_string())
    }
}

async fn recheck_403_via_fast_status(
    res: ProbeResult,
    channel: &Channel,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> ProbeResult {
    if let ProbeResult::RateLimited(ref msg) = res {
        if msg.contains("403") && !msg.contains("429") && supports_fast_room_status(channel.platform) {
            match check_cam_room_status_fast(channel, effective_proxy, force_ipv4).await {
                FastRoomStatus::Private(reason) => return ProbeResult::AwayOrPrivate(reason),
                FastRoomStatus::Offline => return ProbeResult::Offline,
                FastRoomStatus::Public | FastRoomStatus::Unknown => {}
            }
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classifies_all_probe_errors_correctly() {
        assert!(matches!(
            classify_probe_error("ERROR: [Chaturbate] alice: Room is currently offline"),
            ProbeResult::Offline
        ));
        assert!(matches!(
            classify_probe_error("error: No playable streams found on this URL"),
            ProbeResult::Offline
        ));
        assert!(matches!(
            classify_probe_error("ERROR: [Chaturbate] alice: Room is in a private show"),
            ProbeResult::AwayOrPrivate(_)
        ));
        assert!(matches!(
            classify_probe_error("ERROR: HTTP Error 429: Too Many Requests / Cloudflare challenge"),
            ProbeResult::RateLimited(ref m) if m.contains("429")
        ));
        assert!(matches!(
            classify_probe_error("ERROR: [Chaturbate] uwuxo: Failed to download m3u8 information: HTTP Error 403: Forbidden"),
            ProbeResult::RateLimited(ref m) if m.contains("403")
        ));
        assert!(matches!(
            classify_probe_error("ERROR: [TikTok] Login required. Use --cookies-from-browser"),
            ProbeResult::LoginRequired(_)
        ));
        assert!(matches!(
            classify_probe_error("ERROR: Could not copy Chrome cookie database. See https://github.com/yt-dlp/yt-dlp/issues/7271 for more info"),
            ProbeResult::LoginRequired(ref m) if m.contains("Cookie")
        ));
        assert!(matches!(
            classify_probe_error("ERROR: This stream is not available in your country"),
            ProbeResult::GeoBlocked(_)
        ));
        // Private / Offline must win over generic 403 so rooms going private aren't punished with 300s RateLimited
        assert!(matches!(
            classify_probe_error("ERROR: [Chaturbate] alice: Room is in a private show (HTTP Error 403 Forbidden)"),
            ProbeResult::AwayOrPrivate(_)
        ));
        assert!(matches!(
            classify_probe_error("ERROR: [Chaturbate] alice: Model is offline (HTTP Error 403)"),
            ProbeResult::Offline
        ));
        assert!(matches!(
            classify_probe_error("ERROR: [Chaturbate] alice: Unable to download webpage: HTTP Error 503: Service Unavailable"),
            ProbeResult::Error(ref m) if m.contains("502/503/504")
        ));
    }

    #[test]
    fn parses_fast_cam_room_status_payloads() {
        // Chaturbate
        assert_eq!(
            parse_chaturbate_status_json(&json!({ "room_status": "public", "url": "https://edge.mmcdn.com/playlist.m3u8" })),
            FastRoomStatus::Public
        );
        assert_eq!(
            parse_chaturbate_status_json(&json!({ "room_status": "public", "url": "" })),
            FastRoomStatus::Unknown
        );
        assert!(matches!(
            parse_chaturbate_status_json(&json!({ "room_status": "private", "url": "" })),
            FastRoomStatus::Private(ref s) if s.contains("Private")
        ));
        assert!(matches!(
            parse_chaturbate_status_json(&json!({ "room_status": "away" })),
            FastRoomStatus::Private(ref s) if s.contains("Away")
        ));
        assert_eq!(
            parse_chaturbate_status_json(&json!({ "room_status": "offline" })),
            FastRoomStatus::Offline
        );

        // Stripchat
        assert_eq!(
            parse_stripchat_status_json(&json!({ "user": { "user": { "status": "public" } } })),
            FastRoomStatus::Public
        );
        assert!(matches!(
            parse_stripchat_status_json(&json!({ "user": { "user": { "status": "private" } } })),
            FastRoomStatus::Private(_)
        ));
        assert!(matches!(
            parse_stripchat_status_json(&json!({ "user": { "user": { "status": "groupShow" } } })),
            FastRoomStatus::Private(ref s) if s.contains("Group")
        ));
        assert_eq!(
            parse_stripchat_status_json(&json!({ "user": { "user": { "status": "off" } } })),
            FastRoomStatus::Offline
        );

        // CamSoda
        assert_eq!(
            parse_camsoda_status_json(&json!({ "status": "online", "private": false })),
            FastRoomStatus::Public
        );
        assert!(matches!(
            parse_camsoda_status_json(&json!({ "status": "online", "private": true })),
            FastRoomStatus::Private(_)
        ));
        assert_eq!(
            parse_camsoda_status_json(&json!({ "status": "offline" })),
            FastRoomStatus::Offline
        );

        // BongaCams
        assert_eq!(
            parse_bongacams_status_json(&json!({ "status": "success", "performerData": { "showType": "public" } })),
            FastRoomStatus::Public
        );
        assert!(matches!(
            parse_bongacams_status_json(&json!({ "status": "success", "performerData": { "showType": "private" } })),
            FastRoomStatus::Private(_)
        ));
        // Empty error payload must return Unknown so full probe catches geo/rate/private states.
        assert_eq!(
            parse_bongacams_status_json(&json!({ "status": "error" })),
            FastRoomStatus::Unknown
        );
        assert_eq!(
            parse_bongacams_status_json(&json!({ "status": "error", "errorMessage": "Model is offline" })),
            FastRoomStatus::Offline
        );
    }

    #[test]
    fn chaturbate_probe_args_include_origin_and_referer_and_cookie_fallback() {
        let ch = Channel {
            id: "1".into(),
            url: "https://chaturbate.com/uwuxo/".into(),
            platform: Platform::Chaturbate,
            streamer_slug: "uwuxo".into(),
            display_name: "uwuxo".into(),
            enabled: true,
            resolution_override: None,
            engine_override: None,
            record_mode_override: None,
            status: crate::models::ChannelStatus::Monitoring,
            status_detail: None,
            active_session_id: None,
            current_part: 0,
            recording_started_at: None,
            live_detected_at: None,
            recorded_bytes: 0,
            recorded_duration_secs: 0,
            resolved_resolution: None,
            grace_until: None,
            last_checked_at: None,
            created_at: "2026-01-01T00:00:00Z".into(),
            avatar_images: Vec::new(),
            screenshot_enabled_override: None,
            screenshot_interval_override: None,
            last_screenshot_at: None,
            is_starred: false,
            last_live_at: None,
            finalize_progress: None,
            live_title: None,
            live_viewer_count: None,
            live_category: None,
            title_include_keywords: Vec::new(),
            title_exclude_keywords: Vec::new(),
            auto_split_max_minutes_override: None,
            auto_split_max_mb_override: None,
        };
        let mut cfg = PlatformConfig::default_for(Platform::Chaturbate);
        cfg.cookies_from_browser = Some("chrome".into());

        let (args_with_cookies, used) =
            build_ytdlp_probe_args(&ch, 1080, Some(&cfg), None, true, true);
        assert!(used);
        assert!(args_with_cookies.contains(&"-4".to_string()));
        assert!(args_with_cookies.contains(&"Origin:https://chaturbate.com".to_string()));
        assert!(args_with_cookies.contains(&"Referer:https://chaturbate.com/".to_string()));
        assert!(args_with_cookies.contains(&"--cookies-from-browser".to_string()));

        let (args_without_cookies, used_no) =
            build_ytdlp_probe_args(&ch, 1080, Some(&cfg), None, true, false);
        assert!(!used_no);
        assert!(!args_without_cookies.contains(&"--cookies-from-browser".to_string()));
    }

    #[test]
    fn injects_chaturbate_origin_referer_into_resolved_stream_if_missing() {
        let sample = json!({
            "is_live": true,
            "requested_formats": [
                { "format_id": "5", "url": "https://edge1.live.mmcdn.com/v.m3u8", "height": 1080, "vcodec": "avc1", "acodec": "none" },
                { "format_id": "a", "url": "https://edge1.live.mmcdn.com/a.m3u8", "vcodec": "none", "acodec": "mp4a" }
            ]
        });
        let res = select_best_stream_from_json(&sample, Platform::Chaturbate, 1080).unwrap();
        assert_eq!(res.http_headers.get("Origin").map(String::as_str), Some("https://chaturbate.com"));
        assert_eq!(res.http_headers.get("Referer").map(String::as_str), Some("https://chaturbate.com/"));
        assert_eq!(res.audio_headers.get("Origin").map(String::as_str), Some("https://chaturbate.com"));
        assert_eq!(res.audio_headers.get("Referer").map(String::as_str), Some("https://chaturbate.com/"));
    }

    #[test]
    fn prefers_h264_over_hevc_at_same_resolution() {
        let sample = json!({
            "is_live": true,
            "formats": [
                { "url": "https://cdn/1080_hevc.flv", "height": 1080, "fps": 60.0, "tbr": 6000.0, "protocol": "https", "vcodec": "hev1", "acodec": "mp4a" },
                { "url": "https://cdn/1080_h264.flv", "height": 1080, "fps": 60.0, "tbr": 5500.0, "protocol": "https", "vcodec": "avc1.64002a", "acodec": "mp4a" }
            ]
        });

        let chosen = select_best_stream_from_json(&sample, Platform::TikTok, 1080).unwrap();
        assert_eq!(chosen.stream_url, "https://cdn/1080_h264.flv");
    }

    #[test]
    fn pairs_youtube_live_separate_video_and_audio_streams() {
        let yt_sample = json!({
            "is_live": true,
            "requested_formats": [
                { "format_id": "312", "url": "https://yt/1080_video.m3u8", "height": 1080, "vcodec": "avc1", "acodec": "none" },
                { "format_id": "234", "url": "https://yt/high_audio.m3u8", "vcodec": "none", "acodec": null, "format_note": "Default, high" }
            ]
        });

        let res = select_best_stream_from_json(&yt_sample, Platform::YouTube, 1080).unwrap();
        assert_eq!(res.stream_url, "https://yt/1080_video.m3u8");
        assert_eq!(res.audio_url.as_deref(), Some("https://yt/high_audio.m3u8"));
        assert_eq!(res.resolution_label.as_deref(), Some("1080p"));
    }

    #[test]
    fn streamlink_quality_chains_respect_cap() {
        assert!(streamlink_quality_chain(1080).starts_with("1080p60"));
        assert!(streamlink_quality_chain(720).starts_with("720p60"));
        assert!(streamlink_quality_chain(480).starts_with("480p60"));
        assert!(streamlink_quality_chain(360).starts_with("360p60"));
    }

    #[test]
    fn ytdlp_probe_args_places_end_of_options_before_url() {
        let ch = Channel {
            id: "c1".into(),
            url: "https://www.twitch.tv/shroud".into(),
            platform: Platform::Twitch,
            streamer_slug: "shroud".into(),
            display_name: "Shroud".into(),
            enabled: true,
            resolution_override: None,
            engine_override: None,
            record_mode_override: None,
            status: crate::models::ChannelStatus::Monitoring,
            status_detail: None,
            active_session_id: None,
            current_part: 0,
            recording_started_at: None,
            live_detected_at: None,
            recorded_bytes: 0,
            recorded_duration_secs: 0,
            resolved_resolution: None,
            grace_until: None,
            last_checked_at: None,
            created_at: "2026-12-12T00:00:00Z".into(),
            avatar_images: Vec::new(),
            screenshot_enabled_override: None,
            screenshot_interval_override: None,
            last_screenshot_at: None,
            is_starred: false,
            last_live_at: None,
            finalize_progress: None,
            live_title: None,
            live_viewer_count: None,
            live_category: None,
            title_include_keywords: Vec::new(),
            title_exclude_keywords: Vec::new(),
            auto_split_max_minutes_override: None,
            auto_split_max_mb_override: None,
        };
        let (args, _) = build_ytdlp_probe_args(&ch, 1080, None, None, false, false);
        let len = args.len();
        assert!(len >= 2);
        assert_eq!(args[len - 2], "--");
        assert_eq!(args[len - 1], ch.url);
    }

    #[test]
    fn best_resolution_cap_selects_highest_above_1080p_and_prefers_aac_audio() {
        assert_eq!(streamlink_quality_chain(0), "best");
        let spec_best = build_ytdlp_format_spec(0, false);
        assert!(!spec_best.contains("height<="));
        assert!(spec_best.contains("ba[acodec^=mp4a]"));

        let sample = json!({
            "is_live": true,
            "formats": [
                { "url": "https://cdn/1080.m3u8", "height": 1080, "fps": 60.0, "tbr": 6000.0, "protocol": "m3u8_native", "vcodec": "avc1", "acodec": "none" },
                { "url": "https://cdn/2160.m3u8", "height": 2160, "fps": 60.0, "tbr": 15000.0, "protocol": "m3u8_native", "vcodec": "avc1", "acodec": "none" },
                { "url": "https://cdn/audio_opus.webm", "vcodec": "none", "acodec": "opus", "abr": 160.0, "tbr": 160.0, "protocol": "https" },
                { "url": "https://cdn/audio_aac.m3u8", "vcodec": "none", "acodec": "mp4a.40.2", "abr": 128.0, "tbr": 128.0, "protocol": "m3u8_native" }
            ]
        });

        let best = select_best_stream_from_json(&sample, Platform::YouTube, 0).unwrap();
        assert_eq!(best.stream_url, "https://cdn/2160.m3u8");
        assert_eq!(best.resolution_label.as_deref(), Some("2160p"));
        assert_eq!(best.audio_url.as_deref(), Some("https://cdn/audio_aac.m3u8"));
    }

    #[test]
    fn classifies_404_not_found_and_extended_offline_messages() {
        assert!(matches!(
            classify_probe_error("ERROR: [twitch] foo: This channel is not currently live"),
            ProbeResult::Offline
        ));
        assert!(matches!(
            classify_probe_error("ERROR: [tiktok] @foo: The live room is not live"),
            ProbeResult::Offline
        ));
        assert!(matches!(
            classify_probe_error("ERROR: HTTP Error 404: Not Found"),
            ProbeResult::Error(ref m) if m.contains("404")
        ));
    }

    #[test]
    fn prefers_same_resolution_muxed_h264_over_split_requested_formats() {
        let with_1080_muxed = json!({
            "is_live": true,
            "requested_formats": [
                { "format_id": "v1080", "url": "https://cdn/v1080.m3u8", "height": 1080, "vcodec": "avc1", "acodec": "none" },
                { "format_id": "a128", "url": "https://cdn/a128.m3u8", "vcodec": "none", "acodec": "mp4a.40.2" }
            ],
            "formats": [
                { "url": "https://cdn/muxed_1080.m3u8", "height": 1080, "fps": 30.0, "tbr": 4500.0, "protocol": "m3u8_native", "vcodec": "avc1.64002a", "acodec": "mp4a.40.2" },
                { "url": "https://cdn/v1080.m3u8", "height": 1080, "vcodec": "avc1", "acodec": "none" },
                { "url": "https://cdn/a128.m3u8", "vcodec": "none", "acodec": "mp4a.40.2" }
            ]
        });
        let chosen = select_best_stream_from_json(&with_1080_muxed, Platform::Chaturbate, 1080).unwrap();
        assert_eq!(chosen.stream_url, "https://cdn/muxed_1080.m3u8");
        assert!(chosen.audio_url.is_none());
        assert_eq!(chosen.resolution_label.as_deref(), Some("1080p"));

        let only_360_muxed = json!({
            "is_live": true,
            "requested_formats": [
                { "format_id": "v1080", "url": "https://cdn/v1080.m3u8", "height": 1080, "vcodec": "avc1", "acodec": "none" },
                { "format_id": "a128", "url": "https://cdn/a128.m3u8", "vcodec": "none", "acodec": "mp4a.40.2" }
            ],
            "formats": [
                { "url": "https://cdn/muxed_360.m3u8", "height": 360, "fps": 30.0, "tbr": 800.0, "protocol": "m3u8_native", "vcodec": "avc1.4d001e", "acodec": "mp4a.40.2" },
                { "url": "https://cdn/v1080.m3u8", "height": 1080, "vcodec": "avc1", "acodec": "none" },
                { "url": "https://cdn/a128.m3u8", "vcodec": "none", "acodec": "mp4a.40.2" }
            ]
        });
        let kept_split = select_best_stream_from_json(&only_360_muxed, Platform::YouTube, 1080).unwrap();
        assert_eq!(kept_split.stream_url, "https://cdn/v1080.m3u8");
        assert_eq!(kept_split.audio_url.as_deref(), Some("https://cdn/a128.m3u8"));
        assert_eq!(kept_split.resolution_label.as_deref(), Some("1080p"));
    }

    #[test]
    fn parses_cam4_bilibili_and_hardened_cam_fast_statuses() {
        // CAM4
        assert_eq!(
            parse_cam4_status_json(&json!({ "online": false })),
            FastRoomStatus::Offline
        );
        assert_eq!(
            parse_cam4_status_json(&json!({ "online": true, "canUseCDN": true, "cdnURL": "https://cdn.cam4.com/a.m3u8", "viewMode": "public" })),
            FastRoomStatus::Public
        );
        assert!(matches!(
            parse_cam4_status_json(&json!({ "online": true, "viewMode": "private_show" })),
            FastRoomStatus::Private(_)
        ));

        // Bilibili
        assert_eq!(
            parse_bilibili_status_json(&json!({ "code": 0, "data": { "live_status": 1 } })),
            FastRoomStatus::Public
        );
        assert_eq!(
            parse_bilibili_status_json(&json!({ "code": 0, "data": { "live_status": 0 } })),
            FastRoomStatus::Offline
        );
        assert_eq!(
            parse_bilibili_status_json(&json!({ "code": -400 })),
            FastRoomStatus::Unknown
        );

        // Stripchat isLive=false override
        assert_eq!(
            parse_stripchat_status_json(&json!({ "user": { "user": { "status": "public", "isLive": false } } })),
            FastRoomStatus::Offline
        );

        // CamSoda empty stream_name -> Unknown
        assert_eq!(
            parse_camsoda_status_json(&json!({ "status": "online", "stream": { "stream_name": "" } })),
            FastRoomStatus::Unknown
        );

        // BongaCams geo/rate error -> Unknown, private error -> Private
        assert_eq!(
            parse_bongacams_status_json(&json!({ "status": "error", "message": "geo blocked" })),
            FastRoomStatus::Unknown
        );
        assert!(matches!(
            parse_bongacams_status_json(&json!({ "status": "error", "error": "Room is private" })),
            FastRoomStatus::Private(_)
        ));
    }

    #[test]
    fn classifies_platform_specific_errors_and_playlist_live_status() {
        assert!(matches!(
            classify_probe_error_for_platform(
                Platform::Facebook,
                "https://www.facebook.com/page/live",
                "ERROR: Unsupported URL: https://www.facebook.com/page/live"
            ),
            ProbeResult::Offline
        ));
        assert!(matches!(
            classify_probe_error_for_platform(
                Platform::Cam4,
                "https://www.cam4.com/dollycavell",
                "ERROR: [CAM4] dollycavell: Failed to obtain m3u8 URL"
            ),
            ProbeResult::Offline
        ));
        assert!(matches!(
            classify_probe_error_for_platform(
                Platform::Bilibili,
                "https://live.bilibili.com/123456",
                "ERROR: [BiliLive] 123456: ; please report this issue"
            ),
            ProbeResult::Offline
        ));

        // Upcoming / ended live_status rejected as offline
        let upcoming = json!({
            "live_status": "is_upcoming",
            "url": "https://yt/live.m3u8"
        });
        assert_eq!(
            select_best_stream_from_json(&upcoming, Platform::YouTube, 1080).unwrap_err(),
            "__OFFLINE__"
        );

        // Playlist JSON selects the live entry
        let playlist = json!({
            "_type": "playlist",
            "entries": [
                { "is_live": false, "url": "https://www.youtube.com/watch?v=vod" },
                { "is_live": true, "url": "https://www.youtube.com/live/master.m3u8", "height": 720, "protocol": "m3u8_native", "vcodec": "avc1", "acodec": "mp4a" }
            ]
        });
        let picked = select_best_stream_from_json(&playlist, Platform::YouTube, 1080).unwrap();
        assert_eq!(picked.stream_url, "https://www.youtube.com/live/master.m3u8");
        assert!(picked.is_hls);

        // Prefers H.264 HLS over AV1 DASH requested_formats
        let prefer_compat = json!({
            "is_live": true,
            "requested_formats": [
                { "url": "https://cdn/av1.mpd", "height": 1080, "protocol": "http_dash_segments", "vcodec": "av01.0.08M.08", "acodec": "none" },
                { "url": "https://cdn/audio.m4a", "protocol": "http_dash_segments", "vcodec": "none", "acodec": "mp4a.40.2" }
            ],
            "formats": [
                { "url": "https://cdn/av1.mpd", "height": 1080, "protocol": "http_dash_segments", "vcodec": "av01.0.08M.08", "acodec": "none" },
                { "url": "https://cdn/h264_720.m3u8", "height": 720, "protocol": "m3u8_native", "vcodec": "avc1.64001f", "acodec": "mp4a.40.2" }
            ]
        });
        let chosen = select_best_stream_from_json(&prefer_compat, Platform::YouTube, 1080).unwrap();
        assert_eq!(chosen.stream_url, "https://cdn/h264_720.m3u8");
        assert!(chosen.is_hls);
        assert!(!chosen.is_dash_segments);
    }

    #[test]
    fn youtube_playlist_probe_args_include_playlist_end_and_format_spec_avoids_vp_av1() {
        let ch = Channel {
            id: "r1".into(),
            url: "https://www.youtube.com/playlist?list=PL123".into(),
            platform: Platform::YouTube,
            streamer_slug: "mychannel".into(),
            display_name: "MyChannel".into(),
            enabled: true,
            resolution_override: None,
            engine_override: None,
            record_mode_override: None,
            status: crate::models::ChannelStatus::Monitoring,
            status_detail: None,
            active_session_id: None,
            current_part: 0,
            recording_started_at: None,
            live_detected_at: None,
            recorded_bytes: 0,
            recorded_duration_secs: 0,
            resolved_resolution: None,
            grace_until: None,
            last_checked_at: None,
            created_at: "2026-12-21T00:00:00Z".into(),
            avatar_images: Vec::new(),
            screenshot_enabled_override: None,
            screenshot_interval_override: None,
            last_screenshot_at: None,
            is_starred: false,
            last_live_at: None,
            finalize_progress: None,
            live_title: None,
            live_viewer_count: None,
            live_category: None,
            title_include_keywords: Vec::new(),
            title_exclude_keywords: Vec::new(),
            auto_split_max_minutes_override: None,
            auto_split_max_mb_override: None,
        };
        let (args, _) = build_ytdlp_probe_args(&ch, 1080, None, None, true, false);
        assert!(args.windows(2).any(|w| w[0] == "--playlist-end" && w[1] == "5"));
        let spec = build_ytdlp_format_spec(1080, false);
        assert!(spec.contains("[vcodec^=h264]"));
        assert!(spec.contains("[vcodec!^=vp][vcodec!^=av01]"));
    }

    #[test]
    fn regression_classify_probe_error_respects_word_boundaries_and_prefix_stripping() {
        for benign in [
            "WARNING: [generic] streamer runaway is live right now",
            "ERROR: [twitch] offlinetv stream fetch timeout",
            "ERROR: [bilibili] room 14290 connection timed out",
            "WARNING: [kick] crispy video stream unavailable",
        ] {
            let res = classify_probe_error(benign);
            assert!(
                !matches!(
                    res,
                    ProbeResult::Offline
                        | ProbeResult::RateLimited(_)
                        | ProbeResult::AwayOrPrivate(_)
                ),
                "unexpected misclassification for '{}': {:?}",
                benign,
                res
            );
        }
        assert!(matches!(
            classify_probe_error("ERROR: [youtube] HTTP Error 429: Too Many Requests"),
            ProbeResult::RateLimited(_)
        ));
    }

    #[test]
    fn regression_select_best_stream_handles_unknown_height_mhtml_and_audio_dash() {
        // Unknown-height requested_formats should NOT be downgraded to 360p fallback
        let unknown_h = json!({
            "is_live": true,
            "requested_formats": [
                { "url": "https://cdn/v.m3u8", "protocol": "m3u8_native", "vcodec": "avc1.640028", "acodec": "none" },
                { "url": "https://cdn/a.m3u8", "protocol": "m3u8_native", "vcodec": "none", "acodec": "mp4a.40.2" }
            ],
            "formats": [
                { "url": "https://cdn/low360.m3u8", "height": 360, "protocol": "m3u8_native", "vcodec": "avc1.42001e", "acodec": "mp4a.40.2" }
            ]
        });
        let picked = select_best_stream_from_json(&unknown_h, Platform::YouTube, 1080).unwrap();
        assert_eq!(picked.stream_url, "https://cdn/v.m3u8");
        assert_eq!(picked.audio_url.as_deref(), Some("https://cdn/a.m3u8"));

        // Storyboard mhtml must be ignored; DASH audio must propagate is_dash_segments
        let mhtml_and_dash = json!({
            "is_live": true,
            "formats": [
                { "url": "https://cdn/sb.mhtml", "ext": "mhtml", "protocol": "mhtml", "vcodec": "images", "height": 1080 },
                { "url": "https://cdn/video.m3u8", "height": 720, "protocol": "m3u8_native", "vcodec": "avc1.4d401f", "acodec": "none" },
                { "url": "https://cdn/audio.mpd", "protocol": "http_dash_segments", "vcodec": "none", "acodec": "mp4a.40.2" }
            ]
        });
        let picked2 =
            select_best_stream_from_json(&mhtml_and_dash, Platform::YouTube, 1080).unwrap();
        assert_eq!(picked2.stream_url, "https://cdn/video.m3u8");
        assert_eq!(picked2.audio_url.as_deref(), Some("https://cdn/audio.mpd"));
        assert!(picked2.is_dash_segments);

        // streamlink_quality_chain must never include "worst"
        for h in [0, 360, 480, 720, 1080, 1440, 2160] {
            let chain = streamlink_quality_chain(h);
            assert!(
                !chain.split(',').any(|q| q.trim().eq_ignore_ascii_case("worst")),
                "chain for {}p contained worst: {}",
                h,
                chain
            );
        }

        // format spec uses height<=? and excludes av1
        let spec_720 = build_ytdlp_format_spec(720, false);
        assert!(spec_720.contains("height<=?720"));
        assert!(spec_720.contains("[vcodec!^=av1]"));
    }

    #[test]
    fn regression_stripchat_geo_idle_chaturbate_hls_source_and_url_stripping() {
        // Stripchat isGeoBanned must return Unknown (not false Offline)
        let sc_geo = json!({
            "user": { "isGeoBanned": true, "user": { "status": "public", "isLive": false } },
            "cam": { "isCamAvailable": false }
        });
        assert_eq!(parse_stripchat_status_json(&sc_geo), FastRoomStatus::Unknown);

        // Stripchat idle with isLive=false && isCamAvailable=false -> Offline (not Away)
        let sc_idle = json!({
            "user": { "user": { "status": "idle", "isLive": false } },
            "cam": { "isCamAvailable": false }
        });
        assert_eq!(parse_stripchat_status_json(&sc_idle), FastRoomStatus::Offline);

        // Stripchat public with isLive=true && isCamAvailable=false -> Unknown (transition)
        let sc_trans = json!({
            "user": { "user": { "status": "public", "isLive": true } },
            "cam": { "isCamAvailable": false }
        });
        assert_eq!(parse_stripchat_status_json(&sc_trans), FastRoomStatus::Unknown);

        // Chaturbate chatvideocontext empty hls_source -> Unknown
        let cb_empty = json!({ "room_status": "public", "hls_source": "" });
        assert_eq!(parse_chaturbate_status_json(&cb_empty), FastRoomStatus::Unknown);

        // Hyphenated usernames in URLs must NOT trigger away/offline misclassification
        assert!(matches!(
            classify_probe_error("error: No playable streams found on this URL: https://twitch.tv/cast-away"),
            ProbeResult::Offline
        ));
        assert!(matches!(
            classify_probe_error("ERROR: [Stripchat] x: HTTP Error 418: I'm a teapot"),
            ProbeResult::RateLimited(_)
        ));
        assert!(matches!(
            classify_probe_error("ERROR: [Stripchat] x: HTTP Error 451"),
            ProbeResult::GeoBlocked(_)
        ));
        assert!(matches!(
            classify_probe_error("ERROR: [Stripchat] x: room is in p2pvoice"),
            ProbeResult::AwayOrPrivate(_)
        ));
        assert!(matches!(
            classify_probe_error("ERROR: [Stripchat] x: no active streams found"),
            ProbeResult::Offline
        ));
    }

    #[test]
    fn streamlink_cookie_parser_skips_expired_and_extracts_twitch_oauth() {
        let now = 1_800_000_000i64;
        let content = concat!(
            "# Netscape HTTP Cookie File\n",
            ".twitch.tv\tTRUE\t/\tTRUE\t1900000000\tauth-token\tvalid_oauth_123\n",
            ".twitch.tv\tTRUE\t/\tTRUE\t1700000000\told_tok\texpired_val\n",
            "#HttpOnly_.twitch.tv\tTRUE\t/\tTRUE\t0\ttwitch_session\tsess_abc\n",
            ".youtube.com\tTRUE\t/\tTRUE\t1900000000\tSID\twrong_domain\n",
        );
        let (pairs, oauth) = parse_streamlink_cookies_from_netscape(
            content,
            "https://www.twitch.tv/shroud",
            Platform::Twitch,
            now,
        );
        assert_eq!(oauth.as_deref(), Some("valid_oauth_123"));
        assert_eq!(
            pairs,
            vec![
                ("auth-token".to_string(), "valid_oauth_123".to_string()),
                ("twitch_session".to_string(), "sess_abc".to_string()),
            ]
        );
    }

    #[test]
    fn youtube_probe_args_include_js_runtimes_and_non_youtube_omits_them() {
        let yt_args = build_ytdlp_js_runtime_args(
            Platform::YouTube,
            "https://www.youtube.com/watch?v=s4qIdyuvh30",
        );
        assert!(yt_args.windows(2).any(|w| w[0] == "--js-runtimes" && w[1].starts_with("node")));
        assert!(yt_args.windows(2).any(|w| w[0] == "--js-runtimes" && w[1].starts_with("deno")));

        let gen_yt_args = build_ytdlp_js_runtime_args(
            Platform::Generic,
            "https://youtu.be/s4qIdyuvh30",
        );
        assert!(gen_yt_args.iter().any(|a| a == "--js-runtimes"));

        let tw_args = build_ytdlp_js_runtime_args(
            Platform::Twitch,
            "https://www.twitch.tv/shroud",
        );
        assert!(tw_args.is_empty());
    }

    #[test]
    fn youtube_no_video_formats_and_js_challenge_errors_are_not_offline() {
        let yt_no_fmt = "ERROR: [youtube] s4qIdyuvh30: No video formats found!; please report this issue";
        assert!(matches!(
            classify_probe_error(yt_no_fmt),
            ProbeResult::Error(_)
        ));
        assert!(matches!(
            classify_probe_error_for_platform(
                Platform::YouTube,
                "https://www.youtube.com/watch?v=s4qIdyuvh30",
                "ERROR: [youtube] s4qIdyuvh30: No video formats found!"
            ),
            ProbeResult::Error(msg) if msg.contains("Node.js/Deno")
        ));
        let js_warn = "WARNING: [youtube] s4qIdyuvh30: n challenge solving failed: Ensure you have a supported JavaScript runtime";
        assert!(matches!(
            classify_probe_error(js_warn),
            ProbeResult::Error(msg) if msg.contains("Node.js")
        ));
        // Non-YouTube plain "no video formats" without "please report" stays Offline
        assert!(matches!(
            classify_probe_error("ERROR: [twitch] foo: no video formats"),
            ProbeResult::Offline
        ));
    }

    #[test]
    fn stripchat_unable_to_extract_stream_host_returns_explicit_error() {
        let stderr = "ERROR: [Stripchat] x: Unable to extract stream host; please report this issue";
        assert!(matches!(
            classify_probe_error_for_platform(
                Platform::Stripchat,
                "https://stripchat.com/x",
                stderr
            ),
            ProbeResult::Error(msg) if msg.contains("Lỗi tương thích Stripchat") && msg.contains("stream host")
        ));
    }

    #[test]
    fn tiktok_selects_flv_hd_and_rejects_flv_ao_and_hls_5xx() {
        let sample = json!({
            "is_live": true,
            "requested_formats": [
                { "format_id": "hls-pull", "url": "https://cdn/live.m3u8", "vcodec": "h264", "acodec": null, "protocol": "m3u8_native" }
            ],
            "formats": [
                { "format_id": "flv-ao", "url": "https://cdn/audio.flv", "vcodec": "h264", "acodec": null, "protocol": "https" },
                { "format_id": "flv-hd1", "url": "https://cdn/hd1.flv", "vcodec": "h264", "acodec": null, "protocol": "https" },
                { "format_id": "flv-hd", "url": "https://cdn/hd.flv", "vcodec": "h264", "acodec": null, "protocol": "https" },
                { "format_id": "hls-hd", "url": "https://cdn/hd.m3u8", "vcodec": "h264", "acodec": null, "protocol": "m3u8_native" },
                { "format_id": "hls-pull", "url": "https://cdn/live.m3u8", "vcodec": "h264", "acodec": null, "protocol": "m3u8_native" }
            ]
        });
        let chosen = select_best_stream_from_json(&sample, Platform::TikTok, 1080).unwrap();
        assert_eq!(chosen.stream_url, "https://cdn/hd.flv");
        assert!(!chosen.is_hls);

        // Even if requested_formats is flv-ao, never select it
        let ao_only = json!({
            "is_live": true,
            "requested_formats": [
                { "format_id": "flv-ao", "url": "https://cdn/audio.flv", "vcodec": "h264", "acodec": null, "protocol": "https" }
            ],
            "formats": [
                { "format_id": "flv-ao", "url": "https://cdn/audio.flv", "vcodec": "h264", "acodec": null, "protocol": "https" }
            ]
        });
        assert!(select_best_stream_from_json(&ao_only, Platform::TikTok, 1080).is_err());

        let spec = build_ytdlp_format_spec_for_platform(Platform::TikTok, 1080, true);
        assert!(spec.contains("[format_id!$=ao]"));
        assert!(spec.contains("[format_id^=flv]"));
        assert!(spec.contains("height<=?1080"));
    }

    #[test]
    fn chaturbate_and_camsoda_pair_separate_aac_audio_tracks_with_null_acodec() {
        // Test manual formats fallback when acodec is null on separate audio tracks
        let cb_sample = json!({
            "is_live": true,
            "formats": [
                { "format_id": "audio_other", "url": "https://cb/opus.m3u8", "vcodec": "none", "acodec": null, "protocol": "m3u8_native", "format_note": "low" },
                { "format_id": "audio_aac_128-Audio_200_5", "url": "https://cb/aac128.m3u8", "vcodec": "none", "acodec": null, "protocol": "m3u8_native", "format_note": "Audio_200_5, high" },
                { "format_id": "5", "url": "https://cb/1080.m3u8", "height": 1080, "vcodec": "avc1.640028", "acodec": "none", "protocol": "m3u8_native" }
            ]
        });
        let cb_res = select_best_stream_from_json(&cb_sample, Platform::Chaturbate, 1080).unwrap();
        assert_eq!(cb_res.stream_url, "https://cb/1080.m3u8");
        assert_eq!(cb_res.audio_url.as_deref(), Some("https://cb/aac128.m3u8"));

        let cs_sample = json!({
            "is_live": true,
            "requested_formats": [
                { "format_id": "hls-3", "url": "https://cs/720.m3u8", "height": 720, "vcodec": "avc1.42c01f", "acodec": "none", "protocol": "m3u8_native" },
                { "format_id": "hls-aac-undefined_a2", "url": "https://cs/audio.m3u8", "vcodec": "none", "acodec": null, "protocol": "m3u8_native" }
            ]
        });
        let cs_res = select_best_stream_from_json(&cs_sample, Platform::CamSoda, 1080).unwrap();
        assert_eq!(cs_res.stream_url, "https://cs/720.m3u8");
        assert_eq!(cs_res.audio_url.as_deref(), Some("https://cs/audio.m3u8"));
    }

    #[test]
    fn parse_bigo_studio_info_handles_live_need_login_and_offline() {
        let live = json!({
            "code": 0,
            "data": {
                "alive": 1,
                "hls_src": "https://cdn.bigo.tv/live/room.m3u8",
                "roomTopic": "Chill Music",
                "nick_name": "BigoStar"
            }
        });
        match parse_bigo_studio_info_json(&live) {
            Some(ProbeResult::Live(s)) => {
                assert_eq!(s.stream_url, "https://cdn.bigo.tv/live/room.m3u8");
                assert!(s.is_hls);
                assert_eq!(s.stream_title.as_deref(), Some("Chill Music"));
                // Bigo Live CDN rejects mismatched Origin headers; Referer is still set.
                assert_eq!(s.http_headers.get("Origin"), None);
                assert_eq!(s.http_headers.get("Referer").map(String::as_str), Some("https://www.bigo.tv/"));
            }
            other => panic!("expected Live, got {:?}", other),
        }

        let need_login = json!({
            "code": 0,
            "data": { "alive": 0, "hls_src": "", "cdn_src": [], "needLogin": true }
        });
        assert!(matches!(
            parse_bigo_studio_info_json(&need_login),
            Some(ProbeResult::LoginRequired(msg)) if msg.contains("Bigo Live yêu cầu đăng nhập")
        ));

        let offline = json!({
            "code": 0,
            "data": { "alive": 0, "hls_src": "", "cdn_src": [], "needLogin": false }
        });
        assert!(matches!(
            parse_bigo_studio_info_json(&offline),
            Some(ProbeResult::Offline)
        ));
    }

    #[test]
    fn parse_facebook_live_html_detects_live_offline_and_vod() {
        let mpd_xml = r#"<?xml version="1.0"?><MPD><Period><AdaptationSet><Representation id="v-720" mimeType="video/mp4" codecs="avc1.4d401f" width="1280" height="720" frameRate="30" bandwidth="2000000"/><Representation id="v-1080" mimeType="video/mp4" codecs="avc1.4d401e" width="1920" height="1080" frameRate="60" bandwidth="6500000"/></AdaptationSet></Period></MPD>"#;
        let live_payload = json!({
            "require": [{
                "__bbox": {
                    "result": {
                        "data": {
                            "user": {
                                "currently_live_video": {
                                    "id": "1810777883338953",
                                    "is_live_streaming": true,
                                    "broadcast_status": "LIVE",
                                    "savable_title": { "text": "Sparta Live Stream" },
                                    "liveViewerCount": 92,
                                    "videoDeliveryLegacyFields": {
                                        "dash_manifest_url": "https://video-sin6-2.xx.fbcdn.net/live-dash/1824681602665193.mpd?ccb=2-4",
                                        "dash_manifest_xml_string": mpd_xml
                                    }
                                }
                            }
                        }
                    }
                }
            }]
        });
        let live_html = format!(
            "<html><head><title>Spartakus</title></head><body><script type=\"application/json\" data-sjs>{}</script></body></html>",
            live_payload
        );

        match parse_facebook_live_html(&live_html, "https://www.facebook.com/Sparta/live", 0) {
            Some(ProbeResult::Live(s)) => {
                assert_eq!(
                    s.stream_url,
                    "https://video-sin6-2.xx.fbcdn.net/live-dash/1824681602665193.mpd?ccb=2-4"
                );
                assert!(!s.is_hls);
                assert!(s.is_dash_segments);
                assert_eq!(s.height, Some(1080));
                assert_eq!(s.resolution_label.as_deref(), Some("1080p"));
                assert_eq!(s.stream_title.as_deref(), Some("Sparta Live Stream"));
                assert_eq!(s.viewer_count, Some(92));
            }
            other => panic!("expected Live 1080p, got {:?}", other),
        }

        match parse_facebook_live_html(&live_html, "https://www.facebook.com/Sparta/live", 720) {
            Some(ProbeResult::Live(s)) => {
                assert_eq!(s.height, Some(720));
                assert_eq!(s.resolution_label.as_deref(), Some("720p"));
            }
            other => panic!("expected Live 720p, got {:?}", other),
        }

        // Offline /live page with currently_live_video: null AND an embedded past VOD must still return Offline
        let offline_payload = json!({
            "currently_live_video": null,
            "past_video": {
                "is_live_streaming": false,
                "broadcast_status": "VOD_READY",
                "videoDeliveryLegacyFields": {
                    "dash_manifest_url": "https://video.xx.fbcdn.net/old-vod.mpd"
                }
            }
        });
        let offline_html = format!(
            "<html><head><title>MixiGaming</title></head><body><script type=\"application/json\">{}</script></body></html>",
            offline_payload
        );
        assert!(matches!(
            parse_facebook_live_html(&offline_html, "https://www.facebook.com/MixiGaming/live", 0),
            Some(ProbeResult::Offline)
        ));

        // Direct /videos/<id> live vs VOD_READY
        let vid_live_payload = json!({
            "id": "1810777883338953",
            "is_live_streaming": true,
            "broadcast_status": "LIVE",
            "videoDeliveryLegacyFields": {
                "dash_manifest_url": "https://video.xx.fbcdn.net/live.mpd"
            }
        });
        let vid_live_html = format!(
            "<html><body><script type=\"application/json\">{}</script></body></html>",
            vid_live_payload
        );
        assert!(matches!(
            parse_facebook_live_html(
                &vid_live_html,
                "https://www.facebook.com/Sparta/videos/1810777883338953",
                0
            ),
            Some(ProbeResult::Live(_))
        ));

        let vid_ended_payload = json!({
            "id": "1810777883338953",
            "is_live_streaming": false,
            "broadcast_status": "VOD_READY",
            "videoDeliveryLegacyFields": {
                "dash_manifest_url": "https://video.xx.fbcdn.net/ended.mpd"
            }
        });
        let vid_ended_html = format!(
            "<html><body><script type=\"application/json\">{}</script></body></html>",
            vid_ended_payload
        );
        assert!(matches!(
            parse_facebook_live_html(
                &vid_ended_html,
                "https://www.facebook.com/Sparta/videos/1810777883338953",
                0
            ),
            Some(ProbeResult::Offline)
        ));
    }

    #[test]
    fn parse_streamlink_cookies_handles_multibyte_utf8_comments_without_panic() {
        let content = "# Đăng nhập kênh Việt\n#HttpOnly_example.com\tTRUE\t/\tTRUE\t9999999999\tsid\tabc123\n";
        let (pairs, _) = parse_streamlink_cookies_from_netscape(
            content,
            "https://example.com/live",
            Platform::Generic,
            0,
        );
        assert_eq!(pairs, vec![("sid".to_string(), "abc123".to_string())]);
    }
}
