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
  mockDeleteChannelsBulk,
  mockDeleteNote,
  mockDeleteRecordingsBulk,
  mockEnqueueEditorExport,
  mockExecuteFullUninstall,
  mockExportActivityLogsToFile,
  mockExportChannelsBundle,
  mockImportChannelsBundle,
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
  EditorAnalysisProgress,
  EditorExportProgress,
  EditorExportQueueJob,
  EditorExportRequest,
  EditorExportResult,
  EditorImageInfo,
  EditorMediaInfo,
  EditorProxyInfo,
  VideoAnalysisResult,
  EnginePreference,
  EngineStatus,
  ExportActivityLogsRequest,
  ExportActivityLogsResult,
  ImportPreviewItem,
  JunkScanReport,
  LogCategory,
  NetworkDiagnosticReport,
  PlatformSpec,
  QuickNote,
  RecordMode,
  RecordingEntry,
  RefreshAllResult,
  ResolutionCap,
  SaveQuickNoteRequest,
  SharedChannelGroup,
  UninstallLaunchResult,
  UninstallPreviewReport,
} from "../types";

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
      : `http://127.0.0.1:${previewPort}/channel-images/${encodeURIComponent(channelId)}/${encodeURIComponent(imageName)}`,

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

  refreshEngineStatus: () => invoke<EngineStatus>("refresh_engine_status"),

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
};
