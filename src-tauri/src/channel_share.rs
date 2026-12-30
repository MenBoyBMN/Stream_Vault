use crate::models::{Channel, ChannelGroup, EnginePreference, Platform, RecordMode, ResolutionCap};
use crate::platform::parse_channel_url;
use crate::security::{is_safe_filename, safe_join_under};
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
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
    #[serde(default)]
    pub is_starred: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub title_include_keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub title_exclude_keywords: Vec<String>,
    #[serde(default)]
    pub auto_split_max_minutes_override: Option<u64>,
    #[serde(default)]
    pub auto_split_max_mb_override: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub avatars: Vec<SharedChannelAvatar>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SharedChannelGroup {
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channel_urls: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelShareBundle {
    pub format: String,
    pub version: u32,
    pub exported_at: String,
    pub channels: Vec<SharedChannelEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<SharedChannelGroup>,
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
    #[serde(default)]
    pub is_starred: Option<bool>,
    #[serde(default)]
    pub title_include_keywords: Vec<String>,
    #[serde(default)]
    pub title_exclude_keywords: Vec<String>,
    #[serde(default)]
    pub auto_split_max_minutes_override: Option<u64>,
    #[serde(default)]
    pub auto_split_max_mb_override: Option<u64>,
    pub avatars_count: usize,
    #[serde(default)]
    pub avatars: Vec<SharedChannelAvatar>,
    #[serde(default)]
    pub group_name: Option<String>,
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
    #[serde(default)]
    pub groups: Vec<SharedChannelGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelImportResult {
    pub added_count: usize,
    pub updated_count: usize,
    pub skipped_count: usize,
    pub groups_added_count: usize,
    pub groups_updated_count: usize,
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
    BASE64_STANDARD.encode(input)
}

pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = input.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    let max_encoded_len = MAX_AVATAR_BYTES.div_ceil(3) * 4 + 16;
    if cleaned.len() > max_encoded_len {
        return Err("Ảnh đại diện vượt quá kích thước cho phép (2 MB).".to_string());
    }
    BASE64_STANDARD
        .decode(cleaned.as_bytes())
        .map_err(|_| "Dữ liệu base64 không hợp lệ.".to_string())
}

fn read_channel_avatars(app_data_dir: &Path, ch: &Channel) -> Vec<SharedChannelAvatar> {
    let Ok(dir) = safe_join_under(&app_data_dir.join("channel_images"), &ch.id) else {
        return Vec::new();
    };
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for fname in ch.avatar_images.iter().take(MAX_AVATARS_PER_CHANNEL) {
        if !is_safe_filename(fname) {
            continue;
        }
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
    groups: &[ChannelGroup],
    selected_ids: &[String],
    include_avatars: bool,
    include_groups: bool,
    app_data_dir: &Path,
) -> ChannelShareBundle {
    let selected_set: HashSet<&str> = selected_ids.iter().map(String::as_str).collect();
    let filter_by_id = !selected_set.is_empty();

    let mut ordered: Vec<&Channel> = channels
        .iter()
        .filter(|c| !filter_by_id || selected_set.contains(c.id.as_str()))
        .collect();
    ordered.sort_by(|a, b| a.created_at.cmp(&b.created_at));

    let export_all = !filter_by_id || ordered.len() == channels.len();
    let id_to_url: HashMap<&str, &str> = ordered
        .iter()
        .map(|ch| (ch.id.as_str(), ch.url.as_str()))
        .collect();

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
            is_starred: Some(ch.is_starred),
            title_include_keywords: ch.title_include_keywords.clone(),
            title_exclude_keywords: ch.title_exclude_keywords.clone(),
            auto_split_max_minutes_override: ch.auto_split_max_minutes_override,
            auto_split_max_mb_override: ch.auto_split_max_mb_override,
            avatars: if include_avatars {
                read_channel_avatars(app_data_dir, ch)
            } else {
                Vec::new()
            },
        })
        .collect();

    let shared_groups = if include_groups {
        let mut seen_urls: HashSet<String> = HashSet::new();
        groups
            .iter()
            .filter_map(|g| {
                let mut channel_urls = Vec::new();
                for cid in &g.channel_ids {
                    if let Some(&url) = id_to_url.get(cid.as_str()) {
                        let key = url.to_ascii_lowercase();
                        if seen_urls.insert(key) {
                            channel_urls.push(url.to_string());
                        }
                    }
                }
                if !export_all && channel_urls.is_empty() {
                    return None;
                }
                let trimmed_name = g.name.trim();
                let name = if trimmed_name.is_empty() {
                    "Nhóm mới".to_string()
                } else {
                    trimmed_name.to_string()
                };
                Some(SharedChannelGroup {
                    name,
                    collapsed: g.collapsed,
                    channel_urls,
                })
            })
            .collect()
    } else {
        Vec::new()
    };

    ChannelShareBundle {
        format: SHARE_BUNDLE_FORMAT.to_string(),
        version: SHARE_BUNDLE_VERSION,
        exported_at: Utc::now().to_rfc3339(),
        channels: entries,
        groups: shared_groups,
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

    let (entries, raw_groups): (Vec<SharedChannelEntry>, Vec<SharedChannelGroup>) =
        if trimmed.starts_with('{') {
            let bundle: ChannelShareBundle = serde_json::from_str(trimmed)
                .map_err(|e| format!("File/mã JSON không đúng định dạng chia sẻ kênh: {}", e))?;
            if bundle.format != SHARE_BUNDLE_FORMAT {
                return Err(
                    "File JSON này không phải gói chia sẻ kênh của StreamVault.".to_string(),
                );
            }
            (bundle.channels, bundle.groups)
        } else if trimmed.starts_with('[') {
            let list = serde_json::from_str(trimmed)
                .map_err(|e| format!("Danh sách JSON không hợp lệ: {}", e))?;
            (list, Vec::new())
        } else {
            let list = trimmed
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
                    is_starred: None,
                    title_include_keywords: Vec::new(),
                    title_exclude_keywords: Vec::new(),
                    auto_split_max_minutes_override: None,
                    auto_split_max_mb_override: None,
                    avatars: Vec::new(),
                })
                .collect();
            (list, Vec::new())
        };

    if entries.is_empty() {
        return Err("Không tìm thấy kênh nào trong dữ liệu vừa nạp.".to_string());
    }

    let mut cleaned_groups: Vec<SharedChannelGroup> = Vec::with_capacity(raw_groups.len());
    let mut url_to_group_name: HashMap<String, String> = HashMap::new();
    for g in raw_groups {
        let trimmed_name = g.name.trim();
        let name = if trimmed_name.is_empty() {
            if g.channel_urls.is_empty() {
                continue;
            }
            "Nhóm mới".to_string()
        } else {
            trimmed_name.to_string()
        };
        let mut channel_urls = Vec::with_capacity(g.channel_urls.len());
        for raw_u in g.channel_urls {
            let trimmed_u = raw_u.trim();
            if trimmed_u.is_empty() {
                continue;
            }
            let norm_url = match parse_channel_url(trimmed_u) {
                Ok(p) => p.normalized_url,
                Err(_) => trimmed_u.to_string(),
            };
            let norm_key = norm_url.to_ascii_lowercase();
            if url_to_group_name.contains_key(&norm_key) {
                continue;
            }
            url_to_group_name.insert(norm_key, name.clone());
            channel_urls.push(norm_url);
        }
        cleaned_groups.push(SharedChannelGroup {
            name,
            collapsed: g.collapsed,
            channel_urls,
        });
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
                    is_starred: entry.is_starred,
                    title_include_keywords: entry.title_include_keywords,
                    title_exclude_keywords: entry.title_exclude_keywords,
                    auto_split_max_minutes_override: entry
                        .auto_split_max_minutes_override
                        .filter(|&v| v > 0),
                    auto_split_max_mb_override: entry
                        .auto_split_max_mb_override
                        .filter(|&v| v > 0),
                    avatars_count: valid_avatars.len(),
                    avatars: valid_avatars,
                    group_name: url_to_group_name.get(&norm_key).cloned(),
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
                    is_starred: None,
                    title_include_keywords: Vec::new(),
                    title_exclude_keywords: Vec::new(),
                    auto_split_max_minutes_override: None,
                    auto_split_max_mb_override: None,
                    avatars_count: 0,
                    avatars: Vec::new(),
                    group_name: None,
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
        groups: cleaned_groups,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedGroupsResult {
    pub groups: Vec<ChannelGroup>,
    pub groups_added_count: usize,
    pub groups_updated_count: usize,
    pub changed: bool,
}

pub fn merge_imported_groups(
    existing_groups: &[ChannelGroup],
    incoming_groups: &[SharedChannelGroup],
    eligible_url_to_channel_id: &HashMap<String, String>,
) -> MergedGroupsResult {
    let mut result = existing_groups.to_vec();
    let mut groups_added_count = 0usize;
    let mut groups_updated_count = 0usize;
    let mut changed = false;

    for inc in incoming_groups {
        let trimmed_name = inc.name.trim();
        let target_name = if trimmed_name.is_empty() {
            if inc.channel_urls.is_empty() {
                continue;
            }
            "Nhóm mới".to_string()
        } else {
            trimmed_name.to_string()
        };

        let mut resolved_cids = Vec::new();
        let mut seen_resolved = HashSet::new();
        for raw_u in &inc.channel_urls {
            let trimmed_u = raw_u.trim();
            if trimmed_u.is_empty() {
                continue;
            }
            let norm_key = match parse_channel_url(trimmed_u) {
                Ok(p) => p.normalized_url.to_ascii_lowercase(),
                Err(_) => trimmed_u.to_ascii_lowercase(),
            };
            if let Some(cid) = eligible_url_to_channel_id.get(&norm_key) {
                if seen_resolved.insert(cid.clone()) {
                    resolved_cids.push(cid.clone());
                }
            }
        }

        if resolved_cids.is_empty() && !inc.channel_urls.is_empty() {
            continue;
        }

        let resolved_set: HashSet<&str> = resolved_cids.iter().map(String::as_str).collect();
        let existing_idx = result
            .iter()
            .position(|g| g.name.trim() == target_name.as_str());

        for (idx, g) in result.iter_mut().enumerate() {
            if Some(idx) == existing_idx {
                continue;
            }
            let before_len = g.channel_ids.len();
            g.channel_ids.retain(|cid| !resolved_set.contains(cid.as_str()));
            if g.channel_ids.len() != before_len {
                changed = true;
            }
        }

        if let Some(idx) = existing_idx {
            let target = &mut result[idx];
            let mut target_changed = false;
            for cid in resolved_cids {
                if !target.channel_ids.iter().any(|existing| existing == &cid) {
                    target.channel_ids.push(cid);
                    target_changed = true;
                }
            }
            if target_changed {
                groups_updated_count += 1;
                changed = true;
            }
        } else {
            result.push(ChannelGroup {
                id: uuid::Uuid::new_v4().to_string(),
                name: target_name,
                collapsed: inc.collapsed,
                channel_ids: resolved_cids,
            });
            groups_added_count += 1;
            changed = true;
        }
    }

    MergedGroupsResult {
        groups: result,
        groups_added_count,
        groups_updated_count,
        changed,
    }
}

pub async fn save_avatars_for_channel(
    app_data_dir: &Path,
    channel_id: &str,
    avatars: &[SharedChannelAvatar],
) -> Vec<String> {
    if avatars.is_empty() {
        return Vec::new();
    }
    let Ok(dir) = safe_join_under(&app_data_dir.join("channel_images"), channel_id) else {
        return Vec::new();
    };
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

        let bundle = build_share_bundle(&[ch1.clone(), ch2], &[], &["c1".to_string()], false, true, &tmp);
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
                is_starred: None,
                title_include_keywords: Vec::new(),
                title_exclude_keywords: Vec::new(),
                auto_split_max_minutes_override: None,
                auto_split_max_mb_override: None,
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

    #[test]
    fn export_and_import_preserves_and_merges_channel_groups() {
        let ch1 = sample_channel("c1", "https://www.twitch.tv/shroud", "Shroud");
        let ch2 = sample_channel("c2", "https://kick.com/xqc", "xQc");
        let ch3 = sample_channel("c3", "https://chaturbate.com/ginacali/", "ginacali");
        let groups = vec![
            ChannelGroup {
                id: "g1".to_string(),
                name: "Nhóm chính".to_string(),
                collapsed: true,
                channel_ids: vec!["c2".to_string(), "c1".to_string()],
            },
            ChannelGroup {
                id: "g2".to_string(),
                name: "Nhóm trống".to_string(),
                collapsed: false,
                channel_ids: Vec::new(),
            },
        ];
        let tmp = std::env::temp_dir();

        // Full export includes both populated and empty groups with exact channel order
        let bundle = build_share_bundle(
            &[ch1.clone(), ch2.clone(), ch3.clone()],
            &groups,
            &[],
            false,
            true,
            &tmp,
        );
        assert_eq!(bundle.groups.len(), 2);
        assert_eq!(bundle.groups[0].name, "Nhóm chính");
        assert!(bundle.groups[0].collapsed);
        assert_eq!(
            bundle.groups[0].channel_urls,
            vec!["https://kick.com/xqc", "https://www.twitch.tv/shroud"]
        );
        assert_eq!(bundle.groups[1].name, "Nhóm trống");
        assert!(bundle.groups[1].channel_urls.is_empty());

        // Partial export omits empty groups or unrelated groups
        let partial_bundle = build_share_bundle(
            &[ch1, ch2, ch3],
            &groups,
            &["c1".to_string()],
            false,
            true,
            &tmp,
        );
        assert_eq!(partial_bundle.groups.len(), 1);
        assert_eq!(
            partial_bundle.groups[0].channel_urls,
            vec!["https://www.twitch.tv/shroud"]
        );

        // Parse import preview maps group names onto preview items
        let json = serde_json::to_string_pretty(&bundle).unwrap();
        let preview = parse_import_source(&json, &[]).unwrap();
        assert_eq!(preview.groups.len(), 2);
        assert_eq!(
            preview
                .items
                .iter()
                .find(|i| i.display_name == "Shroud")
                .unwrap()
                .group_name
                .as_deref(),
            Some("Nhóm chính")
        );
        assert_eq!(
            preview
                .items
                .iter()
                .find(|i| i.display_name == "ginacali")
                .unwrap()
                .group_name,
            None
        );

        // Merge into existing groups (existing "Nhóm cũ" keeps unrelated channel, moves overlapping channel)
        let existing_groups = vec![ChannelGroup {
            id: "old-1".to_string(),
            name: "Nhóm cũ".to_string(),
            collapsed: false,
            channel_ids: vec!["new-c1".to_string(), "stay-id".to_string()],
        }];
        let mut eligible = HashMap::new();
        eligible.insert("https://www.twitch.tv/shroud".to_string(), "new-c1".to_string());
        eligible.insert("https://kick.com/xqc".to_string(), "new-c2".to_string());

        let merged = merge_imported_groups(&existing_groups, &preview.groups, &eligible);
        assert!(merged.changed);
        assert_eq!(merged.groups_added_count, 2);
        assert_eq!(merged.groups.len(), 3);
        assert_eq!(merged.groups[0].channel_ids, vec!["stay-id".to_string()]);
        assert_eq!(merged.groups[1].name, "Nhóm chính");
        assert!(merged.groups[1].collapsed);
        assert_eq!(
            merged.groups[1].channel_ids,
            vec!["new-c2".to_string(), "new-c1".to_string()]
        );
        assert_eq!(merged.groups[2].name, "Nhóm trống");
        assert!(merged.groups[2].channel_ids.is_empty());
    }

    #[test]
    fn decode_base64_rejects_oversized_avatar_payload() {
        let oversized = "A".repeat(4 * 1024 * 1024);
        let err = decode_base64(&oversized).unwrap_err();
        assert!(err.contains("2 MB"));
    }

    #[test]
    fn export_and_import_preserves_is_starred_flag() {
        let mut ch1 = sample_channel("c1", "https://www.twitch.tv/shroud", "Shroud");
        ch1.is_starred = true;
        let tmp = std::env::temp_dir();
        let bundle = build_share_bundle(&[ch1], &[], &[], false, false, &tmp);
        assert_eq!(bundle.channels[0].is_starred, Some(true));
        let json = serde_json::to_string(&bundle).unwrap();
        let preview = parse_import_source(&json, &[]).unwrap();
        assert_eq!(preview.items[0].is_starred, Some(true));
    }
}
