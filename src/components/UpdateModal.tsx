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

  return (
    <div
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4"
      onClick={() => {
        if (!isBusy) onDefer();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="update-modal-title"
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-lg rounded-2xl bg-[#111520] border border-white/[0.11] shadow-2xl overflow-hidden"
      >
        <div className="flex items-start justify-between gap-3 px-5 py-4 border-b border-white/[0.07] bg-[#0D1017]">
          <div className="flex items-center gap-3 min-w-0">
            <div className="w-10 h-10 rounded-xl bg-teal-500/15 border border-teal-500/30 flex items-center justify-center shrink-0">
              <Sparkles className="w-5 h-5 text-teal-400" />
            </div>
            <div className="min-w-0">
              <h2
                id="update-modal-title"
                className="text-sm font-semibold text-zinc-100"
              >
                Có bản cập nhật mới cho StreamVault
              </h2>
              <div className="flex items-center gap-1.5 text-xs font-mono text-zinc-400 mt-0.5">
                <span>v{update.currentVersion}</span>
                <ArrowRight className="w-3 h-3 text-teal-400" />
                <span className="text-teal-300 font-semibold">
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
              className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.07] transition-colors cursor-pointer"
            >
              <X className="w-4 h-4" />
            </button>
          )}
        </div>

        <div className="p-5 space-y-4">
          {update.body && update.body.trim().length > 0 ? (
            <div>
              <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-500 mb-1.5">
                Ghi chú phát hành
              </div>
              <div className="max-h-48 overflow-y-auto rounded-xl bg-black/30 border border-white/[0.07] px-3.5 py-2.5 text-xs text-zinc-300 whitespace-pre-wrap leading-relaxed">
                {update.body.trim()}
              </div>
            </div>
          ) : (
            <p className="text-xs text-zinc-400 leading-relaxed">
              Phiên bản mới <strong className="text-zinc-200">v{update.version}</strong>{" "}
              đã sẵn sàng. Ứng dụng sẽ tự động tải về, cài đè an toàn và khởi động lại mà không cần gỡ bản cũ.
            </p>
          )}

          {activeWorkWarning && !isBusy && (
            <div className="rounded-xl bg-amber-500/10 border border-amber-500/30 p-3.5 space-y-2">
              <div className="flex items-start gap-2.5">
                <ShieldAlert className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
                <div className="text-xs text-amber-100 leading-relaxed">
                  <div className="font-semibold text-amber-300 mb-0.5">
                    Đang có tác vụ hoạt động ({activeWorkSummaryParts.join(" và ")})
                  </div>
                  Nếu cập nhật ngay, StreamVault sẽ{" "}
                  <strong>dừng an toàn và lưu hoàn chỉnh</strong> các file video đang ghi trước khi cài đè và khởi động lại.
                </div>
              </div>
            </div>
          )}

          {isBusy && (
            <div className="rounded-xl bg-white/[0.03] border border-white/[0.07] p-3.5 space-y-2.5">
              <div className="flex items-center justify-between text-xs">
                <span className="flex items-center gap-2 text-zinc-200 font-medium">
                  <RefreshCw className="w-3.5 h-3.5 text-teal-400 animate-spin" />
                  {status === "preparing"
                    ? "Đang dừng an toàn các phiên ghi hình..."
                    : status === "installing"
                    ? "Đang cài đặt và khởi động lại StreamVault..."
                    : "Đang tải bản cập nhật..."}
                </span>
                {status === "downloading" && progress.percent !== null && (
                  <span className="font-mono tabular-nums text-teal-300 font-semibold">
                    {progress.percent}%
                  </span>
                )}
              </div>

              <div className="w-full h-2 rounded-full bg-white/[0.07] overflow-hidden">
                <div
                  className={`h-full rounded-full bg-gradient-to-r from-teal-500 to-cyan-400 transition-all duration-200 ${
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
                <div className="text-[11px] font-mono tabular-nums text-zinc-400 text-right">
                  {formatBytes(progress.downloadedBytes)}
                  {progress.totalBytes
                    ? ` / ${formatBytes(progress.totalBytes)}`
                    : ""}
                </div>
              )}
            </div>
          )}

          {errorMessage && (
            <div className="rounded-xl bg-rose-500/10 border border-rose-500/30 p-3 flex items-start gap-2.5 text-xs text-rose-200">
              <AlertTriangle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
              <div className="min-w-0 break-words">
                <div className="font-semibold text-rose-300">
                  Không thể hoàn tất cập nhật
                </div>
                <div className="mt-0.5 text-rose-200/90">{errorMessage}</div>
              </div>
            </div>
          )}
        </div>

        <div className="px-5 py-3.5 border-t border-white/[0.07] bg-[#0D1017] flex items-center justify-between gap-2 flex-wrap">
          {!isBusy && !activeWorkWarning ? (
            <button
              type="button"
              onClick={onSkipVersion}
              className="text-xs text-zinc-500 hover:text-zinc-300 transition-colors cursor-pointer"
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
                  className="px-3.5 py-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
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
                  className="px-3.5 py-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] disabled:opacity-40 text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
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
