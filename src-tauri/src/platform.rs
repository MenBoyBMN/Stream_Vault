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
        (Platform::YouTube, "YouTube", "YT", "Phổ biến & Gaming", "https://www.youtube.com/@ten_kenh/live"),
        (Platform::Twitch, "Twitch", "TW", "Phổ biến & Gaming", "https://www.twitch.tv/ten_kenh"),
        (Platform::Kick, "Kick", "KK", "Phổ biến & Gaming", "https://kick.com/ten_kenh"),
        (Platform::TikTok, "TikTok Live", "TT", "Mạng xã hội", "https://www.tiktok.com/@ten_kenh/live"),
        (Platform::Facebook, "Facebook Live", "FB", "Mạng xã hội", "https://www.facebook.com/ten_page/live"),
        (Platform::Bigo, "Bigo Live", "BG", "Châu Á", "https://www.bigo.tv/12345678"),
        (Platform::Bilibili, "Bilibili Live", "BL", "Châu Á", "https://live.bilibili.com/123456"),
        (Platform::TwitCasting, "TwitCasting", "TC", "Châu Á", "https://twitcasting.tv/ten_kenh"),
        (Platform::DirectStream, "Luồng trực tiếp", "RAW", "Luồng trực tiếp & Khác", "https://.../stream.m3u8, rtmp://... hoặc rtsp://..."),
        (Platform::Generic, "Trang khác (yt-dlp)", "WEB", "Luồng trực tiếp & Khác", "Bất kỳ URL phát live nào"),
        (Platform::Chaturbate, "Chaturbate", "CB", "Mở rộng (18+)", "https://chaturbate.com/ten_phong/"),
        (Platform::Stripchat, "Stripchat", "SC", "Mở rộng (18+)", "https://stripchat.com/ten_phong"),
        (Platform::BongaCams, "BongaCams", "BC", "Mở rộng (18+)", "https://bongacams.com/ten_phong"),
        (Platform::Cam4, "CAM4", "C4", "Mở rộng (18+)", "https://www.cam4.com/ten_phong"),
        (Platform::CamSoda, "CamSoda", "CS", "Mở rộng (18+)", "https://www.camsoda.com/ten_phong"),
        (Platform::MyFreeCams, "MyFreeCams", "MFC", "Mở rộng (18+)", "https://app.myfreecams.com/room/ten_phong"),
        (Platform::SinParty, "SinParty", "SP", "Mở rộng (18+)", "https://sinparty.com/live/ten_phong"),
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
            supports_in_app_login: crate::auth_sessions::platform_login_url(id).is_some(),
            webview_login_caveat: crate::auth_sessions::platform_webview_caveat(id)
                .map(|s| s.to_string()),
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
    let base_device = result.split('.').next().unwrap_or(&result);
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
        format!("_{}", result)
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
        || host_matches(host, "bongacams.tv")
        || host_matches(host, "bongacams.xxx")
        || host_matches(host, "bongamodels.com")
    {
        return true;
    }
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:[a-z0-9-]+\.)?bongacams\d+\.(?:com|net|org|live|tv|xxx)$")
            .expect("valid regex")
    })
    .is_match(host)
}

fn is_stripchat_mirror(host: &str) -> bool {
    let clean = host.trim_end_matches('.');
    let labels: Vec<&str> = clean.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    // Check registrable second-level label (and 3rd-level only for multi-label ccTLDs like co.uk/com.br)
    let mut candidates = vec![labels[labels.len() - 2]];
    if labels.len() >= 3
        && matches!(labels[labels.len() - 2], "co" | "com" | "net" | "org" | "tv" | "ne" | "or")
        && labels[labels.len() - 1].len() == 2
    {
        candidates.push(labels[labels.len() - 3]);
    }
    candidates.into_iter().any(|lbl| {
        matches!(
            lbl,
            "stripchat"
                | "stripchats"
                | "stripchatgirls"
                | "stripchat2"
                | "xhamsterlive"
                | "xhcams"
                | "xlivesex"
        )
    })
}

fn check_unsupported_platform_reason(host: &str) -> Option<String> {
    if host_matches(host, "amateur.tv") {
        return Some(
            "Nền tảng Amateur.tv dùng mã hóa Widevine DRM nên không thể ghi hình tự động. Nếu có link nguồn .m3u8, hãy dán vào chế độ Luồng trực tiếp."
                .to_string(),
        );
    }
    if host_matches(host, "swag.live") {
        return Some(
            "Nền tảng SWAG (swag.live) dùng WebRTC/Agora và yêu cầu tài khoản trả phí nên không hỗ trợ ghi hình tự động. Nếu có link nguồn .m3u8, hãy dán vào chế độ Luồng trực tiếp."
                .to_string(),
        );
    }
    if host_matches(host, "sakuralive.com") {
        return Some(
            "Nền tảng SakuraLive chặn Cloudflare và hoạt động theo mô hình trả phí theo phút nên không hỗ trợ ghi hình tự động. Nếu có link nguồn .m3u8, hãy dán vào chế độ Luồng trực tiếp."
                .to_string(),
        );
    }
    if host_matches(host, "livejasmin.com") {
        return Some(
            "Nền tảng LiveJasmin giới hạn mạnh phòng miễn phí và không cung cấp luồng HLS ổn định cho ghi hình tự động. Nếu có link nguồn .m3u8, hãy dán vào chế độ Luồng trực tiếp."
                .to_string(),
        );
    }

    let name = if host_matches(host, "instagram.com") || host_matches(host, "instagr.am") {
        Some("Instagram Live")
    } else if host_matches(host, "douyin.com") || host_matches(host, "iesdouyin.com") {
        Some("Douyin Live")
    } else if host_matches(host, "x.com") || host_matches(host, "twitter.com") {
        Some("X (Twitter)")
    } else if host_matches(host, "douyu.com") {
        Some("Douyu")
    } else if host_matches(host, "huya.com") {
        Some("Huya")
    } else if host_matches(host, "trovo.live") {
        Some("Trovo")
    } else if host_matches(host, "vkvideo.ru")
        || host_matches(host, "vkplay.live")
        || host_matches(host, "vkplay.ru")
        || host_matches(host, "live.vk.com")
    {
        Some("VK Play")
    } else if host_matches(host, "soop.co.kr")
        || host_matches(host, "sooplive.co.kr")
        || host_matches(host, "sooplive.com")
        || host_matches(host, "afreecatv.com")
    {
        Some("SOOP (AfreecaTV)")
    } else if host_matches(host, "rumble.com") {
        Some("Rumble")
    } else if host_matches(host, "nicovideo.jp") || host_matches(host, "nico.ms") {
        Some("NicoNico Live")
    } else {
        None
    };
    name.map(|n| format!("Nền tảng {} hiện không được hỗ trợ.", n))
}

fn normalize_input_url(raw_url: &str) -> Result<reqwest::Url, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("Vui lòng nhập đường dẫn URL.".to_string());
    }
    let lower = trimmed.to_lowercase();
    let with_scheme = if lower.starts_with("http://") || lower.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{}", trimmed)
    };
    let parsed_url =
        reqwest::Url::parse(&with_scheme).map_err(|_| "URL không hợp lệ.".to_string())?;
    let host = parsed_url
        .host_str()
        .ok_or_else(|| "Tên miền URL không hợp lệ.".to_string())?
        .to_ascii_lowercase();
    let is_ipv6_literal = host.starts_with('[') && host.ends_with(']');
    if host.is_empty() || (!is_ipv6_literal && !host.contains('.')) {
        return Err("Tên miền URL không hợp lệ.".to_string());
    }
    Ok(parsed_url)
}

