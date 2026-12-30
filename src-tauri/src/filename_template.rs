use crate::models::{FolderLayoutPreset, Platform};
use crate::platform::sanitize_filename_segment;
use chrono::{DateTime, Local};
use std::path::PathBuf;

pub const DEFAULT_FILENAME_TEMPLATE: &str = "{date}_{time}_p{part}";
const MAX_TITLE_SEGMENT_CHARS: usize = 55;
const MAX_STEM_CHARS: usize = 110;

#[derive(Debug, Clone)]
pub struct FilenameTemplateContext<'a> {
    pub platform: Platform,
    pub channel_name: &'a str,
    pub streamer_slug: &'a str,
    pub title: Option<&'a str>,
    pub part_number: u32,
    pub resolution: Option<&'a str>,
    pub started_at_local: DateTime<Local>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeywordFilterMatch {
    pub allowed: bool,
    pub reason: Option<String>,
}

fn sanitize_template_token_value(raw: &str, max_chars: usize) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(|c: char| c == '.' || c == ' ' || c == '_' || c == '-');
    trimmed.chars().take(max_chars).collect()
}

fn finalize_stem(raw: &str, fallback: &str) -> String {
    let replaced: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();

    // Collapse repeated separators created by empty placeholders (e.g. `2026-12-28__p1` -> `2026-12-28_p1`).
    let mut collapsed = String::with_capacity(replaced.len());
    let mut last_sep: Option<char> = None;
    for c in replaced.chars() {
        if matches!(c, '_' | '-') {
            if last_sep != Some(c) {
                collapsed.push(c);
                last_sep = Some(c);
            }
        } else {
            collapsed.push(c);
            last_sep = None;
        }
    }

    let trimmed = collapsed
        .trim_matches(|c: char| c == '.' || c == ' ' || c == '_' || c == '-')
        .chars()
        .take(MAX_STEM_CHARS)
        .collect::<String>()
        .trim_end_matches(|c: char| c == '.' || c == ' ' || c == '_' || c == '-')
        .to_string();

    if trimmed.is_empty() {
        return fallback.to_string();
    }

    // Check the base segment before any `.` so `CON.2026` / `NUL.mp4` are caught too.
    let base_device = trimmed.split('.').next().unwrap_or(&trimmed);
    let upper = base_device.trim().to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    ) {
        format!("{}_", trimmed)
    } else {
        trimmed
    }
}

/// Clamps a rendered stem so `dir/<stem>.mp4` stays safely under Windows `MAX_PATH`.
#[allow(dead_code)]
pub fn clamp_stem_for_max_path(dir: &std::path::Path, stem: &str, ext: &str) -> String {
    const SAFE_MAX_PATH_CHARS: usize = 240;
    let dir_len = dir.to_string_lossy().chars().count();
    let overhead = dir_len + 1 + ext.chars().count();
    let max_stem = SAFE_MAX_PATH_CHARS.saturating_sub(overhead).max(16);
    if stem.chars().count() <= max_stem {
        stem.to_string()
    } else {
        stem.chars()
            .take(max_stem)
            .collect::<String>()
            .trim_end_matches(|c: char| c == '.' || c == ' ' || c == '_' || c == '-')
            .to_string()
    }
}

fn render_tokens_single_pass(template: &str, lookup: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if let Some(rel_end) = template[i..].find('}') {
                let token = &template[i..=i + rel_end];
                if let Some((_, val)) = lookup.iter().find(|(k, _)| *k == token) {
                    out.push_str(val);
                    i += rel_end + 1;
                    continue;
                }
            }
        }
        let ch = template[i..].chars().next().unwrap_or('{');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn build_output_dir(
    save_dir: &str,
    preset: FolderLayoutPreset,
    ctx: &FilenameTemplateContext<'_>,
) -> PathBuf {
    let folder_source = if ctx.channel_name.trim().is_empty() {
        ctx.streamer_slug
    } else {
        ctx.channel_name
    };
    let channel_seg = sanitize_filename_segment(folder_source);
    let root = PathBuf::from(save_dir);
    match preset {
        FolderLayoutPreset::PlatformChannel => root.join(ctx.platform.as_str()).join(channel_seg),
        FolderLayoutPreset::ChannelOnly => root.join(channel_seg),
        FolderLayoutPreset::PlatformChannelYearMonth => {
            let ym = ctx.started_at_local.format("%Y-%m").to_string();
            root.join(ctx.platform.as_str()).join(channel_seg).join(ym)
        }
    }
}

