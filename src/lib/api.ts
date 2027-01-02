import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import {
  createMockChannel,
  getMockActivityLogSummary,
  getMockActivityLogTrace,
  getMockCachedEditorAnalysis,
  getMockChannelGroups,
  getMockEditorExportQueue,
  getMockEditorMedia,
  getMockEditorVideoEncoders,
  getMockJunkReport,
  getMockNetworkDiagnostics,
  getMockNotes,
  getMockPlatforms,
  getMockRecordings,
  getMockState,
  getMockUninstallPreview,
  isBrowserDevPreview,
  mockAnalyzeEditorMedia,
  mockCancelEditorExportJob,
  mockCleanJunk,
  mockClearActivityLogs,
  mockClearFinishedEditorExportJobs,
  mockCompletePlatformLogin,
  mockDeleteChannelsBulk,
  mockDeleteNote,
  mockDeleteRecordingsBulk,
  mockEnqueueEditorExport,
  mockExecuteFullUninstall,
  mockExportActivityLogsToFile,
  mockExportChannelsBundle,
  mockImportChannelsBundle,
  mockLogoutPlatformAuth,
  mockOpenPlatformLoginWindow,
  mockPreviewChannelsImport,
  mockQueryActivityLogs,
  mockRetryEditorExportJob,
  mockSaveNote,
  mockSetActivityLogDebugMode,
  saveMockChannelGroups,
} from "./devMock";
import type {
  ActiveWorkStatus,
  ActivityLogEntry,
  ActivityLogPage,
  ActivityLogQuery,
  ActivityLogSummary,
  AppSettings,
  AppStateSnapshot,
  AutoPrunePreviewReport,
  AutoPruneResult,
  AvailableVideoEncoder,
  BulkAddResult,
  BulkDeleteChannelsResult,
  BulkDeleteRecordingsResult,
  Channel,
  ChannelGroup,
  ChannelImportPreview,
  ChannelImportResult,
  CleanJunkRequest,
  CleanJunkResult,
  CloudUploadJob,
  EditorAnalysisProgress,
  MergeRecordingsRequest,
  PendingLocalDelete,
  QuickMergeQueueSnapshot,
  MergeRecordingsResult,
  QuickMergeJob,
  SystemPerfMetrics,
  RcloneAuthStatus,
  SessionBookmark,
  VodDownloadJob,
  EditorExportProgress,
  EditorExportQueueJob,
  EditorExportRequest,
  EditorExportResult,
  EditorImageInfo,
  EditorMediaInfo,
  EditorProxyInfo,
  EditorProxyProgress,
  FolderLayoutPreset,
  NotificationSettings,
  VideoAnalysisResult,
  EnginePreference,
  EngineStatus,
  ExportActivityLogsRequest,
  ExportActivityLogsResult,
  ImportPreviewItem,
  JunkScanReport,
  LogCategory,
  NetworkDiagnosticReport,
  OpenLoginWindowResult,
  Platform,
  PlatformAuthSession,
  PlatformSpec,
  QuickNote,
  RecordMode,
  RecordingEntry,
  RefreshAllResult,
  ResolutionCap,
  SaveQuickNoteRequest,
  SharedChannelGroup,
  SystemHealthReport,
  UninstallLaunchResult,
  UninstallPreviewReport,
} from "../types";

// In-memory browser preview queues so Cloud Upload & VOD Download work smoothly outside Tauri.
let mockCloudQueue: CloudUploadJob[] = [];
const mockCloudListeners = new Set<(jobs: CloudUploadJob[]) => void>();
let mockVodQueue: VodDownloadJob[] = [];
const mockVodListeners = new Set<(jobs: VodDownloadJob[]) => void>();

