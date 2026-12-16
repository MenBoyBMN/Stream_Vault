import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { UpdateModal } from "../UpdateModal";

const baseUpdate = {
  version: "0.1.9",
  currentVersion: "0.1.8",
  date: "2026-12-16T00:00:00Z",
  body: "- Hỗ trợ tự động cập nhật\n- Sửa lỗi ghi hình",
};

describe("UpdateModal", () => {
  it("renders version info, changelog, and triggers install/defer/skip callbacks", () => {
    const onInstallNow = vi.fn();
    const onDefer = vi.fn();
    const onSkipVersion = vi.fn();

    render(
      <UpdateModal
        open={true}
        status="available"
        update={baseUpdate}
        progress={{ downloadedBytes: 0, totalBytes: null, percent: null }}
        activeWorkWarning={null}
        errorMessage={null}
        onInstallNow={onInstallNow}
        onForceStopAndInstall={vi.fn()}
        onDismissActiveWorkWarning={vi.fn()}
        onDefer={onDefer}
        onSkipVersion={onSkipVersion}
      />
    );

    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.getByText("v0.1.8")).toBeTruthy();
    expect(screen.getByText("v0.1.9")).toBeTruthy();
    expect(screen.getByText(/Hỗ trợ tự động cập nhật/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Cập nhật ngay" }));
    expect(onInstallNow).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Để sau" }));
    expect(onDefer).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Bỏ qua bản này" }));
    expect(onSkipVersion).toHaveBeenCalledTimes(1);
  });

  it("shows active recording warning and triggers graceful stop & update", () => {
    const onForceStopAndInstall = vi.fn();

    render(
      <UpdateModal
        open={true}
        status="available"
        update={baseUpdate}
        progress={{ downloadedBytes: 0, totalBytes: null, percent: null }}
        activeWorkWarning={{ activeRecordings: 2, activeEditorExport: true }}
        errorMessage={null}
        onInstallNow={vi.fn()}
        onForceStopAndInstall={onForceStopAndInstall}
        onDismissActiveWorkWarning={vi.fn()}
        onDefer={vi.fn()}
        onSkipVersion={vi.fn()}
      />
    );

    expect(
      screen.getByText(/2 kênh đang ghi hình và 1 tác vụ xuất video đang chạy/)
    ).toBeTruthy();

    fireEvent.click(
      screen.getByRole("button", { name: "Dừng an toàn & Cập nhật" })
    );
    expect(onForceStopAndInstall).toHaveBeenCalledTimes(1);
  });
});
