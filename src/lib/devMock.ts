/// <reference types="vite/client" />
import type {
  AppSettings,
  AppStateSnapshot,
  Channel,
  EditorMediaInfo,
  Platform,
  PlatformSpec,
  RecordingEntry,
} from "../types";

const nowIso = () => new Date().toISOString();

const MOCK_PLATFORMS: PlatformSpec[] = [
  { id: "youtube", label: "YouTube", shortTag: "YT", category: "Phổ biến & Gaming", defaultImpersonate: false, minPollSecs: 45, supportsStreamlink: true, urlExample: "https://www.youtube.com/@channel/live" },
  { id: "twitch", label: "Twitch", shortTag: "TW", category: "Phổ biến & Gaming", defaultImpersonate: false, minPollSecs: 30, supportsStreamlink: true, urlExample: "https://twitch.tv/username" },
  { id: "kick", label: "Kick", shortTag: "KK", category: "Phổ biến & Gaming", defaultImpersonate: true, minPollSecs: 30, supportsStreamlink: true, urlExample: "https://kick.com/username" },
  { id: "tiktok", label: "TikTok Live", shortTag: "TT", category: "Mạng xã hội", defaultImpersonate: true, minPollSecs: 45, supportsStreamlink: false, urlExample: "https://www.tiktok.com/@username/live" },
  { id: "facebook", label: "Facebook Live", shortTag: "FB", category: "Mạng xã hội", defaultImpersonate: true, minPollSecs: 60, supportsStreamlink: false, urlExample: "https://www.facebook.com/page/live" },
  { id: "chaturbate", label: "Chaturbate", shortTag: "CB", category: "Cam / 18+", defaultImpersonate: true, minPollSecs: 30, supportsStreamlink: true, urlExample: "https://chaturbate.com/streamer/" },
  { id: "directStream", label: "Luồng trực tiếp", shortTag: "RAW", category: "Trực tiếp & Khác", defaultImpersonate: false, minPollSecs: 20, supportsStreamlink: false, urlExample: "https://example.com/live/index.m3u8" },
];

const emptyPlatMap = {} as Record<Platform, AppSettings["platforms"][Platform]>;

const MOCK_STATE: AppStateSnapshot = {
  previewPort: 0,
  engineStatus: {
    ffmpegAvailable: true,
    ffmpegPath: "C:\\ffmpeg\\bin\\ffmpeg.exe",
    ffmpegVersion: "7.1",
    ytdlpAvailable: true,
    ytdlpPath: "C:\\Users\\Admin\\AppData\\Roaming\\com.streamvault.desktop\\tools\\yt-dlp.exe",
    ytdlpVersion: "2026.11.18",
    streamlinkAvailable: true,
    streamlinkPath: "C:\\Program Files\\Streamlink\\bin\\streamlink.exe",
    streamlinkVersion: "7.0.0",
    diskFreeBytes: 248 * 1024 * 1024 * 1024,
    diskTotalBytes: 512 * 1024 * 1024 * 1024,
    saveDirUsedBytes: 42.6 * 1024 * 1024 * 1024,
  },
  settings: {
    saveDir: "D:\\Videos\\StreamVault",
    defaultResolution: "1080p",
    pollIntervalSecs: 45,
    gracePeriodSecs: 240,
    maxConcurrentRecordings: 5,
    minFreeDiskGb: 10,
    maxFolderSizeGb: 100,
    minimizeToTray: true,
    discreetMode: true,
    autoStart: true,
    globalMonitoringPaused: false,
    defaultRecordMode: "askApproval",
    alertMaskDetails: false,
    alertSoundEnabled: true,
    ffmpegPathOverride: null,
    ytdlpPathOverride: null,
    streamlinkPathOverride: null,
    platforms: emptyPlatMap,
  },
  channels: [
    {
      id: "ch-1",
      url: "https://www.youtube.com/@MixiGaming360/live",
      platform: "youtube",
      streamerSlug: "MixiGaming360",
      displayName: "MixiGaming Official",
      enabled: true,
      resolutionOverride: "1080p",
      engineOverride: "ytDlp",
      recordModeOverride: "auto",
      status: "recording",
      statusDetail: "Đang ghi hình 1080p60 H.264",
      activeSessionId: "sess-001",
      currentPart: 2,
      recordingStartedAt: nowIso(),
      liveDetectedAt: nowIso(),
      recordedBytes: 1_840_000_000,
      recordedDurationSecs: 4523,
      resolvedResolution: "1080p60",
      graceUntil: null,
      lastCheckedAt: nowIso(),
      createdAt: nowIso(),
    },
    {
      id: "ch-2",
      url: "https://www.tiktok.com/@studio_live/live",
      platform: "tiktok",
      streamerSlug: "studio_live",
      displayName: "Studio Acoustic Live",
      enabled: true,
      resolutionOverride: null,
      engineOverride: null,
      recordModeOverride: "askApproval",
      status: "pendingApproval",
      statusDetail: "Phát hiện livestream mới — đang chờ duyệt",
      activeSessionId: null,
      currentPart: 0,
      recordingStartedAt: null,
      liveDetectedAt: nowIso(),
      recordedBytes: 0,
      recordedDurationSecs: 0,
      resolvedResolution: "1080p",
      graceUntil: null,
      lastCheckedAt: nowIso(),
      createdAt: nowIso(),
    },
    {
      id: "ch-3",
      url: "https://twitch.tv/shroud",
      platform: "twitch",
      streamerSlug: "shroud",
      displayName: "shroud",
      enabled: true,
      resolutionOverride: "1080p",
      engineOverride: "streamlink",
      recordModeOverride: null,
      status: "monitoring",
      statusDetail: null,
      activeSessionId: null,
      currentPart: 4,
      recordingStartedAt: null,
      liveDetectedAt: null,
      recordedBytes: 0,
      recordedDurationSecs: 0,
      resolvedResolution: null,
      graceUntil: null,
      lastCheckedAt: nowIso(),
      createdAt: nowIso(),
    },
    {
      id: "ch-4",
      url: "https://kick.com/xqc",
      platform: "kick",
      streamerSlug: "xqc",
      displayName: "xQc Live",
      enabled: true,
      resolutionOverride: "720p",
      engineOverride: null,
      recordModeOverride: null,
      status: "loginRequired",
      statusDetail: "Cần cập nhật Cookie trình duyệt trong Cài đặt",
      activeSessionId: null,
      currentPart: 1,
      recordingStartedAt: null,
      liveDetectedAt: null,
      recordedBytes: 0,
      recordedDurationSecs: 0,
      resolvedResolution: null,
      graceUntil: null,
      lastCheckedAt: nowIso(),
      createdAt: nowIso(),
    },
  ],
};

