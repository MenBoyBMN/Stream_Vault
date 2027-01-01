import { useEffect, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  Layers,
  Loader2,
  Minimize2,
  Play,
  X,
  XCircle,
} from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { api } from "../lib/api";
import { formatBytes, formatDuration, formatError } from "../lib/format";
import type {
  MergeRecordingsRequest,
  MergeRecordingsResult,
  QuickMergeFaststartMode,
  QuickMergeJob,
  QuickMergeQueueSnapshot,
  RecordingEntry,
} from "../types";

interface QuickMergeModalProps {
  open: boolean;
  initialEntries: RecordingEntry[];
  activeJob?: QuickMergeJob | null;
  queueSnapshot?: QuickMergeQueueSnapshot | null;
  onJobUpdated?: (job: QuickMergeJob | null) => void;
  onQueueUpdated?: (snap: QuickMergeQueueSnapshot) => void;
  onClose: () => void;
  onMerged: (result: MergeRecordingsResult) => void;
}

export function QuickMergeModal({
  open,
  initialEntries,
  activeJob = null,
  queueSnapshot = null,
  onJobUpdated,
  onQueueUpdated,
  onClose,
  onMerged,
}: QuickMergeModalProps) {
  const [items, setItems] = useState<RecordingEntry[]>([]);
  const [lastSubmittedItems, setLastSubmittedItems] = useState<RecordingEntry[]>([]);
  const [outputTitle, setOutputTitle] = useState("");
  const [deleteSources, setDeleteSources] = useState(false);
  const [faststartMode, setFaststartMode] = useState<QuickMergeFaststartMode>("auto");
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const prevOpenRef = useRef(false);
  const handledDoneJobRef = useRef<string | null>(null);

  const effectiveActiveJob = queueSnapshot?.activeJob ?? activeJob;
  const queuedJobs = (queueSnapshot?.jobs ?? []).filter((j) => j.status === "queued");
  const pausedJobs = (queueSnapshot?.jobs ?? []).filter((j) => j.status === "paused");
  const isRunning =
    effectiveActiveJob?.status === "running" ||
    effectiveActiveJob?.status === "verifying";
  const hasComposerEntries = items.length >= 2;

  useEffect(() => {
    if (open && !prevOpenRef.current) {
      if (initialEntries.length > 0) {
        const sorted = [...initialEntries].sort((a, b) => {
          const cmpStart = a.startedAt.localeCompare(b.startedAt);
          return cmpStart !== 0 ? cmpStart : a.partNumber - b.partNumber;
        });
        setItems(sorted);
        setOutputTitle("");
        setDeleteSources(false);
        setFaststartMode("auto");
      }
      setError(null);
    }
    prevOpenRef.current = open;
  }, [open, initialEntries]);

  useEffect(() => {
    if (
      effectiveActiveJob?.status === "done" &&
      effectiveActiveJob.result &&
      handledDoneJobRef.current !== effectiveActiveJob.jobId
    ) {
      handledDoneJobRef.current = effectiveActiveJob.jobId;
      onMerged(effectiveActiveJob.result);
    }
  }, [effectiveActiveJob, onMerged]);

  useEscapeKey(open && !starting, onClose);

  if (!open) return null;

  const move = (idx: number, delta: -1 | 1) => {
    const nextIdx = idx + delta;
    if (nextIdx < 0 || nextIdx >= items.length) return;
    setItems((prev) => {
      const copy = [...prev];
      const [moved] = copy.splice(idx, 1);
      copy.splice(nextIdx, 0, moved);
      return copy;
    });
  };

  const handleStartMerge = async () => {
    if (items.length < 2) {
      setError("Cần ít nhất 2 video để ghép.");
      return;
    }
    setStarting(true);
    setError(null);
    try {
      const req: MergeRecordingsRequest = {
        recordingIds: items.map((i) => i.id),
        outputTitle: outputTitle.trim() || null,
        deleteSourcesAfterMerge: deleteSources,
        faststartMode,
      };
      const job = await api.startQuickMerge(req);
      onJobUpdated?.(job);
      if (onQueueUpdated) {
        try {
          const snap = await api.getQuickMergeQueue();
          onQueueUpdated(snap);
        } catch {
          // ignore
        }
      }
      setLastSubmittedItems(items);
      setItems([]);
      setOutputTitle("");
    } catch (err) {
      setError(formatError(err));
    } finally {
      setStarting(false);
    }
  };

  const handleCancelJob = async (targetJobId?: string) => {
    const jid = targetJobId ?? effectiveActiveJob?.jobId;
    if (!jid) return;
    try {
      const updated = await api.cancelQuickMerge(jid);
      onJobUpdated?.(updated);
      if (onQueueUpdated) {
        const snap = await api.getQuickMergeQueue();
        onQueueUpdated(snap);
      }
    } catch (err) {
      setError(formatError(err));
    }
  };

  const handleResumePaused = async () => {
    try {
      const snap = await api.resumeQuickMergeQueue();
      onQueueUpdated?.(snap);
      onJobUpdated?.(snap.activeJob);
    } catch (err) {
      setError(formatError(err));
    }
  };

  const handleClearAndReset = async () => {
    try {
      const cleared = await api.clearQuickMergeStatus();
      onJobUpdated?.(cleared);
      if (onQueueUpdated) {
        const snap = await api.getQuickMergeQueue();
        onQueueUpdated(snap);
      }
    } catch {
      onJobUpdated?.(null);
    }
    setError(null);
  };

  const handleCloseDone = async () => {
    if (effectiveActiveJob && !isRunning && queuedJobs.length === 0 && pausedJobs.length === 0) {
      await handleClearAndReset();
    }
    onClose();
  };

  const totalSize = items.reduce((s, i) => s + i.fileSizeBytes, 0);
  const totalDur = items.reduce((s, i) => s + i.durationSecs, 0);
  const isLargeMerge = totalSize > 2 * 1024 * 1024 * 1024;
  const pct = Math.round(effectiveActiveJob?.percent ?? 0);
  const showProgressOnly =
    effectiveActiveJob &&
    !hasComposerEntries &&
    (isRunning ||
      effectiveActiveJob.status === "done" ||
      effectiveActiveJob.status === "failed" ||
      effectiveActiveJob.status === "cancelled");

  return (
    <div
      onClick={isRunning ? onClose : () => void handleCloseDone()}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4 sv-backdrop-in"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label="Ghép nhanh video"
        className="w-full max-w-lg rounded-2xl sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl overflow-hidden sv-modal-in"
      >
        <div className="px-5 py-3.5 border-b border-[var(--sv-border)] flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Layers className="w-4 h-4 text-[var(--sv-accent)]" />
            <h2 className="text-sm font-semibold text-[var(--sv-ink)]">
              {effectiveActiveJob && !hasComposerEntries
                ? `Ghép nhanh Lossless (${effectiveActiveJob.itemCount} video)`
                : `Ghép nhanh Lossless (${items.length} video)`}
            </h2>
          </div>
          <button
            type="button"
            disabled={starting}
            onClick={isRunning ? onClose : () => void handleCloseDone()}
            aria-label={isRunning ? "Thu nhỏ chạy nền" : "Đóng"}
            title={isRunning ? "Thu nhỏ và tiếp tục ghép nền" : "Đóng"}
            className="p-1 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] disabled:opacity-40 cursor-pointer"
          >
            {isRunning ? (
              <Minimize2 className="w-4 h-4" />
            ) : (
              <X className="w-4 h-4" />
            )}
          </button>
        </div>

        <div className="p-5 space-y-4">
          {pausedJobs.length > 0 && (
            <div className="rounded-xl bg-amber-500/10 border border-amber-500/30 p-3 flex items-center justify-between gap-3">
              <div className="text-xs text-[var(--sv-ink)]">
                Có <strong className="text-[var(--sv-pend)]">{pausedJobs.length}</strong> đợt ghép bị gián đoạn từ phiên trước.
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onClick={() => void handleClearAndReset()}
                  className="px-2.5 py-1 rounded-lg border border-[var(--sv-border)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer"
                >
                  Bỏ qua
                </button>
                <button
                  type="button"
                  onClick={() => void handleResumePaused()}
                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg sv-btn-primary text-[11px] font-semibold text-white cursor-pointer"
                >
                  <Play className="w-3 h-3" />
                  <span>Tiếp tục ghép lại</span>
                </button>
              </div>
            </div>
          )}

          {showProgressOnly && effectiveActiveJob ? (
            <div className="space-y-4">
              <div className="rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-4 space-y-3">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2 min-w-0">
                    {isRunning ? (
                      <Loader2 className="w-4 h-4 text-[var(--sv-accent)] animate-spin shrink-0" />
                    ) : effectiveActiveJob.status === "done" ? (
                      <CheckCircle2 className="w-4 h-4 text-[var(--sv-ok)] shrink-0" />
                    ) : (
                      <XCircle className="w-4 h-4 text-[var(--sv-rec)] shrink-0" />
                    )}
                    <span className="text-xs font-semibold text-[var(--sv-ink)] truncate">
                      {effectiveActiveJob.outputFileName}
                    </span>
                  </div>
                  <span className="text-xs font-num tabular-nums font-semibold text-[var(--sv-accent)] shrink-0">
                    {pct}%
                  </span>
                </div>

                <div
                  role="progressbar"
                  aria-valuenow={pct}
                  aria-valuemin={0}
                  aria-valuemax={100}
                  className="w-full h-2 rounded-full overflow-hidden"
                  style={{ background: "var(--sv-track)" }}
                >
                  <div
                    className="h-full rounded-full transition-[width] duration-300 ease-out"
                    style={{
                      width: `${Math.max(isRunning ? 2 : 0, Math.min(100, pct))}%`,
                      background:
                        effectiveActiveJob.status === "done"
                          ? "var(--sv-ok)"
                          : effectiveActiveJob.status === "failed" ||
                            effectiveActiveJob.status === "cancelled"
                          ? "var(--sv-rec)"
                          : "var(--sv-accent)",
                    }}
                  />
                </div>

                <div className="text-xs text-[var(--sv-ink-2)]">
                  {effectiveActiveJob.statusText}
                </div>

                <div className="text-[11px] text-[var(--sv-ink-3)] font-num tabular-nums">
                  Tổng thời lượng: {formatDuration(effectiveActiveJob.totalDurationSecs)} • Dung lượng:{" "}
                  {formatBytes(effectiveActiveJob.totalSizeBytes)}
                </div>

                {effectiveActiveJob.error && (
                  <div className="rounded-lg bg-rose-500/12 border border-rose-500/30 px-3 py-2 text-xs text-[var(--sv-rec)]">
                    {effectiveActiveJob.error}
                  </div>
                )}

                {effectiveActiveJob.status === "done" && effectiveActiveJob.result && (
                  <div className="text-[11px] text-[var(--sv-ok)]">
                    Đã lưu vào Thư viện
                    {effectiveActiveJob.result.deletedSourceCount > 0
                      ? ` và dọn ${effectiveActiveJob.result.deletedSourceCount} file gốc.`
                      : "."}
                  </div>
                )}
              </div>

              {queuedJobs.length > 0 && (
                <div className="rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-3 space-y-1.5">
                  <div className="text-[11px] font-semibold text-[var(--sv-ink-2)]">
                    Hàng đợi chờ ghép ({queuedJobs.length})
                  </div>
                  {queuedJobs.map((qj) => (
                    <div
                      key={qj.jobId}
                      className="flex items-center justify-between gap-2 text-[11px] text-[var(--sv-ink-3)]"
                    >
                      <span className="truncate">{qj.outputFileName}</span>
                      <button
                        type="button"
                        onClick={() => void handleCancelJob(qj.jobId)}
                        className="text-[var(--sv-rec)] hover:underline shrink-0 cursor-pointer"
                      >
                        Hủy
                      </button>
                    </div>
                  ))}
                </div>
              )}

              {isRunning ? (
                <div className="flex items-center justify-between gap-2">
                  <button
                    type="button"
                    onClick={() => void handleCancelJob()}
                    className="px-3.5 py-2 rounded-lg bg-rose-500/12 hover:bg-rose-500/20 border border-rose-500/30 text-xs font-medium text-[var(--sv-rec)] cursor-pointer"
                  >
                    Hủy ghép
                  </button>
                  <button
                    type="button"
                    onClick={onClose}
                    className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg sv-btn-primary text-xs font-semibold text-white cursor-pointer"
                  >
                    <Minimize2 className="w-3.5 h-3.5" />
                    <span>Thu nhỏ (Chạy nền)</span>
                  </button>
                </div>
              ) : (
                <div className="flex items-center justify-end gap-2">
                  {(effectiveActiveJob.status === "failed" ||
                    effectiveActiveJob.status === "cancelled") &&
                    lastSubmittedItems.length >= 2 && (
                      <button
                        type="button"
                        onClick={() => {
                          setItems(lastSubmittedItems);
                          void handleClearAndReset();
                        }}
                        className="px-3.5 py-2 rounded-lg bg-[var(--sv-glass-card)] border border-[var(--sv-border)] text-xs text-[var(--sv-ink-2)] cursor-pointer"
                      >
                        Thử lại
                      </button>
                    )}
                  <button
                    type="button"
                    onClick={() => void handleCloseDone()}
                    className="px-4 py-2 rounded-lg sv-btn-primary text-xs font-semibold text-white cursor-pointer"
                  >
                    Đóng
                  </button>
                </div>
              )}
            </div>
          ) : (
            <>
              <p className="text-xs text-[var(--sv-ink-3)] leading-relaxed">
                Ghép trực tiếp bằng FFmpeg{" "}
                <code className="text-[var(--sv-accent)]">-c copy</code> giữ nguyên chất lượng gốc (không giới hạn thời lượng). Tổng ước tính:{" "}
                <strong className="text-[var(--sv-ink)]">
                  {formatDuration(totalDur)}
                </strong>{" "}
                •{" "}
                <strong className="text-[var(--sv-ink)]">
                  {formatBytes(totalSize)}
                </strong>
                .
                {isLargeMerge && (
                  <span className="block mt-1 text-[var(--sv-accent)]">
                    Dung lượng &gt;2GB: tự động dùng chế độ ghi 1-pass tối ưu cho ổ HDD để ghép nhanh gấp đôi.
                  </span>
                )}
              </p>

              <div className="max-h-56 overflow-y-auto space-y-1.5 pr-1">
                {items.map((item, idx) => (
                  <div
                    key={item.id}
                    className="flex items-center justify-between gap-2 rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-3 py-2"
                  >
                    <div className="min-w-0">
                      <div className="text-xs font-medium text-[var(--sv-ink)] truncate">
                        #{idx + 1} • {item.fileName}
                      </div>
                      <div className="text-[10px] text-[var(--sv-ink-3)] font-mono">
                        {formatDuration(item.durationSecs)} •{" "}
                        {formatBytes(item.fileSizeBytes)}
                      </div>
                    </div>
                    <div className="flex items-center gap-1 shrink-0">
                      <button
                        type="button"
                        disabled={idx === 0}
                        onClick={() => move(idx, -1)}
                        aria-label={`Đưa lên ${item.fileName}`}
                        className="p-1 rounded border border-[var(--sv-border)] text-[var(--sv-ink-2)] disabled:opacity-30 cursor-pointer"
                      >
                        <ArrowUp className="w-3 h-3" />
                      </button>
                      <button
                        type="button"
                        disabled={idx === items.length - 1}
                        onClick={() => move(idx, 1)}
                        aria-label={`Đưa xuống ${item.fileName}`}
                        className="p-1 rounded border border-[var(--sv-border)] text-[var(--sv-ink-2)] disabled:opacity-30 cursor-pointer"
                      >
                        <ArrowDown className="w-3 h-3" />
                      </button>
                    </div>
                  </div>
                ))}
              </div>

              <label className="block space-y-1">
                <span className="text-xs text-[var(--sv-ink-2)]">
                  Tên file đầu ra (để trống để tự đặt)
                </span>
                <input
                  type="text"
                  value={outputTitle}
                  onChange={(e) => setOutputTitle(e.target.value)}
                  placeholder="vd: TenKenh_Full_Stream"
                  className="w-full rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-3 py-1.5 text-xs text-[var(--sv-ink)]"
                />
              </label>

              <div className="space-y-1">
                <span className="text-xs text-[var(--sv-ink-2)]">
                  Tối ưu phát trực tuyến (+faststart)
                </span>
                <div className="grid grid-cols-3 gap-1.5">
                  {(
                    [
                      { id: "auto", label: "Tự động ≤ 2GB" },
                      { id: "always", label: "Luôn bật" },
                      { id: "never", label: "Tắt (HDD nhanh)" },
                    ] as { id: QuickMergeFaststartMode; label: string }[]
                  ).map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() => setFaststartMode(opt.id)}
                      className={`px-2 py-1.5 rounded-lg border text-[11px] font-medium cursor-pointer ${
                        faststartMode === opt.id
                          ? "bg-[var(--sv-accent-soft)] border-[var(--sv-accent-line)] text-[var(--sv-accent)]"
                          : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)]"
                      }`}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </div>

              <label className="flex items-start gap-2 text-xs text-[var(--sv-ink-2)] cursor-pointer">
                <input
                  type="checkbox"
                  checked={deleteSources}
                  onChange={(e) => setDeleteSources(e.target.checked)}
                  className="mt-0.5 accent-teal-500"
                />
                <span>
                  Xóa các file gốc sau khi ghép xong{" "}
                  <span className="text-[var(--sv-ink-3)]">
                    (video đã ghim luôn được bảo vệ)
                  </span>
                </span>
              </label>

              {error && (
                <div className="rounded-xl bg-rose-500/12 border border-rose-500/30 px-3 py-2 text-xs text-[var(--sv-rec)]">
                  {error}
                </div>
              )}

              <div className="flex items-center justify-end gap-2">
                <button
                  type="button"
                  disabled={starting}
                  onClick={onClose}
                  className="px-3.5 py-2 rounded-lg bg-[var(--sv-glass-card)] text-xs text-[var(--sv-ink-2)] disabled:opacity-40 cursor-pointer"
                >
                  Hủy
                </button>
                <button
                  type="button"
                  disabled={starting || items.length < 2}
                  onClick={handleStartMerge}
                  className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg sv-btn-primary text-xs font-semibold text-white disabled:opacity-50 cursor-pointer"
                >
                  {starting ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Layers className="w-3.5 h-3.5" />
                  )}
                  <span>{isRunning ? "Thêm vào hàng đợi ghép" : "Ghép ngay"}</span>
                </button>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
