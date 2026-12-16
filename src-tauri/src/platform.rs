use crate::models::{Platform, PlatformSpec};
use regex::Regex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedChannel {
    pub normalized_url: String,
    pub platform: Platform,
    pub streamer_slug: String,
    pub default_display_name: String,
}

pub fn supported_platform_specs() -> Vec<PlatformSpec> {
    let entries: &[(Platform, &str, &str, &str, &str)] = &[
        (Platform::Chaturbate, "Chaturbate", "CB", "Cam / 18+", "https://chaturbate.com/ten_phong/"),
        (Platform::Stripchat, "Stripchat", "SC", "Cam / 18+", "https://stripchat.com/ten_phong"),
        (Platform::BongaCams, "BongaCams", "BC", "Cam / 18+", "https://bongacams.com/ten_phong"),
        (Platform::Cam4, "CAM4", "C4", "Cam / 18+", "https://www.cam4.com/ten_phong"),
        (Platform::CamSoda, "CamSoda", "CS", "Cam / 18+", "https://www.camsoda.com/ten_phong"),
        (Platform::YouTube, "YouTube", "YT", "Phổ biến & Gaming", "https://www.youtube.com/@ten_kenh/live"),
        (Platform::Twitch, "Twitch", "TW", "Phổ biến & Gaming", "https://www.twitch.tv/ten_kenh"),
        (Platform::Kick, "Kick", "KK", "Phổ biến & Gaming", "https://kick.com/ten_kenh"),
        (Platform::Rumble, "Rumble", "RB", "Phổ biến & Gaming", "https://rumble.com/c/ten_kenh"),
        (Platform::Trovo, "Trovo", "TV", "Phổ biến & Gaming", "https://trovo.live/s/ten_kenh"),
        (Platform::VkPlay, "VK Play Live", "VK", "Phổ biến & Gaming", "https://live.vkplay.ru/ten_kenh"),
        (Platform::TikTok, "TikTok Live", "TT", "Mạng xã hội", "https://www.tiktok.com/@ten_kenh/live"),
        (Platform::Facebook, "Facebook Live", "FB", "Mạng xã hội", "https://www.facebook.com/ten_page/live"),
        (Platform::Instagram, "Instagram Live", "IG", "Mạng xã hội", "https://www.instagram.com/ten_kenh/live/"),
        (Platform::Twitter, "X / Twitter", "X", "Mạng xã hội", "https://x.com/i/broadcasts/..."),
        (Platform::Bigo, "Bigo Live", "BG", "Châu Á", "https://www.bigo.tv/12345678"),
        (Platform::Bilibili, "Bilibili Live", "BL", "Châu Á", "https://live.bilibili.com/123456"),
        (Platform::Douyin, "Douyin Live", "DY", "Châu Á", "https://live.douyin.com/123456789"),
        (Platform::Huya, "Huya", "HY", "Châu Á", "https://www.huya.com/123456"),
        (Platform::Douyu, "Douyu", "DU", "Châu Á", "https://www.douyu.com/123456"),
        (Platform::Soop, "SOOP (AfreecaTV)", "SP", "Châu Á", "https://play.soop.co.kr/ten_kenh"),
        (Platform::TwitCasting, "TwitCasting", "TC", "Châu Á", "https://twitcasting.tv/ten_kenh"),
        (Platform::NicoNico, "NicoNico Live", "NN", "Châu Á", "https://live.nicovideo.jp/watch/lv..."),
        (Platform::DirectStream, "Luồng trực tiếp", "RAW", "Luồng trực tiếp & Khác", "https://.../stream.m3u8 hoặc rtmp://..."),
        (Platform::Generic, "Trang khác (yt-dlp)", "WEB", "Luồng trực tiếp & Khác", "Bất kỳ URL phát live nào"),
    ];

    entries
        .iter()
        .map(|&(id, label, short_tag, category, url_example)| PlatformSpec {
            id,
            label: label.to_string(),
            short_tag: short_tag.to_string(),
            category: category.to_string(),
            default_impersonate: id.default_impersonate(),
            min_poll_secs: id.min_poll_secs(),
            supports_streamlink: id.supports_streamlink(),
            url_example: url_example.to_string(),
        })
        .collect()
}

