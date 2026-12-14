import { describe, expect, it } from "vitest";
import { formatBytes, formatDuration, formatError } from "../format";

describe("format utilities", () => {
  it("formats errors cleanly across types", () => {
    expect(formatError("Lỗi mạng")).toBe("Lỗi mạng");
    expect(formatError(new Error("FFmpeg failed"))).toBe("FFmpeg failed");
    expect(formatError(404)).toBe("404");
  });

  it("formats durations accurately", () => {
    expect(formatDuration(0)).toBe("00:00");
    expect(formatDuration(65)).toBe("01:05");
    expect(formatDuration(3661)).toBe("01:01:01");
  });

  it("formats byte sizes cleanly", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1024 * 1024 * 2)).toBe("2.00 MB");
  });
});
