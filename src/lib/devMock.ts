/// <reference types="vite/client" />
import type {
  ActivityLogEntry,
  ActivityLogPage,
  ActivityLogQuery,
  ActivityLogSummary,
  AppSettings,
  AppStateSnapshot,
  AvailableVideoEncoder,
  BulkDeleteChannelsResult,
  BulkDeleteRecordingsResult,
  CategoryCounts,
  Channel,
  ChannelGroup,
  ChannelImportPreview,
  ChannelImportResult,
  CleanJunkRequest,
  CleanJunkResult,
  EditorExportQueueJob,
  EditorExportRequest,
  EditorMediaInfo,
  ExportActivityLogsRequest,
  ExportActivityLogsResult,
  ImportPreviewItem,
  IssueCluster,
  JunkScanReport,
  LogCategory,
  NetworkDiagnosticReport,
  OpenLoginWindowResult,
  Platform,
  PlatformAuthSession,
  PlatformSpec,
  QuickNote,
  RecordingEntry,
  SaveQuickNoteRequest,
  SharedChannelGroup,
  UninstallLaunchResult,
  UninstallPreviewReport,
  VideoAnalysisResult,
} from "../types";

const nowIso = () => new Date().toISOString();

const MOCK_PLATFORMS: PlatformSpec[] = [
  { id: "youtube", label: "YouTube", shortTag: "YT", category: "Phổ biến & Gaming", defaultImpersonate: false, minPollSecs: 45, supportsStreamlink: true, urlExample: "https://www.youtube.com/@channel/live", supportsInAppLogin: true, webviewLoginCaveat: "Google có thể chặn đăng nhập trực tiếp trong cửa sổ WebView nhúng (báo \"trình duyệt không an toàn\"). Nếu gặp chặn, hãy xuất file cookies.txt (hoặc dùng Firefox) và chọn ở mục Cookie chung dự phòng trong Cài đặt → Tài khoản & Cookie." },
  { id: "twitch", label: "Twitch", shortTag: "TW", category: "Phổ biến & Gaming", defaultImpersonate: false, minPollSecs: 30, supportsStreamlink: true, urlExample: "https://twitch.tv/username", supportsInAppLogin: true },
  { id: "kick", label: "Kick", shortTag: "KK", category: "Phổ biến & Gaming", defaultImpersonate: true, minPollSecs: 30, supportsStreamlink: true, urlExample: "https://kick.com/username", supportsInAppLogin: true },
  { id: "tiktok", label: "TikTok Live", shortTag: "TT", category: "Mạng xã hội", defaultImpersonate: true, minPollSecs: 45, supportsStreamlink: false, urlExample: "https://www.tiktok.com/@username/live", supportsInAppLogin: true },
  { id: "facebook", label: "Facebook Live", shortTag: "FB", category: "Mạng xã hội", defaultImpersonate: true, minPollSecs: 60, supportsStreamlink: false, urlExample: "https://www.facebook.com/page/live", supportsInAppLogin: true },
  { id: "bigo", label: "Bigo Live", shortTag: "BG", category: "Mạng xã hội", defaultImpersonate: true, minPollSecs: 45, supportsStreamlink: false, urlExample: "https://www.bigo.tv/username", supportsInAppLogin: true },
  { id: "bilibili", label: "Bilibili Live", shortTag: "BL", category: "Mạng xã hội", defaultImpersonate: false, minPollSecs: 45, supportsStreamlink: true, urlExample: "https://live.bilibili.com/12345", supportsInAppLogin: true },
  { id: "twitCasting", label: "TwitCasting", shortTag: "TC", category: "Mạng xã hội", defaultImpersonate: false, minPollSecs: 45, supportsStreamlink: true, urlExample: "https://twitcasting.tv/username", supportsInAppLogin: true },
  { id: "directStream", label: "Luồng trực tiếp", shortTag: "RAW", category: "Trực tiếp & Khác", defaultImpersonate: false, minPollSecs: 20, supportsStreamlink: false, urlExample: "https://example.com/live/index.m3u8", supportsInAppLogin: false },
  { id: "generic", label: "Khác", shortTag: "WEB", category: "Trực tiếp & Khác", defaultImpersonate: false, minPollSecs: 60, supportsStreamlink: false, urlExample: "https://example.com/live", supportsInAppLogin: false },
  { id: "chaturbate", label: "Chaturbate", shortTag: "CB", category: "Mở rộng (18+)", defaultImpersonate: true, minPollSecs: 30, supportsStreamlink: true, urlExample: "https://chaturbate.com/streamer/", supportsInAppLogin: true },
  { id: "stripchat", label: "Stripchat", shortTag: "SC", category: "Mở rộng (18+)", defaultImpersonate: true, minPollSecs: 30, supportsStreamlink: false, urlExample: "https://stripchat.com/streamer", supportsInAppLogin: true },
  { id: "bongaCams", label: "BongaCams", shortTag: "BC", category: "Mở rộng (18+)", defaultImpersonate: true, minPollSecs: 30, supportsStreamlink: true, urlExample: "https://bongacams.com/streamer", supportsInAppLogin: true },
  { id: "cam4", label: "CAM4", shortTag: "C4", category: "Mở rộng (18+)", defaultImpersonate: true, minPollSecs: 30, supportsStreamlink: true, urlExample: "https://www.cam4.com/streamer", supportsInAppLogin: true },
  { id: "camSoda", label: "CamSoda", shortTag: "CS", category: "Mở rộng (18+)", defaultImpersonate: true, minPollSecs: 30, supportsStreamlink: true, urlExample: "https://www.camsoda.com/streamer", supportsInAppLogin: true },
  { id: "myFreeCams", label: "MyFreeCams", shortTag: "MFC", category: "Mở rộng (18+)", defaultImpersonate: false, minPollSecs: 25, supportsStreamlink: false, urlExample: "https://app.myfreecams.com/room/ten_phong", supportsInAppLogin: true },
  { id: "sinParty", label: "SinParty", shortTag: "SP", category: "Mở rộng (18+)", defaultImpersonate: false, minPollSecs: 25, supportsStreamlink: false, urlExample: "https://sinparty.com/live/ten_phong", supportsInAppLogin: true },
];

