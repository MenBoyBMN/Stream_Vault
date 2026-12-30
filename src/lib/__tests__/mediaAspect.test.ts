import { describe, expect, it } from "vitest";
import {
  DEFAULT_MEDIA_ASPECT,
  aspectRatioNumber,
  formatMediaAspect,
  parseResolutionAspect,
} from "../mediaAspect";

describe("mediaAspect", () => {
  describe("formatMediaAspect", () => {
    it("formats portrait dimensions", () => {
      expect(formatMediaAspect(720, 1280)).toBe("720 / 1280");
      expect(formatMediaAspect(1080, 1920)).toBe("1080 / 1920");
    });

    it("formats square, landscape, and ultrawide dimensions", () => {
      expect(formatMediaAspect(1080, 1080)).toBe("1080 / 1080");
      expect(formatMediaAspect(1920, 1080)).toBe("1920 / 1080");
      expect(formatMediaAspect(2520, 1080)).toBe("2520 / 1080");
    });

    it("clamps extreme portrait and ultrawide ratios", () => {
      expect(formatMediaAspect(100, 5000)).toBe("9 / 21");
      expect(formatMediaAspect(2560, 1080)).toBe("21 / 9");
      expect(formatMediaAspect(5000, 100)).toBe("21 / 9");
    });

    it("falls back to default aspect for invalid inputs", () => {
      expect(formatMediaAspect(0, 1080)).toBe(DEFAULT_MEDIA_ASPECT);
      expect(formatMediaAspect(1920, 0)).toBe(DEFAULT_MEDIA_ASPECT);
      expect(formatMediaAspect(-10, 1080)).toBe(DEFAULT_MEDIA_ASPECT);
      expect(formatMediaAspect(Number.NaN, 1080)).toBe(DEFAULT_MEDIA_ASPECT);
      expect(formatMediaAspect(1920, Number.POSITIVE_INFINITY)).toBe(
        DEFAULT_MEDIA_ASPECT
      );
    });
  });

  describe("parseResolutionAspect", () => {
    it("parses dimensions separated by x or multiplication sign", () => {
      expect(parseResolutionAspect("720x1280")).toBe("720 / 1280");
      expect(parseResolutionAspect("1920×1080")).toBe("1920 / 1080");
      expect(parseResolutionAspect("1080 X 1920 (60fps)")).toBe("1080 / 1920");
    });

    it("clamps extreme parsed resolutions", () => {
      expect(parseResolutionAspect("100x5000")).toBe("9 / 21");
      expect(parseResolutionAspect("5000x100")).toBe("21 / 9");
    });

    it("returns null for non-dimension labels or empty values", () => {
      expect(parseResolutionAspect("1080p")).toBeNull();
      expect(parseResolutionAspect("")).toBeNull();
      expect(parseResolutionAspect(null)).toBeNull();
      expect(parseResolutionAspect(undefined)).toBeNull();
    });
  });

  describe("aspectRatioNumber", () => {
    it("parses fraction strings and single numbers", () => {
      expect(aspectRatioNumber("720 / 1280")).toBe(0.5625);
      expect(aspectRatioNumber("1080 / 1080")).toBe(1);
      expect(aspectRatioNumber("16 / 9")).toBe(Number((16 / 9).toFixed(4)));
      expect(aspectRatioNumber("1.5")).toBe(1.5);
    });

    it("falls back to 16/9 for invalid values", () => {
      expect(aspectRatioNumber("invalid")).toBe(16 / 9);
      expect(aspectRatioNumber("0 / 100")).toBe(16 / 9);
      expect(aspectRatioNumber("")).toBe(16 / 9);
    });
  });
});
