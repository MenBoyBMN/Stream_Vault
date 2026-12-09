import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  AppStateSnapshot,
  BulkAddResult,
  Channel,
  EnginePreference,
  EngineStatus,
  PlatformSpec,
  RecordingEntry,
  ResolutionCap,
} from "../types";

export const api = {
  getAppState: () => invoke<AppStateSnapshot>("get_app_state"),

  getSupportedPlatforms: () => invoke<PlatformSpec[]>("get_supported_platforms"),

  addChannel: (
    url: string,
    displayName?: string | null,
    resolutionOverride?: ResolutionCap | null,
    engineOverride?: EnginePreference | null
  ) =>
    invoke<Channel>("add_channel", {
      url,
      displayName: displayName || null,
      resolutionOverride: resolutionOverride || null,
      engineOverride: engineOverride || null,
    }),

  addChannelsBulk: (
    urls: string[],
    resolutionOverride?: ResolutionCap | null,
    engineOverride?: EnginePreference | null
  ) =>
    invoke<BulkAddResult>("add_channels_bulk", {
      urls,
      resolutionOverride: resolutionOverride || null,
      engineOverride: engineOverride || null,
    }),

  updateChannel: (
    id: string,
    displayName: string | null,
    resolutionOverride: ResolutionCap | null,
    engineOverride: EnginePreference | null,
    enabled: boolean
  ) =>
    invoke<Channel>("update_channel", {
      id,
      displayName,
      resolutionOverride,
      engineOverride,
      enabled,
    }),

  deleteChannel: (id: string) => invoke<void>("delete_channel", { id }),

  checkChannelNow: (id: string) => invoke<void>("check_channel_now", { id }),

  stopChannelRecording: (id: string) =>
    invoke<void>("stop_channel_recording", { id }),

  resumeChannelRecording: (id: string) =>
    invoke<void>("resume_channel_recording", { id }),

  listRecordings: () => invoke<RecordingEntry[]>("list_recordings"),

  deleteRecording: (id: string, deleteFile: boolean) =>
    invoke<void>("delete_recording", { id, deleteFile }),

  openRecordingInFolder: (id: string) =>
    invoke<void>("open_recording_in_folder", { id }),

  updateSettings: (settings: AppSettings) =>
    invoke<AppSettings>("update_settings", { settings }),

  toggleGlobalMonitoring: (paused: boolean) =>
    invoke<void>("toggle_global_monitoring", { paused }),

  refreshEngineStatus: () => invoke<EngineStatus>("refresh_engine_status"),

  downloadOrUpdateYtdlp: () =>
    invoke<string>("download_or_update_ytdlp_cmd"),

  onStateUpdated: (cb: (snap: AppStateSnapshot) => void): Promise<UnlistenFn> =>
    listen<AppStateSnapshot>("state-updated", (e) => cb(e.payload)),

  onRecordingsUpdated: (
    cb: (list: RecordingEntry[]) => void
  ): Promise<UnlistenFn> =>
    listen<RecordingEntry[]>("recordings-updated", (e) => cb(e.payload)),
};