const emptyPlatMap = {} as Record<Platform, AppSettings["platforms"][Platform]>;

const MOCK_STATE: AppStateSnapshot = {
  previewPort: 0,
  engineStatus: {
    ffmpegAvailable: true,
    ffmpegPath: "C:\\ffmpeg\\bin\\ffmpeg.exe",
    ffmpegVersion: "ffmpeg version 7.1-essentials_build-www.gyan.dev",
    ffmpegShortVersion: "7.1",
    ffmpegManaged: false,
    ffprobeAvailable: true,
    ytdlpAvailable: true,
    ytdlpPath: "C:\\Users\\Admin\\AppData\\Roaming\\com.streamvault.desktop\\tools\\yt-dlp.exe",
    ytdlpVersion: "2026.11.18",
    ytdlpManaged: true,
    streamlinkAvailable: true,
    streamlinkPath: "C:\\Program Files\\Streamlink\\bin\\streamlink.exe",
    streamlinkVersion: "7.0.0",
    diskFreeBytes: 248 * 1024 * 1024 * 1024,
    diskTotalBytes: 512 * 1024 * 1024 * 1024,
    scratchDiskFreeBytes: 0,
    scratchDiskTotalBytes: 0,
    scratchDirActive: false,
    saveDirUsedBytes: 42.6 * 1024 * 1024 * 1024,
    toolAutoUpdate: {
      phase: "idle",
      message: null,
      lastCheckedAt: nowIso(),
      lastUpdatedAt: null,
      ytdlpLatestVersion: "2026.11.18",
      ffmpegLatestVersion: "7.1",
    },
  },
  settings: {
    saveDir: "D:\\Videos\\StreamVault",
    scratchDir: null,
    scratchMinFreeGb: 15,
    proxyMaxCacheGb: 12,
    maxConcurrentFinalizes: 1,
    internetSpeedMbps: 0,
    minDurationSkipSplitAndRecovery: true,
    defaultResolution: "1080p",
    pollIntervalSecs: 45,
    gracePeriodSecs: 240,
    minRecordingDurationSecs: 300,
    maxConcurrentRecordings: 5,
    minFreeDiskGb: 10,
    maxFolderSizeGb: 100,
    folderLayoutPreset: "platformChannel",
    filenameTemplate: "{date}_{time}_{channel}_p{part}",
    autoSplitMaxMinutes: 0,
    autoSplitMaxMb: 0,
    autoPruneEnabled: false,
    autoPruneTargetPercent: 85,
    autoPruneMaxAgeDays: 0,
    notifications: {
      enabled: false,
      telegram: {
        enabled: false,
        botToken: "",
        chatId: "",
        interactiveBotEnabled: false,
      },
      discord: {
        enabled: false,
        webhookUrl: "",
      },
      customWebhook: {
        enabled: false,
        url: "",
        secretHeaderName: null,
        secretHeaderValue: null,
      },
      events: {
        liveDetected: true,
        recordingStarted: true,
        recordingFinished: true,
        autoSplitPart: false,
        autoPruned: true,
        authExpired: true,
        storageOrDiskFull: true,
        errors: true,
      },
      privacy: {
        maskDetails: null,
        attachSnapshotNormal: true,
        attachSnapshotAdult: false,
      },
    },
    minimizeToTray: true,
    discreetMode: true,
    ghostMode: false,
    autoStart: true,
    globalMonitoringPaused: false,
    defaultRecordMode: "askApproval",
    alertMaskDetails: false,
    alertSoundEnabled: true,
    liveScreenshotEnabled: true,
    liveScreenshotIntervalSecs: 15,
    autoCleanupJunk: true,
    autoCheckUpdates: true,
    skippedUpdateVersion: null,
    autoUpdateTools: true,
    autoSelfHealEnabled: true,
    lastToolsUpdateCheckAt: nowIso(),
    cloudSync: {
      mode: "disabled",
      trigger: "editedOnly",
      remoteName: "gdrive",
      remoteBaseFolder: "StreamVault",
      localDriveDir: null,
      folderLayout: "platformChannel",
      maxConcurrentUploads: 1,
      bandwidthLimitMbps: 0,
      deleteLocalAfterUpload: false,
      postProcessCommand: null,
    },
    bossKeyEnabled: true,
    bossKeyShortcut: "Ctrl+Shift+H",
    appPinEnabled: false,
    pinIdleLockMinutes: 0,
    pinLockOnBossKey: true,
    ffmpegPathOverride: null,
    ytdlpPathOverride: null,
    streamlinkPathOverride: null,
    globalProxyUrl: null,
    adultProxyUrl: null,
    forceIpv4: true,
    useSystemProxy: true,
    autoCookieOnDemand: true,
    globalCookiesPath: null,
    globalCookiesFromBrowser: null,
    platformAuthSessions: {},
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
      avatarImages: [
        "data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100'%3E%3Cdefs%3E%3ClinearGradient id='g1' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0' stop-color='%2314b8a6'/%3E%3Cstop offset='1' stop-color='%230f172a'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='100' height='100' fill='url(%23g1)'/%3E%3Ccircle cx='50' cy='38' r='16' fill='%23f4f4f5' opacity='0.85'/%3E%3Cpath d='M22 86c4-18 52-18 56 0' fill='%23f4f4f5' opacity='0.85'/%3E%3C/svg%3E",
        "data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100'%3E%3Cdefs%3E%3ClinearGradient id='g2' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0' stop-color='%23f43f5e'/%3E%3Cstop offset='1' stop-color='%231e1b4b'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='100' height='100' fill='url(%23g2)'/%3E%3Ccircle cx='50' cy='38' r='16' fill='%23f4f4f5' opacity='0.85'/%3E%3Cpath d='M22 86c4-18 52-18 56 0' fill='%23f4f4f5' opacity='0.85'/%3E%3C/svg%3E",
      ],
      screenshotEnabledOverride: null,
      screenshotIntervalOverride: null,
      lastScreenshotAt: "data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 320 180'%3E%3Cdefs%3E%3ClinearGradient id='bg' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0' stop-color='%230f172a'/%3E%3Cstop offset='1' stop-color='%23134e4a'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='320' height='180' fill='url(%23bg)'/%3E%3Ccircle cx='160' cy='80' r='28' fill='%2314b8a6' opacity='0.35'/%3E%3Ctext x='160' y='96' text-anchor='middle' fill='%23e4e4e7' font-family='monospace' font-size='14'%3ELIVE SNAPSHOT%3C/text%3E%3C/svg%3E",
      isStarred: true,
      lastLiveAt: nowIso(),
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
      avatarImages: [],
      screenshotEnabledOverride: null,
      screenshotIntervalOverride: null,
      lastScreenshotAt: null,
      isStarred: false,
      lastLiveAt: nowIso(),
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
      avatarImages: [],
      screenshotEnabledOverride: null,
      screenshotIntervalOverride: null,
      lastScreenshotAt: null,
      isStarred: false,
      lastLiveAt: new Date(Date.now() - 3 * 86_400_000).toISOString(),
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
      avatarImages: [],
      screenshotEnabledOverride: null,
      screenshotIntervalOverride: null,
      lastScreenshotAt: null,
      isStarred: false,
      lastLiveAt: new Date(Date.now() - 35 * 86_400_000).toISOString(),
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
    isExternal: false,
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
    isExternal: false,
  },
  {
    id: "rec-3",
    channelId: "external",
    channelName: "highlight_ngoai_app",
    platform: "generic",
    streamerSlug: "external",
    filePath: "D:\\Videos\\StreamVault\\highlight_ngoai_app.mp4",
    fileName: "highlight_ngoai_app.mp4",
    partNumber: 1,
    durationSecs: 315,
    fileSizeBytes: 120_000_000,
    resolution: "1080p",
    startedAt: nowIso(),
    endedAt: nowIso(),
    isEdited: false,
    isExternal: true,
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
    fps: 30,
    hasAudio: true,
    vcodec: "h264",
    acodec: "aac",
    audioSampleRate: 48000,
    audioChannels: 2,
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
    avatarImages: [],
    screenshotEnabledOverride: null,
    screenshotIntervalOverride: null,
    lastScreenshotAt: null,
    isStarred: false,
    lastLiveAt: null,
  };
}

