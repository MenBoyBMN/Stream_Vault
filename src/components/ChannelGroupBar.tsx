import { useEffect, useRef, useState, type DragEvent, type ReactNode } from "react";
import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronRight,
  Pencil,
  Plus,
  Trash2,
  X,
} from "lucide-react";
import { summarizeGroupLiveCounts } from "../lib/channelGroups";
import type { Channel, ChannelGroup } from "../types";

export const CHANNEL_DRAG_MIME = "application/x-streamvault-channel";
export const GROUP_DRAG_MIME = "application/x-streamvault-group";

interface ChannelGroupBarProps {
  group: ChannelGroup;
  channels: Channel[];
  expanded: boolean;
  isFiltering: boolean;
  canMoveUp: boolean;
  canMoveDown: boolean;
  draggingChannelId: string | null;
  draggingGroupId: string | null;
  onToggle: (groupId: string) => void;
  onOpenPicker: (group: ChannelGroup) => void;
  onRename: (groupId: string, newName: string) => void;
  onMove: (groupId: string, direction: "up" | "down") => void;
  onDelete: (groupId: string) => void;
  onDropChannel: (groupId: string, channelId: string) => void;
  onDragStartGroup: (groupId: string) => void;
  onDragEndGroup: () => void;
  onDropGroup: (sourceGroupId: string, targetGroupId: string) => void;
  children: ReactNode;
}

