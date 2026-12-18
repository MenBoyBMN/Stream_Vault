import { useEffect, useMemo } from "react";
import {
  AlertCircle,
  CheckCircle2,
  Clock,
  FolderOpen,
  Layers,
  Loader2,
  RotateCw,
  ScrollText,
  Trash2,
  X,
} from "lucide-react";
import { formatBytes, formatDuration } from "../../lib/format";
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
          "bg-teal-500/15 border-teal-500/35 text-teal-300",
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
          "bg-emerald-500/15 border-emerald-500/35 text-emerald-300",
      };
    case "failed":
      return {
        label: "Thất bại",
        className:
          "bg-rose-500/15 border-rose-500/35 text-rose-300",
      };
    case "cancelled":
      return {
        label: "Đã hủy",
        className:
          "bg-zinc-500/15 border-zinc-500/30 text-zinc-300",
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
    <div
      className="fixed inset-0 z-50 flex justify-end bg-black/60 backdrop-blur-[2px]"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label="Hàng đợi xuất video"
    >
      <div
        className="w-full max-w-[460px] h-full bg-[#0D1119] border-l border-white/[0.09] shadow-2xl flex flex-col"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-4 py-3 border-b border-white/[0.07] flex items-center justify-between gap-3 bg-black/25">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-8 h-8 rounded-lg bg-teal-500/15 border border-teal-500/30 flex items-center justify-center shrink-0">
              <Layers className="w-4 h-4 text-teal-400" />
            </div>
            <div className="min-w-0">
              <h2 className="text-sm font-semibold text-zinc-100">
                Hàng đợi xuất video
              </h2>
              <p className="text-[11px] text-zinc-400 truncate">
                Xuất tuần tự từng video trong nền — bạn cứ tiếp tục chỉnh video khác
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng hàng đợi"
            className="p-1.5 rounded-lg hover:bg-white/[0.08] text-zinc-400 hover:text-zinc-100 cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="px-4 py-2 border-b border-white/[0.06] flex items-center justify-between gap-2 flex-wrap bg-white/[0.02]">
          <div className="flex items-center gap-2 text-[11px] flex-wrap">
            <span className="px-2 py-0.5 rounded-md bg-teal-500/12 text-teal-300 border border-teal-500/25">
              Đang xuất: {counts.running}
            </span>
            <span className="px-2 py-0.5 rounded-md bg-sky-500/12 text-sky-300 border border-sky-500/25">
              Đang chờ: {counts.queued}
            </span>
            <span className="px-2 py-0.5 rounded-md bg-emerald-500/12 text-emerald-300 border border-emerald-500/25">
              Đã xong: {counts.completed}
            </span>
            {counts.failed > 0 && (
              <span className="px-2 py-0.5 rounded-md bg-rose-500/12 text-rose-300 border border-rose-500/25">
                Lỗi: {counts.failed}
              </span>
            )}
          </div>

          {hasFinished && (
            <button
              type="button"
              onClick={onClearFinished}
              className="flex items-center gap-1 px-2 py-1 rounded-md bg-white/[0.06] hover:bg-white/[0.12] text-[11px] text-zinc-200 cursor-pointer"
            >
              <Trash2 className="w-3 h-3" />
              <span>Dọn đã xong</span>
            </button>
          )}
        </div>

        <div className="flex-1 min-h-0 overflow-y-auto p-3 space-y-2.5">
          {orderedJobs.length === 0 ? (
            <div className="h-full flex flex-col items-center justify-center text-center px-6 py-12 text-zinc-500">
              <Clock className="w-8 h-8 mb-2.5 text-zinc-600" />
              <p className="text-xs font-medium text-zinc-300">
                Chưa có video nào trong hàng đợi
              </p>
              <p className="text-[11px] text-zinc-500 mt-1">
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
                  className="rounded-xl bg-[#121722] border border-white/[0.07] p-3 space-y-2"
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        {job.status === "running" && (
                          <Loader2 className="w-3.5 h-3.5 text-teal-400 animate-spin shrink-0" />
                        )}
                        {job.status === "completed" && (
                          <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                        )}
                        {job.status === "failed" && (
                          <AlertCircle className="w-3.5 h-3.5 text-rose-400 shrink-0" />
                        )}
                        {job.status === "queued" && (
                          <Clock className="w-3.5 h-3.5 text-sky-400 shrink-0" />
                        )}
                        <span
                          className="text-xs font-semibold text-zinc-100 font-mono truncate"
                          title={displayName}
                        >
                          {displayName}
                        </span>
                      </div>
                      <div className="text-[11px] text-zinc-400 mt-0.5">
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
                        <span className="text-zinc-300 truncate">
                          {job.statusText}
                        </span>
                        <span className="font-mono tabular-nums text-teal-300 shrink-0 ml-2">
                          {Math.round(job.percent)}%
                        </span>
                      </div>
                      <div className="w-full h-1.5 bg-white/[0.08] rounded-full overflow-hidden">
                        <div
                          className="h-full bg-teal-500 transition-all duration-150"
                          style={{
                            width: `${Math.min(100, Math.max(0, Math.round(job.percent)))}%`,
                          }}
                        />
                      </div>
                    </div>
                  )}

                  {job.status === "queued" && (
                    <div className="text-[11px] text-zinc-400">
                      {job.statusText}
                    </div>
                  )}

                  {job.status === "completed" && job.result && (
                    <div className="space-y-1">
                      <div className="text-[11px] text-emerald-300/90 font-mono">
                        {formatDuration(job.result.durationSecs)} •{" "}
                        {formatBytes(job.result.fileSizeBytes)}
                        {job.result.resolution ? ` • ${job.result.resolution}` : ""}
                        {encLabel ? ` • ${encLabel}` : ""}
                      </div>
                      {job.statusText.includes("chờ job khác") && (
                        <div className="text-[10px] text-amber-300/90">
                          {job.statusText}
                        </div>
                      )}
                      {job.result.deletedSources > 0 && (
                        <div className="text-[10px] text-zinc-400">
                          Đã xóa {job.result.deletedSources} file gốc sau khi xong.
                        </div>
                      )}
                    </div>
                  )}

                  {job.status === "failed" && (
                    <div className="text-[11px] text-rose-300/95 bg-rose-500/10 border border-rose-500/20 rounded-lg px-2.5 py-1.5 break-words">
                      {job.error || job.statusText}
                    </div>
                  )}

                  <div className="flex items-center justify-end gap-1.5 pt-0.5 flex-wrap">
                    {job.status === "running" && (
                      <button
                        type="button"
                        onClick={() => onCancelOrRemove(job.id)}
                        className="px-2.5 py-1 rounded-md bg-rose-500/15 hover:bg-rose-500/25 border border-rose-500/30 text-[11px] text-rose-200 cursor-pointer"
                      >
                        Hủy
                      </button>
                    )}

                    {job.status === "queued" && (
                      <button
                        type="button"
                        onClick={() => onCancelOrRemove(job.id)}
                        className="px-2.5 py-1 rounded-md bg-white/[0.06] hover:bg-white/[0.12] text-[11px] text-zinc-200 cursor-pointer"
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
                            className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-white/[0.06] hover:bg-teal-500/20 border border-white/[0.08] hover:border-teal-500/35 text-[11px] font-medium text-zinc-200 hover:text-teal-200 cursor-pointer"
                          >
                            <ScrollText className="w-3 h-3 text-teal-400" />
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
                          className="px-2.5 py-1 rounded-md bg-white/[0.06] hover:bg-white/[0.12] text-[11px] text-zinc-300 cursor-pointer"
                        >
                          Xóa
                        </button>
                      </>
                    )}

                    {job.status === "completed" && job.result && (
                      <>
                        <button
                          type="button"
                          onClick={() => onOpenFolder(job.result!.outputPath)}
                          className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-white/[0.07] hover:bg-white/[0.14] text-[11px] text-zinc-100 cursor-pointer"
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
                          className="px-2 py-1 rounded-md hover:bg-white/[0.08] text-[11px] text-zinc-400 cursor-pointer"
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
  );
}
