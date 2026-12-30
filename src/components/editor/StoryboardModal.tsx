import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Check, Grid, Play, Sparkles, Trash2, X } from "lucide-react";
import { formatDuration } from "../../lib/format";
import type {
  DeadRegion,
  StoryboardBlock,
  TrimSegment,
  VideoAnalysisResult,
} from "../../types";
import {
  buildStoryboardBlocks,
  formatDeadReasonLabel,
  getSpriteFrameMetrics,
  segmentsFromStoryboardBlocks,
} from "./smartCut";
import { clamp, formatTimeSec } from "./utils";
import { ModalPortal } from "../ui/ModalPortal";

type ChunkOption = 30 | 60 | 120 | 300;
type FilterTab = "all" | "kept" | "dead" | "dropped";

interface StoryboardModalProps {
  open: boolean;
  clipName: string;
  analysis: VideoAnalysisResult;
  deadRegions: DeadRegion[];
  currentSegments: TrimSegment[];
  previewPort: number;
  onApply: (nextSegments: TrimSegment[]) => void;
  onJumpTo: (secs: number) => void;
  onClose: () => void;
}

interface StoryboardCardProps {
  block: StoryboardBlock;
  analysis: VideoAnalysisResult;
  previewPort: number;
  onToggle: (e: React.MouseEvent) => void;
  onJump: (e: React.MouseEvent) => void;
}

function StoryboardCard({
  block,
  analysis,
  previewPort,
  onToggle,
  onJump,
}: StoryboardCardProps) {
  const [hoverPos, setHoverPos] = useState<number | null>(null);
  const displaySampleIdx =
    hoverPos !== null
      ? (block.sampleIndices[hoverPos] ?? block.repSampleIdx)
      : block.repSampleIdx;
  const sprite = useMemo(
    () => getSpriteFrameMetrics(analysis, displaySampleIdx, previewPort),
    [analysis, displaySampleIdx, previewPort]
  );

  const isAutoDead = block.autoDeadReasons.length > 0;
  const bgStyle = sprite
    ? {
        backgroundImage: `url("${sprite.sheetUrl}")`,
        backgroundSize: `${sprite.cols * 100}% ${sprite.rows * 100}%`,
        backgroundPosition: `${
          sprite.cols > 1 ? (sprite.col / (sprite.cols - 1)) * 100 : 0
        }% ${sprite.rows > 1 ? (sprite.row / (sprite.rows - 1)) * 100 : 0}%`,
        backgroundRepeat: "no-repeat",
      }
    : undefined;

  const handleMouseMove = (e: React.MouseEvent<HTMLDivElement>) => {
    if (block.sampleIndices.length <= 1) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = clamp((e.clientX - rect.left) / Math.max(1, rect.width), 0, 0.999);
    const pos = Math.floor(ratio * block.sampleIndices.length);
    setHoverPos(pos);
  };

  return (
    <div
      onClick={onToggle}
      style={{ contentVisibility: "auto", containIntrinsicSize: "200px 140px" }}
      className={`group rounded-xl overflow-hidden border cursor-pointer transition-[background-color,border-color,opacity] duration-150 flex flex-col ${
        block.selectedToKeep
          ? isAutoDead
            ? "bg-amber-500/10 border-amber-400/50 hover:border-amber-300"
            : "bg-[var(--sv-accent-soft)] border-teal-400/55 hover:border-teal-300"
          : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] hover:border-rose-400/45 opacity-60 hover:opacity-90"
      }`}
    >
      <div
        onMouseMove={handleMouseMove}
        onMouseLeave={() => setHoverPos(null)}
        style={bgStyle}
        className="relative aspect-video bg-[var(--sv-bg-well)] overflow-hidden"
      >
        {!sprite && (
          <div className="absolute inset-0 flex items-center justify-center text-[10px] font-num text-zinc-600">
            {formatTimeSec(block.startSecs)}
          </div>
        )}

        {/* Scrub progress indicator */}
        {hoverPos !== null && block.sampleIndices.length > 1 && (
          <div className="absolute top-0 left-0 right-0 h-0.5 bg-black/50">
            <div
              className="h-full bg-teal-400"
              style={{
                width: `${((hoverPos + 1) / block.sampleIndices.length) * 100}%`,
              }}
            />
          </div>
        )}

        {/* Status badge top-left */}
        <div className="absolute top-1.5 left-1.5 flex items-center gap-1">
          <span
            className={`px-1.5 py-0.5 rounded text-[9.5px] font-semibold flex items-center gap-0.5 shadow ${
              block.selectedToKeep
                ? "bg-teal-500 text-zinc-950"
                : "bg-rose-600/90 text-white"
            }`}
          >
            {block.selectedToKeep ? (
              <>
                <Check className="w-2.5 h-2.5" />
                <span>Giữ</span>
              </>
            ) : (
              <>
                <Trash2 className="w-2.5 h-2.5" />
                <span>Bỏ</span>
              </>
            )}
          </span>
          {isAutoDead && (
            <span className="px-1.5 py-0.5 rounded bg-black/75 border border-rose-400/50 text-[9px] text-[var(--sv-rec)] font-medium">
              {block.autoDeadReasons.slice(0, 2).map(formatDeadReasonLabel).join(" • ")}
            </span>
          )}
        </div>

        {/* Jump to playhead button */}
        <button
          type="button"
          onClick={onJump}
          title="Nhảy con trỏ tới đoạn này"
          className="absolute bottom-1.5 right-1.5 w-6 h-6 rounded-full bg-black/75 hover:bg-teal-500 text-white hover:text-zinc-950 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity cursor-pointer"
        >
          <Play className="w-3 h-3 fill-current ml-0.5" />
        </button>

        {/* Duration pill bottom-left */}
        <span className="absolute bottom-1.5 left-1.5 px-1.5 py-0.5 rounded bg-black/75 text-[9.5px] font-num tabular-nums text-white">
          {formatDuration(block.durationSecs)}
        </span>
      </div>

      <div className="px-2 py-1.5 flex items-center justify-between gap-1 text-[10px] font-num tabular-nums text-[var(--sv-ink-2)]">
        <span className="truncate">
          {formatTimeSec(block.startSecs)} → {formatTimeSec(block.endSecs)}
        </span>
        <span className="text-[var(--sv-ink-3)] shrink-0">
          {Math.round(block.avgMotion * 100)}%
        </span>
      </div>
    </div>
  );
}

