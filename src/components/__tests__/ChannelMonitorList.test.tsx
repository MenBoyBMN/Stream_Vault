import { useState } from "react";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ChannelMonitorList } from "../ChannelMonitorList";
import { CHANNEL_DRAG_MIME } from "../ChannelGroupBar";
import type { Channel, ChannelGroup, ChannelStatus } from "../../types";

function makeChannel(
  id: string,
  displayName: string,
  status: ChannelStatus = "monitoring"
): Channel {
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
    status,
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
    createdAt: "2026-12-15T00:00:00Z",
    avatarImages: [],
    screenshotEnabledOverride: null,
    screenshotIntervalOverride: null,
    lastScreenshotAt: null,
    isStarred: false,
    lastLiveAt: null,
  };
}

function Harness({
  initialGroups = [],
  channels,
  filterQuery = "",
  initialCreating = false,
}: {
  initialGroups?: ChannelGroup[];
  channels: Channel[];
  filterQuery?: string;
  initialCreating?: boolean;
}) {
  const [groups, setGroups] = useState<ChannelGroup[]>(initialGroups);
  const [creating, setCreating] = useState(initialCreating);

  const q = filterQuery.trim().toLowerCase();
  const filtered = q
    ? channels.filter((c) => c.displayName.toLowerCase().includes(q))
    : channels;

  return (
    <ChannelMonitorList
      channels={channels}
      filteredChannels={filtered}
      isFiltering={q.length > 0}
      groups={groups}
      creatingGroup={creating}
      onCloseCreateGroup={() => setCreating(false)}
      onUpdateGroups={(updater) => setGroups((prev) => updater(prev))}
      onResetFilters={() => {}}
      renderChannelCard={(ch, opts) => (
        <div
          key={ch.id}
          data-testid={`card-${ch.id}`}
          data-ingroup={opts.inGroup ? "true" : "false"}
          draggable
          onDragStart={(e) => {
            e.dataTransfer?.setData(CHANNEL_DRAG_MIME, ch.id);
            opts.onDragStartChannel(ch.id);
          }}
          onDragEnd={() => opts.onDragEndChannel()}
        >
          <span>{ch.displayName}</span>
          {opts.inGroup && opts.onRemoveFromGroup && (
            <button
              type="button"
              onClick={() => opts.onRemoveFromGroup?.(ch.id)}
            >
              Rời nhóm {ch.id}
            </button>
          )}
        </div>
      )}
    />
  );
}

