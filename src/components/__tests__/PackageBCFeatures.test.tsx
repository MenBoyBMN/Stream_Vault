import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Channel,
  CloudSyncSettings,
  CloudUploadJob,
  RecordingEntry,
  VodDownloadJob,
} from "../../types";

const verifyAppPinMock = vi.fn(async (pin: string) => pin === "2468");
const startQuickMergeMock = vi.fn(async (_req: unknown) => ({
  jobId: "merge-job-1",
  status: "done",
  percent: 100,
  statusText: "Đã ghép xong",
  outputFileName: "merged.mp4",
  itemCount: 2,
  totalDurationSecs: 120,
  totalSizeBytes: 2048,
  result: {
    recording: {
      id: "merged-1",
      fileName: "merged.mp4",
    } as RecordingEntry,
    deletedSourceCount: 0,
  },
  error: null,
  createdAt: "2026-12-28T00:00:00Z",
}));
const enqueueVodDownloadsMock = vi.fn(async (_urls: string[], _cap: string) => []);
const listVodDownloadQueueMock = vi.fn(async (): Promise<VodDownloadJob[]> => [
  {
    jobId: "vod-1",
    url: "https://youtube.com/watch?v=abc",
    title: "Demo VOD",
    resolutionCap: "1080p",
    status: "downloading",
    percent: 45,
    speedText: "5.2MiB/s",
    outputPath: null,
    recordingId: null,
    error: null,
    createdAt: "2026-12-28T00:00:00Z",
  },
]);
const addLiveBookmarkMock = vi.fn(async () => ({
  id: "bm-1",
  sessionId: "sess-1",
  recordingId: null,
  channelId: "ch-1",
  offsetSecs: 12,
  label: "Highlight 00:00:12",
  createdAt: "2026-12-28T00:00:00Z",
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(async () => "G:\\My Drive\\StreamVault"),
  save: vi.fn(async () => null),
}));

vi.mock("../../lib/api", () => ({
  api: {
    getRcloneStatus: vi.fn(async () => ({
      rcloneAvailable: false,
      rclonePath: null,
      rcloneVersion: null,
      gdriveConnected: false,
      remoteName: "gdrive",
      configPath: "AppData/rclone.conf",
    })),
    downloadRclone: vi.fn(async () => "rclone v1.68.0"),
    connectGdriveRclone: vi.fn(),
    disconnectGdriveRclone: vi.fn(),
    verifyAppPin: (pin: string) => verifyAppPinMock(pin),
    startQuickMerge: (req: unknown) => startQuickMergeMock(req),
    cancelQuickMerge: vi.fn(async () => null),
    clearQuickMergeStatus: vi.fn(async () => null),
    enqueueVodDownloads: (urls: string[], cap: string) =>
      enqueueVodDownloadsMock(urls, cap),
    listVodDownloadQueue: () => listVodDownloadQueueMock(),
    cancelVodDownloadJob: vi.fn(async () => []),
    clearFinishedVodDownloadJobs: vi.fn(async () => []),
    addLiveBookmark: () => addLiveBookmarkMock(),
    createInstantReplayClip: vi.fn(async () => ({ fileName: "replay.mp4" })),
    onBossKeyTriggered: vi.fn(async () => () => {}),
    getQuickMergeQueue: vi.fn(async () => ({
      activeJob: null,
      jobs: [],
      queuedCount: 0,
      pausedCount: 0,
    })),
    resumeQuickMergeQueue: vi.fn(async () => ({
      activeJob: null,
      jobs: [],
      queuedCount: 0,
      pausedCount: 0,
    })),
    listPendingLocalDeletes: vi.fn(async () => []),
    cancelPendingLocalDelete: vi.fn(async () => []),
    cancelAllPendingLocalDeletes: vi.fn(async () => []),
    onPendingLocalDeletesUpdated: vi.fn(async () => () => {}),
  },
}));

import { CloudSyncSettingsSection } from "../settings/CloudSyncSettingsSection";
import { CloudUploadQueueDrawer } from "../CloudUploadQueueDrawer";
import { PinLockOverlay } from "../PinLockOverlay";
import { QuickMergeModal } from "../QuickMergeModal";
import { VodDownloaderModal } from "../VodDownloaderModal";
import { MultiViewModal } from "../MultiViewModal";

const baseCloud: CloudSyncSettings = {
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
};

