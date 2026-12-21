use crate::db::Database;
use crate::models::AppSettings;
use crate::security::{is_public_http_url, is_safe_relay_rel_path, RwLockExt};
use crate::tools::{apply_no_window_tokio, resolve_ffmpeg_path};
use axum::body::Body;
use axum::extract::{Path as AxumPath, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use futures_util::TryStreamExt;
use regex::Regex;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use tokio::sync::{Mutex, Semaphore};
use tower::ServiceExt;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::ServeFile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RelayTlsProfile {
    NativeHttp1,
    NativeTls12Http1,
    RustlsHttp1,
    NativeTls12,
    NativeDefault,
    RustlsTls12,
    RustlsDefault,
}

impl RelayTlsProfile {
    fn fallback_order(current: Self) -> Vec<Self> {
        let all = [
            Self::NativeHttp1,
            Self::NativeTls12Http1,
            Self::RustlsHttp1,
            Self::NativeTls12,
            Self::NativeDefault,
            Self::RustlsTls12,
            Self::RustlsDefault,
        ];
        all.into_iter().filter(|p| *p != current).collect()
    }
}

#[derive(Debug, Clone)]
pub struct HlsRelayEntry {
    pub origin: String,
    pub base_dir: String,
    pub playlist_url: String,
    pub headers: HashMap<String, String>,
    pub proxy_url: Option<String>,
    pub force_ipv4: bool,
    pub tls_profile: RelayTlsProfile,
    pub client: Option<reqwest::Client>,
    pub consecutive_playlist_denied: Arc<std::sync::atomic::AtomicU32>,
    pub has_succeeded_once: Arc<std::sync::atomic::AtomicBool>,
}

fn safe_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Too many redirects");
        }
        if let Err(err) = is_public_http_url(attempt.url().as_str()) {
            return attempt.error(err);
        }
        attempt.follow()
    })
}

pub fn build_relay_client_with_profile(
    profile: RelayTlsProfile,
    proxy_url: Option<&str>,
    force_ipv4: bool,
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .redirect(safe_redirect_policy())
        .connect_timeout(std::time::Duration::from_secs(12))
        .read_timeout(std::time::Duration::from_secs(20))
        .pool_idle_timeout(std::time::Duration::from_secs(60));

    builder = match profile {
        RelayTlsProfile::NativeHttp1 => builder.use_native_tls().http1_only(),
        RelayTlsProfile::NativeTls12Http1 => builder
            .use_native_tls()
            .max_tls_version(reqwest::tls::Version::TLS_1_2)
            .http1_only(),
        RelayTlsProfile::RustlsHttp1 => builder.use_rustls_tls().http1_only(),
        RelayTlsProfile::NativeTls12 => builder
            .use_native_tls()
            .max_tls_version(reqwest::tls::Version::TLS_1_2),
        RelayTlsProfile::NativeDefault => builder.use_native_tls(),
        RelayTlsProfile::RustlsTls12 => builder
            .use_rustls_tls()
            .max_tls_version(reqwest::tls::Version::TLS_1_2),
        RelayTlsProfile::RustlsDefault => builder.use_rustls_tls(),
    };

    let trimmed_proxy = proxy_url.map(str::trim).filter(|s| !s.is_empty());
    let is_ipv6_proxy = trimmed_proxy
        .and_then(|p| reqwest::Url::parse(p).ok())
        .and_then(|u| u.host_str().map(|h| h.starts_with('[') || h.contains(':')))
        .unwrap_or(false);
    if force_ipv4 && !is_ipv6_proxy {
        builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    }

    if let Some(proxy_str) = trimmed_proxy {
        let p = reqwest::Proxy::all(proxy_str)
            .map_err(|e| format!("Proxy không hợp lệ '{}': {}", proxy_str, e))?;
        builder = builder.proxy(p);
    }

    builder.build().map_err(|e| e.to_string())
}

pub fn get_or_build_relay_client(
    profile: RelayTlsProfile,
    proxy_url: Option<&str>,
    force_ipv4: bool,
) -> Result<reqwest::Client, String> {
    type RelayClientPool =
        std::sync::Mutex<HashMap<(RelayTlsProfile, Option<String>, bool), reqwest::Client>>;
    static RELAY_CLIENTS: std::sync::OnceLock<RelayClientPool> = std::sync::OnceLock::new();

    let trimmed_proxy = proxy_url.map(str::trim).filter(|s| !s.is_empty());
    let key = (profile, trimmed_proxy.map(str::to_string), force_ipv4);
    let pool = RELAY_CLIENTS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));

    if let Ok(guard) = pool.lock() {
        if let Some(existing) = guard.get(&key) {
            return Ok(existing.clone());
        }
    }

    let client = build_relay_client_with_profile(profile, trimmed_proxy, force_ipv4)?;
    if let Ok(mut guard) = pool.lock() {
        if guard.len() >= 32 {
            guard.clear();
        }
        guard.insert(key, client.clone());
    }
    Ok(client)
}

impl HlsRelayEntry {
    pub fn from_url(
        playlist_url: &str,
        headers: HashMap<String, String>,
        proxy_url: Option<String>,
        force_ipv4: bool,
        prefer_http1: bool,
    ) -> Option<Self> {
        let tls_profile = if prefer_http1 {
            RelayTlsProfile::NativeHttp1
        } else {
            RelayTlsProfile::NativeDefault
        };
        let client = get_or_build_relay_client(tls_profile, proxy_url.as_deref(), force_ipv4)
            .map_err(|e| {
                crate::logger::warn(&format!("HLS relay client build warning: {}", e));
                e
            })
            .ok();
        Self::from_url_with_client(
            playlist_url,
            headers,
            proxy_url,
            force_ipv4,
            tls_profile,
            client,
        )
    }

    pub fn from_url_with_client(
        playlist_url: &str,
        headers: HashMap<String, String>,
        proxy_url: Option<String>,
        force_ipv4: bool,
        tls_profile: RelayTlsProfile,
        client: Option<reqwest::Client>,
    ) -> Option<Self> {
        let parsed = is_public_http_url(playlist_url).ok()?;
        let scheme = parsed.scheme();
        let host = parsed.host_str()?;
        let origin = match parsed.port() {
            Some(p) => format!("{}://{}:{}", scheme, host, p),
            None => format!("{}://{}", scheme, host),
        };
        let path = parsed.path();
        let dir_path = match path.rfind('/') {
            Some(idx) => &path[..=idx],
            None => "/",
        };
        let base_dir = format!("{}{}", origin, dir_path);

        Some(Self {
            origin,
            base_dir,
            playlist_url: playlist_url.to_string(),
            headers,
            proxy_url,
            force_ipv4,
            tls_profile,
            client,
            consecutive_playlist_denied: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            has_succeeded_once: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        })
    }
}

pub fn build_default_relay_client() -> reqwest::Client {
    reqwest::Client::builder()
        .use_native_tls()
        .redirect(safe_redirect_policy())
        .connect_timeout(std::time::Duration::from_secs(12))
        .read_timeout(std::time::Duration::from_secs(20))
        .pool_idle_timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

pub type ThumbLockMap = Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>;
pub type LiveM3u8Cache = Arc<Mutex<HashMap<String, (std::time::Instant, Vec<u8>)>>>;

#[derive(Clone)]
pub struct PreviewServerState {
    pub settings: Arc<RwLock<AppSettings>>,
    pub db: Arc<Database>,
    pub editor_media: Arc<RwLock<HashMap<String, PathBuf>>>,
    pub app_data_dir: PathBuf,
    pub thumb_semaphore: Arc<Semaphore>,
    pub thumb_locks: ThumbLockMap,
    pub hls_relays: Arc<RwLock<HashMap<String, HlsRelayEntry>>>,
    pub relay_client: reqwest::Client,
    pub live_m3u8_cache: LiveM3u8Cache,
}

fn is_valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn is_valid_hls_filename(name: &str) -> bool {
    if name == "index.m3u8" {
        return true;
    }
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^seg_\d{1,8}\.ts$").expect("valid regex"))
        .is_match(name)
}

async fn serve_live_snapshot(
    State(state): State<PreviewServerState>,
    AxumPath(session_id): AxumPath<String>,
) -> Response {
    if !is_valid_session_id(&session_id) {
        return (StatusCode::BAD_REQUEST, "Invalid session id").into_response();
    }

    let save_dir = {
        let s = state.settings.read_unpoisoned();
        s.save_dir.clone()
    };

    let file_path = PathBuf::from(save_dir)
        .join(".tmp_sessions")
        .join(&session_id)
        .join("live_snapshot.jpg");

    let bytes = match tokio::fs::read(&file_path).await {
        Ok(b) => b,
        Err(_) => return (StatusCode::NOT_FOUND, "Snapshot not found").into_response(),
    };

    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("image/jpeg"),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache, must-revalidate"),
    );
    resp
}

