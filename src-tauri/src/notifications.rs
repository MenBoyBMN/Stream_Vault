use crate::models::{
    AppSettings, ChannelStatus, NotificationEventsConfig, NotificationSettings, Platform,
};
use crate::monitor::AppCore;
use crate::security::RwLockExt;
use crate::tools::format_bytes_gb;
use chrono::Utc;
use serde_json::{json, Value};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::AppHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationEventKind {
    LiveDetected,
    RecordingStarted,
    RecordingFinished,
    AutoSplitPart,
    AutoPruned,
    AuthExpired,
    StorageFull,
    DiskFull,
    Error,
}

impl NotificationEventKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            NotificationEventKind::LiveDetected => "liveDetected",
            NotificationEventKind::RecordingStarted => "recordingStarted",
            NotificationEventKind::RecordingFinished => "recordingFinished",
            NotificationEventKind::AutoSplitPart => "autoSplitPart",
            NotificationEventKind::AutoPruned => "autoPruned",
            NotificationEventKind::AuthExpired => "authExpired",
            NotificationEventKind::StorageFull => "storageFull",
            NotificationEventKind::DiskFull => "diskFull",
            NotificationEventKind::Error => "error",
        }
    }

    pub fn is_enabled(&self, events: &NotificationEventsConfig) -> bool {
        match self {
            NotificationEventKind::LiveDetected => events.live_detected,
            NotificationEventKind::RecordingStarted => events.recording_started,
            NotificationEventKind::RecordingFinished => events.recording_finished,
            NotificationEventKind::AutoSplitPart => events.auto_split_part,
            NotificationEventKind::AutoPruned => events.auto_pruned,
            NotificationEventKind::AuthExpired => events.auth_expired,
            NotificationEventKind::StorageFull | NotificationEventKind::DiskFull => {
                events.storage_or_disk_full
            }
            NotificationEventKind::Error => events.errors,
        }
    }

    pub fn discord_color(&self) -> u32 {
        match self {
            NotificationEventKind::LiveDetected => 0xF59E0B, // amber
            NotificationEventKind::RecordingStarted => 0xEF4444, // red/rec
            NotificationEventKind::RecordingFinished => 0x10B981, // emerald
            NotificationEventKind::AutoSplitPart => 0x3B82F6, // blue
            NotificationEventKind::AutoPruned => 0x8B5CF6, // violet
            NotificationEventKind::AuthExpired => 0xF97316, // orange
            NotificationEventKind::StorageFull | NotificationEventKind::DiskFull => 0xDC2626,
            NotificationEventKind::Error => 0xE11D48,
        }
    }

    pub fn emoji(&self) -> &'static str {
        match self {
            NotificationEventKind::LiveDetected => "🟡",
            NotificationEventKind::RecordingStarted => "🔴",
            NotificationEventKind::RecordingFinished => "✅",
            NotificationEventKind::AutoSplitPart => "✂️",
            NotificationEventKind::AutoPruned => "🧹",
            NotificationEventKind::AuthExpired => "🔑",
            NotificationEventKind::StorageFull | NotificationEventKind::DiskFull => "💾",
            NotificationEventKind::Error => "⚠️",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationActionMode {
    None,
    Approval { channel_id: String },
    ActiveRecording { channel_id: String },
}

#[derive(Debug, Clone)]
pub struct NotificationPayload {
    pub kind: NotificationEventKind,
    pub channel_id: Option<String>,
    pub channel_name: String,
    pub platform: Option<Platform>,
    pub is_adult: bool,
    pub headline: String,
    pub body: String,
    pub stream_title: Option<String>,
    pub resolution: Option<String>,
    pub duration_secs: Option<u64>,
    pub file_size_bytes: Option<u64>,
    pub snapshot_path: Option<PathBuf>,
    pub snapshot_fallback_path: Option<PathBuf>,
    pub snapshot_wait_secs: u64,
    pub actions: NotificationActionMode,
}

const MAX_NOTIFICATION_PHOTO_BYTES: u64 = 9 * 1024 * 1024; // 9 MiB safe below Telegram 10MB & Discord limits

pub(crate) enum PhotoAttachment<'a> {
    File(&'a Path),
    Bytes {
        bytes: &'a [u8],
        filename: &'static str,
        mime: &'static str,
    },
}

pub(crate) fn image_mime_and_filename(path: &Path) -> (&'static str, &'static str) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => ("image/png", "snapshot.png"),
        "webp" => ("image/webp", "snapshot.webp"),
        _ => ("image/jpeg", "snapshot.jpg"),
    }
}

fn is_valid_photo_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.len() > 0 && m.len() <= MAX_NOTIFICATION_PHOTO_BYTES)
        .unwrap_or(false)
}

async fn read_photo_attachment(
    attachment: Option<PhotoAttachment<'_>>,
) -> Option<(Vec<u8>, &'static str, &'static str)> {
    match attachment? {
        PhotoAttachment::Bytes {
            bytes,
            filename,
            mime,
        } => {
            if bytes.is_empty() || bytes.len() as u64 > MAX_NOTIFICATION_PHOTO_BYTES {
                None
            } else {
                Some((bytes.to_vec(), filename, mime))
            }
        }
        PhotoAttachment::File(path) => {
            let meta = tokio::fs::metadata(path).await.ok()?;
            if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_NOTIFICATION_PHOTO_BYTES {
                return None;
            }
            let bytes = tokio::fs::read(path).await.ok()?;
            if bytes.is_empty() {
                return None;
            }
            let (mime, filename) = image_mime_and_filename(path);
            Some((bytes, filename, mime))
        }
    }
}

pub fn snapshots_allowed_by_privacy(is_adult: bool, settings: &AppSettings) -> bool {
    let privacy = &settings.notifications.privacy;
    let masked = privacy.mask_details.unwrap_or(settings.alert_mask_details);
    if masked {
        return false;
    }
    if is_adult {
        privacy.attach_snapshot_adult
    } else {
        privacy.attach_snapshot_normal
    }
}

