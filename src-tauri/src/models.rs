use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Platform {
    // Cam / 18+
    Chaturbate,
    Stripchat,
    BongaCams,
    Cam4,
    CamSoda,
    MyFreeCams,
    SinParty,
    // Global & Gaming
    #[serde(rename = "youtube")]
    YouTube,
    Twitch,
    Kick,
    // Social
    #[serde(rename = "tiktok")]
    TikTok,
    Facebook,
    // Asian
    Bigo,
    Bilibili,
    TwitCasting,
    // Direct & Other
    DirectStream,
    Generic,
}

impl Platform {
    pub const REMOVED_SLUGS: &'static [&'static str] = &[
        "instagram",
        "douyin",
        "twitter",
        "douyu",
        "huya",
        "trovo",
        "vkPlay",
        "soop",
        "rumble",
        "nicoNico",
    ];

    pub const ALL: &'static [Platform] = &[
        Platform::Chaturbate,
        Platform::Stripchat,
        Platform::BongaCams,
        Platform::Cam4,
        Platform::CamSoda,
        Platform::MyFreeCams,
        Platform::SinParty,
        Platform::YouTube,
        Platform::Twitch,
        Platform::Kick,
        Platform::TikTok,
        Platform::Facebook,
        Platform::Bigo,
        Platform::Bilibili,
        Platform::TwitCasting,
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
            Platform::MyFreeCams => "myFreeCams",
            Platform::SinParty => "sinParty",
            Platform::YouTube => "youtube",
            Platform::Twitch => "twitch",
            Platform::Kick => "kick",
            Platform::TikTok => "tiktok",
            Platform::Facebook => "facebook",
            Platform::Bigo => "bigo",
            Platform::Bilibili => "bilibili",
            Platform::TwitCasting => "twitCasting",
            Platform::DirectStream => "directStream",
            Platform::Generic => "generic",
        }
    }

    pub fn try_from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "chaturbate" => Some(Platform::Chaturbate),
            "stripchat" => Some(Platform::Stripchat),
            "bongacams" => Some(Platform::BongaCams),
            "cam4" => Some(Platform::Cam4),
            "camsoda" => Some(Platform::CamSoda),
            "myfreecams" | "mfc" => Some(Platform::MyFreeCams),
            "sinparty" | "sp" => Some(Platform::SinParty),
            "youtube" => Some(Platform::YouTube),
            "twitch" => Some(Platform::Twitch),
            "kick" => Some(Platform::Kick),
            "tiktok" => Some(Platform::TikTok),
            "facebook" => Some(Platform::Facebook),
            "bigo" => Some(Platform::Bigo),
            "bilibili" => Some(Platform::Bilibili),
            "twitcasting" => Some(Platform::TwitCasting),
            "directstream" | "direct" => Some(Platform::DirectStream),
            "generic" => Some(Platform::Generic),
            _ => None,
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        Self::try_from_str(s).unwrap_or(Platform::Generic)
    }

    pub fn is_adult(&self) -> bool {
        matches!(
            self,
            Platform::Chaturbate
                | Platform::Stripchat
                | Platform::BongaCams
                | Platform::Cam4
                | Platform::CamSoda
                | Platform::MyFreeCams
                | Platform::SinParty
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
                | Platform::Bigo
        )
    }

    pub fn min_poll_secs(&self) -> u64 {
        match self {
            Platform::YouTube | Platform::Twitch => 20,
            Platform::Chaturbate
            | Platform::Stripchat
            | Platform::BongaCams
            | Platform::Cam4
            | Platform::CamSoda
            | Platform::MyFreeCams
            | Platform::SinParty => 25,
            Platform::Kick | Platform::TikTok | Platform::Bigo => 30,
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
                | Platform::TikTok
                | Platform::Facebook
                | Platform::Bigo
                | Platform::Bilibili
                | Platform::TwitCasting
                | Platform::Generic
        )
    }

    pub fn prefers_streamlink_first(&self) -> bool {
        false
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

fn default_auto_update_tools() -> bool {
    true
}

fn default_auto_self_heal_enabled() -> bool {
    true
}

fn default_auto_cookie_on_demand() -> bool {
    true
}

fn default_filename_template() -> String {
    "{date}_{time}_p{part}".to_string()
}

fn default_auto_prune_target_percent() -> u8 {
    90
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelegramConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub bot_token: String,
    #[serde(default)]
    pub chat_id: String,
    #[serde(default = "default_true")]
    pub interactive_bot_enabled: bool,
}

impl Default for TelegramConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            bot_token: String::new(),
            chat_id: String::new(),
            interactive_bot_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordWebhookConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub webhook_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomWebhookConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub secret_header_name: Option<String>,
    #[serde(default)]
    pub secret_header_value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationEventsConfig {
    #[serde(default = "default_true")]
    pub live_detected: bool,
    #[serde(default = "default_true")]
    pub recording_started: bool,
    #[serde(default = "default_true")]
    pub recording_finished: bool,
    #[serde(default)]
    pub auto_split_part: bool,
    #[serde(default = "default_true")]
    pub auto_pruned: bool,
    #[serde(default = "default_true")]
    pub auth_expired: bool,
    #[serde(default = "default_true")]
    pub storage_or_disk_full: bool,
    #[serde(default = "default_true")]
    pub errors: bool,
}

impl Default for NotificationEventsConfig {
    fn default() -> Self {
        Self {
            live_detected: true,
            recording_started: true,
            recording_finished: true,
            auto_split_part: false,
            auto_pruned: true,
            auth_expired: true,
            storage_or_disk_full: true,
            errors: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationPrivacyConfig {
    #[serde(default)]
    pub mask_details: Option<bool>,
    #[serde(default = "default_true")]
    pub attach_snapshot_normal: bool,
    #[serde(default)]
    pub attach_snapshot_adult: bool,
}

impl Default for NotificationPrivacyConfig {
    fn default() -> Self {
        Self {
            mask_details: None,
            attach_snapshot_normal: true,
            attach_snapshot_adult: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub telegram: TelegramConfig,
    #[serde(default)]
    pub discord: DiscordWebhookConfig,
    #[serde(default)]
    pub custom_webhook: CustomWebhookConfig,
    #[serde(default)]
    pub events: NotificationEventsConfig,
    #[serde(default)]
    pub privacy: NotificationPrivacyConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoPrunePreviewReport {
    pub eligible_count: usize,
    pub eligible_bytes: u64,
    pub protected_count: usize,
    pub protected_bytes: u64,
    pub starred_eligible_count: usize,
    pub current_used_bytes: u64,
    pub max_bytes: u64,
    pub target_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoPruneResult {
    pub deleted_count: usize,
    pub freed_bytes: u64,
    pub deleted_files: Vec<String>,
    pub eligible_remaining_count: usize,
    pub protected_bytes: u64,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderLayoutPreset {
    #[default]
    PlatformChannel,
    ChannelOnly,
    PlatformChannelYearMonth,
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
    FilteredOut,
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
            ChannelStatus::FilteredOut => "filteredOut",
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
            "filteredOut" => ChannelStatus::FilteredOut,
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
    #[serde(default)]
    pub supports_in_app_login: bool,
    #[serde(default)]
    pub webview_login_caveat: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuthSessionStatus {
    Active,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformAuthSession {
    pub status: AuthSessionStatus,
    pub cookie_count: usize,
    pub updated_at: String,
    #[serde(default)]
    pub consecutive_auth_failures: u8,
    #[serde(default)]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenLoginWindowResult {
    pub platform: Platform,
    pub login_url: String,
    pub proxy_applied: bool,
    pub caveat: Option<String>,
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
    #[serde(default)]
    pub finalize_progress: Option<u8>,
    #[serde(default)]
    pub live_title: Option<String>,
    #[serde(default)]
    pub live_viewer_count: Option<u64>,
    #[serde(default)]
    pub live_category: Option<String>,
    #[serde(default)]
    pub title_include_keywords: Vec<String>,
    #[serde(default)]
    pub title_exclude_keywords: Vec<String>,
    #[serde(default)]
    pub auto_split_max_minutes_override: Option<u64>,
    #[serde(default)]
    pub auto_split_max_mb_override: Option<u64>,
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
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub stream_title: Option<String>,
    #[serde(default)]
    pub peak_viewers: Option<u64>,
    #[serde(default)]
    pub cloud_synced_at: Option<String>,
    #[serde(default)]
    pub cloud_remote_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CloudSyncMode {
    #[default]
    Disabled,
    RcloneDrive,
    LocalDriveFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CloudSyncTrigger {
    #[default]
    EditedOnly,
    Both,
    RawOnly,
    ManualOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CloudFolderLayout {
    #[default]
    PlatformChannel,
    ChannelOnly,
    Flat,
}

fn default_cloud_remote_name() -> String {
    "gdrive".to_string()
}

fn default_cloud_base_folder() -> String {
    "StreamVault".to_string()
}

fn default_cloud_max_concurrent() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSyncSettings {
    #[serde(default)]
    pub mode: CloudSyncMode,
    #[serde(default)]
    pub trigger: CloudSyncTrigger,
    #[serde(default = "default_cloud_remote_name")]
    pub remote_name: String,
    #[serde(default = "default_cloud_base_folder")]
    pub remote_base_folder: String,
    #[serde(default)]
    pub local_drive_dir: Option<String>,
    #[serde(default)]
    pub folder_layout: CloudFolderLayout,
    #[serde(default = "default_cloud_max_concurrent")]
    pub max_concurrent_uploads: u32,
    #[serde(default)]
    pub bandwidth_limit_mbps: u32,
    #[serde(default)]
    pub delete_local_after_upload: bool,
    #[serde(default = "default_local_drive_delete_delay_mins")]
    pub local_drive_delete_delay_mins: u32,
    #[serde(default)]
    pub post_process_command: Option<String>,
}

fn default_local_drive_delete_delay_mins() -> u32 {
    15
}

impl Default for CloudSyncSettings {
    fn default() -> Self {
        Self {
            mode: CloudSyncMode::Disabled,
            trigger: CloudSyncTrigger::EditedOnly,
            remote_name: default_cloud_remote_name(),
            remote_base_folder: default_cloud_base_folder(),
            local_drive_dir: None,
            folder_layout: CloudFolderLayout::PlatformChannel,
            max_concurrent_uploads: 1,
            bandwidth_limit_mbps: 0,
            delete_local_after_upload: false,
            local_drive_delete_delay_mins: default_local_drive_delete_delay_mins(),
            post_process_command: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingLocalDelete {
    pub id: String,
    pub recording_id: String,
    pub file_name: String,
    pub src_path: String,
    pub dst_path: String,
    pub expected_bytes: u64,
    pub created_at: String,
    pub delete_after_utc: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CloudUploadJobStatus {
    Queued,
    Uploading,
    Verifying,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudUploadJob {
    pub job_id: String,
    pub recording_id: String,
    pub file_path: String,
    pub file_name: String,
    pub channel_name: String,
    pub platform: Platform,
    pub destination_label: String,
    pub file_size_bytes: u64,
    pub uploaded_bytes: u64,
    pub percent: f32,
    pub speed_bps: u64,
    pub status: CloudUploadJobStatus,
    pub error: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub deleted_local: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RcloneAuthStatus {
    pub rclone_available: bool,
    pub rclone_path: Option<String>,
    pub rclone_version: Option<String>,
    pub gdrive_connected: bool,
    pub remote_name: String,
    pub config_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionBookmark {
    pub id: String,
    pub session_id: String,
    pub recording_id: Option<String>,
    pub channel_id: String,
    pub offset_secs: f64,
    pub label: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VodDownloadStatus {
    Queued,
    Downloading,
    Processing,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VodDownloadJob {
    pub job_id: String,
    pub url: String,
    pub title: String,
    pub resolution_cap: ResolutionCap,
    pub status: VodDownloadStatus,
    pub percent: f32,
    pub speed_text: Option<String>,
    pub output_path: Option<String>,
    pub recording_id: Option<String>,
    pub error: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuickMergeFaststartMode {
    #[default]
    Auto,
    Always,
    Never,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeRecordingsRequest {
    pub recording_ids: Vec<String>,
    pub output_title: Option<String>,
    #[serde(default)]
    pub delete_sources_after_merge: bool,
    #[serde(default)]
    pub faststart_mode: QuickMergeFaststartMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeRecordingsResult {
    pub recording: RecordingEntry,
    pub deleted_source_count: usize,
}

fn default_boss_key_enabled() -> bool {
    true
}

fn default_min_recording_duration_secs() -> u64 {
    300
}

fn default_scratch_min_free_gb() -> u64 {
    15
}

fn default_proxy_max_cache_gb() -> u64 {
    12
}

fn default_max_concurrent_finalizes() -> u32 {
    1
}

fn default_boss_key_shortcut() -> String {
    "Ctrl+Shift+H".to_string()
}

fn default_pin_lock_on_boss_key() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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

fn deserialize_platform_map<'de, D, V>(deserializer: D) -> Result<HashMap<Platform, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: serde::Deserialize<'de>,
{
    let raw: HashMap<String, V> = HashMap::deserialize(deserializer)?;
    let mut out = HashMap::new();
    for (k, v) in raw {
        if let Some(p) = Platform::try_from_str(&k) {
            out.insert(p, v);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub save_dir: String,
    #[serde(default)]
    pub scratch_dir: Option<String>,
    #[serde(default = "default_scratch_min_free_gb")]
    pub scratch_min_free_gb: u64,
    #[serde(default = "default_proxy_max_cache_gb")]
    pub proxy_max_cache_gb: u64,
    #[serde(default = "default_max_concurrent_finalizes")]
    pub max_concurrent_finalizes: u32,
    #[serde(default)]
    pub internet_speed_mbps: u32,
    #[serde(default = "default_true")]
    pub min_duration_skip_split_and_recovery: bool,
    pub default_resolution: ResolutionCap,
    pub poll_interval_secs: u64,
    pub grace_period_secs: u64,
    #[serde(default = "default_min_recording_duration_secs")]
    pub min_recording_duration_secs: u64,
    pub max_concurrent_recordings: u32,
    pub min_free_disk_gb: u64,
    #[serde(default)]
    pub max_folder_size_gb: u64,
    #[serde(default)]
    pub folder_layout_preset: FolderLayoutPreset,
    #[serde(default = "default_filename_template")]
    pub filename_template: String,
    #[serde(default)]
    pub auto_split_max_minutes: u64,
    #[serde(default)]
    pub auto_split_max_mb: u64,
    #[serde(default)]
    pub auto_prune_enabled: bool,
    #[serde(default = "default_auto_prune_target_percent")]
    pub auto_prune_target_percent: u8,
    #[serde(default)]
    pub auto_prune_max_age_days: u32,
    #[serde(default)]
    pub notifications: NotificationSettings,
    #[serde(default)]
    pub cloud_sync: CloudSyncSettings,
    #[serde(default = "default_boss_key_enabled")]
    pub boss_key_enabled: bool,
    #[serde(default = "default_boss_key_shortcut")]
    pub boss_key_shortcut: String,
    #[serde(default)]
    pub app_pin_enabled: bool,
    #[serde(default)]
    pub app_pin_hash: Option<String>,
    #[serde(default)]
    pub app_pin_salt: Option<String>,
    #[serde(default)]
    pub pin_idle_lock_minutes: u32,
    #[serde(default = "default_pin_lock_on_boss_key")]
    pub pin_lock_on_boss_key: bool,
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
    #[serde(default = "default_auto_update_tools")]
    pub auto_update_tools: bool,
    #[serde(default = "default_auto_self_heal_enabled")]
    pub auto_self_heal_enabled: bool,
    #[serde(default)]
    pub last_tools_update_check_at: Option<String>,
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
    #[serde(default)]
    pub platform_impersonate_v2_migrated: bool,
    #[serde(default = "default_auto_cookie_on_demand")]
    pub auto_cookie_on_demand: bool,
    #[serde(default)]
    pub global_cookies_path: Option<String>,
    #[serde(default)]
    pub global_cookies_from_browser: Option<String>,
    #[serde(default, deserialize_with = "deserialize_platform_map")]
    pub platform_auth_sessions: HashMap<Platform, PlatformAuthSession>,
    #[serde(default, deserialize_with = "deserialize_platform_map")]
    pub platforms: HashMap<Platform, PlatformConfig>,
}

impl AppSettings {
    /// Returns a copy safe to send over IPC to the WebView frontend.
    /// Does NOT affect SQLite serialization (`db::save_settings` persists the real struct).
    pub fn redacted_for_frontend(&self) -> Self {
        let mut copy = self.clone();
        copy.app_pin_hash = None;
        copy.app_pin_salt = None;
        copy
    }

    pub fn effective_scratch_dir(&self) -> &str {
        self.scratch_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(self.save_dir.as_str())
    }

    pub fn has_distinct_scratch_dir(&self) -> bool {
        let Some(scratch) = self
            .scratch_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return false;
        };
        let save = self.save_dir.trim();
        if save.is_empty() {
            return true;
        }
        let norm = |p: &str| {
            let mut s = p.trim().replace('/', "\\");
            if let Some(stripped) = s.strip_prefix("\\\\?\\") {
                s = stripped.to_string();
            }
            while s.len() > 3 && s.ends_with('\\') {
                s.pop();
            }
            s.to_ascii_lowercase()
        };
        norm(scratch) != norm(save)
    }

    pub fn all_temp_roots(&self) -> Vec<PathBuf> {
        let norm = |p: &str| {
            let mut s = p.trim().replace('/', "\\");
            if let Some(stripped) = s.strip_prefix("\\\\?\\") {
                s = stripped.to_string();
            }
            while s.len() > 3 && s.ends_with('\\') {
                s.pop();
            }
            s.to_ascii_lowercase()
        };
        let mut seen: Vec<String> = Vec::new();
        let mut out: Vec<PathBuf> = Vec::new();
        for candidate in [
            self.scratch_dir.as_deref().unwrap_or(""),
            self.save_dir.as_str(),
        ] {
            let trimmed = candidate.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = norm(trimmed);
            if !seen.iter().any(|existing| existing == &key) {
                seen.push(key);
                out.push(PathBuf::from(trimmed));
            }
        }
        out
    }

    pub fn default_with_save_dir(save_dir: String) -> Self {
        let mut platforms = HashMap::new();
        for &p in Platform::ALL {
            platforms.insert(p, PlatformConfig::default_for(p));
        }

        Self {
            save_dir,
            scratch_dir: None,
            scratch_min_free_gb: default_scratch_min_free_gb(),
            proxy_max_cache_gb: default_proxy_max_cache_gb(),
            max_concurrent_finalizes: default_max_concurrent_finalizes(),
            internet_speed_mbps: 0,
            min_duration_skip_split_and_recovery: default_true(),
            default_resolution: ResolutionCap::P1080,
            poll_interval_secs: 45,
            grace_period_secs: 240,
            min_recording_duration_secs: default_min_recording_duration_secs(),
            max_concurrent_recordings: 5,
            min_free_disk_gb: 5,
            max_folder_size_gb: 0,
            folder_layout_preset: FolderLayoutPreset::PlatformChannel,
            filename_template: default_filename_template(),
            auto_split_max_minutes: 0,
            auto_split_max_mb: 0,
            auto_prune_enabled: false,
            auto_prune_target_percent: default_auto_prune_target_percent(),
            auto_prune_max_age_days: 0,
            notifications: NotificationSettings::default(),
            cloud_sync: CloudSyncSettings::default(),
            boss_key_enabled: true,
            boss_key_shortcut: default_boss_key_shortcut(),
            app_pin_enabled: false,
            app_pin_hash: None,
            app_pin_salt: None,
            pin_idle_lock_minutes: 0,
            pin_lock_on_boss_key: true,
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
            auto_update_tools: true,
            auto_self_heal_enabled: true,
            last_tools_update_check_at: None,
            ffmpeg_path_override: None,
            ytdlp_path_override: None,
            streamlink_path_override: None,
            global_proxy_url: None,
            adult_proxy_url: None,
            force_ipv4: true,
            use_system_proxy: true,
            adult_impersonate_migrated: true,
            platform_impersonate_v2_migrated: true,
            auto_cookie_on_demand: true,
            global_cookies_path: None,
            global_cookies_from_browser: None,
            platform_auth_sessions: HashMap::new(),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolAutoUpdatePhase {
    #[default]
    Idle,
    Checking,
    UpdatingYtdlp,
    UpdatingFfmpeg,
    DeferredBusy,
    Error,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolAutoUpdateStatus {
    pub phase: ToolAutoUpdatePhase,
    pub message: Option<String>,
    pub last_checked_at: Option<String>,
    pub last_updated_at: Option<String>,
    pub ytdlp_latest_version: Option<String>,
    pub ffmpeg_latest_version: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub ffmpeg_available: bool,
    pub ffmpeg_path: Option<String>,
    pub ffmpeg_version: Option<String>,
    #[serde(default)]
    pub ffmpeg_short_version: Option<String>,
    #[serde(default)]
    pub ffmpeg_managed: bool,
    #[serde(default)]
    pub ffprobe_available: bool,
    pub ytdlp_available: bool,
    pub ytdlp_path: Option<String>,
    pub ytdlp_version: Option<String>,
    #[serde(default)]
    pub ytdlp_managed: bool,
    pub streamlink_available: bool,
    pub streamlink_path: Option<String>,
    pub streamlink_version: Option<String>,
    pub disk_free_bytes: u64,
    pub disk_total_bytes: u64,
    #[serde(default)]
    pub scratch_disk_free_bytes: u64,
    #[serde(default)]
    pub scratch_disk_total_bytes: u64,
    #[serde(default)]
    pub scratch_dir_active: bool,
    #[serde(default)]
    pub save_dir_used_bytes: u64,
    #[serde(default)]
    pub tool_auto_update: ToolAutoUpdateStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemPerfMetrics {
    pub cpu_percent: f32,
    pub gpu_percent: Option<f32>,
    pub disk_percent: Option<f32>,
    #[serde(default)]
    pub save_disk_percent: Option<f32>,
    #[serde(default)]
    pub scratch_disk_percent: Option<f32>,
    #[serde(default)]
    pub save_drive_label: Option<String>,
    #[serde(default)]
    pub scratch_drive_label: Option<String>,
    pub net_percent: f32,
    #[serde(default)]
    pub net_cap_mbps: Option<u32>,
    pub net_rx_bps: u64,
    pub net_tx_bps: u64,
    pub net_link_bps: u64,
    pub ram_percent: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuickMergeStatus {
    #[default]
    Idle,
    Queued,
    Paused,
    Running,
    Verifying,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickMergeJob {
    pub job_id: String,
    pub status: QuickMergeStatus,
    pub percent: f32,
    pub status_text: String,
    pub output_file_name: String,
    pub item_count: usize,
    pub total_duration_secs: u64,
    pub total_size_bytes: u64,
    #[serde(default)]
    pub faststart_mode: QuickMergeFaststartMode,
    #[serde(default)]
    pub result: Option<MergeRecordingsResult>,
    #[serde(default)]
    pub error: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickMergeQueueSnapshot {
    #[serde(default)]
    pub active_job: Option<QuickMergeJob>,
    #[serde(default)]
    pub jobs: Vec<QuickMergeJob>,
    #[serde(default)]
    pub queued_count: usize,
    #[serde(default)]
    pub paused_count: usize,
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
    #[serde(default)]
    pub active_cloud_uploads: bool,
    #[serde(default)]
    pub active_vod_downloads: bool,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HealthCheckStatus {
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthCheckItem {
    pub id: String,
    pub title: String,
    pub status: HealthCheckStatus,
    pub summary: String,
    pub detail: Option<String>,
    pub fix_action_id: Option<String>,
    pub fix_label: Option<String>,
    pub settings_category: Option<String>,
    pub affected_platform: Option<String>,
    pub affected_channel_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemHealthReport {
    pub checked_at: String,
    pub overall_status: HealthCheckStatus,
    pub items: Vec<HealthCheckItem>,
    pub orphaned_session_count: usize,
    pub issue_channel_count: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_app_settings_deserialize_with_auto_cookie_defaults() {
        let legacy_json = r#"{
            "saveDir": "C:\\Videos\\StreamVault",
            "defaultResolution": "1080p",
            "pollIntervalSecs": 45,
            "gracePeriodSecs": 240,
            "maxConcurrentRecordings": 5,
            "minFreeDiskGb": 5,
            "minimizeToTray": true,
            "discreetMode": true,
            "autoStart": false,
            "globalMonitoringPaused": false,
            "ffmpegPathOverride": null,
            "ytdlpPathOverride": null,
            "platformAuthSessions": {
                "instagram": { "status": "active", "cookieCount": 4, "updatedAt": "2026-12-27T00:00:00Z" }
            },
            "platforms": {
                "douyu": { "cookiesPath": null, "cookiesFromBrowser": null, "proxyUrl": null, "impersonateBrowser": false },
                "rumble": { "cookiesPath": null, "cookiesFromBrowser": null, "proxyUrl": null, "impersonateBrowser": false },
                "nicoNico": { "cookiesPath": null, "cookiesFromBrowser": null, "proxyUrl": null, "impersonateBrowser": false },
                "kick": { "cookiesPath": null, "cookiesFromBrowser": null, "proxyUrl": null, "impersonateBrowser": false }
            }
        }"#;

        let parsed: AppSettings = serde_json::from_str(legacy_json).expect("legacy json should parse");
        assert!(parsed.auto_cookie_on_demand);
        assert!(parsed.global_cookies_path.is_none());
        assert!(parsed.global_cookies_from_browser.is_none());
        assert!(parsed.platform_auth_sessions.is_empty());
        assert!(parsed.platforms.contains_key(&Platform::Kick));
        assert_eq!(parsed.platforms.len(), 1);
        assert_eq!(parsed.scratch_min_free_gb, 15);
        assert_eq!(parsed.proxy_max_cache_gb, 12);
        assert_eq!(parsed.max_concurrent_finalizes, 1);
        assert_eq!(parsed.internet_speed_mbps, 0);
        assert!(parsed.min_duration_skip_split_and_recovery);
        assert_eq!(parsed.cloud_sync.local_drive_delete_delay_mins, 15);
    }

    #[test]
    fn temp_roots_helpers_deduplicate_and_prioritize_scratch() {
        let mut s = AppSettings::default_with_save_dir(r"D:\Recordings".to_string());
        assert_eq!(s.effective_scratch_dir(), r"D:\Recordings");
        assert!(!s.has_distinct_scratch_dir());
        assert_eq!(s.all_temp_roots(), vec![PathBuf::from(r"D:\Recordings")]);

        // Same path with different slashes/case/trailing slash -> deduplicated
        s.scratch_dir = Some(r"d:/recordings/\".to_string());
        assert!(!s.has_distinct_scratch_dir());
        assert_eq!(s.all_temp_roots().len(), 1);

        // Distinct SSD scratch dir -> scratch first, save_dir second
        s.scratch_dir = Some(r"E:\StreamVault_Scratch".to_string());
        assert!(s.has_distinct_scratch_dir());
        assert_eq!(s.effective_scratch_dir(), r"E:\StreamVault_Scratch");
        assert_eq!(
            s.all_temp_roots(),
            vec![
                PathBuf::from(r"E:\StreamVault_Scratch"),
                PathBuf::from(r"D:\Recordings"),
            ]
        );
    }
}
