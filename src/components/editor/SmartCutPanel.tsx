import { useState } from "react";
import {
  ChevronDown,
  ChevronUp,
  Grid,
  Loader2,
  RotateCcw,
  Scissors,
  Sparkles,
  Square,
  Zap,
} from "lucide-react";
import { formatDuration } from "../../lib/format";
import type {
  DeadRegion,
  SmartCutOptions,
  SmartCutPresetId,
  TrimSegment,
} from "../../types";
import {
  SMART_CUT_PRESETS,
  formatDeadReasonLabel,
  type SmartCutResult,
} from "./smartCut";
import type { EditorClipState } from "./types";
import { formatTimeSec } from "./utils";

interface SmartCutPanelProps {
  clip: EditorClipState | null;
  allClipsCount: number;
  ffmpegAvailable: boolean;
  batchScanning: boolean;
  presetId: SmartCutPresetId | "custom";
  options: SmartCutOptions;
  smartCutResult: SmartCutResult | null;
  onSelectPreset: (id: SmartCutPresetId) => void;
  onChangeOptions: (next: SmartCutOptions) => void;
  onScanClip: (forceRescan: boolean) => void;
  onScanAllClips: () => void;
  onCancelScan: () => void;
  onApplySmartCut: (keptSegments: TrimSegment[]) => void;
  onRestoreDeadRegion: (region: DeadRegion) => void;
  onSeekTo: (secs: number) => void;
  onOpenStoryboard: () => void;
}

