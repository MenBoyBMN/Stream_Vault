use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Platform {
    // Cam / 18+
    Chaturbate,
    Stripchat,
    BongaCams,
    Cam4,
    CamSoda,
    // Global & Gaming
    #[serde(rename = "youtube")]
    YouTube,
    Twitch,
    Kick,
    Rumble,
    Trovo,
    VkPlay,
    // Social
    #[serde(rename = "tiktok")]
    TikTok,
    Facebook,
    Instagram,
    Twitter,
    // Asian
    Bigo,
    Bilibili,
    Douyin,
    Huya,
    Douyu,
    Soop,
    TwitCasting,
    NicoNico,
    // Direct & Other
    DirectStream,
    Generic,
}

impl Platform {
    pub const ALL: &'static [Platform] = &[
        Platform::Chaturbate,
        Platform::Stripchat,
        Platform::BongaCams,
        Platform::Cam4,
        Platform::CamSoda,
        Platform::YouTube,
        Platform::Twitch,
        Platform::Kick,
        Platform::Rumble,
        Platform::Trovo,
        Platform::VkPlay,
        Platform::TikTok,
        Platform::Facebook,
        Platform::Instagram,
        Platform::Twitter,
        Platform::Bigo,
        Platform::Bilibili,
        Platform::Douyin,
        Platform::Huya,
        Platform::Douyu,
        Platform::Soop,
        Platform::TwitCasting,
        Platform::NicoNico,
        Platform::DirectStream,
        Platform::Generic,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Platform::Chaturbate => "chaturbate",
            Platform::Stripchat => "stripchat",
            Platform::BongaCams => "bongaCams",
            Platform::Cam4 => "cam4",
            Platform::CamSoda => "camSoda",
            Platform::YouTube => "youtube",
            Platform::Twitch => "twitch",
            Platform::Kick => "kick",
            Platform::Rumble => "rumble",
            Platform::Trovo => "trovo",
            Platform::VkPlay => "vkPlay",
            Platform::TikTok => "tiktok",
            Platform::Facebook => "facebook",
            Platform::Instagram => "instagram",
            Platform::Twitter => "twitter",
            Platform::Bigo => "bigo",
            Platform::Bilibili => "bilibili",
            Platform::Douyin => "douyin",
            Platform::Huya => "huya",
            Platform::Douyu => "douyu",
            Platform::Soop => "soop",
            Platform::TwitCasting => "twitCasting",
            Platform::NicoNico => "nicoNico",
            Platform::DirectStream => "directStream",
            Platform::Generic => "generic",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "chaturbate" => Platform::Chaturbate,
            "stripchat" => Platform::Stripchat,
            "bongacams" => Platform::BongaCams,
            "cam4" => Platform::Cam4,
            "camsoda" => Platform::CamSoda,
            "youtube" => Platform::YouTube,
            "twitch" => Platform::Twitch,
            "kick" => Platform::Kick,
            "rumble" => Platform::Rumble,
            "trovo" => Platform::Trovo,
            "vkplay" => Platform::VkPlay,
            "tiktok" => Platform::TikTok,
            "facebook" => Platform::Facebook,
            "instagram" => Platform::Instagram,
            "twitter" | "x" => Platform::Twitter,
            "bigo" => Platform::Bigo,
            "bilibili" => Platform::Bilibili,
            "douyin" => Platform::Douyin,
            "huya" => Platform::Huya,
            "douyu" => Platform::Douyu,
            "soop" | "afreecatv" => Platform::Soop,
            "twitcasting" => Platform::TwitCasting,
            "niconico" => Platform::NicoNico,
            "directstream" | "direct" => Platform::DirectStream,
            _ => Platform::Generic,
        }
    }

    pub fn is_adult(&self) -> bool {
        matches!(
            self,
            Platform::Chaturbate
                | Platform::Stripchat
                | Platform::BongaCams
                | Platform::Cam4
                | Platform::CamSoda
        )
    }

    pub fn default_impersonate(&self) -> bool {
        matches!(
            self,
            Platform::Chaturbate
                | Platform::Stripchat
                | Platform::BongaCams
                | Platform::Cam4
                | Platform::CamSoda
                | Platform::Kick
                | Platform::TikTok
                | Platform::Facebook
                | Platform::Douyin
        )
    }

    pub fn min_poll_secs(&self) -> u64 {
        match self {
            Platform::YouTube | Platform::Twitch => 20,
            Platform::Chaturbate
            | Platform::Stripchat
            | Platform::BongaCams
            | Platform::CamSoda => 25,
            Platform::Kick | Platform::TikTok | Platform::Douyin => 30,
            Platform::DirectStream => 15,
            _ => 30,
        }
    }

    pub fn supports_streamlink(&self) -> bool {
        matches!(
            self,
            Platform::Twitch
                | Platform::YouTube
                | Platform::Kick
                | Platform::Trovo
                | Platform::TikTok
                | Platform::Facebook
                | Platform::Bigo
                | Platform::Bilibili
                | Platform::Huya
                | Platform::Douyu
                | Platform::Soop
                | Platform::TwitCasting
                | Platform::NicoNico
                | Platform::VkPlay
                | Platform::Generic
        )
    }

    pub fn prefers_streamlink_first(&self) -> bool {
        matches!(self, Platform::Trovo)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EnginePreference {
    Auto,
    YtDlp,
    Streamlink,
    DirectFfmpeg,
}

impl EnginePreference {
    pub fn as_str(&self) -> &'static str {
        match self {
            EnginePreference::Auto => "auto",
            EnginePreference::YtDlp => "ytDlp",
            EnginePreference::Streamlink => "streamlink",
            EnginePreference::DirectFfmpeg => "directFfmpeg",
        }
    }

    pub fn from_str_opt(s: Option<&str>) -> Option<Self> {
        match s {
            Some("auto") => Some(EnginePreference::Auto),
            Some("ytDlp") => Some(EnginePreference::YtDlp),
            Some("streamlink") => Some(EnginePreference::Streamlink),
            Some("directFfmpeg") => Some(EnginePreference::DirectFfmpeg),
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecordMode {
    Auto,
    #[default]
    AskApproval,
}

impl RecordMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            RecordMode::Auto => "auto",
            RecordMode::AskApproval => "askApproval",
        }
    }

    pub fn from_str_opt(s: Option<&str>) -> Option<Self> {
        match s {
            Some("auto") => Some(RecordMode::Auto),
            Some("askApproval") => Some(RecordMode::AskApproval),
            _ => None,
        }
    }
}