pub fn parse_camspanel_model_url(raw_url: &str) -> Result<Option<String>, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let lower = trimmed.to_lowercase();
    if lower.starts_with("rtmp://")
        || lower.starts_with("rtmps://")
        || lower.starts_with("rtsp://")
        || lower.starts_with("rtsps://")
    {
        return Ok(None);
    }
    let Ok(parsed_url) = normalize_input_url(trimmed) else {
        return Ok(None);
    };
    let host = parsed_url.host_str().unwrap_or("").to_ascii_lowercase();
    if !host_matches(&host, "camspanel.com") {
        return Ok(None);
    }
    let segments: Vec<&str> = parsed_url
        .path()
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if let [prefix, slug, ..] = segments.as_slice() {
        if prefix.eq_ignore_ascii_case("models") {
            let clean_slug = sanitize_url_username(slug);
            if !clean_slug.is_empty() {
                return Ok(Some(format!("https://camspanel.com/models/{}/", clean_slug)));
            }
        }
    }
    Err(
        "Đây là trang danh mục CamsPanel, hãy dán link trang model cụ thể (VD: https://camspanel.com/models/ten_model/)."
            .to_string(),
    )
}

pub fn extract_camspanel_origin_url_from_html(html: &str) -> Result<String, String> {
    static LD_JSON_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let ld_re = LD_JSON_RE.get_or_init(|| {
        Regex::new(r#"(?is)<script[^>]*type\s*=\s*["']application/ld\+json["'][^>]*>(.*?)</script>"#)
            .expect("valid regex")
    });

    for caps in ld_re.captures_iter(html) {
        let raw_json = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        if raw_json.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_json) else {
            continue;
        };
        let same_as = val
            .get("mainEntity")
            .and_then(|e| e.get("sameAs"))
            .or_else(|| val.get("sameAs"));
        if let Some(same_as_val) = same_as {
            if let Some(s) = same_as_val.as_str() {
                let s = s.trim();
                if s.starts_with("http://") || s.starts_with("https://") {
                    return Ok(s.to_string());
                }
            } else if let Some(arr) = same_as_val.as_array() {
                for item in arr {
                    if let Some(s) = item.as_str().map(str::trim) {
                        if s.starts_with("http://") || s.starts_with("https://") {
                            return Ok(s.to_string());
                        }
                    }
                }
            }
        }
    }

    static GO_LINK_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let go_re = GO_LINK_RE.get_or_init(|| {
        Regex::new(r#"(?i)href\s*=\s*["']/go/([a-z0-9_-]+)/([^/"'?#]+)"#).expect("valid regex")
    });
    if let Some(caps) = go_re.captures(html) {
        let net = caps
            .get(1)
            .map(|m| m.as_str().to_ascii_lowercase())
            .unwrap_or_default();
        let user = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("");
        if !net.is_empty() && !user.is_empty() {
            return match net.as_str() {
                "stripchat" => Ok(format!("https://stripchat.com/{}", user)),
                "chaturbate" => Ok(format!("https://chaturbate.com/{}/", user)),
                "bongacams" => Ok(format!("https://bongacams.com/{}", user)),
                "cam4" => Ok(format!("https://www.cam4.com/{}", user)),
                "camsoda" => Ok(format!("https://www.camsoda.com/{}", user)),
                "mfc" | "myfreecams" => Ok(format!("https://www.myfreecams.com/#{}", user)),
                "livejasmin" => Ok(format!("https://www.livejasmin.com/en/chat-html5/{}", user)),
                other => Err(format!(
                    "Streamer này trên CamsPanel phát trên nền tảng {}, hiện chưa được hỗ trợ ghi tự động.",
                    other
                )),
            };
        }
    }

    Err("Không tìm thấy nền tảng gốc của streamer trên trang CamsPanel này.".to_string())
}

fn is_ipv6_proxy_url(proxy_url: Option<&str>) -> bool {
    proxy_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|p| reqwest::Url::parse(p).ok())
        .and_then(|u| u.host_str().map(|h| h.starts_with('[') || h.contains(':')))
        .unwrap_or(false)
}

pub async fn resolve_channel_url_async(
    raw_url: &str,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
) -> Result<ParsedChannel, String> {
    if let Some(model_url) = parse_camspanel_model_url(raw_url)? {
        type CamsPanelClientCache =
            std::sync::Mutex<std::collections::HashMap<(Option<String>, bool), reqwest::Client>>;
        static CLIENT_CACHE: std::sync::OnceLock<CamsPanelClientCache> =
            std::sync::OnceLock::new();
        let proxy_key = effective_proxy
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let key = (proxy_key.clone(), force_ipv4);
        let cache = CLIENT_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
        let client = if let Ok(guard) = cache.lock() {
            guard.get(&key).cloned()
        } else {
            None
        };
        let client = match client {
            Some(c) => c,
            None => {
                let mut builder = reqwest::Client::builder()
                    .use_native_tls()
                    .timeout(std::time::Duration::from_secs(8))
                    .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36");
                if force_ipv4 && !is_ipv6_proxy_url(effective_proxy) {
                    builder = builder.local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
                }
                if let Some(ref proxy_str) = proxy_key {
                    let proxy = reqwest::Proxy::all(proxy_str)
                        .map_err(|e| format!("Cấu hình Proxy chuyên dụng không hợp lệ: {}", e))?;
                    builder = builder.proxy(proxy);
                } else {
                    builder = builder.no_proxy();
                }
                let built = builder
                    .build()
                    .map_err(|e| format!("Không khởi tạo được HTTP client để đọc CamsPanel: {}", e))?;
                if let Ok(mut guard) = cache.lock() {
                    if guard.len() >= 16 {
                        guard.clear();
                    }
                    guard.insert(key, built.clone());
                }
                built
            }
        };
        let resp = client.get(&model_url).send().await.map_err(|e| {
            format!(
                "Không kết nối được tới CamsPanel ({}). Hãy thử bật WARP/VPN hoặc kiểm tra Proxy chuyên dụng.",
                e
            )
        })?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Err("Không tìm thấy trang model này trên CamsPanel (404).".to_string());
        }
        if !resp.status().is_success() {
            return Err(format!(
                "CamsPanel trả về mã lỗi HTTP {}. Hãy thử bật WARP/VPN hoặc kiểm tra Proxy chuyên dụng.",
                resp.status().as_u16()
            ));
        }
        let html = resp
            .text()
            .await
            .map_err(|e| format!("Không đọc được nội dung trang CamsPanel: {}", e))?;
        let origin_url = extract_camspanel_origin_url_from_html(&html)?;
        let parsed = parse_channel_url(&origin_url)?;
        if parsed.platform == Platform::Generic {
            return Err(format!(
                "Streamer trên CamsPanel phát trên nguồn chưa hỗ trợ tự động ({}).",
                origin_url
            ));
        }
        return Ok(parsed);
    }
    parse_channel_url(raw_url)
}

fn is_two_letter_locale(seg: &str) -> bool {
    seg.len() == 2 && seg.bytes().all(|b| b.is_ascii_alphabetic())
}

fn sanitize_url_username(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('@')
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '-' | '.'))
        .collect()
}