export function SmartCutPanel({
  clip,
  allClipsCount,
  ffmpegAvailable,
  batchScanning,
  presetId,
  options,
  smartCutResult,
  onSelectPreset,
  onChangeOptions,
  onScanClip,
  onScanAllClips,
  onCancelScan,
  onApplySmartCut,
  onRestoreDeadRegion,
  onSeekTo,
  onOpenStoryboard,
}: SmartCutPanelProps) {
  const [advancedOpen, setAdvancedOpen] = useState(false);

  if (!clip) {
    return (
      <div className="text-[11px] text-[var(--sv-ink-3)] leading-relaxed">
        Chọn một clip ở Kho Clip để quét tự động cảnh đứng hình, ít chuyển động, khoảng lặng và mở Lưới cảnh (Storyboard).
      </div>
    );
  }

  const isScanning = clip.analysisStatus === "scanning";
  const hasAnalysis = Boolean(clip.analysis);
  const progressPct = Math.round(clip.analysisProgress ?? 0);

  return (
    <div className="space-y-3 text-xs">
      {/* Scan Controls */}
      <div className="rounded-lg sv-well p-2.5 space-y-2">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5 text-[11px] font-semibold text-[var(--sv-ink-2)]">
            <Sparkles className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
            <span>Phân tích cục bộ (100% Local)</span>
          </div>
          {hasAnalysis && clip.analysis?.fromCache && (
            <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/25 text-[var(--sv-ok)]">
              Cache
            </span>
          )}
        </div>

        {isScanning ? (
          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-[11px] gap-2">
              <span className="text-[var(--sv-accent)] truncate flex items-center gap-1.5">
                <Loader2 className="w-3 h-3 animate-spin shrink-0" />
                <span className="truncate">
                  {clip.analysisStatusText || "Đang phân tích..."}
                </span>
              </span>
              <span className="font-num tabular-nums text-[var(--sv-accent)] shrink-0">
                {progressPct}%
              </span>
            </div>
            <div className="w-full h-1.5 rounded-full bg-[var(--sv-glass-pill)] overflow-hidden">
              <div
                className="h-full bg-teal-500 transition-[width] duration-150 sv-progress-shimmer"
                style={{ width: `${Math.max(2, progressPct)}%` }}
              />
            </div>
            <button
              type="button"
              onClick={onCancelScan}
              className="w-full py-1 rounded-md bg-rose-500/15 hover:bg-rose-500/25 border border-rose-500/30 text-[11px] font-medium text-[var(--sv-rec)] flex items-center justify-center gap-1.5 cursor-pointer"
            >
              <Square className="w-3 h-3 fill-current" />
              <span>Hủy quét</span>
            </button>
          </div>
        ) : (
          <div className="space-y-1.5">
            <div className="flex gap-1.5">
              <button
                type="button"
                disabled={!ffmpegAvailable || batchScanning}
                onClick={() => onScanClip(hasAnalysis)}
                className="flex-1 py-1.5 px-2.5 rounded-lg sv-btn-primary disabled:bg-[var(--sv-glass-card)] disabled:text-[var(--sv-ink-3)] text-[11px] font-semibold text-white flex items-center justify-center gap-1.5 cursor-pointer disabled:cursor-not-allowed"
              >
                <Zap className="w-3.5 h-3.5" />
                <span>
                  {hasAnalysis ? "Quét lại clip này" : "Quét thông minh clip này"}
                </span>
              </button>
              {hasAnalysis && (
                <button
                  type="button"
                  onClick={onOpenStoryboard}
                  title="Mở Lưới cảnh (Storyboard)"
                  className="px-2.5 py-1.5 rounded-lg bg-white/[0.07] hover:bg-white/[0.13] border border-[var(--sv-border-strong)] text-[11px] text-[var(--sv-ink)] flex items-center gap-1 cursor-pointer shrink-0"
                >
                  <Grid className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
                  <span>Lưới cảnh</span>
                </button>
              )}
            </div>

            {allClipsCount > 1 && (
              <button
                type="button"
                disabled={!ffmpegAvailable || batchScanning}
                onClick={onScanAllClips}
                className="w-full py-1 px-2 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] disabled:opacity-40 text-[10.5px] text-[var(--sv-ink-2)] cursor-pointer"
              >
                {batchScanning
                  ? "Đang quét hàng loạt..."
                  : `Quét tất cả ${allClipsCount} clip chưa phân tích`}
              </button>
            )}
          </div>
        )}

        {clip.analysisError && !isScanning && (
          <div className="text-[10.5px] text-[var(--sv-rec)] bg-rose-500/10 border border-rose-500/25 rounded-md px-2 py-1.5">
            {clip.analysisError}
          </div>
        )}

        {hasAnalysis && clip.analysis && (
          <div className="text-[10px] font-num text-[var(--sv-ink-3)] flex items-center justify-between pt-0.5">
            <span>
              {clip.analysis.sampleCount} mẫu (mỗi {clip.analysis.sampleIntervalSecs}s)
            </span>
            <span>{clip.analysis.sprites.length} ảnh lưới</span>
          </div>
        )}
      </div>

      {/* Rules & Results (shown when analyzed) */}
      {hasAnalysis && smartCutResult && (
        <>
          {/* Presets */}
          <div className="space-y-1.5">
            <div className="text-[11px] font-medium text-[var(--sv-ink-2)]">
              Chế độ lọc nhanh
            </div>
            <div className="grid grid-cols-3 gap-1">
              {(["safe", "balanced", "aggressive"] as const).map((id) => {
                const preset = SMART_CUT_PRESETS[id];
                const active = presetId === id;
                return (
                  <button
                    key={id}
                    type="button"
                    onClick={() => onSelectPreset(id)}
                    title={preset.description}
                    className={`py-1.5 rounded-lg border text-[11px] font-medium cursor-pointer transition-colors ${
                      active
                        ? "bg-teal-500/20 border-teal-400 text-[var(--sv-accent)]"
                        : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-2)] hover:border-[var(--sv-border-strong)]"
                    }`}
                  >
                    {preset.label}
                  </button>
                );
              })}
            </div>
            {presetId !== "custom" && (
              <p className="text-[10px] text-[var(--sv-ink-3)] leading-snug">
                {SMART_CUT_PRESETS[presetId].description}
              </p>
            )}
          </div>

          {/* Toggle rules */}
          <div className="space-y-1.5 text-[11px] text-[var(--sv-ink-2)]">
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={options.cutFreeze}
                onChange={(e) =>
                  onChangeOptions({ ...options, cutFreeze: e.target.checked })
                }
                className="accent-teal-500"
              />
              <span>Đứng hình / Màn hình chờ (BRB)</span>
            </label>
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={options.cutLowMotion}
                onChange={(e) =>
                  onChangeOptions({ ...options, cutLowMotion: e.target.checked })
                }
                className="accent-teal-500"
              />
              <span>Ít chuyển động (ngồi không / tĩnh)</span>
            </label>
            <label className="flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={options.cutSilence}
                onChange={(e) =>
                  onChangeOptions({ ...options, cutSilence: e.target.checked })
                }
                className="accent-teal-500"
              />
              <span>Im lặng kéo dài</span>
            </label>
            {options.cutSilence && (
              <label className="flex items-center gap-2 cursor-pointer pl-5 text-[10.5px] text-[var(--sv-ink-3)]">
                <input
                  type="checkbox"
                  checked={options.silenceRequiresLowMotion}
                  onChange={(e) =>
                    onChangeOptions({
                      ...options,
                      silenceRequiresLowMotion: e.target.checked,
                    })
                  }
                  className="accent-teal-500"
                />
                <span>Chỉ cắt im lặng khi đồng thời ít chuyển động</span>
              </label>
            )}
          </div>

          {/* Collapsible Advanced Sliders */}
          <div className="border-t border-[var(--sv-border)] pt-2">
            <button
              type="button"
              onClick={() => setAdvancedOpen((v) => !v)}
              className="w-full flex items-center justify-between text-[11px] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] cursor-pointer"
            >
              <span>Tinh chỉnh độ nhạy</span>
              {advancedOpen ? (
                <ChevronUp className="w-3.5 h-3.5" />
              ) : (
                <ChevronDown className="w-3.5 h-3.5" />
              )}
            </button>

            {advancedOpen && (
              <div className="mt-2.5 space-y-2.5 text-[10.5px] text-[var(--sv-ink-3)]">
                <div>
                  <div className="flex justify-between mb-0.5">
                    <span>Đoạn thừa tối thiểu</span>
                    <span className="font-num text-[var(--sv-ink-2)]">
                      {options.minDeadSecs}s
                    </span>
                  </div>
                  <input
                    type="range"
                    min={2}
                    max={30}
                    step={1}
                    value={options.minDeadSecs}
                    onChange={(e) =>
                      onChangeOptions({
                        ...options,
                        minDeadSecs: Number(e.target.value),
                      })
                    }
                    className="w-full accent-teal-500"
                  />
                </div>

                <div>
                  <div className="flex justify-between mb-0.5">
                    <span>Đệm an toàn đầu/đuôi</span>
                    <span className="font-num text-[var(--sv-ink-2)]">
                      {options.paddingSecs.toFixed(1)}s
                    </span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={5}
                    step={0.1}
                    value={options.paddingSecs}
                    onChange={(e) =>
                      onChangeOptions({
                        ...options,
                        paddingSecs: Number(e.target.value),
                      })
                    }
                    className="w-full accent-teal-500"
                  />
                </div>

                <div>
                  <div className="flex justify-between mb-0.5">
                    <span>Độ nhạy chuyển động</span>
                    <span className="font-num text-[var(--sv-ink-2)]">
                      {Math.round(options.lowMotionThreshold * 100)}%
                    </span>
                  </div>
                  <input
                    type="range"
                    min={0.02}
                    max={0.25}
                    step={0.01}
                    value={options.lowMotionThreshold}
                    onChange={(e) =>
                      onChangeOptions({
                        ...options,
                        lowMotionThreshold: Number(e.target.value),
                      })
                    }
                    className="w-full accent-teal-500"
                  />
                </div>

                <div>
                  <div className="flex justify-between mb-0.5">
                    <span>Ngưỡng im lặng</span>
                    <span className="font-num text-[var(--sv-ink-2)]">
                      {options.silenceDbThreshold} dB
                    </span>
                  </div>
                  <input
                    type="range"
                    min={-55}
                    max={-18}
                    step={1}
                    value={options.silenceDbThreshold}
                    onChange={(e) =>
                      onChangeOptions({
                        ...options,
                        silenceDbThreshold: Number(e.target.value),
                      })
                    }
                    className="w-full accent-teal-500"
                  />
                </div>
              </div>
            )}
          </div>

          {/* Impact Summary & Apply */}
          <div className="rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-2.5 space-y-2">
            <div className="flex items-center justify-between text-[11px]">
              <span className="text-[var(--sv-ink-3)]">Phát hiện cảnh thừa</span>
              <span className="font-num font-semibold text-[var(--sv-rec)]">
                {smartCutResult.deadRegions.length} đoạn
              </span>
            </div>
            <div className="flex items-center justify-between text-[11px]">
              <span className="text-[var(--sv-ink-3)]">Ước tính sau cắt</span>
              <span className="font-num font-semibold text-[var(--sv-accent)]">
                {formatDuration(
                  Math.max(0, clip.durationSecs - smartCutResult.savedSecs)
                )}{" "}
                <span className="text-[var(--sv-ok)]">
                  (-{Math.round(smartCutResult.savedPercent)}%)
                </span>
              </span>
            </div>

            <div className="flex gap-1.5 pt-0.5">
              <button
                type="button"
                disabled={smartCutResult.deadRegions.length === 0}
                onClick={() => onApplySmartCut(smartCutResult.keptSegments)}
                className="flex-1 py-1.5 rounded-lg bg-amber-500/20 hover:bg-amber-500/30 border border-amber-400/40 disabled:opacity-35 text-[11px] font-semibold text-[var(--sv-pend)] flex items-center justify-center gap-1 cursor-pointer disabled:cursor-not-allowed"
              >
                <Scissors className="w-3.5 h-3.5" />
                <span>Áp dụng cắt</span>
              </button>
              <button
                type="button"
                onClick={onOpenStoryboard}
                className="px-2.5 py-1.5 rounded-lg sv-btn-primary text-[11px] font-semibold text-white flex items-center gap-1 cursor-pointer"
              >
                <Grid className="w-3.5 h-3.5" />
                <span>Duyệt lưới</span>
              </button>
            </div>
          </div>

          {/* Dead Regions List */}
          {smartCutResult.deadRegions.length > 0 && (
            <div className="space-y-1">
              <div className="text-[10.5px] font-medium text-[var(--sv-ink-3)]">
                Danh sách cảnh thừa gợi ý ({smartCutResult.deadRegions.length})
              </div>
              <div className="max-h-40 overflow-y-auto space-y-1 pr-0.5">
                {smartCutResult.deadRegions.slice(0, 60).map((reg) => (
                  <div
                    key={reg.id}
                    onClick={() => onSeekTo(reg.startSecs)}
                    className="rounded-md bg-rose-500/8 hover:bg-rose-500/15 border border-rose-500/20 px-2 py-1 flex items-center justify-between gap-2 cursor-pointer transition-colors"
                  >
                    <div className="min-w-0">
                      <div className="text-[10.5px] font-num tabular-nums text-[var(--sv-ink-2)]">
                        {formatTimeSec(reg.startSecs)} → {formatTimeSec(reg.endSecs)}{" "}
                        <span className="text-[var(--sv-ink-3)]">
                          ({formatDuration(reg.endSecs - reg.startSecs)})
                        </span>
                      </div>
                      <div className="flex items-center gap-1 mt-0.5 flex-wrap">
                        {reg.reasons.map((r) => (
                          <span
                            key={r}
                            className="text-[9px] px-1 rounded bg-rose-500/20 text-[var(--sv-rec)]"
                          >
                            {formatDeadReasonLabel(r)}
                          </span>
                        ))}
                      </div>
                    </div>
                    <button
                      type="button"
                      title="Khôi phục đoạn này vào timeline"
                      onClick={(e) => {
                        e.stopPropagation();
                        onRestoreDeadRegion(reg);
                      }}
                      className="p-1 rounded hover:bg-[var(--sv-glass-card-hover)] text-[var(--sv-ink-3)] hover:text-[var(--sv-accent)] shrink-0 cursor-pointer"
                    >
                      <RotateCcw className="w-3 h-3" />
                    </button>
                  </div>
                ))}
              </div>
            </div>
          )}
        </>
      )}
    </div>
  );
}