async fn read_live_hls_file_with_retry(path: &Path) -> Result<Vec<u8>, std::io::Error> {
    const DELAYS_MS: [u64; 3] = [35, 70, 120];
    let mut attempt = 0usize;
    loop {
        match tokio::fs::read(path).await {
            Ok(bytes) => return Ok(bytes),
            Err(err) => {
                let retryable = matches!(
                    err.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                ) || matches!(err.raw_os_error(), Some(5) | Some(32) | Some(33));
                if !retryable || attempt >= DELAYS_MS.len() {
                    return Err(err);
                }
                tokio::time::sleep(std::time::Duration::from_millis(DELAYS_MS[attempt])).await;
                attempt += 1;
            }
        }
    }
}

async fn serve_live_hls(
    State(state): State<PreviewServerState>,
    AxumPath((session_id, filename)): AxumPath<(String, String)>,
) -> Response {
    if !is_valid_session_id(&session_id) || !is_valid_hls_filename(&filename) {
        return (StatusCode::BAD_REQUEST, "Invalid segment path").into_response();
    }

    let save_dir = {
        let s = state.settings.read_unpoisoned();
        s.save_dir.clone()
    };

    let file_path = PathBuf::from(save_dir)
        .join(".tmp_sessions")
        .join(&session_id)
        .join(&filename);

    let bytes = if filename == "index.m3u8" {
        let now = std::time::Instant::now();
        let fresh_cached = {
            let cache = state.live_m3u8_cache.lock().await;
            cache.get(&session_id).and_then(|(ts, cached)| {
                if !cached.is_empty() && now.duration_since(*ts) < std::time::Duration::from_millis(1000) {
                    Some(cached.clone())
                } else {
                    None
                }
            })
        };

        if let Some(cached) = fresh_cached {
            cached
        } else {
            match read_live_hls_file_with_retry(&file_path).await {
                Ok(b) if !b.is_empty() => {
                    let mut cache = state.live_m3u8_cache.lock().await;
                    if cache.len() > 128 {
                        cache.retain(|_, (ts, _)| now.duration_since(*ts) < std::time::Duration::from_secs(60));
                    }
                    cache.insert(session_id.clone(), (now, b.clone()));
                    b
                }
                _ => {
                    let stale_cached = {
                        let cache = state.live_m3u8_cache.lock().await;
                        cache.get(&session_id).and_then(|(ts, cached)| {
                            if !cached.is_empty() && now.duration_since(*ts) < std::time::Duration::from_secs(10) {
                                Some(cached.clone())
                            } else {
                                None
                            }
                        })
                    };
                    match stale_cached {
                        Some(b) => b,
                        None => return (StatusCode::NOT_FOUND, "Not found").into_response(),
                    }
                }
            }
        }
    } else {
        match read_live_hls_file_with_retry(&file_path).await {
            Ok(b) => b,
            Err(_) => return (StatusCode::NOT_FOUND, "Not found").into_response(),
        }
    };

    let (content_type, cache_control) = if filename == "index.m3u8" {
        (
            "application/vnd.apple.mpegurl",
            "no-store, no-cache, must-revalidate",
        )
    } else {
        ("video/mp2t", "public, max-age=3600")
    };

    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    resp
}

fn guess_video_content_type(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    match ext.as_str() {
        "mp4" | "m4v" => Some("video/mp4"),
        "webm" => Some("video/webm"),
        "mov" => Some("video/quicktime"),
        "mkv" => Some("video/x-matroska"),
        "ts" => Some("video/mp2t"),
        "flv" => Some("video/x-flv"),
        "avi" => Some("video/x-msvideo"),
        _ => None,
    }
}

async fn serve_video_file(path: PathBuf, req: Request) -> Response {
    let explicit_ct = guess_video_content_type(&path);
    match ServeFile::new(path).oneshot(req).await {
        Ok(mut res) => {
            if let Some(ct) = explicit_ct {
                res.headers_mut()
                    .insert(header::CONTENT_TYPE, HeaderValue::from_static(ct));
            }
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=3600"),
            );
            res.into_response()
        }
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to serve file").into_response(),
    }
}

async fn serve_recording(
    State(state): State<PreviewServerState>,
    AxumPath(recording_id): AxumPath<String>,
    req: Request,
) -> Response {
    let rec = match state.db.get_recording(&recording_id) {
        Ok(Some(r)) => r,
        _ => return (StatusCode::NOT_FOUND, "Recording not found").into_response(),
    };

    let path = PathBuf::from(&rec.file_path);
    if !path.is_file() {
        return (StatusCode::NOT_FOUND, "Recording file missing on disk").into_response();
    }

    serve_video_file(path, req).await
}

async fn serve_editor_media(
    State(state): State<PreviewServerState>,
    AxumPath(token): AxumPath<String>,
    req: Request,
) -> Response {
    if !is_valid_session_id(&token) {
        return (StatusCode::BAD_REQUEST, "Invalid media token").into_response();
    }

    let path_opt = {
        let map = state.editor_media.read_unpoisoned();
        map.get(&token).cloned()
    };

    let Some(path) = path_opt else {
        return (StatusCode::NOT_FOUND, "Media token not found").into_response();
    };
    if !path.is_file() {
        return (StatusCode::NOT_FOUND, "Media file missing on disk").into_response();
    }

    serve_video_file(path, req).await
}

async fn serve_editor_analysis_asset(
    State(state): State<PreviewServerState>,
    AxumPath((cache_key, file_name)): AxumPath<(String, String)>,
    req: Request,
) -> Response {
    if !crate::editor_analysis::is_valid_analysis_cache_key(&cache_key)
        || !crate::editor_analysis::is_valid_sprite_filename(&file_name)
    {
        return (StatusCode::BAD_REQUEST, "Invalid analysis asset path").into_response();
    }

    let root = crate::editor_analysis::analysis_cache_root(&state.app_data_dir);
    let path = root.join(&cache_key).join(&file_name);
    if !path.is_file() {
        return (StatusCode::NOT_FOUND, "Analysis sprite not found").into_response();
    }

    match (
        std::fs::canonicalize(&root),
        std::fs::canonicalize(&path),
    ) {
        (Ok(canon_root), Ok(canon_path)) if canon_path.starts_with(&canon_root) => {}
        _ => return (StatusCode::FORBIDDEN, "Forbidden analysis path").into_response(),
    }

    match ServeFile::new(path).oneshot(req).await {
        Ok(mut res) => {
            res.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("image/jpeg"),
            );
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=86400"),
            );
            res.into_response()
        }
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to serve sprite").into_response(),
    }
}

fn is_valid_image_filename(name: &str) -> bool {
    if name.is_empty() || name.len() > 80 {
        return false;
    }
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[a-zA-Z0-9-]+\.(png|jpg|jpeg|webp|gif|bmp)$").expect("valid regex")
    })
    .is_match(name)
}

