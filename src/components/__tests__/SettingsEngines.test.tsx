import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppSettings, EngineStatus, Platform } from "../../types";
import type { AppUpdaterState } from "../../hooks/useAppUpdater";

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(async () => null),
  save: vi.fn(async () => null),
}));

vi.mock("../../lib/api", () => ({
  api: {
    scanSystemJunk: vi.fn(async () => ({
      scannedAt: "2026-12-28T10:00:00Z",
      categories: [],
      totalBytes: 0,
      totalFiles: 0,
      activeRecordingsSkipped: 0,
      activeExportSkipped: false,
    })),
    cleanSystemJunk: vi.fn(),
    diagnoseAdultNetwork: vi.fn(),
    openLogsFolder: vi.fn(),
    previewFilenameTemplate: vi.fn(async () => "D:\\Videos\\StreamVault\\twitch\\demo\\2026-12-30.mp4"),
    previewAutoPrune: vi.fn(async () => ({
      currentBytes: 0,
      maxBytes: 0,
      targetBytes: 0,
      wouldDeleteCount: 0,
      wouldFreeBytes: 0,
      protectedCount: 0,
      candidates: [],
    })),
  },
}));

import { SettingsView } from "../SettingsView";

const baseSettings: AppSettings = {
  saveDir: "D:\\Videos\\StreamVault",
  defaultResolution: "1080p",
  pollIntervalSecs: 45,
  gracePeriodSecs: 240,
  maxConcurrentRecordings: 5,
  minFreeDiskGb: 5,
  maxFolderSizeGb: 0,
  minimizeToTray: true,
  discreetMode: true,
  ghostMode: false,
  autoStart: false,
  globalMonitoringPaused: false,
  defaultRecordMode: "askApproval",
  alertMaskDetails: false,
  alertSoundEnabled: false,
  liveScreenshotEnabled: true,
  liveScreenshotIntervalSecs: 15,
  autoCleanupJunk: true,
  autoCheckUpdates: true,
  skippedUpdateVersion: null,
  autoUpdateTools: true,
  lastToolsUpdateCheckAt: "2026-12-28T09:00:00Z",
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
  platforms: {} as Record<Platform, AppSettings["platforms"][Platform]>,
};

const baseEngineStatus: EngineStatus = {
  ffmpegAvailable: true,
  ffmpegPath: "C:\\Users\\ASUS\\AppData\\Roaming\\com.streamvault.desktop\\tools\\ffmpeg.exe",
  ffmpegVersion: "ffmpeg version 8.0.1-essentials_build-www.gyan.dev",
  ffmpegShortVersion: "8.0.1",
  ffmpegManaged: true,
  ffprobeAvailable: true,
  ytdlpAvailable: true,
  ytdlpPath: "C:\\Users\\ASUS\\AppData\\Roaming\\com.streamvault.desktop\\tools\\yt-dlp.exe",
  ytdlpVersion: "2026.12.12",
  ytdlpManaged: true,
  streamlinkAvailable: false,
  streamlinkPath: null,
  streamlinkVersion: null,
  diskFreeBytes: 100 * 1024 * 1024 * 1024,
  diskTotalBytes: 500 * 1024 * 1024 * 1024,
  saveDirUsedBytes: 10 * 1024 * 1024 * 1024,
  toolAutoUpdate: {
    phase: "idle",
    message: null,
    lastCheckedAt: "2026-12-28T09:00:00Z",
    lastUpdatedAt: null,
    ytdlpLatestVersion: "2026.12.12",
    ffmpegLatestVersion: "8.0.1",
  },
};

const mockUpdater: AppUpdaterState = {
  currentVersion: "0.1.16",
  status: "idle",
  availableUpdate: null,
  downloadProgress: { downloadedBytes: 0, totalBytes: null, percent: null },
  lastCheckedAt: null,
  errorMessage: null,
  modalOpen: false,
  activeWorkWarning: null,
  checkForUpdates: vi.fn(async () => {}),
  startUpdate: vi.fn(async () => {}),
  deferUpdate: vi.fn(),
  skipCurrentUpdate: vi.fn(async () => {}),
  openUpdateModal: vi.fn(),
  dismissActiveWorkWarning: vi.fn(),
};