fn default_record_mode() -> RecordMode {
    RecordMode::AskApproval
}

fn default_live_screenshot_enabled() -> bool {
    true
}

fn default_live_screenshot_interval_secs() -> u64 {
    15
}

fn default_auto_cleanup_junk() -> bool {
    true
}

fn default_force_ipv4() -> bool {
    true
}

fn default_use_system_proxy() -> bool {
    true
}

fn default_auto_check_updates() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResolutionCap {
    #[serde(rename = "best")]
    Best,
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "720p")]
    P720,
    #[serde(rename = "480p")]
    P480,
    #[serde(rename = "360p")]
    P360,
}

impl ResolutionCap {
    pub fn max_height(&self) -> u32 {
        match self {
            ResolutionCap::Best => 0,
            ResolutionCap::P1080 => 1080,
            ResolutionCap::P720 => 720,
            ResolutionCap::P480 => 480,
            ResolutionCap::P360 => 360,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            ResolutionCap::Best => "best",
            ResolutionCap::P1080 => "1080p",
            ResolutionCap::P720 => "720p",
            ResolutionCap::P480 => "480p",
            ResolutionCap::P360 => "360p",
        }
    }

    pub fn from_str_opt(s: Option<&str>) -> Option<Self> {
        match s {
            Some("best") => Some(ResolutionCap::Best),
            Some("1080p") => Some(ResolutionCap::P1080),
            Some("720p") => Some(ResolutionCap::P720),
            Some("480p") => Some(ResolutionCap::P480),
            Some("360p") => Some(ResolutionCap::P360),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChannelStatus {
    Idle,
    Monitoring,
    Private,
    Checking,
    PendingApproval,
    DeclinedLive,
    Recording,
    GraceWait,
    PausedByUser,
    Finalizing,
    RateLimited,
    LoginRequired,
    GeoBlocked,
    DiskFull,
    StorageFull,
    Error,
}

impl ChannelStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChannelStatus::Idle => "idle",
            ChannelStatus::Monitoring => "monitoring",
            ChannelStatus::Private => "private",
            ChannelStatus::Checking => "checking",
            ChannelStatus::PendingApproval => "pendingApproval",
            ChannelStatus::DeclinedLive => "declinedLive",
            ChannelStatus::Recording => "recording",
            ChannelStatus::GraceWait => "graceWait",
            ChannelStatus::PausedByUser => "pausedByUser",
            ChannelStatus::Finalizing => "finalizing",
            ChannelStatus::RateLimited => "rateLimited",
            ChannelStatus::LoginRequired => "loginRequired",
            ChannelStatus::GeoBlocked => "geoBlocked",
            ChannelStatus::DiskFull => "diskFull",
            ChannelStatus::StorageFull => "storageFull",
            ChannelStatus::Error => "error",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "idle" => ChannelStatus::Idle,
            "monitoring" => ChannelStatus::Monitoring,
            "private" => ChannelStatus::Private,
            "checking" => ChannelStatus::Checking,
            "pendingApproval" => ChannelStatus::PendingApproval,
            "declinedLive" => ChannelStatus::DeclinedLive,
            "recording" => ChannelStatus::Recording,
            "graceWait" => ChannelStatus::GraceWait,
            "pausedByUser" => ChannelStatus::PausedByUser,
            "finalizing" => ChannelStatus::Finalizing,
            "rateLimited" => ChannelStatus::RateLimited,
            "loginRequired" => ChannelStatus::LoginRequired,
            "geoBlocked" => ChannelStatus::GeoBlocked,
            "diskFull" => ChannelStatus::DiskFull,
            "storageFull" => ChannelStatus::StorageFull,
            "error" => ChannelStatus::Error,
            _ => ChannelStatus::Idle,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformSpec {
    pub id: Platform,
    pub label: String,
    pub short_tag: String,
    pub category: String,
    pub default_impersonate: bool,
    pub min_poll_secs: u64,
    pub supports_streamlink: bool,
    pub url_example: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: String,
    pub url: String,
    pub platform: Platform,
    pub streamer_slug: String,
    pub display_name: String,
    pub enabled: bool,
    pub resolution_override: Option<ResolutionCap>,
    #[serde(default)]
    pub engine_override: Option<EnginePreference>,
    #[serde(default)]
    pub record_mode_override: Option<RecordMode>,
    pub status: ChannelStatus,
    pub status_detail: Option<String>,
    pub active_session_id: Option<String>,
    pub current_part: u32,
    pub recording_started_at: Option<String>,
    #[serde(default)]
    pub live_detected_at: Option<String>,
    pub recorded_bytes: u64,
    pub recorded_duration_secs: u64,
    pub resolved_resolution: Option<String>,
    pub grace_until: Option<String>,
    pub last_checked_at: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub avatar_images: Vec<String>,
    #[serde(default)]
    pub screenshot_enabled_override: Option<bool>,
    #[serde(default)]
    pub screenshot_interval_override: Option<u64>,
    #[serde(default)]
    pub last_screenshot_at: Option<String>,
    #[serde(default)]
    pub is_starred: bool,
    #[serde(default)]
    pub last_live_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingEntry {
    pub id: String,
    pub channel_id: String,
    pub channel_name: String,
    pub platform: Platform,
    pub streamer_slug: String,
    pub file_path: String,
    pub file_name: String,
    pub part_number: u32,
    pub duration_secs: u64,
    pub file_size_bytes: u64,
    pub resolution: Option<String>,
    pub started_at: String,
    pub ended_at: String,
    #[serde(default)]
    pub is_edited: bool,
    #[serde(default)]
    pub is_external: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformConfig {
    pub cookies_path: Option<String>,
    #[serde(default)]
    pub cookies_from_browser: Option<String>,
    pub proxy_url: Option<String>,
    #[serde(default)]
    pub impersonate_browser: bool,
}

impl PlatformConfig {
    pub fn default_for(platform: Platform) -> Self {
        Self {
            cookies_path: None,
            cookies_from_browser: None,
            proxy_url: None,
            impersonate_browser: platform.default_impersonate(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub save_dir: String,
    pub default_resolution: ResolutionCap,
    pub poll_interval_secs: u64,
    pub grace_period_secs: u64,
    pub max_concurrent_recordings: u32,
    pub min_free_disk_gb: u64,
    #[serde(default)]
    pub max_folder_size_gb: u64,
    pub minimize_to_tray: bool,
    pub discreet_mode: bool,
    #[serde(default)]
    pub ghost_mode: bool,
    pub auto_start: bool,
    pub global_monitoring_paused: bool,
    #[serde(default = "default_record_mode")]
    pub default_record_mode: RecordMode,
    #[serde(default)]
    pub alert_mask_details: bool,
    #[serde(default)]
    pub alert_sound_enabled: bool,
    #[serde(default = "default_live_screenshot_enabled")]
    pub live_screenshot_enabled: bool,
    #[serde(default = "default_live_screenshot_interval_secs")]
    pub live_screenshot_interval_secs: u64,
    #[serde(default = "default_auto_cleanup_junk")]
    pub auto_cleanup_junk: bool,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub skipped_update_version: Option<String>,
    pub ffmpeg_path_override: Option<String>,
    pub ytdlp_path_override: Option<String>,
    #[serde(default)]
    pub streamlink_path_override: Option<String>,
    #[serde(default)]
    pub global_proxy_url: Option<String>,
    #[serde(default)]
    pub adult_proxy_url: Option<String>,
    #[serde(default = "default_force_ipv4")]
    pub force_ipv4: bool,
    #[serde(default = "default_use_system_proxy")]
    pub use_system_proxy: bool,
    #[serde(default)]
    pub adult_impersonate_migrated: bool,
    pub platforms: HashMap<Platform, PlatformConfig>,
}

impl AppSettings {
    pub fn default_with_save_dir(save_dir: String) -> Self {
        let mut platforms = HashMap::new();
        for &p in Platform::ALL {
            platforms.insert(p, PlatformConfig::default_for(p));
        }

        Self {
            save_dir,
            default_resolution: ResolutionCap::P1080,
            poll_interval_secs: 45,
            grace_period_secs: 240,
            max_concurrent_recordings: 5,
            min_free_disk_gb: 5,
            max_folder_size_gb: 0,
            minimize_to_tray: true,
            discreet_mode: true,
            ghost_mode: false,
            auto_start: false,
            global_monitoring_paused: false,
            default_record_mode: RecordMode::AskApproval,
            alert_mask_details: false,
            alert_sound_enabled: false,
            live_screenshot_enabled: true,
            live_screenshot_interval_secs: 15,
            auto_cleanup_junk: true,
            auto_check_updates: true,
            skipped_update_version: None,
            ffmpeg_path_override: None,
            ytdlp_path_override: None,
            streamlink_path_override: None,
            global_proxy_url: None,
            adult_proxy_url: None,
            force_ipv4: true,
            use_system_proxy: true,
            adult_impersonate_migrated: true,
            platforms,
        }
    }

    pub fn ensure_all_platforms(&mut self) {
        for &p in Platform::ALL {
            self.platforms
                .entry(p)
                .or_insert_with(|| PlatformConfig::default_for(p));
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub ffmpeg_available: bool,
    pub ffmpeg_path: Option<String>,
    pub ffmpeg_version: Option<String>,
    #[serde(default)]
    pub ffprobe_available: bool,
    pub ytdlp_available: bool,
    pub ytdlp_path: Option<String>,
    pub ytdlp_version: Option<String>,
    pub streamlink_available: bool,
    pub streamlink_path: Option<String>,
    pub streamlink_version: Option<String>,
    pub disk_free_bytes: u64,
    pub disk_total_bytes: u64,
    #[serde(default)]
    pub save_dir_used_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SiteDiagnosticStatus {
    Ok,
    DnsBlocked,
    SniOrTimeout,
    ProxyError,
    HttpError,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteDiagnosticResult {
    pub platform: Platform,
    pub label: String,
    pub url: String,
    pub status: SiteDiagnosticStatus,
    pub http_status: Option<u16>,
    pub latency_ms: u64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkDiagnosticReport {
    pub checked_at: String,
    pub effective_proxy: Option<String>,
    pub system_proxy: Option<String>,
    pub force_ipv4: bool,
    pub summary: String,
    pub results: Vec<SiteDiagnosticResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkAddResult {
    pub added: Vec<Channel>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshAllResult {
    pub queued: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChannelGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub channel_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStateSnapshot {
    pub channels: Vec<Channel>,
    pub settings: AppSettings,
    pub preview_port: u16,
    pub engine_status: EngineStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveWorkStatus {
    pub active_recordings: usize,
    pub active_editor_export: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NoteTag {
    #[default]
    Idea,
    Bugfix,
    Channel,
    General,
}

impl NoteTag {
    pub fn as_str(&self) -> &'static str {
        match self {
            NoteTag::Idea => "idea",
            NoteTag::Bugfix => "bugfix",
            NoteTag::Channel => "channel",
            NoteTag::General => "general",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "bugfix" => NoteTag::Bugfix,
            "channel" => NoteTag::Channel,
            "general" => NoteTag::General,
            _ => NoteTag::Idea,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuickNote {
    pub id: String,
    pub title: String,
    pub content: String,
    pub tag: NoteTag,
    pub pinned: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveQuickNoteRequest {
    pub id: Option<String>,
    pub title: String,
    pub content: String,
    pub tag: NoteTag,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkDeleteChannelsResult {
    pub deleted_count: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkDeleteRecordingsResult {
    pub deleted_count: usize,
    pub freed_bytes: u64,
    pub errors: Vec<String>,
}