async fn serve_channel_image(
    State(state): State<PreviewServerState>,
    AxumPath((channel_id, image_name)): AxumPath<(String, String)>,
    req: Request,
) -> Response {
    if !is_valid_session_id(&channel_id) || !is_valid_image_filename(&image_name) {
        return (StatusCode::BAD_REQUEST, "Invalid image path").into_response();
    }

    let path = state
        .app_data_dir
        .join("channel_images")
        .join(&channel_id)
        .join(&image_name);
    if !path.is_file() {
        return (StatusCode::NOT_FOUND, "Channel image not found").into_response();
    }

    match ServeFile::new(path).oneshot(req).await {
        Ok(mut res) => {
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=86400"),
            );
            res.into_response()
        }
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to serve image").into_response(),
    }
}

pub fn recording_thumbnail_path(app_data_dir: &Path, recording_id: &str) -> PathBuf {
    app_data_dir
        .join("recording_thumbnails")
        .join(format!("{}.jpg", recording_id))
}

async fn extract_thumbnail_frame(
    ffmpeg_path: &Path,
    video_path: &Path,
    out_path: &Path,
    seek_secs: u64,
) -> bool {
    let tmp_path = out_path.with_extension(format!("{}.tmp.jpg", uuid::Uuid::new_v4()));
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.args(["-hide_banner", "-loglevel", "error", "-y"]);
    if seek_secs > 0 {
        cmd.args(["-ss", &seek_secs.to_string()]);
    }
    cmd.arg("-i").arg(video_path);
    cmd.args([
        "-frames:v",
        "1",
        "-vf",
        "scale='min(480,iw)':-1",
        "-q:v",
        "4",
        "-f",
        "image2",
    ]);
    cmd.arg(&tmp_path).kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let ok = match tokio::time::timeout(std::time::Duration::from_secs(12), cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => tokio::fs::metadata(&tmp_path)
            .await
            .map(|m| m.len() > 0)
            .unwrap_or(false),
        _ => false,
    };

    if ok && tokio::fs::rename(&tmp_path, out_path).await.is_ok() {
        return true;
    }
    let _ = tokio::fs::remove_file(&tmp_path).await;
    false
}

pub async fn ensure_recording_thumbnail(
    app_data_dir: &Path,
    ffmpeg_path: &Path,
    thumb_semaphore: &Arc<Semaphore>,
    thumb_locks: &ThumbLockMap,
    recording_id: &str,
    video_path: &Path,
    duration_secs: u64,
) -> Option<PathBuf> {
    if !is_valid_session_id(recording_id) || !video_path.is_file() {
        return None;
    }

    let thumb_path = recording_thumbnail_path(app_data_dir, recording_id);
    if thumb_path.is_file() {
        return Some(thumb_path);
    }

    let per_id_lock = {
        let mut map = thumb_locks.lock().await;
        Arc::clone(
            map.entry(recording_id.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    };
    let result = {
        let _guard = per_id_lock.lock().await;

        if thumb_path.is_file() {
            Some(thumb_path)
        } else {
            if let Some(parent) = thumb_path.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            if let Ok(_permit) = thumb_semaphore.acquire().await {
                let primary_seek = if duration_secs >= 15 {
                    5
                } else if duration_secs >= 4 {
                    duration_secs / 2
                } else {
                    0
                };

                let extracted =
                    extract_thumbnail_frame(ffmpeg_path, video_path, &thumb_path, primary_seek)
                        .await
                        || (primary_seek > 0
                            && extract_thumbnail_frame(ffmpeg_path, video_path, &thumb_path, 0)
                                .await);
                extracted.then_some(thumb_path)
            } else {
                None
            }
        }
    };

    {
        let mut map = thumb_locks.lock().await;
        if let Some(entry) = map.get(recording_id) {
            if Arc::strong_count(entry) == 2 {
                map.remove(recording_id);
            }
        }
    }

    result
}

async fn serve_recording_thumbnail(
    State(state): State<PreviewServerState>,
    AxumPath(recording_id): AxumPath<String>,
    req: Request,
) -> Response {
    if !is_valid_session_id(&recording_id) {
        return (StatusCode::BAD_REQUEST, "Invalid recording id").into_response();
    }

    let thumb_path = recording_thumbnail_path(&state.app_data_dir, &recording_id);
    if !thumb_path.is_file() {
        let rec = match state.db.get_recording(&recording_id) {
            Ok(Some(r)) => r,
            _ => return (StatusCode::NOT_FOUND, "Recording not found").into_response(),
        };
        let video_path = PathBuf::from(&rec.file_path);
        if !video_path.is_file() {
            return (StatusCode::NOT_FOUND, "Recording file missing on disk").into_response();
        }
        let ffmpeg_opt = {
            let s = state.settings.read_unpoisoned();
            resolve_ffmpeg_path(&s, &state.app_data_dir)
        };
        let Some(ffmpeg_path) = ffmpeg_opt else {
            return (StatusCode::NOT_FOUND, "FFmpeg not available").into_response();
        };

        if ensure_recording_thumbnail(
            &state.app_data_dir,
            &ffmpeg_path,
            &state.thumb_semaphore,
            &state.thumb_locks,
            &recording_id,
            &video_path,
            rec.duration_secs,
        )
        .await
        .is_none()
        {
            return (StatusCode::NOT_FOUND, "Thumbnail unavailable").into_response();
        }
    }

    match ServeFile::new(thumb_path).oneshot(req).await {
        Ok(mut res) => {
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=86400"),
            );
            res.into_response()
        }
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to serve thumbnail").into_response(),
    }
}

fn relay_file_hint(resolved: &reqwest::Url) -> String {
    let path_lower = resolved.path().to_ascii_lowercase();
    if path_lower.ends_with(".m3u8") {
        return "playlist.m3u8".to_string();
    }
    let ext = resolved
        .path()
        .rsplit('/')
        .next()
        .and_then(|name| name.rsplit_once('.').map(|(_, e)| e))
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| {
            !e.is_empty()
                && e.len() <= 8
                && e.chars().all(|c| c.is_ascii_alphanumeric())
        });
    match ext.as_deref() {
        Some("m3u8") => "playlist.m3u8".to_string(),
        Some(e) => format!("seg.{}", e),
        None => "seg.ts".to_string(),
    }
}

fn resolve_and_encode_hls_uri_with_hint(
    uri: &str,
    token: &str,
    base_url: &reqwest::Url,
    force_playlist_hint: bool,
) -> String {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return trimmed.to_string();
    }
    let Ok(resolved) = base_url.join(trimmed) else {
        return trimmed.to_string();
    };
    if is_public_http_url(resolved.as_str()).is_err() {
        return trimmed.to_string();
    }
    let encoded = URL_SAFE_NO_PAD.encode(resolved.as_str().as_bytes());
    let hint = if force_playlist_hint {
        "playlist.m3u8".to_string()
    } else {
        relay_file_hint(&resolved)
    };
    format!("/hls-relay/{}/u/{}/{}", token, encoded, hint)
}

#[allow(dead_code)]
fn resolve_and_encode_hls_uri(uri: &str, token: &str, base_url: &reqwest::Url) -> String {
    resolve_and_encode_hls_uri_with_hint(uri, token, base_url, false)
}

pub fn rewrite_m3u8_uris_resolved(body: &str, token: &str, base_url: &reqwest::Url) -> String {
    static URI_ATTR_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let uri_attr_re = URI_ATTR_RE
        .get_or_init(|| Regex::new(r#"URI="([^"]+)""#).expect("valid regex"));
    let mut out = String::with_capacity(body.len() + 512);
    let mut next_is_variant = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }
        if trimmed.starts_with('#') {
            if trimmed.starts_with("#EXT-X-STREAM-INF") {
                next_is_variant = true;
            }
            if trimmed.contains("URI=\"") {
                let is_playlist_tag = trimmed.starts_with("#EXT-X-MEDIA:")
                    || trimmed.starts_with("#EXT-X-I-FRAME-STREAM-INF:")
                    || trimmed.starts_with("#EXT-X-RENDITION-REPORT:");
                let replaced = uri_attr_re.replace_all(line, |caps: &regex::Captures<'_>| {
                    let orig = &caps[1];
                    let rewritten =
                        resolve_and_encode_hls_uri_with_hint(orig, token, base_url, is_playlist_tag);
                    format!("URI=\"{}\"", rewritten)
                });
                out.push_str(&replaced);
            } else {
                out.push_str(line);
            }
        } else {
            let force_playlist = next_is_variant;
            next_is_variant = false;
            out.push_str(&resolve_and_encode_hls_uri_with_hint(
                trimmed,
                token,
                base_url,
                force_playlist,
            ));
        }
        out.push('\n');
    }
    out
}