export function getMockJunkReport(): JunkScanReport {
  return {
    scannedAt: nowIso(),
    categories: [
      {
        id: "proxies",
        label: "Proxy xem trước Video Studio",
        description: "Bản video 720p tạm để tua mượt (.tmp_editor/proxies). Xóa xong có thể tạo lại bất cứ lúc nào.",
        fileCount: 2,
        totalBytes: 185 * 1024 * 1024,
      },
      {
        id: "editorJobs",
        label: "File tạm xuất video lỗi",
        description: "Thư mục tạm còn sót từ các lần xuất/ghép video bị ngắt ngang trong .tmp_editor.",
        fileCount: 0,
        totalBytes: 0,
      },
      {
        id: "brokenSessions",
        label: "Phiên quay tạm rỗng / hỏng",
        description: "Thư mục rỗng trong .tmp_sessions không chứa dữ liệu video (luôn giữ nguyên phiên có thể khôi phục).",
        fileCount: 0,
        totalBytes: 0,
      },
      {
        id: "orphanedAssets",
        label: "Thumbnail & ảnh kênh mồ côi",
        description: "Ảnh thu nhỏ video hoặc ảnh kênh cũ còn sót trong AppData khi video/kênh đã bị xóa.",
        fileCount: 3,
        totalBytes: 420 * 1024,
      },
      {
        id: "analysisCache",
        label: "Cache phân tích SmartCut & Storyboard",
        description: "Dữ liệu quét chuyển động, waveform và ảnh lưới sprite sheet trong AppData/editor_analysis. Tự động dọn bản quá 14 ngày hoặc video gốc đã xóa.",
        fileCount: 1,
        totalBytes: 12 * 1024 * 1024,
      },
    ],
    totalBytes: 185 * 1024 * 1024 + 420 * 1024 + 12 * 1024 * 1024,
    totalFiles: 6,
    activeRecordingsSkipped: 0,
    activeExportSkipped: false,
  };
}

export function mockCleanJunk(req: CleanJunkRequest): CleanJunkResult {
  const base = getMockJunkReport();
  const remainingCats = base.categories.map((c) => {
    const selected = req[c.id];
    return selected ? { ...c, fileCount: 0, totalBytes: 0 } : c;
  });
  const freedBytes = base.categories.reduce(
    (sum, c) => (req[c.id] ? sum + c.totalBytes : sum),
    0
  );
  const removedFiles = base.categories.reduce(
    (sum, c) => (req[c.id] ? sum + c.fileCount : sum),
    0
  );
  return {
    cleanedAt: nowIso(),
    removedFiles,
    removedDirs: 0,
    freedBytes,
    removedProxyPaths: [],
    remaining: {
      ...base,
      categories: remainingCats,
      totalBytes: remainingCats.reduce((s, c) => s + c.totalBytes, 0),
      totalFiles: remainingCats.reduce((s, c) => s + c.fileCount, 0),
    },
  };
}

