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
    pub actions: NotificationActionMode,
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
    if !matches!(parsed.scheme(), "https" | "http") {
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
    let trimmed = url.trim();
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|_| "Custom Webhook URL không hợp lệ.".to_string())?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err("Custom Webhook URL chỉ hỗ trợ http:// hoặc https://.".to_string());
    }
    if parsed.host_str().is_none() {
        return Err("Custom Webhook URL thiếu tên miền.".to_string());
    }
    Ok(parsed)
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
    force_ipv4: bool,
    timeout_secs: u64,
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .use_native_tls()
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(timeout_secs));
    if force_ipv4 {
        builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    }
    if let Some(p) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        let proxy = reqwest::Proxy::all(p)
            .map_err(|e| format!("Proxy thông báo không hợp lệ: {}", e))?;
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(|e| e.to_string())
}

fn resolve_notification_proxy(settings: &AppSettings) -> Option<String> {
    settings
        .global_proxy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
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
    snapshot_path: Option<&Path>,
) -> Result<(), String> {
    validate_telegram_token(token)?;
    let chat_id_trim = chat_id.trim();
    if chat_id_trim.is_empty() {
        return Err("Chưa nhập Telegram Chat ID.".to_string());
    }

    if let Some(snap) = snapshot_path {
        if let Ok(bytes) = tokio::fs::read(snap).await {
            if !bytes.is_empty() {
                let url = format!("https://api.telegram.org/bot{}/sendPhoto", token.trim());
                let file_part = reqwest::multipart::Part::bytes(bytes)
                    .file_name("snapshot.jpg")
                    .mime_str("image/jpeg")
                    .map_err(|e| e.to_string())?;
                let mut form = reqwest::multipart::Form::new()
                    .text("chat_id", chat_id_trim.to_string())
                    .text("caption", text.chars().take(1000).collect::<String>())
                    .part("photo", file_part);
                if let Some(ref rm) = reply_markup {
                    form = form.text("reply_markup", rm.to_string());
                }
                let resp = client
                    .post(&url)
                    .multipart(form)
                    .send()
                    .await
                    .map_err(|e| format!("Lỗi gửi ảnh Telegram: {}", e))?;
                if !resp.status().is_success() {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    return Err(format!("Telegram trả lỗi {} — {}", status, body.chars().take(200).collect::<String>()));
                }
                return Ok(());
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
    snapshot_path: Option<&Path>,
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

    let mut embed = json!({
        "title": format!("{} {}", payload.kind.emoji(), payload.headline),
        "description": payload.body,
        "color": payload.kind.discord_color(),
        "fields": fields,
        "timestamp": Utc::now().to_rfc3339(),
        "footer": { "text": "StreamVault" }
    });

    if let Some(snap) = snapshot_path {
        if let Ok(bytes) = tokio::fs::read(snap).await {
            if !bytes.is_empty() {
                embed["image"] = json!({ "url": "attachment://snapshot.jpg" });
                let body_json = json!({ "embeds": [embed] }).to_string();
                let part = reqwest::multipart::Part::bytes(bytes)
                    .file_name("snapshot.jpg")
                    .mime_str("image/jpeg")
                    .map_err(|e| e.to_string())?;
                let form = reqwest::multipart::Form::new()
                    .text("payload_json", body_json)
                    .part("files[0]", part);
                let resp = client
                    .post(parsed_url)
                    .multipart(form)
                    .send()
                    .await
                    .map_err(|e| format!("Lỗi gửi Discord webhook: {}", e))?;
                if !resp.status().is_success() {
                    return Err(format!("Discord trả lỗi HTTP {}", resp.status()));
                }
                return Ok(());
            }
        }
    }

    let body = json!({ "embeds": [embed] });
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
    client: &reqwest::Client,
    cfg: &crate::models::CustomWebhookConfig,
    payload: &NotificationPayload,
    priv_res: &ResolvedPrivacy,
) -> Result<(), String> {
    let parsed_url = validate_custom_webhook_url(&cfg.url)?;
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

    let mut req = client.post(parsed_url).json(&body);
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
        let proxy = resolve_notification_proxy(&settings);
        let Ok(client) = build_http_client(proxy.as_deref(), settings.force_ipv4, 15) else {
            return;
        };
        let priv_res = apply_privacy_rules(&payload, &settings);
        let text = build_text_summary(&payload, &priv_res);
        let snap = if priv_res.attach_snapshot {
            payload.snapshot_path.as_deref()
        } else {
            None
        };

        if settings.notifications.telegram.enabled {
            let reply_markup = if settings.notifications.telegram.interactive_bot_enabled {
                build_telegram_inline_keyboard(&payload.actions)
            } else {
                None
            };
            if let Err(err) = send_telegram(
                &client,
                &settings.notifications.telegram.bot_token,
                &settings.notifications.telegram.chat_id,
                &text,
                reply_markup,
                snap,
            )
            .await
            {
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::System,
                        "notify_telegram_fail",
                        err,
                    )
                    .error_code("NOTIFY_TG_FAIL"),
                );
            }
        }

        if settings.notifications.discord.enabled {
            if let Err(err) = send_discord(
                &client,
                &settings.notifications.discord.webhook_url,
                &payload,
                &priv_res,
                snap,
            )
            .await
            {
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::System,
                        "notify_discord_fail",
                        err,
                    )
                    .error_code("NOTIFY_DISCORD_FAIL"),
                );
            }
        }

        if settings.notifications.custom_webhook.enabled {
            if let Err(err) = send_custom_webhook(
                &client,
                &settings.notifications.custom_webhook,
                &payload,
                &priv_res,
            )
            .await
            {
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::System,
                        "notify_webhook_fail",
                        err,
                    )
                    .error_code("NOTIFY_WEBHOOK_FAIL"),
                );
            }
        }
    });
}

