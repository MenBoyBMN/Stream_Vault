import { useEffect, useRef, useState } from "react";
import { ArrowDown, ArrowUp, Layers, Loader2, X } from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { api } from "../lib/api";
import { formatBytes, formatDuration, formatError } from "../lib/format";
import type { MergeRecordingsResult, RecordingEntry } from "../types";

interface QuickMergeModalProps {
  open: boolean;
  initialEntries: RecordingEntry[];
  onClose: () => void;
  onMerged: (result: MergeRecordingsResult) => void;
}

export function QuickMergeModal({
  open,
  initialEntries,
  onClose,
  onMerged,
}: QuickMergeModalProps) {
  const [items, setItems] = useState<RecordingEntry[]>([]);
  const [outputTitle, setOutputTitle] = useState("");
  const [deleteSources, setDeleteSources] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const prevOpenRef = useRef(false);

  useEffect(() => {
    if (open && !prevOpenRef.current) {
      const sorted = [...initialEntries].sort((a, b) => {
        const cmpStart = a.startedAt.localeCompare(b.startedAt);
        return cmpStart !== 0 ? cmpStart : a.partNumber - b.partNumber;
      });
      setItems(sorted);
      setOutputTitle("");
      setDeleteSources(false);
      setError(null);
    }
    prevOpenRef.current = open;
  }, [open, initialEntries]);

  useEscapeKey(open && !busy, onClose);

  if (!open) return null;

  const safeClose = () => {
    if (!busy) onClose();
  };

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

  const handleMerge = async () => {
    if (items.length < 2) {
      setError("Cần ít nhất 2 video để ghép.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const res = await api.mergeRecordingsLossless({
        recordingIds: items.map((i) => i.id),
        outputTitle: outputTitle.trim() || null,
        deleteSourcesAfterMerge: deleteSources,
      });
      onMerged(res);
      onClose();
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  const totalSize = items.reduce((s, i) => s + i.fileSizeBytes, 0);
  const totalDur = items.reduce((s, i) => s + i.durationSecs, 0);

  return (
    <div
      onClick={safeClose}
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
              Ghép nhanh Lossless ({items.length} video)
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
          <p className="text-xs text-[var(--sv-ink-3)]">
            Ghép trực tiếp bằng FFmpeg <code className="text-[var(--sv-accent)]">-c copy</code> trong vài giây, giữ nguyên chất lượng gốc. Tổng ước tính:{" "}
            <strong className="text-[var(--sv-ink)]">{formatDuration(totalDur)}</strong> •{" "}
            <strong className="text-[var(--sv-ink)]">{formatBytes(totalSize)}</strong>.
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
                    {formatDuration(item.durationSecs)} • {formatBytes(item.fileSizeBytes)}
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
              disabled={busy}
              onClick={safeClose}
              className="px-3.5 py-2 rounded-lg bg-[var(--sv-glass-card)] text-xs text-[var(--sv-ink-2)] disabled:opacity-40 cursor-pointer"
            >
              Hủy
            </button>
            <button
              type="button"
              disabled={busy || items.length < 2}
              onClick={handleMerge}
              className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg sv-btn-primary text-xs font-semibold text-white disabled:opacity-50 cursor-pointer"
            >
              {busy ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Layers className="w-3.5 h-3.5" />
              )}
              <span>Ghép ngay</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
