import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Channel,
  ChannelGroup,
  EditorExportQueueJob,
  QuickNote,
  RecordingEntry,
} from "../../types";

const mockNotesState: QuickNote[] = [
  {
    id: "n-1",
    title: "Ý tưởng 1",
    content: "- [ ] Kiểm tra log",
    tag: "idea",
    pinned: true,
    createdAt: "2026-12-18T10:00:00Z",
    updatedAt: "2026-12-18T10:00:00Z",
  },
];

const listNotesMock = vi.fn(async () => [...mockNotesState]);
const saveNoteMock = vi.fn(
  async (req: {
    id?: string | null;
    title: string;
    content: string;
    tag: QuickNote["tag"];
    pinned: boolean;
  }): Promise<QuickNote> => ({
    id: req.id ?? "n-new",
    title: req.title,
    content: req.content,
    tag: req.tag,
    pinned: req.pinned,
    createdAt: "2026-12-18T11:00:00Z",
    updatedAt: "2026-12-18T11:05:00Z",
  })
);
const deleteNoteMock = vi.fn(async (_id: string) => {});

vi.mock("@tauri-apps/plugin-dialog", () => ({
  save: vi.fn(async () => null),
  open: vi.fn(async () => null),
}));

vi.mock("../../lib/api", () => ({
  api: {
    listNotes: () => listNotesMock(),
    saveNote: (req: Parameters<typeof saveNoteMock>[0]) => saveNoteMock(req),
    deleteNote: (id: string) => deleteNoteMock(id),
    exportNotesToFile: vi.fn(async () => {}),
    recordingThumbnailUrl: () => null,
  },
}));

import { ChannelGroupPickerModal } from "../ChannelGroupPickerModal";
import { LibraryView } from "../LibraryView";
import { NotesDrawer } from "../NotesDrawer";

function makeChannel(id: string, displayName: string): Channel {
  return {
    id,
    url: `https://chaturbate.com/${id}/`,
    platform: "chaturbate",
    streamerSlug: id,
    displayName,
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
    lastCheckedAt: null,
    createdAt: "2026-12-18T00:00:00Z",
    avatarImages: [],
    screenshotEnabledOverride: null,
    screenshotIntervalOverride: null,
    lastScreenshotAt: null,
    isStarred: false,
    lastLiveAt: null,
  };
}

function makeRecording(id: string, fileName: string): RecordingEntry {
  return {
    id,
    channelId: "c1",
    channelName: "Streamer A",
    platform: "twitch",
    streamerSlug: "streamera",
    filePath: `D:\\Videos\\${fileName}`,
    fileName,
    partNumber: 1,
    durationSecs: 120,
    fileSizeBytes: 10 * 1024 * 1024,
    resolution: "1080p",
    startedAt: "2026-12-18T10:00:00Z",
    endedAt: "2026-12-18T10:02:00Z",
    isEdited: false,
    isExternal: false,
  };
}

