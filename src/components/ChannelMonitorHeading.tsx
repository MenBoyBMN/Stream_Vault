import { useEffect, useRef, useState } from "react";
import { Eye, MoreHorizontal } from "lucide-react";
import {
  SvExportIcon,
  SvImportIcon,
  SvPlayIcon,
  SvPlusIcon,
  SvRefreshIcon,
  SvStopIcon,
} from "./icons/StreamVaultIcons";

export interface ChannelMonitorHeadingProps {
  totalChannels: number;
  recordingCount: number;
  stoppableCount: number;
  pausedCount: number;
  globalMonitoringPaused: boolean;
  refreshingAll: boolean;
  stoppingAll: boolean;
  resumingAll: boolean;
  onImport: () => void;
  onExport: () => void;
  onRefreshAll: () => void;
  onStopAll: () => void;
  onResumeAll: () => void;
  onOpenMultiView: () => void;
  onAddChannel: () => void;
}

export function ChannelMonitorHeading({
  totalChannels,
  recordingCount,
  stoppableCount,
  pausedCount,
  globalMonitoringPaused,
  refreshingAll,
  stoppingAll,
  resumingAll,
  onImport,
  onExport,
  onRefreshAll,
  onStopAll,
  onResumeAll,
  onOpenMultiView,
  onAddChannel,
}: ChannelMonitorHeadingProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const menuContainerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const handlePointerDown = (e: MouseEvent) => {
      if (
        menuContainerRef.current &&
        !menuContainerRef.current.contains(e.target as Node)
      ) {
        setMenuOpen(false);
      }
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setMenuOpen(false);
      }
    };
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [menuOpen]);

  const showBulkActions = stoppableCount > 0 || pausedCount > 0;
  const resumeDisabled = resumingAll || globalMonitoringPaused;
  const refreshDisabled =
    refreshingAll || globalMonitoringPaused || totalChannels === 0;

  return (
    <div className="flex items-center justify-between gap-3 flex-wrap">
      <h1 className="text-[21px] font-bold tracking-tight text-[var(--sv-ink)] whitespace-nowrap">
        Trung tâm theo dõi
      </h1>

      <div className="flex items-center gap-1.5 shrink-0 flex-wrap justify-end">
        {stoppableCount > 0 && (
          <button
            type="button"
            onClick={onStopAll}
            disabled={stoppingAll}
            title={`Dừng ghi hình tất cả ${stoppableCount} luồng đang quay`}
            className="sv-btn sv-btn-danger h-[32px] px-2.5 text-xs whitespace-nowrap"
          >
            {stoppingAll ? (
              <SvRefreshIcon className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <SvStopIcon className="w-3.5 h-3.5" />
            )}
            <span>
              {stoppingAll
                ? "Đang dừng..."
                : `Dừng tất cả (${stoppableCount})`}
            </span>
          </button>
        )}

        {pausedCount > 0 && (
          <button
            type="button"
            onClick={onResumeAll}
            disabled={resumeDisabled}
            title={
              globalMonitoringPaused
                ? "Đang tạm dừng quét tự động toàn cục — hãy bật lại quét để quay tiếp tất cả"
                : `Bắt đầu quay tiếp tất cả ${pausedCount} luồng đang bị ngừng`
            }
            className={`sv-btn h-[32px] px-2.5 text-xs whitespace-nowrap ${
              resumeDisabled
                ? ""
                : "text-[var(--sv-ok)] bg-[var(--sv-ok-soft)] border-[var(--sv-ok-line)] hover:bg-[var(--sv-ok-soft)] hover:border-[var(--sv-ok)]"
            }`}
          >
            {resumingAll ? (
              <SvRefreshIcon className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <SvPlayIcon className="w-3.5 h-3.5" />
            )}
            <span>
              {resumingAll
                ? "Đang mở..."
                : `Quay tiếp tất cả (${pausedCount})`}
            </span>
          </button>
        )}

        {showBulkActions && (
          <span
            aria-hidden="true"
            className="hidden sm:block w-px h-4 bg-[var(--sv-border-strong)] mx-0.5"
          />
        )}

        {recordingCount > 0 && (
          <button
            type="button"
            onClick={onOpenMultiView}
            title={`Xem nhiều kênh (${recordingCount})`}
            aria-label={`Xem nhiều kênh (${recordingCount})`}
            className="sv-btn w-[32px] h-[32px] p-0"
          >
            <Eye className="w-4 h-4 text-[var(--sv-accent)]" />
          </button>
        )}

        <button
          type="button"
          onClick={onRefreshAll}
          disabled={refreshDisabled}
          title={
            globalMonitoringPaused
              ? "Đang tạm dừng quét tự động toàn cục"
              : "Làm mới tất cả các kênh đang theo dõi"
          }
          aria-label="Làm mới tất cả các kênh"
          className="sv-btn w-[32px] h-[32px] p-0"
        >
          <SvRefreshIcon
            className={`w-3.5 h-3.5 ${
              refreshingAll
                ? "animate-spin text-[var(--sv-accent)]"
                : "sv-icon-spin-hover"
            }`}
          />
        </button>

        <div ref={menuContainerRef} className="relative">
          <button
            type="button"
            onClick={() => setMenuOpen((prev) => !prev)}
            aria-haspopup="menu"
            aria-expanded={menuOpen}
            aria-label="Thêm thao tác danh sách kênh"
            title="Nạp / Xuất danh sách kênh"
            className={`sv-btn w-[32px] h-[32px] p-0 ${
              menuOpen ? "sv-btn-active" : ""
            }`}
          >
            <MoreHorizontal className="w-4 h-4" />
          </button>

          {menuOpen && (
            <div
              role="menu"
              aria-label="Thao tác danh sách kênh"
              className="absolute right-0 top-full mt-1.5 w-48 rounded-[12px] sv-glass-float p-1 z-40"
            >
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  setMenuOpen(false);
                  onImport();
                }}
                className="w-full flex items-center gap-2 px-2.5 py-2 rounded-[8px] text-xs font-medium text-[var(--sv-ink-2)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-bg-well)] transition-colors cursor-pointer text-left"
              >
                <SvImportIcon className="w-3.5 h-3.5 text-[var(--sv-ink-3)]" />
                <span>Nạp danh sách kênh</span>
              </button>
              <button
                type="button"
                role="menuitem"
                disabled={totalChannels === 0}
                onClick={() => {
                  setMenuOpen(false);
                  onExport();
                }}
                className="w-full flex items-center gap-2 px-2.5 py-2 rounded-[8px] text-xs font-medium text-[var(--sv-ink-2)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-bg-well)] disabled:opacity-45 disabled:cursor-not-allowed transition-colors cursor-pointer text-left"
              >
                <SvExportIcon className="w-3.5 h-3.5 text-[var(--sv-ink-3)]" />
                <span>Xuất danh sách kênh</span>
              </button>
            </div>
          )}
        </div>

        <button
          type="button"
          onClick={onAddChannel}
          className="sv-btn sv-btn-primary h-[32px] px-3.5 text-xs whitespace-nowrap ml-0.5"
        >
          <SvPlusIcon className="w-3.5 h-3.5" />
          <span>Thêm kênh</span>
        </button>
      </div>
    </div>
  );
}
