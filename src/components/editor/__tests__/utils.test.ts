import { describe, expect, it } from "vitest";
import {
  clamp,
  computeAspectCrop,
  defaultEditedDir,
  formatRulerTick,
  formatTimeSec,
  sortSegments,
} from "../utils";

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
});
