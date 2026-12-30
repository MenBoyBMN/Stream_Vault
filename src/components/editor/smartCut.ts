import { api } from "../../lib/api";
import type {
  DeadReason,
  DeadRegion,
  SmartCutOptions,
  SmartCutPresetId,
  StoryboardBlock,
  TrimSegment,
  VideoAnalysisResult,
} from "../../types";

export const SMART_CUT_PRESETS: Record<
  SmartCutPresetId,
  {
    id: SmartCutPresetId;
    label: string;
    description: string;
    options: SmartCutOptions;
  }
> = {
  safe: {
    id: "safe",
    label: "An toàn",
    description: "Ưu tiên hình ảnh: cắt đứng hình/treo cam; chỉ cắt im lặng khi đồng thời ít chuyển động.",
    options: {
      cutFreeze: true,
      cutLowMotion: false,
      cutSilence: true,
      silenceRequiresLowMotion: true,
      lowMotionThreshold: 0.07,
      silenceDbThreshold: -38,
      minDeadSecs: 6,
      paddingSecs: 1.5,
      minKeepGapSecs: 3.0,
    },
  },
  balanced: {
    id: "balanced",
    label: "Cân bằng",
    description: "Cắt cả đoạn ít chuyển động kéo dài nhưng vẫn giữ vùng đệm an toàn đầu-cuối.",
    options: {
      cutFreeze: true,
      cutLowMotion: true,
      cutSilence: true,
      silenceRequiresLowMotion: true,
      lowMotionThreshold: 0.08,
      silenceDbThreshold: -36,
      minDeadSecs: 8,
      paddingSecs: 1.2,
      minKeepGapSecs: 2.5,
    },
  },
  aggressive: {
    id: "aggressive",
    label: "Cắt mạnh",
    description: "Lọc tối đa các khoảng lặng, ít chuyển động và treo cam để rút gọn nhanh.",
    options: {
      cutFreeze: true,
      cutLowMotion: true,
      cutSilence: true,
      silenceRequiresLowMotion: false,
      lowMotionThreshold: 0.11,
      silenceDbThreshold: -33,
      minDeadSecs: 4,
      paddingSecs: 0.8,
      minKeepGapSecs: 2.0,
    },
  },
};

export interface SmartCutResult {
  deadRegions: DeadRegion[];
  keptSegments: TrimSegment[];
  savedSecs: number;
  savedPercent: number;
}

export function formatDeadReasonLabel(reason: DeadReason): string {
  switch (reason) {
    case "noPerson":
      return "Rời khung";
    case "freeze":
      return "Đứng hình";
    case "lowMotion":
      return "Ít CĐ";
    case "silence":
      return "Im lặng";
  }
}