pub(crate) fn is_stale_telegram_update(msg_unix_date: Option<i64>, startup_unix_ts: i64) -> bool {
    match msg_unix_date {
        Some(ts) => ts < startup_unix_ts.saturating_sub(30),
        None => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TelegramCallbackAction {
    Approve,
    Decline,
    Stop,
}

pub fn parse_telegram_callback_data(data: &str) -> Option<(TelegramCallbackAction, String)> {
    let trimmed = data.trim();
    if let Some(id) = trimmed.strip_prefix("ap:") {
        if !id.is_empty() && id.len() <= 60 {
            return Some((TelegramCallbackAction::Approve, id.to_string()));
        }
    }
    if let Some(id) = trimmed.strip_prefix("dc:") {
        if !id.is_empty() && id.len() <= 60 {
            return Some((TelegramCallbackAction::Decline, id.to_string()));
        }
    }
    if let Some(id) = trimmed.strip_prefix("st:") {
        if !id.is_empty() && id.len() <= 60 {
            return Some((TelegramCallbackAction::Stop, id.to_string()));
        }
    }
    None
}

pub fn is_authorized_chat(incoming_chat_id: i64, configured_chat_id: &str) -> bool {
    let expected = configured_chat_id.trim();
    if expected.is_empty() {
        return false;
    }
    expected
        .parse::<i64>()
        .map(|id| id == incoming_chat_id)
        .unwrap_or(false)
}

pub fn validate_telegram_token(token: &str) -> Result<(), String> {
    let t = token.trim();
    if t.is_empty() {
        return Err("Chưa nhập Telegram Bot Token.".to_string());
    }
    let Some((digits, secret)) = t.split_once(':') else {
        return Err("Telegram Bot Token không hợp lệ (cần dạng 123456:ABC...).".to_string());
    };
    if digits.is_empty()
        || !digits.chars().all(|c| c.is_ascii_digit())
        || secret.len() < 15
        || !secret
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err("Định dạng Telegram Bot Token không hợp lệ.".to_string());
    }
    Ok(())
}

pub fn validate_discord_webhook_url(url: &str) -> Result<reqwest::Url, String> {
    let trimmed = url.trim();
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|_| "Discord Webhook URL không hợp lệ.".to_string())?;
    if parsed.scheme() != "https" {
        return Err("Discord Webhook URL phải dùng https://.".to_string());
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let is_discord_host = host == "discord.com"
        || host.ends_with(".discord.com")
        || host == "discordapp.com"
        || host.ends_with(".discordapp.com");
    if !is_discord_host || !parsed.path().contains("/webhooks/") {
        return Err("URL không phải Discord Webhook hợp lệ.".to_string());
    }
    Ok(parsed)
}

pub fn validate_custom_webhook_url(url: &str) -> Result<reqwest::Url, String> {
    crate::security::is_public_http_url(url.trim())
        .map_err(|e| format!("Custom Webhook URL bị từ chối: {}", e))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPrivacy {
    pub masked: bool,
    pub channel_label: String,
    pub platform_label: Option<String>,
    pub stream_title: Option<String>,
    pub attach_snapshot: bool,
}

pub fn apply_privacy_rules(
    payload: &NotificationPayload,
    settings: &AppSettings,
) -> ResolvedPrivacy {
    let privacy = &settings.notifications.privacy;
    let masked = privacy.mask_details.unwrap_or(settings.alert_mask_details);
    let has_valid_snapshot = payload
        .snapshot_path
        .as_ref()
        .map(|p| p.is_file())
        .unwrap_or(false);
    let allow_snapshot_for_type = if payload.is_adult {
        privacy.attach_snapshot_adult
    } else {
        privacy.attach_snapshot_normal
    };
    let attach_snapshot = !masked && has_valid_snapshot && allow_snapshot_for_type;

    if masked {
        ResolvedPrivacy {
            masked: true,
            channel_label: "Kênh được theo dõi".to_string(),
            platform_label: None,
            stream_title: None,
            attach_snapshot: false,
        }
    } else {
        ResolvedPrivacy {
            masked: false,
            channel_label: payload.channel_name.clone(),
            platform_label: payload.platform.map(|p| p.as_str().to_string()),
            stream_title: payload.stream_title.clone(),
            attach_snapshot,
        }
    }
}

fn format_duration_compact(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{:02}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

fn format_size_compact(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    if bytes as f64 >= GIB {
        format!("{:.2} GB", bytes as f64 / GIB)
    } else if bytes as f64 >= MIB {
        format!("{:.1} MB", bytes as f64 / MIB)
    } else {
        format!("{} KB", bytes / 1024)
    }
}

fn build_text_summary(payload: &NotificationPayload, priv_res: &ResolvedPrivacy) -> String {
    let mut lines = Vec::new();
    lines.push(format!("{} {}", payload.kind.emoji(), payload.headline));
    if !priv_res.channel_label.is_empty() {
        let plat_part = priv_res
            .platform_label
            .as_deref()
            .map(|p| format!(" [{}]", p))
            .unwrap_or_default();
        lines.push(format!("Kênh: {}{}", priv_res.channel_label, plat_part));
    }
    if let Some(ref title) = priv_res.stream_title {
        if !title.trim().is_empty() {
            lines.push(format!("Tiêu đề: {}", title.trim()));
        }
    }
    let mut meta_parts = Vec::new();
    if let Some(ref res) = payload.resolution {
        meta_parts.push(res.clone());
    }
    if let Some(dur) = payload.duration_secs {
        meta_parts.push(format_duration_compact(dur));
    }
    if let Some(sz) = payload.file_size_bytes {
        meta_parts.push(format_size_compact(sz));
    }
    if !meta_parts.is_empty() {
        lines.push(format!("Thông tin: {}", meta_parts.join(" • ")));
    }
    if !payload.body.trim().is_empty() {
        lines.push(payload.body.trim().to_string());
    }
    lines.join("\n")
}

fn build_http_client(
    proxy_url: Option<&str>,
    use_system_proxy: bool,
    force_ipv4: bool,
    timeout_secs: u64,
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .use_native_tls()
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(timeout_secs));
    if force_ipv4 && !crate::tools::is_ipv6_proxy_url(proxy_url) {
        builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    }
    if let Some(p) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        let proxy = reqwest::Proxy::all(p)
            .map_err(|e| format!("Proxy thông báo không hợp lệ: {}", e))?;
        builder = builder.proxy(proxy);
    } else if !use_system_proxy {
        builder = builder.no_proxy();
    }
    builder.build().map_err(|e| e.to_string())
}

fn get_pooled_no_redirect_http_client(
    proxy_url: Option<&str>,
    use_system_proxy: bool,
    force_ipv4: bool,
    timeout_secs: u64,
) -> Result<reqwest::Client, String> {
    type Pool = std::sync::Mutex<std::collections::HashMap<(Option<String>, bool, bool, u64), reqwest::Client>>;
    static POOL: std::sync::OnceLock<Pool> = std::sync::OnceLock::new();
    let trimmed = proxy_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let key = (trimmed.clone(), use_system_proxy, force_ipv4, timeout_secs);
    let pool = POOL.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(guard) = pool.lock() {
        if let Some(c) = guard.get(&key) {
            return Ok(c.clone());
        }
    }
    let mut builder = reqwest::Client::builder()
        .use_native_tls()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("StreamVault/1.0")
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(timeout_secs));
    if force_ipv4 && !crate::tools::is_ipv6_proxy_url(proxy_url) {
        builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    }
    if let Some(ref p) = trimmed {
        let proxy = reqwest::Proxy::all(p)
            .map_err(|e| format!("Proxy thông báo không hợp lệ: {}", e))?;
        builder = builder.proxy(proxy);
    } else if !use_system_proxy {
        builder = builder.no_proxy();
    }
    let client = builder.build().map_err(|e| format!("Không tạo được HTTP client cho webhook: {}", e))?;
    if let Ok(mut guard) = pool.lock() {
        if guard.len() >= 16 {
            guard.clear();
        }
        guard.insert(key, client.clone());
    }
    Ok(client)
}