export function mockExportChannelsBundle(
  channelIds: string[],
  includeGroups = true
): string {
  const chosen =
    channelIds.length > 0
      ? MOCK_STATE.channels.filter((c) => channelIds.includes(c.id))
      : MOCK_STATE.channels;
  const idToUrl = new Map(chosen.map((c) => [c.id, c.url]));
  let groups: SharedChannelGroup[] = [];
  if (includeGroups) {
    try {
      const raw = window.localStorage.getItem(MOCK_GROUPS_STORAGE_KEY);
      const parsed: unknown = raw ? JSON.parse(raw) : [];
      if (Array.isArray(parsed)) {
        const exportAll = chosen.length === MOCK_STATE.channels.length;
        groups = (parsed as ChannelGroup[])
          .map((g) => ({
            name: g.name,
            collapsed: g.collapsed,
            channelUrls: g.channelIds
              .map((id) => idToUrl.get(id))
              .filter((u): u is string => Boolean(u)),
          }))
          .filter((g) => exportAll || g.channelUrls.length > 0);
      }
    } catch {
      groups = [];
    }
  }
  return JSON.stringify(
    {
      format: "streamvault-channels",
      version: 1,
      exportedAt: nowIso(),
      channels: chosen.map((c) => ({
        url: c.url,
        platform: c.platform,
        streamerSlug: c.streamerSlug,
        displayName: c.displayName,
        enabled: c.enabled,
        resolutionOverride: c.resolutionOverride,
        engineOverride: c.engineOverride,
        recordModeOverride: c.recordModeOverride,
        screenshotEnabledOverride: c.screenshotEnabledOverride,
        screenshotIntervalOverride: c.screenshotIntervalOverride,
      })),
      ...(groups.length > 0 ? { groups } : {}),
    },
    null,
    2
  );
}

export function mockPreviewChannelsImport(source: string): ChannelImportPreview {
  const trimmed = source.trim();
  let urls: { url: string; displayName?: string }[];
  let groups: SharedChannelGroup[] = [];
  try {
    const parsed = JSON.parse(trimmed);
    const list = Array.isArray(parsed) ? parsed : parsed?.channels ?? [];
    urls = list.map((x: { url?: string; displayName?: string }) => ({
      url: String(x.url ?? ""),
      displayName: x.displayName,
    }));
    if (!Array.isArray(parsed) && Array.isArray(parsed?.groups)) {
      groups = parsed.groups.map((g: Partial<SharedChannelGroup>) => ({
        name: String(g.name ?? "Nhóm mới"),
        collapsed: Boolean(g.collapsed),
        channelUrls: Array.isArray(g.channelUrls)
          ? g.channelUrls.map((u) => String(u))
          : [],
      }));
    }
  } catch {
    urls = trimmed
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter(Boolean)
      .map((url) => ({ url }));
  }
  const urlToGroup = new Map<string, string>();
  for (const g of groups) {
    for (const u of g.channelUrls) {
      const k = u.trim().toLowerCase();
      if (k && !urlToGroup.has(k)) urlToGroup.set(k, g.name);
    }
  }
  const items: ImportPreviewItem[] = urls.map((entry, idx) => {
    const dup = MOCK_STATE.channels.find(
      (c) => c.url.toLowerCase() === entry.url.toLowerCase()
    );
    return {
      index: idx,
      rawUrl: entry.url,
      normalizedUrl: entry.url,
      platform: "youtube",
      streamerSlug: "demo",
      displayName: entry.displayName || entry.url,
      enabled: true,
      resolutionOverride: null,
      engineOverride: null,
      recordModeOverride: null,
      screenshotEnabledOverride: null,
      screenshotIntervalOverride: null,
      avatarsCount: 0,
      avatars: [],
      groupName: urlToGroup.get(entry.url.trim().toLowerCase()) ?? null,
      isDuplicate: Boolean(dup),
      existingChannelName: dup?.displayName ?? null,
      valid: entry.url.startsWith("http"),
      error: entry.url.startsWith("http") ? null : "URL không hợp lệ",
    };
  });
  return {
    totalCount: items.length,
    newCount: items.filter((i) => i.valid && !i.isDuplicate).length,
    duplicateCount: items.filter((i) => i.valid && i.isDuplicate).length,
    invalidCount: items.filter((i) => !i.valid).length,
    items,
    groups,
  };
}

export function mockImportChannelsBundle(
  items: ImportPreviewItem[],
  overwriteDuplicates: boolean,
  groups: SharedChannelGroup[] = []
): ChannelImportResult {
  const valid = items.filter((i) => i.valid);
  const addedCount = valid.filter((i) => !i.isDuplicate).length;
  const updatedCount = overwriteDuplicates
    ? valid.filter((i) => i.isDuplicate).length
    : 0;
  const skippedCount = items.length - addedCount - updatedCount;
  return {
    addedCount,
    updatedCount,
    skippedCount,
    groupsAddedCount: groups.length,
    groupsUpdatedCount: 0,
    errors: [],
  };
}

export function getMockNetworkDiagnostics(): Promise<NetworkDiagnosticReport> {
  return Promise.resolve({
    checkedAt: nowIso(),
    effectiveProxy: null,
    systemProxy: null,
    forceIpv4: true,
    summary: "Tất cả 5/5 máy chủ nền tảng mở rộng đều thông suốt.",
    results: [
      {
        platform: "chaturbate",
        label: "Chaturbate",
        url: "https://chaturbate.com/",
        status: "ok",
        httpStatus: 200,
        latencyMs: 145,
        detail: "Kết nối thông suốt (HTTP 200)",
      },
      {
        platform: "stripchat",
        label: "Stripchat",
        url: "https://stripchat.com/",
        status: "ok",
        httpStatus: 200,
        latencyMs: 170,
        detail: "Kết nối thông suốt (HTTP 200)",
      },
    ],
  });
}

