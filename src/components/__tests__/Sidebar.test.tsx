import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Sidebar } from "../Sidebar";
import type { EngineStatus } from "../../types";

const GIB = 1024 * 1024 * 1024;

function makeEngineStatus(overrides: Partial<EngineStatus> = {}): EngineStatus {
  return {
    ffmpegAvailable: true,
    ffmpegPath: "C:\\ffmpeg.exe",
    ffmpegVersion: "9.1",
    ytdlpAvailable: true,
    ytdlpPath: "C:\\yt-dlp.exe",
    ytdlpVersion: "2026.12.12",
    streamlinkAvailable: false,
    streamlinkPath: null,
    streamlinkVersion: null,
    diskFreeBytes: 514 * GIB,
    diskTotalBytes: 1000 * GIB,
    saveDirUsedBytes: 0,
    ...overrides,
  };
}

function renderSidebar(overrides: {
  engineStatus?: Partial<EngineStatus>;
  maxFolderSizeGb?: number;
  minFreeDiskGb?: number;
  onOpenStorageSettings?: () => void;
}) {
  return render(
    <Sidebar
      activeTab="channels"
      onSelectTab={vi.fn()}
      recordingCount={0}
      pendingApprovalCount={0}
      channelCount={3}
      recordingLibraryCount={0}
      globalPaused={false}
      onToggleGlobalPause={vi.fn()}
      engineStatus={makeEngineStatus(overrides.engineStatus)}
      maxFolderSizeGb={overrides.maxFolderSizeGb ?? 115}
      minFreeDiskGb={overrides.minFreeDiskGb ?? 5}
      onOpenStorageSettings={overrides.onOpenStorageSettings}
      discreetMode={false}
    />
  );
}

describe("Sidebar storage widget", () => {
  it("shows used/max quota, remaining quota, contrasting track, disk free/total, and opens storage settings on click", () => {
    const onOpenStorageSettings = vi.fn();
    renderSidebar({
      engineStatus: {
        saveDirUsedBytes: 57.5 * GIB,
        diskFreeBytes: 514 * GIB,
        diskTotalBytes: 1000 * GIB,
      },
      maxFolderSizeGb: 115,
      onOpenStorageSettings,
    });

    const bar = screen.getByRole("progressbar", {
      name: "Mức dung lượng thư mục đã dùng",
    });
    expect(bar.getAttribute("aria-valuenow")).toBe("50");
    expect(bar.style.background).toBe("var(--sv-track)");
    expect(screen.getByText("Kho video")).toBeTruthy();
    expect(screen.getByText(/57\.50 GB/)).toBeTruthy();
    expect(screen.getByText(/\/ 115 GB/)).toBeTruthy();
    expect(screen.getByText("Còn 57.5 GB")).toBeTruthy();
    expect(screen.queryByText("Ổ đĩa trống")).toBeNull();
    expect(screen.getByText("Ổ đĩa")).toBeTruthy();
    expect(screen.getByText("514 GB")).toBeTruthy();
    expect(screen.queryByText(/\/ 1000 GB/)).toBeNull();
    expect(screen.getByText("50%")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Kho video/i }));
    expect(onOpenStorageSettings).toHaveBeenCalledTimes(1);
  });

  it("shows '<1%' for small non-zero folder usage", () => {
    renderSidebar({
      engineStatus: { saveDirUsedBytes: 0.5 * GIB },
      maxFolderSizeGb: 115,
    });

    expect(screen.getByText("<1%")).toBeTruthy();
    const fill = screen
      .getByRole("progressbar")
      .querySelector("div") as HTMLElement;
    expect(fill.style.width).toBe("2%");
  });

  it("falls back to disk usage bar when maxFolderSizeGb is 0", () => {
    renderSidebar({
      engineStatus: {
        saveDirUsedBytes: 12 * GIB,
        diskFreeBytes: 580 * GIB,
        diskTotalBytes: 1000 * GIB,
      },
      maxFolderSizeGb: 0,
    });

    const bar = screen.getByRole("progressbar", {
      name: "Mức dung lượng ổ đĩa đã dùng",
    });
    expect(bar.getAttribute("aria-valuenow")).toBe("42");
    expect(screen.getByText(/12\.00 GB/)).toBeTruthy();
    expect(screen.getByText(/\/ ∞/)).toBeTruthy();
    expect(screen.getByText("Ổ đĩa 42%")).toBeTruthy();
  });

  it("switches bar color at 75% (warn) and 95% (danger) thresholds", () => {
    const { rerender } = render(
      <Sidebar
        activeTab="channels"
        onSelectTab={vi.fn()}
        recordingCount={0}
        pendingApprovalCount={0}
        channelCount={3}
        recordingLibraryCount={0}
        globalPaused={false}
        onToggleGlobalPause={vi.fn()}
        engineStatus={makeEngineStatus({ saveDirUsedBytes: 80 * GIB })}
        maxFolderSizeGb={100}
        minFreeDiskGb={5}
        discreetMode={false}
      />
    );

    const getFillBg = () =>
      (screen.getByRole("progressbar").querySelector("div") as HTMLElement)
        .style.background;

    expect(getFillBg()).toBe("var(--sv-pend)");

    rerender(
      <Sidebar
        activeTab="channels"
        onSelectTab={vi.fn()}
        recordingCount={0}
        pendingApprovalCount={0}
        channelCount={3}
        recordingLibraryCount={0}
        globalPaused={false}
        onToggleGlobalPause={vi.fn()}
        engineStatus={makeEngineStatus({ saveDirUsedBytes: 96 * GIB })}
        maxFolderSizeGb={100}
        minFreeDiskGb={5}
        discreetMode={false}
      />
    );
    expect(getFillBg()).toBe("var(--sv-rec)");

    // Safe disk threshold also triggers danger even when folder usage is low.
    rerender(
      <Sidebar
        activeTab="channels"
        onSelectTab={vi.fn()}
        recordingCount={0}
        pendingApprovalCount={0}
        channelCount={3}
        recordingLibraryCount={0}
        globalPaused={false}
        onToggleGlobalPause={vi.fn()}
        engineStatus={makeEngineStatus({
          saveDirUsedBytes: 10 * GIB,
          diskFreeBytes: 3 * GIB,
        })}
        maxFolderSizeGb={100}
        minFreeDiskGb={5}
        discreetMode={false}
      />
    );
    expect(getFillBg()).toBe("var(--sv-rec)");
  });
});