fn resolve_notification_proxy(settings: &AppSettings) -> Option<String> {
    if let Some(p) = settings
        .global_proxy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(p.to_string());
    }
    if settings.use_system_proxy {
        return crate::tools::detect_system_proxy();
    }
    None
}

fn build_telegram_inline_keyboard(actions: &NotificationActionMode) -> Option<Value> {
    match actions {
        NotificationActionMode::None => None,
        NotificationActionMode::Approval { channel_id } => Some(json!({
            "inline_keyboard": [[
                { "text": "✅ Ghi hình", "callback_data": format!("ap:{}", channel_id) },
                { "text": "❌ Bỏ qua", "callback_data": format!("dc:{}", channel_id) }
            ]]
        })),
        NotificationActionMode::ActiveRecording { channel_id } => Some(json!({
            "inline_keyboard": [[
                { "text": "⏹ Dừng ghi", "callback_data": format!("st:{}", channel_id) }
            ]]
        })),
    }
}

async fn send_telegram(
    client: &reqwest::Client,
    token: &str,
    chat_id: &str,
    text: &str,
    reply_markup: Option<Value>,
    attachment: Option<PhotoAttachment<'_>>,
) -> Result<(), String> {
    validate_telegram_token(token)?;
    let chat_id_trim = chat_id.trim();
    if chat_id_trim.is_empty() {
        return Err("Chưa nhập Telegram Chat ID.".to_string());
    }

    if let Some((bytes, filename, mime)) = read_photo_attachment(attachment).await {
        let url = format!("https://api.telegram.org/bot{}/sendPhoto", token.trim());
        match reqwest::multipart::Part::bytes(bytes)
            .file_name(filename)
            .mime_str(mime)
        {
            Ok(file_part) => {
                let mut form = reqwest::multipart::Form::new()
                    .text("chat_id", chat_id_trim.to_string())
                    .text("caption", text.chars().take(1000).collect::<String>())
                    .part("photo", file_part);
                if let Some(ref rm) = reply_markup {
                    form = form.text("reply_markup", rm.to_string());
                }
                match client.post(&url).multipart(form).send().await {
                    Ok(resp) if resp.status().is_success() => return Ok(()),
                    Ok(resp) => {
                        let status = resp.status();
                        let body = resp.text().await.unwrap_or_default();
                        crate::logger::warn(&format!(
                            "Telegram sendPhoto failed ({}) — falling back to sendMessage: {}",
                            status,
                            body.chars().take(160).collect::<String>()
                        ));
                    }
                    Err(e) => {
                        crate::logger::warn(&format!(
                            "Telegram sendPhoto network error — falling back to sendMessage: {}",
                            e
                        ));
                    }
                }
            }
            Err(e) => {
                crate::logger::warn(&format!(
                    "Invalid Telegram photo MIME ({}) — falling back to sendMessage: {}",
                    mime, e
                ));
            }
        }
    }

    let url = format!("https://api.telegram.org/bot{}/sendMessage", token.trim());
    let mut payload = json!({
        "chat_id": chat_id_trim,
        "text": text,
        "disable_web_page_preview": true,
    });
    if let Some(rm) = reply_markup {
        payload["reply_markup"] = rm;
    }
    let resp = client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Lỗi gửi tin nhắn Telegram: {}", e))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Telegram trả lỗi {} — {}", status, body.chars().take(200).collect::<String>()));
    }
    Ok(())
}