const MOCK_GROUPS_STORAGE_KEY = "sv:mock:channelGroups";

export function getMockChannelGroups(): Promise<ChannelGroup[]> {
  try {
    const raw = window.localStorage.getItem(MOCK_GROUPS_STORAGE_KEY);
    if (!raw) return Promise.resolve([]);
    const parsed: unknown = JSON.parse(raw);
    return Promise.resolve(Array.isArray(parsed) ? (parsed as ChannelGroup[]) : []);
  } catch {
    return Promise.resolve([]);
  }
}

export function saveMockChannelGroups(
  groups: ChannelGroup[]
): Promise<ChannelGroup[]> {
  try {
    window.localStorage.setItem(MOCK_GROUPS_STORAGE_KEY, JSON.stringify(groups));
  } catch {
    // Ignore storage quota restrictions in mock mode
  }
  return Promise.resolve(groups);
}

export function getMockEditorVideoEncoders(): Promise<AvailableVideoEncoder[]> {
  return Promise.resolve([
    {
      id: "cpu",
      label: "CPU (libx264)",
      codec: "libx264",
      hardware: false,
    },
  ]);
}

let mockExportQueue: EditorExportQueueJob[] = [];

export function getMockEditorExportQueue(): Promise<EditorExportQueueJob[]> {
  return Promise.resolve([...mockExportQueue]);
}