export function computeSmartCut(
  analysis: VideoAnalysisResult,
  options: SmartCutOptions
): SmartCutResult {
  const duration = Math.max(0.1, analysis.durationSecs);
  const interval = Math.max(0.1, analysis.sampleIntervalSecs);
  const count = Math.min(
    analysis.sampleCount,
    analysis.motionScores.length,
    analysis.freezeFlags.length
  );

  if (count <= 0) {
    return {
      deadRegions: [],
      keptSegments: [{ startSecs: 0, endSecs: duration }],
      savedSecs: 0,
      savedPercent: 0,
    };
  }

  const isDeadArr: boolean[] = new Array(count).fill(false);
  const reasonsArr: DeadReason[][] = new Array(count);

  for (let i = 0; i < count; i += 1) {
    const reasons: DeadReason[] = [];
    const personScore = analysis.personScores?.[i];
    const noPerson = typeof personScore === "number" && personScore < 0.35;
    const freeze = Boolean(analysis.freezeFlags[i]);
    const motion = analysis.motionScores[i] ?? 1;
    const lowMotion = motion < options.lowMotionThreshold;
    const db = analysis.audioDb[i] ?? -60;
    const silence = analysis.hasAudio && db < options.silenceDbThreshold;

    if (noPerson) reasons.push("noPerson");
    if (freeze) reasons.push("freeze");
    if (lowMotion) reasons.push("lowMotion");
    if (silence) reasons.push("silence");

    const dead =
      noPerson ||
      (options.cutFreeze && freeze) ||
      (options.cutLowMotion && lowMotion) ||
      (options.cutSilence &&
        silence &&
        (!options.silenceRequiresLowMotion || lowMotion || freeze));

    isDeadArr[i] = dead;
    reasonsArr[i] = reasons;
  }

  const rawDeadRegions: DeadRegion[] = [];
  let runStart = -1;

  const effectiveMinDeadSecs = Math.max(interval, options.minDeadSecs);

  const finalizeRun = (startIdx: number, endIdxExclusive: number) => {
    const rawStart = startIdx * interval;
    const rawEnd = Math.min(duration, endIdxExclusive * interval);
    if (rawEnd - rawStart < effectiveMinDeadSecs) return;

    const paddedStart = rawStart + options.paddingSecs;
    const paddedEnd = rawEnd - options.paddingSecs;
    if (paddedEnd - paddedStart < 0.5) return;

    const reasonSet = new Set<DeadReason>();
    let motionSum = 0;
    let dbSum = 0;
    let n = 0;
    for (let k = startIdx; k < endIdxExclusive; k += 1) {
      for (const r of reasonsArr[k]) {
        if (
          r === "noPerson" ||
          (r === "freeze" && options.cutFreeze) ||
          (r === "lowMotion" &&
            (options.cutLowMotion ||
              (options.cutSilence && options.silenceRequiresLowMotion))) ||
          (r === "silence" && options.cutSilence)
        ) {
          reasonSet.add(r);
        }
      }
      motionSum += analysis.motionScores[k] ?? 0;
      dbSum += analysis.audioDb[k] ?? -60;
      n += 1;
    }

    rawDeadRegions.push({
      id: `dead_${rawDeadRegions.length}_${startIdx}`,
      startSecs: Number(paddedStart.toFixed(2)),
      endSecs: Number(paddedEnd.toFixed(2)),
      reasons: Array.from(reasonSet),
      avgMotion: n > 0 ? motionSum / n : 0,
      avgAudioDb: n > 0 ? dbSum / n : -60,
    });
  };

  for (let i = 0; i < count; i += 1) {
    if (isDeadArr[i] && runStart === -1) {
      runStart = i;
    } else if (!isDeadArr[i] && runStart !== -1) {
      finalizeRun(runStart, i);
      runStart = -1;
    }
  }
  if (runStart !== -1) {
    finalizeRun(runStart, count);
  }

  // Merge overlapping dead regions after padding edge cases
  const deadRegions: DeadRegion[] = [];
  for (const reg of rawDeadRegions) {
    const prev = deadRegions[deadRegions.length - 1];
    if (prev && reg.startSecs <= prev.endSecs + 0.05) {
      prev.endSecs = Math.max(prev.endSecs, reg.endSecs);
      prev.reasons = Array.from(new Set([...prev.reasons, ...reg.reasons]));
    } else {
      deadRegions.push(reg);
    }
  }

  // Complement -> kept segments
  const rawKept: TrimSegment[] = [];
  let cursor = 0;
  for (const dead of deadRegions) {
    if (dead.startSecs > cursor + 0.15) {
      rawKept.push({ startSecs: cursor, endSecs: dead.startSecs });
    }
    cursor = Math.max(cursor, dead.endSecs);
  }
  if (duration > cursor + 0.15) {
    rawKept.push({ startSecs: cursor, endSecs: duration });
  }

  // Merge kept segments separated by tiny gaps (< minKeepGapSecs) — wait:
  // If a dead gap between two kept segments is tiny, keeping it avoids choppy jumps.
  const keptSegments: TrimSegment[] = [];
  for (const seg of rawKept) {
    const prev = keptSegments[keptSegments.length - 1];
    if (prev && seg.startSecs - prev.endSecs < Math.min(0.25, options.minKeepGapSecs)) {
      prev.endSecs = Math.max(prev.endSecs, seg.endSecs);
    } else {
      keptSegments.push({ ...seg });
    }
  }

  // Also filter out ultra-short kept flickers if another kept segment exists
  const cleanedKept = keptSegments.filter(
    (s) => s.endSecs - s.startSecs >= Math.min(1.0, options.minKeepGapSecs)
  );
  let finalKept = cleanedKept.length > 0 ? cleanedKept : keptSegments;

  // Fallback: always keep at least 1 segment
  if (finalKept.length === 0) {
    finalKept = [{ startSecs: 0, endSecs: duration }];
  }

  const normalizedKept = finalKept.map((s) => ({
    startSecs: Number(Math.max(0, s.startSecs).toFixed(2)),
    endSecs: Number(Math.min(duration, s.endSecs).toFixed(2)),
  }));

  // Derive deadRegions strictly as the complement of normalizedKept so deadRegions and
  // savedSecs always match the exact timeline segments applied to the editor.
  const syncedDeadRegions: DeadRegion[] = [];
  let deadCursor = 0;
  for (const seg of normalizedKept) {
    if (seg.startSecs > deadCursor + 0.05) {
      const gapStart = deadCursor;
      const gapEnd = seg.startSecs;
      const overlapping = deadRegions.filter(
        (d) => d.endSecs > gapStart && d.startSecs < gapEnd
      );
      const reasonSet = new Set<DeadReason>();
      let motionSum = 0;
      let dbSum = 0;
      let n = 0;
      for (const d of overlapping) {
        d.reasons.forEach((r) => reasonSet.add(r));
        motionSum += d.avgMotion;
        dbSum += d.avgAudioDb;
        n += 1;
      }
      syncedDeadRegions.push({
        id: `dead_${syncedDeadRegions.length}_${Math.round(gapStart * 10)}`,
        startSecs: Number(gapStart.toFixed(2)),
        endSecs: Number(gapEnd.toFixed(2)),
        reasons: reasonSet.size > 0 ? Array.from(reasonSet) : ["lowMotion"],
        avgMotion: n > 0 ? motionSum / n : 0,
        avgAudioDb: n > 0 ? dbSum / n : -60,
      });
    }
    deadCursor = Math.max(deadCursor, seg.endSecs);
  }
  if (duration > deadCursor + 0.05) {
    const overlapping = deadRegions.filter((d) => d.endSecs > deadCursor);
    const reasonSet = new Set<DeadReason>();
    let motionSum = 0;
    let dbSum = 0;
    let n = 0;
    for (const d of overlapping) {
      d.reasons.forEach((r) => reasonSet.add(r));
      motionSum += d.avgMotion;
      dbSum += d.avgAudioDb;
      n += 1;
    }
    syncedDeadRegions.push({
      id: `dead_${syncedDeadRegions.length}_${Math.round(deadCursor * 10)}`,
      startSecs: Number(deadCursor.toFixed(2)),
      endSecs: Number(duration.toFixed(2)),
      reasons: reasonSet.size > 0 ? Array.from(reasonSet) : ["lowMotion"],
      avgMotion: n > 0 ? motionSum / n : 0,
      avgAudioDb: n > 0 ? dbSum / n : -60,
    });
  }

  const keptTotal = normalizedKept.reduce(
    (acc, s) => acc + Math.max(0, s.endSecs - s.startSecs),
    0
  );
  const savedSecs = Math.max(0, duration - keptTotal);
  const savedPercent = duration > 0 ? Math.min(100, (savedSecs / duration) * 100) : 0;

  return {
    deadRegions: syncedDeadRegions,
    keptSegments: normalizedKept,
    savedSecs,
    savedPercent,
  };
}

