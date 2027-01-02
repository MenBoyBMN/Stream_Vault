import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Sidebar } from "../Sidebar";
import type { EngineStatus, SystemPerfMetrics } from "../../types";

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
  systemPerf?: SystemPerfMetrics | null;
  recordingCount?: number;
  channelCount?: number;
  maxFolderSizeGb?: number;
  minFreeDiskGb?: number;
  scratchMinFreeGb?: number;
  onOpenStorageSettings?: () => void;
}) {
  return render(
    <Sidebar
      activeTab="channels"
      onSelectTab={vi.fn()}
      recordingCount={overrides.recordingCount ?? 0}
      pendingApprovalCount={0}
      channelCount={overrides.channelCount ?? 3}
      recordingLibraryCount={0}
      globalPaused={false}
      onToggleGlobalPause={vi.fn()}
      engineStatus={makeEngineStatus(overrides.engineStatus)}
      systemPerf={overrides.systemPerf ?? null}
      maxFolderSizeGb={overrides.maxFolderSizeGb ?? 115}
      minFreeDiskGb={overrides.minFreeDiskGb ?? 5}
      scratchMinFreeGb={overrides.scratchMinFreeGb ?? 15}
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
    expect(fill.style.transform).toBe("scaleX(0.02)");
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
        systemPerf={null}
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
        systemPerf={null}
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
        systemPerf={null}
        maxFolderSizeGb={100}
        minFreeDiskGb={5}
        discreetMode={false}
      />
    );
    expect(getFillBg()).toBe("var(--sv-rec)");
  });

  it("shows active recordingCount (including 0) on Theo dõi badge with rec styling when > 0", () => {
    const { rerender } = render(
      <Sidebar
        activeTab="channels"
        onSelectTab={vi.fn()}
        recordingCount={0}
        pendingApprovalCount={0}
        channelCount={12}
        recordingLibraryCount={0}
        globalPaused={false}
        onToggleGlobalPause={vi.fn()}
        engineStatus={makeEngineStatus()}
        systemPerf={null}
        maxFolderSizeGb={100}
        discreetMode={false}
      />
    );

    const navBtn = screen.getByRole("button", { name: /Theo dõi/i });
    expect(navBtn.textContent).toContain("0");
    expect(navBtn.textContent).not.toContain("12");

    rerender(
      <Sidebar
        activeTab="channels"
        onSelectTab={vi.fn()}
        recordingCount={5}
        pendingApprovalCount={0}
        channelCount={12}
        recordingLibraryCount={0}
        globalPaused={false}
        onToggleGlobalPause={vi.fn()}
        engineStatus={makeEngineStatus()}
        systemPerf={null}
        maxFolderSizeGb={100}
        discreetMode={false}
      />
    );
    const badge = screen.getByRole("button", { name: /Theo dõi/i }).querySelector("span.rounded-full") as HTMLElement;
    expect(badge.textContent).toBe("5");
    expect(badge.className).toContain("var(--sv-rec)");
  });

  it("renders compact CPU/VGA/Disk/Net/RAM telemetry with tooltip and threshold colors", () => {
    renderSidebar({
      systemPerf: {
        cpuPercent: 78,
        gpuPercent: 92,
        diskPercent: 45,
        netPercent: 0.4,
        netRxBps: 5 * 1024 * 1024,
        netTxBps: 512 * 1024,
        netLinkBps: 1_000_000_000,
        ramPercent: 61,
        ramUsedBytes: 7.3 * GIB,
        ramTotalBytes: 12 * GIB,
      },
    });

    const panel = screen.getByLabelText("Hiệu năng máy tính");
    expect(panel.textContent).toContain("CPU");
    expect(panel.textContent).toContain("78%");
    expect(panel.textContent).toContain("VGA");
    expect(panel.textContent).toContain("92%");
    expect(panel.textContent).toContain("Disk");
    expect(panel.textContent).toContain("45%");
    expect(panel.textContent).toContain("Net");
    expect(panel.textContent).toContain("<1%");
    expect(panel.textContent).toContain("RAM");
    expect(panel.textContent).toContain("61%");
    expect(panel.getAttribute("title")).toContain("↓ 5.0 MB/s");
    expect(panel.getAttribute("title")).toContain("↑ 512 KB/s");
    expect(panel.getAttribute("title")).toContain("7.3 GB / 12 GB");
    expect(screen.getByText("78%").className).toContain("var(--sv-pend)");
    expect(screen.getByText("92%").className).toContain("var(--sv-rec)");
    expect(screen.getByText("45%").className).toContain("var(--sv-ink-2)");
  });

  it("shows SSD mini badge and per-drive/ISP tooltip when distinct scratch SSD is active", () => {
    renderSidebar({
      scratchMinFreeGb: 18,
      engineStatus: makeEngineStatus({
        scratchDirActive: true,
        scratchDiskFreeBytes: 12 * GIB,
        scratchDiskTotalBytes: 111 * GIB,
      }),
      systemPerf: {
        cpuPercent: 40,
        gpuPercent: 20,
        diskPercent: 85,
        saveDiskPercent: 85,
        scratchDiskPercent: 24,
        saveDriveLabel: "D:",
        scratchDriveLabel: "E:",
        netPercent: 50,
        netCapMbps: 150,
        netRxBps: 9 * 1024 * 1024,
        netTxBps: 384 * 1024,
        netLinkBps: 1_000_000_000,
        ramPercent: 58,
        ramUsedBytes: 7 * GIB,
        ramTotalBytes: 12 * GIB,
      },
    });

    const ssdBadge = screen.getByTestId("sidebar-ssd-badge");
    expect(ssdBadge.textContent).toContain("SSD: 12 GB");
    // 12 GB < 18 GB threshold -> warning tone
    expect(ssdBadge.className).toContain("var(--sv-pend)");

    const panel = screen.getByLabelText("Hiệu năng máy tính");
    const tooltip = panel.getAttribute("title") ?? "";
    expect(tooltip).toContain("Ổ lưu (D:): 85%");
    expect(tooltip).toContain("Ổ tạm SSD (E:): 24%");
    expect(tooltip).toContain("trống 12 GB");
    expect(tooltip).toContain("gói 150 Mbps");
  });

  it("starts telemetry accordion collapsed and expands smoothly on click", () => {
    renderSidebar({
      systemPerf: {
        cpuPercent: 32,
        gpuPercent: 18,
        diskPercent: 10,
        netPercent: 1,
        netRxBps: 1024 * 1024,
        netTxBps: 0,
        netLinkBps: 1_000_000_000,
        ramPercent: 48,
        ramUsedBytes: 5.7 * GIB,
        ramTotalBytes: 12 * GIB,
      },
    });

    const toggle = screen.getByRole("button", { name: /CPU 32% · RAM 48%/i });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
  });
});