#[allow(dead_code)]
fn rewrite_single_hls_uri(uri: &str, token: &str, origin: &str) -> String {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return trimmed.to_string();
    }
    if let Some(rest) = trimmed.strip_prefix(origin) {
        let clean = rest.trim_start_matches('/');
        return format!("/hls-relay/{}/root/{}", token, clean);
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return trimmed.to_string();
    }
    if let Some(rest) = trimmed.strip_prefix('/') {
        return format!("/hls-relay/{}/root/{}", token, rest);
    }
    format!("/hls-relay/{}/rel/{}", token, trimmed)
}

#[allow(dead_code)]
pub fn rewrite_m3u8_uris(body: &str, token: &str, origin: &str) -> String {
    static URI_ATTR_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let uri_attr_re = URI_ATTR_RE
        .get_or_init(|| Regex::new(r#"URI="([^"]+)""#).expect("valid regex"));
    let mut out = String::with_capacity(body.len() + 256);
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }
        if trimmed.starts_with('#') {
            if trimmed.contains("URI=\"") {
                let replaced = uri_attr_re.replace_all(line, |caps: &regex::Captures<'_>| {
                    let orig = &caps[1];
                    let rewritten = rewrite_single_hls_uri(orig, token, origin);
                    format!("URI=\"{}\"", rewritten)
                });
                out.push_str(&replaced);
            } else {
                out.push_str(line);
            }
        } else {
            out.push_str(&rewrite_single_hls_uri(trimmed, token, origin));
        }
        out.push('\n');
    }
    out
}

fn send_relay_request(
    client: &reqwest::Client,
    entry: &HlsRelayEntry,
    parsed_target: reqwest::Url,
    same_origin: bool,
    incoming_headers: Option<&axum::http::HeaderMap>,
) -> reqwest::RequestBuilder {
    let mut req = client.get(parsed_target);
    let mut has_ua = false;
    for (k, v) in &entry.headers {
        let lower = k.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "host" | "accept-encoding" | "connection" | "content-length" | "transfer-encoding" | "range" | "if-range"
        ) {
            continue;
        }
        if !same_origin && matches!(lower.as_str(), "cookie" | "authorization") {
            continue;
        }
        if lower == "user-agent" {
            has_ua = true;
        }
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(in_hdrs) = incoming_headers {
        if let Some(range) = in_hdrs.get(header::RANGE).and_then(|v| v.to_str().ok()) {
            req = req.header("Range", range);
        }
        if let Some(if_range) = in_hdrs.get(header::IF_RANGE).and_then(|v| v.to_str().ok()) {
            req = req.header("If-Range", if_range);
        }
    }
    if !has_ua {
        req = req.header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        );
    }
    req
}

fn is_retryable_upstream_status(status: reqwest::StatusCode) -> bool {
    matches!(
        status,
        reqwest::StatusCode::TOO_MANY_REQUESTS
            | reqwest::StatusCode::BAD_GATEWAY
            | reqwest::StatusCode::SERVICE_UNAVAILABLE
            | reqwest::StatusCode::GATEWAY_TIMEOUT
    )
}

async fn read_body_capped(resp: reqwest::Response, max_bytes: usize) -> Result<String, String> {
    use futures_util::StreamExt;
    let mut stream = resp.bytes_stream();
    let mut buf = Vec::with_capacity(max_bytes.min(4096));
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| e.to_string())?;
        let remaining = max_bytes.saturating_sub(buf.len());
        if remaining == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
        if buf.len() >= max_bytes {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&buf).to_string())
}

async fn fetch_upstream_for_relay(
    state: &PreviewServerState,
    token: &str,
    entry: &HlsRelayEntry,
    upstream_url: &str,
    incoming_headers: Option<&axum::http::HeaderMap>,
) -> Result<reqwest::Response, String> {
    let parsed_target = is_public_http_url(upstream_url)?;
    let same_origin = reqwest::Url::parse(&entry.origin)
        .ok()
        .map(|orig| {
            orig.scheme() == parsed_target.scheme()
                && orig.host_str() == parsed_target.host_str()
                && orig.port_or_known_default() == parsed_target.port_or_known_default()
        })
        .unwrap_or(false);

    let primary_client = if let Some(ref c) = entry.client {
        c.clone()
    } else if let Ok(c) =
        get_or_build_relay_client(entry.tls_profile, entry.proxy_url.as_deref(), entry.force_ipv4)
    {
        c
    } else {
        state.relay_client.clone()
    };

    let mut primary_res =
        send_relay_request(&primary_client, entry, parsed_target.clone(), same_origin, incoming_headers)
            .send()
            .await;

    // Quick single retry on transient 429/502/503/504 responses
    if matches!(&primary_res, Ok(resp) if is_retryable_upstream_status(resp.status())) {
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        primary_res = send_relay_request(
            &primary_client,
            entry,
            parsed_target.clone(),
            same_origin,
            incoming_headers,
        )
        .send()
        .await;
    }

    let already_succeeded = entry
        .has_succeeded_once
        .load(std::sync::atomic::Ordering::Relaxed);

    if already_succeeded && same_origin {
        match primary_res {
            Ok(resp) => return Ok(resp),
            Err(_) => {
                // Single quick retry on transient network blip using the proven TLS profile
                // instead of cycling through 6 fallback profiles (which triggers FFmpeg rw_timeout).
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                return send_relay_request(
                    &primary_client,
                    entry,
                    parsed_target,
                    same_origin,
                    incoming_headers,
                )
                .send()
                .await
                .map_err(|e| e.to_string());
            }
        }
    }

    let should_fallback = match &primary_res {
        Ok(resp) if resp.status().is_success() => {
            entry
                .has_succeeded_once
                .store(true, std::sync::atomic::Ordering::Relaxed);
            false
        }
        Ok(resp) if resp.status() == reqwest::StatusCode::FORBIDDEN => {
            let is_app_denial = resp
                .headers()
                .get("x-reason")
                .and_then(|v| v.to_str().ok())
                .map(|s| {
                    let l = s.to_ascii_lowercase();
                    l.contains("stream_missed") || l.contains("token")
                })
                .unwrap_or(false);
            !is_app_denial
        }
        Ok(_) => false,
        Err(_) => true,
    };

    if !should_fallback {
        return primary_res.map_err(|e| e.to_string());
    }

    let mut last_resp = primary_res;
    let fallback_deadline = std::time::Instant::now() + std::time::Duration::from_secs(16);
    for alt_profile in RelayTlsProfile::fallback_order(entry.tls_profile) {
        if std::time::Instant::now() >= fallback_deadline {
            break;
        }
        let Ok(alt_client) =
            get_or_build_relay_client(alt_profile, entry.proxy_url.as_deref(), entry.force_ipv4)
        else {
            continue;
        };
        if let Ok(Ok(resp)) = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            send_relay_request(
                &alt_client,
                entry,
                parsed_target.clone(),
                same_origin,
                incoming_headers,
            )
            .send(),
        )
        .await
        {
            if resp.status().is_success() {
                entry
                    .has_succeeded_once
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                crate::logger::info(&format!(
                    "HLS relay switched TLS profile {:?} -> {:?} (HTTP {})",
                    entry.tls_profile,
                    alt_profile,
                    resp.status().as_u16()
                ));
                if same_origin {
                    let mut map = state.hls_relays.write_unpoisoned();
                    if let Some(stored) = map.get_mut(token) {
                        stored.tls_profile = alt_profile;
                        stored.client = Some(alt_client);
                    }
                }
                return Ok(resp);
            }
            last_resp = Ok(resp);
        }
    }

    last_resp.map_err(|e| e.to_string())
}

