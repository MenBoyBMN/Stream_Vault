use crate::models::{Channel, Platform};
use crate::resolver::{FastRoomStatus, ProbeResult, ResolvedStream};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const SINPARTY_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const SINPARTY_ORIGIN: &str = "https://sinparty.com";
const SINPARTY_REFERER: &str = "https://sinparty.com/";
const NAIAD_MANIFEST_BASE: &str = "https://manifest-server.naiadsystems.com/live";
const SINPARTY_API_BASE: &str = "https://api.sinparty.com";

const BL_MANIFEST_CACHE_TTL: Duration = Duration::from_secs(10);
const SINCAM_LIVE_CACHE_TTL: Duration = Duration::from_secs(10);
const SINCAM_HASH_CACHE_TTL: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SinPartyRoomKind {
    BlackLabel,
    SinCam,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SinPartyRoomTarget {
    pub slug: String,
    pub kind: SinPartyRoomKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NaiadManifestChoice {
    pub media_url: Option<String>,
    pub master_url: Option<String>,
    pub height: Option<u32>,
    pub viewer_count: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedHlsMaster {
    pub video_url: String,
    pub audio_url: Option<String>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone)]
struct SinCamLiveInfo {
    playback_url: String,
    stream_title: Option<String>,
    viewer_count: Option<u64>,
}

#[derive(Debug, Clone)]
struct AudioTrackCandidate {
    uri: String,
    is_default: bool,
    is_autoselect: bool,
}

fn is_ipv6_proxy_url(proxy_url: Option<&str>) -> bool {
    proxy_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|p| reqwest::Url::parse(p).ok())
        .and_then(|u| u.host_str().map(|h| h.starts_with('[') || h.contains(':')))
        .unwrap_or(false)
}

fn build_sinparty_http_client(
    effective_proxy: Option<&str>,
    force_ipv4: bool,
    timeout_secs: u64,
) -> Result<reqwest::Client, String> {
    type SinpartyClientCache =
        std::sync::Mutex<HashMap<(Option<String>, bool, u64), reqwest::Client>>;
    static CLIENT_CACHE: OnceLock<SinpartyClientCache> = OnceLock::new();
    let cache = CLIENT_CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let proxy_key = effective_proxy
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let key = (proxy_key.clone(), force_ipv4, timeout_secs);
    if let Ok(guard) = cache.lock() {
        if let Some(c) = guard.get(&key) {
            return Ok(c.clone());
        }
    }

    let mut builder = reqwest::Client::builder()
        .use_native_tls()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(timeout_secs))
        .pool_max_idle_per_host(16)
        .user_agent(SINPARTY_UA);
    if force_ipv4 && !is_ipv6_proxy_url(effective_proxy) {
        builder = builder.local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    }
    if let Some(ref proxy_str) = proxy_key {
        let proxy = reqwest::Proxy::all(proxy_str)
            .map_err(|e| format!("Cấu hình Proxy không hợp lệ cho SinParty: {}", e))?;
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    let client = builder
        .build()
        .map_err(|e| format!("Không tạo được HTTP client cho SinParty: {}", e))?;
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 16 {
            guard.clear();
        }
        guard.insert(key, client.clone());
    }
    Ok(client)
}

fn make_sinparty_headers() -> HashMap<String, String> {
    let mut headers = HashMap::new();
    headers.insert("User-Agent".to_string(), SINPARTY_UA.to_string());
    headers.insert("Origin".to_string(), SINPARTY_ORIGIN.to_string());
    headers.insert("Referer".to_string(), SINPARTY_REFERER.to_string());
    headers
}

// --- Caches ---

fn bl_manifest_cache() -> &'static std::sync::Mutex<HashMap<String, (Instant, Value)>> {
    static CACHE: OnceLock<std::sync::Mutex<HashMap<String, (Instant, Value)>>> = OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn cache_bl_manifest(slug: &str, json: &Value) {
    if let Ok(mut guard) = bl_manifest_cache().lock() {
        if guard.len() >= 256 {
            guard.retain(|_, (ts, _)| ts.elapsed() < BL_MANIFEST_CACHE_TTL);
        }
        guard.insert(slug.to_ascii_lowercase(), (Instant::now(), json.clone()));
    }
}

fn take_fresh_bl_manifest(slug: &str) -> Option<Value> {
    let mut guard = bl_manifest_cache().lock().ok()?;
    let key = slug.to_ascii_lowercase();
    if let Some((ts, val)) = guard.remove(&key) {
        if ts.elapsed() < BL_MANIFEST_CACHE_TTL {
            return Some(val);
        }
    }
    None
}

fn clear_bl_manifest(slug: &str) {
    if let Ok(mut guard) = bl_manifest_cache().lock() {
        guard.remove(&slug.to_ascii_lowercase());
    }
}

