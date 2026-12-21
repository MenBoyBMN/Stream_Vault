import { describe, expect, it } from "vitest";
import {
  buildStoryboardBlocks,
  computeSmartCut,
  getSpriteFrameMetrics,
  segmentsFromStoryboardBlocks,
  SMART_CUT_PRESETS,
} from "../smartCut";
import type { VideoAnalysisResult } from "../../../types";

function makeAnalysis(overrides: Partial<VideoAnalysisResult> = {}): VideoAnalysisResult {
  const sampleCount = 60;
  return {
    schemaVersion: 1,
    cacheKey: "0123456789abcdef01234567",
    filePath: "C:\\video.mp4",
    durationSecs: 120,
    sampleIntervalSecs: 2,
    sampleCount,
    motionScores: new Array(sampleCount).fill(0.3),
    sceneChangeScores: new Array(sampleCount).fill(0.1),
    freezeFlags: new Array(sampleCount).fill(false),
    audioDb: new Array(sampleCount).fill(-20),
    waveformPeaks: new Array(sampleCount).fill(50),
    personScores: null,
    sprites: [
      {
        fileName: "sprite_000.jpg",
        cols: 10,
        rows: 10,
        thumbWidth: 160,
        thumbHeight: 90,
        frameCount: 60,
      },
    ],
    hasAudio: true,
    fromCache: false,
    analyzedAt: "2026-12-20T00:00:00Z",
    ...overrides,
  };
}

describe("computeSmartCut", () => {
  it("prioritizes visual state under safe preset (quiet but moving stays kept)", () => {
    const audioDb = new Array(60).fill(-20);
    // Seconds 20..50 are quiet (-50 dB) BUT model is still moving (motion = 0.3)
    for (let i = 10; i < 25; i += 1) {
      audioDb[i] = -50;
    }
    const analysis = makeAnalysis({ audioDb });

    const safeRes = computeSmartCut(analysis, SMART_CUT_PRESETS.safe.options);
    expect(safeRes.deadRegions).toHaveLength(0);
    expect(safeRes.keptSegments).toEqual([{ startSecs: 0, endSecs: 120 }]);

    // Aggressive preset disables silenceRequiresLowMotion so quiet section is cut
    const aggRes = computeSmartCut(analysis, SMART_CUT_PRESETS.aggressive.options);
    expect(aggRes.deadRegions.length).toBeGreaterThan(0);
    expect(aggRes.savedSecs).toBeGreaterThan(20);
  });

  it("cuts frozen sections with padding buffer", () => {
    const freezeFlags = new Array(60).fill(false);
    // Seconds 40..64 (24s) frozen
    for (let i = 20; i < 32; i += 1) {
      freezeFlags[i] = true;
    }
    const analysis = makeAnalysis({ freezeFlags });

    const res = computeSmartCut(analysis, SMART_CUT_PRESETS.safe.options);
    expect(res.deadRegions).toHaveLength(1);
    expect(res.deadRegions[0].reasons).toContain("freeze");
    expect(res.deadRegions[0].startSecs).toBeCloseTo(41.5, 1);
    expect(res.deadRegions[0].endSecs).toBeCloseTo(62.5, 1);
    expect(res.keptSegments).toHaveLength(2);
    expect(res.savedSecs).toBeCloseTo(21, 0);
  });

  it("respects reserved personScores for Phase 2 detection", () => {
    const personScores = new Array(60).fill(0.9);
    // Seconds 60..80 have no person
    for (let i = 30; i < 40; i += 1) {
      personScores[i] = 0.05;
    }
    const analysis = makeAnalysis({ personScores });

    const res = computeSmartCut(analysis, SMART_CUT_PRESETS.safe.options);
    expect(res.deadRegions).toHaveLength(1);
    expect(res.deadRegions[0].reasons).toContain("noPerson");
  });

  it("falls back to keeping full clip when entire video is flagged dead", () => {
    const freezeFlags = new Array(60).fill(true);
    const analysis = makeAnalysis({ freezeFlags });

    const res = computeSmartCut(analysis, SMART_CUT_PRESETS.aggressive.options);
    expect(res.keptSegments.length).toBeGreaterThanOrEqual(1);
  });
});

describe("buildStoryboardBlocks & segmentsFromStoryboardBlocks", () => {
  it("splits long kept scenes by maxKeepChunkSecs and merges back cleanly", () => {
    const freezeFlags = new Array(60).fill(false);
    for (let i = 20; i < 30; i += 1) freezeFlags[i] = true; // 40..60s dead
    const analysis = makeAnalysis({ freezeFlags });
    const smart = computeSmartCut(analysis, SMART_CUT_PRESETS.safe.options);

    const blocks = buildStoryboardBlocks(
      analysis,
      smart.deadRegions,
      smart.keptSegments,
      30
    );
    expect(blocks.length).toBeGreaterThanOrEqual(4);
    expect(blocks.some((b) => b.autoDeadReasons.includes("freeze"))).toBe(true);

    const merged = segmentsFromStoryboardBlocks(blocks, analysis.durationSecs);
    expect(merged).toHaveLength(2);
    expect(merged[0].startSecs).toBe(0);
    expect(merged[1].endSecs).toBe(120);
  });
});

describe("getSpriteFrameMetrics", () => {
  it("computes accurate sheet URL, col, and row", () => {
    const analysis = makeAnalysis({
      sampleCount: 150,
      sprites: [
        {
          fileName: "sprite_000.jpg",
          cols: 10,
          rows: 10,
          thumbWidth: 160,
          thumbHeight: 90,
          frameCount: 100,
        },
        {
          fileName: "sprite_001.jpg",
          cols: 10,
          rows: 10,
          thumbWidth: 160,
          thumbHeight: 90,
          frameCount: 50,
        },
      ],
    });
    const m = getSpriteFrameMetrics(analysis, 123, 4567);
    expect(m).not.toBeNull();
    expect(m!.sheetUrl).toBe(
      "http://127.0.0.1:4567/editor-analysis/0123456789abcdef01234567/sprite_001.jpg"
    );
    expect(m!.col).toBe(3);
    expect(m!.row).toBe(2);
  });
});