async fn send_discord(
    client: &reqwest::Client,
    webhook_url: &str,
    payload: &NotificationPayload,
    priv_res: &ResolvedPrivacy,
    attachment: Option<PhotoAttachment<'_>>,
) -> Result<(), String> {
    let parsed_url = validate_discord_webhook_url(webhook_url)?;
    let mut fields = Vec::new();
    if !priv_res.channel_label.is_empty() {
        let val = match &priv_res.platform_label {
            Some(p) => format!("{} ({})", priv_res.channel_label, p),
            None => priv_res.channel_label.clone(),
        };
        fields.push(json!({ "name": "Kênh", "value": val, "inline": true }));
    }
    if let Some(ref res) = payload.resolution {
        fields.push(json!({ "name": "Độ phân giải", "value": res, "inline": true }));
    }
    if let Some(dur) = payload.duration_secs {
        fields.push(json!({ "name": "Thời lượng", "value": format_duration_compact(dur), "inline": true }));
    }
    if let Some(sz) = payload.file_size_bytes {
        fields.push(json!({ "name": "Dung lượng", "value": format_size_compact(sz), "inline": true }));
    }
    if let Some(ref st) = priv_res.stream_title {
        if !st.trim().is_empty() {
            fields.push(json!({ "name": "Tiêu đề live", "value": st.chars().take(250).collect::<String>(), "inline": false }));
        }
    }

    let base_embed = json!({
        "title": format!("{} {}", payload.kind.emoji(), payload.headline),
        "description": payload.body,
        "color": payload.kind.discord_color(),
        "fields": fields,
        "timestamp": Utc::now().to_rfc3339(),
        "footer": { "text": "StreamVault" }
    });

    if let Some((bytes, filename, mime)) = read_photo_attachment(attachment).await {
        let mut embed_with_img = base_embed.clone();
        embed_with_img["image"] = json!({ "url": format!("attachment://{}", filename) });
        let body_json = json!({ "embeds": [embed_with_img] }).to_string();
        if let Ok(part) = reqwest::multipart::Part::bytes(bytes)
            .file_name(filename)
            .mime_str(mime)
        {
            let form = reqwest::multipart::Form::new()
                .text("payload_json", body_json)
                .part("files[0]", part);
            match client.post(parsed_url.clone()).multipart(form).send().await {
                Ok(resp) if resp.status().is_success() => return Ok(()),
                Ok(resp) => {
                    crate::logger::warn(&format!(
                        "Discord multipart image failed (HTTP {}) — falling back to plain embed",
                        resp.status()
                    ));
                }
                Err(e) => {
                    crate::logger::warn(&format!(
                        "Discord multipart image error — falling back to plain embed: {}",
                        e
                    ));
                }
            }
        }
    }

    let body = json!({ "embeds": [base_embed] });
    let resp = client
        .post(parsed_url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Lỗi gửi Discord webhook: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Discord trả lỗi HTTP {}", resp.status()));
    }
    Ok(())
}

async fn send_custom_webhook(
    _client: &reqwest::Client,
    cfg: &crate::models::CustomWebhookConfig,
    payload: &NotificationPayload,
    priv_res: &ResolvedPrivacy,
    proxy_url: Option<&str>,
    use_system_proxy: bool,
    force_ipv4: bool,
) -> Result<(), String> {
    let parsed_url = crate::security::validate_public_http_url_dns(&cfg.url)
        .await
        .map_err(|e| format!("Custom Webhook URL bị từ chối: {}", e))?;
    // Disable redirects on custom webhooks so a 302 cannot pivot to loopback/LAN with secret headers,
    // while honoring proxy, no_proxy, force_ipv4, and native TLS settings.
    let no_redirect_client = get_pooled_no_redirect_http_client(
        proxy_url,
        use_system_proxy,
        force_ipv4,
        12,
    )?;
    let body = json!({
        "event": payload.kind.as_str(),
        "timestamp": Utc::now().to_rfc3339(),
        "masked": priv_res.masked,
        "headline": payload.headline,
        "message": payload.body,
        "channel": {
            "id": if priv_res.masked { Value::Null } else { json!(payload.channel_id) },
            "name": priv_res.channel_label,
            "platform": priv_res.platform_label,
            "streamTitle": priv_res.stream_title,
        },
        "recording": {
            "resolution": payload.resolution,
            "durationSecs": payload.duration_secs,
            "fileSizeBytes": payload.file_size_bytes,
        }
    });

    let mut req = no_redirect_client.post(parsed_url).json(&body);
    if let (Some(name), Some(val)) = (
        cfg.secret_header_name.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        cfg.secret_header_value.as_deref().map(str::trim).filter(|s| !s.is_empty()),
    ) {
        req = req.header(name, val);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Lỗi gửi Custom Webhook: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Custom Webhook trả lỗi HTTP {}", resp.status()));
    }
    Ok(())
}

pub fn dispatch_notification(core: Arc<AppCore>, payload: NotificationPayload) {
    let settings = core.settings.read_unpoisoned().clone();
    if !settings.notifications.enabled || !payload.kind.is_enabled(&settings.notifications.events) {
        return;
    }
    let has_any = (settings.notifications.telegram.enabled
        && !settings.notifications.telegram.bot_token.trim().is_empty()
        && !settings.notifications.telegram.chat_id.trim().is_empty())
        || (settings.notifications.discord.enabled
            && !settings.notifications.discord.webhook_url.trim().is_empty())
        || (settings.notifications.custom_webhook.enabled
            && !settings.notifications.custom_webhook.url.trim().is_empty());
    if !has_any {
        return;
    }

    tokio::spawn(async move {
        static NOTIF_DISPATCH_SEM: std::sync::OnceLock<tokio::sync::Semaphore> =
            std::sync::OnceLock::new();
        let Ok(_permit) = NOTIF_DISPATCH_SEM
            .get_or_init(|| tokio::sync::Semaphore::new(4))
            .acquire()
            .await
        else {
            return;
        };
        let proxy = resolve_notification_proxy(&settings);
        let Ok(client) = get_pooled_http_client(
            proxy.as_deref(),
            settings.use_system_proxy,
            settings.force_ipv4,
            15,
        )
        .await
        else {
            return;
        };

        let resolved_snap: Option<PathBuf> =
            if snapshots_allowed_by_privacy(payload.is_adult, &settings) {
                let mut found: Option<PathBuf> = None;
                if let Some(ref primary) = payload.snapshot_path {
                    if !is_valid_photo_file(primary) && payload.snapshot_wait_secs > 0 {
                        let deadline = std::time::Instant::now()
                            + std::time::Duration::from_secs(payload.snapshot_wait_secs.min(8));
                        while std::time::Instant::now() < deadline {
                            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                            if is_valid_photo_file(primary) {
                                break;
                            }
                        }
                    }
                    if is_valid_photo_file(primary) {
                        found = Some(primary.clone());
                    }
                }
                if found.is_none() {
                    if let Some(ref fb) = payload.snapshot_fallback_path {
                        if is_valid_photo_file(fb) {
                            found = Some(fb.clone());
                        }
                    }
                }
                found
            } else {
                None
            };

        let mut payload_for_send = payload;
        payload_for_send.snapshot_path = resolved_snap;
        let priv_res = apply_privacy_rules(&payload_for_send, &settings);
        let text = build_text_summary(&payload_for_send, &priv_res);
        let snap_opt = if priv_res.attach_snapshot {
            payload_for_send.snapshot_path.as_deref()
        } else {
            None
        };

        if settings.notifications.telegram.enabled {
            let reply_markup = if settings.notifications.telegram.interactive_bot_enabled {
                build_telegram_inline_keyboard(&payload_for_send.actions)
            } else {
                None
            };
            if let Err(err) = send_telegram(
                &client,
                &settings.notifications.telegram.bot_token,
                &settings.notifications.telegram.chat_id,
                &text,
                reply_markup,
                snap_opt.map(PhotoAttachment::File),
            )
            .await
            {
                let safe_err = redact_notification_error(&err, &settings.notifications);
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::System,
                        "notify_telegram_fail",
                        safe_err,
                    )
                    .error_code("NOTIFY_TG_FAIL"),
                );
            }
        }

        if settings.notifications.discord.enabled {
            if let Err(err) = send_discord(
                &client,
                &settings.notifications.discord.webhook_url,
                &payload_for_send,
                &priv_res,
                snap_opt.map(PhotoAttachment::File),
            )
            .await
            {
                let safe_err = redact_notification_error(&err, &settings.notifications);
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::System,
                        "notify_discord_fail",
                        safe_err,
                    )
                    .error_code("NOTIFY_DISCORD_FAIL"),
                );
            }
        }

        if settings.notifications.custom_webhook.enabled {
            if let Err(err) = send_custom_webhook(
                &client,
                &settings.notifications.custom_webhook,
                &payload_for_send,
                &priv_res,
                proxy.as_deref(),
                settings.use_system_proxy,
                settings.force_ipv4,
            )
            .await
            {
                let safe_err = redact_notification_error(&err, &settings.notifications);
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::System,
                        "notify_webhook_fail",
                        safe_err,
                    )
                    .error_code("NOTIFY_WEBHOOK_FAIL"),
                );
            }
        }
    });
}

