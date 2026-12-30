import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Channel, RecordingEntry } from "../../types";

vi.mock("hls.js", () => {
  class MockHls {
    static isSupported() {
      return false;
    }
    static Events = {
      MANIFEST_PARSED: "MANIFEST_PARSED",
      FRAG_BUFFERED: "FRAG_BUFFERED",
      ERROR: "ERROR",
    };
    static ErrorTypes = {
      NETWORK_ERROR: "NETWORK_ERROR",
      MEDIA_ERROR: "MEDIA_ERROR",
    };
    destroy() {}
    loadSource() {}
    attachMedia() {}
    on() {}
    recoverMediaError() {}
    startLoad() {}
  }
  return { default: MockHls };
});

vi.mock("../../lib/api", () => ({
  api: {
    onBossKeyTriggered: vi.fn(async () => () => {}),
    addLiveBookmark: vi.fn(async () => ({ label: "Highlight" })),
    createInstantReplayClip: vi.fn(async () => ({ fileName: "clip.mp4" })),
    recordingThumbnailUrl: vi.fn(() => null),
  },
}));

import { PreviewModal } from "../PreviewModal";
import { MultiViewModal } from "../MultiViewModal";
import { LibraryView } from "../LibraryView";

function makeChannel(overrides: Partial<Channel> = {}): Channel {
  return {
    id: "ch-1",
    url: "https://example.com/live",
    platform: "tiktok",
    streamerSlug: "alice",
    displayName: "Alice",
    enabled: true,
    resolutionOverride: null,
    engineOverride: null,
    recordModeOverride: null,
    screenshotEnabledOverride: null,
    screenshotIntervalOverride: null,
    avatarImages: [],
    status: "recording",
    statusDetail: null,
    lastCheckedAt: null,
    lastLiveAt: null,
    liveDetectedAt: null,
    activeSessionId: "sess-1",
    currentPart: 1,
    recordingStartedAt: null,
    graceUntil: null,
    createdAt: "2026-12-28T00:00:00Z",
    recordedDurationSecs: 45,
    recordedBytes: 1024 * 1024,
    resolvedResolution: "720x1280",
    lastScreenshotAt: null,
    isStarred: false,
    titleIncludeKeywords: [],
    titleExcludeKeywords: [],
    autoSplitMaxMinutesOverride: null,
    autoSplitMaxMbOverride: null,
    ...overrides,
  };
}

function makeRecording(overrides: Partial<RecordingEntry> = {}): RecordingEntry {
  return {
    id: "rec-1",
    channelId: "ch-1",
    channelName: "Alice",
    platform: "tiktok",
    streamerSlug: "alice",
    filePath: "D:\\Videos\\alice.mp4",
    fileName: "alice.mp4",
    partNumber: 1,
    durationSecs: 120,
    fileSizeBytes: 5 * 1024 * 1024,
    resolution: "720x1280",
    startedAt: "2026-12-28T10:00:00Z",
    endedAt: "2026-12-28T10:02:00Z",
    isEdited: false,
    isExternal: false,
    ...overrides,
  };
}

function setVideoDims(video: HTMLVideoElement, width: number, height: number) {
  Object.defineProperty(video, "videoWidth", {
    configurable: true,
    get: () => width,
  });
  Object.defineProperty(video, "videoHeight", {
    configurable: true,
    get: () => height,
  });
}

