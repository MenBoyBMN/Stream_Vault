import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { LibraryView } from "../LibraryView";
import { StorageAutomationSection } from "../settings/StorageAutomationSection";
import {
  DEFAULT_NOTIFICATION_SETTINGS,
  NotificationSettingsSection,
} from "../settings/NotificationSettingsSection";
import { api } from "../../lib/api";
import type { AppSettings, RecordingEntry } from "../../types";

function makeRecording(overrides: Partial<RecordingEntry> = {}): RecordingEntry {
  return {
    id: "r1",
    channelId: "c1",
    channelName: "StreamerA",
    platform: "twitch",
    streamerSlug: "streamera",
    filePath: "D:\\Rec\\twitch\\StreamerA\\2026-12-28_p1.mp4",
    fileName: "2026-12-28_p1.mp4",
    partNumber: 1,
    durationSecs: 180,
    fileSizeBytes: 1024 * 1024 * 50,
    resolution: "1080p",
    startedAt: "2026-12-28T10:00:00Z",
    endedAt: "2026-12-28T10:03:00Z",
    isEdited: false,
    isExternal: false,
    isPinned: false,
    streamTitle: "Leo rank dem khuya",
    ...overrides,
  };
}

function makeSettings(overrides: Partial<AppSettings> = {}): AppSettings {
  return {
    saveDir: "D:\\Rec",
    defaultResolution: "1080p",
    pollIntervalSecs: 45,
    gracePeriodSecs: 240,
    maxConcurrentRecordings: 5,
    minFreeDiskGb: 5,
    maxFolderSizeGb: 100,
    folderLayoutPreset: "platformChannel",
    filenameTemplate: "{date}_{time}_p{part}",
    autoSplitMaxMinutes: 0,
    autoSplitMaxMb: 0,
    autoPruneEnabled: false,
    autoPruneTargetPercent: 90,
    autoPruneMaxAgeDays: 0,
    notifications: DEFAULT_NOTIFICATION_SETTINGS,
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
    lastToolsUpdateCheckAt: null,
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
    platforms: {} as AppSettings["platforms"],
    ...overrides,
  };
}

describe("Package A UI automation components", () => {
  it("supports LibraryView pin toggle, pinned filter tab, and streamTitle search", () => {
    const onTogglePin = vi.fn();
    const recs = [
      makeRecording({ id: "r1", channelName: "Alpha", isPinned: true, streamTitle: "Special Event" }),
      makeRecording({ id: "r2", channelName: "Beta", isPinned: false, streamTitle: "Normal Stream" }),
    ];

    render(
      <LibraryView
        recordings={recs}
        previewPort={0}
        saveDir="D:\\Rec"
        discreetMode={true}
        onRefresh={vi.fn()}
        onOpenFolder={vi.fn()}
        onEdit={vi.fn()}
        onTogglePin={onTogglePin}
        onDelete={vi.fn()}
      />
    );

    expect(screen.getByText("Special Event")).toBeTruthy();
    expect(screen.getByText("Normal Stream")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Đã ghim/i }));
    expect(screen.getByText("Special Event")).toBeTruthy();
    expect(screen.queryByText("Normal Stream")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /Bỏ ghim video/i }));
    expect(onTogglePin).toHaveBeenCalledWith(recs[0], false);
  });

  it("renders StorageAutomationSection template preview, Auto-Split presets, and Auto-Prune stats", async () => {
    vi.spyOn(api, "previewFilenameTemplate").mockResolvedValue(
      "D:\\Rec\\twitch\\TenKenhMau\\2026-12-28_17-00-00_p1.mp4"
    );
    vi.spyOn(api, "previewAutoPrune").mockResolvedValue({
      eligibleCount: 3,
      eligibleBytes: 5 * 1024 * 1024 * 1024,
      protectedCount: 2,
      protectedBytes: 4 * 1024 * 1024 * 1024,
      starredEligibleCount: 1,
      currentUsedBytes: 9 * 1024 * 1024 * 1024,
      maxBytes: 100 * 1024 * 1024 * 1024,
      targetBytes: 90 * 1024 * 1024 * 1024,
    });

    let current = makeSettings();
    const onUpdateDraft = vi.fn((updater: (p: AppSettings) => AppSettings) => {
      current = updater(current);
    });

    render(
      <StorageAutomationSection draft={current} onUpdateDraft={onUpdateDraft} />
    );

    await waitFor(() => {
      expect(
        screen.getByText("D:\\Rec\\twitch\\TenKenhMau\\2026-12-28_17-00-00_p1.mp4")
      ).toBeTruthy();
    });
    expect(screen.getByText(/3 video/i)).toBeTruthy();
    expect(screen.getByText(/1 từ kênh gắn sao/i)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "60 phút" }));
    expect(current.autoSplitMaxMinutes).toBe(60);
  });

  it("renders NotificationSettingsSection with safe adult snapshot default OFF and fires test button", async () => {
    const testSpy = vi
      .spyOn(api, "testNotificationChannel")
      .mockResolvedValue("Đã gửi tin nhắn kiểm tra tới Telegram.");

    const settings = makeSettings();
    render(
      <NotificationSettingsSection
        draft={settings}
        onUpdateDraft={vi.fn()}
      />
    );

    const normalSnapSwitch = screen.getByRole("switch", {
      name: "Đính kèm ảnh snapshot kênh phổ thông",
    });
    const adultSnapSwitch = screen.getByRole("switch", {
      name: "Đính kèm ảnh snapshot kênh nhạy cảm",
    });
    expect(normalSnapSwitch.getAttribute("aria-checked")).toBe("true");
    expect(adultSnapSwitch.getAttribute("aria-checked")).toBe("false");

    fireEvent.click(screen.getByRole("button", { name: /Gửi thử Telegram/i }));
    await waitFor(() => {
      expect(testSpy).toHaveBeenCalledWith("telegram", DEFAULT_NOTIFICATION_SETTINGS);
      expect(
        screen.getByText(/Đã gửi tin nhắn kiểm tra tới Telegram\./i)
      ).toBeTruthy();
      expect(screen.getByText(/nhớ bật công tắc/i)).toBeTruthy();
    });
  });

  it("shows amber notice when masking blocks preview photos and hides it when set to never", () => {
    const maskedSettings = makeSettings();
    maskedSettings.alertMaskDetails = true;
    const { rerender } = render(
      <NotificationSettingsSection
        draft={maskedSettings}
        onUpdateDraft={vi.fn()}
      />
    );
    expect(screen.getByRole("note").textContent).toContain("Che tên kênh");

    const unmaskedSettings = makeSettings();
    unmaskedSettings.alertMaskDetails = true;
    unmaskedSettings.notifications = {
      ...DEFAULT_NOTIFICATION_SETTINGS,
      privacy: {
        ...DEFAULT_NOTIFICATION_SETTINGS.privacy,
        maskDetails: false,
      },
    };
    rerender(
      <NotificationSettingsSection
        draft={unmaskedSettings}
        onUpdateDraft={vi.fn()}
      />
    );
    expect(screen.queryByRole("note")).toBeNull();
  });
});