export function StoryboardModal({
  open,
  clipName,
  analysis,
  deadRegions,
  currentSegments,
  previewPort,
  onApply,
  onJumpTo,
  onClose,
}: StoryboardModalProps) {
  const [chunkSecs, setChunkSecs] = useState<ChunkOption>(60);
  const [filter, setFilter] = useState<FilterTab>("all");
  const [blocks, setBlocks] = useState<StoryboardBlock[]>([]);
  const lastClickedIdxRef = useRef<number | null>(null);
  const prevInitKeyRef = useRef<string | null>(null);

  useEffect(() => {
    if (!open) {
      prevInitKeyRef.current = null;
      return;
    }
    const initKey = `${analysis.cacheKey}:${chunkSecs}`;
    if (prevInitKeyRef.current === initKey) return;
    prevInitKeyRef.current = initKey;
    setBlocks(buildStoryboardBlocks(analysis, deadRegions, currentSegments, chunkSecs));
    lastClickedIdxRef.current = null;
  }, [open, analysis, deadRegions, currentSegments, chunkSecs]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  const filteredBlocks = useMemo(() => {
    return blocks.filter((b) => {
      if (filter === "kept") return b.selectedToKeep;
      if (filter === "dead") return b.autoDeadReasons.length > 0;
      if (filter === "dropped") return !b.selectedToKeep;
      return true;
    });
  }, [blocks, filter]);

  const keptStats = useMemo(() => {
    let count = 0;
    let secs = 0;
    for (const b of blocks) {
      if (b.selectedToKeep) {
        count += 1;
        secs += b.durationSecs;
      }
    }
    return { count, secs };
  }, [blocks]);

  const toggleBlock = useCallback(
    (blockId: string, shiftKey: boolean) => {
      const visibleIdx = filteredBlocks.findIndex((b) => b.id === blockId);
      if (visibleIdx < 0) return;

      if (shiftKey && lastClickedIdxRef.current !== null) {
        const a = Math.min(lastClickedIdxRef.current, visibleIdx);
        const b = Math.max(lastClickedIdxRef.current, visibleIdx);
        const targetState = !filteredBlocks[visibleIdx].selectedToKeep;
        const rangeIds = new Set(filteredBlocks.slice(a, b + 1).map((x) => x.id));
        setBlocks((prev) =>
          prev.map((item) =>
            rangeIds.has(item.id)
              ? { ...item, selectedToKeep: targetState }
              : item
          )
        );
      } else {
        setBlocks((prev) =>
          prev.map((item) =>
            item.id === blockId
              ? { ...item, selectedToKeep: !item.selectedToKeep }
              : item
          )
        );
      }
      lastClickedIdxRef.current = visibleIdx;
    },
    [filteredBlocks]
  );

  if (!open) return null;

  return (
    <ModalPortal>
      <div
        onMouseDown={onClose}
        role="dialog"
        aria-modal="true"
        aria-label={`Lưới cảnh — ${clipName}`}
        className="fixed inset-0 z-50 bg-[var(--sv-overlay)] backdrop-blur-sm flex items-center justify-center p-4 sv-backdrop-in"
      >
      <div
        onMouseDown={(e) => e.stopPropagation()}
        className="w-full max-w-[1280px] h-[88vh] rounded-[16px] sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl flex flex-col overflow-hidden sv-modal-in"
      >
        {/* Header */}
        <div className="shrink-0 px-5 py-3.5 border-b border-[var(--sv-border)] bg-[var(--sv-bg-well)] flex items-center justify-between gap-3 flex-wrap">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-8 h-8 rounded-lg bg-[var(--sv-accent-soft)] border border-[var(--sv-accent-line)] flex items-center justify-center shrink-0">
              <Grid className="w-4 h-4 text-[var(--sv-accent)]" />
            </div>
            <div className="min-w-0">
              <h2 className="text-sm font-semibold text-[var(--sv-ink)] truncate">
                Lưới cảnh (Storyboard) — {clipName}
              </h2>
              <p className="text-[11px] text-[var(--sv-ink-3)]">
                Rê chuột ngang trên từng thẻ để lướt xem nhanh • Click để Giữ/Bỏ •{" "}
                <strong className="text-[var(--sv-ink-2)]">Shift+Click</strong> để chọn nhiều ô liên tiếp
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng Lưới cảnh"
            className="p-1.5 rounded-lg hover:bg-[var(--sv-glass-pill)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Toolbar */}
        <div className="shrink-0 px-5 py-2.5 border-b border-[var(--sv-border)] bg-[var(--sv-bg-well)] flex items-center justify-between gap-3 flex-wrap">
          <div className="flex items-center gap-3 flex-wrap">
            {/* Chunk size */}
            <div className="flex items-center gap-1 bg-[var(--sv-bg-well)] border border-[var(--sv-border)] rounded-lg p-0.5 text-[11px]">
              <span className="px-2 text-[var(--sv-ink-3)]">Chia mỗi:</span>
              {(
                [
                  { v: 30, label: "30s" },
                  { v: 60, label: "1p" },
                  { v: 120, label: "2p" },
                  { v: 300, label: "5p" },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.v}
                  type="button"
                  onClick={() => setChunkSecs(opt.v)}
                  className={`px-2 py-1 rounded-md font-num cursor-pointer ${
                    chunkSecs === opt.v
                      ? "bg-teal-600 text-white"
                      : "text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)]"
                  }`}
                >
                  {opt.label}
                </button>
              ))}
            </div>

            {/* Filter tabs */}
            <div className="flex items-center gap-1 text-[11px]">
              {(
                [
                  { id: "all", label: `Tất cả (${blocks.length})` },
                  { id: "kept", label: `Đang giữ (${keptStats.count})` },
                  {
                    id: "dead",
                    label: `Gợi ý thừa (${
                      blocks.filter((b) => b.autoDeadReasons.length > 0).length
                    })`,
                  },
                  {
                    id: "dropped",
                    label: `Đã bỏ (${blocks.length - keptStats.count})`,
                  },
                ] as const
              ).map((t) => (
                <button
                  key={t.id}
                  type="button"
                  onClick={() => setFilter(t.id)}
                  className={`px-2.5 py-1 rounded-lg border cursor-pointer transition-colors ${
                    filter === t.id
                      ? "bg-teal-500/20 border-[var(--sv-accent-line)] text-[var(--sv-accent)]"
                      : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                  }`}
                >
                  {t.label}
                </button>
              ))}
            </div>
          </div>

          <div className="flex items-center gap-1.5 text-[11px]">
            <button
              type="button"
              onClick={() =>
                setBlocks((prev) =>
                  prev.map((b) => ({
                    ...b,
                    selectedToKeep: b.autoDeadReasons.length === 0,
                  }))
                )
              }
              className="flex items-center gap-1 px-2.5 py-1 rounded-lg bg-amber-500/15 hover:bg-amber-500/25 border border-amber-400/35 text-[var(--sv-pend)] cursor-pointer"
            >
              <Sparkles className="w-3 h-3" />
              <span>Áp dụng gợi ý tự động</span>
            </button>
            <button
              type="button"
              onClick={() =>
                setBlocks((prev) => prev.map((b) => ({ ...b, selectedToKeep: true })))
              }
              className="px-2.5 py-1 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[var(--sv-ink-2)] cursor-pointer"
            >
              Giữ hết
            </button>
            <button
              type="button"
              onClick={() => {
                const visibleIds = new Set(filteredBlocks.map((b) => b.id));
                setBlocks((prev) =>
                  prev.map((b) =>
                    visibleIds.has(b.id) ? { ...b, selectedToKeep: false } : b
                  )
                );
              }}
              className="px-2.5 py-1 rounded-lg bg-rose-500/12 hover:bg-rose-500/22 border border-rose-500/25 text-[var(--sv-rec)] cursor-pointer"
            >
              Bỏ cảnh đang lọc
            </button>
          </div>
        </div>

        {/* Grid Body */}
        <div className="flex-1 overflow-y-auto p-5">
          {filteredBlocks.length === 0 ? (
            <div className="h-full flex items-center justify-center text-xs text-[var(--sv-ink-3)]">
              Không có cảnh nào trong bộ lọc này.
            </div>
          ) : (
            <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 gap-3">
              {filteredBlocks.map((block) => (
                <StoryboardCard
                  key={block.id}
                  block={block}
                  analysis={analysis}
                  previewPort={previewPort}
                  onToggle={(e) => toggleBlock(block.id, e.shiftKey)}
                  onJump={(e) => {
                    e.stopPropagation();
                    onJumpTo(block.startSecs);
                    onClose();
                  }}
                />
              ))}
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="shrink-0 px-5 py-3 border-t border-[var(--sv-border)] bg-[var(--sv-bg-well)] flex items-center justify-between gap-3 flex-wrap">
          <div className="text-xs text-[var(--sv-ink-2)] font-num tabular-nums">
            Đang giữ{" "}
            <strong className="text-[var(--sv-accent)]">
              {keptStats.count}/{blocks.length}
            </strong>{" "}
            cảnh • Tổng thời lượng ước tính:{" "}
            <strong className="text-[var(--sv-accent)]">
              {formatDuration(keptStats.secs)}
            </strong>{" "}
            <span className="text-[var(--sv-ink-3)]">
              / {formatDuration(analysis.durationSecs)}
            </span>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onClose}
              className="px-3.5 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs text-[var(--sv-ink-2)] cursor-pointer"
            >
              Hủy
            </button>
            <button
              type="button"
              disabled={keptStats.count === 0}
              onClick={() => {
                onApply(segmentsFromStoryboardBlocks(blocks, analysis.durationSecs));
                onClose();
              }}
              className="px-4 py-1.5 rounded-lg sv-btn-primary disabled:opacity-40 text-xs font-semibold text-white cursor-pointer disabled:cursor-not-allowed"
            >
              Áp dụng lên Timeline
            </button>
          </div>
        </div>
      </div>
    </div>
    </ModalPortal>
  );
}