pub fn render_filename_stem(template: &str, ctx: &FilenameTemplateContext<'_>) -> String {
    let date_val = ctx.started_at_local.format("%Y-%m-%d").to_string();
    let time_val = ctx.started_at_local.format("%H-%M-%S").to_string();
    let fallback = format!("{}_{}_p{}", date_val, time_val, ctx.part_number);

    let effective_tpl = if template.trim().is_empty() {
        DEFAULT_FILENAME_TEMPLATE
    } else {
        template.trim()
    };

    let channel_source = if ctx.channel_name.trim().is_empty() {
        ctx.streamer_slug
    } else {
        ctx.channel_name
    };
    let channel_val = sanitize_template_token_value(channel_source, 40);
    let platform_val = ctx.platform.as_str();
    let title_val = ctx
        .title
        .map(|t| sanitize_template_token_value(t, MAX_TITLE_SEGMENT_CHARS))
        .unwrap_or_default();
    let part_val = ctx.part_number.to_string();
    let res_val = ctx
        .resolution
        .map(|r| sanitize_template_token_value(r, 16))
        .unwrap_or_default();

    let rendered = render_tokens_single_pass(
        effective_tpl,
        &[
            ("{date}", &date_val),
            ("{time}", &time_val),
            ("{channel}", &channel_val),
            ("{platform}", platform_val),
            ("{title}", &title_val),
            ("{part}", &part_val),
            ("{res}", &res_val),
        ],
    );

    finalize_stem(&rendered, &fallback)
}

pub fn preview_filename(
    save_dir: &str,
    preset: FolderLayoutPreset,
    template: &str,
) -> String {
    let sample_dt = Local::now();
    let ctx = FilenameTemplateContext {
        platform: Platform::Twitch,
        channel_name: "TenKenhMau",
        streamer_slug: "tenkenhmau",
        title: Some("Choi game dem khuya - Rank Thach Dau"),
        part_number: 1,
        resolution: Some("1080p"),
        started_at_local: sample_dt,
    };
    let dir = build_output_dir(save_dir, preset, &ctx);
    let stem = render_filename_stem(template, &ctx);
    dir.join(format!("{}.mp4", stem)).to_string_lossy().to_string()
}

pub fn normalize_keywords(raw: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in raw {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if !out.iter().any(|existing: &String| existing.to_lowercase() == lower) {
            out.push(trimmed.to_string());
        }
    }
    out
}