fn format_upstream_error_detail(resp: &reqwest::Response) -> String {
    let reason = resp
        .headers()
        .get("x-reason")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match reason {
        Some(r) => format!("HTTP {} ({})", resp.status().as_u16(), r),
        None => format!("HTTP {}", resp.status().as_u16()),
    }
}

fn is_playlist_denied_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::GONE
    )
}

async fn serve_hls_relay_playlist(
    State(state): State<PreviewServerState>,
    AxumPath(token): AxumPath<String>,
    incoming_headers: axum::http::HeaderMap,
    uri: Uri,
) -> Response {
    if !is_valid_session_id(&token) {
        return (StatusCode::BAD_REQUEST, "Invalid relay token").into_response();
    }
    let entry_opt = {
        let map = state.hls_relays.read_unpoisoned();
        map.get(&token).cloned()
    };
    let Some(entry) = entry_opt else {
        return (StatusCode::NOT_FOUND, "Relay not found").into_response();
    };

    let upstream_url = match uri.query() {
        Some(q) if !q.is_empty() => {
            if entry.playlist_url.contains('?') {
                format!("{}&{}", entry.playlist_url, q)
            } else {
                format!("{}?{}", entry.playlist_url, q)
            }
        }
        _ => entry.playlist_url.clone(),
    };

    let upstream = match fetch_upstream_for_relay(
        &state,
        &token,
        &entry,
        &upstream_url,
        Some(&incoming_headers),
    )
    .await
    {
        Ok(r) => r,
        Err(e) => {
            crate::logger::warn(&format!("HLS relay playlist upstream error: {}", e));
            return (StatusCode::BAD_GATEWAY, format!("Upstream error: {}", e)).into_response();
        }
    };

    let final_url = upstream.url().clone();
    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let err_detail = (!status.is_success()).then(|| format_upstream_error_detail(&upstream));
    if !status.is_success() {
        let body_text = read_body_capped(upstream, 8192).await.unwrap_or_default();
        if is_playlist_denied_status(status) {
            entry
                .consecutive_playlist_denied
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let detail = err_detail.unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Warn,
                crate::activity_log::LogCategory::Recording,
                "hls_relay_denied",
                format!(
                    "HLS relay playlist {} từ {}",
                    detail,
                    final_url.host_str().unwrap_or("cdn")
                ),
            )
            .error_code("RELAY_PLAYLIST_DENIED")
            .details(format!("Host: {}\nStatus: {}", final_url.host_str().unwrap_or("cdn"), detail)),
        );
        return (status, body_text).into_response();
    }

    let body_text = match upstream.text().await {
        Ok(t) => t,
        Err(e) => {
            crate::logger::warn(&format!("HLS relay playlist read error: {}", e));
            return (StatusCode::BAD_GATEWAY, format!("Read error: {}", e)).into_response();
        }
    };

    entry
        .consecutive_playlist_denied
        .store(0, std::sync::atomic::Ordering::Relaxed);

    let rewritten = rewrite_m3u8_uris_resolved(&body_text, &token, &final_url);
    let mut resp = Response::new(Body::from(rewritten));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/vnd.apple.mpegurl"),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache, must-revalidate"),
    );
    resp
}

async fn forward_relay_upstream_url(
    state: PreviewServerState,
    token: String,
    upstream_url: String,
    hint_name: &str,
    incoming_headers: Option<&axum::http::HeaderMap>,
) -> Response {
    let entry_opt = {
        let map = state.hls_relays.read_unpoisoned();
        map.get(&token).cloned()
    };
    let Some(entry) = entry_opt else {
        return (StatusCode::NOT_FOUND, "Relay not found").into_response();
    };

    let upstream = match fetch_upstream_for_relay(
        &state,
        &token,
        &entry,
        &upstream_url,
        incoming_headers,
    )
    .await
    {
        Ok(r) => r,
        Err(e) => {
            crate::logger::warn(&format!("HLS relay asset upstream error: {}", e));
            return (StatusCode::BAD_GATEWAY, format!("Upstream error: {}", e)).into_response();
        }
    };

    let final_url = upstream.url().clone();
    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = upstream
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let content_range = upstream
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let accept_ranges = upstream
        .headers()
        .get(reqwest::header::ACCEPT_RANGES)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let content_length = upstream
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    if !status.is_success() {
        crate::logger::warn(&format!(
            "HLS relay asset {} from {}",
            format_upstream_error_detail(&upstream),
            final_url.host_str().unwrap_or("cdn")
        ));
    }

    let is_m3u8 = hint_name.eq_ignore_ascii_case("playlist.m3u8")
        || final_url.path().to_ascii_lowercase().ends_with(".m3u8")
        || content_type
            .as_deref()
            .map(|ct| ct.to_ascii_lowercase().contains("mpegurl"))
            .unwrap_or(false);

    if is_m3u8 {
        if status.is_success() {
            entry
                .consecutive_playlist_denied
                .store(0, std::sync::atomic::Ordering::Relaxed);
        } else if is_playlist_denied_status(status) {
            entry
                .consecutive_playlist_denied
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    if is_m3u8 && status.is_success() {
        let text = match upstream.text().await {
            Ok(t) => t,
            Err(e) => return (StatusCode::BAD_GATEWAY, format!("Read error: {}", e)).into_response(),
        };
        let rewritten = rewrite_m3u8_uris_resolved(&text, &token, &final_url);
        let mut resp = Response::new(Body::from(rewritten));
        *resp.status_mut() = StatusCode::OK;
        resp.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/vnd.apple.mpegurl"),
        );
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-cache, must-revalidate"),
        );
        return resp;
    }

    let stream = upstream
        .bytes_stream()
        .map_err(std::io::Error::other);
    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = status;
    if let Some(ct) = content_type {
        if let Ok(hv) = HeaderValue::from_str(&ct) {
            resp.headers_mut().insert(header::CONTENT_TYPE, hv);
        }
    }
    if let Some(cr) = content_range {
        if let Ok(hv) = HeaderValue::from_str(&cr) {
            resp.headers_mut().insert(header::CONTENT_RANGE, hv);
        }
    }
    if let Some(ar) = accept_ranges {
        if let Ok(hv) = HeaderValue::from_str(&ar) {
            resp.headers_mut().insert(header::ACCEPT_RANGES, hv);
        }
    }
    if let Some(cl) = content_length {
        if let Ok(hv) = HeaderValue::from_str(&cl) {
            resp.headers_mut().insert(header::CONTENT_LENGTH, hv);
        }
    }
    resp
}

async fn serve_hls_relay_encoded(
    State(state): State<PreviewServerState>,
    AxumPath((token, encoded_url)): AxumPath<(String, String)>,
    incoming_headers: axum::http::HeaderMap,
    uri: Uri,
) -> Response {
    serve_hls_relay_encoded_with_hint(state, token, encoded_url, String::new(), incoming_headers, uri).await
}

async fn serve_hls_relay_encoded_hint(
    State(state): State<PreviewServerState>,
    AxumPath((token, encoded_url, file_hint)): AxumPath<(String, String, String)>,
    incoming_headers: axum::http::HeaderMap,
    uri: Uri,
) -> Response {
    serve_hls_relay_encoded_with_hint(state, token, encoded_url, file_hint, incoming_headers, uri).await
}

async fn serve_hls_relay_encoded_with_hint(
    state: PreviewServerState,
    token: String,
    encoded_url: String,
    file_hint: String,
    incoming_headers: axum::http::HeaderMap,
    uri: Uri,
) -> Response {
    if !is_valid_session_id(&token) {
        return (StatusCode::BAD_REQUEST, "Invalid relay token").into_response();
    }
    if encoded_url.is_empty() || encoded_url.len() > 8192 {
        return (StatusCode::BAD_REQUEST, "Invalid encoded relay URL").into_response();
    }
    let Ok(bytes) = URL_SAFE_NO_PAD.decode(encoded_url.as_bytes()) else {
        return (StatusCode::BAD_REQUEST, "Malformed base64 relay URL").into_response();
    };
    let Ok(decoded_url) = String::from_utf8(bytes) else {
        return (StatusCode::BAD_REQUEST, "Non-UTF8 relay URL").into_response();
    };
    if is_public_http_url(&decoded_url).is_err() {
        return (StatusCode::BAD_REQUEST, "Disallowed relay URL").into_response();
    }

    let upstream_url = match uri.query() {
        Some(q) if !q.is_empty() => {
            if decoded_url.contains('?') {
                format!("{}&{}", decoded_url, q)
            } else {
                format!("{}?{}", decoded_url, q)
            }
        }
        _ => decoded_url,
    };

    forward_relay_upstream_url(state, token, upstream_url, &file_hint, Some(&incoming_headers)).await
}