export function ChannelGroupBar({
  group,
  channels,
  expanded,
  isFiltering,
  canMoveUp,
  canMoveDown,
  draggingChannelId,
  draggingGroupId,
  onToggle,
  onOpenPicker,
  onRename,
  onMove,
  onDelete,
  onDropChannel,
  onDragStartGroup,
  onDragEndGroup,
  onDropGroup,
  children,
}: ChannelGroupBarProps) {
  const [renaming, setRenaming] = useState(false);
  const [draftName, setDraftName] = useState(group.name);
  const [isChannelDragOver, setIsChannelDragOver] = useState(false);
  const [isGroupDragOver, setIsGroupDragOver] = useState(false);
  const renameInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    setDraftName(group.name);
  }, [group.name]);

  useEffect(() => {
    if (renaming) {
      renameInputRef.current?.focus();
      renameInputRef.current?.select();
    }
  }, [renaming]);

  useEffect(() => {
    if (!draggingChannelId) setIsChannelDragOver(false);
  }, [draggingChannelId]);

  useEffect(() => {
    if (!draggingGroupId) setIsGroupDragOver(false);
  }, [draggingGroupId]);

  const { recordingCount, pendingCount } = summarizeGroupLiveCounts(channels);

  const commitRename = () => {
    const trimmed = draftName.trim();
    if (trimmed && trimmed !== group.name) {
      onRename(group.id, trimmed);
    } else {
      setDraftName(group.name);
    }
    setRenaming(false);
  };

  const cancelRename = () => {
    setDraftName(group.name);
    setRenaming(false);
  };

  const extractChannelId = (e: DragEvent): string | null => {
    const fromMime = e.dataTransfer.getData(CHANNEL_DRAG_MIME);
    if (fromMime) return fromMime;
    if (draggingChannelId) return draggingChannelId;
    return null;
  };

  const extractGroupId = (e: DragEvent): string | null => {
    const fromMime = e.dataTransfer.getData(GROUP_DRAG_MIME);
    if (fromMime) return fromMime;
    if (draggingGroupId) return draggingGroupId;
    return null;
  };

  const hasChannelPayload = (e: DragEvent): boolean =>
    Boolean(draggingChannelId) ||
    Array.from(e.dataTransfer.types).includes(CHANNEL_DRAG_MIME);

  const hasGroupPayload = (e: DragEvent): boolean =>
    Boolean(draggingGroupId && draggingGroupId !== group.id) ||
    Array.from(e.dataTransfer.types).includes(GROUP_DRAG_MIME);

  const handleSectionDragOver = (e: DragEvent<HTMLElement>) => {
    if (hasChannelPayload(e)) {
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
      if (!isChannelDragOver) setIsChannelDragOver(true);
    }
  };

  const handleSectionDragLeave = (e: DragEvent<HTMLElement>) => {
    const related = e.relatedTarget as Node | null;
    if (!related || !e.currentTarget.contains(related)) {
      setIsChannelDragOver(false);
    }
  };

  const handleSectionDrop = (e: DragEvent<HTMLElement>) => {
    const channelId = extractChannelId(e);
    if (channelId) {
      e.preventDefault();
      e.stopPropagation();
      setIsChannelDragOver(false);
      onDropChannel(group.id, channelId);
    }
  };

  const handleBarDragStart = (e: DragEvent<HTMLDivElement>) => {
    if (renaming || isFiltering) {
      e.preventDefault();
      return;
    }
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, button")) {
      e.preventDefault();
      return;
    }
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData(GROUP_DRAG_MIME, group.id);
    onDragStartGroup(group.id);
  };

  const handleBarDragOver = (e: DragEvent<HTMLDivElement>) => {
    if (hasChannelPayload(e)) {
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
      if (!isChannelDragOver) setIsChannelDragOver(true);
      return;
    }
    if (hasGroupPayload(e)) {
      e.preventDefault();
      e.stopPropagation();
      e.dataTransfer.dropEffect = "move";
      if (!isGroupDragOver) setIsGroupDragOver(true);
    }
  };

  const handleBarDragLeave = (e: DragEvent<HTMLDivElement>) => {
    const related = e.relatedTarget as Node | null;
    if (!related || !e.currentTarget.contains(related)) {
      setIsGroupDragOver(false);
    }
  };

  const handleBarDrop = (e: DragEvent<HTMLDivElement>) => {
    const channelId = extractChannelId(e);
    if (channelId) {
      e.preventDefault();
      e.stopPropagation();
      setIsChannelDragOver(false);
      onDropChannel(group.id, channelId);
      return;
    }
    const sourceGroupId = extractGroupId(e);
    if (sourceGroupId && sourceGroupId !== group.id) {
      e.preventDefault();
      e.stopPropagation();
      setIsGroupDragOver(false);
      onDropGroup(sourceGroupId, group.id);
    }
  };

  return (
    <section
      aria-label={`Nhóm ${group.name}`}
      onDragOver={handleSectionDragOver}
      onDragLeave={handleSectionDragLeave}
      onDrop={handleSectionDrop}
      className={`rounded-xl transition-colors ${
        isChannelDragOver
          ? "bg-teal-500/[0.06] ring-1 ring-teal-400/55 p-1.5 -m-1.5"
          : ""
      }`}
    >
      {/* Slim File Explorer-style Group Header Bar */}
      <div
        draggable={!renaming && !isFiltering}
        onDragStart={handleBarDragStart}
        onDragEnd={onDragEndGroup}
        onDragOver={handleBarDragOver}
        onDragLeave={handleBarDragLeave}
        onDrop={handleBarDrop}
        className={`w-full min-h-7 px-1.5 rounded-md flex items-center gap-2 select-none group/groupbar transition-colors ${
          isGroupDragOver
            ? "bg-teal-500/15 ring-1 ring-teal-400/60"
            : isChannelDragOver
            ? "bg-teal-500/12"
            : "hover:bg-white/[0.035]"
        }`}
      >
        {renaming ? (
          <div className="flex items-center gap-1.5 py-0.5 flex-1 max-w-sm">
            <input
              ref={renameInputRef}
              type="text"
              value={draftName}
              aria-label="Đổi tên nhóm"
              onChange={(e) => setDraftName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  commitRename();
                } else if (e.key === "Escape") {
                  e.preventDefault();
                  cancelRename();
                }
              }}
              onBlur={commitRename}
              className="flex-1 min-w-0 h-6 px-2 rounded sv-input text-xs text-zinc-100"
            />
            <button
              type="button"
              onMouseDown={(e) => e.preventDefault()}
              onClick={commitRename}
              aria-label="Lưu tên nhóm"
              className="p-1 rounded bg-teal-500/20 text-teal-300 hover:bg-teal-500/30 cursor-pointer"
            >
              <Check className="w-3 h-3" />
            </button>
            <button
              type="button"
              onMouseDown={(e) => e.preventDefault()}
              onClick={cancelRename}
              aria-label="Hủy đổi tên"
              className="p-1 rounded bg-white/[0.06] text-zinc-400 hover:text-zinc-200 cursor-pointer"
            >
              <X className="w-3 h-3" />
            </button>
          </div>
        ) : (
          <>
            <button
              type="button"
              aria-expanded={expanded}
              onClick={() => onToggle(group.id)}
              className="flex items-center gap-2 min-w-0 py-1 text-left cursor-pointer"
            >
              <ChevronRight
                className={`w-3.5 h-3.5 shrink-0 transition-transform duration-150 ${
                  expanded
                    ? "rotate-90 text-teal-400"
                    : "text-zinc-500 group-hover/groupbar:text-zinc-300"
                }`}
              />
              <span
                className={`text-xs font-medium tracking-tight truncate max-w-[260px] transition-colors ${
                  expanded
                    ? "text-zinc-100"
                    : "text-zinc-400 group-hover/groupbar:text-zinc-200"
                }`}
              >
                {group.name}
              </span>
              <span
                className={`text-[10px] font-mono tabular-nums px-1.5 py-px rounded border shrink-0 transition-colors ${
                  expanded
                    ? "bg-teal-500/12 text-teal-300 border-teal-500/25"
                    : "bg-white/[0.04] text-zinc-500 border-white/[0.07] group-hover/groupbar:text-zinc-300 group-hover/groupbar:border-white/[0.12]"
                }`}
              >
                {channels.length}
              </span>
            </button>

            {recordingCount > 0 && (
              <span className="inline-flex items-center gap-1 text-[10px] font-mono tabular-nums px-1.5 py-px rounded bg-rose-500/15 text-rose-300 border border-rose-500/30 shrink-0">
                <span className="w-1.5 h-1.5 rounded-full bg-rose-400 animate-pulse" />
                {recordingCount} quay
              </span>
            )}

            {pendingCount > 0 && (
              <span className="inline-flex items-center gap-1 text-[10px] font-mono tabular-nums px-1.5 py-px rounded bg-amber-500/15 text-amber-300 border border-amber-500/30 shrink-0">
                <span className="w-1.5 h-1.5 rounded-full bg-amber-400 animate-pulse" />
                {pendingCount} duyệt
              </span>
            )}

            <button
              type="button"
              tabIndex={-1}
              aria-hidden="true"
              onClick={() => onToggle(group.id)}
              className="flex-1 h-5 flex items-center cursor-pointer focus:outline-none"
            >
              <span
                className={`h-px w-full transition-colors ${
                  isChannelDragOver
                    ? "bg-teal-400/60"
                    : expanded
                    ? "bg-teal-500/20 group-hover/groupbar:bg-teal-500/35"
                    : "bg-white/[0.07] group-hover/groupbar:bg-white/[0.14]"
                }`}
              />
            </button>

            <div className="flex items-center gap-0.5 shrink-0">
              {!isFiltering && (
                <div className="flex items-center gap-0.5 opacity-0 group-hover/groupbar:opacity-100 focus-within:opacity-100 transition-opacity">
                  <button
                    type="button"
                    disabled={!canMoveUp}
                    onClick={() => onMove(group.id, "up")}
                    title="Đưa nhóm lên trên"
                    aria-label={`Đưa nhóm ${group.name} lên trên`}
                    className="w-5 h-5 rounded flex items-center justify-center text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.08] disabled:opacity-25 disabled:pointer-events-none cursor-pointer"
                  >
                    <ArrowUp className="w-3 h-3" />
                  </button>
                  <button
                    type="button"
                    disabled={!canMoveDown}
                    onClick={() => onMove(group.id, "down")}
                    title="Đưa nhóm xuống dưới"
                    aria-label={`Đưa nhóm ${group.name} xuống dưới`}
                    className="w-5 h-5 rounded flex items-center justify-center text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.08] disabled:opacity-25 disabled:pointer-events-none cursor-pointer"
                  >
                    <ArrowDown className="w-3 h-3" />
                  </button>
                  <button
                    type="button"
                    onClick={() => setRenaming(true)}
                    title="Đổi tên nhóm"
                    aria-label={`Đổi tên nhóm ${group.name}`}
                    className="w-5 h-5 rounded flex items-center justify-center text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.08] cursor-pointer"
                  >
                    <Pencil className="w-3 h-3" />
                  </button>
                  <button
                    type="button"
                    onClick={() => onDelete(group.id)}
                    title="Xóa nhóm (các kênh bên trong sẽ trở về danh sách tự do)"
                    aria-label={`Xóa nhóm ${group.name}`}
                    className="w-5 h-5 rounded flex items-center justify-center text-zinc-400 hover:text-rose-300 hover:bg-rose-500/15 cursor-pointer"
                  >
                    <Trash2 className="w-3 h-3" />
                  </button>
                </div>
              )}

              <button
                type="button"
                onClick={() => onOpenPicker(group)}
                title={`Thêm hoặc chọn kênh cho nhóm ${group.name}`}
                aria-label={`Thêm kênh vào nhóm ${group.name}`}
                className="w-5 h-5 rounded flex items-center justify-center text-zinc-400 hover:text-teal-300 hover:bg-teal-500/15 opacity-75 group-hover/groupbar:opacity-100 transition-colors cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
              </button>
            </div>
          </>
        )}
      </div>

      {/* Group Content */}
      {expanded && (
        <div className="mt-2">
          {channels.length === 0 ? (
            <div
              className={`rounded-xl border border-dashed px-3.5 py-2.5 flex items-center justify-between gap-3 transition-colors ${
                isChannelDragOver
                  ? "border-teal-400/60 bg-teal-500/[0.09] text-teal-200"
                  : "border-white/[0.1] bg-[#0D1017]/60 text-zinc-400"
              }`}
            >
              <span className="text-xs">
                Nhóm chưa có kênh — kéo thẻ kênh vào đây hoặc bấm{" "}
                <span className="font-mono text-zinc-300">+</span> để thêm kênh
              </span>
              <button
                type="button"
                onClick={() => onOpenPicker(group)}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-md bg-white/[0.05] hover:bg-teal-500/15 border border-white/[0.08] hover:border-teal-500/30 text-[11px] font-medium text-zinc-200 hover:text-teal-200 transition-colors shrink-0 cursor-pointer"
              >
                <Plus className="w-3 h-3" />
                <span>Chọn kênh</span>
              </button>
            </div>
          ) : (
            <div className="space-y-2.5">{children}</div>
          )}
        </div>
      )}
    </section>
  );
}
