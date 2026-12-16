import { useEffect, useId, useMemo, useState } from "react";
import { Check, Search, X } from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { platformMeta, statusMeta } from "../lib/format";
import type { Channel, ChannelGroup } from "../types";

interface ChannelGroupPickerModalProps {
  open: boolean;
  group: ChannelGroup | null;
  channels: Channel[];
  allGroups: ChannelGroup[];
  onSave: (groupId: string, selectedChannelIds: string[]) => void;
  onClose: () => void;
}

export function ChannelGroupPickerModal({
  open,
  group,
  channels,
  allGroups,
  onSave,
  onClose,
}: ChannelGroupPickerModalProps) {
  const titleId = useId();
  const [query, setQuery] = useState("");
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());

  useEscapeKey(open, onClose);

  useEffect(() => {
    if (open && group) {
      setSelectedIds(new Set(group.channelIds));
      setQuery("");
    }
  }, [open, group]);

  const channelOtherGroupMap = useMemo(() => {
    const map = new Map<string, ChannelGroup>();
    if (!group) return map;
    for (const g of allGroups) {
      if (g.id === group.id) continue;
      for (const cid of g.channelIds) {
        if (!map.has(cid)) map.set(cid, g);
      }
    }
    return map;
  }, [allGroups, group]);

  const sortedAndFiltered = useMemo(() => {
    if (!group) return [];
    const currentSet = new Set(group.channelIds);
    const q = query.trim().toLowerCase();

    const matching = channels.filter((ch) => {
      if (!q) return true;
      return (
        ch.displayName.toLowerCase().includes(q) ||
        ch.url.toLowerCase().includes(q) ||
        ch.streamerSlug.toLowerCase().includes(q) ||
        platformMeta(ch.platform).label.toLowerCase().includes(q)
      );
    });

    // Order: currently in this group -> ungrouped -> currently in another group
    return [...matching].sort((a, b) => {
      const rank = (ch: Channel) => {
        if (currentSet.has(ch.id)) return 0;
        if (!channelOtherGroupMap.has(ch.id)) return 1;
        return 2;
      };
      return rank(a) - rank(b);
    });
  }, [channels, group, query, channelOtherGroupMap]);

  if (!open || !group) return null;

  const toggleChannel = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const handleSave = () => {
    onSave(group.id, Array.from(selectedIds));
    onClose();
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/80 backdrop-blur-md flex items-center justify-center p-4"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-xl rounded-2xl bg-[#111520] border border-white/[0.1] shadow-2xl overflow-hidden max-h-[82vh] flex flex-col"
      >
        <div className="flex items-center justify-between px-4 py-3.5 border-b border-white/[0.07] bg-[#0D1017]">
          <div className="min-w-0">
            <h2 id={titleId} className="text-sm font-semibold text-zinc-100 truncate">
              Chọn kênh cho nhóm “{group.name}”
            </h2>
            <p className="text-[11px] text-zinc-400 mt-0.5">
              Tick để thêm hoặc chuyển kênh vào nhóm; bỏ tick để gỡ kênh khỏi nhóm.
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng cửa sổ chọn kênh"
            className="p-1.5 rounded-lg hover:bg-white/[0.07] text-zinc-400 hover:text-zinc-100 cursor-pointer shrink-0"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-3 border-b border-white/[0.07]">
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              type="text"
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Tìm tên kênh, URL, nền tảng..."
              className="w-full pl-8 pr-7 py-1.5 rounded-lg sv-input text-xs placeholder:text-zinc-500"
            />
            {query && (
              <button
                type="button"
                onClick={() => setQuery("")}
                aria-label="Xóa từ khóa tìm kênh"
                className="absolute right-2 top-1/2 -translate-y-1/2 p-0.5 rounded text-zinc-500 hover:text-zinc-200 cursor-pointer"
              >
                <X className="w-3 h-3" />
              </button>
            )}
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-3 space-y-1.5">
          {sortedAndFiltered.length === 0 ? (
            <div className="text-center text-xs text-zinc-400 py-8">
              {channels.length === 0
                ? "Chưa có kênh theo dõi nào."
                : "Không tìm thấy kênh phù hợp."}
            </div>
          ) : (
            sortedAndFiltered.map((ch) => {
              const checked = selectedIds.has(ch.id);
              const pMeta = platformMeta(ch.platform);
              const sMeta = statusMeta(ch.status);
              const otherGroup = channelOtherGroupMap.get(ch.id);
              return (
                <button
                  key={ch.id}
                  type="button"
                  role="checkbox"
                  aria-checked={checked}
                  onClick={() => toggleChannel(ch.id)}
                  className={`w-full text-left rounded-lg border px-3 py-2 flex items-center gap-3 transition-colors cursor-pointer ${
                    checked
                      ? "bg-teal-500/[0.08] border-teal-500/40"
                      : "bg-[#0A0D13] border-white/[0.07] hover:border-white/[0.14]"
                  }`}
                >
                  <span
                    className={`w-4 h-4 rounded border flex items-center justify-center shrink-0 transition-colors ${
                      checked
                        ? "bg-teal-500 border-teal-400 text-zinc-950"
                        : "bg-white/[0.03] border-white/[0.2]"
                    }`}
                  >
                    {checked && <Check className="w-3 h-3 stroke-[3]" />}
                  </span>

                  <span
                    className={`text-[10px] font-mono font-bold px-1.5 py-0.5 rounded border shrink-0 ${pMeta.badgeClass}`}
                  >
                    {pMeta.tag}
                  </span>

                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2 flex-wrap">
                      <span className="text-xs font-semibold text-zinc-100 truncate">
                        {ch.displayName}
                      </span>
                      <span
                        className={`inline-flex items-center gap-1 text-[10px] px-1.5 py-px rounded border ${sMeta.pillClass}`}
                      >
                        <span className={`w-1.5 h-1.5 rounded-full ${sMeta.dotClass}`} />
                        {sMeta.label}
                      </span>
                      {otherGroup && (
                        <span className="text-[10px] px-1.5 py-px rounded bg-white/[0.05] text-zinc-400 border border-white/[0.08]">
                          Đang ở: {otherGroup.name}
                        </span>
                      )}
                    </div>
                    <div className="text-[11px] text-zinc-500 font-mono truncate mt-0.5">
                      {ch.url}
                    </div>
                  </div>
                </button>
              );
            })
          )}
        </div>

        <div className="flex items-center justify-between gap-3 px-4 py-3 border-t border-white/[0.07] bg-[#0D1017]">
          <span className="text-xs text-zinc-400 font-mono tabular-nums">
            Đã chọn {selectedIds.size} kênh
          </span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onClose}
              className="px-3 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs font-medium text-zinc-300 cursor-pointer"
            >
              Hủy
            </button>
            <button
              type="button"
              onClick={handleSave}
              className="px-3.5 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-semibold text-white cursor-pointer"
            >
              Lưu thay đổi
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
