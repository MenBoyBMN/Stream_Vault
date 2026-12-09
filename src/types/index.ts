export type Platform =
  | "chaturbate"
  | "stripchat"
  | "bongaCams"
  | "cam4"
  | "camSoda"
  | "youtube"
  | "twitch"
  | "kick"
  | "rumble"
  | "trovo"
  | "vkPlay"
  | "tiktok"
  | "facebook"
  | "instagram"
  | "twitter"
  | "bigo"
  | "bilibili"
  | "douyin"
  | "huya"
  | "douyu"
  | "soop"
  | "twitCasting"
  | "nicoNico"
  | "directStream"
  | "generic";

export type EnginePreference = "auto" | "ytDlp" | "streamlink" | "directFfmpeg";

export type ResolutionCap = "1080p" | "720p" | "480p" | "360p";

export type ChannelStatus =
  | "idle"
  | "monitoring"
  | "checking"
  | "recording"
  | "graceWait"
  | "pausedByUser"
  | "finalizing"
  | "rateLimited"
  | "loginRequired"
  | "geoBlocked"
  | "diskFull"
  | "error";

export interface PlatformSpec {
  id: Platform;
  label: string;
  shortTag: string;
  category: string;
  defaultImpersonate: boolean;
  minPollSecs: number;
  supportsStreamlink: boolean;
  urlExample: string;
}

export interface Channel {
  id: string;
  url: string;
  platform: Platform;
  streamerSlug: string;
  displayName: string;
  enabled: boolean;
  resolutionOverride: ResolutionCap | null;
  engineOverride: EnginePreference | null;
  status: ChannelStatus;
  statusDetail: string | null;
  activeSessionId: string | null;
  currentPart: number;
  recordingStartedAt: string | null;
  recordedBytes: number;
  recordedDurationSecs: number;
  resolvedResolution: string | null;
  graceUntil: string | null;
  lastCheckedAt: string | null;
  createdAt: string;
}

export interface RecordingEntry {
  id: string;
  channelId: string;
  channelName: string;
  platform: Platform;
  streamerSlug: string;
  filePath: string;
  fileName: string;
  partNumber: number;
  durationSecs: number;
  fileSizeBytes: number;
  resolution: string | null;
  startedAt: string;
  endedAt: string;
}

export interface PlatformConfig {
  cookiesPath: string | null;
  cookiesFromBrowser: string | null;
  proxyUrl: string | null;
  impersonateBrowser: boolean;
}

export interface AppSettings {
  saveDir: string;
  defaultResolution: ResolutionCap;
  pollIntervalSecs: number;
  gracePeriodSecs: number;
  maxConcurrentRecordings: number;
  minFreeDiskGb: number;
  minimizeToTray: boolean;
  discreetMode: boolean;
  autoStart: boolean;
  globalMonitoringPaused: boolean;
  ffmpegPathOverride: string | null;
  ytdlpPathOverride: string | null;
  streamlinkPathOverride: string | null;
  platforms: Record<Platform, PlatformConfig>;
}

export interface EngineStatus {
  ffmpegAvailable: boolean;
  ffmpegPath: string | null;
  ffmpegVersion: string | null;
  ytdlpAvailable: boolean;
  ytdlpPath: string | null;
  ytdlpVersion: string | null;
  streamlinkAvailable: boolean;
  streamlinkPath: string | null;
  streamlinkVersion: string | null;
  diskFreeBytes: number;
  diskTotalBytes: number;
}

export interface BulkAddResult {
  added: Channel[];
  skipped: string[];
}

export interface AppStateSnapshot {
  channels: Channel[];
  settings: AppSettings;
  previewPort: number;
  engineStatus: EngineStatus;
}