fn sincam_live_cache() -> &'static std::sync::Mutex<HashMap<String, (Instant, SinCamLiveInfo)>> {
    static CACHE: OnceLock<std::sync::Mutex<HashMap<String, (Instant, SinCamLiveInfo)>>> =
        OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn cache_sincam_live(slug: &str, info: &SinCamLiveInfo) {
    if let Ok(mut guard) = sincam_live_cache().lock() {
        if guard.len() >= 256 {
            guard.retain(|_, (ts, _)| ts.elapsed() < SINCAM_LIVE_CACHE_TTL);
        }
        guard.insert(slug.to_ascii_lowercase(), (Instant::now(), info.clone()));
    }
}

fn take_fresh_sincam_live(slug: &str) -> Option<SinCamLiveInfo> {
    let mut guard = sincam_live_cache().lock().ok()?;
    let key = slug.to_ascii_lowercase();
    if let Some((ts, info)) = guard.remove(&key) {
        if ts.elapsed() < SINCAM_LIVE_CACHE_TTL {
            return Some(info);
        }
    }
    None
}

type SincamHashCache = std::sync::Mutex<HashMap<String, (Instant, Option<String>)>>;

fn sincam_hash_cache() -> &'static SincamHashCache {
    static CACHE: OnceLock<SincamHashCache> = OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn get_fresh_sincam_hash(slug: &str) -> Option<Option<String>> {
    let guard = sincam_hash_cache().lock().ok()?;
    let key = slug.to_ascii_lowercase();
    if let Some((ts, val)) = guard.get(&key) {
        if ts.elapsed() < SINCAM_HASH_CACHE_TTL {
            return Some(val.clone());
        }
    }
    None
}

fn cache_sincam_hash(slug: &str, user_hash: Option<String>) {
    if let Ok(mut guard) = sincam_hash_cache().lock() {
        if guard.len() >= 512 {
            guard.retain(|_, (ts, _)| ts.elapsed() < SINCAM_HASH_CACHE_TTL);
        }
        guard.insert(slug.to_ascii_lowercase(), (Instant::now(), user_hash));
    }
}

// --- Parsing helpers ---

pub(crate) fn extract_sinparty_target(channel: &Channel) -> Option<SinPartyRoomTarget> {
    if let Ok(parsed) = crate::platform::parse_channel_url(&channel.url) {
        if parsed.platform == Platform::SinParty {
            if let Ok(url) = reqwest::Url::parse(&parsed.normalized_url) {
                let segs: Vec<&str> = url
                    .path_segments()
                    .map(|iter| iter.filter(|s| !s.is_empty()).collect())
                    .unwrap_or_default();
                match segs.as_slice() {
                    [prefix, u, ..] if prefix.eq_ignore_ascii_case("live") => {
                        let slug = u.trim().to_ascii_lowercase();
                        if !slug.is_empty() {
                            return Some(SinPartyRoomTarget {
                                slug,
                                kind: SinPartyRoomKind::BlackLabel,
                            });
                        }
                    }
                    [u, ..] => {
                        let slug = u.trim().to_ascii_lowercase();
                        if !slug.is_empty() {
                            return Some(SinPartyRoomTarget {
                                slug,
                                kind: SinPartyRoomKind::SinCam,
                            });
                        }
                    }
                    [] => {}
                }
            }
            let slug = parsed.streamer_slug.trim().to_ascii_lowercase();
            if !slug.is_empty() {
                let kind = if parsed.normalized_url.to_ascii_lowercase().contains("/live/") {
                    SinPartyRoomKind::BlackLabel
                } else {
                    SinPartyRoomKind::SinCam
                };
                return Some(SinPartyRoomTarget { slug, kind });
            }
        }
    }

    let slug = channel.streamer_slug.trim().to_ascii_lowercase();
    if slug.is_empty() {
        return None;
    }
    let kind = if channel.url.to_ascii_lowercase().contains("/live/") {
        SinPartyRoomKind::BlackLabel
    } else {
        SinPartyRoomKind::SinCam
    };
    Some(SinPartyRoomTarget { slug, kind })
}

fn is_better_variant(
    candidate_h: u32,
    candidate_bw: u64,
    best_h: u32,
    best_bw: u64,
    max_height: u32,
) -> bool {
    if max_height == 0 {
        return (candidate_h, candidate_bw) > (best_h, best_bw);
    }
    let cand_within = candidate_h > 0 && candidate_h <= max_height;
    let best_within = best_h > 0 && best_h <= max_height;
    if cand_within && !best_within {
        true
    } else if !cand_within && best_within {
        false
    } else if cand_within {
        (candidate_h, candidate_bw) > (best_h, best_bw)
    } else if candidate_h == 0 && best_h == 0 {
        candidate_bw > best_bw
    } else if candidate_h == 0 {
        false
    } else if best_h == 0 {
        true
    } else {
        (candidate_h, std::cmp::Reverse(candidate_bw)) < (best_h, std::cmp::Reverse(best_bw))
    }
}