describe("NotesDrawer, LibraryView bulk delete, and ChannelGroupPickerModal ordering", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  afterEach(() => {
    cleanup();
  });

  it("orders picker modal sections: ungrouped first, other groups second with badge, current group last", () => {
    const channels = [
      makeChannel("c-in", "channel_in_current"),
      makeChannel("c-other", "channel_in_other"),
      makeChannel("c-free", "channel_ungrouped"),
    ];
    const groups: ChannelGroup[] = [
      { id: "g1", name: "Nhóm hiện tại", collapsed: false, channelIds: ["c-in"] },
      { id: "g2", name: "Ca đêm", collapsed: false, channelIds: ["c-other"] },
    ];

    render(
      <ChannelGroupPickerModal
        open={true}
        group={groups[0]}
        channels={channels}
        allGroups={groups}
        onSave={vi.fn()}
        onClose={vi.fn()}
      />
    );

    const dialog = screen.getByRole("dialog");
    const sections = Array.from(
      dialog.querySelectorAll("[data-picker-section]")
    ).map((el) => el.getAttribute("data-picker-section"));

    expect(sections).toEqual(["ungrouped", "otherGroup", "currentGroup"]);
    expect(within(dialog).getByText("Nhóm khác: Ca đêm")).toBeTruthy();
  });

  it("supports bulk selection and deletion in LibraryView", async () => {
    const recordings = [
      makeRecording("r1", "clip1.mp4"),
      makeRecording("r2", "clip2.mp4"),
    ];
    const onBulkDelete = vi.fn(async () => {});

    render(
      <LibraryView
        recordings={recordings}
        previewPort={0}
        saveDir="D:\\Videos"
        discreetMode={true}
        onRefresh={vi.fn()}
        onOpenFolder={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onBulkDelete={onBulkDelete}
      />
    );

    fireEvent.click(screen.getByRole("button", { name: /Chọn nhiều/i }));
    fireEvent.click(screen.getByRole("button", { name: /Chọn tất cả \(2\)/i }));
    fireEvent.click(screen.getByRole("button", { name: /Xóa đã chọn \(2\)/i }));

    const confirmDialog = screen.getByRole("dialog", {
      name: /Xác nhận xóa hàng loạt video/i,
    });
    fireEvent.click(
      within(confirmDialog).getByRole("button", { name: /Xóa 2 video/i })
    );

    await waitFor(() => {
      expect(onBulkDelete).toHaveBeenCalledWith(recordings, true);
    });
  });

  it("loads notes, toggles checklist item, and creates a new note in NotesDrawer", async () => {
    render(<NotesDrawer open={true} onClose={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByDisplayValue("Ý tưởng 1")).toBeTruthy();
    });

    // Toggle the checklist item
    fireEvent.click(screen.getByText("Kiểm tra log"));
    await waitFor(() => {
      expect(saveNoteMock).toHaveBeenCalledWith(
        expect.objectContaining({
          id: "n-1",
          content: "- [x] Kiểm tra log",
        })
      );
    });

    // Create a new note
    fireEvent.click(screen.getByRole("button", { name: /Mới/i }));
    await waitFor(() => {
      expect(saveNoteMock).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "Ý tưởng mới",
        })
      );
    });
  });

  it("shows export badges, disables delete, and skips locked videos in bulk selection", () => {
    const rRunning = makeRecording("r-run", "running.mp4");
    const rQueued = makeRecording("r-queue", "queued.mp4");
    const rFree = makeRecording("r-free", "free.mp4");
    const rDone = makeRecording("r-done", "done.mp4");

    const baseJob: Omit<
      EditorExportQueueJob,
      "id" | "status" | "percent" | "sourcePaths" | "outputFileName"
    > = {
      outputDir: "D:\\Videos",
      clipCount: 1,
      segmentCount: 1,
      frameAccurate: false,
      quality: "balanced",
      encoder: "cpu",
      deleteSourcesAfter: false,
      statusText: "",
      mode: "fastCopy",
      createdAt: "2026-12-18T12:00:00Z",
      startedAt: null,
      finishedAt: null,
      result: null,
      error: null,
    };

    const exportQueue: EditorExportQueueJob[] = [
      {
        ...baseJob,
        id: "j-run",
        status: "running",
        percent: 45.2,
        outputFileName: "out_run.mp4",
        // Use forward slash + lowercase to verify Windows path normalization
        sourcePaths: ["d:/videos/running.mp4"],
      },
      {
        ...baseJob,
        id: "j-queue",
        status: "queued",
        percent: 0,
        outputFileName: "out_queue.mp4",
        sourcePaths: [rQueued.filePath],
      },
      {
        ...baseJob,
        id: "j-done",
        status: "completed",
        percent: 100,
        outputFileName: "out_done.mp4",
        sourcePaths: [rDone.filePath],
      },
    ];

    const onDelete = vi.fn();
    render(
      <LibraryView
        recordings={[rRunning, rQueued, rFree, rDone]}
        previewPort={0}
        saveDir="D:\\Videos"
        discreetMode={true}
        exportQueue={exportQueue}
        onRefresh={vi.fn()}
        onOpenFolder={vi.fn()}
        onEdit={vi.fn()}
        onDelete={onDelete}
        onBulkDelete={vi.fn()}
      />
    );

    expect(screen.getByText("Đang xuất 45%")).toBeTruthy();
    expect(screen.getByText("Chờ xuất")).toBeTruthy();

    const runDeleteBtn = screen.getByRole("button", {
      name: /Không thể xóa video running\.mp4 khi đang xuất/i,
    }) as HTMLButtonElement;
    const queueDeleteBtn = screen.getByRole("button", {
      name: /Không thể xóa video queued\.mp4 khi đang xuất/i,
    }) as HTMLButtonElement;
    expect(runDeleteBtn.disabled).toBe(true);
    expect(queueDeleteBtn.disabled).toBe(true);
    fireEvent.click(runDeleteBtn);
    fireEvent.click(queueDeleteBtn);
    expect(onDelete).not.toHaveBeenCalled();

    // Free and completed videos remain deletable
    const enabledDeleteButtons = screen.getAllByRole("button", {
      name: /Xóa thẻ và xóa file video trên đĩa/i,
    }) as HTMLButtonElement[];
    expect(enabledDeleteButtons).toHaveLength(2);
    expect(enabledDeleteButtons.every((b) => !b.disabled)).toBe(true);

    // Selection mode disables locked checkboxes and skips them in "Chọn tất cả"
    fireEvent.click(screen.getByRole("button", { name: /Chọn nhiều/i }));
    const runCheckbox = screen.getByRole("checkbox", {
      name: /Không thể chọn video running\.mp4/i,
    }) as HTMLButtonElement;
    const queueCheckbox = screen.getByRole("checkbox", {
      name: /Không thể chọn video queued\.mp4/i,
    }) as HTMLButtonElement;
    expect(runCheckbox.disabled).toBe(true);
    expect(queueCheckbox.disabled).toBe(true);

    fireEvent.click(screen.getByRole("button", { name: /Chọn tất cả \(2\)/i }));
    expect(screen.getByRole("button", { name: /Xóa đã chọn \(2\)/i })).toBeTruthy();
    expect(runCheckbox.getAttribute("aria-checked")).toBe("false");
    expect(queueCheckbox.getAttribute("aria-checked")).toBe("false");
  });
});