export function mockEnqueueEditorExport(
  request: EditorExportRequest
): Promise<EditorExportQueueJob> {
  const stem = request.outputFileName.trim().replace(/\.mp4$/i, "") || "edited_video";
  const job: EditorExportQueueJob = {
    id: `mock_job_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
    outputFileName: `${stem}.mp4`,
    outputDir: request.outputDir?.trim() || "D:\\Videos\\StreamVault\\Edited",
    clipCount: request.clips.length,
    segmentCount: request.clips.reduce(
      (sum, c) => sum + Math.max(1, c.segments.length),
      0
    ),
    frameAccurate: request.frameAccurate,
    quality: request.quality,
    encoder: request.encoder ?? "auto",
    deleteSourcesAfter: request.deleteSourcesAfter,
    status: "completed",
    percent: 100,
    statusText: "Xuất video hoàn tất!",
    mode: request.frameAccurate ? "reencode" : "fastCopy",
    createdAt: new Date().toISOString(),
    startedAt: new Date().toISOString(),
    finishedAt: new Date().toISOString(),
    result: {
      outputPath: `${request.outputDir?.trim() || "D:\\Videos\\StreamVault\\Edited"}\\${stem}.mp4`,
      fileName: `${stem}.mp4`,
      durationSecs: 60,
      fileSizeBytes: 12_500_000,
      resolution: "1080p",
      usedFastCopy: !request.frameAccurate,
      encoderUsed: request.frameAccurate ? "cpu" : "copy",
      recording: null,
      deletedSources: 0,
    },
    error: null,
    sourcePaths: request.clips.map((c) => c.filePath),
  };
  mockExportQueue = [...mockExportQueue, job];
  return Promise.resolve(job);
}

export function mockCancelEditorExportJob(
  jobId: string
): Promise<EditorExportQueueJob[]> {
  mockExportQueue = mockExportQueue.filter((j) => j.id !== jobId);
  return Promise.resolve([...mockExportQueue]);
}

export function mockRetryEditorExportJob(
  jobId: string
): Promise<EditorExportQueueJob[]> {
  mockExportQueue = mockExportQueue.map((j) =>
    j.id === jobId ? { ...j, status: "completed", percent: 100, error: null } : j
  );
  return Promise.resolve([...mockExportQueue]);
}

export function mockClearFinishedEditorExportJobs(): Promise<
  EditorExportQueueJob[]
> {
  mockExportQueue = mockExportQueue.filter(
    (j) => j.status === "queued" || j.status === "running"
  );
  return Promise.resolve([...mockExportQueue]);
}

let mockDebugMode = false;
let mockActivityLogs: ActivityLogEntry[] = [
  {
    id: 108,
    ts: new Date(Date.now() - 12_000).toISOString(),
    level: "error",
    category: "finalize",
    stage: "remux_ffmpeg_attempt_fail",
    summary: "Đóng gói MP4 thất bại (đã giữ file tạm để khôi phục): Invalid data found when processing input",
    channelId: "ch-3",
    channelName: "shroud",
    platform: "twitch",
    sessionId: "sess-demo-1",
    jobId: null,
    errorCode: "FINALIZE_FAIL",
    exitCode: 1,
    durationMs: 1420,
    command: "ffmpeg -y -f hls -i playlist.m3u8 -c:v copy -af aresample=async=1 out.mp4",
    details: "[hls @ 000001a] Packet corrupt (stream = 0, dts = 48120)\nInvalid data found when processing input",
  },
  {
    id: 107,
    ts: new Date(Date.now() - 48_000).toISOString(),
    level: "warn",
    category: "recording",
    stage: "recording_unexpected_exit",
    summary: "Mất luồng (HTTP 403 Forbidden) — chờ nối lại...",
    channelId: "ch-3",
    channelName: "shroud",
    platform: "twitch",
    sessionId: "sess-demo-1",
    jobId: null,
    errorCode: "RECORD_UNEXPECTED_EXIT",
    exitCode: 1,
    durationMs: null,
    command: null,
    details: "https://video-weaver.jfk04.hls.ttvnw.net/v1/playlist/playlist.m3u8: Server returned 403 Forbidden",
  },
  {
    id: 106,
    ts: new Date(Date.now() - 95_000).toISOString(),
    level: "info",
    category: "recording",
    stage: "recording_started",
    summary: "Bắt đầu ghi hình Phần 1 (HlsRelay, 1080p)",
    channelId: "ch-3",
    channelName: "shroud",
    platform: "twitch",
    sessionId: "sess-demo-1",
    jobId: null,
    errorCode: null,
    exitCode: null,
    durationMs: 410,
    command: "ffmpeg -y -i http://127.0.0.1:49152/hls-relay/tok/playlist.m3u8 -c copy seg_%05d.ts",
    details: null,
  },
  {
    id: 105,
    ts: new Date(Date.now() - 102_000).toISOString(),
    level: "info",
    category: "signal",
    stage: "live_detected",
    summary: "Phát hiện kênh đang phát trực tiếp (1080p60)",
    channelId: "ch-3",
    channelName: "shroud",
    platform: "twitch",
    sessionId: "sess-demo-1",
    jobId: null,
    errorCode: null,
    exitCode: null,
    durationMs: 880,
    command: "yt-dlp --dump-single-json --no-warnings https://twitch.tv/shroud",
    details: null,
  },
  {
    id: 104,
    ts: new Date(Date.now() - 180_000).toISOString(),
    level: "error",
    category: "editor",
    stage: "editor_ffmpeg_fail",
    summary: "Xuất video 'highlight_cut.mp4' thất bại: Cannot load nvcuda.dll",
    channelId: null,
    channelName: null,
    platform: null,
    sessionId: null,
    jobId: "job-demo-9",
    errorCode: "EDITOR_FFMPEG_FAIL",
    exitCode: 1,
    durationMs: 530,
    command: "ffmpeg -y -i input.mp4 -c:v h264_nvenc -preset p4 out.mp4",
    details: "[h264_nvenc @ 0000021] Cannot load nvcuda.dll\nError initializing output stream 0:0",
  },
  {
    id: 103,
    ts: new Date(Date.now() - 260_000).toISOString(),
    level: "info",
    category: "library",
    stage: "auto_cleanup",
    summary: "Dọn dẹp hệ thống: xóa 3 file, 1 thư mục, giải phóng 145.2 MB",
    channelId: null,
    channelName: null,
    platform: null,
    sessionId: null,
    jobId: null,
    errorCode: null,
    exitCode: null,
    durationMs: 92,
    command: null,
    details: null,
  },
  {
    id: 102,
    ts: new Date(Date.now() - 320_000).toISOString(),
    level: "warn",
    category: "signal",
    stage: "rate_limited",
    summary: "Bị giới hạn tần suất (Rate limit): HTTP 429 Too Many Requests",
    channelId: "ch-1",
    channelName: "MixiGaming",
    platform: "youtube",
    sessionId: null,
    jobId: null,
    errorCode: "SIGNAL_RATE_LIMIT",
    exitCode: 1,
    durationMs: 1240,
    command: "yt-dlp --dump-single-json -- https://www.youtube.com/@MixiGaming/live",
    details: "ERROR: [youtube] HTTP Error 429: Too Many Requests",
  },
  {
    id: 101,
    ts: new Date(Date.now() - 600_000).toISOString(),
    level: "info",
    category: "system",
    stage: "startup",
    summary: "StreamVault v0.1.16 khởi động (windows/x86_64)",
    channelId: null,
    channelName: null,
    platform: null,
    sessionId: null,
    jobId: null,
    errorCode: null,
    exitCode: null,
    durationMs: null,
    command: null,
    details: null,
  },
];

export function mockQueryActivityLogs(
  filter?: ActivityLogQuery
): Promise<ActivityLogPage> {
  const q = (filter?.search ?? "").trim().toLowerCase();
  const filtered = mockActivityLogs.filter((item) => {
    if (!mockDebugMode && item.level === "debug") return false;
    if (filter?.category && item.category !== filter.category) return false;
    if (filter?.levels && filter.levels.length > 0 && !filter.levels.includes(item.level)) {
      return false;
    }
    if (filter?.channelId && item.channelId !== filter.channelId) return false;
    if (filter?.sessionId && item.sessionId !== filter.sessionId) return false;
    if (filter?.jobId && item.jobId !== filter.jobId) return false;
    if (filter?.errorCode && item.errorCode !== filter.errorCode) return false;
    if (q) {
      const hay = [
        item.summary,
        item.details ?? "",
        item.command ?? "",
        item.channelName ?? "",
        item.errorCode ?? "",
        item.stage,
      ]
        .join("\n")
        .toLowerCase();
      if (!hay.includes(q)) return false;
    }
    if (filter?.beforeId && item.id >= filter.beforeId) return false;
    return true;
  });
  const limit = filter?.limit ?? 200;
  return Promise.resolve({
    entries: filtered.slice(0, limit),
    totalMatched: filtered.length,
    hasMore: filtered.length > limit,
    debugMode: mockDebugMode,
  });
}

export function getMockActivityLogSummary(): Promise<ActivityLogSummary> {
  const cats: LogCategory[] = [
    "signal",
    "recording",
    "finalize",
    "editor",
    "library",
    "system",
  ];
  const categoryCounts: CategoryCounts[] = cats.map((cat) => {
    const items = mockActivityLogs.filter((e) => e.category === cat);
    return {
      category: cat,
      total: items.length,
      errors: items.filter((e) => e.level === "error").length,
      warns: items.filter((e) => e.level === "warn").length,
    };
  });

  const clusterMap = new Map<string, IssueCluster>();
  for (const e of mockActivityLogs) {
    if (e.level !== "error" && e.level !== "warn") continue;
    const errorCode = e.errorCode ?? `${e.level.toUpperCase()}_${e.stage.toUpperCase()}`;
    const key = `${e.category}|${e.stage}|${errorCode}`;
    const existing = clusterMap.get(key);
    if (existing) {
      existing.count += 1;
      if (e.channelName && !existing.affectedChannels.includes(e.channelName)) {
        existing.affectedChannels.push(e.channelName);
      }
      if (e.ts > existing.latestTs) {
        existing.latestTs = e.ts;
        existing.latestEntryId = e.id;
        existing.latestLevel = e.level;
        existing.sampleSummary = e.summary;
        existing.sampleDetails = e.details;
        existing.sampleChannelId = e.channelId;
        existing.samplePlatform = e.platform;
        existing.sampleSessionId = e.sessionId;
        existing.sampleJobId = e.jobId;
      }
    } else {
      clusterMap.set(key, {
        category: e.category,
        stage: e.stage,
        errorCode,
        latestLevel: e.level,
        count: 1,
        latestTs: e.ts,
        latestEntryId: e.id,
        sampleSummary: e.summary,
        affectedChannels: e.channelName ? [e.channelName] : [],
        sampleChannelId: e.channelId,
        samplePlatform: e.platform,
        sampleDetails: e.details,
        sampleSessionId: e.sessionId,
        sampleJobId: e.jobId,
      });
    }
  }
  const issueClusters: IssueCluster[] = Array.from(clusterMap.values());

  return Promise.resolve({
    totalEntries: mockActivityLogs.length,
    errorCount24h: mockActivityLogs.filter((e) => e.level === "error").length,
    warnCount24h: mockActivityLogs.filter((e) => e.level === "warn").length,
    latestErrorId:
      mockActivityLogs.find((e) => e.level === "error")?.id ?? 0,
    debugMode: mockDebugMode,
    categoryCounts,
    issueClusters,
    activeRecordings: 1,
    finalizingSessions: 0,
    pendingApprovals: 0,
    activeExportJobs: 0,
    globalMonitoringPaused: false,
  });
}

export function getMockActivityLogTrace(
  sessionId?: string | null,
  jobId?: string | null
): Promise<ActivityLogEntry[]> {
  return Promise.resolve(
    mockActivityLogs
      .filter(
        (e) =>
          (sessionId && e.sessionId === sessionId) ||
          (jobId && e.jobId === jobId)
      )
      .slice()
      .sort((a, b) => a.id - b.id)
  );
}

export function mockSetActivityLogDebugMode(enabled: boolean): Promise<boolean> {
  mockDebugMode = enabled;
  return Promise.resolve(mockDebugMode);
}

export function mockClearActivityLogs(
  category?: LogCategory | null
): Promise<number> {
  const before = mockActivityLogs.length;
  mockActivityLogs = category
    ? mockActivityLogs.filter((e) => e.category !== category)
    : [];
  return Promise.resolve(before - mockActivityLogs.length);
}

export function mockExportActivityLogsToFile(
  request: ExportActivityLogsRequest
): Promise<ExportActivityLogsResult> {
  return Promise.resolve({
    filePath: request.filePath,
    exportedCount: mockActivityLogs.length,
    fileSizeBytes: 4096,
  });
}

const MOCK_NOTES_STORAGE_KEY = "sv:mock:notes";

const DEFAULT_MOCK_NOTES: QuickNote[] = [
  {
    id: "note-demo-1",
    title: "Ý tưởng cải tiến StreamVault",
    content:
      "- [ ] Kiểm tra log lỗi 403 trên các kênh ca đêm\n- [x] Thêm gom nhóm kênh ưu tiên\nGhi chú nhanh các ý tưởng khi theo dõi livestream.",
    tag: "idea",
    pinned: true,
    createdAt: new Date(Date.now() - 3600_000).toISOString(),
    updatedAt: new Date(Date.now() - 1800_000).toISOString(),
  },
];

function loadMockNotesStore(): QuickNote[] {
  try {
    const raw = window.localStorage.getItem(MOCK_NOTES_STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed)) return parsed as QuickNote[];
    }
  } catch {
    // Ignore storage errors
  }
  return structuredClone(DEFAULT_MOCK_NOTES);
}

function saveMockNotesStore(notes: QuickNote[]): void {
  try {
    window.localStorage.setItem(MOCK_NOTES_STORAGE_KEY, JSON.stringify(notes));
  } catch {
    // Ignore storage errors
  }
}

export function getMockNotes(): Promise<QuickNote[]> {
  const list = loadMockNotesStore().sort((a, b) => {
    if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
    return b.updatedAt.localeCompare(a.updatedAt);
  });
  return Promise.resolve(list);
}

export function mockSaveNote(request: SaveQuickNoteRequest): Promise<QuickNote> {
  const list = loadMockNotesStore();
  const now = new Date().toISOString();
  const existing = request.id ? list.find((n) => n.id === request.id) : undefined;
  const saved: QuickNote = {
    id: existing?.id ?? request.id ?? `note_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
    title: request.title.trim(),
    content: request.content,
    tag: request.tag,
    pinned: request.pinned,
    createdAt: existing?.createdAt ?? now,
    updatedAt: now,
  };
  const next = existing
    ? list.map((n) => (n.id === saved.id ? saved : n))
    : [saved, ...list];
  saveMockNotesStore(next);
  return Promise.resolve(saved);
}