function overlapDuration(
  aStart: number,
  aEnd: number,
  bStart: number,
  bEnd: number
): number {
  return Math.max(0, Math.min(aEnd, bEnd) - Math.max(aStart, bStart));
}

export function buildStoryboardBlocks(
  analysis: VideoAnalysisResult,
  deadRegions: DeadRegion[],
  currentSegments: TrimSegment[],
  maxKeepChunkSecs: 30 | 60 | 120 | 300 = 60
): StoryboardBlock[] {
  const duration = Math.max(0.1, analysis.durationSecs);
  const interval = Math.max(0.1, analysis.sampleIntervalSecs);
  const count = Math.max(1, analysis.sampleCount);

  // Collect ordered boundaries from dead regions
  const boundarySet = new Set<number>([0, duration]);
  for (const d of deadRegions) {
    if (d.startSecs > 0.2 && d.startSecs < duration - 0.2) {
      boundarySet.add(Number(d.startSecs.toFixed(2)));
    }
    if (d.endSecs > 0.2 && d.endSecs < duration - 0.2) {
      boundarySet.add(Number(d.endSecs.toFixed(2)));
    }
  }

  // Add strong scene-change boundaries (>= 0.55 with at least 15s spacing)
  let lastSceneAt = 0;
  for (let i = 1; i < analysis.sceneChangeScores.length; i += 1) {
    const score = analysis.sceneChangeScores[i] ?? 0;
    const t = i * interval;
    if (score >= 0.55 && t - lastSceneAt >= 15 && duration - t >= 5) {
      boundarySet.add(Number(t.toFixed(2)));
      lastSceneAt = t;
    }
  }

  const sortedBounds = Array.from(boundarySet).sort((a, b) => a - b);

  // Deduplicate ultra-close boundaries (< 1s)
  const cleanBounds: number[] = [];
  for (const b of sortedBounds) {
    if (cleanBounds.length === 0 || b - cleanBounds[cleanBounds.length - 1] >= 1.0) {
      cleanBounds.push(b);
    }
  }
  if (cleanBounds[cleanBounds.length - 1] < duration - 0.2) {
    cleanBounds.push(duration);
  } else {
    cleanBounds[cleanBounds.length - 1] = duration;
  }

  // Build blocks, subdividing long non-dead blocks into maxKeepChunkSecs chunks
  const blocks: StoryboardBlock[] = [];
  const pushBlock = (startSecs: number, endSecs: number, autoDeadReasons: DeadReason[]) => {
    const blockDur = endSecs - startSecs;
    if (blockDur < 0.5) return;

    const firstIdx = Math.max(0, Math.min(count - 1, Math.floor(startSecs / interval)));
    const lastIdx = Math.max(firstIdx, Math.min(count - 1, Math.floor((endSecs - 0.01) / interval)));
    const sampleIndices: number[] = [];
    for (let idx = firstIdx; idx <= lastIdx; idx += 1) {
      sampleIndices.push(idx);
    }
    const repSampleIdx =
      sampleIndices[Math.floor(sampleIndices.length / 2)] ?? firstIdx;

    let motionSum = 0;
    let dbSum = 0;
    for (const idx of sampleIndices) {
      motionSum += analysis.motionScores[idx] ?? 0;
      dbSum += analysis.audioDb[idx] ?? -60;
    }

    const keptOverlap = currentSegments.reduce(
      (acc, seg) => acc + overlapDuration(startSecs, endSecs, seg.startSecs, seg.endSecs),
      0
    );
    const selectedToKeep = keptOverlap >= blockDur * 0.5;

    blocks.push({
      id: `blk_${blocks.length}_${Math.round(startSecs)}`,
      startSecs: Number(startSecs.toFixed(2)),
      endSecs: Number(endSecs.toFixed(2)),
      durationSecs: Number(blockDur.toFixed(2)),
      selectedToKeep,
      autoDeadReasons,
      sampleIndices,
      repSampleIdx,
      avgMotion: sampleIndices.length > 0 ? motionSum / sampleIndices.length : 0,
      avgAudioDb: sampleIndices.length > 0 ? dbSum / sampleIndices.length : -60,
    });
  };

  for (let i = 0; i < cleanBounds.length - 1; i += 1) {
    const bStart = cleanBounds[i];
    const bEnd = cleanBounds[i + 1];
    const bDur = bEnd - bStart;
    if (bDur < 0.5) continue;

    // Check if this span is predominantly a dead region
    const mid = (bStart + bEnd) / 2;
    const matchedDead = deadRegions.find((d) => mid >= d.startSecs && mid <= d.endSecs);
    const autoReasons: DeadReason[] = matchedDead ? matchedDead.reasons : [];

    if (!matchedDead && bDur > maxKeepChunkSecs * 1.15) {
      const chunkCount = Math.ceil(bDur / maxKeepChunkSecs);
      const chunkLen = bDur / chunkCount;
      for (let c = 0; c < chunkCount; c += 1) {
        const cs = bStart + c * chunkLen;
        const ce = c + 1 === chunkCount ? bEnd : bStart + (c + 1) * chunkLen;
        pushBlock(cs, ce, []);
      }
    } else {
      pushBlock(bStart, bEnd, autoReasons);
    }
  }

  return blocks;
}