static NOTIF_HTTP_CLIENT_CACHE: std::sync::OnceLock<
    tokio::sync::Mutex<std::collections::HashMap<String, reqwest::Client>>,
> = std::sync::OnceLock::new();

fn redact_notification_error(msg: &str, notif: &NotificationSettings) -> String {
    let mut out = msg.to_string();
    let tg_tok = notif.telegram.bot_token.trim();
    if tg_tok.len() >= 8 {
        out = out.replace(tg_tok, "[REDACTED_BOT_TOKEN]");
    }
    let dc_url = notif.discord.webhook_url.trim();
    if dc_url.len() >= 12 {
        out = out.replace(dc_url, "[REDACTED_DISCORD_WEBHOOK]");
    }
    let cw_url = notif.custom_webhook.url.trim();
    if cw_url.len() >= 12 {
        out = out.replace(cw_url, "[REDACTED_WEBHOOK_URL]");
    }
    out
}

async fn get_pooled_http_client(
    proxy_url: Option<&str>,
    use_system_proxy: bool,
    force_ipv4: bool,
    timeout_secs: u64,
) -> Result<reqwest::Client, String> {
    let key = format!(
        "{}|{}|{}|{}",
        proxy_url.unwrap_or("").trim(),
        use_system_proxy,
        force_ipv4,
        timeout_secs
    );
    let cache = NOTIF_HTTP_CLIENT_CACHE
        .get_or_init(|| tokio::sync::Mutex::new(std::collections::HashMap::new()));
    let mut guard = cache.lock().await;
    if let Some(client) = guard.get(&key) {
        return Ok(client.clone());
    }
    let client = build_http_client(proxy_url, use_system_proxy, force_ipv4, timeout_secs)?;
    if guard.len() >= 8 {
        guard.clear();
    }
    guard.insert(key, client.clone());
    Ok(client)
}

const TEST_PHOTO_PNG: &[u8] = include_bytes!("../icons/128x128.png");

pub async fn send_test_notification(
    notif: &NotificationSettings,
    alert_mask_details: bool,
    global_proxy: Option<&str>,
    use_system_proxy: bool,
    force_ipv4: bool,
    target: &str,
) -> Result<String, String> {
    let client = get_pooled_http_client(global_proxy, use_system_proxy, force_ipv4, 15).await?;
    let masked = notif.privacy.mask_details.unwrap_or(alert_mask_details);
    let send_photo = !masked && notif.privacy.attach_snapshot_normal;
    let privacy_summary = format!(
        "Ảnh kênh thường: {} • Ảnh kênh nhạy cảm: {} • Che tên: {}",
        if notif.privacy.attach_snapshot_normal { "Bật" } else { "Tắt" },
        if notif.privacy.attach_snapshot_adult { "Bật" } else { "Tắt" },
        if masked { "Bật" } else { "Tắt" },
    );
    let sample = NotificationPayload {
        kind: NotificationEventKind::RecordingFinished,
        channel_id: Some("test-channel".to_string()),
        channel_name: "StreamVault Test".to_string(),
        platform: Some(Platform::Twitch),
        is_adult: false,
        headline: "Kiểm tra thông báo StreamVault".to_string(),
        body: format!(
            "Kết nối thành công! Bạn sẽ nhận thông báo tại đây.\n{}",
            privacy_summary
        ),
        stream_title: Some("Tin nhắn kiểm tra hệ thống".to_string()),
        resolution: Some("1080p".to_string()),
        duration_secs: Some(65),
        file_size_bytes: Some(48 * 1024 * 1024),
        snapshot_path: None,
        snapshot_fallback_path: None,
        snapshot_wait_secs: 0,
        actions: NotificationActionMode::None,
    };
    let priv_res = ResolvedPrivacy {
        masked,
        channel_label: if masked {
            "Kênh được theo dõi".to_string()
        } else {
            sample.channel_name.clone()
        },
        platform_label: if masked {
            None
        } else {
            Some("twitch".to_string())
        },
        stream_title: if masked {
            None
        } else {
            sample.stream_title.clone()
        },
        attach_snapshot: send_photo,
    };
    let text = build_text_summary(&sample, &priv_res);
    let test_attachment = if send_photo {
        Some(PhotoAttachment::Bytes {
            bytes: TEST_PHOTO_PNG,
            filename: "streamvault.png",
            mime: "image/png",
        })
    } else {
        None
    };
    let photo_note = if send_photo {
        " (kèm ảnh thử nghiệm)"
    } else if masked {
        " (đang ẩn ảnh do bật Che tên)"
    } else {
        ""
    };

    match target {
        "telegram" => {
            send_telegram(
                &client,
                &notif.telegram.bot_token,
                &notif.telegram.chat_id,
                &text,
                None,
                test_attachment,
            )
            .await
            .map_err(|e| redact_notification_error(&e, notif))?;
            Ok(format!("Đã gửi tin nhắn kiểm tra tới Telegram{}.", photo_note))
        }
        "discord" => {
            send_discord(
                &client,
                &notif.discord.webhook_url,
                &sample,
                &priv_res,
                test_attachment,
            )
            .await
            .map_err(|e| redact_notification_error(&e, notif))?;
            Ok(format!("Đã gửi embed kiểm tra tới Discord{}.", photo_note))
        }
        "customWebhook" => {
            send_custom_webhook(
                &client,
                &notif.custom_webhook,
                &sample,
                &priv_res,
                global_proxy,
                use_system_proxy,
                force_ipv4,
            )
            .await
            .map_err(|e| redact_notification_error(&e, notif))?;
            Ok("Đã gửi payload JSON kiểm tra tới Custom Webhook.".to_string())
        }
        _ => Err("Kênh thông báo kiểm tra không hợp lệ.".to_string()),
    }
}

