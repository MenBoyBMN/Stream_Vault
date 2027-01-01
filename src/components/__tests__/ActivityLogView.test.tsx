import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ActivityLogEntry,
  ActivityLogSummary,
  Channel,
  EngineStatus,
  SystemHealthReport,
} from "../../types";

const mockEntries: ActivityLogEntry[] = [
  {
    id: 204,
    ts: "2026-12-18T11:05:00.123Z",
    level: "error",
    category: "finalize",
    stage: "finalize_fail",
    summary: "Đóng gói MP4 thất bại: moov atom not found",
    channelId: "ch-1",
    channelName: "shroud",
    platform: "twitch",
    sessionId: "sess-42",
    jobId: null,
    errorCode: "FINALIZE_FAIL",
    exitCode: 1,
    durationMs: 1250,
    command: "ffmpeg -y -i playlist.m3u8 out.mp4",
    details: "Invalid data found when processing input",
  },
  {
    id: 203,
    ts: "2026-12-18T11:02:00.000Z",
    level: "info",
    category: "system",
    stage: "general",
    summary: "Tool 'yt-dlp' ready",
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
  {
    id: 202,
    ts: "2026-12-18T11:01:55.000Z",
    level: "info",
    category: "system",
    stage: "general",
    summary: "Tool 'yt-dlp' ready",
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

const mockSummary: ActivityLogSummary = {
  totalEntries: 3,
  errorCount24h: 1,
  warnCount24h: 0,
  latestErrorId: 204,
  debugMode: false,
  categoryCounts: [
    { category: "signal", total: 0, errors: 0, warns: 0 },
    { category: "recording", total: 0, errors: 0, warns: 0 },
    { category: "finalize", total: 1, errors: 1, warns: 0 },
    { category: "editor", total: 0, errors: 0, warns: 0 },
    { category: "library", total: 0, errors: 0, warns: 0 },
    { category: "system", total: 2, errors: 0, warns: 0 },
  ],
  issueClusters: [
    {
      category: "finalize",
      stage: "finalize_fail",
      errorCode: "FINALIZE_FAIL",
      latestLevel: "error",
      count: 3,
      latestTs: "2026-12-18T11:05:00.123Z",
      latestEntryId: 204,
      sampleSummary: "Đóng gói MP4 thất bại: moov atom not found",
      affectedChannels: ["shroud"],
      sampleChannelId: "ch-1",
      samplePlatform: "twitch",
      sampleDetails: "Invalid data found when processing input",
      sampleSessionId: "sess-42",
      sampleJobId: null,
    },
  ],
  activeRecordings: 1,
  finalizingSessions: 0,
  pendingApprovals: 0,
  activeExportJobs: 0,
  globalMonitoringPaused: false,
};

const mockHealthReport: SystemHealthReport = {
  checkedAt: "2026-12-18T11:06:00.000Z",
  overallStatus: "warn",
  orphanedSessionCount: 2,
  issueChannelCount: 1,
  items: [
    {
      id: "tools",
      title: "Công cụ ghi hình (FFmpeg / yt-dlp)",
      status: "ok",
      summary: "FFmpeg 7.1 • yt-dlp 2026.12.01",
      detail: null,
      fixActionId: null,
      fixLabel: null,
      settingsCategory: "engines",
      affectedPlatform: null,
      affectedChannelId: null,
    },
    {
      id: "orphaned_sessions",
      title: "Phiên ghi hình tạm (.ts) chưa đóng gói",
      status: "warn",
      summary: "Phát hiện 2 phiên tạm chưa được ghép thành MP4.",
      detail: null,
      fixActionId: "recover_orphaned_sessions",
      fixLabel: "Khôi phục 2 phiên",
      settingsCategory: null,
      affectedPlatform: null,
      affectedChannelId: null,
    },
  ],
};

const queryActivityLogsMock = vi.fn(async (_filter?: unknown) => ({
  entries: mockEntries,
  totalMatched: mockEntries.length,
  hasMore: false,
  debugMode: false,
}));
const getActivityLogSummaryMock = vi.fn(async (_hours?: unknown) => mockSummary);
const getActivityLogTraceMock = vi.fn(
  async (_sessionId?: unknown, _jobId?: unknown) => [...mockEntries].reverse()
);
const setActivityLogDebugModeMock = vi.fn(async (enabled: boolean) => enabled);
const clearActivityLogsMock = vi.fn(async (_cat?: unknown) => 3);
const exportActivityLogsToFileMock = vi.fn(async (req: { filePath: string }) => ({
  filePath: req.filePath,
  exportedCount: 3,
  fileSizeBytes: 2048,
}));
const runSystemHealthCheckMock = vi.fn(async () => mockHealthReport);
const recoverOrphanedSessionsMock = vi.fn(async () => 2);
const setAutoSelfHealMock = vi.fn(async (enabled: boolean) => ({
  autoSelfHealEnabled: enabled,
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  save: vi.fn(async () => "C:\\temp\\diagnostic.md"),
  open: vi.fn(async () => null),
}));

vi.mock("../../lib/api", () => ({
  api: {
    queryActivityLogs: (filter?: unknown) => queryActivityLogsMock(filter),
    getActivityLogSummary: (hours?: unknown) => getActivityLogSummaryMock(hours),
    getActivityLogTrace: (sessionId?: unknown, jobId?: unknown) =>
      getActivityLogTraceMock(sessionId, jobId),
    setActivityLogDebugMode: (enabled: boolean) =>
      setActivityLogDebugModeMock(enabled),
    clearActivityLogs: (cat?: unknown) => clearActivityLogsMock(cat),
    exportActivityLogsToFile: (req: { filePath: string }) =>
      exportActivityLogsToFileMock(req),
    runSystemHealthCheck: () => runSystemHealthCheckMock(),
    recoverOrphanedSessions: () => recoverOrphanedSessionsMock(),
    setAutoSelfHeal: (enabled: boolean) => setAutoSelfHealMock(enabled),
    onActivityLogBatch: vi.fn(async () => () => {}),
    openLogsFolder: vi.fn(async () => {}),
    openPathInFolder: vi.fn(async () => {}),
  },
}));

import { ActivityLogView } from "../ActivityLogView";
import { Sidebar } from "../Sidebar";

const sampleChannels: Channel[] = [
  {
    id: "ch-1",
    url: "https://twitch.tv/shroud",
    platform: "twitch",
    streamerSlug: "shroud",
    displayName: "shroud",
    enabled: true,
    resolutionOverride: null,
    engineOverride: null,
    recordModeOverride: null,
    status: "error",
    statusDetail: "Đóng gói MP4 lỗi",
    activeSessionId: null,
    currentPart: 1,
    recordingStartedAt: null,
    liveDetectedAt: null,
    recordedBytes: 0,
    recordedDurationSecs: 0,
    resolvedResolution: null,
    graceUntil: null,
    lastCheckedAt: null,
    createdAt: "2026-12-18T10:00:00Z",
    avatarImages: [],
    screenshotEnabledOverride: null,
    screenshotIntervalOverride: null,
    lastScreenshotAt: null,
    isStarred: false,
    lastLiveAt: null,
  },
];

const sampleEngineStatus: EngineStatus = {
  ffmpegAvailable: true,
  ffmpegPath: "ffmpeg.exe",
  ffmpegVersion: "7.1",
  ytdlpAvailable: true,
  ytdlpPath: "yt-dlp.exe",
  ytdlpVersion: "2026.12.01",
  streamlinkAvailable: false,
  streamlinkPath: null,
  streamlinkVersion: null,
  diskFreeBytes: 100 * 1024 * 1024 * 1024,
  diskTotalBytes: 500 * 1024 * 1024 * 1024,
  saveDirUsedBytes: 10 * 1024 * 1024 * 1024,
};

describe("Sidebar navigation order and redesigned ActivityLogView", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("places Nhật ký strictly between Chỉnh sửa and Cài đặt with unread error badge", () => {
    render(
      <Sidebar
        activeTab="channels"
        onSelectTab={vi.fn()}
        recordingCount={0}
        pendingApprovalCount={0}
        channelCount={42}
        recordingLibraryCount={3}
        unreadLogErrorCount={7}
        globalPaused={false}
        onToggleGlobalPause={vi.fn()}
        engineStatus={sampleEngineStatus}
        systemPerf={null}
        maxFolderSizeGb={0}
        discreetMode={true}
      />
    );

    const nav = screen.getByRole("navigation", { name: "Điều hướng chính" });
    const buttons = Array.from(nav.querySelectorAll("button"));
    const labels = buttons.map((b) => b.textContent ?? "");

    const editorIdx = labels.findIndex((t) => t.includes("Chỉnh sửa"));
    const logsIdx = labels.findIndex((t) => t.includes("Nhật ký"));
    const settingsIdx = labels.findIndex((t) => t.includes("Cài đặt"));

    expect(editorIdx).toBeGreaterThan(-1);
    expect(logsIdx).toBe(editorIdx + 1);
    expect(settingsIdx).toBe(logsIdx + 1);
    expect(labels[logsIdx]).toContain("7");
  });

  it("defaults to Sự cố & Sửa lỗi, runs health check, deduplicates events, expands raw details, traces session, and exports logs", async () => {
    render(
      <ActivityLogView
        channels={sampleChannels}
        navigationTarget={null}
        onConsumeNavigationTarget={vi.fn()}
      />
    );

    // Default tab is Sự cố & Sửa lỗi with human-readable diagnosis & 1-click fix button
    await waitFor(() => {
      expect(screen.getAllByText(/Lỗi đóng gói MP4/).length).toBeGreaterThan(0);
    });
    expect(screen.getByText("3 lần")).toBeTruthy();

    // Run 1-click recovery directly from cluster diagnosis card
    fireEvent.click(
      screen.getByRole("button", { name: /Khôi phục phiên \.ts mồ côi/i })
    );
    await waitFor(() => {
      expect(recoverOrphanedSessionsMock).toHaveBeenCalledTimes(1);
    });

    // Run System Health Check
    fireEvent.click(screen.getByRole("button", { name: /Quét sức khỏe/i }));
    await waitFor(() => {
      expect(runSystemHealthCheckMock).toHaveBeenCalledTimes(1);
      expect(screen.getByText(/Kết quả quét sức khỏe hệ thống/i)).toBeTruthy();
      expect(screen.getByText("Khôi phục 2 phiên")).toBeTruthy();
    });

    // Toggle Self-Healing switch
    fireEvent.click(screen.getByRole("switch"));
    await waitFor(() => {
      expect(setAutoSelfHealMock).toHaveBeenCalledWith(false);
    });

    // Switch to Luồng sự kiện tab
    fireEvent.click(screen.getByRole("button", { name: /Luồng sự kiện/i }));
    await waitFor(() => {
      expect(screen.getByText("×2")).toBeTruthy();
    });

    // Raw stderr & command are collapsed by default
    expect(
      screen.queryByText(/Invalid data found when processing input/)
    ).toBeNull();

    // Expand technical details accordion
    fireEvent.click(
      screen.getByRole("button", {
        name: /Chi tiết kỹ thuật \(Lệnh chạy & Stderr gốc\)/i,
      })
    );
    expect(
      screen.getByText(/Invalid data found when processing input/)
    ).toBeTruthy();
    expect(screen.getByText(/ffmpeg -y -i playlist\.m3u8 out\.mp4/)).toBeTruthy();

    // Trigger session trace modal
    fireEvent.click(
      screen.getByRole("button", { name: /Xem toàn bộ chuỗi phiên này/i })
    );
    await waitFor(() => {
      expect(getActivityLogTraceMock).toHaveBeenCalledWith("sess-42", null);
    });
    fireEvent.click(screen.getByRole("button", { name: "Đóng truy vết" }));

    // Open Export modal and export with privacy masking enabled
    fireEvent.click(screen.getByRole("button", { name: /Xuất file log/i }));
    const maskCheckbox = screen.getByLabelText(
      /Ẩn tên kênh & đường dẫn máy/i
    ) as HTMLInputElement;
    fireEvent.click(maskCheckbox);
    expect(maskCheckbox.checked).toBe(true);

    fireEvent.click(screen.getByRole("button", { name: /Chọn nơi lưu & Xuất/i }));
    await waitFor(() => {
      expect(exportActivityLogsToFileMock).toHaveBeenCalledWith(
        expect.objectContaining({
          filePath: "C:\\temp\\diagnostic.md",
          format: "markdown",
          maskIdentity: true,
        })
      );
    });
  });
});
