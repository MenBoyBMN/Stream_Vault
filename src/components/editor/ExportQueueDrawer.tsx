import { useEffect, useMemo } from "react";
import {
  AlertCircle,
  CheckCircle2,
  Clock,
  CloudUpload,
  FolderOpen,
  Layers,
  Loader2,
  RotateCw,
  ScrollText,
  Trash2,
  X,
} from "lucide-react";
import { formatBytes, formatDuration } from "../../lib/format";
import { ModalPortal } from "../ui/ModalPortal";
import type { EditorExportJobStatus, EditorExportQueueJob } from "../../types";

interface ExportQueueDrawerProps {
  open: boolean;
  jobs: EditorExportQueueJob[];
  onClose: () => void;
  onCancelOrRemove: (jobId: string) => void;
  onRetry: (jobId: string) => void;
  onClearFinished: () => void;
  onOpenFolder: (filePath: string) => void;
  onGoToLibrary: () => void;
  onViewJobLogs?: (jobId: string) => void;
  onUploadToDrive?: (job: EditorExportQueueJob) => void;
}

function formatEncoderShortLabel(encoderUsed?: string): string | null {
  switch (encoderUsed) {
    case "copy":
      return "Copy gốc";
    case "amf":
      return "GPU AMD (AMF)";
    case "nvenc":
      return "GPU NVIDIA (NVENC)";
    case "qsv":
      return "GPU Intel (QSV)";
    case "cpu":
      return "CPU (libx264)";
    default:
      return null;
  }
}

function statusBadgeMeta(status: EditorExportJobStatus): {
  label: string;
  className: string;
} {
  switch (status) {
    case "running":
      return {
        label: "Đang xuất",
        className:
          "bg-[var(--sv-accent-soft)] border-[var(--sv-accent-line)] text-[var(--sv-accent)]",
      };
    case "queued":
      return {
        label: "Đang chờ",
        className:
          "bg-sky-500/12 border-sky-500/30 text-sky-300",
      };
    case "completed":
      return {
        label: "Hoàn tất",
        className:
          "bg-emerald-500/15 border-emerald-500/35 text-[var(--sv-ok)]",
      };
    case "failed":
      return {
        label: "Thất bại",
        className:
          "bg-rose-500/15 border-rose-500/35 text-[var(--sv-rec)]",
      };
    case "cancelled":
      return {
        label: "Đã hủy",
        className:
          "bg-zinc-500/15 border-zinc-500/30 text-[var(--sv-ink-2)]",
      };
  }
}

