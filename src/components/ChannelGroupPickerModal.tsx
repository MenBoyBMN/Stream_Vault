import { useEffect, useId, useMemo, useState } from "react";
import { Check, FolderInput, Search, X } from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { platformMeta, statusMeta } from "../lib/format";
import { ModalPortal } from "./ui/ModalPortal";
import type { Channel, ChannelGroup } from "../types";

interface ChannelGroupPickerModalProps {
  open: boolean;
  group: ChannelGroup | null;
  channels: Channel[];
  allGroups: ChannelGroup[];
  onSave: (groupId: string, selectedChannelIds: string[]) => void;
  onClose: () => void;
}

type PickerScope = "all" | "ungrouped" | "otherGroup" | "currentGroup";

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
  const [scope, setScope] = useState<PickerScope>("all");
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());

  useEscapeKey(open, onClose);

  const groupId = group?.id ?? null;
  useEffect(() => {
    if (open && group) {
      const validIds = new Set(channels.map((c) => c.id));
      setSelectedIds(new Set(group.channelIds.filter((id) => validIds.has(id))));
      setQuery("");
      setScope("all");
    }
    // Reset only when opening or switching to a different group so live updates don't wipe selections.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, groupId]);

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

  const partitioned = useMemo(() => {
    if (!group) {
      return {
        ungrouped: [] as Channel[],
        otherGroup: [] as Channel[],
        currentGroup: [] as Channel[],
      };
    }
    const currentSet = new Set(group.channelIds);
    const q = query.trim().toLowerCase();

    const matching = channels.filter((ch) => {
      if (!q) return true;
      const otherGroupName =
        channelOtherGroupMap.get(ch.id)?.name.toLowerCase() ?? "";
      return (
        ch.displayName.toLowerCase().includes(q) ||
        ch.url.toLowerCase().includes(q) ||
        ch.streamerSlug.toLowerCase().includes(q) ||
        platformMeta(ch.platform).label.toLowerCase().includes(q) ||
        otherGroupName.includes(q)
      );
    });

    const ungrouped: Channel[] = [];
    const otherGroup: Channel[] = [];
    const currentGroup: Channel[] = [];

    for (const ch of matching) {
      if (currentSet.has(ch.id)) {
        currentGroup.push(ch);
      } else if (channelOtherGroupMap.has(ch.id)) {
        otherGroup.push(ch);
      } else {
        ungrouped.push(ch);
      }
    }

    return { ungrouped, otherGroup, currentGroup };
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

  // Order strictly: 1) Ungrouped -> 2) Other groups -> 3) Already in this group
  const sections: {
    id: Exclude<PickerScope, "all">;
    title: string;
    subtitle: string;
    items: Channel[];
    headerClass: string;
  }[] = [
    {
      id: "ungrouped",
      title: "Ngoài nhóm (Chưa thuộc nhóm nào)",
      subtitle: "Ưu tiên hiển thị để thêm nhanh",
      items: partitioned.ungrouped,
      headerClass: "text-[var(--sv-ink-2)] border-[var(--sv-border)] bg-[var(--sv-bg-well)]",
    },
    {
      id: "otherGroup",
      title: "Đang ở nhóm khác",
      subtitle: "Tick để chuyển từ nhóm cũ sang nhóm này",
      items: partitioned.otherGroup,
      headerClass: "text-[var(--sv-ink-2)] border-[var(--sv-border)] bg-[var(--sv-bg-well)]",
    },
    {
      id: "currentGroup",
      title: `Đã có trong nhóm "${group.name}"`,
      subtitle: "Bỏ tick nếu muốn gỡ khỏi nhóm",
      items: partitioned.currentGroup,
      headerClass: "text-[var(--sv-ink-2)] border-[var(--sv-border)] bg-[var(--sv-bg-well)]",
    },
  ];

  const visibleSections = sections.filter(
    (s) => s.items.length > 0 && (scope === "all" || scope === s.id)
  );

  const totalVisible = visibleSections.reduce(
    (sum, sec) => sum + sec.items.length,
    0
  );

  return (
    <ModalPortal>
      <div
        onClick={onClose}
        className="fixed inset-0 z-50 bg-[var(--sv-overlay)] flex items-center justify-center p-4 sv-backdrop-in"
      >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-xl rounded-[16px] sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl overflow-hidden max-h-[82vh] flex flex-col sv-modal-in"
      >
        <div className="flex items-center justify-between px-4 py-3.5 border-b border-[var(--sv-border)] sv-glass-float">
          <div className="min-w-0">
            <h2 id={titleId} className="text-sm font-semibold text-[var(--sv-ink)] truncate">
              Chọn kênh cho nhóm “{group.name}”
            </h2>
            <p className="text-[11px] text-[var(--sv-ink-3)] mt-0.5">
              Kênh chưa có nhóm hiển thị trước, tiếp theo là kênh ở nhóm khác và kênh đang trong nhóm này.
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng cửa sổ chọn kênh"
            className="p-1.5 rounded-lg hover:bg-[var(--sv-glass-card-hover)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer shrink-0"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-3 border-b border-[var(--sv-border)] space-y-2.5">
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-[var(--sv-ink-3)] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              type="text"
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Tìm tên kênh, URL, nền tảng hoặc tên nhóm..."
              className="w-full pl-8 pr-7 py-1.5 rounded-lg sv-input text-xs placeholder:text-[var(--sv-ink-3)]"
            />
            {query && (
              <button
                type="button"
                onClick={() => setQuery("")}
                aria-label="Xóa từ khóa tìm kênh"
                className="absolute right-2 top-1/2 -translate-y-1/2 p-0.5 rounded text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] cursor-pointer"
              >
                <X className="w-3 h-3" />
              </button>
            )}
          </div>

          <div className="flex items-center gap-1.5 flex-wrap">
            {(
              [
                {
                  id: "all",
                  label: "Tất cả",
                  count:
                    partitioned.ungrouped.length +
                    partitioned.otherGroup.length +
                    partitioned.currentGroup.length,
                },
                {
                  id: "ungrouped",
                  label: "Ngoài nhóm",
                  count: partitioned.ungrouped.length,
                },
                {
                  id: "otherGroup",
                  label: "Nhóm khác",
                  count: partitioned.otherGroup.length,
                },
                {
                  id: "currentGroup",
                  label: "Trong nhóm này",
                  count: partitioned.currentGroup.length,
                },
              ] as const
            ).map((tab) => {
              const active = scope === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => setScope(tab.id)}
                  className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-[11px] font-medium border transition-colors cursor-pointer ${
                    active
                      ? "sv-chip-selected"
                      : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                  }`}
                >
                  <span>{tab.label}</span>
                  <span className="font-num text-[10px] opacity-80 tabular-nums">
                    {tab.count}
                  </span>
                </button>
              );
            })}
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-3 space-y-4">
          {totalVisible === 0 ? (
            <div className="text-center text-xs text-[var(--sv-ink-3)] py-8">
              {channels.length === 0
                ? "Chưa có kênh theo dõi nào."
                : "Không tìm thấy kênh phù hợp."}
            </div>
          ) : (
            visibleSections.map((section) => (
              <div
                key={section.id}
                data-picker-section={section.id}
                className="space-y-1.5"
              >
                <div
                  className={`flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg border text-[11px] ${section.headerClass}`}
                >
                  <div className="flex items-center gap-2 min-w-0">
                    <span className="font-semibold truncate">{section.title}</span>
                    <span className="font-num text-[10px] px-1.5 py-px rounded bg-[var(--sv-bg-well)] tabular-nums shrink-0">
                      {section.items.length}
                    </span>
                  </div>
                  <span className="text-[10px] opacity-80 hidden sm:inline shrink-0">
                    {section.subtitle}
                  </span>
                </div>

                {section.items.map((ch) => {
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
                          ? "sv-card-selected"
                          : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] hover:border-[var(--sv-border-strong)]"
                      }`}
                    >
                      <span
                        className={`w-4 h-4 rounded border flex items-center justify-center shrink-0 transition-colors ${
                          checked
                            ? "bg-teal-500 border-teal-400 text-zinc-950"
                            : "bg-[var(--sv-bg-well)] border-[var(--sv-border-strong)]"
                        }`}
                      >
                        {checked && <Check className="w-3 h-3 stroke-[3]" />}
                      </span>

                      <span
                        className={`text-[10px] font-medium px-1.5 py-0.5 rounded border whitespace-nowrap shrink-0 ${pMeta.badgeClass}`}
                      >
                        {pMeta.label}
                      </span>

                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="text-xs font-semibold text-[var(--sv-ink)] truncate">
                            {ch.displayName}
                          </span>
                          <span
                            className={`inline-flex items-center gap-1 text-[10px] px-1.5 py-px rounded border ${sMeta.pillClass}`}
                          >
                            <span
                              className={`w-1.5 h-1.5 rounded-full ${sMeta.dotClass}`}
                            />
                            {sMeta.label}
                          </span>
                          {otherGroup && (
                            <span className="sv-status-chip text-[10px]">
                              <FolderInput className="w-2.5 h-2.5 shrink-0" />
                              <span>Nhóm khác: {otherGroup.name}</span>
                            </span>
                          )}
                        </div>
                        <div className="text-[11px] text-[var(--sv-ink-3)] font-mono truncate mt-0.5">
                          {ch.url}
                        </div>
                      </div>
                    </button>
                  );
                })}
              </div>
            ))
          )}
        </div>

        <div className="flex items-center justify-between gap-3 px-4 py-3 border-t border-[var(--sv-border)] sv-glass-float">
          <span className="text-xs text-[var(--sv-ink-3)] font-num tabular-nums">
            Đã chọn {selectedIds.size} kênh
          </span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onClose}
              className="px-3 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs font-medium text-[var(--sv-ink-2)] cursor-pointer"
            >
              Hủy
            </button>
            <button
              type="button"
              onClick={handleSave}
              className="px-3.5 py-1.5 rounded-lg sv-btn-primary text-xs font-semibold text-white cursor-pointer"
            >
              Lưu thay đổi
            </button>
          </div>
        </div>
      </div>
    </div>
    </ModalPortal>
  );
}