export const api = {
  getAppState: async () =>
    isBrowserDevPreview()
      ? getMockState()
      : invoke<AppStateSnapshot>("get_app_state"),

  getSupportedPlatforms: async () =>
    isBrowserDevPreview()
      ? getMockPlatforms()
      : invoke<PlatformSpec[]>("get_supported_platforms"),

  addChannel: async (
    url: string,
    displayName?: string | null,
    resolutionOverride?: ResolutionCap | null,
    engineOverride?: EnginePreference | null,
    recordModeOverride?: RecordMode | null
  ) =>
    isBrowserDevPreview()
      ? createMockChannel(url, displayName)
      : invoke<Channel>("add_channel", {
          url,
          displayName: displayName || null,
          resolutionOverride: resolutionOverride || null,
          engineOverride: engineOverride || null,
          recordModeOverride: recordModeOverride || null,
        }),

  addChannelsBulk: (
    urls: string[],
    resolutionOverride?: ResolutionCap | null,
    engineOverride?: EnginePreference | null,
    recordModeOverride?: RecordMode | null
  ) =>
    invoke<BulkAddResult>("add_channels_bulk", {
      urls,
      resolutionOverride: resolutionOverride || null,
      engineOverride: engineOverride || null,
      recordModeOverride: recordModeOverride || null,
    }),

  updateChannel: (
    id: string,
    displayName: string | null,
    resolutionOverride: ResolutionCap | null,
    engineOverride: EnginePreference | null,
    recordModeOverride: RecordMode | null,
    enabled: boolean
  ) =>
    invoke<Channel>("update_channel", {
      id,
      displayName,
      resolutionOverride,
      engineOverride,
      recordModeOverride,
      enabled,
    }),

  deleteChannel: (id: string) => invoke<void>("delete_channel", { id }),

  setChannelStarred: (id: string, starred: boolean) =>
    invoke<void>("set_channel_starred", { id, starred }),

  addChannelImages: (channelId: string, sourcePaths: string[]) =>
    invoke<Channel>("add_channel_images", { channelId, sourcePaths }),

  removeChannelImage: (channelId: string, imageName: string) =>
    invoke<Channel>("remove_channel_image", { channelId, imageName }),

  channelImageUrl: (previewPort: number, channelId: string, imageName: string) =>
    imageName.startsWith("data:image/")
      ? imageName
      : previewPort > 0
      ? `http://127.0.0.1:${previewPort}/channel-images/${encodeURIComponent(channelId)}/${encodeURIComponent(imageName)}`
      : "",

  liveScreenshotUrl: (
    previewPort: number,
    sessionId: string,
    version: string
  ) =>
    version.startsWith("data:image/")
      ? version
      : previewPort > 0
      ? `http://127.0.0.1:${previewPort}/live/${encodeURIComponent(sessionId)}/snapshot.jpg?t=${encodeURIComponent(version)}`
      : null,

  setChannelScreenshotConfig: (
    id: string,
    enabledOverride: boolean | null,
    intervalOverride: number | null
  ) =>
    invoke<Channel>("set_channel_screenshot_config", {
      id,
      enabledOverride,
      intervalOverride,
    }),

  captureChannelScreenshotNow: (id: string) =>
    invoke<void>("capture_channel_screenshot_now", { id }),

  checkChannelNow: (id: string) => invoke<void>("check_channel_now", { id }),

  checkAllChannelsNow: () =>
    isBrowserDevPreview()
      ? Promise.resolve<RefreshAllResult>({ queued: 0, skipped: 0 })
      : invoke<RefreshAllResult>("check_all_channels_now"),

  stopChannelRecording: (id: string) =>
    invoke<void>("stop_channel_recording", { id }),

  resumeChannelRecording: (id: string) =>
    invoke<void>("resume_channel_recording", { id }),

  approveChannelRecording: (id: string) =>
    invoke<void>("approve_channel_recording", { id }),

  declineChannelRecording: (id: string) =>
    invoke<void>("decline_channel_recording", { id }),

  dismissAlertPopup: () => invoke<void>("dismiss_alert_popup"),

  showMainWindow: () => invoke<void>("show_main_window_cmd"),

  listRecordings: async () =>
    isBrowserDevPreview()
      ? getMockRecordings()
      : invoke<RecordingEntry[]>("list_recordings"),

  recordingThumbnailUrl: (previewPort: number, recordingId: string) =>
    previewPort > 0
      ? `http://127.0.0.1:${previewPort}/recording-thumbnails/${encodeURIComponent(recordingId)}`
      : null,

  deleteRecording: (id: string, deleteFile: boolean) =>
    invoke<void>("delete_recording", { id, deleteFile }),

  openRecordingInFolder: (id: string) =>
    invoke<void>("open_recording_in_folder", { id }),

  updateSettings: async (settings: AppSettings) =>
    isBrowserDevPreview()
      ? settings
      : invoke<AppSettings>("update_settings", { settings }),

  setAutoStart: (enabled: boolean) =>
    invoke<boolean>("set_auto_start", { enabled }),

  toggleGlobalMonitoring: (paused: boolean) =>
    invoke<void>("toggle_global_monitoring", { paused }),

  refreshEngineStatus: (checkRemoteUpdates = false) =>
    isBrowserDevPreview()
      ? Promise.resolve(getMockState().engineStatus)
      : invoke<EngineStatus>("refresh_engine_status", { checkRemoteUpdates }),

  downloadOrUpdateYtdlp: () =>
    invoke<string>("download_or_update_ytdlp_cmd"),

  downloadOrUpdateFfmpeg: () =>
    invoke<string>("download_or_update_ffmpeg_cmd"),

  diagnoseAdultNetwork: () =>
    isBrowserDevPreview()
      ? getMockNetworkDiagnostics()
      : invoke<NetworkDiagnosticReport>("diagnose_adult_network_cmd"),

  openLogsFolder: () =>
    isBrowserDevPreview()
      ? Promise.resolve()
      : invoke<void>("open_logs_folder"),

  probeAndRegisterEditorMedia: async (filePath: string) =>
    isBrowserDevPreview()
      ? getMockEditorMedia(filePath)
      : invoke<EditorMediaInfo>("probe_and_register_editor_media", { filePath }),

  registerEditorImage: (filePath: string) =>
    invoke<EditorImageInfo>("register_editor_image", { filePath }),

  createEditorPreviewProxy: (filePath: string) =>
    invoke<EditorProxyInfo>("create_editor_preview_proxy", { filePath }),

  cancelEditorPreviewProxy: (filePath: string) =>
    isBrowserDevPreview()
      ? Promise.resolve()
      : invoke<void>("cancel_editor_preview_proxy", { filePath }),

  onEditorProxyProgress: (cb: (progress: EditorProxyProgress) => void) =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<EditorProxyProgress>("editor-proxy-progress", (e) =>
          cb(e.payload)
        ),

  getSystemPerfMetrics: (): Promise<SystemPerfMetrics> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          cpuPercent: 38,
          gpuPercent: 24,
          diskPercent: 18,
          netPercent: 4.2,
          netRxBps: 5.1 * 1024 * 1024,
          netTxBps: 420 * 1024,
          netLinkBps: 1_000_000_000,
          ramPercent: 54,
          ramUsedBytes: 6.5 * 1024 * 1024 * 1024,
          ramTotalBytes: 12 * 1024 * 1024 * 1024,
        })
      : invoke<SystemPerfMetrics>("get_system_perf_metrics"),

  getEditorVideoEncoders: async () =>
    isBrowserDevPreview()
      ? getMockEditorVideoEncoders()
      : invoke<AvailableVideoEncoder[]>("get_editor_video_encoders"),

  getCachedEditorAnalysis: (filePath: string) =>
    isBrowserDevPreview()
      ? getMockCachedEditorAnalysis(filePath)
      : invoke<VideoAnalysisResult | null>("get_cached_editor_analysis", {
          filePath,
        }),

  analyzeEditorMedia: (filePath: string, forceRescan = false) =>
    isBrowserDevPreview()
      ? mockAnalyzeEditorMedia(filePath)
      : invoke<VideoAnalysisResult>("analyze_editor_media", {
          filePath,
          forceRescan,
        }),

  cancelEditorAnalysis: (filePath?: string) =>
    isBrowserDevPreview()
      ? Promise.resolve()
      : invoke<void>("cancel_editor_analysis", {
          filePath: filePath ?? null,
        }),

  editorAnalysisSpriteUrl: (
    previewPort: number,
    cacheKey: string,
    fileName: string
  ) =>
    previewPort > 0
      ? `http://127.0.0.1:${previewPort}/editor-analysis/${encodeURIComponent(
          cacheKey
        )}/${encodeURIComponent(fileName)}`
      : null,

  onEditorAnalysisProgress: (
    cb: (progress: EditorAnalysisProgress) => void
  ): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<EditorAnalysisProgress>("editor-analysis-progress", (e) =>
          cb(e.payload)
        ),

  enqueueEditorExport: (request: EditorExportRequest) =>
    isBrowserDevPreview()
      ? mockEnqueueEditorExport(request)
      : invoke<EditorExportQueueJob>("enqueue_editor_export", { request }),

  listEditorExportQueue: () =>
    isBrowserDevPreview()
      ? getMockEditorExportQueue()
      : invoke<EditorExportQueueJob[]>("list_editor_export_queue"),

  cancelEditorExportJob: (jobId: string) =>
    isBrowserDevPreview()
      ? mockCancelEditorExportJob(jobId)
      : invoke<EditorExportQueueJob[]>("cancel_editor_export_job", { jobId }),

  retryEditorExportJob: (jobId: string) =>
    isBrowserDevPreview()
      ? mockRetryEditorExportJob(jobId)
      : invoke<EditorExportQueueJob[]>("retry_editor_export_job", { jobId }),

  clearFinishedEditorExportJobs: () =>
    isBrowserDevPreview()
      ? mockClearFinishedEditorExportJobs()
      : invoke<EditorExportQueueJob[]>("clear_finished_editor_export_jobs"),

  exportEditedVideo: (request: EditorExportRequest) =>
    invoke<EditorExportResult>("export_edited_video", { request }),

  cancelEditorExport: () => invoke<void>("cancel_editor_export"),

  openPathInFolder: (filePath: string) =>
    invoke<void>("open_path_in_folder", { filePath }),

  scanSystemJunk: async () =>
    isBrowserDevPreview()
      ? getMockJunkReport()
      : invoke<JunkScanReport>("scan_system_junk"),

  cleanSystemJunk: async (request: CleanJunkRequest) =>
    isBrowserDevPreview()
      ? mockCleanJunk(request)
      : invoke<CleanJunkResult>("clean_system_junk", { request }),

  onEditorProxiesCleared: (cb: (paths: string[]) => void): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<string[]>("editor-proxies-cleared", (e) => cb(e.payload)),

  exportChannelsBundle: async (
    channelIds: string[],
    includeAvatars: boolean,
    includeGroups = true
  ) =>
    isBrowserDevPreview()
      ? mockExportChannelsBundle(channelIds, includeGroups)
      : invoke<string>("export_channels_bundle", {
          channelIds,
          includeAvatars,
          includeGroups,
        }),

  exportChannelsToFile: async (
    filePath: string,
    channelIds: string[],
    includeAvatars: boolean,
    includeGroups = true
  ) =>
    isBrowserDevPreview()
      ? channelIds.length
      : invoke<number>("export_channels_to_file", {
          filePath,
          channelIds,
          includeAvatars,
          includeGroups,
        }),

  previewChannelsImport: async (source: string, isFile: boolean) =>
    isBrowserDevPreview()
      ? mockPreviewChannelsImport(source)
      : invoke<ChannelImportPreview>("preview_channels_import", {
          source,
          isFile,
        }),

  importChannelsBundle: async (
    items: ImportPreviewItem[],
    overwriteDuplicates: boolean,
    groups: SharedChannelGroup[] = []
  ) =>
    isBrowserDevPreview()
      ? mockImportChannelsBundle(items, overwriteDuplicates, groups)
      : invoke<ChannelImportResult>("import_channels_bundle", {
          items,
          overwriteDuplicates,
          groups,
        }),

  getChannelGroups: async () =>
    isBrowserDevPreview()
      ? getMockChannelGroups()
      : invoke<ChannelGroup[]>("get_channel_groups"),

  saveChannelGroups: async (groups: ChannelGroup[]) =>
    isBrowserDevPreview()
      ? saveMockChannelGroups(groups)
      : invoke<ChannelGroup[]>("save_channel_groups", { groups }),

  onChannelGroupsUpdated: (
    cb: (groups: ChannelGroup[]) => void
  ): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<ChannelGroup[]>("channel-groups-updated", (e) => cb(e.payload)),

  onStateUpdated: (cb: (snap: AppStateSnapshot) => void): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<AppStateSnapshot>("state-updated", (e) => cb(e.payload)),

  onRecordingsUpdated: (
    cb: (list: RecordingEntry[]) => void
  ): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<RecordingEntry[]>("recordings-updated", (e) => cb(e.payload)),

  onLiveAlertTriggered: (
    cb: (payload: { channelId: string; playSound: boolean }) => void
  ): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<{ channelId: string; playSound: boolean }>(
          "live-alert-triggered",
          (e) => cb(e.payload)
        ),

  onEditorExportProgress: (
    cb: (payload: EditorExportProgress) => void
  ): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<EditorExportProgress>("editor-export-progress", (e) =>
          cb(e.payload)
        ),

  onEditorExportQueueUpdated: (
    cb: (jobs: EditorExportQueueJob[]) => void
  ): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<EditorExportQueueJob[]>("editor-export-queue-updated", (e) =>
          cb(e.payload)
        ),

  onMainWindowShown: (cb: () => void): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<void>("main-window-shown", () => cb()),

  getActiveWorkStatus: async (): Promise<ActiveWorkStatus> =>
    isBrowserDevPreview()
      ? { activeRecordings: 0, activeEditorExport: false }
      : invoke<ActiveWorkStatus>("get_active_work_status"),

  prepareForUpdate: async (): Promise<void> =>
    isBrowserDevPreview()
      ? Promise.resolve()
      : invoke<void>("prepare_for_update"),

  queryActivityLogs: async (filter?: ActivityLogQuery): Promise<ActivityLogPage> =>
    isBrowserDevPreview()
      ? mockQueryActivityLogs(filter)
      : invoke<ActivityLogPage>("query_activity_logs", { filter: filter ?? {} }),

  getActivityLogSummary: async (sinceHours = 24): Promise<ActivityLogSummary> =>
    isBrowserDevPreview()
      ? getMockActivityLogSummary()
      : invoke<ActivityLogSummary>("get_activity_log_summary", { sinceHours }),

  getActivityLogTrace: async (
    sessionId?: string | null,
    jobId?: string | null
  ): Promise<ActivityLogEntry[]> =>
    isBrowserDevPreview()
      ? getMockActivityLogTrace(sessionId, jobId)
      : invoke<ActivityLogEntry[]>("get_activity_log_trace", {
          sessionId: sessionId ?? null,
          jobId: jobId ?? null,
        }),

  setActivityLogDebugMode: async (enabled: boolean): Promise<boolean> =>
    isBrowserDevPreview()
      ? mockSetActivityLogDebugMode(enabled)
      : invoke<boolean>("set_activity_log_debug_mode", { enabled }),

  clearActivityLogs: async (category?: LogCategory | null): Promise<number> =>
    isBrowserDevPreview()
      ? mockClearActivityLogs(category)
      : invoke<number>("clear_activity_logs", { category: category ?? null }),

  exportActivityLogsToFile: async (
    request: ExportActivityLogsRequest
  ): Promise<ExportActivityLogsResult> =>
    isBrowserDevPreview()
      ? mockExportActivityLogsToFile(request)
      : invoke<ExportActivityLogsResult>("export_activity_logs_to_file", {
          request,
        }),

  onActivityLogBatch: (
    cb: (entries: ActivityLogEntry[]) => void
  ): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<ActivityLogEntry[]>("activity-log-batch", (e) => cb(e.payload)),

  listNotes: async (): Promise<QuickNote[]> =>
    isBrowserDevPreview() ? getMockNotes() : invoke<QuickNote[]>("list_notes"),

  saveNote: async (request: SaveQuickNoteRequest): Promise<QuickNote> =>
    isBrowserDevPreview()
      ? mockSaveNote(request)
      : invoke<QuickNote>("save_note", { request }),

  deleteNote: async (id: string): Promise<void> =>
    isBrowserDevPreview()
      ? mockDeleteNote(id)
      : invoke<void>("delete_note", { id }),

  exportNotesToFile: async (filePath: string, content: string): Promise<void> =>
    isBrowserDevPreview()
      ? Promise.resolve()
      : invoke<void>("export_notes_to_file", { filePath, content }),

  deleteChannelsBulk: async (ids: string[]): Promise<BulkDeleteChannelsResult> =>
    isBrowserDevPreview()
      ? mockDeleteChannelsBulk(ids)
      : invoke<BulkDeleteChannelsResult>("delete_channels_bulk", { ids }),

  deleteRecordingsBulk: async (
    ids: string[],
    deleteFiles: boolean
  ): Promise<BulkDeleteRecordingsResult> =>
    isBrowserDevPreview()
      ? mockDeleteRecordingsBulk(ids)
      : invoke<BulkDeleteRecordingsResult>("delete_recordings_bulk", {
          ids,
          deleteFiles,
        }),

  getUninstallPreview: async (): Promise<UninstallPreviewReport> =>
    isBrowserDevPreview()
      ? getMockUninstallPreview()
      : invoke<UninstallPreviewReport>("get_uninstall_preview"),

  executeFullUninstall: async (
    confirmation: string
  ): Promise<UninstallLaunchResult> =>
    isBrowserDevPreview()
      ? mockExecuteFullUninstall(confirmation)
      : invoke<UninstallLaunchResult>("execute_full_uninstall", {
          confirmation,
        }),

  openPlatformLoginWindow: async (
    platform: Platform
  ): Promise<OpenLoginWindowResult> =>
    isBrowserDevPreview()
      ? mockOpenPlatformLoginWindow(platform)
      : invoke<OpenLoginWindowResult>("open_platform_login_window", {
          platform,
        }),

  completePlatformLogin: async (
    platform: Platform,
    triggerChannelId?: string | null
  ): Promise<PlatformAuthSession> =>
    isBrowserDevPreview()
      ? mockCompletePlatformLogin(platform)
      : invoke<PlatformAuthSession>("complete_platform_login", {
          platform,
          triggerChannelId: triggerChannelId || null,
        }),

  cancelPlatformLogin: async (platform: Platform): Promise<void> =>
    isBrowserDevPreview()
      ? Promise.resolve()
      : invoke<void>("cancel_platform_login", { platform }),

  logoutPlatformAuth: async (platform: Platform): Promise<AppSettings> =>
    isBrowserDevPreview()
      ? mockLogoutPlatformAuth(platform)
      : invoke<AppSettings>("logout_platform_auth", { platform }),

  onPlatformLoginClosed: (
    cb: (payload: { platform: Platform }) => void
  ): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<{ platform: Platform }>("platform-login-closed", (e) =>
          cb(e.payload)
        ),

  updateChannelAutomation: (
    id: string,
    titleIncludeKeywords: string[],
    titleExcludeKeywords: string[],
    autoSplitMaxMinutesOverride: number | null,
    autoSplitMaxMbOverride: number | null
  ) =>
    isBrowserDevPreview()
      ? Promise.resolve({
          ...getMockState().channels.find((c) => c.id === id)!,
          titleIncludeKeywords,
          titleExcludeKeywords,
          autoSplitMaxMinutesOverride,
          autoSplitMaxMbOverride,
        })
      : invoke<Channel>("update_channel_automation", {
          id,
          titleIncludeKeywords,
          titleExcludeKeywords,
          autoSplitMaxMinutesOverride,
          autoSplitMaxMbOverride,
        }),

  previewFilenameTemplate: (
    saveDir: string | null,
    preset: FolderLayoutPreset,
    template: string
  ) =>
    isBrowserDevPreview()
      ? Promise.resolve(
          `${saveDir || "D:\\Videos\\StreamVault"}\\twitch\\TenKenhMau\\2026-12-28_17-00-00_p1.mp4`
        )
      : invoke<string>("preview_filename_template", {
          saveDir,
          preset,
          template,
        }),

  setRecordingPinned: (id: string, pinned: boolean) =>
    isBrowserDevPreview()
      ? Promise.resolve()
      : invoke<void>("set_recording_pinned", { id, pinned }),

  previewAutoPrune: (): Promise<AutoPrunePreviewReport> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          eligibleCount: 2,
          eligibleBytes: 4 * 1024 * 1024 * 1024,
          protectedCount: 1,
          protectedBytes: 2 * 1024 * 1024 * 1024,
          starredEligibleCount: 0,
          currentUsedBytes: 6 * 1024 * 1024 * 1024,
          maxBytes: 100 * 1024 * 1024 * 1024,
          targetBytes: 90 * 1024 * 1024 * 1024,
        })
      : invoke<AutoPrunePreviewReport>("preview_auto_prune"),

  runAutoPruneNow: (): Promise<AutoPruneResult> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          deletedCount: 0,
          freedBytes: 0,
          deletedFiles: [],
          eligibleRemainingCount: 2,
          protectedBytes: 2 * 1024 * 1024 * 1024,
        })
      : invoke<AutoPruneResult>("run_auto_prune_now"),

  testNotificationChannel: (
    target: "telegram" | "discord" | "customWebhook",
    overrideConfig?: NotificationSettings
  ): Promise<string> =>
    isBrowserDevPreview()
      ? Promise.resolve(`Đã mô phỏng gửi thử nghiệm tới ${target}.`)
      : invoke<string>("test_notification_channel", {
          target,
          overrideConfig: overrideConfig ?? null,
        }),

  runSystemHealthCheck: (checkNetwork = true): Promise<SystemHealthReport> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          checkedAt: new Date().toISOString(),
          overallStatus: "ok",
          orphanedSessionCount: 0,
          issueChannelCount: 0,
          items: [
            {
              id: "tools",
              title: "Công cụ ghi hình (FFmpeg / yt-dlp)",
              status: "ok",
              summary: "FFmpeg 7.1 • yt-dlp 2026.12.01 • Streamlink: sẵn sàng",
              detail: null,
              fixActionId: null,
              fixLabel: null,
              settingsCategory: "engines",
              affectedPlatform: null,
              affectedChannelId: null,
            },
            {
              id: "storage",
              title: "Dung lượng ổ đĩa lưu trữ",
              status: "ok",
              summary: "Còn trống 250 GB • Thư mục đang dùng 12 GB.",
              detail: null,
              fixActionId: null,
              fixLabel: null,
              settingsCategory: "recording",
              affectedPlatform: null,
              affectedChannelId: null,
            },
          ],
        })
      : invoke<SystemHealthReport>("run_system_health_check_cmd", {
          checkNetwork,
        }),

  recoverOrphanedSessions: (): Promise<number> =>
    isBrowserDevPreview()
      ? Promise.resolve(0)
      : invoke<number>("recover_orphaned_sessions_cmd"),

  setAutoSelfHeal: (enabled: boolean): Promise<AppSettings> =>
    isBrowserDevPreview()
      ? Promise.resolve({ ...getMockState().settings, autoSelfHealEnabled: enabled })
      : invoke<AppSettings>("set_auto_self_heal_cmd", { enabled }),

  // Phase 1: Cloud Sync (Google Drive / Rclone / Local Drive Folder)
  getRcloneStatus: (remoteName?: string): Promise<RcloneAuthStatus> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          rcloneAvailable: false,
          rclonePath: null,
          rcloneVersion: null,
          gdriveConnected: false,
          remoteName: remoteName ?? "gdrive",
          configPath: "AppData/rclone.conf",
        })
      : invoke<RcloneAuthStatus>("get_rclone_status_cmd", {
          remoteName: remoteName ?? null,
        }),

  downloadRclone: (): Promise<string> =>
    isBrowserDevPreview()
      ? Promise.resolve("rclone v1.68.0 (mock)")
      : invoke<string>("download_rclone_cmd"),

  connectGdriveRclone: (remoteName?: string): Promise<RcloneAuthStatus> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          rcloneAvailable: true,
          rclonePath: "rclone.exe",
          rcloneVersion: "rclone v1.68.0",
          gdriveConnected: true,
          remoteName: remoteName ?? "gdrive",
          configPath: "AppData/rclone.conf",
        })
      : invoke<RcloneAuthStatus>("connect_gdrive_rclone_cmd", {
          remoteName: remoteName ?? null,
        }),

  disconnectGdriveRclone: (remoteName?: string): Promise<RcloneAuthStatus> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          rcloneAvailable: true,
          rclonePath: "rclone.exe",
          rcloneVersion: "rclone v1.68.0",
          gdriveConnected: false,
          remoteName: remoteName ?? "gdrive",
          configPath: "AppData/rclone.conf",
        })
      : invoke<RcloneAuthStatus>("disconnect_gdrive_rclone_cmd", {
          remoteName: remoteName ?? null,
        }),

  enqueueCloudUpload: (recordingId: string): Promise<CloudUploadJob> => {
    if (isBrowserDevPreview()) {
      const rec = getMockRecordings().find((r) => r.id === recordingId);
      const size = rec?.fileSizeBytes ?? 120 * 1024 * 1024;
      const job: CloudUploadJob = {
        jobId: `mock-up-${Date.now()}`,
        recordingId,
        filePath: rec?.filePath ?? `D:\\Videos\\${recordingId}.mp4`,
        fileName: rec?.fileName ?? `${recordingId}.mp4`,
        channelName: rec?.channelName ?? "Demo Channel",
        platform: rec?.platform ?? "twitch",
        destinationLabel: `gdrive:StreamVault/${rec?.fileName ?? `${recordingId}.mp4`}`,
        fileSizeBytes: size,
        uploadedBytes: size,
        percent: 100,
        speedBps: 24.5 * 1024 * 1024,
        status: "done",
        error: null,
        createdAt: new Date().toISOString(),
        finishedAt: new Date().toISOString(),
        deletedLocal: false,
      };
      mockCloudQueue = [job, ...mockCloudQueue.filter((j) => j.jobId !== job.jobId)];
      mockCloudListeners.forEach((fn) => fn([...mockCloudQueue]));
      return Promise.resolve(job);
    }
    return invoke<CloudUploadJob>("enqueue_cloud_upload_cmd", { recordingId });
  },

  enqueueCloudUploadBulk: (recordingIds: string[]): Promise<CloudUploadJob[]> => {
    if (isBrowserDevPreview()) {
      const created: CloudUploadJob[] = recordingIds.map((id, idx) => {
        const rec = getMockRecordings().find((r) => r.id === id);
        const size = rec?.fileSizeBytes ?? 120 * 1024 * 1024;
        return {
          jobId: `mock-up-${Date.now()}-${idx}`,
          recordingId: id,
          filePath: rec?.filePath ?? `D:\\Videos\\${id}.mp4`,
          fileName: rec?.fileName ?? `${id}.mp4`,
          channelName: rec?.channelName ?? "Demo Channel",
          platform: rec?.platform ?? "twitch",
          destinationLabel: `gdrive:StreamVault/${rec?.fileName ?? `${id}.mp4`}`,
          fileSizeBytes: size,
          uploadedBytes: size,
          percent: 100,
          speedBps: 24.5 * 1024 * 1024,
          status: "done",
          error: null,
          createdAt: new Date().toISOString(),
          finishedAt: new Date().toISOString(),
          deletedLocal: false,
        };
      });
      mockCloudQueue = [...created, ...mockCloudQueue];
      mockCloudListeners.forEach((fn) => fn([...mockCloudQueue]));
      return Promise.resolve(created);
    }
    return invoke<CloudUploadJob[]>("enqueue_cloud_upload_bulk_cmd", { recordingIds });
  },

  listCloudUploadQueue: (): Promise<CloudUploadJob[]> =>
    isBrowserDevPreview()
      ? Promise.resolve([...mockCloudQueue])
      : invoke<CloudUploadJob[]>("list_cloud_upload_queue_cmd"),

  cancelCloudUploadJob: (jobId: string): Promise<CloudUploadJob[]> => {
    if (isBrowserDevPreview()) {
      mockCloudQueue = mockCloudQueue.map((j) =>
        j.jobId === jobId ? { ...j, status: "cancelled" } : j
      );
      mockCloudListeners.forEach((fn) => fn([...mockCloudQueue]));
      return Promise.resolve([...mockCloudQueue]);
    }
    return invoke<CloudUploadJob[]>("cancel_cloud_upload_job_cmd", { jobId });
  },

  retryCloudUploadJob: (jobId: string): Promise<CloudUploadJob> => {
    if (isBrowserDevPreview()) {
      const existing = mockCloudQueue.find((j) => j.jobId === jobId);
      const updated: CloudUploadJob = {
        ...(existing ?? {
          jobId,
          recordingId: jobId,
          filePath: "",
          fileName: "video.mp4",
          channelName: "Demo Channel",
          platform: "twitch",
          destinationLabel: "gdrive:StreamVault/video.mp4",
          fileSizeBytes: 0,
          uploadedBytes: 0,
          speedBps: 0,
          createdAt: new Date().toISOString(),
          deletedLocal: false,
        }),
        status: "done",
        percent: 100,
        error: null,
        finishedAt: new Date().toISOString(),
      };
      mockCloudQueue = [updated, ...mockCloudQueue.filter((j) => j.jobId !== jobId)];
      mockCloudListeners.forEach((fn) => fn([...mockCloudQueue]));
      return Promise.resolve(updated);
    }
    return invoke<CloudUploadJob>("retry_cloud_upload_job_cmd", { jobId });
  },

  clearFinishedCloudUploadJobs: (): Promise<CloudUploadJob[]> => {
    if (isBrowserDevPreview()) {
      mockCloudQueue = mockCloudQueue.filter(
        (j) => j.status === "queued" || j.status === "uploading" || j.status === "verifying"
      );
      mockCloudListeners.forEach((fn) => fn([...mockCloudQueue]));
      return Promise.resolve([...mockCloudQueue]);
    }
    return invoke<CloudUploadJob[]>("clear_finished_cloud_upload_jobs_cmd");
  },

  onCloudUploadQueueUpdated: (
    cb: (jobs: CloudUploadJob[]) => void
  ): Promise<UnlistenFn> => {
    if (isBrowserDevPreview()) {
      mockCloudListeners.add(cb);
      return Promise.resolve(() => {
        mockCloudListeners.delete(cb);
      });
    }
    return listen<CloudUploadJob[]>("cloud-upload-queue-updated", (e) => cb(e.payload));
  },

  // Phase 2: Quick Merge & One-off VOD Downloader
  mergeRecordingsLossless: (
    request: MergeRecordingsRequest
  ): Promise<MergeRecordingsResult> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          recording: {
            ...(getMockRecordings()[0]),
            id: `mock-merged-${Date.now()}`,
            fileName: `${request.outputTitle || "merged_video"}.mp4`,
            isEdited: true,
          },
          deletedSourceCount: request.deleteSourcesAfterMerge
            ? request.recordingIds.length
            : 0,
        })
      : invoke<MergeRecordingsResult>("merge_recordings_lossless_cmd", { request }),

  startQuickMerge: (request: MergeRecordingsRequest): Promise<QuickMergeJob> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          jobId: `mock-merge-${Date.now()}`,
          status: "done",
          percent: 100,
          statusText: "Đã ghép xong (dev preview)",
          outputFileName: `${request.outputTitle || "merged_video"}.mp4`,
          itemCount: request.recordingIds.length,
          totalDurationSecs: 3600,
          totalSizeBytes: 1024 * 1024 * 1024,
          result: {
            recording: {
              ...(getMockRecordings()[0]),
              id: `mock-merged-${Date.now()}`,
              fileName: `${request.outputTitle || "merged_video"}.mp4`,
              isEdited: true,
            },
            deletedSourceCount: 0,
          },
          error: null,
          createdAt: new Date().toISOString(),
          finishedAt: new Date().toISOString(),
        })
      : invoke<QuickMergeJob>("start_quick_merge_cmd", { request }),

  getQuickMergeStatus: (): Promise<QuickMergeJob | null> =>
    isBrowserDevPreview()
      ? Promise.resolve(null)
      : invoke<QuickMergeJob | null>("get_quick_merge_status_cmd"),

  cancelQuickMerge: (jobId: string): Promise<QuickMergeJob | null> =>
    isBrowserDevPreview()
      ? Promise.resolve(null)
      : invoke<QuickMergeJob | null>("cancel_quick_merge_cmd", { jobId }),

  clearQuickMergeStatus: (): Promise<QuickMergeJob | null> =>
    isBrowserDevPreview()
      ? Promise.resolve(null)
      : invoke<QuickMergeJob | null>("clear_quick_merge_status_cmd"),

  onQuickMergeUpdated: (cb: (job: QuickMergeJob | null) => void) =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<QuickMergeJob | null>("quick-merge-updated", (e) => cb(e.payload)),

  getQuickMergeQueue: (): Promise<QuickMergeQueueSnapshot> =>
    isBrowserDevPreview()
      ? Promise.resolve({ activeJob: null, jobs: [], queuedCount: 0, pausedCount: 0 })
      : invoke<QuickMergeQueueSnapshot>("get_quick_merge_queue_cmd"),

  resumeQuickMergeQueue: (): Promise<QuickMergeQueueSnapshot> =>
    isBrowserDevPreview()
      ? Promise.resolve({ activeJob: null, jobs: [], queuedCount: 0, pausedCount: 0 })
      : invoke<QuickMergeQueueSnapshot>("resume_quick_merge_queue_cmd"),

  onQuickMergeQueueUpdated: (
    cb: (snap: QuickMergeQueueSnapshot) => void
  ): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<QuickMergeQueueSnapshot>("quick-merge-queue-updated", (e) =>
          cb(e.payload)
        ),

  listPendingLocalDeletes: (): Promise<PendingLocalDelete[]> =>
    isBrowserDevPreview()
      ? Promise.resolve([])
      : invoke<PendingLocalDelete[]>("list_pending_local_deletes_cmd"),

  cancelPendingLocalDelete: (id: string): Promise<PendingLocalDelete[]> =>
    isBrowserDevPreview()
      ? Promise.resolve([])
      : invoke<PendingLocalDelete[]>("cancel_pending_local_delete_cmd", { id }),

  cancelAllPendingLocalDeletes: (): Promise<PendingLocalDelete[]> =>
    isBrowserDevPreview()
      ? Promise.resolve([])
      : invoke<PendingLocalDelete[]>("cancel_all_pending_local_deletes_cmd"),

  onPendingLocalDeletesUpdated: (
    cb: (items: PendingLocalDelete[]) => void
  ): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<PendingLocalDelete[]>("pending-local-deletes-updated", (e) =>
          cb(e.payload)
        ),

  enqueueVodDownloads: (
    urls: string[],
    resolutionCap: ResolutionCap
  ): Promise<VodDownloadJob[]> => {
    if (isBrowserDevPreview()) {
      const created: VodDownloadJob[] = urls.map((url, idx) => ({
        jobId: `mock-vod-${Date.now()}-${idx}`,
        url,
        title: url.slice(0, 60),
        resolutionCap,
        status: "done",
        percent: 100,
        speedText: "18.2 MiB/s",
        outputPath: `D:\\Videos\\VOD\\vod_${idx + 1}.mp4`,
        recordingId: null,
        error: null,
        createdAt: new Date().toISOString(),
      }));
      mockVodQueue = [...created, ...mockVodQueue];
      mockVodListeners.forEach((fn) => fn([...mockVodQueue]));
      return Promise.resolve([...mockVodQueue]);
    }
    return invoke<VodDownloadJob[]>("enqueue_vod_downloads_cmd", {
      urls,
      resolutionCap,
    });
  },

  listVodDownloadQueue: (): Promise<VodDownloadJob[]> =>
    isBrowserDevPreview()
      ? Promise.resolve([...mockVodQueue])
      : invoke<VodDownloadJob[]>("list_vod_download_queue_cmd"),

  cancelVodDownloadJob: (jobId: string): Promise<VodDownloadJob[]> => {
    if (isBrowserDevPreview()) {
      mockVodQueue = mockVodQueue.map((j) =>
        j.jobId === jobId ? { ...j, status: "cancelled" } : j
      );
      mockVodListeners.forEach((fn) => fn([...mockVodQueue]));
      return Promise.resolve([...mockVodQueue]);
    }
    return invoke<VodDownloadJob[]>("cancel_vod_download_job_cmd", { jobId });
  },

  clearFinishedVodDownloadJobs: (): Promise<VodDownloadJob[]> => {
    if (isBrowserDevPreview()) {
      mockVodQueue = mockVodQueue.filter(
        (j) =>
          j.status === "queued" ||
          j.status === "downloading" ||
          j.status === "processing"
      );
      mockVodListeners.forEach((fn) => fn([...mockVodQueue]));
      return Promise.resolve([...mockVodQueue]);
    }
    return invoke<VodDownloadJob[]>("clear_finished_vod_download_jobs_cmd");
  },

  onVodDownloadQueueUpdated: (
    cb: (jobs: VodDownloadJob[]) => void
  ): Promise<UnlistenFn> => {
    if (isBrowserDevPreview()) {
      mockVodListeners.add(cb);
      return Promise.resolve(() => {
        mockVodListeners.delete(cb);
      });
    }
    return listen<VodDownloadJob[]>("vod-download-queue-updated", (e) => cb(e.payload));
  },

  // Phase 3: Live Bookmarks & Instant Replay
  addLiveBookmark: (
    channelId: string,
    label?: string | null
  ): Promise<SessionBookmark> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          id: `mock-bm-${Date.now()}`,
          sessionId: `mock-sess-${channelId}`,
          recordingId: null,
          channelId,
          offsetSecs: 42,
          label: label ?? "Highlight (demo)",
          createdAt: new Date().toISOString(),
        })
      : invoke<SessionBookmark>("add_live_bookmark_cmd", {
          channelId,
          label: label ?? null,
        }),

  listSessionBookmarks: (
    sessionId: string | null,
    recordingId: string | null
  ): Promise<SessionBookmark[]> =>
    isBrowserDevPreview()
      ? Promise.resolve([])
      : invoke<SessionBookmark[]>("list_session_bookmarks_cmd", {
          sessionId,
          recordingId,
        }),

  deleteSessionBookmark: (bookmarkId: string): Promise<void> =>
    isBrowserDevPreview()
      ? Promise.resolve()
      : invoke<void>("delete_session_bookmark_cmd", { bookmarkId }),

  createInstantReplayClip: (
    channelId: string,
    windowSecs: number
  ): Promise<RecordingEntry> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          ...getMockRecordings()[0],
          id: `mock-replay-${Date.now()}`,
          channelId,
          fileName: `replay_${windowSecs}s_demo.mp4`,
          durationSecs: windowSecs,
          isEdited: true,
        })
      : invoke<RecordingEntry>("create_instant_replay_clip_cmd", {
          channelId,
          windowSecs,
        }),

  // Phase 4: Global Boss Key & App PIN Lock
  updateBossKey: (enabled: boolean, shortcut: string): Promise<AppSettings> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          ...getMockState().settings,
          bossKeyEnabled: enabled,
          bossKeyShortcut: shortcut,
        })
      : invoke<AppSettings>("update_boss_key_cmd", { enabled, shortcut }),

  setAppPin: (
    currentPin: string | null,
    newPin: string,
    idleLockMinutes: number,
    lockOnBossKey: boolean
  ): Promise<AppSettings> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          ...getMockState().settings,
          appPinEnabled: true,
          pinIdleLockMinutes: idleLockMinutes,
          pinLockOnBossKey: lockOnBossKey,
        })
      : invoke<AppSettings>("set_app_pin_cmd", {
          currentPin,
          newPin,
          idleLockMinutes,
          lockOnBossKey,
        }),

  disableAppPin: (currentPin: string): Promise<AppSettings> =>
    isBrowserDevPreview()
      ? Promise.resolve({
          ...getMockState().settings,
          appPinEnabled: false,
        })
      : invoke<AppSettings>("disable_app_pin_cmd", { currentPin }),

  verifyAppPin: (pin: string): Promise<boolean> =>
    isBrowserDevPreview()
      ? Promise.resolve(true)
      : invoke<boolean>("verify_app_pin_cmd", { pin }),

  triggerBossKey: (): Promise<void> =>
    isBrowserDevPreview()
      ? Promise.resolve()
      : invoke<void>("trigger_boss_key_cmd"),

  onBossKeyTriggered: (
    cb: (payload: { hidden: boolean; lockPin: boolean }) => void
  ): Promise<UnlistenFn> =>
    isBrowserDevPreview()
      ? Promise.resolve(() => {})
      : listen<{ hidden: boolean; lockPin: boolean }>("boss-key-triggered", (e) =>
          cb(e.payload)
        ),

  setAppLocked: (locked: boolean): Promise<void> =>
    isBrowserDevPreview()
      ? Promise.resolve()
      : invoke<void>("set_app_locked", { locked }),

  setActiveEditorMediaPaths: (paths: string[]): Promise<void> =>
    isBrowserDevPreview()
      ? Promise.resolve()
      : invoke<void>("set_active_editor_media_paths", { paths }),
};