async fn serve_hls_relay_asset(
    state: PreviewServerState,
    token: String,
    rel_path: String,
    incoming_headers: axum::http::HeaderMap,
    uri: Uri,
    is_root: bool,
) -> Response {
    if !is_valid_session_id(&token) {
        return (StatusCode::BAD_REQUEST, "Invalid relay token").into_response();
    }
    if !is_safe_relay_rel_path(&rel_path) {
        return (StatusCode::BAD_REQUEST, "Invalid relay asset path").into_response();
    }
    let entry_opt = {
        let map = state.hls_relays.read_unpoisoned();
        map.get(&token).cloned()
    };
    let Some(entry) = entry_opt else {
        return (StatusCode::NOT_FOUND, "Relay not found").into_response();
    };

    let base = if is_root {
        format!("{}/{}", entry.origin, rel_path.trim_start_matches('/'))
    } else {
        format!("{}{}", entry.base_dir, rel_path.trim_start_matches('/'))
    };
    let upstream_url = match uri.query() {
        Some(q) if !q.is_empty() => format!("{}?{}", base, q),
        _ => base,
    };

    forward_relay_upstream_url(state, token, upstream_url, &rel_path, Some(&incoming_headers)).await
}

async fn serve_hls_relay_root(
    State(state): State<PreviewServerState>,
    AxumPath((token, rel_path)): AxumPath<(String, String)>,
    incoming_headers: axum::http::HeaderMap,
    uri: Uri,
) -> Response {
    serve_hls_relay_asset(state, token, rel_path, incoming_headers, uri, true).await
}

async fn serve_hls_relay_rel(
    State(state): State<PreviewServerState>,
    AxumPath((token, rel_path)): AxumPath<(String, String)>,
    incoming_headers: axum::http::HeaderMap,
    uri: Uri,
) -> Response {
    serve_hls_relay_asset(state, token, rel_path, incoming_headers, uri, false).await
}

pub fn build_router(state: PreviewServerState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list([
            HeaderValue::from_static("http://tauri.localhost"),
            HeaderValue::from_static("https://tauri.localhost"),
            HeaderValue::from_static("tauri://localhost"),
            HeaderValue::from_static("http://localhost:1420"),
            HeaderValue::from_static("http://127.0.0.1:1420"),
        ]))
        .allow_methods([Method::GET, Method::HEAD, Method::OPTIONS])
        .allow_headers([header::RANGE, header::CONTENT_TYPE, header::ACCEPT]);

    Router::new()
        .route("/hls-relay/{token}/playlist.m3u8", get(serve_hls_relay_playlist))
        .route("/hls-relay/{token}/u/{encoded_url}", get(serve_hls_relay_encoded))
        .route(
            "/hls-relay/{token}/u/{encoded_url}/{file_hint}",
            get(serve_hls_relay_encoded_hint),
        )
        .route("/hls-relay/{token}/root/{*rel_path}", get(serve_hls_relay_root))
        .route("/hls-relay/{token}/rel/{*rel_path}", get(serve_hls_relay_rel))
        .route("/live/{session_id}/snapshot.jpg", get(serve_live_snapshot))
        .route("/live/{session_id}/{filename}", get(serve_live_hls))
        .route("/recordings/{recording_id}", get(serve_recording))
        .route(
            "/recording-thumbnails/{recording_id}",
            get(serve_recording_thumbnail),
        )
        .route("/editor-media/{token}", get(serve_editor_media))
        .route(
            "/editor-analysis/{cache_key}/{file_name}",
            get(serve_editor_analysis_asset),
        )
        .route(
            "/channel-images/{channel_id}/{image_name}",
            get(serve_channel_image),
        )
        .layer(cors)
        .with_state(state)
}