pub fn parse_channel_url(raw_url: &str) -> Result<ParsedChannel, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("Vui lòng nhập đường dẫn URL.".to_string());
    }

    let lower_trimmed = trimmed.to_lowercase();
    // 0. Direct non-HTTP raw protocols (rtmp://, rtmps://, rtsp://, rtsps://)
    if lower_trimmed.starts_with("rtmp://")
        || lower_trimmed.starts_with("rtmps://")
        || lower_trimmed.starts_with("rtsp://")
        || lower_trimmed.starts_with("rtsps://")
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

    let parsed_url = reqwest::Url::parse(&with_scheme)
        .map_err(|_| "URL không hợp lệ.".to_string())?;
    let host_raw = parsed_url
        .host_str()
        .ok_or_else(|| "Tên miền URL không hợp lệ.".to_string())?;
    let host = host_raw.to_ascii_lowercase();
    let is_ipv6_literal = host.starts_with('[') && host.ends_with(']');
    if host.is_empty() || (!is_ipv6_literal && !host.contains('.')) {
        return Err("Tên miền URL không hợp lệ.".to_string());
    }

    let path_only = parsed_url.path().trim_start_matches('/');
    let path_lower = path_only.to_lowercase();
    let segments: Vec<&str> = path_only.split('/').filter(|s| !s.is_empty()).collect();

    // Direct HTTP raw stream (.m3u8 / .flv / .mpd / .ts)
    if path_lower.ends_with(".m3u8")
        || path_lower.ends_with(".flv")
        || path_lower.ends_with(".mpd")
        || path_lower.ends_with(".ts")
    {
        let last_seg = segments.last().copied().unwrap_or("direct_stream");
        let last_lower = last_seg.to_ascii_lowercase();
        let stem = if last_lower.ends_with(".m3u8") {
            &last_seg[..last_seg.len() - 5]
        } else if last_lower.ends_with(".flv") || last_lower.ends_with(".mpd") {
            &last_seg[..last_seg.len() - 4]
        } else if last_lower.ends_with(".ts") {
            &last_seg[..last_seg.len() - 3]
        } else {
            last_seg
        };
        let host_for_slug = host.trim_matches(['[', ']']).replace(['.', ':'], "_");
        let slug = sanitize_filename_segment(&format!("{}_{}", host_for_slug, stem));
        let display = stem.to_string();
        return Ok(ParsedChannel {
            normalized_url: with_scheme,
            platform: Platform::DirectStream,
            streamer_slug: slug,
            default_display_name: display,
        });
    }

    // 0b. Explicitly reject removed/unsupported platforms before falling through to Generic
    if let Some(reason) = check_unsupported_platform_reason(&host) {
        return Err(reason);
    }

    // 0c. Reject unresolved CamsPanel URLs in sync parser so they never fall through to Generic
    if host_matches(&host, "camspanel.com") {
        let _ = parse_camspanel_model_url(trimmed)?;
        return Err(
            "Không thể tự quy đổi link CamsPanel ở chế độ đồng bộ. Hãy thêm kênh trực tiếp qua nút Thêm kênh."
                .to_string(),
        );
    }

    // 1. Chaturbate
    if host_matches(&host, "chaturbate.com")
        || host_matches(&host, "chaturbate.eu")
        || host_matches(&host, "chaturbate.org")
    {
        static CB_BROADCASTER_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
        let query_broadcaster = if segments
            .first()
            .map(|s| s.eq_ignore_ascii_case("fullvideo"))
            .unwrap_or(false)
        {
            CB_BROADCASTER_RE
                .get_or_init(|| Regex::new(r"[?&]b=([A-Za-z0-9._-]+)").expect("valid regex"))
                .captures(&with_scheme)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str())
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        let username = match (query_broadcaster, segments.as_slice()) {
            (Some(user), _) => user,
            (None, ["p", user, ..])
            | (None, ["b", user, ..])
            | (None, ["embed", user, ..]) => *user,
            (None, [prefix, user, ..])
                if prefix.eq_ignore_ascii_case("embed")
                    || prefix.eq_ignore_ascii_case("in") =>
            {
                *user
            }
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
            "featured-cams",
            "hd-cams",
            "teen-cams",
            "milf-cams",
            "exhibitionist-cams",
            "private-cams",
            "fullvideo",
            "embed",
            "in",
            "tipping",
            "auth",
            "login",
            "register",
            "apps",
            "photo_videos",
        ];
        if reserved.contains(&username.to_lowercase().as_str()) {
            return Err("Đây là trang danh mục, hãy dán link phòng của streamer Chaturbate.".to_string());
        }
        let url_user = sanitize_url_username(username);
        if url_user.is_empty() {
            return Err("URL Chaturbate thiếu tên phòng/streamer.".to_string());
        }
        let slug = sanitize_filename_segment(&url_user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://chaturbate.com/{}/", url_user),
            platform: Platform::Chaturbate,
            streamer_slug: slug,
            default_display_name: url_user,
        });
    }

    // 2. Stripchat (including official and rotating mirrors like stripchats.io)
    if is_stripchat_mirror(&host) {
        let mut sc_segs: &[&str] = segments.as_slice();
        if let Some(first) = sc_segs.first() {
            if is_two_letter_locale(first) && sc_segs.len() >= 2 {
                sc_segs = &sc_segs[1..];
            }
        }
        let user = match sc_segs {
            [prefix, u, ..]
                if matches!(
                    prefix.to_ascii_lowercase().as_str(),
                    "cams" | "girls" | "couples" | "men" | "trans" | "user" | "model" | "cam" | "profile"
                ) =>
            {
                let u_lower = u.to_ascii_lowercase();
                if matches!(
                    u_lower.as_str(),
                    "tag" | "tags" | "category" | "categories" | "top" | "new" | "vr"
                ) {
                    return Err("Đây là trang danh mục, hãy dán link phòng của streamer Stripchat.".to_string());
                }
                *u
            }
            [u, ..] => {
                let lower = u.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "cams"
                        | "girls"
                        | "couples"
                        | "men"
                        | "trans"
                        | "user"
                        | "model"
                        | "cam"
                        | "profile"
                        | "tag"
                        | "tags"
                        | "category"
                        | "categories"
                        | "favorites"
                        | "my-favorites"
                        | "recommended"
                        | "top"
                        | "new"
                        | "vr"
                        | "login"
                        | "signup"
                ) {
                    return Err("Đây là trang danh mục, hãy dán link phòng của streamer Stripchat.".to_string());
                }
                *u
            }
            [] => return Err("URL Stripchat thiếu tên phòng.".to_string()),
        };
        let url_user = sanitize_url_username(user);
        if url_user.is_empty() {
            return Err("URL Stripchat thiếu tên phòng.".to_string());
        }
        let slug = sanitize_filename_segment(&url_user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://stripchat.com/{}", url_user),
            platform: Platform::Stripchat,
            streamer_slug: slug,
            default_display_name: url_user,
        });
    }

    // 3. BongaCams (including regional & numbered mirrors)
    if is_bongacams_mirror(&host) {
        let mut bc_segs: &[&str] = segments.as_slice();
        if let Some(first) = bc_segs.first() {
            if is_two_letter_locale(first) && bc_segs.len() >= 2 {
                bc_segs = &bc_segs[1..];
            }
        }
        let user = match bc_segs {
            [prefix, u, ..] if prefix.eq_ignore_ascii_case("profile") => *u,
            [u, ..] => {
                let lower = u.to_ascii_lowercase();
                if lower == "profile" {
                    return Err("URL BongaCams thiếu tên phòng.".to_string());
                }
                if matches!(
                    lower.as_str(),
                    "female"
                        | "male"
                        | "couples"
                        | "trans"
                        | "new-models"
                        | "categories"
                        | "track"
                        | "track-click"
                ) {
                    return Err("Đây là trang danh mục, hãy dán link phòng của streamer BongaCams.".to_string());
                }
                *u
            }
            [] => return Err("URL BongaCams thiếu tên phòng.".to_string()),
        };
        let url_user = sanitize_url_username(user);
        if url_user.is_empty() {
            return Err("URL BongaCams thiếu tên phòng.".to_string());
        }
        let slug = sanitize_filename_segment(&url_user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://bongacams.com/{}", url_user),
            platform: Platform::BongaCams,
            streamer_slug: slug,
            default_display_name: url_user,
        });
    }

    // 4. CAM4
    if host_matches(&host, "cam4.com")
        || host_matches(&host, "cam4.eu")
        || host_matches(&host, "cam4.org")
        || host_matches(&host, "cam4.es")
        || host_matches(&host, "cam4.fr")
        || host_matches(&host, "cam4.de")
        || host_matches(&host, "cam4.it")
        || host_matches(&host, "cam4.nl")
        || host_matches(&host, "cam4.pt")
        || host_matches(&host, "cam4.co.uk")
        || host_matches(&host, "cam4.jp")
        || host_matches(&host, "cam4.com.br")
    {
        let mut c4_segs: &[&str] = segments.as_slice();
        if let Some(first) = c4_segs.first() {
            if is_two_letter_locale(first) && c4_segs.len() >= 2 {
                c4_segs = &c4_segs[1..];
            }
        }
        let user = match c4_segs {
            [prefix, u, ..]
                if matches!(
                    prefix.to_ascii_lowercase().as_str(),
                    "u" | "user" | "profile" | "model" | "embed"
                ) =>
            {
                *u
            }
            [u, ..] => {
                let lower = u.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "u" | "user" | "profile" | "model" | "embed"
                ) {
                    return Err("URL CAM4 thiếu tên phòng.".to_string());
                }
                *u
            }
            [] => return Err("URL CAM4 thiếu tên phòng.".to_string()),
        };
        if matches!(
            user.to_ascii_lowercase().as_str(),
            "female" | "male" | "couple" | "shemale" | "trans" | "featured" | "directory" | "tags"
        ) {
            return Err("Đây là trang danh mục, hãy dán link phòng của streamer CAM4.".to_string());
        }
        let url_user = sanitize_url_username(user);
        if url_user.is_empty() {
            return Err("URL CAM4 thiếu tên phòng.".to_string());
        }
        let slug = sanitize_filename_segment(&url_user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.cam4.com/{}", url_user),
            platform: Platform::Cam4,
            streamer_slug: slug,
            default_display_name: url_user,
        });
    }

    // 5. CamSoda
    if host_matches(&host, "camsoda.com") {
        let user = match segments.as_slice() {
            [prefix, u, ..]
                if prefix.eq_ignore_ascii_case("model")
                    || prefix.eq_ignore_ascii_case("embed") =>
            {
                *u
            }
            [u, ..] => {
                if matches!(
                    u.to_ascii_lowercase().as_str(),
                    "model"
                        | "embed"
                        | "girls"
                        | "couples"
                        | "men"
                        | "trans"
                        | "tags"
                        | "categories"
                        | "browse"
                        | "new"
                        | "login"
                        | "register"
                        | "signup"
                        | "shows"
                        | "videos"
                ) {
                    return Err("Đây là trang danh mục, hãy dán link phòng của streamer CamSoda.".to_string());
                }
                *u
            }
            [] => return Err("URL CamSoda thiếu tên phòng.".to_string()),
        };
        let url_user = sanitize_url_username(user);
        if url_user.is_empty() {
            return Err("URL CamSoda thiếu tên phòng.".to_string());
        }
        let slug = sanitize_filename_segment(&url_user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.camsoda.com/{}", url_user),
            platform: Platform::CamSoda,
            streamer_slug: slug,
            default_display_name: url_user,
        });
    }

    // 5b. MyFreeCams
    if host_matches(&host, "myfreecams.com")
        || host_matches(&host, "myfreecams.app")
        || host_matches(&host, "mfc.im")
    {
        fn is_mfc_user_prefix(seg: &str) -> bool {
            matches!(
                seg.to_ascii_lowercase().as_str(),
                "room"
                    | "rooms"
                    | "models"
                    | "model"
                    | "profile"
                    | "profiles"
                    | "u"
                    | "user"
                    | "chat"
                    | "cam"
                    | "cams"
                    | "live"
            )
        }

        fn is_mfc_reserved_segment(seg: &str) -> bool {
            matches!(
                seg.to_ascii_lowercase().as_str(),
                "room"
                    | "rooms"
                    | "models"
                    | "model"
                    | "profile"
                    | "profiles"
                    | "u"
                    | "user"
                    | "chat"
                    | "cam"
                    | "cams"
                    | "live"
                    | "home"
                    | "login"
                    | "register"
                    | "signup"
                    | "categories"
                    | "tags"
                    | "browse"
                    | "discover"
                    | "search"
                    | "php"
                    | "video"
                    | "help"
                    | "support"
                    | "privacy"
                    | "terms"
                    | "top"
                    | "new"
                    | "popular"
                    | "most-popular"
                    | "trending"
                    | "recent"
                    | "recently-visited"
                    | "recommended"
                    | "custom"
                    | "custom-selections"
                    | "miss-myfreecams"
                    | "offline"
                    | "online"
                    | "share"
                    | "mfc"
                    | "mfc2"
                    | "index.php"
            )
        }

        let directory_err =
            "Đây là trang danh mục, hãy dán link phòng của streamer MyFreeCams (VD: https://app.myfreecams.com/room/TenPhong hoặc https://www.myfreecams.com/#TenPhong).";
        let missing_err =
            "URL MyFreeCams thiếu tên phòng/streamer (VD: https://app.myfreecams.com/room/TenPhong hoặc https://www.myfreecams.com/#TenPhong).";

        let raw_user: String = match segments.as_slice() {
            // 1. Explicit path prefix (checked before fragment so /room/user#chat keeps user)
            [prefix, u, ..] if is_mfc_user_prefix(prefix) => {
                if is_mfc_reserved_segment(u) {
                    return Err(directory_err.to_string());
                }
                (*u).to_string()
            }
            _ => {
                // 2. Fragment
                let frag_user = parsed_url.fragment().and_then(|frag| {
                    let mut s = frag.trim().trim_start_matches(['/', '!']);
                    for prefix in [
                        "room/",
                        "rooms/",
                        "models/",
                        "model/",
                        "profile/",
                        "profiles/",
                        "u/",
                        "user/",
                        "chat/",
                        "cam/",
                        "cams/",
                        "live/",
                    ] {
                        if s.get(..prefix.len())
                            .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
                        {
                            s = s[prefix.len()..].trim_start_matches('/');
                            break;
                        }
                    }
                    let token = s.split(['?', '/', '#']).next().unwrap_or("").trim();
                    if !token.is_empty() && !is_mfc_reserved_segment(token) {
                        Some(token.to_string())
                    } else {
                        None
                    }
                });

                if let Some(u) = frag_user {
                    u
                } else {
                    // 3. Query parameter
                    let query_user = parsed_url.query_pairs().find_map(|(k, v)| {
                        let key_lower = k.to_ascii_lowercase();
                        if matches!(
                            key_lower.as_str(),
                            "username" | "model" | "broadcaster" | "room"
                        ) {
                            let val = v.trim();
                            if !val.is_empty() && !is_mfc_reserved_segment(val) {
                                return Some(val.to_string());
                            }
                        }
                        None
                    });

                    if let Some(u) = query_user {
                        u
                    } else {
                        // 4. Single/first path segment, 5. Empty path
                        match segments.as_slice() {
                            [u, ..] => {
                                if is_mfc_reserved_segment(u) {
                                    return Err(directory_err.to_string());
                                }
                                (*u).to_string()
                            }
                            [] => return Err(missing_err.to_string()),
                        }
                    }
                }
            }
        };

        let display_clean: String = raw_user
            .trim()
            .trim_start_matches('@')
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '-' | '.'))
            .collect();
        let url_user = sanitize_url_username(&raw_user);
        if url_user.is_empty() {
            return Err(missing_err.to_string());
        }
        let slug = sanitize_filename_segment(&url_user);
        let default_display_name = if display_clean.is_empty() {
            url_user.clone()
        } else {
            display_clean
        };
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.myfreecams.com/#{}", url_user),
            platform: Platform::MyFreeCams,
            streamer_slug: slug,
            default_display_name,
        });
    }

    // 5c. SinParty (BlackLabel /live/<slug> and SinCam /<slug>)
    if host_matches(&host, "sinparty.com") {
        fn is_sinparty_locale(seg: &str) -> bool {
            matches!(
                seg.to_ascii_lowercase().as_str(),
                "de" | "en"
                    | "es"
                    | "fil"
                    | "fr"
                    | "it"
                    | "nl"
                    | "pt"
                    | "ro"
                    | "fi"
                    | "ru"
                    | "uk"
                    | "ja"
                    | "zh"
            )
        }

        fn is_sinparty_segment(seg: &str) -> bool {
            matches!(
                seg.to_ascii_lowercase().as_str(),
                "girls" | "gay" | "trans" | "transgender" | "couples" | "straight"
            )
        }

        fn is_sinparty_reserved(seg: &str) -> bool {
            matches!(
                seg.to_ascii_lowercase().as_str(),
                "live"
                    | "discover"
                    | "creators"
                    | "models"
                    | "model"
                    | "porn-channels"
                    | "channels"
                    | "tube"
                    | "videos"
                    | "video"
                    | "gay"
                    | "gay-porn"
                    | "trans"
                    | "trans-porn"
                    | "transgender"
                    | "girls"
                    | "couples"
                    | "straight"
                    | "categories"
                    | "category"
                    | "tags"
                    | "tag"
                    | "login"
                    | "register"
                    | "signup"
                    | "sign-up"
                    | "auth"
                    | "search"
                    | "browse"
                    | "about"
                    | "help"
                    | "support"
                    | "privacy"
                    | "terms"
                    | "dmca"
                    | "2257"
                    | "contact"
                    | "contests"
                    | "feed"
                    | "following"
                    | "followings"
                    | "favorites"
                    | "favourites"
                    | "inbox"
                    | "messages"
                    | "notifications"
                    | "settings"
                    | "profile"
                    | "account"
                    | "wallet"
                    | "studio"
                    | "affiliate"
                    | "affiliates"
                    | "kwiky"
                    | "slot-machine"
                    | "home"
            )
        }

        let mut segs = segments.as_slice();
        if let Some((first, rest)) = segs.split_first() {
            if is_sinparty_locale(first) {
                segs = rest;
            }
        }
        if segs.len() >= 2 && is_sinparty_segment(segs[0]) {
            segs = &segs[1..];
        }

        let (raw_user, is_blacklabel) = match segs {
            [prefix, u, ..] if prefix.eq_ignore_ascii_case("live") => {
                if is_sinparty_reserved(u) {
                    return Err(
                        "Đây là trang danh mục SinParty, hãy dán link phòng livestream (VD: https://sinparty.com/live/taniakatts)."
                            .to_string(),
                    );
                }
                (*u, true)
            }
            [u, ..] => {
                if is_sinparty_reserved(u) {
                    return Err(
                        "Đây là trang danh mục SinParty, hãy dán link phòng livestream (VD: https://sinparty.com/live/taniakatts hoặc https://sinparty.com/ten_phong)."
                            .to_string(),
                    );
                }
                (*u, false)
            }
            [] => {
                return Err(
                    "URL SinParty thiếu tên phòng/streamer (VD: https://sinparty.com/live/taniakatts)."
                        .to_string(),
                );
            }
        };

        let display_clean: String = raw_user
            .trim()
            .trim_start_matches('@')
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '-' | '.'))
            .collect();
        let url_user = sanitize_url_username(raw_user);
        if url_user.is_empty() {
            return Err(
                "URL SinParty thiếu tên phòng/streamer (VD: https://sinparty.com/live/taniakatts)."
                    .to_string(),
            );
        }
        let slug = sanitize_filename_segment(&url_user);
        let default_display_name = if display_clean.is_empty() {
            url_user.clone()
        } else {
            display_clean
        };
        let normalized_url = if is_blacklabel {
            format!("https://sinparty.com/live/{}", url_user)
        } else {
            format!("https://sinparty.com/{}", url_user)
        };
        return Ok(ParsedChannel {
            normalized_url,
            platform: Platform::SinParty,
            streamer_slug: slug,
            default_display_name,
        });
    }

    // 6. YouTube
    if host_matches(&host, "youtube.com") || host == "youtu.be" {
        if host == "youtu.be" {
            let vid = segments
                .first()
                .copied()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "URL youtu.be thiếu ID video/livestream.".to_string())?;
            let slug = sanitize_filename_segment(vid);
            return Ok(ParsedChannel {
                normalized_url: format!("https://youtu.be/{}", vid),
                platform: Platform::YouTube,
                streamer_slug: slug.clone(),
                default_display_name: slug,
            });
        }

        if let Some(first) = segments.first().copied() {
            if matches!(first.to_ascii_lowercase().as_str(), "feed" | "shorts" | "playlist" | "results") {
                return Err("Đây là trang danh mục/Shorts, hãy dán link kênh hoặc livestream YouTube.".to_string());
            }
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
                let id = segments[1];
                let slug = sanitize_filename_segment(id);
                return Ok(ParsedChannel {
                    normalized_url: format!("https://www.youtube.com/live/{}", id),
                    platform: Platform::YouTube,
                    streamer_slug: slug.clone(),
                    default_display_name: slug,
                });
            }
        }

        static YT_V_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
        let v_id = YT_V_RE
            .get_or_init(|| Regex::new(r"[?&]v=([A-Za-z0-9_-]+)").expect("valid regex"))
            .captures(&with_scheme)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str());
        if segments.is_empty() && v_id.is_none() {
            return Err("URL YouTube thiếu tên kênh hoặc ID livestream.".to_string());
        }
        let slug = v_id
            .map(sanitize_filename_segment)
            .unwrap_or_else(|| "youtube_stream".to_string());
        let normalized_url = if let Some(id) = v_id {
            format!("https://www.youtube.com/watch?v={}", id)
        } else {
            with_scheme
        };

        return Ok(ParsedChannel {
            normalized_url,
            platform: Platform::YouTube,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 7. Twitch
    if host_matches(&host, "twitch.tv") {
        let user = match segments.as_slice() {
            [prefix, u, ..]
                if prefix.eq_ignore_ascii_case("popout")
                    || prefix.eq_ignore_ascii_case("moderator") =>
            {
                *u
            }
            [u, ..] => {
                let lower = u.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "directory"
                        | "videos"
                        | "settings"
                        | "downloads"
                        | "subscriptions"
                        | "popout"
                        | "moderator"
                        | "clips"
                        | "schedule"
                        | "about"
                        | "search"
                        | "following"
                        | "turbo"
                        | "wallet"
                ) {
                    return Err("Đây là trang danh mục/hệ thống, hãy dán link kênh Twitch của streamer.".to_string());
                }
                *u
            }
            [] => return Err("URL Twitch thiếu tên kênh.".to_string()),
        };
        let url_user = sanitize_url_username(user);
        if url_user.is_empty() {
            return Err("URL Twitch thiếu tên kênh.".to_string());
        }
        let slug = sanitize_filename_segment(&url_user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.twitch.tv/{}", url_user),
            platform: Platform::Twitch,
            streamer_slug: slug,
            default_display_name: url_user,
        });
    }

    // 8. Kick
    if host_matches(&host, "kick.com") {
        let user = match segments.as_slice() {
            [prefix, u, ..] if prefix.eq_ignore_ascii_case("popout") => *u,
            [u, ..] => {
                if matches!(
                    u.to_ascii_lowercase().as_str(),
                    "categories"
                        | "browse"
                        | "following"
                        | "clips"
                        | "search"
                        | "dashboard"
                        | "settings"
                        | "video"
                        | "videos"
                ) {
                    return Err("Đây là trang danh mục/video, hãy dán link kênh Kick của streamer.".to_string());
                }
                *u
            }
            [] => return Err("URL Kick thiếu tên kênh.".to_string()),
        };
        let url_user = sanitize_url_username(user);
        if url_user.is_empty() {
            return Err("URL Kick thiếu tên kênh.".to_string());
        }
        let slug = sanitize_filename_segment(&url_user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://kick.com/{}", url_user),
            platform: Platform::Kick,
            streamer_slug: slug,
            default_display_name: url_user,
        });
    }

    // 9. TikTok Live
    if host_matches(&host, "tiktok.com") {
        if host == "vm.tiktok.com"
            || host == "vt.tiktok.com"
            || matches!(segments.as_slice(), ["t", code, ..] if !code.is_empty())
        {
            let code = segments
                .last()
                .copied()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "URL rút gọn TikTok không hợp lệ.".to_string())?;
            let slug = sanitize_filename_segment(code);
            return Ok(ParsedChannel {
                normalized_url: with_scheme,
                platform: Platform::TikTok,
                streamer_slug: slug.clone(),
                default_display_name: slug,
            });
        }
        let user = match segments.as_slice() {
            [prefix, u, ..] if prefix.eq_ignore_ascii_case("live") => *u,
            [u, ..] => *u,
            [] => return Err("URL TikTok thiếu @username.".to_string()),
        };
        let clean_handle = user.trim_start_matches('@');
        if clean_handle.is_empty()
            || matches!(
                clean_handle.to_ascii_lowercase().as_str(),
                "live"
                    | "discover"
                    | "foryou"
                    | "following"
                    | "explore"
                    | "login"
                    | "upload"
                    | "search"
                    | "t"
            )
        {
            return Err("Đây là trang hệ thống/danh mục, hãy dán link kênh TikTok của streamer.".to_string());
        }
        let url_user = sanitize_url_username(clean_handle);
        if url_user.is_empty() {
            return Err("URL TikTok thiếu tên kênh.".to_string());
        }
        let slug = sanitize_filename_segment(&url_user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.tiktok.com/@{}/live", url_user),
            platform: Platform::TikTok,
            streamer_slug: slug,
            default_display_name: format!("@{}", url_user),
        });
    }

    // 10. Facebook Live
    if host_matches(&host, "facebook.com") || host == "fb.watch" || host == "fb.gg" {
        if segments
            .first()
            .map(|s| s.eq_ignore_ascii_case("profile.php"))
            .unwrap_or(false)
        {
            static FB_ID_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
            let id = FB_ID_RE
                .get_or_init(|| Regex::new(r"[?&]id=([A-Za-z0-9._-]+)").expect("valid fb id regex"))
                .captures(&with_scheme)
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

        let is_direct_watch = segments
            .first()
            .map(|s| matches!(*s, "watch" | "videos" | "share" | "groups" | "live"))
            .unwrap_or(false)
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
        let page = match segments.as_slice() {
            [prefix, p, ..] if prefix.eq_ignore_ascii_case("gaming") => *p,
            [p, ..] => *p,
            [] => return Err("URL Facebook thiếu tên trang/kênh.".to_string()),
        };
        let slug = sanitize_filename_segment(page);
        let normalized = format!("https://www.facebook.com/{}/live", page);
        return Ok(ParsedChannel {
            normalized_url: normalized,
            platform: Platform::Facebook,
            streamer_slug: slug.clone(),
            default_display_name: slug,
        });
    }

    // 11. Bigo Live
    if host_matches(&host, "bigo.tv") {
        let mut bigo_segs: &[&str] = segments.as_slice();
        if let Some(first) = bigo_segs.first() {
            if is_two_letter_locale(first) && bigo_segs.len() >= 2 {
                bigo_segs = &bigo_segs[1..];
            }
        }
        let room = bigo_segs
            .last()
            .copied()
            .ok_or_else(|| "URL Bigo Live thiếu ID phòng.".to_string())?;
        let lower = room.to_ascii_lowercase();
        if is_two_letter_locale(&lower)
            || matches!(lower.as_str(), "games" | "show" | "live" | "hot" | "explore")
        {
            return Err("Đây là trang danh mục/ngôn ngữ, hãy dán link phòng Bigo Live có ID phòng.".to_string());
        }
        let slug = sanitize_filename_segment(room);
        return Ok(ParsedChannel {
            normalized_url: format!("https://www.bigo.tv/{}", room),
            platform: Platform::Bigo,
            streamer_slug: slug,
            default_display_name: room.to_string(),
        });
    }

    // 14. Bilibili Live
    if host_matches(&host, "bilibili.com") {
        if !host.starts_with("live.")
            && segments
                .first()
                .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "video" | "bangumi" | "read" | "opus"))
        {
            return Err("Đây là link video/bài viết Bilibili, hãy dán link phòng livestream live.bilibili.com/<id>.".to_string());
        }
        let room = match segments.as_slice() {
            [prefix, r, ..]
                if prefix.eq_ignore_ascii_case("h5") || prefix.eq_ignore_ascii_case("blanc") =>
            {
                *r
            }
            [r, ..] => *r,
            [] => return Err("URL Bilibili Live thiếu mã phòng.".to_string()),
        };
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

    // 14. TwitCasting
    if host_matches(&host, "twitcasting.tv") {
        let user = segments
            .first()
            .copied()
            .ok_or_else(|| "URL TwitCasting thiếu tên kênh.".to_string())?;
        let slug = sanitize_filename_segment(user);
        return Ok(ParsedChannel {
            normalized_url: format!("https://twitcasting.tv/{}", user),
            platform: Platform::TwitCasting,
            streamer_slug: slug.clone(),
            default_display_name: user.to_string(),
        });
    }

    // 16. Generic fallback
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

    #[test]
    fn parses_fixed_non_chaturbate_urls_and_rejects_reserved_paths() {
        // TwitCasting preserves c:/g:/f: prefixes in URL while sanitizing slug
        let tc = parse_channel_url("https://twitcasting.tv/c:my_channel").unwrap();
        assert_eq!(tc.platform, Platform::TwitCasting);
        assert_eq!(tc.normalized_url, "https://twitcasting.tv/c:my_channel");
        assert!(!tc.streamer_slug.contains(':'));

        // DirectStream rtsps://
        let rtsps = parse_channel_url("rtsps://cam.example.com/live/ch1").unwrap();
        assert_eq!(rtsps.platform, Platform::DirectStream);
        assert_eq!(rtsps.normalized_url, "rtsps://cam.example.com/live/ch1");

        // Stripchat mirrors & reserved
        let sc_xxx = parse_channel_url("https://stripchat.xxx/model/JaneDoe").unwrap();
        assert_eq!(sc_xxx.platform, Platform::Stripchat);
        assert_eq!(sc_xxx.normalized_url, "https://stripchat.com/janedoe");
        assert!(parse_channel_url("https://stripchat.com/favorites").is_err());

        // BongaCams numbered .live mirror & reserved
        let bc_live = parse_channel_url("https://bongacams99.live/StarGirl").unwrap();
        assert_eq!(bc_live.platform, Platform::BongaCams);
        assert!(parse_channel_url("https://bongacams.com/female").is_err());

        // CAM4 regional domain & reserved
        let c4_fr = parse_channel_url("https://fr.cam4.fr/EvaCam").unwrap();
        assert_eq!(c4_fr.platform, Platform::Cam4);
        assert!(parse_channel_url("https://www.cam4.com/featured").is_err());

        // CamSoda model prefix & reserved
        let cs = parse_channel_url("https://www.camsoda.com/model/AmyLive").unwrap();
        assert_eq!(cs.platform, Platform::CamSoda);
        assert_eq!(cs.normalized_url, "https://www.camsoda.com/amylive");
        assert!(parse_channel_url("https://www.camsoda.com/browse").is_err());

        // YouTube bare root rejected
        assert!(parse_channel_url("https://www.youtube.com/").is_err());

        // Twitch moderator prefix & reserved
        let tw_mod = parse_channel_url("https://www.twitch.tv/moderator/Shroud").unwrap();
        assert_eq!(tw_mod.streamer_slug, "shroud");
        assert!(parse_channel_url("https://www.twitch.tv/clips").is_err());

        // Kick reserved
        assert!(parse_channel_url("https://kick.com/search").is_err());

        // TikTok short URL preserved
        let tt_short = parse_channel_url("https://vm.tiktok.com/ZM123abc/").unwrap();
        assert_eq!(tt_short.platform, Platform::TikTok);
        assert_eq!(tt_short.normalized_url, "https://vm.tiktok.com/ZM123abc/");

        // Facebook groups/live preserved
        let fb_grp = parse_channel_url("https://www.facebook.com/groups/123456/posts/789").unwrap();
        assert_eq!(fb_grp.normalized_url, "https://www.facebook.com/groups/123456/posts/789");
        let fb_live = parse_channel_url("https://www.facebook.com/live/producer/123").unwrap();
        assert_eq!(fb_live.normalized_url, "https://www.facebook.com/live/producer/123");

        // Bigo language code rejected
        assert!(parse_channel_url("https://www.bigo.tv/vi").is_err());
        assert!(parse_channel_url("https://www.bigo.tv/games").is_err());

        // Bilibili h5/blanc normalized
        let bl_h5 = parse_channel_url("https://live.bilibili.com/h5/123456").unwrap();
        assert_eq!(bl_h5.normalized_url, "https://live.bilibili.com/123456");

        // Rumble empty path rejected
        assert!(parse_channel_url("https://rumble.com/").is_err());
    }

    #[test]
    fn regression_parses_cam4_kick_facebook_rumble_live_variants() {
        let c4_lang = parse_channel_url("https://www.cam4.com/en/EvaCam").unwrap();
        assert_eq!(c4_lang.platform, Platform::Cam4);
        assert_eq!(c4_lang.streamer_slug, "evacam");

        let kick_pop = parse_channel_url("https://kick.com/popout/Shroud/chat").unwrap();
        assert_eq!(kick_pop.platform, Platform::Kick);
        assert_eq!(kick_pop.streamer_slug, "shroud");
        assert!(parse_channel_url("https://kick.com/video/12345").is_err());
        assert!(parse_channel_url("https://kick.com/videos/12345").is_err());

        let fb_gaming = parse_channel_url("https://www.facebook.com/gaming/PageName").unwrap();
        assert_eq!(fb_gaming.platform, Platform::Facebook);
        assert_eq!(fb_gaming.streamer_slug, "PageName");
    }

    #[test]
    fn regression_stripchat_mirrors_locales_reserved_names_tiktok_and_ipv6() {
        let sc_mirror = parse_channel_url("https://stripchat.tube/vi/LunaStar").unwrap();
        assert_eq!(sc_mirror.platform, Platform::Stripchat);
        assert_eq!(sc_mirror.normalized_url, "https://stripchat.com/lunastar");
        assert!(parse_channel_url("https://stripchat.com/girls/tag/asian").is_err());

        // Windows reserved username must be sanitized ONLY for streamer_slug, never normalized_url
        let cb_con = parse_channel_url("https://chaturbate.com/embed/con").unwrap();
        assert_eq!(cb_con.platform, Platform::Chaturbate);
        assert_eq!(cb_con.normalized_url, "https://chaturbate.com/con/");
        assert_eq!(cb_con.streamer_slug, "_con");

        let tt_short = parse_channel_url("https://www.tiktok.com/t/ZT8AbCdEf/").unwrap();
        assert_eq!(tt_short.platform, Platform::TikTok);
        assert!(tt_short.normalized_url.contains("/t/ZT8AbCdEf"));
        assert!(parse_channel_url("https://www.tiktok.com/foryou").is_err());

        let ipv6 = parse_channel_url("http://[::1]:8080/live/stream.M3U8").unwrap();
        assert_eq!(ipv6.platform, Platform::DirectStream);
        let auth = parse_channel_url("http://user:pass@1.2.3.4:8080/live.m3u8").unwrap();
        assert_eq!(auth.platform, Platform::DirectStream);

        assert!(parse_channel_url("https://www.bigo.tv/en/games").is_err());
    }

    #[test]
    fn rejects_all_removed_platforms_explicitly() {
        let removed = [
            "https://www.instagram.com/someone/live/",
            "https://live.douyin.com/12345678",
            "https://x.com/i/broadcasts/123",
            "https://twitter.com/i/broadcasts/123",
            "https://www.douyu.com/12829986",
            "https://www.huya.com/998",
            "https://trovo.live/s/ProGamer",
            "https://live.vkvideo.ru/ostankino.live",
            "https://vkplay.live/proplayer",
            "https://play.sooplive.co.kr/testbj",
            "https://play.soop.co.kr/streamer1",
            "https://www.afreecatv.com/streamer1",
            "https://rumble.com/c/MyChannel/live",
            "https://rumble.com/v7kinoi-foo.html",
            "https://live.nicovideo.jp/watch/lv123456",
        ];
        for url in removed {
            let err = parse_channel_url(url).expect_err(&format!("should reject {}", url));
            assert!(
                err.contains("không được hỗ trợ"),
                "unexpected error for {}: {}",
                url,
                err
            );
        }
    }

    #[test]
    fn parses_stripchat_rotating_mirrors_cam4_u_prefix_and_rumble_query_strip() {
        // Stripchat mirrors including stripchats.io
        let sc1 = parse_channel_url("https://stripchats.io/Milk-babier").unwrap();
        assert_eq!(sc1.platform, Platform::Stripchat);
        assert_eq!(sc1.normalized_url, "https://stripchat.com/milk-babier");

        let sc2 = parse_channel_url("https://vi.stripchats.io/LunaStar").unwrap();
        assert_eq!(sc2.platform, Platform::Stripchat);
        assert_eq!(sc2.normalized_url, "https://stripchat.com/lunastar");

        let sc3 = parse_channel_url("https://stripchat.vip/Model1").unwrap();
        assert_eq!(sc3.platform, Platform::Stripchat);
        assert_eq!(sc3.normalized_url, "https://stripchat.com/model1");

        // CAM4 /u/ prefix and locale + /u/
        let c4_u = parse_channel_url("https://www.cam4.com/u/mishabrizo").unwrap();
        assert_eq!(c4_u.platform, Platform::Cam4);
        assert_eq!(c4_u.normalized_url, "https://www.cam4.com/mishabrizo");
        assert_eq!(c4_u.streamer_slug, "mishabrizo");

        let c4_eu_u = parse_channel_url("https://www.cam4.com/en/u/mishabrizo").unwrap();
        assert_eq!(c4_eu_u.platform, Platform::Cam4);
        assert_eq!(c4_eu_u.normalized_url, "https://www.cam4.com/mishabrizo");

        assert!(parse_channel_url("https://www.cam4.com/u").is_err());
        assert!(parse_channel_url("https://www.cam4.com/en/u").is_err());
    }

    #[test]
    fn parses_myfreecams_xlivesex_camspanel_and_new_unsupported_sites() {
        // MyFreeCams URL variants
        let mfc_hash = parse_channel_url("https://www.myfreecams.com/#Alice_MFC").unwrap();
        assert_eq!(mfc_hash.platform, Platform::MyFreeCams);
        assert_eq!(mfc_hash.normalized_url, "https://www.myfreecams.com/#alice_mfc");
        assert_eq!(mfc_hash.streamer_slug, "alice_mfc");
        assert_eq!(mfc_hash.default_display_name, "Alice_MFC");

        let mfc_path = parse_channel_url("https://www.myfreecams.com/Alice_MFC").unwrap();
        assert_eq!(mfc_path.platform, Platform::MyFreeCams);
        assert_eq!(mfc_path.normalized_url, "https://www.myfreecams.com/#alice_mfc");

        let mfc_prof = parse_channel_url("https://profiles.myfreecams.com/BellaCam").unwrap();
        assert_eq!(mfc_prof.platform, Platform::MyFreeCams);
        assert_eq!(mfc_prof.normalized_url, "https://www.myfreecams.com/#bellacam");

        let mfc_mob = parse_channel_url("https://m.myfreecams.com/models/CaraLive").unwrap();
        assert_eq!(mfc_mob.platform, Platform::MyFreeCams);
        assert_eq!(mfc_mob.normalized_url, "https://www.myfreecams.com/#caralive");

        let mfc_share = parse_channel_url("https://share.myfreecams.com/DianaX").unwrap();
        assert_eq!(mfc_share.platform, Platform::MyFreeCams);
        assert_eq!(mfc_share.normalized_url, "https://www.myfreecams.com/#dianax");

        let mfc_app_room = parse_channel_url("https://app.myfreecams.com/room/aidadeverdi").unwrap();
        assert_eq!(mfc_app_room.platform, Platform::MyFreeCams);
        assert_eq!(mfc_app_room.normalized_url, "https://www.myfreecams.com/#aidadeverdi");
        assert_eq!(mfc_app_room.streamer_slug, "aidadeverdi");
        assert_eq!(mfc_app_room.default_display_name, "aidadeverdi");

        let mfc_app_room_case =
            parse_channel_url("https://app.myfreecams.com/room/AidaDeVerdi/").unwrap();
        assert_eq!(mfc_app_room_case.platform, Platform::MyFreeCams);
        assert_eq!(
            mfc_app_room_case.normalized_url,
            "https://www.myfreecams.com/#aidadeverdi"
        );
        assert_eq!(mfc_app_room_case.default_display_name, "AidaDeVerdi");

        let mfc_app_room_frag =
            parse_channel_url("app.myfreecams.com/room/aidadeverdi?ref=popular#chat").unwrap();
        assert_eq!(mfc_app_room_frag.platform, Platform::MyFreeCams);
        assert_eq!(
            mfc_app_room_frag.normalized_url,
            "https://www.myfreecams.com/#aidadeverdi"
        );

        let mfc_www_room = parse_channel_url("https://www.myfreecams.com/room/aidadeverdi").unwrap();
        assert_eq!(mfc_www_room.platform, Platform::MyFreeCams);
        assert_eq!(mfc_www_room.normalized_url, "https://www.myfreecams.com/#aidadeverdi");

        let mfc_app_rooms =
            parse_channel_url("https://app.myfreecams.com/rooms/aidadeverdi").unwrap();
        assert_eq!(mfc_app_rooms.platform, Platform::MyFreeCams);
        assert_eq!(
            mfc_app_rooms.normalized_url,
            "https://www.myfreecams.com/#aidadeverdi"
        );

        let mfc_hash_room =
            parse_channel_url("https://app.myfreecams.com/#/room/aidadeverdi").unwrap();
        assert_eq!(mfc_hash_room.platform, Platform::MyFreeCams);
        assert_eq!(
            mfc_hash_room.normalized_url,
            "https://www.myfreecams.com/#aidadeverdi"
        );

        let mfc_app_domain = parse_channel_url("https://myfreecams.app/room/aidadeverdi").unwrap();
        assert_eq!(mfc_app_domain.platform, Platform::MyFreeCams);
        assert_eq!(
            mfc_app_domain.normalized_url,
            "https://www.myfreecams.com/#aidadeverdi"
        );

        let mfc_im = parse_channel_url("https://mfc.im/AidaDeVerdi").unwrap();
        assert_eq!(mfc_im.platform, Platform::MyFreeCams);
        assert_eq!(mfc_im.normalized_url, "https://www.myfreecams.com/#aidadeverdi");

        let mfc_query =
            parse_channel_url("https://www.myfreecams.com/php/video.php?model=Alice_MFC").unwrap();
        assert_eq!(mfc_query.platform, Platform::MyFreeCams);
        assert_eq!(mfc_query.normalized_url, "https://www.myfreecams.com/#alice_mfc");

        assert!(parse_channel_url("https://www.myfreecams.com/").is_err());
        assert!(parse_channel_url("https://www.myfreecams.com/login").is_err());
        assert!(parse_channel_url("https://www.myfreecams.com/models").is_err());
        assert!(parse_channel_url("https://app.myfreecams.com/room").is_err());
        assert!(parse_channel_url("https://app.myfreecams.com/room/").is_err());
        assert!(parse_channel_url("https://app.myfreecams.com/rooms/trending").is_err());
        assert!(parse_channel_url("https://app.myfreecams.com/models/popular").is_err());
        assert!(parse_channel_url("https://www.myfreecams.com/#room").is_err());
        assert!(parse_channel_url("https://www.myfreecams.com/#login").is_err());

        // XLiveSex auto-maps to Stripchat
        let xlive = parse_channel_url("https://xlivesex.com/LunaStar").unwrap();
        assert_eq!(xlive.platform, Platform::Stripchat);
        assert_eq!(xlive.normalized_url, "https://stripchat.com/lunastar");

        // CamsPanel model URL parsing & directory rejection
        assert_eq!(
            parse_camspanel_model_url("https://camspanel.com/models/CherryXRose/").unwrap(),
            Some("https://camspanel.com/models/cherryxrose/".to_string())
        );
        assert!(parse_camspanel_model_url("https://camspanel.com/cams/girls/").is_err());
        assert!(parse_channel_url("https://camspanel.com/models/cherryxrose/").is_err());
        assert!(parse_channel_url("https://camspanel.com/cams/stripchat/").is_err());

        // CamsPanel HTML extraction
        let html_ld = r#"<html><head><script type="application/ld+json">{"@type":"ProfilePage","mainEntity":{"@type":"Person","name":"CherryXRose","sameAs":["https://stripchat.com/CherryXRose"]}}</script></head></html>"#;
        assert_eq!(
            extract_camspanel_origin_url_from_html(html_ld).unwrap(),
            "https://stripchat.com/CherryXRose"
        );

        let html_go_sc = r#"<a class="model__play" href="/go/stripchat/cherryxrose/">Watch</a>"#;
        assert_eq!(
            extract_camspanel_origin_url_from_html(html_go_sc).unwrap(),
            "https://stripchat.com/cherryxrose"
        );

        let html_go_mfc = r#"<a class="model__play" href="/go/mfc/AliceMFC/">Watch</a>"#;
        assert_eq!(
            extract_camspanel_origin_url_from_html(html_go_mfc).unwrap(),
            "https://www.myfreecams.com/#AliceMFC"
        );

        let html_go_other = r#"<a class="model__play" href="/go/streamate/SomeModel/">Watch</a>"#;
        let other_err = extract_camspanel_origin_url_from_html(html_go_other).unwrap_err();
        assert!(other_err.contains("streamate"), "unexpected err: {}", other_err);

        // SinParty BlackLabel & SinCam URL variants
        let sp_bl = parse_channel_url("https://sinparty.com/live/taniakatts").unwrap();
        assert_eq!(sp_bl.platform, Platform::SinParty);
        assert_eq!(sp_bl.normalized_url, "https://sinparty.com/live/taniakatts");
        assert_eq!(sp_bl.streamer_slug, "taniakatts");
        assert_eq!(sp_bl.default_display_name, "taniakatts");

        let sp_bl_en = parse_channel_url("https://sinparty.com/en/live/TaniaKatts/").unwrap();
        assert_eq!(sp_bl_en.platform, Platform::SinParty);
        assert_eq!(sp_bl_en.normalized_url, "https://sinparty.com/live/taniakatts");
        assert_eq!(sp_bl_en.default_display_name, "TaniaKatts");

        let sp_bl_de_gay = parse_channel_url("https://sinparty.com/de/gay/live/ModelOne").unwrap();
        assert_eq!(sp_bl_de_gay.platform, Platform::SinParty);
        assert_eq!(sp_bl_de_gay.normalized_url, "https://sinparty.com/live/modelone");
        assert_eq!(sp_bl_de_gay.default_display_name, "ModelOne");

        let sp_bl_fil = parse_channel_url("https://sinparty.com/fil/live/Test_Cam").unwrap();
        assert_eq!(sp_bl_fil.platform, Platform::SinParty);
        assert_eq!(sp_bl_fil.normalized_url, "https://sinparty.com/live/test_cam");
        assert_eq!(sp_bl_fil.default_display_name, "Test_Cam");

        let sp_sc = parse_channel_url("https://sinparty.com/ganseloimix").unwrap();
        assert_eq!(sp_sc.platform, Platform::SinParty);
        assert_eq!(sp_sc.normalized_url, "https://sinparty.com/ganseloimix");
        assert_eq!(sp_sc.streamer_slug, "ganseloimix");

        let sp_sc_gay = parse_channel_url("https://sinparty.com/en/gay/HeathCalder").unwrap();
        assert_eq!(sp_sc_gay.platform, Platform::SinParty);
        assert_eq!(sp_sc_gay.normalized_url, "https://sinparty.com/heathcalder");
        assert_eq!(sp_sc_gay.default_display_name, "HeathCalder");

        for bad in [
            "https://sinparty.com/",
            "https://sinparty.com/live",
            "https://sinparty.com/en/live",
            "https://sinparty.com/discover",
            "https://sinparty.com/creators",
            "https://sinparty.com/login",
            "https://sinparty.com/live/discover",
            "https://sinparty.com/gay",
        ] {
            assert!(parse_channel_url(bad).is_err(), "should reject {}", bad);
        }

        // 4 explicitly rejected unviable platforms with clear reason
        let rejected_cases = [
            ("https://www.amateur.tv/en/model1", "Widevine DRM"),
            ("https://swag.live/user/abc", "WebRTC/Agora"),
            ("https://www.sakuralive.com/model", "Cloudflare"),
            ("https://www.livejasmin.com/en/chat-html5/ModelX", "giới hạn mạnh"),
        ];
        for (u, expected) in rejected_cases {
            let err = parse_channel_url(u).expect_err(&format!("should reject {}", u));
            assert!(
                err.contains(expected),
                "expected '{}' in error for {}, got: {}",
                expected,
                u,
                err
            );
        }
    }

    #[test]
    fn parse_channel_url_handles_multibyte_mfc_fragment_without_panic() {
        let _ = parse_channel_url("https://www.myfreecams.com/#đăng_nhập_mfc");
        let _ = parse_channel_url("https://www.myfreecams.com/#môđun");
    }
}