pub(crate) fn parse_naiad_manifest_json(json: &Value, max_height: u32) -> Option<NaiadManifestChoice> {
    let mp4_hls = json.get("formats").and_then(|f| f.get("mp4-hls"));
    let master_url = mp4_hls
        .and_then(|m| m.get("manifest"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
        .map(str::to_string);

    let viewer_count = json.get("viewCount").and_then(Value::as_u64);

    let mut best: Option<(String, u32, u64)> = None;
    if let Some(encodings) = mp4_hls.and_then(|m| m.get("encodings")).and_then(Value::as_array) {
        for enc in encodings {
            let Some(loc) = enc
                .get("location")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            else {
                continue;
            };
            let height = enc
                .get("videoHeight")
                .and_then(Value::as_u64)
                .map(|v| v.min(u32::MAX as u64) as u32)
                .unwrap_or(0);
            let video_kbps = enc.get("videoKbps").and_then(Value::as_u64).unwrap_or(0);
            let audio_kbps = enc.get("audioKbps").and_then(Value::as_u64).unwrap_or(0);
            let kbps = video_kbps.saturating_add(audio_kbps);

            let take = match &best {
                None => true,
                Some((_, best_h, best_bw)) => {
                    is_better_variant(height, kbps, *best_h, *best_bw, max_height)
                }
            };
            if take {
                best = Some((loc.to_string(), height, kbps));
            }
        }
    }

    let (media_url, height) = match best {
        Some((url, h, _)) => (Some(url), if h > 0 { Some(h) } else { None }),
        None => (None, None),
    };

    if media_url.is_none() && master_url.is_none() {
        return None;
    }

    Some(NaiadManifestChoice {
        media_url,
        master_url,
        height,
        viewer_count,
    })
}

fn split_hls_attrs(input: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i] == b',' || bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len() && bytes[i] != b'=' && bytes[i] != b',' {
            i += 1;
        }
        let key = input[key_start..i].trim();
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1; // skip '='
        let val = if i < bytes.len() && bytes[i] == b'"' {
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            let v = &input[val_start..i];
            if i < bytes.len() {
                i += 1; // skip closing '"'
            }
            v
        } else {
            let val_start = i;
            while i < bytes.len() && bytes[i] != b',' {
                i += 1;
            }
            input[val_start..i].trim()
        };
        if !key.is_empty() {
            out.push((key, val));
        }
    }
    out
}

pub(crate) fn parse_hls_master_with_audio(
    master_url: &str,
    body: &str,
    max_height: u32,
) -> Option<ParsedHlsMaster> {
    let base = reqwest::Url::parse(master_url).ok()?;
    let resolve_uri = |raw: &str| -> String {
        base.join(raw.trim())
            .ok()
            .map(|u| u.to_string())
            .unwrap_or_else(|| raw.trim().to_string())
    };

    let mut audio_groups: HashMap<String, Vec<AudioTrackCandidate>> = HashMap::new();
    let mut pending_stream: Option<(u32, u64, Option<String>)> = None;
    let mut best_video: Option<(String, u32, u64, Option<String>)> = None;

    for raw_line in body.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA:") {
            let mut is_audio = false;
            let mut group_id: Option<String> = None;
            let mut uri: Option<String> = None;
            let mut is_default = false;
            let mut is_autoselect = false;
            for (k, v) in split_hls_attrs(rest) {
                match k {
                    "TYPE" => is_audio = v.eq_ignore_ascii_case("AUDIO"),
                    "GROUP-ID" => group_id = Some(v.to_string()),
                    "URI" => {
                        if !v.trim().is_empty() {
                            uri = Some(resolve_uri(v));
                        }
                    }
                    "DEFAULT" => is_default = v.eq_ignore_ascii_case("YES"),
                    "AUTOSELECT" => is_autoselect = v.eq_ignore_ascii_case("YES"),
                    _ => {}
                }
            }
            if is_audio {
                if let (Some(gid), Some(resolved_uri)) = (group_id, uri) {
                    audio_groups.entry(gid).or_default().push(AudioTrackCandidate {
                        uri: resolved_uri,
                        is_default,
                        is_autoselect,
                    });
                }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let mut height: u32 = 0;
            let mut bw: u64 = 0;
            let mut audio_group: Option<String> = None;
            for (k, v) in split_hls_attrs(rest) {
                match k {
                    "RESOLUTION" => {
                        height = v
                            .split('x')
                            .nth(1)
                            .and_then(|h| h.trim().parse::<u32>().ok())
                            .unwrap_or(0);
                    }
                    "BANDWIDTH" => {
                        bw = v.trim().parse::<u64>().unwrap_or(0);
                    }
                    "AUDIO" if !v.trim().is_empty() => {
                        audio_group = Some(v.trim().to_string());
                    }
                    _ => {}
                }
            }
            pending_stream = Some((height, bw, audio_group));
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some((height, bw, audio_group)) = pending_stream.take() {
            let video_url = resolve_uri(line);
            let take = match &best_video {
                None => true,
                Some((_, best_h, best_bw, _)) => {
                    is_better_variant(height, bw, *best_h, *best_bw, max_height)
                }
            };
            if take {
                best_video = Some((video_url, height, bw, audio_group));
            }
        }
    }

    let (video_url, height, _, audio_group) = best_video?;
    let audio_url = audio_group.and_then(|gid| {
        let candidates = audio_groups.get(&gid)?;
        candidates
            .iter()
            .find(|c| c.is_default)
            .or_else(|| candidates.iter().find(|c| c.is_autoselect))
            .or_else(|| candidates.first())
            .map(|c| c.uri.clone())
    });

    Some(ParsedHlsMaster {
        video_url,
        audio_url,
        height: if height > 0 { Some(height) } else { None },
    })
}