pub fn sanitize_filename_segment(s: &str) -> String {
    let cleaned: String = s
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ');
    let result: String = trimmed.chars().take(64).collect();
    if result.is_empty() {
        return "stream".to_string();
    }
    let upper = result.to_ascii_uppercase();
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
        format!("{}_", result)
    } else {
        result
    }
}

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{}", domain))
}

fn is_bongacams_mirror(host: &str) -> bool {
    if host_matches(host, "bongacams.com")
        || host_matches(host, "bongacams.net")
        || host_matches(host, "bongacams.org")
        || host_matches(host, "bongacams.live")
    {
        return true;
    }
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:[a-z0-9-]+\.)?bongacams\d+\.(?:com|net|org)$").expect("valid regex")
    })
    .is_match(host)
}

pub fn parse_channel_url(raw_url: &str) -> Result<ParsedChannel, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("Vui lòng nhập đường dẫn URL.".to_string());
    }

    let lower_trimmed = trimmed.to_lowercase();
    // 0. Direct non-HTTP raw protocols (rtmp://, rtmps://, rtsp://)
    if lower_trimmed.starts_with("rtmp://")
        || lower_trimmed.starts_with("rtmps://")
        || lower_trimmed.starts_with("rtsp://")
    {
        let after = trimmed.split_once("://").map(|(_, r)| r).unwrap_or(trimmed);
        let seg = after
            .split(['?', '#'])
            .next()
            .unwrap_or("")
            .split('/')
            .rfind(|s| !s.is_empty())
            .unwrap_or("direct_stream");
        let slug = sanitize_filename_segment(seg);
        return Ok(ParsedChannel {
            normalized_url: trimmed.to_string(),
            platform: Platform::DirectStream,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    let with_scheme = if lower_trimmed.starts_with("http://") || lower_trimmed.starts_with("https://")
    {
        trimmed.to_string()
    } else {
        format!("https://{}", trimmed)
    };

    let after_scheme = with_scheme
        .split_once("://")
        .map(|(_, rest)| rest)
        .ok_or_else(|| "URL không hợp lệ.".to_string())?;

    let (host_port, rest_path) = match after_scheme.split_once('/') {
        Some((h, p)) => (h, p),
        None => (after_scheme, ""),
    };

    let host = host_port.split(':').next().unwrap_or("").to_lowercase();
    if host.is_empty() || !host.contains('.') {
        return Err("Tên miền URL không hợp lệ.".to_string());
    }

    let path_only = rest_path.split(['?', '#']).next().unwrap_or("");
    let path_lower = path_only.to_lowercase();
    let segments: Vec<&str> = path_only.split('/').filter(|s| !s.is_empty()).collect();

    // Direct HTTP raw stream (.m3u8 / .flv)
    if path_lower.ends_with(".m3u8") || path_lower.ends_with(".flv") {
        let stem = segments
            .last()
            .copied()
            .unwrap_or("direct_stream")
            .trim_end_matches(".m3u8")
            .trim_end_matches(".flv");
        let slug = sanitize_filename_segment(&format!("{}_{}", host.replace('.', "_"), stem));
        let display = stem.to_string();
        return Ok(ParsedChannel {
            normalized_url: with_scheme,
            platform: Platform::DirectStream,
            streamer_slug: slug,
            default_display_name: display,
        });
    }

    // 1. Chaturbate
    if host_matches(&host, "chaturbate.com")
        || host_matches(&host, "chaturbate.eu")
        || host_matches(&host, "chaturbate.org")
    {
        let query_broadcaster = if segments
            .first()
            .map(|s| s.eq_ignore_ascii_case("fullvideo"))
            .unwrap_or(false)
        {
            Regex::new(r"[?&]b=([A-Za-z0-9._-]+)")
                .ok()
                .and_then(|re| re.captures(&with_scheme))
                .and_then(|c| c.get(1))
                .map(|m| m.as_str())
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        let username = match (query_broadcaster, segments.as_slice()) {
            (Some(user), _) => user,
            (None, ["p", user, ..]) | (None, ["b", user, ..]) => *user,
            (None, [user, ..]) => *user,
            (None, []) => return Err("URL Chaturbate thiếu tên phòng/streamer.".to_string()),
        };
        let reserved = [
            "accounts",
            "affiliates",
            "tags",
            "spy-on-cams",
            "female-cams",
            "male-cams",
            "couple-cams",
            "trans-cams",
            "followed-cams",
            "new-cams",
            "north-american-cams",
            "euro-russian-cams",
            "asian-cams",
            "south-american-cams",
            "fullvideo",
        ];
        if reserved.contains(&username.to_lowercase().as_str()) {
            return Err("Đây là trang danh mục, hãy dán link phòng của streamer Chaturbate.".to_string());
        }
        let slug = sanitize_filename_segment(&username.to_lowercase());
        return Ok(ParsedChannel {
            normalized_url: format!("https://chaturbate.com/{}/", slug),
            platform: Platform::Chaturbate,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 2. Stripchat (including official mirrors)
    if host_matches(&host, "stripchat.com")
        || host_matches(&host, "stripchat.global")
        || host_matches(&host, "stripchatgirls.com")
        || host_matches(&host, "stripchat.live")
        || host_matches(&host, "xhamsterlive.com")
    {
        let user = match segments.as_slice() {
            [prefix, u, ..]
                if matches!(
                    prefix.to_ascii_lowercase().as_str(),
                    "cams" | "girls" | "couples" | "men" | "trans" | "user"
                ) =>
            {
                *u
            }
            [u, ..] => {
                let lower = u.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "cams" | "girls" | "couples" | "men" | "trans" | "user" | "tags" | "category"
                ) {
                    return Err("Đây là trang danh mục, hãy dán link phòng của streamer Stripchat.".to_string());
                }
                *u
            }
            [] => return Err("URL Stripchat thiếu tên phòng.".to_string()),
        };
        let slug = sanitize_filename_segment(&user.to_lowercase());
        return Ok(ParsedChannel {
            normalized_url: format!("https://stripchat.com/{}", slug),
            platform: Platform::Stripchat,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 3. BongaCams (including regional & numbered mirrors)
    if is_bongacams_mirror(&host) {
        let user = match segments.as_slice() {
            [prefix, u, ..] if prefix.eq_ignore_ascii_case("profile") => *u,
            [u, ..] => {
                if u.eq_ignore_ascii_case("profile") {
                    return Err("URL BongaCams thiếu tên phòng.".to_string());
                }
                *u
            }
            [] => return Err("URL BongaCams thiếu tên phòng.".to_string()),
        };
        let slug = sanitize_filename_segment(&user.to_lowercase());
        return Ok(ParsedChannel {
            normalized_url: format!("https://bongacams.com/{}", slug),
            platform: Platform::BongaCams,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 4. CAM4
    if host_matches(&host, "cam4.com")
        || host_matches(&host, "cam4.eu")
        || host_matches(&host, "cam4.org")
    {
        let user = segments
            .first()
            .copied()
            .ok_or_else(|| "URL CAM4 thiếu tên phòng.".to_string())?;
        let slug = sanitize_filename_segment(&user.to_lowercase());
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.cam4.com/{}", slug),
            platform: Platform::Cam4,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 5. CamSoda
    if host_matches(&host, "camsoda.com") {
        let user = segments
            .first()
            .copied()
            .ok_or_else(|| "URL CamSoda thiếu tên phòng.".to_string())?;
        let slug = sanitize_filename_segment(&user.to_lowercase());
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.camsoda.com/{}", slug),
            platform: Platform::CamSoda,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 6. YouTube
    if host_matches(&host, "youtube.com") || host == "youtu.be" {
        if host == "youtu.be" {
            let vid = segments.first().copied().unwrap_or("youtube_live");
            let slug = sanitize_filename_segment(vid);
            return Ok(ParsedChannel {
                normalized_url: with_scheme,
                platform: Platform::YouTube,
                streamer_slug: slug.clone(),
                default_display_name: slug,
            });
        }

        if let Some(first) = segments.first().copied() {
            if first.starts_with('@') {
                let handle = first.trim_start_matches('@');
                let slug = sanitize_filename_segment(handle);
                return Ok(ParsedChannel {
                    normalized_url: format!("https://www.youtube.com/{}/live", first),
                    platform: Platform::YouTube,
                    streamer_slug: slug,
                    default_display_name: first.to_string(),
                });
            }
            if (first == "channel" || first == "c" || first == "user") && segments.len() >= 2 {
                let name = segments[1];
                let slug = sanitize_filename_segment(name);
                return Ok(ParsedChannel {
                    normalized_url: format!("https://www.youtube.com/{}/{}/live", first, name),
                    platform: Platform::YouTube,
                    streamer_slug: slug,
                    default_display_name: name.to_string(),
                });
            }
            if first == "live" && segments.len() >= 2 {
                let slug = sanitize_filename_segment(segments[1]);
                return Ok(ParsedChannel {
                    normalized_url: with_scheme,
                    platform: Platform::YouTube,
                    streamer_slug: slug.clone(),
                    default_display_name: slug,
                });
            }
        }

        let v_re = Regex::new(r"[?&]v=([A-Za-z0-9_-]+)").ok();
        let slug = v_re
            .and_then(|re| re.captures(&with_scheme))
            .and_then(|c| c.get(1))
            .map(|m| sanitize_filename_segment(m.as_str()))
            .unwrap_or_else(|| "youtube_stream".to_string());

        return Ok(ParsedChannel {
            normalized_url: with_scheme,
            platform: Platform::YouTube,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 7. Twitch
    if host_matches(&host, "twitch.tv") {
        let user = match segments.as_slice() {
            [prefix, u, ..] if prefix.eq_ignore_ascii_case("popout") => *u,
            [u, ..] => {
                let lower = u.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "directory" | "videos" | "settings" | "downloads" | "subscriptions" | "popout"
                ) {
                    return Err("Đây là trang danh mục/hệ thống, hãy dán link kênh Twitch của streamer.".to_string());
                }
                *u
            }
            [] => return Err("URL Twitch thiếu tên kênh.".to_string()),
        };
        let slug = sanitize_filename_segment(&user.to_lowercase());
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.twitch.tv/{}", slug),
            platform: Platform::Twitch,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 8. Kick
    if host_matches(&host, "kick.com") {
        let user = segments
            .first()
            .copied()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "URL Kick thiếu tên kênh.".to_string())?;
        if matches!(
            user.to_ascii_lowercase().as_str(),
            "categories" | "browse" | "following"
        ) {
            return Err("Đây là trang danh mục, hãy dán link kênh Kick của streamer.".to_string());
        }
        let slug = sanitize_filename_segment(&user.to_lowercase());
        return Ok(ParsedChannel {
            normalized_url: format!("https://kick.com/{}", slug),
            platform: Platform::Kick,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 9. TikTok Live
    if host_matches(&host, "tiktok.com") {
        let user = match segments.as_slice() {
            [prefix, u, ..] if prefix.eq_ignore_ascii_case("live") => *u,
            [u, ..] => *u,
            [] => return Err("URL TikTok thiếu @username.".to_string()),
        };
        let clean_handle = user.trim_start_matches('@');
        if clean_handle.is_empty() || clean_handle.eq_ignore_ascii_case("live") {
            return Err("URL TikTok thiếu tên kênh.".to_string());
        }
        let slug = sanitize_filename_segment(&clean_handle.to_lowercase());
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.tiktok.com/@{}/live", slug),
            platform: Platform::TikTok,
            streamer_slug: slug.clone(),
            default_display_name: format!("@{}", slug),
        });
    }

    // 10. Facebook Live
    if host_matches(&host, "facebook.com") || host == "fb.watch" || host == "fb.gg" {
        if segments
            .first()
            .map(|s| s.eq_ignore_ascii_case("profile.php"))
            .unwrap_or(false)
        {
            let id_re = Regex::new(r"[?&]id=([A-Za-z0-9._-]+)").ok();
            let id = id_re
                .and_then(|re| re.captures(&with_scheme))
                .and_then(|c| c.get(1))
                .map(|m| m.as_str())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "URL trang cá nhân Facebook thiếu tham số id=...".to_string())?;
            let slug = sanitize_filename_segment(&format!("fb_{}", id));
            return Ok(ParsedChannel {
                normalized_url: format!("https://www.facebook.com/{}/live", id),
                platform: Platform::Facebook,
                streamer_slug: slug.clone(),
                default_display_name: slug,
            });
        }

        if segments
            .first()
            .map(|s| s.eq_ignore_ascii_case("people"))
            .unwrap_or(false)
            && segments.len() >= 3
        {
            let name = segments[1];
            let id = segments[2];
            let slug = sanitize_filename_segment(&format!("fb_{}", id));
            let display = sanitize_filename_segment(name);
            return Ok(ParsedChannel {
                normalized_url: format!("https://www.facebook.com/{}/live", id),
                platform: Platform::Facebook,
                streamer_slug: slug,
                default_display_name: display,
            });
        }

        let is_direct_watch = segments.first().map(|s| *s == "watch" || *s == "videos" || *s == "share").unwrap_or(false)
            || host == "fb.watch";
        if is_direct_watch {
            let slug = sanitize_filename_segment(
                segments.last().copied().unwrap_or("facebook_live"),
            );
            return Ok(ParsedChannel {
                normalized_url: with_scheme,
                platform: Platform::Facebook,
                streamer_slug: slug.clone(),
                default_display_name: slug,
            });
        }
        let page = segments
            .first()
            .copied()
            .ok_or_else(|| "URL Facebook thiếu tên trang/kênh.".to_string())?;
        let slug = sanitize_filename_segment(page);
        let normalized = format!("https://www.facebook.com/{}/live", page);
        return Ok(ParsedChannel {
            normalized_url: normalized,
            platform: Platform::Facebook,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 11. Instagram Live
    if host_matches(&host, "instagram.com") {
        let user = segments
            .first()
            .copied()
            .ok_or_else(|| "URL Instagram thiếu tên tài khoản.".to_string())?;
        let slug = sanitize_filename_segment(&user.to_lowercase());
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.instagram.com/{}/live/", slug),
            platform: Platform::Instagram,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 12. X / Twitter
    if host_matches(&host, "x.com") || host_matches(&host, "twitter.com") {
        let slug = sanitize_filename_segment(
            segments.last().copied().unwrap_or("x_live"),
        );
        return Ok(ParsedChannel {
            normalized_url: with_scheme,
            platform: Platform::Twitter,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 13. Bigo Live
    if host_matches(&host, "bigo.tv") {
        let room = segments
            .last()
            .copied()
            .ok_or_else(|| "URL Bigo Live thiếu ID phòng.".to_string())?;
        let slug = sanitize_filename_segment(room);
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.bigo.tv/{}", slug),
            platform: Platform::Bigo,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 14. Bilibili Live
    if host_matches(&host, "bilibili.com") {
        let room = segments
            .first()
            .copied()
            .ok_or_else(|| "URL Bilibili Live thiếu mã phòng.".to_string())?;
        let slug = sanitize_filename_segment(room);
        let normalized = if host.starts_with("live.") {
            format!("https://live.bilibili.com/{}", slug)
        } else {
            with_scheme
        };
        return Ok(ParsedChannel {
            normalized_url: normalized,
            platform: Platform::Bilibili,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 15. Douyin Live
    if host_matches(&host, "douyin.com") {
        let room = segments
            .last()
            .copied()
            .ok_or_else(|| "URL Douyin Live thiếu mã phòng.".to_string())?;
        let slug = sanitize_filename_segment(room);
        let normalized = if host.starts_with("live.") {
            format!("https://live.douyin.com/{}", slug)
        } else {
            with_scheme
        };
        return Ok(ParsedChannel {
            normalized_url: normalized,
            platform: Platform::Douyin,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 16. Huya
    if host_matches(&host, "huya.com") {
        let room = segments
            .first()
            .copied()
            .ok_or_else(|| "URL Huya thiếu mã phòng.".to_string())?;
        let slug = sanitize_filename_segment(room);
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.huya.com/{}", slug),
            platform: Platform::Huya,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 17. Douyu
    if host_matches(&host, "douyu.com") {
        let room = segments
            .last()
            .copied()
            .ok_or_else(|| "URL Douyu thiếu mã phòng.".to_string())?;
        let slug = sanitize_filename_segment(room);
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.douyu.com/{}", slug),
            platform: Platform::Douyu,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 18. SOOP (formerly AfreecaTV)
    if host_matches(&host, "soop.co.kr")
        || host_matches(&host, "sooplive.co.kr")
        || host_matches(&host, "afreecatv.com")
    {
        let user = segments
            .first()
            .copied()
            .ok_or_else(|| "URL SOOP thiếu tên kênh.".to_string())?;
        let slug = sanitize_filename_segment(user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://play.soop.co.kr/{}", slug),
            platform: Platform::Soop,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 19. Rumble
    if host_matches(&host, "rumble.com") {
        let name = segments.last().copied().unwrap_or("rumble_live");
        let slug = sanitize_filename_segment(name);
        return Ok(ParsedChannel {
            normalized_url: with_scheme,
            platform: Platform::Rumble,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 20. Trovo
    if host_matches(&host, "trovo.live") {
        let user = match segments.as_slice() {
            ["s", u, ..] => *u,
            [u, ..] => *u,
            [] => return Err("URL Trovo thiếu tên kênh.".to_string()),
        };
        let slug = sanitize_filename_segment(user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://trovo.live/s/{}", slug),
            platform: Platform::Trovo,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 21. TwitCasting
    if host_matches(&host, "twitcasting.tv") {
        let user = segments
            .first()
            .copied()
            .ok_or_else(|| "URL TwitCasting thiếu tên kênh.".to_string())?;
        let slug = sanitize_filename_segment(user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://twitcasting.tv/{}", slug),
            platform: Platform::TwitCasting,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 22. NicoNico Live
    if host_matches(&host, "nicovideo.jp") {
        let name = segments.last().copied().unwrap_or("niconico_live");
        let slug = sanitize_filename_segment(name);
        return Ok(ParsedChannel {
            normalized_url: with_scheme,
            platform: Platform::NicoNico,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 23. VK Play Live
    if host_matches(&host, "vkplay.ru") || host_matches(&host, "vkvideo.ru") || host_matches(&host, "live.vk.com") {
        let user = segments
            .first()
            .copied()
            .ok_or_else(|| "URL VK Play thiếu tên kênh.".to_string())?;
        let slug = sanitize_filename_segment(user);
        return Ok(ParsedChannel {
            normalized_url: with_scheme,
            platform: Platform::VkPlay,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 24. Generic fallback
    let candidate = segments
        .last()
        .copied()
        .filter(|s| !s.is_empty())
        .unwrap_or(host.as_str())
        .to_string();
    let slug = sanitize_filename_segment(&format!("{}_{}", host.replace('.', "_"), candidate));
    Ok(ParsedChannel {
        normalized_url: with_scheme,
        platform: Platform::Generic,
        streamer_slug: slug,
        default_display_name: candidate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chaturbate_and_cam_variants() {
        let p1 = parse_channel_url("https://chaturbate.com/Alice_Live/").unwrap();
        assert_eq!(p1.platform, Platform::Chaturbate);
        assert_eq!(p1.streamer_slug, "alice_live");
        assert_eq!(p1.normalized_url, "https://chaturbate.com/alice_live/");

        let p2 = parse_channel_url("chaturbate.com/p/BobCam/?tab=bio").unwrap();
        assert_eq!(p2.platform, Platform::Chaturbate);
        assert_eq!(p2.streamer_slug, "bobcam");

        let sc = parse_channel_url("https://stripchat.com/LunaStar").unwrap();
        assert_eq!(sc.platform, Platform::Stripchat);
        assert_eq!(sc.normalized_url, "https://stripchat.com/lunastar");

        let bc = parse_channel_url("https://bongacams.com/Mia_Cam").unwrap();
        assert_eq!(bc.platform, Platform::BongaCams);
        assert_eq!(bc.streamer_slug, "mia_cam");

        let sc_mirror = parse_channel_url("https://vi.stripchat.global/LunaStar").unwrap();
        assert_eq!(sc_mirror.platform, Platform::Stripchat);
        assert_eq!(sc_mirror.normalized_url, "https://stripchat.com/lunastar");

        let xhl = parse_channel_url("https://xhamsterlive.com/VeraLive").unwrap();
        assert_eq!(xhl.platform, Platform::Stripchat);
        assert_eq!(xhl.normalized_url, "https://stripchat.com/veralive");

        let bc_num = parse_channel_url("https://vi.bongacams12.com/NinaHot").unwrap();
        assert_eq!(bc_num.platform, Platform::BongaCams);
        assert_eq!(bc_num.normalized_url, "https://bongacams.com/ninahot");

        let c4_eu = parse_channel_url("https://cam4.eu/AlexCam").unwrap();
        assert_eq!(c4_eu.platform, Platform::Cam4);
        assert_eq!(c4_eu.normalized_url, "https://www.cam4.com/alexcam");
    }

    #[test]
    fn parses_major_global_social_asian_and_direct_urls() {
        let yt = parse_channel_url("https://www.youtube.com/@LofiGirl").unwrap();
        assert_eq!(yt.platform, Platform::YouTube);
        assert_eq!(yt.normalized_url, "https://www.youtube.com/@LofiGirl/live");

        let yt_id = parse_channel_url("https://www.youtube.com/watch?v=_k_VB4vnHJs").unwrap();
        assert_eq!(yt_id.streamer_slug, "_k_VB4vnHJs");

        let tw = parse_channel_url("https://twitch.tv/Shroud").unwrap();
        assert_eq!(tw.platform, Platform::Twitch);

        let kk = parse_channel_url("https://kick.com/xQc").unwrap();
        assert_eq!(kk.platform, Platform::Kick);
        assert_eq!(kk.normalized_url, "https://kick.com/xqc");

        let tt = parse_channel_url("https://www.tiktok.com/@mixigaming").unwrap();
        assert_eq!(tt.platform, Platform::TikTok);
        assert_eq!(tt.normalized_url, "https://www.tiktok.com/@mixigaming/live");

        let fb = parse_channel_url("https://www.facebook.com/MixiGaming").unwrap();
        assert_eq!(fb.platform, Platform::Facebook);
        assert_eq!(fb.normalized_url, "https://www.facebook.com/MixiGaming/live");

        let fb_profile = parse_channel_url("https://www.facebook.com/profile.php?id=1000123456789").unwrap();
        assert_eq!(fb_profile.platform, Platform::Facebook);
        assert_eq!(fb_profile.normalized_url, "https://www.facebook.com/1000123456789/live");
        assert_eq!(fb_profile.streamer_slug, "fb_1000123456789");

        let fb_profile_tab = parse_channel_url("https://www.facebook.com/profile.php?id=1000123456789&sk=about").unwrap();
        assert_eq!(fb_profile_tab.normalized_url, "https://www.facebook.com/1000123456789/live");

        let fb_people = parse_channel_url("https://www.facebook.com/people/Nguyen-Van-A/1000123456789/").unwrap();
        assert_eq!(fb_people.platform, Platform::Facebook);
        assert_eq!(fb_people.normalized_url, "https://www.facebook.com/1000123456789/live");
        assert_eq!(fb_people.streamer_slug, "fb_1000123456789");
        assert_eq!(fb_people.default_display_name, "Nguyen-Van-A");

        let bg = parse_channel_url("https://www.bigo.tv/987654").unwrap();
        assert_eq!(bg.platform, Platform::Bigo);

        let bl = parse_channel_url("https://live.bilibili.com/21452505").unwrap();
        assert_eq!(bl.platform, Platform::Bilibili);

        let dy = parse_channel_url("https://live.douyin.com/12345678").unwrap();
        assert_eq!(dy.platform, Platform::Douyin);

        let sp = parse_channel_url("https://play.soop.co.kr/streamer1").unwrap();
        assert_eq!(sp.platform, Platform::Soop);

        let tr = parse_channel_url("https://trovo.live/s/ProGamer").unwrap();
        assert_eq!(tr.platform, Platform::Trovo);

        let hls = parse_channel_url("https://cdn.example.com/live/master.m3u8?token=abc").unwrap();
        assert_eq!(hls.platform, Platform::DirectStream);

        let rtmp = parse_channel_url("rtmp://live.example.com/app/stream1").unwrap();
        assert_eq!(rtmp.platform, Platform::DirectStream);
    }

    #[test]
    fn sanitizes_windows_illegal_chars() {
        let s = sanitize_filename_segment("bad<name>:test*?.");
        assert!(!s.contains('<'));
        assert!(!s.contains(':'));
        assert!(!s.contains('*'));
        assert!(!s.contains('?'));
    }

    #[test]
    fn parses_extended_channel_url_variants_and_rejects_categories() {
        let sc_cat = parse_channel_url("https://stripchat.com/girls/LunaStar").unwrap();
        assert_eq!(sc_cat.platform, Platform::Stripchat);
        assert_eq!(sc_cat.streamer_slug, "lunastar");
        assert_eq!(sc_cat.normalized_url, "https://stripchat.com/lunastar");

        let sc_user = parse_channel_url("https://stripchat.com/user/LunaStar").unwrap();
        assert_eq!(sc_user.streamer_slug, "lunastar");
        assert!(parse_channel_url("https://stripchat.com/girls").is_err());

        let bc_prof = parse_channel_url("https://bongacams.com/profile/Mia_Cam").unwrap();
        assert_eq!(bc_prof.platform, Platform::BongaCams);
        assert_eq!(bc_prof.streamer_slug, "mia_cam");

        let cb_fv = parse_channel_url("https://chaturbate.com/fullvideo/?b=Alice_Live").unwrap();
        assert_eq!(cb_fv.platform, Platform::Chaturbate);
        assert_eq!(cb_fv.streamer_slug, "alice_live");
        assert!(parse_channel_url("https://chaturbate.com/followed-cams/").is_err());

        let tw_pop = parse_channel_url("https://www.twitch.tv/popout/Shroud/chat").unwrap();
        assert_eq!(tw_pop.platform, Platform::Twitch);
        assert_eq!(tw_pop.streamer_slug, "shroud");
        assert!(parse_channel_url("https://www.twitch.tv/directory").is_err());

        assert!(parse_channel_url("https://kick.com/browse").is_err());

        let tt_live = parse_channel_url("https://www.tiktok.com/live/@MixiGaming").unwrap();
        assert_eq!(tt_live.platform, Platform::TikTok);
        assert_eq!(tt_live.normalized_url, "https://www.tiktok.com/@mixigaming/live");
    }
}
