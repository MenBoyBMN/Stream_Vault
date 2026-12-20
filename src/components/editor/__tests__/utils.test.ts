import { describe, expect, it } from "vitest";
import {
  clamp,
  computeAspectCrop,
  defaultEditedDir,
  defaultOutputStem,
  formatRulerTick,
  formatTimeSec,
  sortSegments,
} from "../utils";
import type { EditorClipState } from "../types";

function makeClip(overrides: Partial<EditorClipState>): EditorClipState {
  return {
    uid: "u1",
    recordingId: "r1",
    filePath: "D:\\Videos\\raw.mp4",
    fileName: "raw.mp4",
    token: "tok",
    proxyToken: null,
    durationSecs: 60,
    width: 1920,
    height: 1080,
    fps: 30,
    hasAudio: true,
    vcodec: "h264",
    acodec: "aac",
    audioSampleRate: 48000,
    audioChannels: 2,
    fileSizeBytes: 1024,
    segments: [{ startSecs: 0, endSecs: 60 }],
    historyPast: [],
    historyFuture: [],
    ...overrides,
  };
}

describe("editor utils", () => {
  it("clamps numbers within bounds", () => {
    expect(clamp(-5, 0, 10)).toBe(0);
    expect(clamp(15, 0, 10)).toBe(10);
    expect(clamp(4, 0, 10)).toBe(4);
  });

  it("formats timeline seconds and ruler ticks", () => {
    expect(formatTimeSec(65.4)).toBe("01:05.4");
    expect(formatTimeSec(3661.2)).toBe("01:01:01.2");
    expect(formatRulerTick(90)).toBe("01:30");
    expect(formatRulerTick(3605)).toBe("1:00:05");
  });

  it("computes aspect crops within normalized [0, 1] bounds", () => {
    const portrait = computeAspectCrop(9 / 16, 1920, 1080);
    expect(portrait.height).toBe(1);
    expect(portrait.width).toBeCloseTo((9 / 16) / (16 / 9), 5);
    expect(portrait.x).toBeGreaterThan(0);

    const wide = computeAspectCrop(16 / 9, 1080, 1920);
    expect(wide.width).toBe(1);
    expect(wide.y).toBeGreaterThan(0);
  });

  it("sorts trim segments chronologically without mutating input", () => {
    const input = [
      { startSecs: 20, endSecs: 30 },
      { startSecs: 5, endSecs: 10 },
    ];
    const sorted = sortSegments(input);
    expect(sorted[0].startSecs).toBe(5);
    expect(input[0].startSecs).toBe(20);
  });

  it("builds default Edited subdirectory", () => {
    expect(defaultEditedDir("D:\\Recordings\\")).toBe("D:\\Recordings\\Edited");
    expect(defaultEditedDir("/srv/recordings/")).toBe("/srv/recordings/Edited");
  });

  it("formats default output filename as Channel_DD-MM-YYYY_HH-mm_pN", () => {
    const fixed = new Date(2026, 11, 20, 22, 55, 19); // 20-12-2026 22:55 local

    expect(
      defaultOutputStem([makeClip({ channelName: "iamasuka", partNumber: 3 })], fixed)
    ).toBe("iamasuka_20-12-2026_22-55_p3");

    // Multi-clip same channel contiguous parts -> p1-p3
    expect(
      defaultOutputStem(
        [
          makeClip({ uid: "1", channelName: "iamasuka", partNumber: 1 }),
          makeClip({ uid: "2", channelName: "iamasuka", partNumber: 2 }),
          makeClip({ uid: "3", channelName: "iamasuka", partNumber: 3 }),
        ],
        fixed
      )
    ).toBe("iamasuka_20-12-2026_22-55_p1-p3");

    // Multi-clip same channel non-contiguous parts -> p1+p4
    expect(
      defaultOutputStem(
        [
          makeClip({ uid: "1", channelName: "iamasuka", partNumber: 4 }),
          makeClip({ uid: "2", channelName: "iamasuka", partNumber: 1 }),
        ],
        fixed
      )
    ).toBe("iamasuka_20-12-2026_22-55_p1+p4");

    // Multi-clip different channels -> _ghepNclip
    expect(
      defaultOutputStem(
        [
          makeClip({ uid: "1", channelName: "iamasuka", partNumber: 1 }),
          makeClip({ uid: "2", channelName: "valerie", partNumber: 2 }),
        ],
        fixed
      )
    ).toBe("iamasuka_20-12-2026_22-55_ghep2clip");

    // External video without channel/part -> original stem + timestamp
    expect(
      defaultOutputStem(
        [makeClip({ fileName: "my_clip.mp4", isExternal: true, channelName: null, partNumber: null })],
        fixed
      )
    ).toBe("my_clip_20-12-2026_22-55");
  });
});