fn map_private_show_label(raw_type: &str) -> String {
    let trimmed = raw_type.trim();
    if trimmed.is_empty() {
        "Đang Private/Exclusive show".to_string()
    } else {
        format!("Đang {} show", trimmed)
    }
}

// --- Network calls ---

enum BlFetchResult {
    Live(Value),
    Private(String),
    Offline,
    Error(String),
}

async fn fetch_blacklabel_manifest(slug: &str, client: &reqwest::Client) -> BlFetchResult {
    let url = format!("{}/s:{}.json?", NAIAD_MANIFEST_BASE, slug);
    let resp = match client
        .get(&url)
        .header("Accept", "application/json, text/plain, */*")
        .header("Origin", SINPARTY_ORIGIN)
        .header("Referer", SINPARTY_REFERER)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return BlFetchResult::Error(format!("Không kết nối được manifest SinParty: {}", e));
        }
    };

    match resp.status().as_u16() {
        200 => match resp.json::<Value>().await {
            Ok(json) => BlFetchResult::Live(json),
            Err(e) => BlFetchResult::Error(format!("Lỗi đọc JSON manifest SinParty: {}", e)),
        },
        401..=403 => BlFetchResult::Private("Đang Private/Exclusive show".to_string()),
        404 | 410 => BlFetchResult::Offline,
        code => BlFetchResult::Error(format!("Manifest SinParty trả về HTTP {}", code)),
    }
}

async fn fetch_blacklabel_status(slug: &str, client: &reqwest::Client) -> FastRoomStatus {
    match fetch_blacklabel_manifest(slug, client).await {
        BlFetchResult::Live(json) => {
            if parse_naiad_manifest_json(&json, 0).is_some() {
                cache_bl_manifest(slug, &json);
                FastRoomStatus::Public
            } else {
                FastRoomStatus::Offline
            }
        }
        BlFetchResult::Private(reason) => FastRoomStatus::Private(reason),
        BlFetchResult::Offline => FastRoomStatus::Offline,
        BlFetchResult::Error(_) => FastRoomStatus::Unknown,
    }
}

enum SinCamModelLookup {
    NotFound,
    Offline,
    Private(String),
    UserHash(String),
    Error(String),
}