describe("MediaViewportFit", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("PreviewModal renders as a portaled full-app cinema overlay and updates media frame aspect ratio on loadedmetadata and resize", () => {
    const channel = makeChannel({ resolvedResolution: "1080p" });
    const { container } = render(
      <PreviewModal
        channel={channel}
        previewPort={45678}
        discreetMode={false}
        onClose={vi.fn()}
        onStop={vi.fn()}
        onResume={vi.fn()}
      />
    );

    const dialog = screen.getByRole("dialog");
    // Portaled directly under document.body so it escapes <main> backdrop-filter/transform
    expect(dialog.parentElement).toBe(document.body);
    expect(container.querySelector('[role="dialog"]')).toBeNull();
    expect(dialog.className).toContain("fixed");
    expect(dialog.className).toContain("inset-0");
    expect(dialog.className).toContain("flex-col");

    const header = dialog.children[0] as HTMLElement;
    const stage = dialog.children[1] as HTMLElement;
    const footer = dialog.children[2] as HTMLElement;
    expect(header.className).toContain("shrink-0");
    expect(footer.className).toContain("shrink-0");
    expect(stage.className).toContain("sv-cinema-stage");
    expect(stage.className).toContain("flex-1");
    expect(stage.className).toContain("min-h-0");

    const video = dialog.querySelector("video") as HTMLVideoElement;
    expect(video).not.toBeNull();
    const mediaFrame = video.parentElement as HTMLElement;
    expect(mediaFrame.className).toContain("sv-cinema-media");
    expect(mediaFrame.style.aspectRatio).toBe("16 / 9");
    expect(mediaFrame.style.getPropertyValue("--sv-media-ratio")).toBe(
      String(Number((16 / 9).toFixed(4)))
    );

    expect(video.className).toContain("w-full");
    expect(video.className).toContain("h-full");
    expect(video.className).toContain("object-contain");

    setVideoDims(video, 720, 1280);
    fireEvent.loadedMetadata(video);
    expect(mediaFrame.style.aspectRatio).toBe("720 / 1280");
    expect(mediaFrame.style.getPropertyValue("--sv-media-ratio")).toBe("0.5625");

    setVideoDims(video, 1080, 1080);
    fireEvent.resize(video);
    expect(mediaFrame.style.aspectRatio).toBe("1080 / 1080");
    expect(mediaFrame.style.getPropertyValue("--sv-media-ratio")).toBe("1");
  });

  it("MultiViewModal renders fixed grid tiles across 2x2, 3x3, and 1+3 layouts with absolute object-contain videos", () => {
    const channels = [
      makeChannel({ id: "ch-1", displayName: "One", activeSessionId: "s1" }),
      makeChannel({ id: "ch-2", displayName: "Two", activeSessionId: "s2" }),
      makeChannel({ id: "ch-3", displayName: "Three", activeSessionId: "s3" }),
      makeChannel({ id: "ch-4", displayName: "Four", activeSessionId: "s4" }),
    ];

    const { container } = render(
      <MultiViewModal
        open={true}
        channels={channels}
        previewPort={45678}
        onClose={vi.fn()}
        onOpenSingle={vi.fn()}
        onStopChannel={vi.fn()}
      />
    );

    const videos = Array.from(container.querySelectorAll("video"));
    expect(videos).toHaveLength(4);
    for (const v of videos) {
      expect(v.className).toContain("absolute");
      expect(v.className).toContain("inset-0");
      expect(v.className).toContain("w-full");
      expect(v.className).toContain("h-full");
      expect(v.className).toContain("object-contain");
    }

    fireEvent.click(screen.getByRole("button", { name: "3×3" }));
    const gridAfter3x3 = videos[0].parentElement?.parentElement as HTMLElement;
    expect(gridAfter3x3.className).toContain("md:grid-cols-3");

    fireEvent.click(screen.getByRole("button", { name: "1+3" }));
    const spotlightTile = videos[0].parentElement as HTMLElement;
    expect(spotlightTile.className).toContain("md:col-span-2");
    expect(spotlightTile.className).toContain("md:row-span-3");
  });

  it("LibraryView playback modal portals to document.body as a full-app cinema overlay and updates aspect ratio on portrait loadedmetadata", () => {
    const recording = makeRecording({ resolution: "1080p" });
    const { container } = render(
      <LibraryView
        recordings={[recording]}
        previewPort={45678}
        saveDir="D:\\Videos"
        discreetMode={false}
        onRefresh={vi.fn()}
        onOpenFolder={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
      />
    );

    fireEvent.click(screen.getByRole("button", { name: /Phát lại/i }));

    const dialog = screen.getByRole("dialog");
    expect(dialog.parentElement).toBe(document.body);
    expect(container.querySelector('[role="dialog"]')).toBeNull();
    expect(dialog.className).toContain("fixed");
    expect(dialog.className).toContain("inset-0");
    expect(dialog.className).toContain("flex-col");

    const header = dialog.children[0] as HTMLElement;
    const stage = dialog.children[1] as HTMLElement;
    expect(header.className).toContain("shrink-0");
    expect(stage.className).toContain("sv-cinema-stage");
    expect(stage.className).toContain("flex-1");
    expect(stage.className).toContain("min-h-0");

    const video = dialog.querySelector("video") as HTMLVideoElement;
    expect(video).not.toBeNull();
    const mediaFrame = video.parentElement as HTMLElement;
    expect(mediaFrame.className).toContain("sv-cinema-media");
    expect(mediaFrame.style.aspectRatio).toBe("16 / 9");

    setVideoDims(video, 720, 1280);
    fireEvent.loadedMetadata(video);
    expect(mediaFrame.style.aspectRatio).toBe("720 / 1280");
    expect(mediaFrame.style.getPropertyValue("--sv-media-ratio")).toBe("0.5625");

    // Clicking empty cinema backdrop around the video closes the player
    fireEvent.click(stage);
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