export function segmentsFromStoryboardBlocks(
  blocks: StoryboardBlock[],
  durationSecs: number
): TrimSegment[] {
  const duration = Math.max(0.1, durationSecs);
  const kept = blocks
    .filter((b) => b.selectedToKeep && b.endSecs > b.startSecs)
    .sort((a, b) => a.startSecs - b.startSecs);

  if (kept.length === 0) {
    return [{ startSecs: 0, endSecs: duration }];
  }

  const merged: TrimSegment[] = [];
  for (const b of kept) {
    const prev = merged[merged.length - 1];
    if (prev && b.startSecs <= prev.endSecs + 0.15) {
      prev.endSecs = Math.min(duration, Math.max(prev.endSecs, b.endSecs));
    } else {
      merged.push({
        startSecs: Number(Math.max(0, b.startSecs).toFixed(2)),
        endSecs: Number(Math.min(duration, b.endSecs).toFixed(2)),
      });
    }
  }
  return merged;
}

export interface SpriteFrameMetrics {
  sheetUrl: string;
  col: number;
  row: number;
  cols: number;
  rows: number;
  thumbWidth: number;
  thumbHeight: number;
}

export function getSpriteFrameMetrics(
  analysis: VideoAnalysisResult,
  sampleIdx: number,
  previewPort: number
): SpriteFrameMetrics | null {
  if (!analysis.sprites.length || previewPort <= 0) return null;
  const clampedIdx = Math.max(
    0,
    Math.min(Math.max(0, analysis.sampleCount - 1), Math.floor(sampleIdx))
  );

  const perSheet =
    (analysis.sprites[0].cols || 10) * (analysis.sprites[0].rows || 10);
  const sheetIdx = Math.floor(clampedIdx / perSheet);
  const sheet = analysis.sprites[sheetIdx];
  if (!sheet) return null;

  const localIdx = clampedIdx % perSheet;
  const col = localIdx % sheet.cols;
  const row = Math.floor(localIdx / sheet.cols);
  const sheetUrl = api.editorAnalysisSpriteUrl(
    previewPort,
    analysis.cacheKey,
    sheet.fileName
  );
  if (!sheetUrl) return null;

  return {
    sheetUrl,
    col,
    row,
    cols: sheet.cols,
    rows: sheet.rows,
    thumbWidth: sheet.thumbWidth,
    thumbHeight: sheet.thumbHeight,
  };
}