export function mockDeleteNote(id: string): Promise<void> {
  const next = loadMockNotesStore().filter((n) => n.id !== id);
  saveMockNotesStore(next);
  return Promise.resolve();
}

export function mockDeleteChannelsBulk(
  ids: string[]
): Promise<BulkDeleteChannelsResult> {
  return Promise.resolve({ deletedCount: ids.length, errors: [] });
}

export function mockDeleteRecordingsBulk(
  ids: string[]
): Promise<BulkDeleteRecordingsResult> {
  return Promise.resolve({
    deletedCount: ids.length,
    freedBytes: ids.length * 150_000_000,
    errors: [],
  });
}

export function getMockCachedEditorAnalysis(
  _filePath: string
): Promise<VideoAnalysisResult | null> {
  return Promise.resolve(null);
}

export function mockAnalyzeEditorMedia(
  filePath: string
): Promise<VideoAnalysisResult> {
  const durationSecs = 600;
  const interval = 2;
  const sampleCount = durationSecs / interval;
  const motionScores = Array.from({ length: sampleCount }, (_, i) =>
    i >= 40 && i <= 65 ? 0.02 : i >= 180 && i <= 210 ? 0.03 : 0.25 + ((i * 17) % 50) / 100
  );
  const sceneChangeScores = Array.from({ length: sampleCount }, (_, i) =>
    i % 45 === 0 ? 0.72 : 0.12
  );
  const freezeFlags = Array.from({ length: sampleCount }, (_, i) => i >= 40 && i <= 60);
  const audioDb = Array.from({ length: sampleCount }, (_, i) =>
    i >= 40 && i <= 65 ? -48 : -22 + ((i * 7) % 12)
  );
  const waveformPeaks = Array.from({ length: 300 }, (_, i) =>
    i >= 40 && i <= 65 ? 8 : 35 + ((i * 13) % 55)
  );
  return Promise.resolve({
    schemaVersion: 1,
    cacheKey: "0123456789abcdef01234567",
    filePath,
    durationSecs,
    sampleIntervalSecs: interval,
    sampleCount,
    motionScores,
    sceneChangeScores,
    freezeFlags,
    audioDb,
    waveformPeaks,
    personScores: null,
    sprites: [],
    hasAudio: true,
    fromCache: false,
    analyzedAt: nowIso(),
  });
}