export function ExportQueueDrawer({
  open,
  jobs,
  onClose,
  onCancelOrRemove,
  onRetry,
  onClearFinished,
  onOpenFolder,
  onGoToLibrary,
  onViewJobLogs,
  onUploadToDrive,
}: ExportQueueDrawerProps) {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  const orderedJobs = useMemo(() => {
    const running = jobs.filter((j) => j.status === "running");
    const queued = jobs.filter((j) => j.status === "queued");
    const finished = jobs
      .filter(
        (j) =>
          j.status === "completed" ||
          j.status === "failed" ||
          j.status === "cancelled"
      )
      .slice()
      .reverse();
    return [...running, ...queued, ...finished];
  }, [jobs]);

  const counts = useMemo(() => {
    let running = 0;
    let queued = 0;
    let completed = 0;
    let failed = 0;
    for (const j of jobs) {
      if (j.status === "running") running += 1;
      else if (j.status === "queued") queued += 1;
      else if (j.status === "completed") completed += 1;
      else if (j.status === "failed") failed += 1;
    }
    return { running, queued, completed, failed };
  }, [jobs]);

  const hasFinished = jobs.some(
    (j) =>
      j.status === "completed" ||
      j.status === "failed" ||
      j.status === "cancelled"
  );

  if (!open) return null;

  return (
    <ModalPortal>
      <div
        className="fixed inset-0 z-50 flex justify-end bg-[var(--sv-overlay)] backdrop-blur-[2px] sv-backdrop-in"
        onClick={onClose}
        role="dialog"
        aria-modal="true"
        aria-label="Hàng đợi xuất video"
      >
      <div
        className="w-full max-w-[460px] h-full sv-glass-float border-l border-[var(--sv-border)] shadow-2xl flex flex-col sv-drawer-in"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-4 py-3 border-b border-[var(--sv-border)] flex items-center justify-between gap-3 bg-[var(--sv-bg-well)]">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-8 h-8 rounded-lg bg-[var(--sv-accent-soft)] border border-[var(--sv-accent-line)] flex items-center justify-center shrink-0">
              <Layers className="w-4 h-4 text-[var(--sv-accent)]" />
            </div>
            <div className="min-w-0">
              <h2 className="text-sm font-semibold text-[var(--sv-ink)]">
                Hàng đợi xuất video
              </h2>
              <p className="text-[11px] text-[var(--sv-ink-3)] truncate">
                Xuất tuần tự từng video trong nền — bạn cứ tiếp tục chỉnh video khác
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng hàng đợi"
            className="p-1.5 rounded-lg hover:bg-[var(--sv-glass-pill)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="px-4 py-2 border-b border-[var(--sv-border)] flex items-center justify-between gap-2 flex-wrap bg-[var(--sv-bg-well)]">
          <div className="flex items-center gap-2 text-[11px] flex-wrap">
            <span className="px-2 py-0.5 rounded-md bg-[var(--sv-accent-soft)] text-[var(--sv-accent)] border border-teal-500/25">
              Đang xuất: {counts.running}
            </span>
            <span className="px-2 py-0.5 rounded-md bg-sky-500/12 text-sky-300 border border-sky-500/25">
              Đang chờ: {counts.queued}
            </span>
            <span className="px-2 py-0.5 rounded-md bg-emerald-500/12 text-[var(--sv-ok)] border border-emerald-500/25">
              Đã xong: {counts.completed}
            </span>
            {counts.failed > 0 && (
              <span className="px-2 py-0.5 rounded-md bg-rose-500/12 text-[var(--sv-rec)] border border-rose-500/25">
                Lỗi: {counts.failed}
              </span>
            )}
          </div>

          {hasFinished && (
            <button
              type="button"
              onClick={onClearFinished}
              className="flex items-center gap-1 px-2 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer"
            >
              <Trash2 className="w-3 h-3" />
              <span>Dọn đã xong</span>
            </button>
          )}
        </div>

        <div className="flex-1 min-h-0 overflow-y-auto p-3 space-y-2.5">
          {orderedJobs.length === 0 ? (
            <div className="h-full flex flex-col items-center justify-center text-center px-6 py-12 text-[var(--sv-ink-3)]">
              <Clock className="w-8 h-8 mb-2.5 text-zinc-600" />
              <p className="text-xs font-medium text-[var(--sv-ink-2)]">
                Chưa có video nào trong hàng đợi
              </p>
              <p className="text-[11px] text-[var(--sv-ink-3)] mt-1">
                Khi bạn bấm Xuất video MP4, tiến trình sẽ chạy nền tại đây để bạn chỉnh tiếp các video khác.
              </p>
            </div>
          ) : (
            orderedJobs.map((job) => {
              const badge = statusBadgeMeta(job.status);
              const encLabel = formatEncoderShortLabel(job.result?.encoderUsed);
              const displayName = job.result?.fileName ?? job.outputFileName;
              return (
                <div
                  key={job.id}
                  className="rounded-xl sv-card p-3 space-y-2"
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        {job.status === "running" && (
                          <Loader2 className="w-3.5 h-3.5 text-[var(--sv-accent)] animate-spin shrink-0" />
                        )}
                        {job.status === "completed" && (
                          <CheckCircle2 className="w-3.5 h-3.5 text-[var(--sv-ok)] shrink-0" />
                        )}
                        {job.status === "failed" && (
                          <AlertCircle className="w-3.5 h-3.5 text-[var(--sv-rec)] shrink-0" />
                        )}
                        {job.status === "queued" && (
                          <Clock className="w-3.5 h-3.5 text-sky-400 shrink-0" />
                        )}
                        <span
                          className="text-xs font-semibold text-[var(--sv-ink)] font-mono truncate"
                          title={displayName}
                        >
                          {displayName}
                        </span>
                      </div>
                      <div className="text-[11px] text-[var(--sv-ink-3)] mt-0.5">
                        {job.clipCount} clip • {job.segmentCount} đoạn •{" "}
                        {job.frameAccurate ? "Cắt chính xác" : "Cắt nhanh"}
                      </div>
                    </div>

                    <span
                      className={`shrink-0 text-[10px] font-medium px-2 py-0.5 rounded-full border ${badge.className}`}
                    >
                      {badge.label}
                    </span>
                  </div>

                  {job.status === "running" && (
                    <div className="space-y-1">
                      <div className="flex items-center justify-between text-[11px]">
                        <span className="text-[var(--sv-ink-2)] truncate">
                          {job.statusText}
                        </span>
                        <span className="font-num tabular-nums text-[var(--sv-accent)] shrink-0 ml-2">
                          {Math.round(job.percent)}%
                        </span>
                      </div>
                      <div className="w-full h-1.5 bg-[var(--sv-glass-pill)] rounded-full overflow-hidden">
                        <div
                          className="h-full bg-teal-500 transition-[width] duration-150 sv-progress-shimmer"
                          style={{
                            width: `${Math.min(100, Math.max(0, Math.round(job.percent)))}%`,
                          }}
                        />
                      </div>
                    </div>
                  )}

                  {job.status === "queued" && (
                    <div className="text-[11px] text-[var(--sv-ink-3)]">
                      {job.statusText}
                    </div>
                  )}

                  {job.status === "completed" && job.result && (
                    <div className="space-y-1">
                      <div className="text-[11px] text-[var(--sv-ok)]/90 font-num">
                        {formatDuration(job.result.durationSecs)} •{" "}
                        {formatBytes(job.result.fileSizeBytes)}
                        {job.result.resolution ? ` • ${job.result.resolution}` : ""}
                        {encLabel ? ` • ${encLabel}` : ""}
                      </div>
                      {job.statusText.includes("chờ job khác") && (
                        <div className="text-[10px] text-[var(--sv-pend)]/90">
                          {job.statusText}
                        </div>
                      )}
                      {job.result.deletedSources > 0 && (
                        <div className="text-[10px] text-[var(--sv-ink-3)]">
                          Đã xóa {job.result.deletedSources} file gốc sau khi xong.
                        </div>
                      )}
                    </div>
                  )}

                  {job.status === "failed" && (
                    <div className="text-[11px] text-[var(--sv-rec)]/95 bg-rose-500/10 border border-rose-500/20 rounded-lg px-2.5 py-1.5 break-words">
                      {job.error || job.statusText}
                    </div>
                  )}

                  <div className="flex items-center justify-end gap-1.5 pt-0.5 flex-wrap">
                    {job.status === "running" && (
                      <button
                        type="button"
                        onClick={() => onCancelOrRemove(job.id)}
                        className="px-2.5 py-1 rounded-md bg-rose-500/15 hover:bg-rose-500/25 border border-rose-500/30 text-[11px] text-[var(--sv-rec)] cursor-pointer"
                      >
                        Hủy
                      </button>
                    )}

                    {job.status === "queued" && (
                      <button
                        type="button"
                        onClick={() => onCancelOrRemove(job.id)}
                        className="px-2.5 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer"
                      >
                        Bỏ khỏi hàng đợi
                      </button>
                    )}

                    {(job.status === "failed" || job.status === "cancelled") && (
                      <>
                        {job.status === "failed" && onViewJobLogs && (
                          <button
                            type="button"
                            onClick={() => onViewJobLogs(job.id)}
                            className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-teal-500/20 border border-[var(--sv-border)] hover:border-[var(--sv-accent-line)] text-[11px] font-medium text-[var(--sv-ink-2)] hover:text-[var(--sv-accent)] cursor-pointer"
                          >
                            <ScrollText className="w-3 h-3 text-[var(--sv-accent)]" />
                            <span>Xem log</span>
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => onRetry(job.id)}
                          className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-teal-600/80 hover:bg-teal-500 text-[11px] font-medium text-white cursor-pointer"
                        >
                          <RotateCw className="w-3 h-3" />
                          <span>Thử lại</span>
                        </button>
                        <button
                          type="button"
                          onClick={() => onCancelOrRemove(job.id)}
                          className="px-2.5 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer"
                        >
                          Xóa
                        </button>
                      </>
                    )}

                    {job.status === "completed" && job.result && (
                      <>
                        {onUploadToDrive && job.result.recording && (
                          <button
                            type="button"
                            onClick={() => onUploadToDrive(job)}
                            className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-sky-500/15 hover:bg-sky-500/25 border border-sky-500/30 text-[11px] font-medium text-sky-400 cursor-pointer"
                          >
                            <CloudUpload className="w-3 h-3" />
                            <span>Đẩy lên Drive</span>
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => onOpenFolder(job.result!.outputPath)}
                          className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[11px] text-[var(--sv-ink)] cursor-pointer"
                        >
                          <FolderOpen className="w-3 h-3" />
                          <span>Mở thư mục</span>
                        </button>
                        {job.result.recording && (
                          <button
                            type="button"
                            onClick={() => {
                              onClose();
                              onGoToLibrary();
                            }}
                            className="px-2.5 py-1 rounded-md bg-emerald-600 hover:bg-emerald-500 text-[11px] font-medium text-white cursor-pointer"
                          >
                            Xem Thư viện
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => onCancelOrRemove(job.id)}
                          className="px-2 py-1 rounded-md hover:bg-[var(--sv-glass-pill)] text-[11px] text-[var(--sv-ink-3)] cursor-pointer"
                        >
                          Ẩn
                        </button>
                      </>
                    )}
                  </div>
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>
    </ModalPortal>
  );
}