async fn resolve_sincam_user_hash(
    slug: &str,
    client: &reqwest::Client,
    allow_cached_model_status: bool,
) -> SinCamModelLookup {
    if !allow_cached_model_status {
        if let Some(cached) = get_fresh_sincam_hash(slug) {
            return match cached {
                Some(h) => SinCamModelLookup::UserHash(h),
                None => SinCamModelLookup::NotFound,
            };
        }
    }

    let url = format!("{}/v2/web/models/{}", SINPARTY_API_BASE, slug);
    let resp = match client
        .get(&url)
        .header("Accept", "application/json")
        .header("Origin", SINPARTY_ORIGIN)
        .header("Referer", SINPARTY_REFERER)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return SinCamModelLookup::Error(format!("Không kết nối được API SinParty: {}", e));
        }
    };

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        cache_sincam_hash(slug, None);
        return SinCamModelLookup::NotFound;
    }
    if !resp.status().is_success() {
        return SinCamModelLookup::Error(format!(
            "API model SinParty trả về HTTP {}",
            resp.status().as_u16()
        ));
    }

    let json = match resp.json::<Value>().await {
        Ok(j) => j,
        Err(e) => {
            return SinCamModelLookup::Error(format!("Lỗi đọc JSON model SinParty: {}", e));
        }
    };

    let model = json.get("data").and_then(|d| d.get("model"));
    let user_hash = model
        .and_then(|m| m.get("user"))
        .and_then(|u| u.get("user_hash"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let Some(user_hash) = user_hash else {
        cache_sincam_hash(slug, None);
        return SinCamModelLookup::NotFound;
    };
    cache_sincam_hash(slug, Some(user_hash.clone()));

    if let Some(live_stream) = model.and_then(|m| m.get("live_stream")) {
        if live_stream.is_null() {
            return SinCamModelLookup::Offline;
        }
        let is_active = live_stream.get("is_active").and_then(Value::as_bool);
        if is_active == Some(false) {
            return SinCamModelLookup::Offline;
        }
        if is_active == Some(true) {
            if let Some(room_type) = live_stream.get("type").and_then(Value::as_str) {
                let rt = room_type.trim();
                if !rt.is_empty() && !rt.eq_ignore_ascii_case("public") {
                    return SinCamModelLookup::Private(map_private_show_label(rt));
                }
            }
        }
    }

    SinCamModelLookup::UserHash(user_hash)
}

enum SinCamRtcFetch {
    Live(SinCamLiveInfo),
    Private(String),
    Offline,
    Error(String),
}

async fn fetch_sincam_webrtc_info(user_hash: &str, client: &reqwest::Client) -> SinCamRtcFetch {
    let url = format!("{}/v2/web/live-cams/web-rtc/{}", SINPARTY_API_BASE, user_hash);
    let resp = match client
        .get(&url)
        .header("Accept", "application/json")
        .header("Origin", SINPARTY_ORIGIN)
        .header("Referer", SINPARTY_REFERER)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return SinCamRtcFetch::Error(format!(
                "Không kết nối được API livestream SinParty: {}",
                e
            ));
        }
    };

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return SinCamRtcFetch::Offline;
    }
    if !resp.status().is_success() {
        return SinCamRtcFetch::Error(format!(
            "API livestream SinParty trả về HTTP {}",
            resp.status().as_u16()
        ));
    }

    let json = match resp.json::<Value>().await {
        Ok(j) => j,
        Err(e) => {
            return SinCamRtcFetch::Error(format!("Lỗi đọc JSON livestream SinParty: {}", e));
        }
    };

    let Some(data) = json.get("data") else {
        return SinCamRtcFetch::Offline;
    };

    if data.get("isLive").and_then(Value::as_bool) == Some(false) {
        return SinCamRtcFetch::Offline;
    }
    if let Some(room_type) = data.get("type").and_then(Value::as_str) {
        let rt = room_type.trim();
        if !rt.is_empty() && !rt.eq_ignore_ascii_case("public") {
            return SinCamRtcFetch::Private(map_private_show_label(rt));
        }
    }

    let playback_url = data
        .get("playback_url")
        .or_else(|| data.get("PlaybackUrl"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
        .map(str::to_string);

    let Some(playback_url) = playback_url else {
        return SinCamRtcFetch::Offline;
    };

    let stream_title = data
        .get("details")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let viewer_count = data.get("viewers").and_then(Value::as_u64);

    SinCamRtcFetch::Live(SinCamLiveInfo {
        playback_url,
        stream_title,
        viewer_count,
    })
}

async fn fetch_sincam_status(slug: &str, client: &reqwest::Client) -> FastRoomStatus {
    let user_hash = match resolve_sincam_user_hash(slug, client, true).await {
        SinCamModelLookup::NotFound => return fetch_blacklabel_status(slug, client).await,
        SinCamModelLookup::Offline => return FastRoomStatus::Offline,
        SinCamModelLookup::Private(reason) => return FastRoomStatus::Private(reason),
        SinCamModelLookup::UserHash(h) => h,
        SinCamModelLookup::Error(_) => return FastRoomStatus::Unknown,
    };

    match fetch_sincam_webrtc_info(&user_hash, client).await {
        SinCamRtcFetch::Live(info) => {
            cache_sincam_live(slug, &info);
            FastRoomStatus::Public
        }
        SinCamRtcFetch::Private(reason) => FastRoomStatus::Private(reason),
        SinCamRtcFetch::Offline => FastRoomStatus::Offline,
        SinCamRtcFetch::Error(_) => FastRoomStatus::Unknown,
    }
}

async fn verify_hls_playlist(
    client: &reqwest::Client,
    url: &str,
) -> Result<(String, String), (Option<u16>, String)> {
    let resp = client
        .get(url)
        .header("Origin", SINPARTY_ORIGIN)
        .header("Referer", SINPARTY_REFERER)
        .send()
        .await
        .map_err(|e| (None, format!("Lỗi tải playlist HLS SinParty: {}", e)))?;

    let status = resp.status();
    if !status.is_success() {
        return Err((
            Some(status.as_u16()),
            format!("Playlist HLS SinParty trả về HTTP {}", status.as_u16()),
        ));
    }

    // Capture final URL after redirects before consuming the response body.
    let final_url = resp.url().to_string();
    let body = resp
        .text()
        .await
        .map_err(|e| (None, format!("Lỗi đọc nội dung playlist HLS SinParty: {}", e)))?;

    if !body.contains("#EXTM3U") {
        return Err((
            None,
            "Nội dung trả về không phải playlist HLS (#EXTM3U).".to_string(),
        ));
    }

    Ok((final_url, body))
}

async fn probe_blacklabel(
    slug: &str,
    max_height: u32,
    client: &reqwest::Client,
) -> ProbeResult {
    let mut used_cache = false;
    for attempt in 0..2 {
        let json = if attempt == 0 {
            if let Some(cached) = take_fresh_bl_manifest(slug) {
                used_cache = true;
                cached
            } else {
                match fetch_blacklabel_manifest(slug, client).await {
                    BlFetchResult::Live(j) => j,
                    BlFetchResult::Private(r) => return ProbeResult::AwayOrPrivate(r),
                    BlFetchResult::Offline => return ProbeResult::Offline,
                    BlFetchResult::Error(e) => return ProbeResult::Error(e),
                }
            }
        } else {
            clear_bl_manifest(slug);
            match fetch_blacklabel_manifest(slug, client).await {
                BlFetchResult::Live(j) => j,
                BlFetchResult::Private(r) => return ProbeResult::AwayOrPrivate(r),
                BlFetchResult::Offline => return ProbeResult::Offline,
                BlFetchResult::Error(e) => return ProbeResult::Error(e),
            }
        };

        let Some(choice) = parse_naiad_manifest_json(&json, max_height) else {
            if used_cache && attempt == 0 {
                used_cache = false;
                continue;
            }
            return ProbeResult::Offline;
        };

        if let Some(media_url) = choice.media_url {
            match verify_hls_playlist(client, &media_url).await {
                Ok((final_url, body)) => {
                    let (stream_url, height) = if body.contains("#EXT-X-STREAM-INF:") {
                        parse_hls_master_with_audio(&final_url, &body, max_height)
                            .map(|m| (m.video_url, m.height.or(choice.height)))
                            .unwrap_or((final_url, choice.height))
                    } else {
                        (final_url, choice.height)
                    };
                    return ProbeResult::Live(ResolvedStream {
                        stream_url,
                        http_headers: make_sinparty_headers(),
                        audio_url: None,
                        audio_headers: HashMap::new(),
                        resolution_label: height.map(|h| format!("{}p", h)),
                        height,
                        skip_browser_cookies: false,
                        is_hls: true,
                        is_dash_segments: false,
                        resolved_by_streamlink: false,
                        resolved_cookie_path: None,
                        resolved_cookie_browser: None,
                        stream_title: None,
                        viewer_count: choice.viewer_count,
                        category: None,
                    });
                }
                Err((Some(401..=403), _)) if !used_cache || attempt == 1 => {
                    return ProbeResult::AwayOrPrivate("Đang Private/Exclusive show".to_string());
                }
                Err(_) if used_cache && attempt == 0 => {
                    used_cache = false;
                    continue;
                }
                Err((_, err_msg)) => {
                    // Fall through to master_url if available before failing.
                    if choice.master_url.is_none() {
                        return ProbeResult::Error(err_msg);
                    }
                }
            }
        }

        if let Some(master_url) = choice.master_url {
            match verify_hls_playlist(client, &master_url).await {
                Ok((final_url, body)) => {
                    let (stream_url, audio_url, height) =
                        match parse_hls_master_with_audio(&final_url, &body, max_height) {
                            Some(m) => (m.video_url, m.audio_url, m.height.or(choice.height)),
                            None => (final_url, None, choice.height),
                        };
                    let headers = make_sinparty_headers();
                    let audio_headers = if audio_url.is_some() {
                        headers.clone()
                    } else {
                        HashMap::new()
                    };
                    return ProbeResult::Live(ResolvedStream {
                        stream_url,
                        http_headers: headers,
                        audio_url,
                        audio_headers,
                        resolution_label: height.map(|h| format!("{}p", h)),
                        height,
                        skip_browser_cookies: false,
                        is_hls: true,
                        is_dash_segments: false,
                        resolved_by_streamlink: false,
                        resolved_cookie_path: None,
                        resolved_cookie_browser: None,
                        stream_title: None,
                        viewer_count: choice.viewer_count,
                        category: None,
                    });
                }
                Err(_) if used_cache && attempt == 0 => {
                    used_cache = false;
                    continue;
                }
                Err((Some(401..=403), _)) => {
                    return ProbeResult::AwayOrPrivate("Đang Private/Exclusive show".to_string());
                }
                Err((_, err_msg)) => return ProbeResult::Error(err_msg),
            }
        }

        break;
    }

    ProbeResult::Offline
}

async fn probe_sincam(
    slug: &str,
    max_height: u32,
    client: &reqwest::Client,
) -> ProbeResult {
    let info = if let Some(cached) = take_fresh_sincam_live(slug) {
        cached
    } else {
        let user_hash = match resolve_sincam_user_hash(slug, client, false).await {
            SinCamModelLookup::NotFound => return probe_blacklabel(slug, max_height, client).await,
            SinCamModelLookup::Offline => return ProbeResult::Offline,
            SinCamModelLookup::Private(r) => return ProbeResult::AwayOrPrivate(r),
            SinCamModelLookup::UserHash(h) => h,
            SinCamModelLookup::Error(e) => return ProbeResult::Error(e),
        };
        match fetch_sincam_webrtc_info(&user_hash, client).await {
            SinCamRtcFetch::Live(info) => info,
            SinCamRtcFetch::Private(r) => return ProbeResult::AwayOrPrivate(r),
            SinCamRtcFetch::Offline => return ProbeResult::Offline,
            SinCamRtcFetch::Error(e) => return ProbeResult::Error(e),
        }
    };

    let (final_url, body) = match verify_hls_playlist(client, &info.playback_url).await {
        Ok(res) => res,
        Err((Some(404 | 410), _)) => return ProbeResult::Offline,
        Err((Some(401..=403), _)) => {
            return ProbeResult::AwayOrPrivate("Đang Private/Exclusive show".to_string());
        }
        Err((_, e)) => return ProbeResult::Error(e),
    };

    let (stream_url, audio_url, height) =
        match parse_hls_master_with_audio(&final_url, &body, max_height) {
            Some(m) => (m.video_url, m.audio_url, m.height),
            None => (final_url, None, None),
        };

    let headers = make_sinparty_headers();
    let audio_headers = if audio_url.is_some() {
        headers.clone()
    } else {
        HashMap::new()
    };

    ProbeResult::Live(ResolvedStream {
        stream_url,
        http_headers: headers,
        audio_url,
        audio_headers,
        resolution_label: height.map(|h| format!("{}p", h)),
        height,
        skip_browser_cookies: false,
        is_hls: true,
        is_dash_segments: false,
        resolved_by_streamlink: false,
        resolved_cookie_path: None,
        resolved_cookie_browser: None,
        stream_title: info.stream_title,
        viewer_count: info.viewer_count,
        category: None,
    })
}

pub async fn check_sinparty_room_status_fast(
    channel: &Channel,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> FastRoomStatus {
    let Some(target) = extract_sinparty_target(channel) else {
        return FastRoomStatus::Unknown;
    };
    let Ok(client) = build_sinparty_http_client(effective_proxy, force_ipv4, 8) else {
        return FastRoomStatus::Unknown;
    };

    match target.kind {
        SinPartyRoomKind::BlackLabel => fetch_blacklabel_status(&target.slug, &client).await,
        SinPartyRoomKind::SinCam => fetch_sincam_status(&target.slug, &client).await,
    }
}

pub async fn probe_sinparty_native(
    channel: &Channel,
    max_height: u32,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> ProbeResult {
    let Some(target) = extract_sinparty_target(channel) else {
        return ProbeResult::Error(
            "URL SinParty không hợp lệ hoặc thiếu tên streamer.".to_string(),
        );
    };
    let client = match build_sinparty_http_client(effective_proxy, force_ipv4, 8) {
        Ok(c) => c,
        Err(e) => return ProbeResult::Error(e),
    };

    match target.kind {
        SinPartyRoomKind::BlackLabel => probe_blacklabel(&target.slug, max_height, &client).await,
        SinPartyRoomKind::SinCam => probe_sincam(&target.slug, max_height, &client).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ChannelStatus;

    fn make_channel(url: &str, slug: &str) -> Channel {
        Channel {
            id: "sp-test".to_string(),
            url: url.to_string(),
            platform: Platform::SinParty,
            streamer_slug: slug.to_string(),
            display_name: "Test".to_string(),
            enabled: true,
            resolution_override: None,
            engine_override: None,
            record_mode_override: None,
            status: ChannelStatus::Monitoring,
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
            created_at: String::new(),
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
        }
    }

    #[test]
    fn extracts_sinparty_blacklabel_and_sincam_targets() {
        let ch_bl = make_channel("https://sinparty.com/live/taniakatts", "taniakatts");
        assert_eq!(
            extract_sinparty_target(&ch_bl),
            Some(SinPartyRoomTarget {
                slug: "taniakatts".to_string(),
                kind: SinPartyRoomKind::BlackLabel,
            })
        );

        let ch_bl_en = make_channel("https://sinparty.com/en/live/TaniaKatts/", "other");
        assert_eq!(
            extract_sinparty_target(&ch_bl_en),
            Some(SinPartyRoomTarget {
                slug: "taniakatts".to_string(),
                kind: SinPartyRoomKind::BlackLabel,
            })
        );

        let ch_sc = make_channel("https://sinparty.com/ganseloimix", "ganseloimix");
        assert_eq!(
            extract_sinparty_target(&ch_sc),
            Some(SinPartyRoomTarget {
                slug: "ganseloimix".to_string(),
                kind: SinPartyRoomKind::SinCam,
            })
        );
    }

    #[test]
    fn parses_naiad_manifest_encodings_and_fallbacks() {
        let json: Value = serde_json::json!({
            "viewCount": 19,
            "formats": {
                "mp4-hls": {
                    "manifest": "https://manifest-server.naiadsystems.com/live/abc.m3u8?btk=1",
                    "encodings": [
                        {
                            "videoWidth": 1280,
                            "videoHeight": 720,
                            "videoKbps": 2300,
                            "audioKbps": 128,
                            "location": "https://ew4-8.nginxborder-server.naiadsystems.com/p/8323/hls/720.m3u8"
                        },
                        {
                            "videoWidth": 768,
                            "videoHeight": 432,
                            "videoKbps": 700,
                            "audioKbps": 128,
                            "location": "https://ew4-8.nginxborder-server.naiadsystems.com/p/8323/hls/432.m3u8"
                        },
                        {
                            "videoWidth": 256,
                            "videoHeight": 144,
                            "videoKbps": 140,
                            "audioKbps": 38,
                            "location": "https://ew4-8.nginxborder-server.naiadsystems.com/p/8323/hls/144.m3u8"
                        }
                    ]
                }
            }
        });

        let best = parse_naiad_manifest_json(&json, 0).unwrap();
        assert_eq!(best.height, Some(720));
        assert_eq!(best.viewer_count, Some(19));
        assert!(best.media_url.unwrap().ends_with("/720.m3u8"));

        let c720 = parse_naiad_manifest_json(&json, 720).unwrap();
        assert_eq!(c720.height, Some(720));

        let c480 = parse_naiad_manifest_json(&json, 480).unwrap();
        assert_eq!(c480.height, Some(432));
        assert!(c480.media_url.unwrap().ends_with("/432.m3u8"));

        let c144 = parse_naiad_manifest_json(&json, 144).unwrap();
        assert_eq!(c144.height, Some(144));
        assert!(c144.media_url.unwrap().ends_with("/144.m3u8"));

        let fallback_only: Value = serde_json::json!({
            "viewCount": 3,
            "formats": {
                "mp4-hls": {
                    "manifest": "https://manifest-server.naiadsystems.com/live/only-master.m3u8",
                    "encodings": []
                }
            }
        });
        let fb = parse_naiad_manifest_json(&fallback_only, 720).unwrap();
        assert_eq!(fb.media_url, None);
        assert_eq!(
            fb.master_url.as_deref(),
            Some("https://manifest-server.naiadsystems.com/live/only-master.m3u8")
        );
        assert_eq!(fb.viewer_count, Some(3));
    }

    #[test]
    fn parses_sincam_hls_master_with_separate_audio() {
        let master_url = "https://media-eu-2-delivery.streamparty.online/hls/str_abc/tok/master.m3u8";
        let master_body = r#"#EXTM3U
#EXT-X-VERSION:9
#EXT-X-INDEPENDENT-SEGMENTS
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="audio",NAME="audio",DEFAULT=YES,AUTOSELECT=YES,URI="720p30/audio2_stream.m3u8"

#EXT-X-STREAM-INF:BANDWIDTH=1458430,RESOLUTION=640x360,FRAME-RATE=30,CODECS="avc1.42c01e,mp4a.40.2",AUDIO="audio"
360p30/video1_stream.m3u8

#EXT-X-STREAM-INF:BANDWIDTH=2612836,RESOLUTION=960x540,FRAME-RATE=30,CODECS="avc1.42c01f,mp4a.40.2",AUDIO="audio"
540p30/video1_stream.m3u8

#EXT-X-STREAM-INF:BANDWIDTH=4435099,RESOLUTION=1280x720,FRAME-RATE=30,CODECS="avc1.42c01f,mp4a.40.2",AUDIO="audio"
720p30/video1_stream.m3u8
"#;

        let expected_audio = "https://media-eu-2-delivery.streamparty.online/hls/str_abc/tok/720p30/audio2_stream.m3u8";

        let p1080 = parse_hls_master_with_audio(master_url, master_body, 1080).unwrap();
        assert_eq!(p1080.height, Some(720));
        assert_eq!(
            p1080.video_url,
            "https://media-eu-2-delivery.streamparty.online/hls/str_abc/tok/720p30/video1_stream.m3u8"
        );
        assert_eq!(p1080.audio_url.as_deref(), Some(expected_audio));

        let p540 = parse_hls_master_with_audio(master_url, master_body, 540).unwrap();
        assert_eq!(p540.height, Some(540));
        assert!(p540.video_url.ends_with("/540p30/video1_stream.m3u8"));
        assert_eq!(p540.audio_url.as_deref(), Some(expected_audio));

        let p360 = parse_hls_master_with_audio(master_url, master_body, 360).unwrap();
        assert_eq!(p360.height, Some(360));
        assert!(p360.video_url.ends_with("/360p30/video1_stream.m3u8"));
        assert_eq!(p360.audio_url.as_deref(), Some(expected_audio));

        let media_playlist = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:2\n#EXTINF:2.0,\nseg0.ts\n";
        assert!(parse_hls_master_with_audio(master_url, media_playlist, 1080).is_none());
    }
}
