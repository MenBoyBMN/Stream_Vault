/// <reference types="vite/client" />
import type {
  AppSettings,
  AppStateSnapshot,
  AvailableVideoEncoder,
  Channel,
  ChannelGroup,
  ChannelImportPreview,
  ChannelImportResult,
  CleanJunkRequest,
  CleanJunkResult,
  EditorExportQueueJob,
  EditorExportRequest,
  EditorMediaInfo,
  ImportPreviewItem,
  JunkScanReport,
  NetworkDiagnosticReport,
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
    ffprobeAvailable: true,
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
    ffmpegPathOverride: null,
    ytdlpPathOverride: null,
    streamlinkPathOverride: null,
    globalProxyUrl: null,
    adultProxyUrl: null,
    forceIpv4: true,
    useSystemProxy: true,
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
    ],
    totalBytes: 185 * 1024 * 1024 + 420 * 1024,
    totalFiles: 5,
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

export function mockExportChannelsBundle(channelIds: string[]): string {
  const chosen =
    channelIds.length > 0
      ? MOCK_STATE.channels.filter((c) => channelIds.includes(c.id))
      : MOCK_STATE.channels;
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
    },
    null,
    2
  );
}

export function mockPreviewChannelsImport(source: string): ChannelImportPreview {
  const trimmed = source.trim();
  let urls: { url: string; displayName?: string }[];
  try {
    const parsed = JSON.parse(trimmed);
    const list = Array.isArray(parsed) ? parsed : parsed?.channels ?? [];
    urls = list.map((x: { url?: string; displayName?: string }) => ({
      url: String(x.url ?? ""),
      displayName: x.displayName,
    }));
  } catch {
    urls = trimmed
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter(Boolean)
      .map((url) => ({ url }));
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
  };
}

export function mockImportChannelsBundle(
  items: ImportPreviewItem[],
  overwriteDuplicates: boolean
): ChannelImportResult {
  const valid = items.filter((i) => i.valid);
  const addedCount = valid.filter((i) => !i.isDuplicate).length;
  const updatedCount = overwriteDuplicates
    ? valid.filter((i) => i.isDuplicate).length
    : 0;
  const skippedCount = items.length - addedCount - updatedCount;
  return { addedCount, updatedCount, skippedCount, errors: [] };
}

export function getMockNetworkDiagnostics(): Promise<NetworkDiagnosticReport> {
  return Promise.resolve({
    checkedAt: nowIso(),
    effectiveProxy: null,
    systemProxy: null,
    forceIpv4: true,
    summary: "Tất cả 5/5 nền tảng 18+ đều thông suốt.",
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
