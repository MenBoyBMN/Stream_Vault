import { useCallback, useEffect, useMemo, useRef, useState, type DragEvent, type ReactNode } from "react";
import { Check, FolderPlus, X } from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import {
  assignChannelToGroup,
  createChannelGroup,
  deleteChannelGroup,
  moveChannelGroup,
  partitionChannelsByGroups,
  renameChannelGroup,
  reorderChannelGroups,
  setGroupChannelMembership,
  toggleChannelGroupCollapsed,
} from "../lib/channelGroups";
import { CHANNEL_DRAG_MIME, ChannelGroupBar } from "./ChannelGroupBar";
import { ChannelGroupPickerModal } from "./ChannelGroupPickerModal";
import type { Channel, ChannelGroup } from "../types";

export interface ChannelCardRenderOptions {
  inGroup: boolean;
  onRemoveFromGroup?: (channelId: string) => void;
  onDragStartChannel: (channelId: string) => void;
  onDragEndChannel: () => void;
}

interface ChannelMonitorListProps {
  channels: Channel[];
  filteredChannels: Channel[];
  isFiltering: boolean;
  groups: ChannelGroup[];
  creatingGroup: boolean;
  onCloseCreateGroup: () => void;
  onUpdateGroups: (updater: (prev: ChannelGroup[]) => ChannelGroup[]) => void;
  onResetFilters: () => void;
  renderChannelCard: (
    channel: Channel,
    options: ChannelCardRenderOptions
  ) => ReactNode;
}