const sampleRecs: RecordingEntry[] = [
  {
    id: "r1",
    channelId: "ch-1",
    channelName: "Alpha",
    platform: "twitch",
    streamerSlug: "alpha",
    filePath: "D:\\Videos\\p1.mp4",
    fileName: "p1.mp4",
    partNumber: 1,
    durationSecs: 100,
    fileSizeBytes: 1024,
    resolution: "1080p",
    startedAt: "2026-12-28T00:00:00Z",
    endedAt: "2026-12-28T00:01:40Z",
    isEdited: false,
    isExternal: false,
  },
  {
    id: "r2",
    channelId: "ch-1",
    channelName: "Alpha",
    platform: "twitch",
    streamerSlug: "alpha",
    filePath: "D:\\Videos\\p2.mp4",
    fileName: "p2.mp4",
    partNumber: 2,
    durationSecs: 120,
    fileSizeBytes: 2048,
    resolution: "1080p",
    startedAt: "2026-12-28T00:01:40Z",
    endedAt: "2026-12-28T00:03:40Z",
    isEdited: false,
    isExternal: false,
  },
];

const sampleLiveChannels: Channel[] = [
  {
    id: "ch-1",
    url: "https://twitch.tv/alpha",
    platform: "twitch",
    streamerSlug: "alpha",
    displayName: "Alpha",
    enabled: true,
    resolutionOverride: null,
    engineOverride: null,
    recordModeOverride: null,
    status: "recording",
    statusDetail: null,
    activeSessionId: "sess-1",
    currentPart: 1,
    recordingStartedAt: "2026-12-28T00:00:00Z",
    liveDetectedAt: "2026-12-28T00:00:00Z",
    recordedBytes: 1000,
    recordedDurationSecs: 30,
    resolvedResolution: "1080p",
    graceUntil: null,
    lastCheckedAt: null,
    createdAt: "2026-12-28T00:00:00Z",
    avatarImages: [],
    screenshotEnabledOverride: null,
    screenshotIntervalOverride: null,
    lastScreenshotAt: null,
    isStarred: false,
    lastLiveAt: null,
  },
];