async fn tg_answer_callback(client: &reqwest::Client, token: &str, callback_id: &str, text: &str) {
    let url = format!(
        "https://api.telegram.org/bot{}/answerCallbackQuery",
        token.trim()
    );
    let _ = client
        .post(&url)
        .json(&json!({ "callback_query_id": callback_id, "text": text }))
        .send()
        .await;
}

async fn tg_clear_markup_and_append(
    client: &reqwest::Client,
    token: &str,
    chat_id: i64,
    message_id: i64,
    is_caption: bool,
    original_text: &str,
    status_line: &str,
) {
    let updated = format!("{}\n\n{}", original_text.trim(), status_line);
    if is_caption {
        let url = format!(
            "https://api.telegram.org/bot{}/editMessageCaption",
            token.trim()
        );
        let _ = client
            .post(&url)
            .json(&json!({
                "chat_id": chat_id,
                "message_id": message_id,
                "caption": updated.chars().take(1000).collect::<String>(),
                "reply_markup": { "inline_keyboard": [] }
            }))
            .send()
            .await;
    } else {
        let url = format!(
            "https://api.telegram.org/bot{}/editMessageText",
            token.trim()
        );
        let _ = client
            .post(&url)
            .json(&json!({
                "chat_id": chat_id,
                "message_id": message_id,
                "text": updated,
                "reply_markup": { "inline_keyboard": [] }
            }))
            .send()
            .await;
    }
}

async fn build_status_reply(core: &AppCore) -> String {
    let settings = core.settings.read_unpoisoned().clone();
    let engine = core.engine_status.read_unpoisoned().clone();
    let masked = settings
        .notifications
        .privacy
        .mask_details
        .unwrap_or(settings.alert_mask_details);
    let (rec_list, pending_count, total_channels) = {
        let map = core.channels.read_unpoisoned();
        let mut recs = Vec::new();
        let mut pend = 0usize;
        for ch in map.values() {
            if matches!(ch.status, ChannelStatus::Recording | ChannelStatus::GraceWait) {
                let label = if masked {
                    "Kênh đang quay".to_string()
                } else {
                    ch.display_name.clone()
                };
                recs.push(format!(
                    "• {} ({}, {})",
                    label,
                    format_duration_compact(ch.recorded_duration_secs),
                    format_size_compact(ch.recorded_bytes)
                ));
            } else if ch.status == ChannelStatus::PendingApproval {
                pend += 1;
            }
        }
        (recs, pend, map.len())
    };
    let paused_str = if settings.global_monitoring_paused {
        "Đang tạm dừng"
    } else {
        "Đang chạy"
    };
    let mut lines = vec![
        format!("📡 StreamVault — {}", paused_str),
        format!("Tổng kênh: {} | Chờ duyệt: {}", total_channels, pending_count),
        format!("Ổ lưu trống: {} GB", format_bytes_gb(engine.disk_free_bytes)),
    ];
    if engine.scratch_dir_active && engine.scratch_disk_total_bytes > 0 {
        lines.push(format!(
            "SSD tạm trống: {} GB",
            format_bytes_gb(engine.scratch_disk_free_bytes)
        ));
    }
    if rec_list.is_empty() {
        lines.push("Đang quay: 0 kênh".to_string());
    } else {
        lines.push(format!("Đang quay ({} kênh):", rec_list.len()));
        lines.extend(rec_list);
    }
    lines.join("\n")
}