static NOTIF_HTTP_CLIENT_CACHE: std::sync::OnceLock<
    tokio::sync::Mutex<Option<(String, reqwest::Client)>>,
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
    force_ipv4: bool,
) -> Result<reqwest::Client, String> {
    let key = format!("{}|{}", proxy_url.unwrap_or("").trim(), force_ipv4);
    let cache = NOTIF_HTTP_CLIENT_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    let mut guard = cache.lock().await;
    if let Some((ref existing_key, ref client)) = *guard {
        if existing_key == &key {
            return Ok(client.clone());
        }
    }
    let client = build_http_client(proxy_url, force_ipv4, 15)?;
    *guard = Some((key, client.clone()));
    Ok(client)
}

pub async fn send_test_notification(
    notif: &NotificationSettings,
    global_proxy: Option<&str>,
    force_ipv4: bool,
    target: &str,
) -> Result<String, String> {
    let client = get_pooled_http_client(global_proxy, force_ipv4).await?;
    let sample = NotificationPayload {
        kind: NotificationEventKind::RecordingFinished,
        channel_id: Some("test-channel".to_string()),
        channel_name: "StreamVault Test".to_string(),
        platform: Some(Platform::Twitch),
        is_adult: false,
        headline: "Kiểm tra thông báo StreamVault".to_string(),
        body: "Kết nối thành công! Bạn sẽ nhận thông báo tại đây.".to_string(),
        stream_title: Some("Tin nhắn kiểm tra hệ thống".to_string()),
        resolution: Some("1080p".to_string()),
        duration_secs: Some(65),
        file_size_bytes: Some(48 * 1024 * 1024),
        snapshot_path: None,
        actions: NotificationActionMode::None,
    };
    let priv_res = ResolvedPrivacy {
        masked: false,
        channel_label: sample.channel_name.clone(),
        platform_label: Some("twitch".to_string()),
        stream_title: sample.stream_title.clone(),
        attach_snapshot: false,
    };
    let text = build_text_summary(&sample, &priv_res);

    match target {
        "telegram" => {
            send_telegram(
                &client,
                &notif.telegram.bot_token,
                &notif.telegram.chat_id,
                &text,
                None,
                None,
            )
            .await
            .map_err(|e| redact_notification_error(&e, notif))?;
            Ok("Đã gửi tin nhắn kiểm tra tới Telegram.".to_string())
        }
        "discord" => {
            send_discord(&client, &notif.discord.webhook_url, &sample, &priv_res, None)
                .await
                .map_err(|e| redact_notification_error(&e, notif))?;
            Ok("Đã gửi embed kiểm tra tới Discord.".to_string())
        }
        "customWebhook" => {
            send_custom_webhook(&client, &notif.custom_webhook, &sample, &priv_res)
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
    let (rec_list, pending_count, total_channels) = {
        let map = core.channels.read_unpoisoned();
        let mut recs = Vec::new();
        let mut pend = 0usize;
        for ch in map.values() {
            if matches!(ch.status, ChannelStatus::Recording | ChannelStatus::GraceWait) {
                let label = if settings.alert_mask_details {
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
        format!("Ổ đĩa trống: {} GB", format_bytes_gb(engine.disk_free_bytes)),
    ];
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
        let mut offset: i64 = 0;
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
                    _ = core.wake_notify.notified() => {}
                    _ = tokio::time::sleep(std::time::Duration::from_secs(15)) => {}
                }
                continue;
            }

            let token = tg.bot_token.trim().to_string();
            let configured_chat_id = tg.chat_id.trim().to_string();
            let proxy = resolve_notification_proxy(&settings);
            let Ok(client) = build_http_client(proxy.as_deref(), settings.force_ipv4, 35) else {
                tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)).await;
                backoff_secs = (backoff_secs * 2).min(60);
                continue;
            };

            let url = format!(
                "https://api.telegram.org/bot{}/getUpdates?timeout=25&offset={}&allowed_updates=%5B%22message%22,%22callback_query%22%5D",
                token, offset
            );
            let resp = match client.get(&url).send().await {
                Ok(r) => r,
                Err(_) => {
                    tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)).await;
                    backoff_secs = (backoff_secs * 2).min(60);
                    continue;
                }
            };

            if !resp.status().is_success() {
                tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)).await;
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

            for upd in updates {
                if let Some(uid) = upd.get("update_id").and_then(Value::as_i64) {
                    offset = offset.max(uid + 1);
                }

                // 1. Callback query (Approve / Decline / Stop inline buttons)
                if let Some(cb) = upd.get("callback_query") {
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
                        .trim()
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
        assert!(validate_discord_webhook_url("https://evil.example/api/webhooks/123/abc").is_err());
        assert!(validate_custom_webhook_url("https://n8n.local/hook").is_ok());
        assert!(validate_custom_webhook_url("ftp://n8n.local/hook").is_err());
    }
}
