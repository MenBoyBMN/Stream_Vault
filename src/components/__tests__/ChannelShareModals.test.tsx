import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ExportChannelsModal, ImportChannelsModal } from "../ChannelShareModals";
import type { Channel, ChannelGroup, ChannelImportPreview } from "../../types";

const mockExportBundle = vi.fn();
const mockPreviewImport = vi.fn();
const mockImportBundle = vi.fn();

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(),
  save: vi.fn(),
}));

vi.mock("../../lib/api", () => ({
  api: {
    exportChannelsBundle: (...args: unknown[]) => mockExportBundle(...args),
    exportChannelsToFile: vi.fn(),
    previewChannelsImport: (...args: unknown[]) => mockPreviewImport(...args),
    importChannelsBundle: (...args: unknown[]) => mockImportBundle(...args),
  },
}));

function makeChannel(id: string, name: string, url: string): Channel {
  return {
    id,
    url,
    platform: "chaturbate",
    streamerSlug: name.toLowerCase(),
    displayName: name,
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

describe("ChannelShareModals group export & import", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    Object.assign(navigator, {
      clipboard: { writeText: vi.fn().mockResolvedValue(undefined) },
    });
  });

  it("includes groups by default when exporting and allows toggling includeGroups off", async () => {
    mockExportBundle.mockResolvedValue("{}");
    const channels = [
      makeChannel("c1", "ginacali", "https://chaturbate.com/ginacali/"),
    ];
    const groups: ChannelGroup[] = [
      { id: "g1", name: "Nhóm VIP", collapsed: false, channelIds: ["c1"] },
    ];

    render(
      <ExportChannelsModal
        open={true}
        channels={channels}
        groups={groups}
        onClose={vi.fn()}
      />
    );

    const groupCheckbox = screen.getByLabelText(/Kèm cấu trúc nhóm kênh/i) as HTMLInputElement;
    expect(groupCheckbox.checked).toBe(true);
    expect(screen.getByText("Nhóm VIP")).toBeTruthy();

    fireEvent.click(
      screen.getByRole("button", { name: /Copy mã chia sẻ|Đã copy mã/i })
    );
    await waitFor(() => {
      expect(mockExportBundle).toHaveBeenCalledWith(["c1"], false, true);
    });

    fireEvent.click(groupCheckbox);
    expect(groupCheckbox.checked).toBe(false);

    fireEvent.click(
      screen.getByRole("button", { name: /Copy mã chia sẻ|Đã copy mã/i })
    );
    await waitFor(() => {
      expect(mockExportBundle).toHaveBeenCalledWith(["c1"], false, false);
    });
  });

  it("previews and restores channel groups on import when enabled", async () => {
    const preview: ChannelImportPreview = {
      totalCount: 1,
      newCount: 1,
      duplicateCount: 0,
      invalidCount: 0,
      groups: [
        {
          name: "Nhóm VIP",
          collapsed: false,
          channelUrls: ["https://chaturbate.com/ginacali/"],
        },
      ],
      items: [
        {
          index: 0,
          rawUrl: "https://chaturbate.com/ginacali/",
          normalizedUrl: "https://chaturbate.com/ginacali/",
          platform: "chaturbate",
          streamerSlug: "ginacali",
          displayName: "ginacali",
          enabled: true,
          resolutionOverride: null,
          engineOverride: null,
          recordModeOverride: null,
          screenshotEnabledOverride: null,
          screenshotIntervalOverride: null,
          avatarsCount: 0,
          avatars: [],
          groupName: "Nhóm VIP",
          isDuplicate: false,
          existingChannelName: null,
          valid: true,
          error: null,
        },
      ],
    };
    mockPreviewImport.mockResolvedValue(preview);
    mockImportBundle.mockResolvedValue({
      addedCount: 1,
      updatedCount: 0,
      skippedCount: 0,
      groupsAddedCount: 1,
      groupsUpdatedCount: 0,
      errors: [],
    });

    render(<ImportChannelsModal open={true} onClose={vi.fn()} />);

    const textarea = screen.getByPlaceholderText(/Hoặc dán mã JSON chia sẻ/i);
    fireEvent.change(textarea, { target: { value: '{"format":"streamvault-channels"}' } });
    fireEvent.click(screen.getByRole("button", { name: /Kiểm tra mã dán/i }));

    await waitFor(() => {
      expect(screen.getByText("1 nhóm")).toBeTruthy();
    });
    expect(screen.getByText("Nhóm VIP")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Nạp 1 kênh/i }));
    await waitFor(() => {
      expect(mockImportBundle).toHaveBeenCalledWith(preview.items, false, preview.groups);
    });
    expect(screen.getByText(/tạo 1 nhóm/i)).toBeTruthy();
  });
});
