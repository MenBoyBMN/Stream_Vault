import { useEffect, useState } from "react";
import {
  CheckCircle2,
  Cloud,
  Loader2,
  RotateCcw,
  Trash2,
  X,
  XCircle,
} from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { formatBytes } from "../lib/format";
import { ModalPortal } from "./ui/ModalPortal";
import type { CloudUploadJob } from "../types";

interface CloudUploadQueueDrawerProps {
  open: boolean;
  jobs: CloudUploadJob[];
  onClose: () => void;
  onCancelJob: (jobId: string) => void;
  onRetryJob: (jobId: string) => void;
  onClearFinished: () => void;
}

export function CloudUploadQueueDrawer({
  open,
  jobs,
  onClose,
  onCancelJob,
  onRetryJob,
  onClearFinished,
}: CloudUploadQueueDrawerProps) {
  const [pendingIds, setPendingIds] = useState<Set<string>>(new Set());
  useEffect(() => {
    setPendingIds((prev) => {
      if (prev.size === 0) return prev;
      return new Set();
    });
  }, [jobs]);
  useEscapeKey(open, onClose);
  if (!open) return null;

  const markPending = (jobId: string) => {
    setPendingIds((prev) => {
      const next = new Set(prev);
      next.add(jobId);
      return next;
    });
  };

  const hasFinished = jobs.some(
    (j) =>
      j.status === "done" || j.status === "failed" || j.status === "cancelled"
  );

  return (
    <ModalPortal>
    <div className="fixed bottom-4 right-4 z-50 w-[380px] max-w-[calc(100vw-2rem)] max-h-[60vh] flex flex-col rounded-2xl sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl overflow-hidden sv-sheet-up">
      <div className="px-4 py-2.5 border-b border-[var(--sv-border)] flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 text-xs font-semibold text-[var(--sv-ink)]">
          <Cloud className="w-4 h-4 text-[var(--sv-accent)]" />
          <span>Hàng đợi Google Drive ({jobs.length})</span>
        </div>
        <div className="flex items-center gap-1">
          {hasFinished && (
            <button
              type="button"
              onClick={onClearFinished}
              title="Dọn tác vụ đã xong"
              className="p-1 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card)] cursor-pointer"
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          )}
          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng hàng đợi Drive"
            className="p-1 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card)] cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      <div className="flex-1 overflow-y-auto divide-y divide-[var(--sv-border)]">
        {jobs.length === 0 ? (
          <div className="p-6 text-center text-xs text-[var(--sv-ink-3)]">
            Chưa có video nào trong hàng đợi đẩy lên Drive.
          </div>
        ) : (
          jobs.map((job) => {
            const isActive =
              job.status === "uploading" ||
              job.status === "queued" ||
              job.status === "verifying";
            return (
              <div key={job.jobId} className="p-3 space-y-1.5">
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="text-xs font-medium text-[var(--sv-ink)] truncate">
                      {job.fileName}
                    </div>
                    <div className="text-[10px] text-[var(--sv-ink-3)] truncate font-mono">
                      {job.destinationLabel}
                    </div>
                  </div>
                  <div className="shrink-0 flex items-center gap-1">
                    {isActive && (
                      <button
                        type="button"
                        disabled={pendingIds.has(job.jobId)}
                        onClick={() => {
                          if (pendingIds.has(job.jobId)) return;
                          markPending(job.jobId);
                          onCancelJob(job.jobId);
                        }}
                        title="Hủy"
                        className="p-1 rounded text-[var(--sv-ink-3)] hover:text-[var(--sv-rec)] disabled:opacity-40 cursor-pointer"
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                    )}
                    {(job.status === "failed" || job.status === "cancelled") && (
                      <button
                        type="button"
                        disabled={pendingIds.has(job.jobId)}
                        onClick={() => {
                          if (pendingIds.has(job.jobId)) return;
                          markPending(job.jobId);
                          onRetryJob(job.jobId);
                        }}
                        title="Thử lại"
                        className="p-1 rounded text-[var(--sv-ink-2)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card-hover)] disabled:opacity-40 cursor-pointer"
                      >
                        <RotateCcw className="w-3.5 h-3.5" />
                      </button>
                    )}
                  </div>
                </div>

                {isActive && (
                  <div className="space-y-1">
                    <div className="h-1.5 rounded-full bg-[var(--sv-bg-well)] overflow-hidden">
                      <div
                        className="h-full bg-[var(--sv-accent)] transition-[width] duration-300 sv-progress-shimmer"
                        style={{ width: `${Math.min(100, Math.max(0, job.percent))}%` }}
                      />
                    </div>
                    <div className="flex items-center justify-between text-[10px] font-mono text-[var(--sv-ink-3)]">
                      <span className="inline-flex items-center gap-1">
                        <Loader2 className="w-2.5 h-2.5 animate-spin text-[var(--sv-accent)]" />
                        {job.status === "queued"
                          ? "Đang chờ..."
                          : job.status === "verifying"
                          ? "Đang xác minh..."
                          : `${Math.round(job.percent)}%`}
                      </span>
                      <span>
                        {job.speedBps > 0 ? `${formatBytes(job.speedBps)}/s` : ""}
                      </span>
                    </div>
                  </div>
                )}

                {job.status === "done" && (
                  <div className="flex items-center gap-1.5 text-[11px] text-[var(--sv-ok)]">
                    <CheckCircle2 className="w-3.5 h-3.5" />
                    <span>
                      Đã lên Drive{job.deletedLocal ? " (đã dọn bản máy)" : ""}
                    </span>
                  </div>
                )}

                {job.status === "failed" && (
                  <div className="flex items-start gap-1.5 text-[11px] text-[var(--sv-rec)]">
                    <XCircle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                    <span className="line-clamp-2">{job.error ?? "Lỗi không xác định"}</span>
                  </div>
                )}

                {job.status === "cancelled" && (
                  <div className="text-[11px] text-[var(--sv-ink-3)]">Đã hủy</div>
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
    </ModalPortal>
  );
}
