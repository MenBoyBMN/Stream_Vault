import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  ChannelMonitorHeading,
  type ChannelMonitorHeadingProps,
} from "../ChannelMonitorHeading";

function makeProps(
  overrides: Partial<ChannelMonitorHeadingProps> = {}
): ChannelMonitorHeadingProps {
  return {
    totalChannels: 5,
    recordingCount: 0,
    stoppableCount: 0,
    pausedCount: 0,
    globalMonitoringPaused: false,
    refreshingAll: false,
    stoppingAll: false,
    resumingAll: false,
    onImport: vi.fn(),
    onExport: vi.fn(),
    onRefreshAll: vi.fn(),
    onStopAll: vi.fn(),
    onResumeAll: vi.fn(),
    onOpenMultiView: vi.fn(),
    onAddChannel: vi.fn(),
    ...overrides,
  };
}

describe("ChannelMonitorHeading", () => {
  it("renders a minimal 1-line heading and hides zero-count contextual buttons", () => {
    render(<ChannelMonitorHeading {...makeProps()} />);

    expect(
      screen.getByRole("heading", { name: "Trung tâm theo dõi" })
    ).toBeTruthy();
    expect(
      screen.queryByText(/Bấm vào bất kỳ thẻ kênh nào/)
    ).toBeNull();
    expect(screen.queryByRole("button", { name: /Dừng tất cả/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /Quay tiếp tất cả/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /Xem nhiều kênh/ })).toBeNull();
    expect(screen.getByRole("button", { name: "Thêm kênh" })).toBeTruthy();
  });

  it("shows bulk stop/resume buttons with counts and triggers callbacks", () => {
    const onStopAll = vi.fn();
    const onResumeAll = vi.fn();
    const onOpenMultiView = vi.fn();

    render(
      <ChannelMonitorHeading
        {...makeProps({
          recordingCount: 3,
          stoppableCount: 3,
          pausedCount: 2,
          onStopAll,
          onResumeAll,
          onOpenMultiView,
        })}
      />
    );

    fireEvent.click(screen.getByRole("button", { name: "Dừng tất cả (3)" }));
    expect(onStopAll).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Quay tiếp tất cả (2)" }));
    expect(onResumeAll).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Xem nhiều kênh (3)" }));
    expect(onOpenMultiView).toHaveBeenCalledTimes(1);
  });

  it("disables resume-all and refresh when global monitoring is paused", () => {
    render(
      <ChannelMonitorHeading
        {...makeProps({
          pausedCount: 2,
          globalMonitoringPaused: true,
        })}
      />
    );

    const resumeBtn = screen.getByRole("button", {
      name: "Quay tiếp tất cả (2)",
    }) as HTMLButtonElement;
    expect(resumeBtn.disabled).toBe(true);
    expect(resumeBtn.title).toContain("tạm dừng quét tự động toàn cục");

    const refreshBtn = screen.getByRole("button", {
      name: "Làm mới tất cả các kênh",
    }) as HTMLButtonElement;
    expect(refreshBtn.disabled).toBe(true);
  });

  it("shows busy labels and disables buttons while stopping or resuming", () => {
    render(
      <ChannelMonitorHeading
        {...makeProps({
          stoppableCount: 2,
          pausedCount: 1,
          stoppingAll: true,
          resumingAll: true,
        })}
      />
    );

    const stopBtn = screen.getByRole("button", {
      name: "Đang dừng...",
    }) as HTMLButtonElement;
    expect(stopBtn.disabled).toBe(true);

    const resumeBtn = screen.getByRole("button", {
      name: "Đang mở...",
    }) as HTMLButtonElement;
    expect(resumeBtn.disabled).toBe(true);
  });

  it("opens overflow menu for Import/Export and closes on Escape or outside click", () => {
    const onImport = vi.fn();
    const onExport = vi.fn();

    render(
      <ChannelMonitorHeading
        {...makeProps({
          totalChannels: 3,
          onImport,
          onExport,
        })}
      />
    );

    const trigger = screen.getByRole("button", {
      name: "Thêm thao tác danh sách kênh",
    });
    fireEvent.click(trigger);

    expect(screen.getByRole("menu")).toBeTruthy();
    fireEvent.click(screen.getByRole("menuitem", { name: "Nạp danh sách kênh" }));
    expect(onImport).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("menu")).toBeNull();

    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole("menuitem", { name: "Xuất danh sách kênh" }));
    expect(onExport).toHaveBeenCalledTimes(1);

    fireEvent.click(trigger);
    fireEvent.keyDown(document, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();

    fireEvent.click(trigger);
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("disables Export menu item when there are no channels", () => {
    render(<ChannelMonitorHeading {...makeProps({ totalChannels: 0 })} />);

    fireEvent.click(
      screen.getByRole("button", { name: "Thêm thao tác danh sách kênh" })
    );
    const exportItem = screen.getByRole("menuitem", {
      name: "Xuất danh sách kênh",
    }) as HTMLButtonElement;
    expect(exportItem.disabled).toBe(true);
  });
});