export function ChannelMonitorList({
  channels,
  filteredChannels,
  isFiltering,
  groups,
  creatingGroup,
  onCloseCreateGroup,
  onUpdateGroups,
  onResetFilters,
  renderChannelCard,
}: ChannelMonitorListProps) {
  const [newGroupName, setNewGroupName] = useState("");
  const [pickerGroupId, setPickerGroupId] = useState<string | null>(null);
  const [draggingChannelId, setDraggingChannelId] = useState<string | null>(null);
  const [draggingGroupId, setDraggingGroupId] = useState<string | null>(null);
  const [isUngroupDropOver, setIsUngroupDropOver] = useState(false);
  const createInputRef = useRef<HTMLInputElement | null>(null);
  useEscapeKey(creatingGroup, onCloseCreateGroup);

  useEffect(() => {
    if (creatingGroup) {
      setNewGroupName("");
      createInputRef.current?.focus();
    }
  }, [creatingGroup]);

  useEffect(() => {
    if (!draggingChannelId) {
      setIsUngroupDropOver(false);
    }
  }, [draggingChannelId]);

  const partition = useMemo(
    () => partitionChannelsByGroups(filteredChannels, groups),
    [filteredChannels, groups]
  );

  // Full-channel partition lets us know if a dragged channel belongs to a group even while filtering
  const fullPartition = useMemo(
    () => partitionChannelsByGroups(channels, groups),
    [channels, groups]
  );

  const visibleGroups = useMemo(() => {
    if (!isFiltering) return partition.grouped;
    return partition.grouped.filter((entry) => entry.channels.length > 0);
  }, [partition.grouped, isFiltering]);

  const pickerGroup = useMemo(
    () => groups.find((g) => g.id === pickerGroupId) ?? null,
    [groups, pickerGroupId]
  );

  const draggingGroupedChannel =
    draggingChannelId !== null &&
    fullPartition.channelToGroup.has(draggingChannelId);

  const commitCreateGroup = () => {
    const trimmed = newGroupName.trim();
    if (!trimmed) return;
    onUpdateGroups((prev) => createChannelGroup(prev, trimmed));
    setNewGroupName("");
    onCloseCreateGroup();
  };

  const handleDropChannelToGroup = (groupId: string, channelId: string) => {
    setDraggingChannelId(null);
    onUpdateGroups((prev) => assignChannelToGroup(prev, channelId, groupId));
  };

  const handleRemoveFromGroup = useCallback(
    (channelId: string) => {
      onUpdateGroups((prev) => assignChannelToGroup(prev, channelId, null));
    },
    [onUpdateGroups]
  );

  const handleDragEndChannel = useCallback(() => {
    setDraggingChannelId(null);
  }, []);

  const handleUngroupDragOver = (e: DragEvent<HTMLDivElement>) => {
    const hasChannel =
      Boolean(draggingChannelId) ||
      Array.from(e.dataTransfer.types).includes(CHANNEL_DRAG_MIME);
    if (hasChannel && draggingGroupedChannel) {
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
      if (!isUngroupDropOver) setIsUngroupDropOver(true);
    }
  };

  const handleUngroupDragLeave = (e: DragEvent<HTMLDivElement>) => {
    const related = e.relatedTarget as Node | null;
    if (!related || !e.currentTarget.contains(related)) {
      setIsUngroupDropOver(false);
    }
  };

  const handleUngroupDrop = (e: DragEvent<HTMLDivElement>) => {
    const channelId =
      e.dataTransfer.getData(CHANNEL_DRAG_MIME) || draggingChannelId;
    if (channelId && fullPartition.channelToGroup.has(channelId)) {
      e.preventDefault();
      setIsUngroupDropOver(false);
      setDraggingChannelId(null);
      onUpdateGroups((prev) => assignChannelToGroup(prev, channelId, null));
    }
  };

  const noFilteredResults =
    filteredChannels.length === 0 && (groups.length === 0 || isFiltering);

  return (
    <div className="space-y-3">
      {/* Inline Create Group Row */}
      {creatingGroup && (
        <div className="rounded-[12px] sv-card px-3 py-2 flex items-center gap-2 flex-wrap">
          <FolderPlus className="w-4 h-4 text-[var(--sv-accent)] shrink-0" />
          <input
            ref={createInputRef}
            type="text"
            value={newGroupName}
            onChange={(e) => setNewGroupName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                commitCreateGroup();
              } else if (e.key === "Escape") {
                e.preventDefault();
                onCloseCreateGroup();
              }
            }}
            placeholder="Nhập tên nhóm mới (vd: Ưu tiên, Ca đêm)..."
            aria-label="Tên nhóm mới"
            className="flex-1 min-w-[200px] px-2.5 py-1.5 rounded-[9px] sv-input text-xs"
          />
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={!newGroupName.trim()}
              onClick={commitCreateGroup}
              className="sv-btn sv-btn-primary h-[28px] px-2.5 text-xs"
            >
              <Check className="w-3.5 h-3.5" />
              <span>Tạo</span>
            </button>
            <button
              type="button"
              onClick={onCloseCreateGroup}
              aria-label="Hủy tạo nhóm"
              className="sv-btn w-7 h-7 p-0"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      )}

      {noFilteredResults ? (
        <div className="rounded-[14px] sv-card p-10 text-center space-y-2.5">
          <div className="text-sm font-medium text-[var(--sv-ink-2)]">
            Không có kênh nào khớp với bộ lọc hiện tại
          </div>
          <button
            type="button"
            onClick={onResetFilters}
            className="sv-btn h-[30px] px-3 text-xs text-[var(--sv-accent)]"
          >
            Xóa bộ lọc
          </button>
        </div>
      ) : (
        <>
          {/* Custom Groups (top) */}
          {visibleGroups.length > 0 && (
            <div className="space-y-3">
              {visibleGroups.map(({ group, channels: groupChannels }, idx) => (
                <ChannelGroupBar
                  key={group.id}
                  group={group}
                  channels={groupChannels}
                  expanded={isFiltering ? true : !group.collapsed}
                  isFiltering={isFiltering}
                  canMoveUp={idx > 0}
                  canMoveDown={idx < visibleGroups.length - 1}
                  draggingChannelId={draggingChannelId}
                  draggingGroupId={draggingGroupId}
                  onToggle={(id) =>
                    onUpdateGroups((prev) =>
                      toggleChannelGroupCollapsed(prev, id)
                    )
                  }
                  onOpenPicker={(g) => setPickerGroupId(g.id)}
                  onRename={(id, name) =>
                    onUpdateGroups((prev) => renameChannelGroup(prev, id, name))
                  }
                  onMove={(id, dir) =>
                    onUpdateGroups((prev) => moveChannelGroup(prev, id, dir))
                  }
                  onDelete={(id) =>
                    onUpdateGroups((prev) => deleteChannelGroup(prev, id))
                  }
                  onDropChannel={handleDropChannelToGroup}
                  onDragStartGroup={setDraggingGroupId}
                  onDragEndGroup={() => setDraggingGroupId(null)}
                  onDropGroup={(srcId, dstId) => {
                    setDraggingGroupId(null);
                    onUpdateGroups((prev) =>
                      reorderChannelGroups(prev, srcId, dstId)
                    );
                  }}
                >
                  {groupChannels.map((ch, cIdx) => (
                    <div
                      key={ch.id}
                      className="sv-stagger-item"
                      style={
                        {
                          "--sv-idx": cIdx,
                          contentVisibility: "auto",
                          containIntrinsicSize: "auto 120px",
                        } as React.CSSProperties
                      }
                    >
                      {renderChannelCard(ch, {
                        inGroup: true,
                        onRemoveFromGroup: handleRemoveFromGroup,
                        onDragStartChannel: setDraggingChannelId,
                        onDragEndChannel: handleDragEndChannel,
                      })}
                    </div>
                  ))}
                </ChannelGroupBar>
              ))}
            </div>
          )}

          {/* Ungrouped Channels (freely below groups) + Dropzone when dragging out of a group */}
          {(partition.ungrouped.length > 0 || draggingGroupedChannel) && (
            <div
              onDragOver={handleUngroupDragOver}
              onDragLeave={handleUngroupDragLeave}
              onDrop={handleUngroupDrop}
              className={`space-y-3 rounded-xl transition-colors ${
                isUngroupDropOver
                  ? "bg-amber-500/[0.06] ring-1 ring-amber-400/55 p-2 -m-2"
                  : ""
              }`}
            >
              {draggingGroupedChannel && (
                <div
                  className={`rounded-[12px] border border-dashed px-3.5 py-2.5 text-center text-xs transition-colors ${
                    isUngroupDropOver
                      ? "border-[var(--sv-border-strong)] bg-[var(--sv-glass-pill)] text-[var(--sv-ink)]"
                      : "border-[var(--sv-border-strong)] sv-well text-[var(--sv-ink-3)]"
                  }`}
                >
                  Thả thẻ kênh vào đây để tách khỏi nhóm
                </div>
              )}

              {partition.ungrouped.map((ch, uIdx) => (
                <div
                  key={ch.id}
                  className="sv-stagger-item"
                  style={
                    {
                      "--sv-idx": uIdx,
                      contentVisibility: "auto",
                      containIntrinsicSize: "auto 120px",
                    } as React.CSSProperties
                  }
                >
                  {renderChannelCard(ch, {
                    inGroup: false,
                    onDragStartChannel: setDraggingChannelId,
                    onDragEndChannel: handleDragEndChannel,
                  })}
                </div>
              ))}
            </div>
          )}
        </>
      )}

      <ChannelGroupPickerModal
        open={pickerGroup !== null}
        group={pickerGroup}
        channels={channels}
        allGroups={groups}
        onSave={(groupId, selectedIds) =>
          onUpdateGroups((prev) =>
            setGroupChannelMembership(prev, groupId, selectedIds)
          )
        }
        onClose={() => setPickerGroupId(null)}
      />
    </div>
  );
}
