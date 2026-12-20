import type { Channel, ChannelGroup } from "../types";

function generateGroupId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `grp-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

export function createChannelGroup(
  groups: readonly ChannelGroup[],
  name: string
): ChannelGroup[] {
  const trimmed = name.trim();
  if (!trimmed) return [...groups];
  return [
    ...groups,
    {
      id: generateGroupId(),
      name: trimmed,
      collapsed: false,
      channelIds: [],
    },
  ];
}

export function renameChannelGroup(
  groups: readonly ChannelGroup[],
  groupId: string,
  name: string
): ChannelGroup[] {
  const trimmed = name.trim();
  if (!trimmed) return [...groups];
  return groups.map((g) => (g.id === groupId ? { ...g, name: trimmed } : g));
}

export function deleteChannelGroup(
  groups: readonly ChannelGroup[],
  groupId: string
): ChannelGroup[] {
  return groups.filter((g) => g.id !== groupId);
}

export function toggleChannelGroupCollapsed(
  groups: readonly ChannelGroup[],
  groupId: string
): ChannelGroup[] {
  return groups.map((g) =>
    g.id === groupId ? { ...g, collapsed: !g.collapsed } : g
  );
}

export function setAllChannelGroupsCollapsed(
  groups: readonly ChannelGroup[],
  collapsed: boolean
): ChannelGroup[] {
  return groups.map((g) => ({ ...g, collapsed }));
}

export function moveChannelGroup(
  groups: readonly ChannelGroup[],
  groupId: string,
  direction: "up" | "down"
): ChannelGroup[] {
  const idx = groups.findIndex((g) => g.id === groupId);
  if (idx === -1) return [...groups];
  const targetIdx = direction === "up" ? idx - 1 : idx + 1;
  if (targetIdx < 0 || targetIdx >= groups.length) return [...groups];

  const next = [...groups];
  const [moved] = next.splice(idx, 1);
  next.splice(targetIdx, 0, moved);
  return next;
}

export function reorderChannelGroups(
  groups: readonly ChannelGroup[],
  sourceGroupId: string,
  targetGroupId: string
): ChannelGroup[] {
  if (sourceGroupId === targetGroupId) return [...groups];
  const fromIdx = groups.findIndex((g) => g.id === sourceGroupId);
  const toIdx = groups.findIndex((g) => g.id === targetGroupId);
  if (fromIdx === -1 || toIdx === -1) return [...groups];

  const next = [...groups];
  const [moved] = next.splice(fromIdx, 1);
  next.splice(toIdx, 0, moved);
  return next;
}

/**
 * Assign a single channel to `targetGroupId`, or remove it from all groups when `targetGroupId` is null.
 * Enforces single-group membership across all groups.
 */
export function assignChannelToGroup(
  groups: readonly ChannelGroup[],
  channelId: string,
  targetGroupId: string | null
): ChannelGroup[] {
  const targetExists =
    targetGroupId !== null && groups.some((g) => g.id === targetGroupId);

  return groups.map((g) => {
    const filtered = g.channelIds.filter((id) => id !== channelId);
    if (targetExists && g.id === targetGroupId) {
      return { ...g, channelIds: [...filtered, channelId] };
    }
    return filtered.length === g.channelIds.length
      ? g
      : { ...g, channelIds: filtered };
  });
}

/**
 * Apply multi-select membership for `groupId`.
 * Selected channels are moved from other groups if needed; unchecked channels leave `groupId`.
 */
export function setGroupChannelMembership(
  groups: readonly ChannelGroup[],
  groupId: string,
  selectedChannelIds: readonly string[]
): ChannelGroup[] {
  if (!groups.some((g) => g.id === groupId)) return [...groups];
  const selectedSet = new Set(selectedChannelIds);

  return groups.map((g) => {
    if (g.id !== groupId) {
      const remaining = g.channelIds.filter((id) => !selectedSet.has(id));
      return remaining.length === g.channelIds.length
        ? g
        : { ...g, channelIds: remaining };
    }

    const kept = g.channelIds.filter((id) => selectedSet.has(id));
    const keptSet = new Set(kept);
    const added = selectedChannelIds.filter((id) => !keptSet.has(id));
    return { ...g, channelIds: [...kept, ...added] };
  });
}

export interface PartitionedChannels {
  grouped: { group: ChannelGroup; channels: Channel[] }[];
  ungrouped: Channel[];
  channelToGroup: Map<string, ChannelGroup>;
}

export function sortChannelsStarredFirst(channels: readonly Channel[]): Channel[] {
  const starred: Channel[] = [];
  const normal: Channel[] = [];
  for (const ch of channels) {
    if (ch.isStarred) starred.push(ch);
    else normal.push(ch);
  }
  return [...starred, ...normal];
}

export function partitionChannelsByGroups(
  channels: readonly Channel[],
  groups: readonly ChannelGroup[]
): PartitionedChannels {
  const channelMap = new Map<string, Channel>();
  for (const ch of channels) {
    channelMap.set(ch.id, ch);
  }

  const assignedIds = new Set<string>();
  const channelToGroup = new Map<string, ChannelGroup>();

  const grouped = groups.map((group) => {
    const groupChannels: Channel[] = [];
    for (const cid of group.channelIds) {
      if (assignedIds.has(cid)) continue;
      const ch = channelMap.get(cid);
      if (ch) {
        assignedIds.add(cid);
        channelToGroup.set(cid, group);
        groupChannels.push(ch);
      }
    }
    return { group, channels: sortChannelsStarredFirst(groupChannels) };
  });

  const ungrouped = sortChannelsStarredFirst(
    channels.filter((ch) => !assignedIds.has(ch.id))
  );

  return { grouped, ungrouped, channelToGroup };
}

export function summarizeGroupLiveCounts(channels: readonly Channel[]): {
  recordingCount: number;
  pendingCount: number;
} {
  let recordingCount = 0;
  let pendingCount = 0;
  for (const ch of channels) {
    if (ch.status === "recording" || ch.status === "graceWait") {
      recordingCount++;
    } else if (ch.status === "pendingApproval") {
      pendingCount++;
    }
  }
  return { recordingCount, pendingCount };
}