const MOCK_RECORDINGS: RecordingEntry[] = [
  {
    id: "rec-1",
    channelId: "ch-1",
    channelName: "MixiGaming Official",
    platform: "youtube",
    streamerSlug: "MixiGaming360",
    filePath: "D:\\Videos\\StreamVault\\youtube\\MixiGaming Official\\2026-12-10_18-00-12_p1.mp4",
    fileName: "2026-12-10_18-00-12_p1.mp4",
    partNumber: 1,
    durationSecs: 5412,
    fileSizeBytes: 2_350_000_000,
    resolution: "1080p60",
    startedAt: nowIso(),
    endedAt: nowIso(),
    isEdited: false,
  },
  {
    id: "rec-2",
    channelId: "ch-3",
    channelName: "shroud",
    platform: "twitch",
    streamerSlug: "shroud",
    filePath: "D:\\Videos\\StreamVault\\Edited\\shroud_highlights_edited.mp4",
    fileName: "shroud_highlights_edited.mp4",
    partNumber: 1,
    durationSecs: 842,
    fileSizeBytes: 385_000_000,
    resolution: "1080p",
    startedAt: nowIso(),
    endedAt: nowIso(),
    isEdited: true,
  },
];

export function isBrowserDevPreview(): boolean {
  return (
    import.meta.env.DEV &&
    typeof window !== "undefined" &&
    !("__TAURI_INTERNALS__" in window)
  );
}

export function getMockState(): AppStateSnapshot {
  return structuredClone(MOCK_STATE);
}

export function getMockPlatforms(): PlatformSpec[] {
  return structuredClone(MOCK_PLATFORMS);
}

export function getMockRecordings(): RecordingEntry[] {
  return structuredClone(MOCK_RECORDINGS);
}

export function getMockEditorMedia(filePath: string): EditorMediaInfo {
  const parts = filePath.split(/[\\/]/);
  const fileName = parts[parts.length - 1] || "demo_recording.mp4";
  return {
    token: `mock_${Date.now()}`,
    filePath,
    fileName,
    durationSecs: 1016,
    width: 1920,
    height: 1080,
    hasAudio: true,
    vcodec: "h264",
    fileSizeBytes: 1_450_000_000,
  };
}

export function createMockChannel(url: string, displayName?: string | null): Channel {
  return {
    id: `ch-${Date.now()}`,
    url,
    platform: "youtube",
    streamerSlug: "new_channel",
    displayName: displayName || url,
    enabled: true,
    resolutionOverride: null,
    engineOverride: null,
    recordModeOverride: null,
    status: "monitoring",
    statusDetail: null,
    activeSessionId: null,
    currentPart: 0,
    recordingStartedAt: null,
    liveDetectedAt: null,
    recordedBytes: 0,
    recordedDurationSecs: 0,
    resolvedResolution: null,
    graceUntil: null,
    lastCheckedAt: nowIso(),
    createdAt: nowIso(),
  };
}