pub fn spawn_telegram_polling_loop(core: Arc<AppCore>, app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let startup_unix_ts = Utc::now().timestamp();
        let mut offset: i64 = 0;
        let mut initial_batch = true;
        let mut last_token = String::new();
        let mut backoff_secs: u64 = 5;

        loop {
            if core.is_shutting_down.load(std::sync::atomic::Ordering::Acquire) {
                break;
            }

            let settings = core.settings.read_unpoisoned().clone();
            let tg = &settings.notifications.telegram;
            let active = settings.notifications.enabled
                && tg.enabled
                && tg.interactive_bot_enabled
                && validate_telegram_token(&tg.bot_token).is_ok()
                && !tg.chat_id.trim().is_empty();

            if !active {
                tokio::select! {
                    _ = core.notif_wake_notify.notified() => {}
                    _ = tokio::time::sleep(std::time::Duration::from_secs(15)) => {}
                }
                continue;
            }

            let token = tg.bot_token.trim().to_string();
            if token != last_token {
                offset = 0;
                initial_batch = true;
                last_token = token.clone();
            }
            let configured_chat_id = tg.chat_id.trim().to_string();
            let proxy = resolve_notification_proxy(&settings);
            let client = match get_pooled_http_client(
                proxy.as_deref(),
                settings.use_system_proxy,
                settings.force_ipv4,
                25,
            )
            .await
            {
                Ok(c) => c,
                Err(_) => {
                    tokio::select! {
                        _ = core.notif_wake_notify.notified() => {}
                        _ = tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)) => {}
                    }
                    backoff_secs = (backoff_secs * 2).min(60);
                    continue;
                }
            };

            let url = format!(
                "https://api.telegram.org/bot{}/getUpdates?timeout=15&offset={}&allowed_updates=%5B%22message%22,%22callback_query%22%5D",
                token, offset
            );
            let resp = tokio::select! {
                _ = core.notif_wake_notify.notified() => {
                    continue;
                }
                r = client.get(&url).send() => match r {
                    Ok(resp) => resp,
                    Err(_) => {
                        tokio::select! {
                            _ = core.notif_wake_notify.notified() => {}
                            _ = tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)) => {}
                        }
                        backoff_secs = (backoff_secs * 2).min(60);
                        continue;
                    }
                }
            };

            if !resp.status().is_success() {
                tokio::select! {
                    _ = core.notif_wake_notify.notified() => {}
                    _ = tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)) => {}
                }
                backoff_secs = (backoff_secs * 2).min(60);
                continue;
            }
            backoff_secs = 5;

            let Ok(json) = resp.json::<Value>().await else {
                continue;
            };
            let Some(updates) = json.get("result").and_then(Value::as_array) else {
                continue;
            };

            let skip_stale_now = initial_batch;
            initial_batch = false;

            for upd in updates {
                if let Some(uid) = upd.get("update_id").and_then(Value::as_i64) {
                    offset = offset.max(uid + 1);
                }

                // 1. Callback query (Approve / Decline / Stop inline buttons)
                if let Some(cb) = upd.get("callback_query") {
                    let cb_date = cb
                        .get("message")
                        .and_then(|m| m.get("date"))
                        .and_then(Value::as_i64);
                    if skip_stale_now && is_stale_telegram_update(cb_date, startup_unix_ts) {
                        continue;
                    }
                    let cb_id = cb.get("id").and_then(Value::as_str).unwrap_or("");
                    let data = cb.get("data").and_then(Value::as_str).unwrap_or("");
                    let msg = cb.get("message");
                    let chat_id = msg
                        .and_then(|m| m.get("chat"))
                        .and_then(|c| c.get("id"))
                        .and_then(Value::as_i64);
                    let msg_id = msg.and_then(|m| m.get("message_id")).and_then(Value::as_i64);
                    let orig_caption = msg.and_then(|m| m.get("caption")).and_then(Value::as_str);
                    let orig_text = msg.and_then(|m| m.get("text")).and_then(Value::as_str);

                    if !chat_id
                        .map(|id| is_authorized_chat(id, &configured_chat_id))
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    let Some((action, channel_id)) = parse_telegram_callback_data(data) else {
                        tg_answer_callback(&client, &token, cb_id, "Lệnh không hợp lệ").await;
                        continue;
                    };

                    let (toast, status_line) = match action {
                        TelegramCallbackAction::Approve => {
                            match core.approve_channel_recording_internal(&app, &channel_id).await {
                                Ok(()) => ("Đã duyệt ghi hình", "✅ Đã duyệt ghi hình từ Telegram"),
                                Err(_) => ("Không thể duyệt", "⚠️ Không duyệt được kênh này (có thể đã offline)"),
                            }
                        }
                        TelegramCallbackAction::Decline => {
                            match core.decline_channel_recording_internal(&app, &channel_id).await {
                                Ok(()) => ("Đã bỏ qua live", "❌ Đã bỏ qua live này"),
                                Err(_) => ("Lỗi bỏ qua", "⚠️ Không thực hiện được"),
                            }
                        }
                        TelegramCallbackAction::Stop => {
                            match core.stop_channel_recording_internal(&app, &channel_id).await {
                                Ok(()) => ("Đang dừng ghi", "⏹ Đã gửi lệnh dừng ghi hình"),
                                Err(_) => ("Lỗi dừng ghi", "⚠️ Kênh không còn đang ghi"),
                            }
                        }
                    };

                    tg_answer_callback(&client, &token, cb_id, toast).await;
                    if let (Some(cid), Some(mid)) = (chat_id, msg_id) {
                        let is_cap = orig_caption.is_some();
                        let text_body = orig_caption.or(orig_text).unwrap_or("");
                        tg_clear_markup_and_append(
                            &client,
                            &token,
                            cid,
                            mid,
                            is_cap,
                            text_body,
                            status_line,
                        )
                        .await;
                    }
                    continue;
                }

                // 2. Text commands (/status, /pause, /resume, /help)
                if let Some(msg) = upd.get("message") {
                    let msg_date = msg.get("date").and_then(Value::as_i64);
                    if skip_stale_now && is_stale_telegram_update(msg_date, startup_unix_ts) {
                        continue;
                    }
                    let chat_id = msg
                        .get("chat")
                        .and_then(|c| c.get("id"))
                        .and_then(Value::as_i64);
                    if !chat_id
                        .map(|id| is_authorized_chat(id, &configured_chat_id))
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    let cmd = msg
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .split('@')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase();

                    let reply = match cmd.as_str() {
                        "/status" => Some(build_status_reply(&core).await),
                        "/pause" => {
                            let updated = {
                                let mut lock = core.settings.write_unpoisoned();
                                lock.global_monitoring_paused = true;
                                lock.clone()
                            };
                            let _ = core.db.save_settings(&updated);
                            core.emit_state(&app);
                            Some("⏸ Đã tạm dừng theo dõi tự động.".to_string())
                        }
                        "/resume" => {
                            let updated = {
                                let mut lock = core.settings.write_unpoisoned();
                                lock.global_monitoring_paused = false;
                                lock.clone()
                            };
                            let _ = core.db.save_settings(&updated);
                            core.emit_state(&app);
                            core.wake_notify.notify_one();
                            Some("▶️ Đã tiếp tục theo dõi tự động.".to_string())
                        }
                        "/help" | "/start" => Some(
                            "Lệnh điều khiển StreamVault:\n/status — Xem trạng thái đang quay & ổ đĩa\n/pause — Tạm dừng theo dõi\n/resume — Tiếp tục theo dõi\n/help — Xem hướng dẫn".to_string(),
                        ),
                        _ => None,
                    };

                    if let Some(text) = reply {
                        let _ = send_telegram(&client, &token, &configured_chat_id, &text, None, None).await;
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_rules_mask_details_and_gate_adult_snapshots() {
        let tmp = std::env::temp_dir().join(format!("sv_notif_snap_{}.jpg", uuid::Uuid::new_v4()));
        std::fs::write(&tmp, b"jpeg").unwrap();

        let mut settings = AppSettings::default_with_save_dir("D:\\Rec".into());
        settings.alert_mask_details = false;
        settings.notifications.privacy.attach_snapshot_normal = true;
        settings.notifications.privacy.attach_snapshot_adult = false;

        let adult_payload = NotificationPayload {
            kind: NotificationEventKind::RecordingStarted,
            channel_id: Some("c1".into()),
            channel_name: "AdultModel".into(),
            platform: Some(Platform::Chaturbate),
            is_adult: true,
            headline: "Bắt đầu quay".into(),
            body: "".into(),
            stream_title: Some("Private title".into()),
            resolution: Some("1080p".into()),
            duration_secs: None,
            file_size_bytes: None,
            snapshot_path: Some(tmp.clone()),
            snapshot_fallback_path: None,
            snapshot_wait_secs: 0,
            actions: NotificationActionMode::None,
        };
        let priv_adult = apply_privacy_rules(&adult_payload, &settings);
        assert!(!priv_adult.masked);
        assert!(!priv_adult.attach_snapshot, "adult snapshot must default OFF");

        let normal_payload = NotificationPayload {
            is_adult: false,
            platform: Some(Platform::Twitch),
            ..adult_payload.clone()
        };
        let priv_normal = apply_privacy_rules(&normal_payload, &settings);
        assert!(priv_normal.attach_snapshot, "normal snapshot must default ON");

        settings.alert_mask_details = true;
        let priv_masked = apply_privacy_rules(&normal_payload, &settings);
        assert!(priv_masked.masked);
        assert_eq!(priv_masked.channel_label, "Kênh được theo dõi");
        assert!(priv_masked.platform_label.is_none());
        assert!(priv_masked.stream_title.is_none());
        assert!(!priv_masked.attach_snapshot);

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn telegram_callback_parsing_and_chat_auth_guard() {
        assert_eq!(
            parse_telegram_callback_data("ap:550e8400-e29b-41d4-a716-446655440000"),
            Some((
                TelegramCallbackAction::Approve,
                "550e8400-e29b-41d4-a716-446655440000".to_string()
            ))
        );
        assert_eq!(
            parse_telegram_callback_data("dc:abc"),
            Some((TelegramCallbackAction::Decline, "abc".to_string()))
        );
        assert_eq!(
            parse_telegram_callback_data("st:xyz"),
            Some((TelegramCallbackAction::Stop, "xyz".to_string()))
        );
        assert_eq!(parse_telegram_callback_data("bad:xyz"), None);

        assert!(is_authorized_chat(123456789, "123456789"));
        assert!(is_authorized_chat(-100987654, " -100987654 "));
        assert!(!is_authorized_chat(999, "123456789"));
        assert!(!is_authorized_chat(123456789, ""));
    }

    #[test]
    fn validates_tokens_and_webhook_urls() {
        assert!(validate_telegram_token("123456789:ABCDEFghijklmnopQRST_123").is_ok());
        assert!(validate_telegram_token("invalid-token").is_err());
        assert!(validate_discord_webhook_url("https://discord.com/api/webhooks/123/abc").is_ok());
        assert!(validate_discord_webhook_url("http://discord.com/api/webhooks/123/abc").is_err());
        assert!(validate_discord_webhook_url("https://evil.example/api/webhooks/123/abc").is_err());
        assert!(validate_custom_webhook_url("https://hooks.example.com/hook").is_ok());
        assert!(validate_custom_webhook_url("https://n8n.local/hook").is_err());
        assert!(validate_custom_webhook_url("http://127.0.0.1:8080/hook").is_err());
        assert!(validate_custom_webhook_url("ftp://hooks.example.com/hook").is_err());
    }

    #[test]
    fn image_mime_redaction_and_stale_update_guards_work() {
        assert_eq!(image_mime_and_filename(Path::new("a.png")), ("image/png", "snapshot.png"));
        assert_eq!(image_mime_and_filename(Path::new("a.WEBP")), ("image/webp", "snapshot.webp"));
        assert_eq!(image_mime_and_filename(Path::new("a.jpg")), ("image/jpeg", "snapshot.jpg"));
        assert_eq!(image_mime_and_filename(Path::new("noext")), ("image/jpeg", "snapshot.jpg"));

        let mut notif = NotificationSettings::default();
        notif.telegram.bot_token = "123456789:SECRET_TOKEN_XYZ_1234".to_string();
        notif.discord.webhook_url = "https://discord.com/api/webhooks/111/secret".to_string();
        notif.custom_webhook.url = "https://hooks.example.com/private/abc".to_string();

        let err = format!(
            "Failed POST {} and {} and {}",
            notif.telegram.bot_token, notif.discord.webhook_url, notif.custom_webhook.url
        );
        let redacted = redact_notification_error(&err, &notif);
        assert!(!redacted.contains("SECRET_TOKEN_XYZ_1234"));
        assert!(!redacted.contains("discord.com/api/webhooks"));
        assert!(!redacted.contains("hooks.example.com/private"));
        assert!(redacted.contains("[REDACTED_BOT_TOKEN]"));
        assert!(redacted.contains("[REDACTED_DISCORD_WEBHOOK]"));
        assert!(redacted.contains("[REDACTED_WEBHOOK_URL]"));

        assert!(is_stale_telegram_update(Some(900), 1000));
        assert!(!is_stale_telegram_update(Some(980), 1000));
        assert!(!is_stale_telegram_update(Some(1010), 1000));
        assert!(!is_stale_telegram_update(None, 1000));

        let mut settings = AppSettings::default_with_save_dir("D:\\Rec".into());
        settings.alert_mask_details = true;
        settings.notifications.privacy.mask_details = None;
        settings.notifications.privacy.attach_snapshot_normal = true;
        settings.notifications.privacy.attach_snapshot_adult = true;
        assert!(!snapshots_allowed_by_privacy(false, &settings));
        assert!(!snapshots_allowed_by_privacy(true, &settings));

        settings.notifications.privacy.mask_details = Some(false);
        assert!(snapshots_allowed_by_privacy(false, &settings));
        assert!(snapshots_allowed_by_privacy(true, &settings));
        settings.notifications.privacy.attach_snapshot_adult = false;
        assert!(!snapshots_allowed_by_privacy(true, &settings));
    }
}
