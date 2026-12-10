import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import {
  createMockChannel,
  getMockEditorMedia,
  getMockPlatforms,
  getMockRecordings,
  getMockState,
  isBrowserDevPreview,
} from "./devMock";
import type {
  AppSettings,
  AppStateSnapshot,
  BulkAddResult,
  Channel,
  EditorExportProgress,
  EditorExportRequest,
  EditorExportResult,
  EditorImageInfo,
  EditorMediaInfo,
  EnginePreference,
  EngineStatus,
  PlatformSpec,
  RecordMode,
  RecordingEntry,
  ResolutionCap,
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

  checkChannelNow: (id: string) => invoke<void>("check_channel_now", { id }),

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

  probeAndRegisterEditorMedia: async (filePath: string) =>
    isBrowserDevPreview()
      ? getMockEditorMedia(filePath)
      : invoke<EditorMediaInfo>("probe_and_register_editor_media", { filePath }),

  registerEditorImage: (filePath: string) =>
    invoke<EditorImageInfo>("register_editor_image", { filePath }),

  exportEditedVideo: (request: EditorExportRequest) =>
    invoke<EditorExportResult>("export_edited_video", { request }),

  cancelEditorExport: () => invoke<void>("cancel_editor_export"),

  openPathInFolder: (filePath: string) =>
    invoke<void>("open_path_in_folder", { filePath }),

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
};
