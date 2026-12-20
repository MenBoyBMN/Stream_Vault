import { describe, expect, it } from "vitest";
import {
  assignChannelToGroup,
  createChannelGroup,
  deleteChannelGroup,
  moveChannelGroup,
  partitionChannelsByGroups,
  renameChannelGroup,
  reorderChannelGroups,
  setAllChannelGroupsCollapsed,
  setGroupChannelMembership,
  summarizeGroupLiveCounts,
  toggleChannelGroupCollapsed,
} from "../channelGroups";
import type { Channel, ChannelGroup, ChannelStatus } from "../../types";

function makeChannel(id: string, status: ChannelStatus = "monitoring"): Channel {
  return {
    id,
    url: `https://chaturbate.com/${id}/`,
    platform: "chaturbate",
    streamerSlug: id,
    displayName: id,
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

describe("channelGroups helpers", () => {
  it("creates, renames, toggles, reorders, and deletes groups", () => {
    let groups = createChannelGroup([], "  Ưu tiên  ");
    groups = createChannelGroup(groups, "Khuya");
    expect(groups).toHaveLength(2);
    expect(groups[0].name).toBe("Ưu tiên");
    expect(groups[0].collapsed).toBe(false);
    expect(groups[0].channelIds).toEqual([]);

    groups = renameChannelGroup(groups, groups[1].id, "Ca đêm");
    expect(groups[1].name).toBe("Ca đêm");

    groups = toggleChannelGroupCollapsed(groups, groups[0].id);
    expect(groups[0].collapsed).toBe(true);

    groups = moveChannelGroup(groups, groups[1].id, "up");
    expect(groups.map((g) => g.name)).toEqual(["Ca đêm", "Ưu tiên"]);

    groups = reorderChannelGroups(groups, groups[0].id, groups[1].id);
    expect(groups.map((g) => g.name)).toEqual(["Ưu tiên", "Ca đêm"]);

    groups = setAllChannelGroupsCollapsed(groups, true);
    expect(groups.every((g) => g.collapsed)).toBe(true);

    groups = deleteChannelGroup(groups, groups[0].id);
    expect(groups).toHaveLength(1);
    expect(groups[0].name).toBe("Ca đêm");
  });

  it("enforces single-group membership when assigning or bulk-updating", () => {
    const initial: ChannelGroup[] = [
      { id: "g1", name: "Nhóm 1", collapsed: false, channelIds: ["c1", "c2"] },
      { id: "g2", name: "Nhóm 2", collapsed: false, channelIds: ["c3"] },
    ];

    const moved = assignChannelToGroup(initial, "c1", "g2");
    expect(moved[0].channelIds).toEqual(["c2"]);
    expect(moved[1].channelIds).toEqual(["c3", "c1"]);

    const ungrouped = assignChannelToGroup(moved, "c2", null);
    expect(ungrouped[0].channelIds).toEqual([]);

    const bulkUpdated = setGroupChannelMembership(ungrouped, "g1", ["c1", "c4"]);
    expect(bulkUpdated[0].channelIds).toEqual(["c1", "c4"]);
    expect(bulkUpdated[1].channelIds).toEqual(["c3"]);
  });

  it("partitions channels and summarizes live status counts", () => {
    const channels = [
      makeChannel("c1", "recording"),
      makeChannel("c2", "pendingApproval"),
      makeChannel("c3", "monitoring"),
    ];
    const groups: ChannelGroup[] = [
      {
        id: "g1",
        name: "Live nóng",
        collapsed: true,
        channelIds: ["c1", "c2", "missing-id"],
      },
    ];

    const { grouped, ungrouped, channelToGroup } = partitionChannelsByGroups(
      channels,
      groups
    );
    expect(grouped).toHaveLength(1);
    expect(grouped[0].channels.map((c) => c.id)).toEqual(["c1", "c2"]);
    expect(ungrouped.map((c) => c.id)).toEqual(["c3"]);
    expect(channelToGroup.get("c1")?.id).toBe("g1");

    expect(summarizeGroupLiveCounts(grouped[0].channels)).toEqual({
      recordingCount: 1,
      pendingCount: 1,
    });
  });

  it("pushes starred channels to the top of their group and top of ungrouped while preserving relative order", () => {
    const ch = (id: string, isStarred: boolean): Channel => ({
      ...makeChannel(id, "monitoring"),
      isStarred,
    });
    const channels = [
      ch("g_n1", false),
      ch("g_s1", true),
      ch("g_n2", false),
      ch("g_s2", true),
      ch("u_n1", false),
      ch("u_s1", true),
      ch("u_n2", false),
      ch("u_s2", true),
    ];
    const groups: ChannelGroup[] = [
      {
        id: "g1",
        name: "Nhóm 1",
        collapsed: false,
        channelIds: ["g_n1", "g_s1", "g_n2", "g_s2"],
      },
    ];

    const { grouped, ungrouped } = partitionChannelsByGroups(channels, groups);
    expect(grouped[0].channels.map((c) => c.id)).toEqual([
      "g_s1",
      "g_s2",
      "g_n1",
      "g_n2",
    ]);
    expect(ungrouped.map((c) => c.id)).toEqual([
      "u_s1",
      "u_s2",
      "u_n1",
      "u_n2",
    ]);
  });
});
