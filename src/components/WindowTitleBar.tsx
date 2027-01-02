import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { SvLogoIcon } from "./icons/StreamVaultIcons";

interface WindowTitleBarProps {
  ghostMode?: boolean;
  recordingCount: number;
  pendingApprovalCount: number;
  pinEnabled?: boolean;
  onLockApp?: () => void;
}

export function WindowTitleBar({
  ghostMode = false,
  recordingCount,
  pendingApprovalCount,
  pinEnabled = false,
  onLockApp,
}: WindowTitleBarProps) {
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;
    let resizeTimer: number | null = null;
    try {
      const win = getCurrentWindow();
      win
        .isMaximized()
        .then((m) => {
          if (active) setIsMaximized(m);
        })
        .catch(() => {});
      win
        .onResized(() => {
          if (resizeTimer !== null) window.clearTimeout(resizeTimer);
          resizeTimer = window.setTimeout(() => {
            resizeTimer = null;
            win
              .isMaximized()
              .then((m) => {
                if (active) setIsMaximized(m);
              })
              .catch(() => {});
          }, 100);
        })
        .then((fn) => {
          if (active) {
            unlisten = fn;
          } else {
            fn();
          }
        })
        .catch(() => {});
    } catch {
      // Browser preview without Tauri runtime
    }
    return () => {
      active = false;
      if (resizeTimer !== null) window.clearTimeout(resizeTimer);
      if (unlisten) unlisten();
    };
  }, []);

  const handleMinimize = () => {
    try {
      getCurrentWindow().minimize().catch(() => {});
    } catch {
      // Ignore outside Tauri
    }
  };

  const handleToggleMaximize = () => {
    try {
      getCurrentWindow().toggleMaximize().catch(() => {});
    } catch {
      // Ignore outside Tauri
    }
  };

  const handleClose = () => {
    try {
      getCurrentWindow().close().catch(() => {});
    } catch {
      // Ignore outside Tauri
    }
  };

  return (
    <header
      data-tauri-drag-region
      onDoubleClick={(e) => {
        const target = e.target as HTMLElement | null;
        if (target?.closest("button")) return;
        handleToggleMaximize();
      }}
      className="relative z-30 h-[34px] shrink-0 flex items-center justify-between pl-3 pr-1.5 select-none"
    >
      {/* Left: Miniature brand mark + live status badge (draggable) */}
      <div
        data-tauri-drag-region
        className="flex items-center gap-2 min-w-0 flex-1 h-full"
      >
        <span
          data-tauri-drag-region
          className="w-[18px] h-[18px] rounded-[6px] flex items-center justify-center shrink-0 transition-colors"
          style={{
            background:
              recordingCount > 0
                ? "var(--sv-rec)"
                : "linear-gradient(145deg, var(--sv-accent), var(--sv-accent-2))",
            color: "var(--sv-ink-inv)",
          }}
        >
          <SvLogoIcon className="w-[11px] h-[11px]" />
        </span>

        <span
          data-tauri-drag-region
          className="text-[11.5px] font-semibold tracking-tight text-[var(--sv-ink-2)] truncate"
        >
          {ghostMode ? "Background Sync" : "StreamVault"}
        </span>

        {recordingCount > 0 && (
          <span
            data-tauri-drag-region
            className="inline-flex items-center gap-1.5 px-2 py-[1px] rounded-full text-[10px] font-num font-semibold border border-[var(--sv-border)] bg-[var(--sv-tag-bg)] text-[var(--sv-ink)]"
          >
            <span className="w-1.5 h-1.5 rounded-full bg-[var(--sv-rec)] animate-pulse" />
            REC {recordingCount}
          </span>
        )}

        {pendingApprovalCount > 0 && (
          <span
            data-tauri-drag-region
            className="inline-flex items-center gap-1.5 px-2 py-[1px] rounded-full text-[10px] font-num font-medium border border-[var(--sv-border)] bg-[var(--sv-tag-bg)] text-[var(--sv-ink-2)]"
          >
            <span className="w-1.5 h-1.5 rounded-full bg-[var(--sv-pend)]" />
            {pendingApprovalCount} chờ duyệt
          </span>
        )}
      </div>

      {/* Right: Custom integrated window controls */}
      <div className="flex items-center gap-0.5 shrink-0 h-full py-[4px]">
        {pinEnabled && onLockApp && (
          <button
            type="button"
            onClick={onLockApp}
            aria-label="Khóa ứng dụng"
            title="Khóa nhanh bằng PIN"
            className="w-[34px] h-[26px] rounded-[7px] flex items-center justify-center text-[var(--sv-ink-3)] hover:text-[var(--sv-accent)] hover:bg-[var(--sv-glass-pill)] active:scale-95 transition-[background-color,color,transform] duration-150 cursor-pointer"
          >
            <svg viewBox="0 0 16 16" fill="none" className="w-3 h-3" aria-hidden="true">
              <rect x="3" y="7" width="10" height="7" rx="1.5" stroke="currentColor" strokeWidth="1.4" />
              <path d="M5 7V5a3 3 0 0 1 6 0v2" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
            </svg>
          </button>
        )}
        <button
          type="button"
          onClick={handleMinimize}
          aria-label="Thu nhỏ cửa sổ"
          title="Thu nhỏ"
          className="w-[34px] h-[26px] rounded-[7px] flex items-center justify-center text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-pill)] active:scale-95 transition-[background-color,color,transform] duration-150 cursor-pointer"
        >
          <svg
            viewBox="0 0 12 12"
            fill="none"
            className="w-3 h-3"
            aria-hidden="true"
          >
            <path
              d="M2.25 6h7.5"
              stroke="currentColor"
              strokeWidth="1.25"
              strokeLinecap="round"
            />
          </svg>
        </button>

        <button
          type="button"
          onClick={handleToggleMaximize}
          aria-label={
            isMaximized
              ? "Khôi phục kích thước cửa sổ"
              : "Phóng to cửa sổ"
          }
          title={isMaximized ? "Khôi phục" : "Phóng to"}
          className="w-[34px] h-[26px] rounded-[7px] flex items-center justify-center text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-pill)] active:scale-95 transition-[background-color,color,transform] duration-150 cursor-pointer"
        >
          {isMaximized ? (
            <svg
              viewBox="0 0 12 12"
              fill="none"
              className="w-[11px] h-[11px]"
              aria-hidden="true"
            >
              <rect
                x="2"
                y="3.75"
                width="6.25"
                height="6.25"
                rx="1.2"
                stroke="currentColor"
                strokeWidth="1.2"
              />
              <path
                d="M4 3.75V2.9A1.15 1.15 0 0 1 5.15 1.75H9.1a1.15 1.15 0 0 1 1.15 1.15v3.95A1.15 1.15 0 0 1 9.1 8H8.25"
                stroke="currentColor"
                strokeWidth="1.2"
                strokeLinecap="round"
              />
            </svg>
          ) : (
            <svg
              viewBox="0 0 12 12"
              fill="none"
              className="w-[11px] h-[11px]"
              aria-hidden="true"
            >
              <rect
                x="2.1"
                y="2.1"
                width="7.8"
                height="7.8"
                rx="1.4"
                stroke="currentColor"
                strokeWidth="1.25"
              />
            </svg>
          )}
        </button>

        <button
          type="button"
          onClick={handleClose}
          aria-label="Đóng cửa sổ"
          title="Đóng (thu nhỏ xuống khay hệ thống)"
          className="w-[34px] h-[26px] rounded-[7px] flex items-center justify-center text-[var(--sv-ink-3)] hover:text-white hover:bg-[var(--sv-rec)] active:scale-95 transition-[background-color,color,transform] duration-150 cursor-pointer"
        >
          <svg
            viewBox="0 0 12 12"
            fill="none"
            className="w-3 h-3"
            aria-hidden="true"
          >
            <path
              d="M2.6 2.6 9.4 9.4M9.4 2.6 2.6 9.4"
              stroke="currentColor"
              strokeWidth="1.3"
              strokeLinecap="round"
            />
          </svg>
        </button>
      </div>
    </header>
  );
}