describe("SettingsView engines auto-update UI", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  afterEach(() => {
    cleanup();
  });

  it("renders FFmpeg short version badge and last check time", () => {
    render(
      <SettingsView
        settings={baseSettings}
        engineStatus={baseEngineStatus}
        supportedPlatforms={[]}
        initialCategory="engines"
        onSaveSettings={vi.fn(async () => {})}
        onToggleAutoStart={vi.fn(async () => {})}
        onRefreshEngine={vi.fn(async () => baseEngineStatus)}
        onDownloadYtdlp={vi.fn(async () => "2026.12.12")}
        onDownloadFfmpeg={vi.fn(async () => "8.0.1")}
        updater={mockUpdater}
      />
    );

    expect(screen.getByText("8.0.1")).toBeTruthy();
    expect(screen.queryByText("Sẵn sàng")).toBeNull();
    expect(screen.getByText(/Kiểm tra gần nhất:/)).toBeTruthy();
  });

  it("toggles autoUpdateTools and persists via onSaveSettings", async () => {
    const onSaveSettings = vi.fn(async () => {});
    render(
      <SettingsView
        settings={baseSettings}
        engineStatus={baseEngineStatus}
        supportedPlatforms={[]}
        initialCategory="engines"
        onSaveSettings={onSaveSettings}
        onToggleAutoStart={vi.fn(async () => {})}
        onRefreshEngine={vi.fn(async () => baseEngineStatus)}
        onDownloadYtdlp={vi.fn(async () => "2026.12.12")}
        onDownloadFfmpeg={vi.fn(async () => "8.0.1")}
        updater={mockUpdater}
      />
    );

    const toggle = screen.getByRole("switch", {
      name: "Tự động cập nhật yt-dlp và FFmpeg",
    });
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    fireEvent.click(toggle);

    await waitFor(() => {
      expect(onSaveSettings).toHaveBeenCalledWith(
        expect.objectContaining({ autoUpdateTools: false })
      );
    });
  });

  it("triggers remote update check when clicking Kiểm tra lại", async () => {
    const onRefreshEngine = vi.fn(async () => baseEngineStatus);
    render(
      <SettingsView
        settings={baseSettings}
        engineStatus={baseEngineStatus}
        supportedPlatforms={[]}
        initialCategory="engines"
        onSaveSettings={vi.fn(async () => {})}
        onToggleAutoStart={vi.fn(async () => {})}
        onRefreshEngine={onRefreshEngine}
        onDownloadYtdlp={vi.fn(async () => "2026.12.12")}
        onDownloadFfmpeg={vi.fn(async () => "8.0.1")}
        updater={mockUpdater}
      />
    );

    fireEvent.click(screen.getByRole("button", { name: /Kiểm tra lại/ }));
    await waitFor(() => {
      expect(onRefreshEngine).toHaveBeenCalledWith(true);
    });
  });

  it("shows live updating status and disables manual button for updatingYtdlp", () => {
    const updatingStatus: EngineStatus = {
      ...baseEngineStatus,
      toolAutoUpdate: {
        phase: "updatingYtdlp",
        message: "Đang tự động cập nhật yt-dlp (2026.12.12 → 2026.12.25)...",
        lastCheckedAt: "2026-12-28T09:00:00Z",
        lastUpdatedAt: null,
        ytdlpLatestVersion: "2026.12.25",
        ffmpegLatestVersion: "8.0.1",
      },
    };

    render(
      <SettingsView
        settings={baseSettings}
        engineStatus={updatingStatus}
        supportedPlatforms={[]}
        initialCategory="engines"
        onSaveSettings={vi.fn(async () => {})}
        onToggleAutoStart={vi.fn(async () => {})}
        onRefreshEngine={vi.fn(async () => updatingStatus)}
        onDownloadYtdlp={vi.fn(async () => "2026.12.25")}
        onDownloadFfmpeg={vi.fn(async () => "8.0.1")}
        updater={mockUpdater}
      />
    );

    expect(
      screen.getByText("Đang tự động cập nhật yt-dlp (2026.12.12 → 2026.12.25)...")
    ).toBeTruthy();
    const updatingBtn = screen.getByRole("button", { name: "Đang cập nhật..." }) as HTMLButtonElement;
    expect(updatingBtn.disabled).toBe(true);
  });

  it("shows deferredBusy message when updates wait for idle state", () => {
    const deferredStatus: EngineStatus = {
      ...baseEngineStatus,
      toolAutoUpdate: {
        phase: "deferredBusy",
        message: "Có bản mới — đang chờ rảnh để cập nhật (đang ghi hình livestream)",
        lastCheckedAt: "2026-12-28T09:00:00Z",
        lastUpdatedAt: null,
        ytdlpLatestVersion: "2026.12.25",
        ffmpegLatestVersion: "8.0.1",
      },
    };

    render(
      <SettingsView
        settings={baseSettings}
        engineStatus={deferredStatus}
        supportedPlatforms={[]}
        initialCategory="engines"
        onSaveSettings={vi.fn(async () => {})}
        onToggleAutoStart={vi.fn(async () => {})}
        onRefreshEngine={vi.fn(async () => deferredStatus)}
        onDownloadYtdlp={vi.fn(async () => "2026.12.25")}
        onDownloadFfmpeg={vi.fn(async () => "8.0.1")}
        updater={mockUpdater}
      />
    );

    expect(
      screen.getByText("Có bản mới — đang chờ rảnh để cập nhật (đang ghi hình livestream)")
    ).toBeTruthy();
  });

  it("auto-saves draft changes without a sticky save button", async () => {
    const onSaveSettings = vi.fn(async () => {});
    render(
      <SettingsView
        settings={baseSettings}
        engineStatus={baseEngineStatus}
        supportedPlatforms={[]}
        initialCategory="recording"
        onSaveSettings={onSaveSettings}
        onToggleAutoStart={vi.fn(async () => {})}
        onRefreshEngine={vi.fn(async () => baseEngineStatus)}
        onDownloadYtdlp={vi.fn(async () => "2026.12.12")}
        onDownloadFfmpeg={vi.fn(async () => "8.0.1")}
        updater={mockUpdater}
      />
    );

    const resSelect = screen.getByDisplayValue("Tối đa 1080p");
    fireEvent.change(resSelect, { target: { value: "720p" } });

    expect(screen.queryByRole("button", { name: "Lưu thay đổi" })).toBeNull();
    expect(screen.getByText("Đang lưu...")).toBeTruthy();

    await waitFor(
      () => {
        expect(onSaveSettings).toHaveBeenCalledWith(
          expect.objectContaining({ defaultResolution: "720p" })
        );
      },
      { timeout: 2000 }
    );
    expect(screen.getByText("Đã tự động lưu")).toBeTruthy();
  });
});