export function getMockUninstallPreview(): Promise<UninstallPreviewReport> {
  return Promise.resolve({
    installKind: "portable",
    currentExePath: "C:\\Apps\\StreamVault\\streamvault.exe",
    uninstallerPath: null,
    removeItems: [
      {
        id: "appdata_roaming",
        label: "Dữ liệu ứng dụng, database, log, ảnh kênh & công cụ đã tải",
        path: "C:\\Users\\Demo\\AppData\\Roaming\\com.streamvault.desktop",
        totalBytes: 42 * 1024 * 1024,
        exists: true,
        kind: "dir",
      },
      {
        id: "appdata_local",
        label: "Cache giao diện WebView2 & dữ liệu phiên trình duyệt nội bộ",
        path: "C:\\Users\\Demo\\AppData\\Local\\com.streamvault.desktop",
        totalBytes: 18 * 1024 * 1024,
        exists: true,
        kind: "dir",
      },
      {
        id: "temp_dir_0",
        label: "Thư mục phiên ghi hình tạm (.tmp_sessions)",
        path: "C:\\Users\\Demo\\Videos\\StreamVault\\.tmp_sessions",
        totalBytes: 5 * 1024 * 1024,
        exists: true,
        kind: "dir",
      },
      {
        id: "registry_autostart",
        label: "Khóa Registry tự khởi động cùng Windows (Run & StartupApproved)",
        path: "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\\StreamVault",
        totalBytes: 0,
        exists: false,
        kind: "registry",
      },
      {
        id: "app_portable",
        label: "Xóa file thực thi StreamVault portable (không xóa thư mục cha)",
        path: "C:\\Apps\\StreamVault\\streamvault.exe",
        totalBytes: 28 * 1024 * 1024,
        exists: true,
        kind: "file",
      },
    ],
    keepItems: [
      {
        id: "keep_video_0",
        label: "Thư mục lưu video & các file MP4/MKV đã ghi (bao gồm Edited/)",
        path: "C:\\Users\\Demo\\Videos\\StreamVault",
        totalBytes: 0,
        exists: true,
        kind: "dir",
      },
    ],
    totalRemoveBytes: 93 * 1024 * 1024,
    blockers: {
      activeRecordings: 0,
      finalizingSessions: 0,
      startingRecordings: 0,
      activeEditorExport: false,
      activeAnalysis: false,
    },
    canProceed: true,
    blockerMessage: null,
    channelCount: 4,
    videoDirsChecked: ["C:\\Users\\Demo\\Videos\\StreamVault"],
  });
}

export function mockExecuteFullUninstall(
  confirmation: string
): Promise<UninstallLaunchResult> {
  if (confirmation.trim().toUpperCase() !== "XOA") {
    return Promise.reject('Vui lòng nhập đúng "XOA" để xác nhận xóa StreamVault.');
  }
  return Promise.resolve({
    installKind: "portable",
    scheduled: true,
    message: "[Dev Preview] Đã mô phỏng lệnh xóa StreamVault thành công.",
  });
}

export function mockOpenPlatformLoginWindow(
  platform: Platform
): Promise<OpenLoginWindowResult> {
  const spec = MOCK_PLATFORMS.find((p) => p.id === platform);
  return Promise.resolve({
    platform,
    loginUrl: spec?.urlExample ?? "https://example.com/login",
    proxyApplied: false,
    caveat: spec?.webviewLoginCaveat ?? null,
  });
}

export function mockCompletePlatformLogin(
  platform: Platform
): Promise<PlatformAuthSession> {
  const session: PlatformAuthSession = {
    status: "active",
    cookieCount: 8,
    updatedAt: nowIso(),
    consecutiveAuthFailures: 0,
    lastError: null,
  };
  MOCK_STATE.settings.platformAuthSessions = {
    ...MOCK_STATE.settings.platformAuthSessions,
    [platform]: session,
  };
  return Promise.resolve(session);
}

export function mockLogoutPlatformAuth(platform: Platform): Promise<AppSettings> {
  const next = { ...MOCK_STATE.settings.platformAuthSessions };
  delete next[platform];
  MOCK_STATE.settings.platformAuthSessions = next;
  return Promise.resolve({ ...MOCK_STATE.settings });
}
