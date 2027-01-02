use crate::models::Channel;
use crate::resolver::{FastRoomStatus, ProbeResult, ResolvedStream};
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use rand::seq::SliceRandom;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::RwLock;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

const MFC_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const MFC_SERVERCONFIG_URL: &str = "https://www.myfreecams.com/_js/serverconfig.js";
const MFC_CONFIG_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct MfcServerConfig {
    #[serde(default)]
    pub websocket_servers: HashMap<String, String>,
    #[serde(default)]
    pub chat_servers: Vec<String>,
    #[serde(default)]
    pub h5video_servers: HashMap<String, String>,
    #[serde(default)]
    pub wzobs_servers: HashMap<String, String>,
    #[serde(default)]
    pub ngvideo_servers: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MfcModelInfo {
    pub uid: u64,
    pub vs: i64,
    pub camserv: u64,
    pub phase: String,
    pub topic: Option<String>,
    pub viewer_count: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MfcLookupOutcome {
    Found(MfcModelInfo),
    Offline,
}

fn is_ipv6_proxy_url(proxy_url: Option<&str>) -> bool {
    proxy_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|p| reqwest::Url::parse(p).ok())
        .and_then(|u| u.host_str().map(|h| h.starts_with('[') || h.contains(':')))
        .unwrap_or(false)
}

fn build_mfc_http_client(
    effective_proxy: Option<&str>,
    force_ipv4: bool,
    timeout_secs: u64,
) -> Result<reqwest::Client, String> {
    type MfcClientCache =
        std::sync::Mutex<HashMap<(Option<String>, bool, u64), reqwest::Client>>;
    static CLIENT_CACHE: OnceLock<MfcClientCache> = OnceLock::new();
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
        .user_agent(MFC_UA);
    if force_ipv4 && !is_ipv6_proxy_url(effective_proxy) {
        builder = builder.local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    }
    if let Some(ref proxy_str) = proxy_key {
        let proxy = reqwest::Proxy::all(proxy_str)
            .map_err(|e| format!("Cấu hình Proxy không hợp lệ cho MyFreeCams: {}", e))?;
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    let client = builder
        .build()
        .map_err(|e| format!("Không tạo được HTTP client cho MyFreeCams: {}", e))?;
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 16 {
            guard.clear();
        }
        guard.insert(key, client.clone());
    }
    Ok(client)
}

type CachedMfcConfig = (Option<String>, Instant, MfcServerConfig);

async fn fetch_mfc_server_config(
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> Result<MfcServerConfig, String> {
    static CACHE: OnceLock<RwLock<Option<CachedMfcConfig>>> = OnceLock::new();
    static FETCH_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| RwLock::new(None));
    let proxy_key = effective_proxy
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    {
        let guard = cache.read().await;
        if let Some((ref cached_proxy, fetched_at, ref cfg)) = *guard {
            if *cached_proxy == proxy_key && fetched_at.elapsed() < MFC_CONFIG_TTL {
                return Ok(cfg.clone());
            }
        }
    }

    // Single-flight guard prevents thundering herd when TTL expires across 16+ MFC channels.
    let _fetch_guard = FETCH_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    {
        let guard = cache.read().await;
        if let Some((ref cached_proxy, fetched_at, ref cfg)) = *guard {
            if *cached_proxy == proxy_key && fetched_at.elapsed() < MFC_CONFIG_TTL {
                return Ok(cfg.clone());
            }
        }
    }

    let client = build_mfc_http_client(effective_proxy, force_ipv4, 8)?;
    let resp = client
        .get(MFC_SERVERCONFIG_URL)
        .header("Referer", "https://www.myfreecams.com/")
        .header("Accept", "application/json, text/javascript, */*; q=0.01")
        .send()
        .await
        .map_err(|e| format!("Không tải được serverconfig.js của MyFreeCams: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!(
            "MyFreeCams serverconfig.js trả về HTTP {}",
            resp.status().as_u16()
        ));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Lỗi đọc serverconfig.js của MyFreeCams: {}", e))?;
    let cfg: MfcServerConfig = serde_json::from_str(&text)
        .map_err(|e| format!("Lỗi phân tích serverconfig.js của MyFreeCams: {}", e))?;

    {
        let mut guard = cache.write().await;
        *guard = Some((proxy_key, Instant::now(), cfg.clone()));
    }
    Ok(cfg)
}

pub(crate) fn percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn parse_mfc_frames(raw: &str) -> Vec<&str> {
    let mut frames = Vec::new();
    let mut pos = 0;
    let bytes = raw.as_bytes();
    while pos + 6 <= bytes.len() {
        let len_slice = &bytes[pos..pos + 6];
        if !len_slice.iter().all(|b| b.is_ascii_digit()) {
            break;
        }
        let Ok(len_str) = std::str::from_utf8(len_slice) else {
            break;
        };
        let Ok(frame_len) = len_str.parse::<usize>() else {
            break;
        };
        if frame_len == 0 {
            break;
        }
        let start = pos + 6;
        let mut end = start.saturating_add(frame_len).min(raw.len());
        while end > start && !raw.is_char_boundary(end) {
            end -= 1;
        }
        if end > start {
            frames.push(&raw[start..end]);
        }
        pos = start.saturating_add(frame_len);
    }
    frames
}

pub(crate) fn parse_mfc_lookup_payload(decoded_json: &str) -> Result<MfcModelInfo, String> {
    let v: Value = serde_json::from_str(decoded_json)
        .map_err(|e| format!("Lỗi đọc JSON lookup MyFreeCams: {}", e))?;
    let uid = v
        .get("uid")
        .and_then(Value::as_u64)
        .filter(|&id| id > 0)
        .ok_or_else(|| "Thiếu uid trong dữ liệu phòng MyFreeCams.".to_string())?;
    let vs = v.get("vs").and_then(Value::as_i64).unwrap_or(127);
    let camserv = v
        .get("u")
        .and_then(|u| u.get("camserv"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let phase = v
        .get("u")
        .and_then(|u| u.get("phase"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();

    let raw_topic = v
        .get("m")
        .and_then(|m| m.get("topic"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let raw_blurb = v
        .get("u")
        .and_then(|u| u.get("blurb"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let topic = raw_topic
        .map(percent_decode_lossy)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| raw_blurb.map(percent_decode_lossy).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
        .map(|s| s.chars().take(160).collect());

    let viewer_count = v.get("m").and_then(|m| m.get("rc")).and_then(Value::as_u64);

    Ok(MfcModelInfo {
        uid,
        vs,
        camserv,
        phase,
        topic,
        viewer_count,
    })
}

pub(crate) fn mfc_model_to_fast_status(info: &MfcModelInfo) -> FastRoomStatus {
    match (info.vs, info.camserv) {
        (0, cs) if cs > 0 => FastRoomStatus::Public,
        (0, 0) | (127, _) => FastRoomStatus::Offline,
        (2, _) => FastRoomStatus::Private("Streamer đang tạm vắng (Away)".to_string()),
        (12, _) => FastRoomStatus::Private("Phòng đang ở chế độ riêng tư (Private)".to_string()),
        (13, _) => FastRoomStatus::Private("Phòng đang Group Show".to_string()),
        (14, _) => FastRoomStatus::Private("Phòng đang Club / VIP Show".to_string()),
        (90, _) => FastRoomStatus::Private("Phòng đang tạm ẩn / không mở cam".to_string()),
        _ => FastRoomStatus::Private("Phòng đang ở chế độ riêng tư / không công khai".to_string()),
    }
}

pub(crate) fn build_mfc_hls_candidates(
    config: &MfcServerConfig,
    uid: u64,
    camserv: u64,
    phase: &str,
) -> Vec<String> {
    let room_id = 100_000_000u64.saturating_add(uid);
    let cs = camserv.to_string();
    let is_wzobs = config.wzobs_servers.contains_key(&cs);
    let mut hosts: Vec<String> = Vec::new();
    for map in [
        &config.wzobs_servers,
        &config.h5video_servers,
        &config.ngvideo_servers,
    ] {
        if let Some(h) = map.get(&cs) {
            let trimmed = h.trim();
            if !trimmed.is_empty() && !hosts.iter().any(|existing| existing == trimmed) {
                hosts.push(trimmed.to_string());
            }
        }
    }
    if hosts.is_empty() && camserv > 500 {
        hosts.push(format!("video{}", camserv - 500));
    }

    let phase_clean = phase.trim();
    let mut out = Vec::new();
    let mut push_unique = |u: String| {
        if !out.contains(&u) {
            out.push(u);
        }
    };

    for host in hosts {
        if !phase_clean.is_empty() {
            push_unique(format!(
                "https://{}.myfreecams.com/NxServer/ngrp:mfc_{}_{}.f4v_cmaf/playlist.m3u8",
                host, phase_clean, room_id
            ));
            push_unique(format!(
                "https://{}.myfreecams.com/NxServer/ngrp:mfc_{}_{}.f4v_mobile/playlist.m3u8",
                host, phase_clean, room_id
            ));
        } else if is_wzobs {
            push_unique(format!(
                "https://{}.myfreecams.com/NxServer/ngrp:mfc_a_{}.f4v_cmaf/playlist.m3u8",
                host, room_id
            ));
            push_unique(format!(
                "https://{}.myfreecams.com/NxServer/ngrp:mfc_a_{}.f4v_mobile/playlist.m3u8",
                host, room_id
            ));
        }
        push_unique(format!(
            "https://{}.myfreecams.com/NxServer/ngrp:mfc_{}.f4v_cmaf/playlist.m3u8",
            host, room_id
        ));
        push_unique(format!(
            "https://{}.myfreecams.com/NxServer/ngrp:mfc_{}.f4v_mobile/playlist.m3u8",
            host, room_id
        ));
    }

    out
}

async fn connect_tcp_direct(
    host: &str,
    port: u16,
    force_ipv4: bool,
) -> Result<TcpStream, String> {
    let addrs = tokio::time::timeout(
        Duration::from_secs(6),
        tokio::net::lookup_host((host, port)),
    )
    .await
    .map_err(|_| format!("Hết thời gian phân giải tên miền {}", host))?
    .map_err(|e| format!("Không phân giải được {}: {}", host, e))?;
    let mut selected: Vec<std::net::SocketAddr> = addrs.collect();
    if force_ipv4 {
        let ipv4: Vec<_> = selected.iter().copied().filter(|a| a.is_ipv4()).collect();
        if !ipv4.is_empty() {
            selected = ipv4;
        }
    }
    let mut last_err = None;
    for addr in selected {
        match tokio::time::timeout(Duration::from_secs(6), TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(e)) => last_err = Some(e.to_string()),
            Err(_) => last_err = Some("Hết thời gian kết nối".to_string()),
        }
    }
    Err(format!(
        "Không kết nối được tới {}:{}: {}",
        host,
        port,
        last_err.unwrap_or_else(|| "không rõ lỗi".to_string())
    ))
}

async fn connect_tcp_via_http_proxy(
    proxy_url: &reqwest::Url,
    target_host: &str,
    target_port: u16,
) -> Result<TcpStream, String> {
    let proxy_host = proxy_url
        .host_str()
        .ok_or_else(|| "Proxy HTTP thiếu tên miền.".to_string())?;
    let proxy_port = proxy_url.port_or_known_default().unwrap_or(8080);
    let mut stream = connect_tcp_direct(proxy_host, proxy_port, false).await?;

    let mut req = format!(
        "CONNECT {0}:{1} HTTP/1.1\r\nHost: {0}:{1}\r\nProxy-Connection: Keep-Alive\r\n",
        target_host, target_port
    );
    if !proxy_url.username().is_empty() {
        let user = percent_decode_lossy(proxy_url.username());
        let pass = proxy_url
            .password()
            .map(percent_decode_lossy)
            .unwrap_or_default();
        let encoded = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", user, pass));
        req.push_str(&format!("Proxy-Authorization: Basic {}\r\n", encoded));
    }
    req.push_str("\r\n");

    tokio::time::timeout(Duration::from_secs(6), async {
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| format!("Lỗi gửi HTTP CONNECT tới proxy: {}", e))?;
        let mut buf = Vec::with_capacity(512);
        let mut byte = [0u8; 1];
        while buf.len() < 8192 {
            let n = stream
                .read(&mut byte)
                .await
                .map_err(|e| format!("Lỗi đọc phản hồi proxy HTTP: {}", e))?;
            if n == 0 {
                return Err("Proxy HTTP đóng kết nối sớm.".to_string());
            }
            buf.push(byte[0]);
            if buf.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        let header = String::from_utf8_lossy(&buf);
        let first_line = header.lines().next().unwrap_or("");
        if !first_line.contains(" 200") {
            return Err(format!("Proxy HTTP từ chối CONNECT: {}", first_line.trim()));
        }
        Ok(stream)
    })
    .await
    .map_err(|_| "Hết thời gian bắt tay HTTP CONNECT qua proxy.".to_string())?
}

async fn connect_tcp_via_socks5(
    proxy_url: &reqwest::Url,
    target_host: &str,
    target_port: u16,
) -> Result<TcpStream, String> {
    let proxy_host = proxy_url
        .host_str()
        .ok_or_else(|| "Proxy SOCKS5 thiếu tên miền.".to_string())?;
    let proxy_port = proxy_url.port_or_known_default().unwrap_or(1080);
    let mut stream = connect_tcp_direct(proxy_host, proxy_port, false).await?;

    let has_auth = !proxy_url.username().is_empty() || proxy_url.password().is_some();
    let user = percent_decode_lossy(proxy_url.username());
    let pass = proxy_url
        .password()
        .map(percent_decode_lossy)
        .unwrap_or_default();

    tokio::time::timeout(Duration::from_secs(6), async {
        // Greeting
        let greeting: &[u8] = if has_auth {
            &[0x05, 0x02, 0x00, 0x02]
        } else {
            &[0x05, 0x01, 0x00]
        };
        stream
            .write_all(greeting)
            .await
            .map_err(|e| format!("Lỗi gửi SOCKS5 greeting: {}", e))?;
        let mut resp = [0u8; 2];
        stream
            .read_exact(&mut resp)
            .await
            .map_err(|e| format!("Lỗi đọc phản hồi SOCKS5: {}", e))?;
        if resp[0] != 0x05 {
            return Err("Phản hồi proxy không phải SOCKS5.".to_string());
        }
        match resp[1] {
            0x00 => {}
            0x02 => {
                let u_bytes = user.as_bytes();
                let p_bytes = pass.as_bytes();
                if u_bytes.len() > 255 || p_bytes.len() > 255 {
                    return Err("Tài khoản/mật khẩu SOCKS5 quá dài.".to_string());
                }
                let mut auth = Vec::with_capacity(3 + u_bytes.len() + p_bytes.len());
                auth.push(0x01);
                auth.push(u_bytes.len() as u8);
                auth.extend_from_slice(u_bytes);
                auth.push(p_bytes.len() as u8);
                auth.extend_from_slice(p_bytes);
                stream
                    .write_all(&auth)
                    .await
                    .map_err(|e| format!("Lỗi gửi xác thực SOCKS5: {}", e))?;
                let mut auth_resp = [0u8; 2];
                stream
                    .read_exact(&mut auth_resp)
                    .await
                    .map_err(|e| format!("Lỗi đọc kết quả xác thực SOCKS5: {}", e))?;
                if auth_resp[1] != 0x00 {
                    return Err("Xác thực SOCKS5 thất bại (407).".to_string());
                }
            }
            _ => return Err("Proxy SOCKS5 không hỗ trợ phương thức xác thực.".to_string()),
        }

        // CONNECT request using domain name ATYP=0x03
        let host_bytes = target_host.as_bytes();
        if host_bytes.len() > 255 {
            return Err("Tên miền đích quá dài cho SOCKS5.".to_string());
        }
        let mut connect_req = Vec::with_capacity(7 + host_bytes.len());
        connect_req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len() as u8]);
        connect_req.extend_from_slice(host_bytes);
        connect_req.extend_from_slice(&target_port.to_be_bytes());
        stream
            .write_all(&connect_req)
            .await
            .map_err(|e| format!("Lỗi gửi lệnh CONNECT SOCKS5: {}", e))?;

        let mut head = [0u8; 4];
        stream
            .read_exact(&mut head)
            .await
            .map_err(|e| format!("Lỗi đọc phản hồi CONNECT SOCKS5: {}", e))?;
        if head[0] != 0x05 || head[1] != 0x00 {
            return Err(format!("Proxy SOCKS5 từ chối kết nối (mã {}).", head[1]));
        }
        match head[3] {
            0x01 => {
                let mut skip = [0u8; 6];
                let _ = stream.read_exact(&mut skip).await;
            }
            0x03 => {
                let mut len = [0u8; 1];
                stream
                    .read_exact(&mut len)
                    .await
                    .map_err(|e| format!("Lỗi đọc độ dài ATYP SOCKS5: {}", e))?;
                let mut skip = vec![0u8; len[0] as usize + 2];
                let _ = stream.read_exact(&mut skip).await;
            }
            0x04 => {
                let mut skip = [0u8; 18];
                let _ = stream.read_exact(&mut skip).await;
            }
            _ => {}
        }
        Ok(stream)
    })
    .await
    .map_err(|_| "Hết thời gian bắt tay SOCKS5 qua proxy.".to_string())?
}

async fn connect_mfc_ws(
    wchat_host: &str,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> Result<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>,
    String,
> {
    let target_host = format!("{}.myfreecams.com", wchat_host);
    let tcp = if let Some(proxy_str) = effective_proxy.map(str::trim).filter(|s| !s.is_empty()) {
        let proxy_url = reqwest::Url::parse(proxy_str)
            .map_err(|e| format!("URL Proxy không hợp lệ: {}", e))?;
        match proxy_url.scheme().to_ascii_lowercase().as_str() {
            "http" | "https" => connect_tcp_via_http_proxy(&proxy_url, &target_host, 443).await?,
            "socks5" | "socks5h" => connect_tcp_via_socks5(&proxy_url, &target_host, 443).await?,
            other => {
                return Err(format!(
                    "Giao thức proxy '{}' chưa được hỗ trợ cho kết nối WebSocket MyFreeCams.",
                    other
                ))
            }
        }
    } else {
        connect_tcp_direct(&target_host, 443, force_ipv4).await?
    };

    let ws_url = format!("wss://{}:443/fcsl", target_host);
    let mut request = ws_url
        .into_client_request()
        .map_err(|e| format!("Lỗi tạo request WebSocket MyFreeCams: {}", e))?;
    request.headers_mut().insert(
        "Origin",
        HeaderValue::from_static("https://www.myfreecams.com"),
    );
    request
        .headers_mut()
        .insert("User-Agent", HeaderValue::from_static(MFC_UA));

    let (ws_stream, _) = tokio::time::timeout(
        Duration::from_secs(7),
        tokio_tungstenite::client_async_tls_with_config(request, tcp, None, None),
    )
    .await
    .map_err(|_| format!("Hết thời gian bắt tay WSS tới {}", target_host))?
    .map_err(|e| format!("Lỗi bắt tay WSS tới {}: {}", target_host, e))?;

    Ok(ws_stream)
}

fn pick_wchat_hosts(config: &MfcServerConfig) -> Vec<String> {
    let mut pool: Vec<String> = config.websocket_servers.keys().cloned().collect();
    if pool.is_empty() {
        pool = config.chat_servers.clone();
    }
    pool.shuffle(&mut rand::thread_rng());
    pool.truncate(2);
    if pool.is_empty() {
        pool.push("wchat10".to_string());
    }
    pool
}

async fn lookup_mfc_model(
    username: &str,
    config: &MfcServerConfig,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> Result<MfcLookupOutcome, String> {
    let hosts = pick_wchat_hosts(config);
    let mut last_err = None;
    for host in hosts {
        match lookup_mfc_model_on_host(username, &host, effective_proxy, force_ipv4).await {
            Ok(outcome) => return Ok(outcome),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| "Không tra cứu được trạng thái phòng MyFreeCams.".to_string()))
}

async fn lookup_mfc_model_on_host(
    username: &str,
    wchat_host: &str,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> Result<MfcLookupOutcome, String> {
    let mut ws = connect_mfc_ws(wchat_host, effective_proxy, force_ipv4).await?;
    tokio::time::timeout(
        Duration::from_secs(5),
        ws.send(Message::Text("fcsws_20180422\n\0".to_string())),
    )
    .await
    .map_err(|_| "Hết thời gian gửi handshake MFC.".to_string())?
    .map_err(|e| format!("Lỗi gửi handshake MFC: {}", e))?;
    tokio::time::timeout(
        Duration::from_secs(5),
        ws.send(Message::Text("1 0 0 20071025 0 1/guest:guest\n\0".to_string())),
    )
    .await
    .map_err(|_| "Hết thời gian gửi login guest MFC.".to_string())?
    .map_err(|e| format!("Lỗi gửi login guest MFC: {}", e))?;

    let mut sent_lookup = false;
    let res = tokio::time::timeout(Duration::from_secs(8), async {
        while let Some(msg) = ws.next().await {
            let text = match msg {
                Ok(Message::Text(t)) => t,
                Ok(Message::Binary(b)) => String::from_utf8_lossy(&b).into_owned(),
                Ok(Message::Ping(p)) => {
                    let _ = ws.send(Message::Pong(p)).await;
                    continue;
                }
                Ok(Message::Close(_)) => break,
                Ok(_) => continue,
                Err(e) => return Err(format!("Lỗi đọc WebSocket MyFreeCams: {}", e)),
            };

            for frame in parse_mfc_frames(&text) {
                let mut iter = frame.splitn(6, ' ');
                let ftype_str = iter.next().unwrap_or("");
                let _arg_from = iter.next().unwrap_or("");
                let arg_to = iter.next().unwrap_or("");
                let _arg1 = iter.next().unwrap_or("");
                let arg2 = iter.next().unwrap_or("");
                let payload_raw = iter.next().unwrap_or("");

                if ftype_str == "1" && !sent_lookup {
                    let sid = arg_to.trim();
                    if !sid.is_empty() && sid != "0" {
                        sent_lookup = true;
                        let cmd = format!("10 {} 0 200 0 {}\n\0", sid, username);
                        ws.send(Message::Text(cmd))
                            .await
                            .map_err(|e| format!("Lỗi gửi tra cứu username MFC: {}", e))?;
                    }
                } else if ftype_str == "10" {
                    let decoded = percent_decode_lossy(payload_raw.trim_end_matches('\0'));
                    if arg2 == "1" || !decoded.trim_start().starts_with('{') {
                        return Ok(MfcLookupOutcome::Offline);
                    }
                    let info = parse_mfc_lookup_payload(decoded.trim())?;
                    return Ok(MfcLookupOutcome::Found(info));
                }
            }
        }
        Err("Kết nối WebSocket MyFreeCams đóng trước khi nhận kết quả.".to_string())
    })
    .await;

    let _ = tokio::time::timeout(Duration::from_secs(3), ws.close(None)).await;
    match res {
        Ok(inner) => inner,
        Err(_) => Err("Hết thời gian chờ phản hồi trạng thái từ MyFreeCams.".to_string()),
    }
}

fn extract_mfc_username(channel: &Channel) -> Option<String> {
    if let Ok(parsed) = crate::platform::parse_channel_url(&channel.url) {
        if parsed.platform == crate::models::Platform::MyFreeCams
            && !parsed.streamer_slug.trim().is_empty()
        {
            return Some(parsed.streamer_slug);
        }
    }
    if let Ok(parsed) = reqwest::Url::parse(&channel.url) {
        if let Some(frag) = parsed.fragment() {
            let clean = frag
                .trim()
                .trim_start_matches(['/', '!'])
                .split(['?', '/', '#'])
                .next()
                .unwrap_or("")
                .trim();
            if !clean.is_empty() {
                return Some(clean.to_string());
            }
        }
    }
    let slug = channel.streamer_slug.trim();
    if !slug.is_empty() {
        Some(slug.to_string())
    } else {
        None
    }
}

const MFC_MODEL_CACHE_TTL: Duration = Duration::from_secs(15);

fn model_info_cache() -> &'static std::sync::Mutex<HashMap<String, (Instant, MfcModelInfo)>> {
    static CACHE: OnceLock<std::sync::Mutex<HashMap<String, (Instant, MfcModelInfo)>>> =
        OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn cache_mfc_model(username: &str, info: &MfcModelInfo) {
    if let Ok(mut guard) = model_info_cache().lock() {
        if guard.len() >= 256 {
            guard.retain(|_, (ts, _)| ts.elapsed() < MFC_MODEL_CACHE_TTL);
        }
        guard.insert(username.to_ascii_lowercase(), (Instant::now(), info.clone()));
    }
}

fn take_fresh_cached_mfc_model(username: &str) -> Option<MfcModelInfo> {
    let mut guard = model_info_cache().lock().ok()?;
    let key = username.to_ascii_lowercase();
    if let Some((ts, info)) = guard.remove(&key) {
        if ts.elapsed() < MFC_MODEL_CACHE_TTL {
            return Some(info);
        }
    }
    None
}

pub async fn check_mfc_room_status_fast(
    username: &str,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> FastRoomStatus {
    let Ok(cfg) = fetch_mfc_server_config(effective_proxy, force_ipv4).await else {
        return FastRoomStatus::Unknown;
    };
    match lookup_mfc_model(username, &cfg, effective_proxy, force_ipv4).await {
        Ok(MfcLookupOutcome::Offline) => FastRoomStatus::Offline,
        Ok(MfcLookupOutcome::Found(info)) => {
            let status = mfc_model_to_fast_status(&info);
            if status == FastRoomStatus::Public {
                // Cache fresh Public room info so immediate probe_myfreecams_native skips a 2nd WS handshake.
                cache_mfc_model(username, &info);
            }
            status
        }
        Err(_) => FastRoomStatus::Unknown,
    }
}

pub async fn probe_myfreecams_native(
    channel: &Channel,
    max_height: u32,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> ProbeResult {
    let Some(username) = extract_mfc_username(channel) else {
        return ProbeResult::Error(
            "URL MyFreeCams không hợp lệ hoặc thiếu tên streamer.".to_string(),
        );
    };

    let config = match fetch_mfc_server_config(effective_proxy, force_ipv4).await {
        Ok(c) => c,
        Err(e) => return ProbeResult::Error(e),
    };

    let info = if let Some(cached) = take_fresh_cached_mfc_model(&username) {
        cached
    } else {
        match lookup_mfc_model(&username, &config, effective_proxy, force_ipv4).await {
            Ok(MfcLookupOutcome::Offline) => return ProbeResult::Offline,
            Ok(MfcLookupOutcome::Found(info)) => info,
            Err(e) => return ProbeResult::Error(e),
        }
    };

    match mfc_model_to_fast_status(&info) {
        FastRoomStatus::Offline => return ProbeResult::Offline,
        FastRoomStatus::Private(reason) => return ProbeResult::AwayOrPrivate(reason),
        FastRoomStatus::Unknown => return ProbeResult::Offline,
        FastRoomStatus::Public => {}
    }

    let candidates = build_mfc_hls_candidates(&config, info.uid, info.camserv, &info.phase);
    if candidates.is_empty() {
        return ProbeResult::Offline;
    }

    let client = match build_mfc_http_client(effective_proxy, force_ipv4, 8) {
        Ok(c) => c,
        Err(e) => return ProbeResult::Error(e),
    };

    let mut saw_network_or_http_error = false;
    for candidate_url in candidates {
        let resp = match client
            .get(&candidate_url)
            .header("Origin", "https://www.myfreecams.com")
            .header("Referer", "https://www.myfreecams.com/")
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => {
                saw_network_or_http_error = true;
                continue;
            }
        };
        if !resp.status().is_success() {
            if resp.status().is_server_error()
                || resp.status() == reqwest::StatusCode::FORBIDDEN
                || resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS
            {
                saw_network_or_http_error = true;
            }
            continue;
        }
        let final_candidate_url = resp.url().to_string();
        let body = match resp.text().await {
            Ok(b) => b,
            Err(_) => {
                saw_network_or_http_error = true;
                continue;
            }
        };
        if !body.contains("#EXTM3U") {
            continue;
        }

        let (stream_url, chosen_height) =
            match crate::resolver::parse_hls_master_variant(&final_candidate_url, &body, max_height)
            {
                Some((variant_url, h)) => (variant_url, h),
                None => (final_candidate_url, None),
            };

        let mut headers = HashMap::new();
        headers.insert("User-Agent".to_string(), MFC_UA.to_string());
        headers.insert(
            "Origin".to_string(),
            "https://www.myfreecams.com".to_string(),
        );
        headers.insert(
            "Referer".to_string(),
            "https://www.myfreecams.com/".to_string(),
        );

        return ProbeResult::Live(ResolvedStream {
            stream_url,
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
            stream_title: info.topic,
            viewer_count: info.viewer_count,
            category: None,
        });
    }

    if saw_network_or_http_error {
        ProbeResult::Error(
            "Phòng MyFreeCams đang Public nhưng không tải được playlist HLS (403/5xx/timeout)."
                .to_string(),
        )
    } else {
        ProbeResult::Offline
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decode_handles_nested_utf8_and_invalid_escapes() {
        assert_eq!(percent_decode_lossy("hello%20world%21"), "hello world!");
        assert_eq!(percent_decode_lossy("bad%ZZescape%2"), "bad%ZZescape%2");
        let twice = "%7B%22topic%22%3A%22hi%2520there%22%7D";
        let once = percent_decode_lossy(twice);
        assert_eq!(once, r#"{"topic":"hi%20there"}"#);
    }

    #[test]
    fn parses_mfc_length_prefixed_frames() {
        let f1 = "1 0 570532465 0 0 Guest16130";
        let f2 = "10 0 570532465 200 1 test";
        let raw = format!("{:06}{}{:06}{}", f1.len(), f1, f2.len(), f2);
        let parsed = parse_mfc_frames(&raw);
        assert_eq!(parsed, vec![f1, f2]);
    }

    #[test]
    fn parses_mfc_lookup_payload_and_double_decoded_topic() {
        let decoded = r#"{"lv":4,"nm":"NatalyThorn88","pid":1,"sid":569913519,"uid":36157194,"vs":0,"u":{"camserv":1387,"phase":"a","blurb":"Fallback%20blurb"},"m":{"rc":42,"topic":"Show%20now%20%7C%20100%25%20fun"}}"#;
        let info = parse_mfc_lookup_payload(decoded).unwrap();
        assert_eq!(info.uid, 36157194);
        assert_eq!(info.vs, 0);
        assert_eq!(info.camserv, 1387);
        assert_eq!(info.phase, "a");
        assert_eq!(info.topic.as_deref(), Some("Show now | 100% fun"));
        assert_eq!(info.viewer_count, Some(42));
    }

    #[test]
    fn maps_mfc_video_states_accurately() {
        let base = MfcModelInfo {
            uid: 1,
            vs: 0,
            camserv: 1387,
            phase: String::new(),
            topic: None,
            viewer_count: None,
        };
        assert_eq!(mfc_model_to_fast_status(&base), FastRoomStatus::Public);
        assert_eq!(
            mfc_model_to_fast_status(&MfcModelInfo { camserv: 0, ..base.clone() }),
            FastRoomStatus::Offline
        );
        assert_eq!(
            mfc_model_to_fast_status(&MfcModelInfo { vs: 127, ..base.clone() }),
            FastRoomStatus::Offline
        );
        assert!(matches!(
            mfc_model_to_fast_status(&MfcModelInfo { vs: 2, ..base.clone() }),
            FastRoomStatus::Private(s) if s.contains("Away")
        ));
        assert!(matches!(
            mfc_model_to_fast_status(&MfcModelInfo { vs: 12, ..base.clone() }),
            FastRoomStatus::Private(s) if s.contains("Private")
        ));
        assert!(matches!(
            mfc_model_to_fast_status(&MfcModelInfo { vs: 13, ..base.clone() }),
            FastRoomStatus::Private(s) if s.contains("Group")
        ));
        assert!(matches!(
            mfc_model_to_fast_status(&MfcModelInfo { vs: 14, ..base.clone() }),
            FastRoomStatus::Private(s) if s.contains("Club")
        ));
        assert!(matches!(
            mfc_model_to_fast_status(&MfcModelInfo { vs: 90, ..base }),
            FastRoomStatus::Private(s) if s.contains("tạm ẩn")
        ));
    }

    #[test]
    fn builds_live_verified_mfc_hls_candidates() {
        let mut cfg = MfcServerConfig::default();
        cfg.h5video_servers.insert("1387".to_string(), "video887".to_string());
        cfg.wzobs_servers.insert("1876".to_string(), "video1176".to_string());

        let h5_urls = build_mfc_hls_candidates(&cfg, 36_157_194, 1387, "");
        assert_eq!(
            h5_urls[0],
            "https://video887.myfreecams.com/NxServer/ngrp:mfc_136157194.f4v_cmaf/playlist.m3u8"
        );
        assert!(h5_urls.iter().any(|u| u.ends_with(".f4v_mobile/playlist.m3u8")));

        let wz_urls = build_mfc_hls_candidates(&cfg, 46_564_555, 1876, "a");
        assert_eq!(
            wz_urls[0],
            "https://video1176.myfreecams.com/NxServer/ngrp:mfc_a_146564555.f4v_cmaf/playlist.m3u8"
        );
        assert!(wz_urls
            .iter()
            .any(|u| u.contains("ngrp:mfc_a_146564555.f4v_mobile/playlist.m3u8")));

        // Wzobs without explicit phase still tries mfc_a_ first
        let wz_no_phase = build_mfc_hls_candidates(&cfg, 46_564_555, 1876, "");
        assert_eq!(
            wz_no_phase[0],
            "https://video1176.myfreecams.com/NxServer/ngrp:mfc_a_146564555.f4v_cmaf/playlist.m3u8"
        );
    }

    #[test]
    fn extracts_mfc_username_from_room_and_hash_urls() {
        let make_channel = |url: &str, slug: &str| Channel {
            id: "test-id".to_string(),
            url: url.to_string(),
            platform: crate::models::Platform::MyFreeCams,
            streamer_slug: slug.to_string(),
            display_name: "Test".to_string(),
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
        };

        let ch_room = make_channel("https://app.myfreecams.com/room/aidadeverdi", "room");
        assert_eq!(extract_mfc_username(&ch_room).as_deref(), Some("aidadeverdi"));

        let ch_hash = make_channel("https://www.myfreecams.com/#aidadeverdi", "other");
        assert_eq!(extract_mfc_username(&ch_hash).as_deref(), Some("aidadeverdi"));
    }
}