describe("Package B & C components", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("switches CloudSyncSettingsSection mode and shows editedOnly default & hook input", () => {
    const onChange = vi.fn();
    render(<CloudSyncSettingsSection value={{ ...baseCloud, mode: "rcloneDrive" }} onChange={onChange} />);
    expect(screen.getByText(/Chỉ video đã chỉnh sửa/i)).toBeTruthy();
    expect(screen.getByText(/Lệnh \/ Script hậu kỳ tùy chọn/i)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Thư mục Google Drive Desktop/i }));
    expect(onChange).toHaveBeenCalledWith(expect.objectContaining({ mode: "localDriveFolder" }));
  });

  it("renders CloudUploadQueueDrawer progress, retry, and clear controls", () => {
    const onRetry = vi.fn();
    const onCancel = vi.fn();
    const onClear = vi.fn();
    const jobs: CloudUploadJob[] = [
      {
        jobId: "j1",
        recordingId: "r1",
        filePath: "D:\\a.mp4",
        fileName: "alpha_edit.mp4",
        channelName: "Alpha",
        platform: "twitch",
        destinationLabel: "gdrive:StreamVault/twitch/Alpha/alpha_edit.mp4",
        fileSizeBytes: 1024,
        uploadedBytes: 512,
        percent: 50,
        speedBps: 1024 * 1024,
        status: "uploading",
        error: null,
        createdAt: "2026-12-28T00:00:00Z",
        finishedAt: null,
        deletedLocal: false,
      },
      {
        jobId: "j2",
        recordingId: "r2",
        filePath: "D:\\b.mp4",
        fileName: "beta_fail.mp4",
        channelName: "Beta",
        platform: "youtube",
        destinationLabel: "gdrive:StreamVault/youtube/Beta/beta_fail.mp4",
        fileSizeBytes: 1024,
        uploadedBytes: 0,
        percent: 0,
        speedBps: 0,
        status: "failed",
        error: "Network timeout",
        createdAt: "2026-12-28T00:00:00Z",
        finishedAt: "2026-12-28T00:00:05Z",
        deletedLocal: false,
      },
    ];
    render(
      <CloudUploadQueueDrawer
        open={true}
        jobs={jobs}
        onClose={vi.fn()}
        onCancelJob={onCancel}
        onRetryJob={onRetry}
        onClearFinished={onClear}
      />
    );
    expect(screen.getByText("alpha_edit.mp4")).toBeTruthy();
    expect(screen.getByText("50%")).toBeTruthy();
    expect(screen.getByText("Network timeout")).toBeTruthy();
    fireEvent.click(screen.getByTitle("Thử lại"));
    expect(onRetry).toHaveBeenCalledWith("j2");
  });

  it("unlocks PinLockOverlay on valid PIN and shows error on invalid PIN", async () => {
    const onUnlocked = vi.fn();
    render(<PinLockOverlay open={true} onUnlocked={onUnlocked} />);
    const input = screen.getByLabelText("Mã PIN");
    fireEvent.change(input, { target: { value: "9999" } });
    fireEvent.click(screen.getByRole("button", { name: "Mở khóa" }));
    await waitFor(() => {
      expect(screen.getByText("Mã PIN không chính xác.")).toBeTruthy();
    });
    expect(onUnlocked).not.toHaveBeenCalled();

    fireEvent.change(input, { target: { value: "2468" } });
    fireEvent.click(screen.getByRole("button", { name: "Mở khóa" }));
    await waitFor(() => {
      expect(onUnlocked).toHaveBeenCalledTimes(1);
    });
  });

  it("reorders parts in QuickMergeModal and invokes background merge", async () => {
    const onJobUpdated = vi.fn();
    render(
      <QuickMergeModal
        open={true}
        initialEntries={sampleRecs}
        onJobUpdated={onJobUpdated}
        onClose={vi.fn()}
        onMerged={vi.fn()}
      />
    );
    fireEvent.click(screen.getByLabelText("Đưa lên p2.mp4"));
    fireEvent.click(screen.getByRole("button", { name: "Tắt (HDD nhanh)" }));
    fireEvent.click(screen.getByRole("button", { name: "Ghép ngay" }));
    await waitFor(() => {
      expect(startQuickMergeMock).toHaveBeenCalledWith(
        expect.objectContaining({
          recordingIds: ["r2", "r1"],
          deleteSourcesAfterMerge: false,
          faststartMode: "never",
        })
      );
      expect(onJobUpdated).toHaveBeenCalledTimes(1);
    });
  });

  it("shows resume banner for paused interrupted QuickMerge jobs", () => {
    render(
      <QuickMergeModal
        open={true}
        initialEntries={[]}
        queueSnapshot={{
          activeJob: {
            jobId: "p-1",
            status: "paused",
            percent: 0,
            statusText: "Bị gián đoạn",
            outputFileName: "interrupted.mp4",
            itemCount: 2,
            totalDurationSecs: 3600,
            totalSizeBytes: 1024,
            createdAt: "2026-12-31T00:00:00Z",
          },
          jobs: [
            {
              jobId: "p-1",
              status: "paused",
              percent: 0,
              statusText: "Bị gián đoạn",
              outputFileName: "interrupted.mp4",
              itemCount: 2,
              totalDurationSecs: 3600,
              totalSizeBytes: 1024,
              createdAt: "2026-12-31T00:00:00Z",
            },
          ],
          queuedCount: 0,
          pausedCount: 1,
        }}
        onClose={vi.fn()}
        onMerged={vi.fn()}
      />
    );
    expect(screen.getByText(/đợt ghép bị gián đoạn/i)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Tiếp tục ghép lại" })).toBeTruthy();
  });

  it("enqueues VOD links in VodDownloaderModal", async () => {
    const onQueueUpdated = vi.fn();
    render(
      <VodDownloaderModal
        open={true}
        jobs={[]}
        onClose={vi.fn()}
        onQueueUpdated={onQueueUpdated}
      />
    );
    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "https://www.youtube.com/watch?v=abc" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Tải ngay" }));
    await waitFor(() => {
      expect(enqueueVodDownloadsMock).toHaveBeenCalledWith(
        ["https://www.youtube.com/watch?v=abc"],
        "1080p"
      );
    });
  });

  it("switches MultiViewModal layout and triggers live bookmark", async () => {
    render(
      <MultiViewModal
        open={true}
        channels={sampleLiveChannels}
        previewPort={19123}
        onClose={vi.fn()}
        onOpenSingle={vi.fn()}
        onStopChannel={vi.fn()}
      />
    );
    fireEvent.click(screen.getByRole("button", { name: "3×3" }));
    fireEvent.click(screen.getByTitle("Đánh dấu highlight (B)"));
    await waitFor(() => {
      expect(addLiveBookmarkMock).toHaveBeenCalledTimes(1);
    });
  });
});
