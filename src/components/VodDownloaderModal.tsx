import { useState } from "react";
import {
  CheckCircle2,
  Download,
  FolderOpen,
  Loader2,
  RotateCcw,
  Trash2,
  X,
  XCircle,
} from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { api } from "../lib/api";
import { formatError } from "../lib/format";
import type { ResolutionCap, VodDownloadJob } from "../types";

interface VodDownloaderModalProps {
  open: boolean;
  jobs: VodDownloadJob[];
  onClose: () => void;
  onQueueUpdated: (jobs: VodDownloadJob[]) => void;
}

export function VodDownloaderModal({
  open,
  jobs,
  onClose,
  onQueueUpdated,
}: VodDownloaderModalProps) {
  const [urlText, setUrlText] = useState("");
  const [resolution, setResolution] = useState<ResolutionCap>("1080p");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const safeClose = () => {
    if (!busy) onClose();
  };

  useEscapeKey(open && !busy, safeClose);

  if (!open) return null;

  const handleRetryUrl = async (url: string) => {
    setBusy(true);
    setError(null);
    try {
      await api.enqueueVodDownloads([url], resolution);
      const latest = await api.listVodDownloadQueue();
      onQueueUpdated(latest);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSubmit = async () => {
    const rawLines = urlText
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter(Boolean);
    if (rawLines.length === 0) {
      setError("Vui lòng dán ít nhất 1 đường dẫn video/VOD.");
      return;
    }
    const seen = new Set<string>();
    const urls: string[] = [];
    for (const line of rawLines) {
      if (!/^https?:\/\/\S+/i.test(line)) {
        setError(`URL không hợp lệ (chỉ hỗ trợ http:// hoặc https://): ${line}`);
        return;
      }
      if (!seen.has(line)) {
        seen.add(line);
        urls.push(line);
      }
    }
    setBusy(true);
    setError(null);
    try {
      await api.enqueueVodDownloads(urls, resolution);
      const latest = await api.listVodDownloadQueue();
      onQueueUpdated(latest);
      setUrlText("");
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      onClick={safeClose}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4 sv-backdrop-in"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label="Tải video lẻ"
        className="w-full max-w-xl rounded-2xl sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl overflow-hidden sv-modal-in"
      >
        <div className="px-5 py-3.5 border-b border-[var(--sv-border)] flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Download className="w-4 h-4 text-[var(--sv-accent)]" />
            <h2 className="text-sm font-semibold text-[var(--sv-ink)]">
              Tải video lẻ / VOD trực tiếp vào Thư viện
            </h2>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={safeClose}
            aria-label="Đóng"
            className="p-1 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] disabled:opacity-40 cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-4">
          <div className="space-y-1.5">
            <label className="text-xs text-[var(--sv-ink-2)] block">
              Dán link video / VOD / clip (mỗi dòng 1 link)
            </label>
            <textarea
              rows={3}
              value={urlText}
              onChange={(e) => setUrlText(e.target.value)}
              placeholder={"https://www.youtube.com/watch?v=...\nhttps://www.twitch.tv/videos/..."}
              className="w-full rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-3 text-xs font-mono text-[var(--sv-ink)] focus:outline-none focus:border-teal-500/50"
            />
          </div>

          <div className="flex items-center justify-between gap-2 flex-wrap">
            <label className="flex items-center gap-2 text-xs text-[var(--sv-ink-2)]">
              <span>Độ phân giải tối đa:</span>
              <select
                value={resolution}
                onChange={(e) => setResolution(e.target.value as ResolutionCap)}
                className="rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2.5 py-1 text-xs text-[var(--sv-ink)]"
              >
                <option value="best">Tốt nhất (Best)</option>
                <option value="1080p">1080p</option>
                <option value="720p">720p</option>
                <option value="480p">480p</option>
                <option value="360p">360p</option>
              </select>
            </label>

            <button
              type="button"
              disabled={busy}
              onClick={handleSubmit}
              className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg sv-btn-primary text-xs font-semibold text-white disabled:opacity-50 cursor-pointer"
            >
              {busy ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Download className="w-3.5 h-3.5" />
              )}
              <span>Tải ngay</span>
            </button>
          </div>

          {error && (
            <div className="rounded-xl bg-rose-500/12 border border-rose-500/30 px-3 py-2 text-xs text-[var(--sv-rec)]">
              {error}
            </div>
          )}

          {jobs.length > 0 && (
            <div className="space-y-2 pt-2 border-t border-[var(--sv-border)]">
              <div className="flex items-center justify-between text-xs text-[var(--sv-ink-3)]">
                <span>Tiến trình tải ({jobs.length})</span>
                <button
                  type="button"
                  onClick={() =>
                    void api
                      .clearFinishedVodDownloadJobs()
                      .then(onQueueUpdated)
                      .catch((err) => setError(formatError(err)))
                  }
                  className="inline-flex items-center gap-1 hover:text-[var(--sv-ink)] cursor-pointer"
                >
                  <Trash2 className="w-3 h-3" />
                  <span>Dọn đã xong</span>
                </button>
              </div>
              <div className="max-h-48 overflow-y-auto space-y-1.5 pr-1">
                {jobs.map((job) => (
                  <div
                    key={job.jobId}
                    className="rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-2.5 space-y-1"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs text-[var(--sv-ink)] truncate">
                        {job.title}
                      </span>
                      {(job.status === "queued" ||
                        job.status === "downloading") && (
                        <button
                          type="button"
                          onClick={() =>
                            void api
                              .cancelVodDownloadJob(job.jobId)
                              .then(onQueueUpdated)
                              .catch((err) => setError(formatError(err)))
                          }
                          aria-label="Hủy tải"
                          className="text-[var(--sv-ink-3)] hover:text-[var(--sv-rec)] cursor-pointer"
                        >
                          <X className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </div>
                    {job.status === "queued" && (
                      <div className="text-[11px] text-[var(--sv-ink-3)]">
                        Đang chờ trong hàng đợi...
                      </div>
                    )}
                    {job.status === "cancelled" && (
                      <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--sv-ink-3)]">
                        <span>Đã hủy tải</span>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => void handleRetryUrl(job.url)}
                          className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[var(--sv-accent-soft)] border border-[var(--sv-accent-line)] text-[10px] text-[var(--sv-accent)] shrink-0 cursor-pointer disabled:opacity-45"
                        >
                          <RotateCcw className="w-2.5 h-2.5" />
                          <span>Tải lại</span>
                        </button>
                      </div>
                    )}
                    {(job.status === "downloading" ||
                      job.status === "processing") && (
                      <div className="space-y-1">
                        <div className="h-1.5 rounded-full bg-black/30 overflow-hidden">
                          <div
                            className="h-full bg-[var(--sv-accent)]"
                            style={{ width: `${Math.max(0, Math.min(100, job.percent))}%` }}
                          />
                        </div>
                        <div className="flex justify-between text-[10px] font-mono text-[var(--sv-ink-3)]">
                          <span>
                            {job.status === "processing"
                              ? "Đang ghép MP4..."
                              : `${Math.round(job.percent)}%`}
                          </span>
                          <span>{job.speedText ?? ""}</span>
                        </div>
                      </div>
                    )}
                    {job.status === "done" && (
                      <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--sv-ok)]">
                        <span className="inline-flex items-center gap-1">
                          <CheckCircle2 className="w-3 h-3" />
                          <span>Đã lưu vào Thư viện</span>
                        </span>
                        {job.outputPath && (
                          <button
                            type="button"
                            onClick={() =>
                              void api
                                .openPathInFolder(job.outputPath!)
                                .catch((err) => setError(formatError(err)))
                            }
                            className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[var(--sv-glass-card)] border border-[var(--sv-border)] text-[10px] text-[var(--sv-ink-2)] hover:text-[var(--sv-ink)] cursor-pointer"
                          >
                            <FolderOpen className="w-3 h-3" />
                            <span>Mở thư mục</span>
                          </button>
                        )}
                      </div>
                    )}
                    {job.status === "failed" && (
                      <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--sv-rec)]">
                        <span className="inline-flex items-center gap-1 min-w-0">
                          <XCircle className="w-3 h-3 shrink-0" />
                          <span className="truncate">{job.error ?? "Lỗi tải"}</span>
                        </span>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => void handleRetryUrl(job.url)}
                          className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[var(--sv-accent-soft)] border border-[var(--sv-accent-line)] text-[10px] text-[var(--sv-accent)] shrink-0 cursor-pointer disabled:opacity-45"
                        >
                          <RotateCcw className="w-2.5 h-2.5" />
                          <span>Thử lại</span>
                        </button>
                      </div>
                    )}
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