pub fn evaluate_title_filter(
    title: Option<&str>,
    include: &[String],
    exclude: &[String],
) -> KeywordFilterMatch {
    let inc = normalize_keywords(include);
    let exc = normalize_keywords(exclude);
    if inc.is_empty() && exc.is_empty() {
        return KeywordFilterMatch {
            allowed: true,
            reason: None,
        };
    }

    let title_clean = title.map(str::trim).filter(|s| !s.is_empty());
    let title_lower = title_clean.map(|s| s.to_lowercase());

    if let Some(ref tl) = title_lower {
        for kw in &exc {
            if tl.contains(&kw.to_lowercase()) {
                return KeywordFilterMatch {
                    allowed: false,
                    reason: Some(format!("Tiêu đề chứa từ khóa loại trừ: \"{}\"", kw)),
                };
            }
        }
    }

    if !inc.is_empty() {
        match title_lower {
            None => {
                return KeywordFilterMatch {
                    allowed: false,
                    reason: Some("Chưa có tiêu đề live để khớp từ khóa bắt buộc".to_string()),
                };
            }
            Some(ref tl) => {
                let matched = inc.iter().any(|kw| tl.contains(&kw.to_lowercase()));
                if !matched {
                    return KeywordFilterMatch {
                        allowed: false,
                        reason: Some("Tiêu đề không khớp từ khóa yêu cầu".to_string()),
                    };
                }
            }
        }
    }

    KeywordFilterMatch {
        allowed: true,
        reason: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn sample_dt() -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 12, 28, 17, 5, 9)
            .single()
            .unwrap()
    }

    #[test]
    fn default_template_matches_legacy_output_format() {
        let ctx = FilenameTemplateContext {
            platform: Platform::Chaturbate,
            channel_name: "Alice",
            streamer_slug: "alice",
            title: Some("Hello world"),
            part_number: 2,
            resolution: Some("1080p"),
            started_at_local: sample_dt(),
        };
        assert_eq!(
            render_filename_stem(DEFAULT_FILENAME_TEMPLATE, &ctx),
            "2026-12-28_17-05-09_p2"
        );
        let dir = build_output_dir("D:\\Rec", FolderLayoutPreset::PlatformChannel, &ctx);
        assert!(dir.ends_with(PathBuf::from("chaturbate").join("Alice")));
    }

    #[test]
    fn template_handles_empty_title_unicode_and_windows_reserved_names() {
        let ctx_empty = FilenameTemplateContext {
            platform: Platform::YouTube,
            channel_name: "Kênh Việt",
            streamer_slug: "kenh_viet",
            title: None,
            part_number: 1,
            resolution: None,
            started_at_local: sample_dt(),
        };
        assert_eq!(
            render_filename_stem("{date}_{title}_p{part}", &ctx_empty),
            "2026-12-28_p1"
        );

        let long_title = "Buổi phát trực tiếp siêu dài: chơi game/leo rank? cực căng! *100%* ".repeat(4);
        let ctx_long = FilenameTemplateContext {
            title: Some(&long_title),
            ..ctx_empty
        };
        let rendered = render_filename_stem("{channel}_{title}_{date}", &ctx_long);
        assert!(rendered.chars().count() <= MAX_STEM_CHARS);
        assert!(!rendered.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*']));

        let ctx_reserved = FilenameTemplateContext {
            platform: Platform::Twitch,
            channel_name: "CON",
            streamer_slug: "con",
            title: None,
            part_number: 1,
            resolution: None,
            started_at_local: sample_dt(),
        };
        assert_eq!(render_filename_stem("{channel}", &ctx_reserved), "CON_");

        let ctx_dotted_reserved = FilenameTemplateContext {
            channel_name: "CON.2026",
            ..ctx_reserved
        };
        assert_eq!(
            render_filename_stem("{channel}", &ctx_dotted_reserved),
            "CON.2026_"
        );

        let ctx_literal_token = FilenameTemplateContext {
            title: Some("Test {date} {channel}"),
            ..ctx_empty
        };
        assert_eq!(
            render_filename_stem("{title}_p{part}", &ctx_literal_token),
            "Test {date} {channel}_p1"
        );
    }

    #[test]
    fn folder_layout_presets_build_safe_paths() {
        let ctx = FilenameTemplateContext {
            platform: Platform::Twitch,
            channel_name: "Shroud/../Admin",
            streamer_slug: "shroud",
            title: None,
            part_number: 1,
            resolution: Some("720p"),
            started_at_local: sample_dt(),
        };
        let p_only = build_output_dir("D:\\Rec", FolderLayoutPreset::ChannelOnly, &ctx);
        assert_eq!(p_only, PathBuf::from("D:\\Rec").join("Shroud_.._Admin"));
        let p_ym = build_output_dir("D:\\Rec", FolderLayoutPreset::PlatformChannelYearMonth, &ctx);
        assert_eq!(
            p_ym,
            PathBuf::from("D:\\Rec")
                .join("twitch")
                .join("Shroud_.._Admin")
                .join("2026-12")
        );
    }

    #[test]
    fn keyword_filter_evaluates_include_and_exclude_rules() {
        let inc = vec!["Valorant".to_string(), "CS2".to_string()];
        let exc = vec!["rerun".to_string(), "AFK".to_string()];

        assert!(evaluate_title_filter(Some("Playing VALORANT ranked"), &inc, &exc).allowed);
        let excluded = evaluate_title_filter(Some("Valorant RERUN 24/7"), &inc, &exc);
        assert!(!excluded.allowed);
        assert!(excluded.reason.unwrap().contains("rerun"));

        let missing_inc = evaluate_title_filter(Some("Just chatting"), &inc, &exc);
        assert!(!missing_inc.allowed);

        let no_title_with_inc = evaluate_title_filter(None, &inc, &exc);
        assert!(!no_title_with_inc.allowed);

        let no_title_exc_only = evaluate_title_filter(None, &[], &exc);
        assert!(no_title_exc_only.allowed);

        assert!(evaluate_title_filter(None, &[], &[]).allowed);
    }
}
