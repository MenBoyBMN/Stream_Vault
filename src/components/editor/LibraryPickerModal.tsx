import { useId, useMemo } from "react";
import { Film, X } from "lucide-react";
import { useDateGroupCollapse } from "../../hooks/useDateGroupCollapse";
import { groupByRecordingDate } from "../../lib/dateGroups";
import {
  formatBytes,
  formatDateTime,
  formatDuration,
  platformMeta,
} from "../../lib/format";
import { DateGroupSection, DateGroupToggleAllButton } from "../DateGroupSection";
import { VideoThumbnail } from "../VideoThumbnail";
import { ModalPortal } from "../ui/ModalPortal";
import type { RecordingEntry } from "../../types";

interface LibraryPickerModalProps {
  open: boolean;
  recordings: RecordingEntry[];
  previewPort: number;
  search: string;
  onSearchChange: (value: string) => void;
  onSelect: (rec: RecordingEntry) => void;
  onClose: () => void;
}

export function LibraryPickerModal({
  open,
  recordings,
  previewPort,
  search,
  onSearchChange,
  onSelect,
  onClose,
}: LibraryPickerModalProps) {
  const titleId = useId();
  const dateGroups = useMemo(
    () => groupByRecordingDate(recordings, (r) => r.startedAt),
    [recordings]
  );
  const isFiltering = search.trim().length > 0;
  const { isExpanded, toggleGroup, allExpanded, toggleAll } =
    useDateGroupCollapse({
      storageKey: "sv:picker:dateGroups",
      groups: dateGroups,
      defaultExpandedKey: dateGroups[0]?.key ?? null,
      isFiltering,
      filterSignature: search.trim().toLowerCase(),
    });

  if (!open) return null;

  return (
    <ModalPortal>
      <div
        onClick={onClose}
        className="fixed inset-0 z-50 bg-[var(--sv-overlay)] backdrop-blur-md flex items-center justify-center p-4 sv-backdrop-in"
      >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-2xl rounded-[16px] sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl overflow-hidden max-h-[85vh] flex flex-col sv-modal-in"
      >
        <div className="flex items-center justify-between px-4 py-3.5 border-b border-[var(--sv-border)] sv-glass-float">
          <h2 id={titleId} className="text-sm font-semibold text-[var(--sv-ink)]">
            Chọn video từ Thư viện
          </h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng cửa sổ chọn video"
            className="p-1 rounded-lg hover:bg-[var(--sv-glass-card-hover)] text-[var(--sv-ink-3)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-3 border-b border-[var(--sv-border)] flex items-center gap-2">
          <input
            type="text"
            autoFocus
            aria-label="Tìm video theo tên kênh hoặc tên file"
            value={search}
            onChange={(e) => onSearchChange(e.target.value)}
            placeholder="Tìm theo tên kênh hoặc tên file..."
            className="flex-1 min-w-0 px-3 py-1.5 rounded-lg sv-input text-xs"
          />
          {dateGroups.length >= 2 && (
            <DateGroupToggleAllButton
              allExpanded={allExpanded}
              onToggle={toggleAll}
              compact
            />
          )}
        </div>

        <div className="flex-1 overflow-y-auto p-3 space-y-2">
          {dateGroups.length === 0 ? (
            <div className="text-center text-xs text-[var(--sv-ink-3)] py-8">
              Không có video nào trong Thư viện.
            </div>
          ) : (
            dateGroups.map((group) => (
              <DateGroupSection
                key={group.key}
                label={group.label}
                count={group.items.length}
                expanded={isExpanded(group.key)}
                onToggle={() => toggleGroup(group.key)}
                compact
              >
                {group.items.map((rec) => {
                  const pMeta = platformMeta(rec.platform);
                  return (
                    <button
                      key={rec.id}
                      type="button"
                      onClick={() => onSelect(rec)}
                      className="w-full text-left group/thumb rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] hover:border-teal-500/50 p-3 flex items-center justify-between gap-3 cursor-pointer"
                    >
                      <VideoThumbnail
                        recordingId={rec.id}
                        previewPort={previewPort}
                        alt={rec.fileName}
                        className="w-20 aspect-video rounded-md border border-[var(--sv-border)] shrink-0 flex items-center justify-center"
                      >
                        {(hasImage) =>
                          !hasImage ? (
                            <Film className="w-4 h-4 text-[var(--sv-ink-3)]" />
                          ) : null
                        }
                      </VideoThumbnail>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span
                            className={`text-[10px] font-medium px-1.5 py-0.5 rounded border whitespace-nowrap shrink-0 ${
                              rec.isExternal
                                ? "bg-amber-500/20 text-[var(--sv-pend)] border-amber-500/35"
                                : pMeta.badgeClass
                            }`}
                          >
                            {rec.isExternal ? "NGOÀI" : pMeta.label}
                          </span>
                          <span className="text-xs font-semibold text-[var(--sv-ink)] truncate">
                            {rec.channelName}
                          </span>
                          {rec.isExternal ? (
                            <span className="text-[10px] px-1.5 py-0.5 rounded bg-amber-500/15 text-[var(--sv-pend)] border border-amber-500/30">
                              Bên Ngoài
                            </span>
                          ) : rec.isEdited ? (
                            <span className="text-[10px] px-1.5 py-0.5 rounded bg-[var(--sv-accent-soft)] text-[var(--sv-accent)] border border-[var(--sv-accent-line)]">
                              Đã chỉnh sửa
                            </span>
                          ) : null}
                        </div>
                        <div className="text-[11px] text-[var(--sv-ink-3)] mt-1 font-mono truncate">
                          {rec.fileName} • {formatDuration(rec.durationSecs)} •{" "}
                          {formatBytes(rec.fileSizeBytes)} •{" "}
                          {formatDateTime(rec.startedAt)}
                        </div>
                      </div>
                      <span className="px-2.5 py-1 rounded-md bg-[var(--sv-accent-soft)] text-[var(--sv-accent)] text-xs font-medium shrink-0">
                        + Thêm
                      </span>
                    </button>
                  );
                })}
              </DateGroupSection>
            ))
          )}
        </div>
      </div>
    </div>
    </ModalPortal>
  );
}