pub async fn start_preview_server(state: PreviewServerState) -> Result<u16, String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Không mở được cổng preview HTTP cục bộ: {}", e))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();

    let app = build_router(state);
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            crate::logger::error(&format!("Preview HTTP server error: {}", e));
        }
    });

    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorder::{
        capture_latest_segment_snapshot, finalize_session_to_mp4, find_latest_segment,
        graceful_stop_ffmpeg, start_or_resume_ffmpeg,
    };
    use crate::resolver::ResolvedStream;
    use crate::tools::apply_no_window_tokio;
    use std::collections::HashMap;

    #[test]
    fn validates_hls_paths_strictly() {
        assert!(is_valid_session_id("abc-123-DEF"));
        assert!(!is_valid_session_id("../etc"));
        assert!(!is_valid_session_id("a/b"));

        assert!(is_valid_hls_filename("index.m3u8"));
        assert!(is_valid_hls_filename("seg_00001.ts"));
        assert!(!is_valid_hls_filename("../index.m3u8"));
        assert!(!is_valid_hls_filename("secret.txt"));
    }

    #[test]
    fn playlist_denied_status_includes_403_404_and_410_gone() {
        let entry = HlsRelayEntry::from_url(
            "https://edge1.live.mmcdn.com/live/playlist.m3u8",
            HashMap::new(),
            None,
            true,
            true,
        )
        .unwrap();
        for status in [
            StatusCode::FORBIDDEN,
            StatusCode::NOT_FOUND,
            StatusCode::GONE,
        ] {
            assert!(is_playlist_denied_status(status));
            if is_playlist_denied_status(status) {
                entry
                    .consecutive_playlist_denied
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
        assert!(!is_playlist_denied_status(StatusCode::BAD_GATEWAY));
        assert!(!is_playlist_denied_status(StatusCode::INTERNAL_SERVER_ERROR));
        assert_eq!(
            entry
                .consecutive_playlist_denied
                .load(std::sync::atomic::Ordering::Relaxed),
            3
        );
    }

    #[test]
    fn rewrites_m3u8_root_and_relative_uris_for_hls_relay() {
        let playlist = "#EXTM3U\n#EXT-X-MAP:URI=\"/v1/edge/init.m4s?s=1\"\n#EXTINF:1.6,\n/v1/edge/seg_1.m4s?s=1\nseg_2.ts\n";
        let rewritten = rewrite_m3u8_uris(playlist, "tok-1", "https://edge27.live.mmcdn.com");
        assert!(rewritten.contains("URI=\"/hls-relay/tok-1/root/v1/edge/init.m4s?s=1\""));
        assert!(rewritten.contains("\n/hls-relay/tok-1/root/v1/edge/seg_1.m4s?s=1\n"));
        assert!(rewritten.contains("\n/hls-relay/tok-1/rel/seg_2.ts\n"));
    }

    #[test]
    fn rewrites_cross_origin_and_redirected_subplaylist_uris_into_encoded_relay() {
        let base = reqwest::Url::parse("https://edge-cdn-99.mmcdn.com/live/stream_a/chunklist.m3u8?token=xyz").unwrap();
        let playlist = "#EXTM3U\n#EXT-X-MAP:URI=\"https://static-cdn.mmcdn.com/init.mp4\"\n#EXTINF:2.0,\nseg_001.ts?part=1\n/root/seg_002.ts\n";
        let rewritten = rewrite_m3u8_uris_resolved(playlist, "tok-9", &base);

        let lines: Vec<&str> = rewritten.lines().collect();
        let map_line = lines.iter().find(|l| l.starts_with("#EXT-X-MAP")).unwrap();
        assert!(map_line.contains("/hls-relay/tok-9/u/"));

        let seg1_line = lines.iter().find(|l| l.starts_with("/hls-relay/tok-9/u/") && !l.contains("EXT")).unwrap();
        assert!(seg1_line.ends_with("/seg.ts"));
        let enc1 = seg1_line
            .trim_start_matches("/hls-relay/tok-9/u/")
            .split('/')
            .next()
            .unwrap();
        let dec1 = String::from_utf8(URL_SAFE_NO_PAD.decode(enc1).unwrap()).unwrap();
        assert_eq!(dec1, "https://edge-cdn-99.mmcdn.com/live/stream_a/seg_001.ts?part=1");

        let seg2_line = lines.last().unwrap();
        assert!(seg2_line.ends_with("/seg.ts"));
        let enc2 = seg2_line
            .trim_start_matches("/hls-relay/tok-9/u/")
            .split('/')
            .next()
            .unwrap();
        let dec2 = String::from_utf8(URL_SAFE_NO_PAD.decode(enc2).unwrap()).unwrap();
        assert_eq!(dec2, "https://edge-cdn-99.mmcdn.com/root/seg_002.ts");
    }

    #[test]
    fn rewrites_extensionless_variant_and_media_uris_with_m3u8_hint() {
        let base = reqwest::Url::parse("https://cdn.example.com/master/index").unwrap();
        let master = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",URI=\"/audio/stream?sig=1\"\n#EXT-X-STREAM-INF:BANDWIDTH=3000000\n/video/high?sig=2\n";
        let rewritten = rewrite_m3u8_uris_resolved(master, "tok-m", &base);
        let lines: Vec<&str> = rewritten.lines().collect();
        let media_line = lines.iter().find(|l| l.starts_with("#EXT-X-MEDIA:")).unwrap();
        assert!(media_line.contains("/playlist.m3u8\""));
        let variant_line = lines.last().unwrap();
        assert!(variant_line.ends_with("/playlist.m3u8"));
    }

    #[tokio::test]
    async fn e2e_ffmpeg_local_hls_append_preview_and_remux_mp4() {
        // Locate ffmpeg on system PATH
        let ffmpeg = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
            .expect("ffmpeg.exe must be available on PATH for e2e test");

        let temp_root = std::env::temp_dir().join(format!("sv_e2e_{}", uuid::Uuid::new_v4()));
        let session_id = "test-session-01".to_string();
        let session_dir = temp_root.join(".tmp_sessions").join(&session_id);
        tokio::fs::create_dir_all(&session_dir).await.unwrap();

        // 1. Generate synthetic 3s MPEG-TS source file (H.264 + AAC) via ffmpeg
        let src_ts_1 = temp_root.join("src1.ts");
        let mut gen1 = tokio::process::Command::new(&ffmpeg);
        gen1.args([
            "-y",
            "-f", "lavfi", "-i", "testsrc=size=320x240:rate=30:duration=3",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=3",
            "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac",
            src_ts_1.to_str().unwrap(),
        ]);
        apply_no_window_tokio(&mut gen1);
        assert!(gen1.output().await.unwrap().status.success());

        // 2. Write initial local HLS batch via recorder::start_or_resume_ffmpeg
        let stream1 = ResolvedStream {
            stream_url: src_ts_1.to_string_lossy().to_string(),
            http_headers: HashMap::new(),
            audio_url: None,
            audio_headers: HashMap::new(),
            resolution_label: Some("240p".into()),
            height: Some(240),
            skip_browser_cookies: false,
            is_hls: false,
            is_dash_segments: false,
            resolved_by_streamlink: false,
        };
        let (mut child1, stdin1) = start_or_resume_ffmpeg(&ffmpeg, &session_dir, &stream1, None)
            .await
            .unwrap();
        let status1 = child1.wait().await.unwrap();
        drop(stdin1);
        assert!(status1.success());

        let count_after_1 = crate::recorder::count_existing_segments(&session_dir);
        assert!(count_after_1 >= 1, "Expected >=1 segments after first pass");

        // 3. Append a second batch (simulating GraceWait reconnect with discontinuity)
        let (mut child2, stdin2) = start_or_resume_ffmpeg(&ffmpeg, &session_dir, &stream1, None)
            .await
            .unwrap();
        let status2 = child2.wait().await.unwrap();
        drop(stdin2);
        assert!(status2.success());

        let count_after_2 = crate::recorder::count_existing_segments(&session_dir);
        assert!(
            count_after_2 > count_after_1,
            "Expected appended segments ({} > {})",
            count_after_2,
            count_after_1
        );

        let m3u8_text = tokio::fs::read_to_string(session_dir.join("index.m3u8"))
            .await
            .unwrap();
        assert!(m3u8_text.contains("#EXT-X-DISCONTINUITY"));
        assert!(!m3u8_text.contains("#EXT-X-ENDLIST"));

        // 4. Test graceful_stop_ffmpeg on a long-running synthetic ffmpeg process
        let (long_child, long_stdin) = start_or_resume_ffmpeg(
            &ffmpeg,
            &temp_root.join(".tmp_sessions").join("stop-test"),
            &stream1,
            None,
        )
        .await
        .unwrap();
        graceful_stop_ffmpeg(long_child, long_stdin).await;

        // 5. Spin up real preview_server and fetch index.m3u8 + first .ts over HTTP
        let db = Arc::new(Database::open_in_memory().unwrap());
        let settings = Arc::new(RwLock::new(AppSettings::default_with_save_dir(
            temp_root.to_string_lossy().to_string(),
        )));
        let port = start_preview_server(PreviewServerState {
            settings,
            db: Arc::clone(&db),
            editor_media: Arc::new(RwLock::new(HashMap::new())),
            app_data_dir: temp_root.clone(),
            thumb_semaphore: Arc::new(Semaphore::new(4)),
            thumb_locks: Arc::new(Mutex::new(HashMap::new())),
            hls_relays: Arc::new(RwLock::new(HashMap::new())),
            relay_client: build_default_relay_client(),
            live_m3u8_cache: Arc::new(Mutex::new(HashMap::new())),
        })
        .await
        .unwrap();

        let client = reqwest::Client::new();
        let playlist_resp = client
            .get(format!("http://127.0.0.1:{}/live/{}/index.m3u8", port, session_id))
            .send()
            .await
            .unwrap();
        assert_eq!(playlist_resp.status(), 200);
        assert_eq!(
            playlist_resp
                .headers()
                .get("cache-control")
                .unwrap()
                .to_str()
                .unwrap(),
            "no-store, no-cache, must-revalidate"
        );

        let seg_resp = client
            .get(format!("http://127.0.0.1:{}/live/{}/seg_00000.ts", port, session_id))
            .send()
            .await
            .unwrap();
        assert_eq!(seg_resp.status(), 200);
        assert!(seg_resp.bytes().await.unwrap().len() > 100);

        // 5b. Extract live snapshot from latest segment and verify /live/{id}/snapshot.jpg
        let (latest_name, latest_path) =
            find_latest_segment(&session_dir).expect("Expected latest .ts segment");
        assert!(latest_name.starts_with("seg_"));
        capture_latest_segment_snapshot(&ffmpeg, &session_dir, &latest_path)
            .await
            .unwrap();
        let snap_resp = client
            .get(format!("http://127.0.0.1:{}/live/{}/snapshot.jpg", port, session_id))
            .send()
            .await
            .unwrap();
        assert_eq!(snap_resp.status(), 200);
        assert_eq!(
            snap_resp
                .headers()
                .get("content-type")
                .unwrap()
                .to_str()
                .unwrap(),
            "image/jpeg"
        );
        let snap_bytes = snap_resp.bytes().await.unwrap();
        assert!(snap_bytes.len() > 100);
        assert_eq!(&snap_bytes[0..2], &[0xFF, 0xD8], "Expected JPEG header");

        // 6. Finalize to MP4 and verify output file exists & is valid
        let out_mp4 = temp_root.join("final_output.mp4");
        let finalized = finalize_session_to_mp4(&ffmpeg, &session_dir, &out_mp4)
            .await
            .unwrap()
            .into_iter()
            .next()
            .expect("Expected finalized MP4 path");
        assert!(finalized.is_file());
        let meta = std::fs::metadata(&finalized).unwrap();
        assert!(meta.len() > 1000);
        assert!(!session_dir.exists(), "Temp session dir should be cleaned up");

        // 7. Insert recording in DB and verify /recording-thumbnails/{id} returns a valid JPEG
        let rec = crate::models::RecordingEntry {
            id: "rec-thumb-test-01".into(),
            channel_id: "ch1".into(),
            channel_name: "Test".into(),
            platform: crate::models::Platform::YouTube,
            streamer_slug: "test".into(),
            file_path: finalized.to_string_lossy().to_string(),
            file_name: "final_output.mp4".into(),
            part_number: 1,
            duration_secs: 6,
            file_size_bytes: meta.len(),
            resolution: Some("240p".into()),
            started_at: "2026-01-01T00:00:00Z".into(),
            ended_at: "2026-01-01T00:00:06Z".into(),
            is_edited: false,
            is_external: false,
        };
        db.insert_recording(&rec).unwrap();

        let thumb_resp = client
            .get(format!(
                "http://127.0.0.1:{}/recording-thumbnails/{}",
                port, rec.id
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(thumb_resp.status(), 200);
        let thumb_bytes = thumb_resp.bytes().await.unwrap();
        assert!(thumb_bytes.len() > 100);
        assert_eq!(&thumb_bytes[0..2], &[0xFF, 0xD8], "Expected JPEG header");
        assert!(recording_thumbnail_path(&temp_root, &rec.id).is_file());

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[tokio::test]
    #[ignore]
    async fn live_chaturbate_hls_relay_records_and_remuxes() {
        let appdata = std::env::var("APPDATA").unwrap();
        let tools = std::path::PathBuf::from(appdata)
            .join("com.streamvault.desktop")
            .join("tools");
        let ytdlp = tools.join("yt-dlp.exe");
        let ffmpeg = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
            .unwrap_or_else(|| tools.join("ffmpeg.exe"));

        assert!(ytdlp.is_file(), "yt-dlp.exe required");
        assert!(ffmpeg.is_file(), "ffmpeg.exe required");

        let ch = crate::models::Channel {
            id: "live-cb-test".into(),
            url: "https://chaturbate.com/my_eyes_higher/".into(),
            platform: crate::models::Platform::Chaturbate,
            streamer_slug: "my_eyes_higher".into(),
            display_name: "my_eyes_higher".into(),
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
            created_at: "2026-12-14T00:00:00Z".into(),
            avatar_images: Vec::new(),
            screenshot_enabled_override: None,
            screenshot_interval_override: None,
            last_screenshot_at: None,
            is_starred: false,
            last_live_at: None,
        };
        let cfg = crate::models::PlatformConfig::default_for(crate::models::Platform::Chaturbate);
        let probe = crate::resolver::probe_channel(
            Some(&ytdlp),
            None,
            Some(&ffmpeg),
            &ch,
            1080,
            Some(&cfg),
            None,
            true,
        )
        .await;

        let stream = match probe {
            crate::resolver::ProbeResult::Live(s) => s,
            other => panic!("Expected live stream, got {:?}", other),
        };

        let temp_root = std::env::temp_dir().join(format!("sv_live_cb_{}", uuid::Uuid::new_v4()));
        let session_dir = temp_root.join(".tmp_sessions").join("live-cb-sess");
        tokio::fs::create_dir_all(&session_dir).await.unwrap();

        let hls_relays = Arc::new(RwLock::new(HashMap::new()));
        let db = Arc::new(Database::open_in_memory().unwrap());
        let settings = Arc::new(RwLock::new(AppSettings::default_with_save_dir(
            temp_root.to_string_lossy().to_string(),
        )));
        let port = start_preview_server(PreviewServerState {
            settings,
            db,
            editor_media: Arc::new(RwLock::new(HashMap::new())),
            app_data_dir: temp_root.clone(),
            thumb_semaphore: Arc::new(Semaphore::new(2)),
            thumb_locks: Arc::new(Mutex::new(HashMap::new())),
            hls_relays: Arc::clone(&hls_relays),
            relay_client: build_default_relay_client(),
            live_m3u8_cache: Arc::new(Mutex::new(HashMap::new())),
        })
        .await
        .unwrap();

        let v_entry = HlsRelayEntry::from_url(
            &stream.stream_url,
            stream.http_headers.clone(),
            None,
            true,
            true,
        )
        .unwrap();
        let shared_client = v_entry.client.clone();
        let shared_prof = v_entry.tls_profile;
        let v_tok = uuid::Uuid::new_v4().to_string();
        hls_relays.write_unpoisoned().insert(v_tok.clone(), v_entry);

        let relayed_audio = stream.audio_url.as_ref().map(|a_url| {
            let a_entry = HlsRelayEntry::from_url_with_client(
                a_url,
                stream.audio_headers.clone(),
                None,
                true,
                shared_prof,
                shared_client.clone(),
            )
            .unwrap();
            let a_tok = uuid::Uuid::new_v4().to_string();
            hls_relays.write_unpoisoned().insert(a_tok.clone(), a_entry);
            format!("http://127.0.0.1:{}/hls-relay/{}/playlist.m3u8", port, a_tok)
        });

        let relayed = ResolvedStream {
            stream_url: format!("http://127.0.0.1:{}/hls-relay/{}/playlist.m3u8", port, v_tok),
            http_headers: HashMap::new(),
            audio_url: relayed_audio,
            audio_headers: HashMap::new(),
            resolution_label: stream.resolution_label.clone(),
            height: stream.height,
            skip_browser_cookies: false,
            is_hls: true,
            is_dash_segments: false,
            resolved_by_streamlink: false,
        };

        let (child, stdin, stderr_buf) = crate::recorder::start_or_resume_ffmpeg_monitored(
            &ffmpeg,
            &session_dir,
            &relayed,
            None,
        )
        .await
        .unwrap();

        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        graceful_stop_ffmpeg(child, stdin).await;

        let (bytes, dur, segs) = crate::recorder::get_session_metrics(&session_dir);
        let errs = stderr_buf.lock().unwrap().clone();
        println!("LIVE CB: bytes={} dur={}s segs={} errs={:?}", bytes, dur, segs, errs);
        assert!(bytes > 10_000, "Expected recorded bytes > 10KB, got {}, errs={:?}", bytes, errs);

        let out_mp4 = temp_root.join("live_cb.mp4");
        let files = finalize_session_to_mp4(&ffmpeg, &session_dir, &out_mp4)
            .await
            .unwrap();
        assert!(!files.is_empty(), "Expected finalized MP4");
        let mp4_size = std::fs::metadata(&files[0]).unwrap().len();
        println!("FINALIZED MP4: {} ({} bytes)", files[0].display(), mp4_size);
        assert!(mp4_size > 10_000);

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn regression_relay_file_hint_and_iframe_stream_inf_rewrite() {
        let seg_url =
            reqwest::Url::parse("https://cdn.example.com/m3u8_live/seg_01.ts?ref=index.m3u8")
                .unwrap();
        assert_eq!(relay_file_hint(&seg_url), "seg.ts");

        let pl_url =
            reqwest::Url::parse("https://cdn.example.com/live/sub/index.m3u8?token=abc").unwrap();
        assert_eq!(relay_file_hint(&pl_url), "playlist.m3u8");

        let base = reqwest::Url::parse("https://cdn.example.com/live/master.m3u8").unwrap();
        let body = "#EXTM3U\n#EXT-X-I-FRAME-STREAM-INF:BANDWIDTH=100000,URI=\"iframe_list\"\n";
        let rewritten = rewrite_m3u8_uris_resolved(body, "tok1", &base);
        assert!(
            rewritten.contains("playlist.m3u8"),
            "expected EXT-X-I-FRAME-STREAM-INF URI to carry playlist.m3u8 hint, got:\n{}",
            rewritten
        );
    }
}
