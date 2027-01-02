import {
  AlertTriangle,
  ArrowRight,
  Download,
  RefreshCw,
  ShieldAlert,
  Sparkles,
  X,
} from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { formatBytes } from "../lib/format";
import type {
  AvailableUpdateInfo,
  UpdateDownloadProgress,
  UpdateStatus,
} from "../hooks/useAppUpdater";
import type { ActiveWorkStatus } from "../types";

interface UpdateModalProps {
  open: boolean;
  status: UpdateStatus;
  update: AvailableUpdateInfo | null;
  progress: UpdateDownloadProgress;
  activeWorkWarning: ActiveWorkStatus | null;
  errorMessage: string | null;
  onInstallNow: () => void;
  onForceStopAndInstall: () => void;
  onDismissActiveWorkWarning: () => void;
  onDefer: () => void;
  onSkipVersion: () => void;
}

export function UpdateModal({
  open,
  status,
  update,
  progress,
  activeWorkWarning,
  errorMessage,
  onInstallNow,
  onForceStopAndInstall,
  onDismissActiveWorkWarning,
  onDefer,
  onSkipVersion,
}: UpdateModalProps) {
  const isBusy =
    status === "preparing" ||
    status === "downloading" ||
    status === "installing";

  useEscapeKey(open && !isBusy, () => {
    if (activeWorkWarning) {
      onDismissActiveWorkWarning();
    } else {
      onDefer();
    }
  });

  if (!open || !update) return null;

  const activeWorkSummaryParts: string[] = [];
  if (activeWorkWarning && activeWorkWarning.activeRecordings > 0) {
    activeWorkSummaryParts.push(
      `${activeWorkWarning.activeRecordings} kênh đang ghi hình`
    );
  }
  if (activeWorkWarning?.activeEditorExport) {
    activeWorkSummaryParts.push("1 tác vụ xuất video đang chạy");
  }
  if (activeWorkWarning?.activeCloudUploads) {
    activeWorkSummaryParts.push("tác vụ tải lên Cloud đang chạy");
  }
  if (activeWorkWarning?.activeVodDownloads) {
    activeWorkSummaryParts.push("tác vụ tải VOD / ghép video đang chạy");
  }

  return (
    <div
      className="fixed inset-0 z-50 bg-[var(--sv-overlay)] flex items-center justify-center p-4 sv-backdrop-in"
      onClick={() => {
        if (!isBusy) onDefer();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="update-modal-title"
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-lg rounded-[16px] sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl overflow-hidden sv-modal-in"
      >
        <div className="flex items-start justify-between gap-3 px-5 py-4 border-b border-[var(--sv-border)] sv-glass-float">
          <div className="flex items-center gap-3 min-w-0">
            <div className="w-10 h-10 rounded-xl sv-icon-box flex items-center justify-center shrink-0">
              <Sparkles className="w-5 h-5 text-[var(--sv-accent)]" />
            </div>
            <div className="min-w-0">
              <h2
                id="update-modal-title"
                className="text-sm font-semibold text-[var(--sv-ink)]"
              >
                Có bản cập nhật mới cho StreamVault
              </h2>
              <div className="flex items-center gap-1.5 text-xs font-mono text-[var(--sv-ink-3)] mt-0.5">
                <span>v{update.currentVersion}</span>
                <ArrowRight className="w-3 h-3 text-[var(--sv-accent)]" />
                <span className="text-[var(--sv-accent)] font-semibold">
                  v{update.version}
                </span>
              </div>
            </div>
          </div>

          {!isBusy && (
            <button
              type="button"
              onClick={onDefer}
              aria-label="Đóng thông báo cập nhật"
              className="p-1.5 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card-hover)] transition-colors cursor-pointer"
            >
              <X className="w-4 h-4" />
            </button>
          )}
        </div>

        <div className="p-5 space-y-4">
          {update.body && update.body.trim().length > 0 ? (
            <div>
              <div className="text-[11px] font-semibold uppercase tracking-wider text-[var(--sv-ink-3)] mb-1.5">
                Ghi chú phát hành
              </div>
              <div className="max-h-48 overflow-y-auto rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-3.5 py-2.5 text-xs text-[var(--sv-ink-2)] whitespace-pre-wrap leading-relaxed">
                {update.body.trim()}
              </div>
            </div>
          ) : (
            <p className="text-xs text-[var(--sv-ink-3)] leading-relaxed">
              Phiên bản mới <strong className="text-[var(--sv-ink-2)]">v{update.version}</strong>{" "}
              đã sẵn sàng. Ứng dụng sẽ tự động tải về, cài đè an toàn và khởi động lại mà không cần gỡ bản cũ.
            </p>
          )}

          {activeWorkWarning && !isBusy && (
            <div className="rounded-xl sv-banner sv-banner-pend p-3.5 space-y-2">
              <div className="flex items-start gap-2.5">
                <ShieldAlert className="w-4 h-4 text-[var(--sv-pend)] shrink-0 mt-0.5" />
                <div className="text-xs text-[var(--sv-ink-2)] leading-relaxed">
                  <div className="font-semibold text-[var(--sv-pend)] mb-0.5">
                    Đang có tác vụ hoạt động ({activeWorkSummaryParts.join(" và ")})
                  </div>
                  Nếu cập nhật ngay, StreamVault sẽ{" "}
                  <strong>dừng an toàn và lưu hoàn chỉnh</strong> các file video đang ghi trước khi cài đè và khởi động lại.
                </div>
              </div>
            </div>
          )}

          {isBusy && (
            <div className="rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-3.5 space-y-2.5">
              <div className="flex items-center justify-between text-xs">
                <span className="flex items-center gap-2 text-[var(--sv-ink-2)] font-medium">
                  <RefreshCw className="w-3.5 h-3.5 text-[var(--sv-accent)] animate-spin" />
                  {status === "preparing"
                    ? "Đang dừng an toàn các phiên ghi hình..."
                    : status === "installing"
                    ? "Đang cài đặt và khởi động lại StreamVault..."
                    : "Đang tải bản cập nhật..."}
                </span>
                {status === "downloading" && progress.percent !== null && (
                  <span className="font-num tabular-nums text-[var(--sv-accent)] font-semibold">
                    {progress.percent}%
                  </span>
                )}
              </div>

              <div
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={
                  status === "downloading" && progress.percent !== null
                    ? progress.percent
                    : undefined
                }
                aria-label="Tiến độ cập nhật StreamVault"
                className="w-full h-2 rounded-full bg-[var(--sv-tag-bg)] overflow-hidden"
              >
                <div
                  className={`h-full rounded-full bg-gradient-to-r from-teal-500 to-cyan-400 transition-[width] duration-200 sv-progress-shimmer ${
                    status === "preparing" || progress.percent === null
                      ? "w-1/2 animate-pulse"
                      : ""
                  }`}
                  style={
                    progress.percent !== null && status !== "preparing"
                      ? { width: `${progress.percent}%` }
                      : undefined
                  }
                />
              </div>

              {status === "downloading" && progress.downloadedBytes > 0 && (
                <div className="text-[11px] font-num tabular-nums text-[var(--sv-ink-3)] text-right">
                  {formatBytes(progress.downloadedBytes)}
                  {progress.totalBytes
                    ? ` / ${formatBytes(progress.totalBytes)}`
                    : ""}
                </div>
              )}
            </div>
          )}

          {errorMessage && (
            <div className="rounded-xl sv-banner sv-banner-rec p-3 flex items-start gap-2.5 text-xs">
              <AlertTriangle className="w-4 h-4 text-[var(--sv-rec)] shrink-0 mt-0.5" />
              <div className="min-w-0 break-words">
                <div className="font-semibold text-[var(--sv-rec)]">
                  Không thể hoàn tất cập nhật
                </div>
                <div className="mt-0.5 text-[var(--sv-rec)]/90">{errorMessage}</div>
              </div>
            </div>
          )}
        </div>

        <div className="px-5 py-3.5 border-t border-[var(--sv-border)] sv-glass-float flex items-center justify-between gap-2 flex-wrap">
          {!isBusy && !activeWorkWarning ? (
            <button
              type="button"
              onClick={onSkipVersion}
              className="text-xs text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] transition-colors cursor-pointer"
            >
              Bỏ qua bản này
            </button>
          ) : (
            <span />
          )}

          <div className="flex items-center gap-2">
            {activeWorkWarning && !isBusy ? (
              <>
                <button
                  type="button"
                  onClick={onDefer}
                  className="px-3.5 py-2 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs font-medium text-[var(--sv-ink-2)] transition-colors cursor-pointer"
                >
                  Để sau
                </button>
                <button
                  type="button"
                  onClick={onForceStopAndInstall}
                  className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-amber-500 hover:bg-amber-400 text-xs font-semibold text-zinc-950 transition-colors cursor-pointer"
                >
                  <Download className="w-3.5 h-3.5" />
                  <span>Dừng an toàn &amp; Cập nhật</span>
                </button>
              </>
            ) : (
              <>
                <button
                  type="button"
                  disabled={isBusy}
                  onClick={onDefer}
                  className="px-3.5 py-2 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] disabled:opacity-40 text-xs font-medium text-[var(--sv-ink-2)] transition-colors cursor-pointer"
                >
                  Để sau
                </button>
                <button
                  type="button"
                  disabled={isBusy}
                  onClick={onInstallNow}
                  className="flex items-center gap-1.5 px-4 py-2 rounded-lg bg-teal-500 hover:bg-teal-400 disabled:opacity-50 text-xs font-semibold text-zinc-950 transition-colors cursor-pointer"
                >
                  <Download className="w-3.5 h-3.5" />
                  <span>
                    {errorMessage ? "Thử cập nhật lại" : "Cập nhật ngay"}
                  </span>
                </button>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