describe("ChannelMonitorList custom grouping UI", () => {
  afterEach(() => {
    cleanup();
  });

  const channels = [
    makeChannel("c1", "alpha_live", "recording"),
    makeChannel("c2", "beta_pending", "pendingApproval"),
    makeChannel("c3", "gamma_idle", "monitoring"),
  ];

  it("creates an empty group, adds channels via + picker, and shows live status badges", () => {
    render(<Harness channels={channels} initialCreating={true} />);

    const input = screen.getByLabelText("Tên nhóm mới");
    fireEvent.change(input, { target: { value: "Ưu tiên" } });
    fireEvent.keyDown(input, { key: "Enter" });

    const groupSection = screen.getByRole("region", { name: "Nhóm Ưu tiên" });
    expect(
      within(groupSection).getByText(/Nhóm chưa có kênh/i)
    ).toBeTruthy();

    // Open + picker and select alpha_live and beta_pending
    fireEvent.click(
      within(groupSection).getByRole("button", {
        name: "Thêm kênh vào nhóm Ưu tiên",
      })
    );
    const dialog = screen.getByRole("dialog");
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /alpha_live/i }));
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /beta_pending/i }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Lưu thay đổi" }));

    expect(within(groupSection).getByText("alpha_live")).toBeTruthy();
    expect(within(groupSection).getByText("beta_pending")).toBeTruthy();
    expect(within(groupSection).getByText("1 quay")).toBeTruthy();
    expect(within(groupSection).getByText("1 duyệt")).toBeTruthy();

    // gamma_idle stays freely ungrouped outside the group section
    const gammaCard = screen.getByTestId("card-c3");
    expect(gammaCard.getAttribute("data-ingroup")).toBe("false");
  });

  it("supports drag-drop onto a collapsed group bar and quick leave-group button", () => {
    const initialGroups: ChannelGroup[] = [
      { id: "g1", name: "Ca đêm", collapsed: true, channelIds: [] },
    ];
    render(<Harness channels={channels} initialGroups={initialGroups} />);

    const groupSection = screen.getByRole("region", { name: "Nhóm Ca đêm" });
    expect(within(groupSection).queryByText("gamma_idle")).toBeNull();

    const dataTransfer = {
      types: [CHANNEL_DRAG_MIME],
      effectAllowed: "move",
      dropEffect: "move",
      data: {} as Record<string, string>,
      setData(type: string, val: string) {
        this.data[type] = val;
      },
      getData(type: string) {
        return this.data[type] || "";
      },
    };

    const gammaCard = screen.getByTestId("card-c3");
    fireEvent.dragStart(gammaCard, { dataTransfer });
    fireEvent.dragOver(groupSection, { dataTransfer });
    fireEvent.drop(groupSection, { dataTransfer });
    fireEvent.dragEnd(gammaCard);

    // Expand collapsed group to see gamma_idle inside
    fireEvent.click(
      within(groupSection).getByRole("button", { name: /^Ca đêm/i })
    );
    expect(within(groupSection).getByText("gamma_idle")).toBeTruthy();

    // Quick leave group
    fireEvent.click(within(groupSection).getByRole("button", { name: "Rời nhóm c3" }));
    expect(within(groupSection).queryByText("gamma_idle")).toBeNull();
    expect(screen.getByTestId("card-c3").getAttribute("data-ingroup")).toBe("false");
  });

  it("hides empty groups and auto-expands collapsed matching groups while filtering", () => {
    const initialGroups: ChannelGroup[] = [
      { id: "g1", name: "Nhóm A", collapsed: true, channelIds: ["c1"] },
      { id: "g2", name: "Nhóm B", collapsed: true, channelIds: ["c2"] },
    ];
    render(
      <Harness
        channels={channels}
        initialGroups={initialGroups}
        filterQuery="alpha"
      />
    );

    expect(screen.getByRole("region", { name: "Nhóm Nhóm A" })).toBeTruthy();
    expect(screen.getByText("alpha_live")).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Nhóm Nhóm B" })).toBeNull();
  });

  it("deletes a group without deleting its channels", () => {
    const initialGroups: ChannelGroup[] = [
      { id: "g1", name: "Tạm", collapsed: false, channelIds: ["c1"] },
    ];
    render(<Harness channels={channels} initialGroups={initialGroups} />);

    fireEvent.click(screen.getByRole("button", { name: "Xóa nhóm Tạm" }));
    expect(screen.queryByRole("region", { name: "Nhóm Tạm" })).toBeNull();
    expect(screen.getByTestId("card-c1").getAttribute("data-ingroup")).toBe("false");
  });

  it("renders star toggle and offline days badge on ChannelCard", async () => {
    const { ChannelCard } = await import("../ChannelCard");
    const onToggleStar = vi.fn();
    const tenDaysAgo = new Date(Date.now() - 10 * 86_400_000).toISOString();
    const offlineCh: Channel = {
      ...makeChannel("c-off", "offline_channel", "monitoring"),
      isStarred: false,
      lastLiveAt: tenDaysAgo,
    };

    render(
      <ChannelCard
        channel={offlineCh}
        previewPort={0}
        defaultResolution="1080p"
        defaultRecordMode="auto"
        defaultScreenshotEnabled={false}
        defaultScreenshotIntervalSecs={15}
        onWatch={vi.fn()}
        onStop={vi.fn()}
        onResume={vi.fn()}
        onApprove={vi.fn()}
        onDecline={vi.fn()}
        onCheckNow={vi.fn()}
        onToggleEnabled={vi.fn()}
        onToggleStar={onToggleStar}
        onChangeResolution={vi.fn()}
        onChangeEngine={vi.fn()}
        onChangeRecordMode={vi.fn()}
        onChangeScreenshotConfig={vi.fn()}
        onCaptureScreenshotNow={vi.fn()}
        onPreviewScreenshot={vi.fn()}
        onRename={vi.fn(async () => {})}
        onDelete={vi.fn()}
        onAddImages={vi.fn()}
        onRemoveImage={vi.fn()}
        onPreviewImage={vi.fn()}
      />
    );

    expect(screen.getByText("Offline 10 ngày")).toBeTruthy();
    expect(screen.getByText("Chaturbate")).toBeTruthy();
    const starBtn = screen.getByRole("button", {
      name: /Gắn sao ưu tiên cho offline_channel/i,
    });
    expect(starBtn.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(starBtn);
    expect(onToggleStar).toHaveBeenCalledWith(offlineCh);
  });

  it("renders full platform name and all 3 reference images on ChannelCard", async () => {
    const { ChannelCard } = await import("../ChannelCard");
    const ch: Channel = {
      ...makeChannel("c-img", "fps_shaka", "recording"),
      platform: "twitch",
      avatarImages: ["a.png", "b.png", "c.png"],
    };

    render(
      <ChannelCard
        channel={ch}
        previewPort={0}
        defaultResolution="1080p"
        defaultRecordMode="auto"
        defaultScreenshotEnabled={false}
        defaultScreenshotIntervalSecs={15}
        onWatch={vi.fn()}
        onStop={vi.fn()}
        onResume={vi.fn()}
        onApprove={vi.fn()}
        onDecline={vi.fn()}
        onCheckNow={vi.fn()}
        onToggleEnabled={vi.fn()}
        onChangeResolution={vi.fn()}
        onChangeEngine={vi.fn()}
        onChangeRecordMode={vi.fn()}
        onChangeScreenshotConfig={vi.fn()}
        onCaptureScreenshotNow={vi.fn()}
        onPreviewScreenshot={vi.fn()}
        onRename={vi.fn(async () => {})}
        onDelete={vi.fn()}
        onAddImages={vi.fn()}
        onRemoveImage={vi.fn()}
        onPreviewImage={vi.fn()}
      />
    );

    expect(screen.getByText("Twitch")).toBeTruthy();
    expect(screen.queryByText("TW")).toBeNull();
    expect(screen.getByAltText("fps_shaka #1")).toBeTruthy();
    expect(screen.getByAltText("fps_shaka #2")).toBeTruthy();
    expect(screen.getByAltText("fps_shaka #3")).toBeTruthy();
  });

  it("renders finalizing MP4 status and percentage progress on ChannelCard", async () => {
    const { ChannelCard } = await import("../ChannelCard");
    const ch: Channel = {
      ...makeChannel("c-fin", "absi", "finalizing"),
      platform: "kick",
      recordedDurationSecs: 1192,
      recordedBytes: 948_000_000,
      resolvedResolution: "1080p",
      finalizeProgress: 42,
    };

    render(
      <ChannelCard
        channel={ch}
        previewPort={0}
        defaultResolution="1080p"
        defaultRecordMode="auto"
        defaultScreenshotEnabled={false}
        defaultScreenshotIntervalSecs={15}
        onWatch={vi.fn()}
        onStop={vi.fn()}
        onResume={vi.fn()}
        onApprove={vi.fn()}
        onDecline={vi.fn()}
        onCheckNow={vi.fn()}
        onToggleEnabled={vi.fn()}
        onChangeResolution={vi.fn()}
        onChangeEngine={vi.fn()}
        onChangeRecordMode={vi.fn()}
        onChangeScreenshotConfig={vi.fn()}
        onCaptureScreenshotNow={vi.fn()}
        onPreviewScreenshot={vi.fn()}
        onRename={vi.fn(async () => {})}
        onDelete={vi.fn()}
        onAddImages={vi.fn()}
        onRemoveImage={vi.fn()}
        onPreviewImage={vi.fn()}
      />
    );

    expect(screen.getByText("Kick")).toBeTruthy();
    expect(screen.getByText("Đang xuất MP4 · 42%")).toBeTruthy();
    expect(screen.getByText("Đang xuất 42%")).toBeTruthy();
    const bar = screen.getByRole("progressbar", { name: /Tiến độ xuất MP4 của absi/i });
    expect(bar.getAttribute("aria-valuenow")).toBe("42");
  });
});
