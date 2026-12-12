use crate::models::{Channel, EnginePreference, Platform, RecordMode, ResolutionCap};
use crate::platform::parse_channel_url;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub const SHARE_BUNDLE_FORMAT: &str = "streamvault-channels";
pub const SHARE_BUNDLE_VERSION: u32 = 1;
const MAX_AVATAR_BYTES: usize = 2 * 1024 * 1024;
const MAX_AVATARS_PER_CHANNEL: usize = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedChannelAvatar {
    pub ext: String,
    pub data_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedChannelEntry {
    pub url: String,
    #[serde(default)]
    pub platform: Option<Platform>,
    #[serde(default)]
    pub streamer_slug: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub resolution_override: Option<ResolutionCap>,
    #[serde(default)]
    pub engine_override: Option<EnginePreference>,
    #[serde(default)]
    pub record_mode_override: Option<RecordMode>,
    #[serde(default)]
    pub screenshot_enabled_override: Option<bool>,
    #[serde(default)]
    pub screenshot_interval_override: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub avatars: Vec<SharedChannelAvatar>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelShareBundle {
    pub format: String,
    pub version: u32,
    pub exported_at: String,
    pub channels: Vec<SharedChannelEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreviewItem {
    pub index: usize,
    pub raw_url: String,
    pub normalized_url: Option<String>,
    pub platform: Option<Platform>,
    pub streamer_slug: Option<String>,
    pub display_name: String,
    pub enabled: bool,
    pub resolution_override: Option<ResolutionCap>,
    pub engine_override: Option<EnginePreference>,
    pub record_mode_override: Option<RecordMode>,
    pub screenshot_enabled_override: Option<bool>,
    pub screenshot_interval_override: Option<u64>,
    pub avatars_count: usize,
    #[serde(default)]
    pub avatars: Vec<SharedChannelAvatar>,
    pub is_duplicate: bool,
    pub existing_channel_name: Option<String>,
    pub valid: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelImportPreview {
    pub total_count: usize,
    pub new_count: usize,
    pub duplicate_count: usize,
    pub invalid_count: usize,
    pub items: Vec<ImportPreviewItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelImportResult {
    pub added_count: usize,
    pub updated_count: usize,
    pub skipped_count: usize,
    pub errors: Vec<String>,
}

pub fn is_allowed_avatar_ext(ext: &str) -> Option<&'static str> {
    match ext.trim().to_ascii_lowercase().as_str() {
        "png" => Some("png"),
        "jpg" | "jpeg" => Some("jpg"),
        "webp" => Some("webp"),
        "gif" => Some("gif"),
        "bmp" => Some("bmp"),
        _ => None,
    }
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if cleaned.len() % 4 != 0 {
        return Err("Dữ liệu base64 không hợp lệ.".to_string());
    }

    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    for chunk in cleaned.chunks(4) {
        let a = val(chunk[0]).ok_or_else(|| "Ký tự base64 không hợp lệ.".to_string())?;
        let b = val(chunk[1]).ok_or_else(|| "Ký tự base64 không hợp lệ.".to_string())?;
        let c_pad = chunk[2] == b'=';
        let d_pad = chunk[3] == b'=';
        let c = if c_pad {
            0
        } else {
            val(chunk[2]).ok_or_else(|| "Ký tự base64 không hợp lệ.".to_string())?
        };
        let d = if d_pad {
            0
        } else {
            val(chunk[3]).ok_or_else(|| "Ký tự base64 không hợp lệ.".to_string())?
        };

        let triple = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((triple >> 16) & 0xFF) as u8);
        if !c_pad {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if !d_pad {
            out.push((triple & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn read_channel_avatars(app_data_dir: &Path, ch: &Channel) -> Vec<SharedChannelAvatar> {
    let dir = app_data_dir.join("channel_images").join(&ch.id);
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for fname in ch.avatar_images.iter().take(MAX_AVATARS_PER_CHANNEL) {
        let p = dir.join(fname);
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .and_then(is_allowed_avatar_ext);
        let Some(safe_ext) = ext else {
            continue;
        };
        let Ok(bytes) = std::fs::read(&p) else {
            continue;
        };
        if bytes.is_empty() || bytes.len() > MAX_AVATAR_BYTES {
            continue;
        }
        out.push(SharedChannelAvatar {
            ext: safe_ext.to_string(),
            data_base64: encode_base64(&bytes),
        });
    }
    out
}

pub fn build_share_bundle(
    channels: &[Channel],
    selected_ids: &[String],
    include_avatars: bool,
    app_data_dir: &Path,
) -> ChannelShareBundle {
    let selected_set: HashSet<&str> = selected_ids.iter().map(String::as_str).collect();
    let filter_by_id = !selected_set.is_empty();

    let mut ordered: Vec<&Channel> = channels
        .iter()
        .filter(|c| !filter_by_id || selected_set.contains(c.id.as_str()))
        .collect();
    ordered.sort_by(|a, b| a.created_at.cmp(&b.created_at));

    let entries = ordered
        .into_iter()
        .map(|ch| SharedChannelEntry {
            url: ch.url.clone(),
            platform: Some(ch.platform),
            streamer_slug: Some(ch.streamer_slug.clone()),
            display_name: Some(ch.display_name.clone()),
            enabled: Some(ch.enabled),
            resolution_override: ch.resolution_override,
            engine_override: ch.engine_override,
            record_mode_override: ch.record_mode_override,
            screenshot_enabled_override: ch.screenshot_enabled_override,
            screenshot_interval_override: ch.screenshot_interval_override,
            avatars: if include_avatars {
                read_channel_avatars(app_data_dir, ch)
            } else {
                Vec::new()
            },
        })
        .collect();

    ChannelShareBundle {
        format: SHARE_BUNDLE_FORMAT.to_string(),
        version: SHARE_BUNDLE_VERSION,
        exported_at: Utc::now().to_rfc3339(),
        channels: entries,
    }
}

pub fn parse_import_source(
    raw_text: &str,
    existing_channels: &[Channel],
) -> Result<ChannelImportPreview, String> {
    let trimmed = raw_text.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return Err("Nội dung nạp đang trống.".to_string());
    }

    let entries: Vec<SharedChannelEntry> = if trimmed.starts_with('{') {
        let bundle: ChannelShareBundle = serde_json::from_str(trimmed)
            .map_err(|e| format!("File/mã JSON không đúng định dạng chia sẻ kênh: {}", e))?;
        if bundle.format != SHARE_BUNDLE_FORMAT {
            return Err("File JSON này không phải gói chia sẻ kênh của StreamVault.".to_string());
        }
        bundle.channels
    } else if trimmed.starts_with('[') {
        serde_json::from_str(trimmed)
            .map_err(|e| format!("Danh sách JSON không hợp lệ: {}", e))?
    } else {
        trimmed
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|line| SharedChannelEntry {
                url: line.to_string(),
                platform: None,
                streamer_slug: None,
                display_name: None,
                enabled: None,
                resolution_override: None,
                engine_override: None,
                record_mode_override: None,
                screenshot_enabled_override: None,
                screenshot_interval_override: None,
                avatars: Vec::new(),
            })
            .collect()
    };

    if entries.is_empty() {
        return Err("Không tìm thấy kênh nào trong dữ liệu vừa nạp.".to_string());
    }

    let existing_by_url: HashMap<String, &Channel> = existing_channels
        .iter()
        .map(|c| (c.url.to_ascii_lowercase(), c))
        .collect();

    let mut seen_in_payload: HashSet<String> = HashSet::new();
    let mut items = Vec::with_capacity(entries.len());
    let mut new_count = 0usize;
    let mut duplicate_count = 0usize;
    let mut invalid_count = 0usize;

    for (idx, entry) in entries.into_iter().enumerate() {
        let raw_url = entry.url.trim().to_string();
        if raw_url.is_empty() {
            continue;
        }
        match parse_channel_url(&raw_url) {
            Ok(parsed) => {
                let norm_key = parsed.normalized_url.to_ascii_lowercase();
                if !seen_in_payload.insert(norm_key.clone()) {
                    continue;
                }

                let existing = existing_by_url.get(&norm_key).copied();
                let is_duplicate = existing.is_some();
                if is_duplicate {
                    duplicate_count += 1;
                } else {
                    new_count += 1;
                }

                let display_name = entry
                    .display_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or(parsed.default_display_name);

                let valid_avatars: Vec<SharedChannelAvatar> = entry
                    .avatars
                    .into_iter()
                    .filter(|av| {
                        is_allowed_avatar_ext(&av.ext).is_some()
                            && !av.data_base64.trim().is_empty()
                    })
                    .take(MAX_AVATARS_PER_CHANNEL)
                    .collect();

                items.push(ImportPreviewItem {
                    index: idx,
                    raw_url,
                    normalized_url: Some(parsed.normalized_url),
                    platform: Some(parsed.platform),
                    streamer_slug: Some(parsed.streamer_slug),
                    display_name,
                    enabled: entry.enabled.unwrap_or(true),
                    resolution_override: entry.resolution_override,
                    engine_override: entry.engine_override,
                    record_mode_override: entry.record_mode_override,
                    screenshot_enabled_override: entry.screenshot_enabled_override,
                    screenshot_interval_override: entry
                        .screenshot_interval_override
                        .map(|v| v.clamp(4, 3600)),
                    avatars_count: valid_avatars.len(),
                    avatars: valid_avatars,
                    is_duplicate,
                    existing_channel_name: existing.map(|c| c.display_name.clone()),
                    valid: true,
                    error: None,
                });
            }
            Err(err) => {
                invalid_count += 1;
                items.push(ImportPreviewItem {
                    index: idx,
                    raw_url: raw_url.clone(),
                    normalized_url: None,
                    platform: None,
                    streamer_slug: None,
                    display_name: raw_url,
                    enabled: false,
                    resolution_override: None,
                    engine_override: None,
                    record_mode_override: None,
                    screenshot_enabled_override: None,
                    screenshot_interval_override: None,
                    avatars_count: 0,
                    avatars: Vec::new(),
                    is_duplicate: false,
                    existing_channel_name: None,
                    valid: false,
                    error: Some(err),
                });
            }
        }
    }

    if items.is_empty() {
        return Err("Không tìm thấy kênh nào hợp lệ trong dữ liệu vừa nạp.".to_string());
    }

    Ok(ChannelImportPreview {
        total_count: items.len(),
        new_count,
        duplicate_count,
        invalid_count,
        items,
    })
}

pub async fn save_avatars_for_channel(
    app_data_dir: &Path,
    channel_id: &str,
    avatars: &[SharedChannelAvatar],
) -> Vec<String> {
    if avatars.is_empty() {
        return Vec::new();
    }
    let dir = app_data_dir.join("channel_images").join(channel_id);
    if tokio::fs::create_dir_all(&dir).await.is_err() {
        return Vec::new();
    }

    let mut saved = Vec::new();
    for av in avatars.iter().take(MAX_AVATARS_PER_CHANNEL) {
        let Some(safe_ext) = is_allowed_avatar_ext(&av.ext) else {
            continue;
        };
        let Ok(bytes) = decode_base64(&av.data_base64) else {
            continue;
        };
        if bytes.is_empty() || bytes.len() > MAX_AVATAR_BYTES {
            continue;
        }
        let file_name = format!("{}.{}", uuid::Uuid::new_v4(), safe_ext);
        let dest = dir.join(&file_name);
        if tokio::fs::write(&dest, &bytes).await.is_ok() {
            saved.push(file_name);
        }
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ChannelStatus;

    fn sample_channel(id: &str, url: &str, name: &str) -> Channel {
        Channel {
            id: id.to_string(),
            url: url.to_string(),
            platform: Platform::Twitch,
            streamer_slug: name.to_lowercase(),
            display_name: name.to_string(),
            enabled: true,
            resolution_override: Some(ResolutionCap::P1080),
            engine_override: Some(EnginePreference::Streamlink),
            record_mode_override: Some(RecordMode::Auto),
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
            created_at: "2026-12-12T00:00:00Z".to_string(),
            avatar_images: Vec::new(),
            screenshot_enabled_override: Some(false),
            screenshot_interval_override: Some(30),
            last_screenshot_at: None,
        }
    }

    #[test]
    fn base64_roundtrip_handles_all_lengths() {
        for len in 0..32 {
            let data: Vec<u8> = (0..len).map(|i| (i * 17 + 3) as u8).collect();
            let enc = encode_base64(&data);
            let dec = decode_base64(&enc).unwrap();
            assert_eq!(data, dec);
        }
    }

    #[test]
    fn export_and_import_preview_detects_duplicates_and_preserves_overrides() {
        let ch1 = sample_channel("c1", "https://www.twitch.tv/shroud", "Shroud");
        let ch2 = sample_channel("c2", "https://kick.com/xqc", "xQc");
        let tmp = std::env::temp_dir();

        let bundle = build_share_bundle(&[ch1.clone(), ch2], &["c1".to_string()], false, &tmp);
        assert_eq!(bundle.channels.len(), 1);
        let json = serde_json::to_string_pretty(&bundle).unwrap();

        // Target machine already has ch1, does not have new URL
        let combined_json = {
            let mut b: ChannelShareBundle = serde_json::from_str(&json).unwrap();
            b.channels.push(SharedChannelEntry {
                url: "https://kick.com/xqc".to_string(),
                platform: None,
                streamer_slug: None,
                display_name: Some("xQc Official".to_string()),
                enabled: Some(false),
                resolution_override: Some(ResolutionCap::P720),
                engine_override: None,
                record_mode_override: None,
                screenshot_enabled_override: None,
                screenshot_interval_override: None,
                avatars: Vec::new(),
            });
            serde_json::to_string(&b).unwrap()
        };

        let preview = parse_import_source(&combined_json, &[ch1]).unwrap();
        assert_eq!(preview.total_count, 2);
        assert_eq!(preview.duplicate_count, 1);
        assert_eq!(preview.new_count, 1);
        assert_eq!(preview.invalid_count, 0);
        assert!(preview.items[0].is_duplicate);
        assert!(!preview.items[1].is_duplicate);
        assert_eq!(preview.items[1].display_name, "xQc Official");
        assert!(!preview.items[1].enabled);
        assert_eq!(preview.items[1].resolution_override, Some(ResolutionCap::P720));
    }
}
