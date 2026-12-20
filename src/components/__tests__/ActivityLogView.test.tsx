import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ActivityLogEntry,
  ActivityLogSummary,
  Channel,
  EngineStatus,
} from "../../types";

const mockEntries: ActivityLogEntry[] = [
  {
    id: 202,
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
    id: 201,
    ts: "2026-12-18T11:01:00.000Z",
    level: "info",
    category: "signal",
    stage: "live_detected",
    summary: "Phát hiện kênh đang live (1080p)",
    channelId: "ch-1",
    channelName: "shroud",
    platform: "twitch",
    sessionId: "sess-42",
    jobId: null,
    errorCode: null,
    exitCode: null,
    durationMs: 420,
    command: null,
    details: null,
  },
];

const mockSummary: ActivityLogSummary = {
  totalEntries: 2,
  errorCount24h: 1,
  warnCount24h: 0,
  latestErrorId: 202,
  debugMode: false,
  categoryCounts: [
    { category: "signal", total: 1, errors: 0, warns: 0 },
    { category: "recording", total: 0, errors: 0, warns: 0 },
    { category: "finalize", total: 1, errors: 1, warns: 0 },
    { category: "editor", total: 0, errors: 0, warns: 0 },
    { category: "library", total: 0, errors: 0, warns: 0 },
    { category: "system", total: 0, errors: 0, warns: 0 },
  ],
  issueClusters: [
    {
      category: "finalize",
      stage: "finalize_fail",
      errorCode: "FINALIZE_FAIL",
      count: 3,
      latestTs: "2026-12-18T11:05:00.123Z",
      latestEntryId: 202,
      sampleSummary: "Đóng gói MP4 thất bại: moov atom not found",
      affectedChannels: ["shroud"],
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
const clearActivityLogsMock = vi.fn(async (_cat?: unknown) => 2);
const exportActivityLogsToFileMock = vi.fn(async (req: { filePath: string }) => ({
  filePath: req.filePath,
  exportedCount: 2,
  fileSizeBytes: 2048,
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

describe("Sidebar navigation order and ActivityLogView", () => {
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

  it("renders 6 stream tabs, inspects entry details, traces session, groups issues, and opens export modal", async () => {
    render(
      <ActivityLogView
        channels={sampleChannels}
        navigationTarget={null}
        onConsumeNavigationTarget={vi.fn()}
      />
    );

    await waitFor(() => {
      expect(
        screen.getAllByText(/Đóng gói MP4 thất bại: moov atom not found/).length
      ).toBeGreaterThan(0);
    });

    // Verify all 6 stream category tabs exist
    expect(screen.getByRole("button", { name: /Tất cả luồng/i })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Nhận tín hiệu/i })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Ghi hình/i })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Tạo MP4 & Khôi phục/i })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Chỉnh sửa & Xuất/i })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Thư viện & Bảo trì/i })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Hệ thống & Công cụ/i })).toBeTruthy();

    // Detail inspector displays stderr and sanitized command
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

    // Switch to Grouped Issue Clusters tab
    fireEvent.click(screen.getByRole("button", { name: /Tổng hợp sự cố/i }));
    await waitFor(() => {
      expect(screen.getByText("3 lần")).toBeTruthy();
    });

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
