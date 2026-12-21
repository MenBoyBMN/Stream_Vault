import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { UninstallAppModal } from "../UninstallAppModal";
import { api } from "../../lib/api";
import type { UninstallPreviewReport } from "../../types";

vi.mock("@tauri-apps/plugin-dialog", () => ({
  save: vi.fn(),
}));

vi.mock("../../lib/api", () => ({
  api: {
    getUninstallPreview: vi.fn(),
    executeFullUninstall: vi.fn(),
    exportChannelsToFile: vi.fn(),
  },
}));

const baseReport: UninstallPreviewReport = {
  installKind: "portable",
  currentExePath: "C:\\Apps\\StreamVault.exe",
  uninstallerPath: null,
  removeItems: [
    {
      id: "appdata_roaming",
      label: "Dữ liệu ứng dụng & database",
      path: "C:\\Users\\Test\\AppData\\Roaming\\com.streamvault.desktop",
      totalBytes: 10 * 1024 * 1024,
      exists: true,
      kind: "dir",
    },
  ],
  keepItems: [
    {
      id: "keep_video_0",
      label: "Thư mục lưu video & MP4 đã ghi",
      path: "C:\\Users\\Test\\Videos\\StreamVault",
      totalBytes: 0,
      exists: true,
      kind: "dir",
    },
  ],
  totalRemoveBytes: 10 * 1024 * 1024,
  blockers: {
    activeRecordings: 0,
    finalizingSessions: 0,
    startingRecordings: 0,
    activeEditorExport: false,
    activeAnalysis: false,
  },
  canProceed: true,
  blockerMessage: null,
  channelCount: 3,
  videoDirsChecked: ["C:\\Users\\Test\\Videos\\StreamVault"],
};

describe("UninstallAppModal", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("renders preview items and requires typing XOA to enable uninstall", async () => {
    vi.mocked(api.getUninstallPreview).mockResolvedValueOnce(baseReport);
    vi.mocked(api.executeFullUninstall).mockResolvedValueOnce({
      installKind: "portable",
      scheduled: true,
      message: "Đang gỡ bỏ...",
    });

    render(<UninstallAppModal open={true} onClose={vi.fn()} />);

    expect(await screen.findByText("Dữ liệu ứng dụng & database")).toBeTruthy();
    expect(screen.getByText("Thư mục lưu video & MP4 đã ghi")).toBeTruthy();

    const submitBtn = screen.getByRole("button", {
      name: /Xóa vĩnh viễn StreamVault/i,
    }) as HTMLButtonElement;
    expect(submitBtn.disabled).toBe(true);

    const input = screen.getByPlaceholderText(/Gõ XOA/i);
    fireEvent.change(input, { target: { value: "SAI" } });
    expect(submitBtn.disabled).toBe(true);

    fireEvent.change(input, { target: { value: "XOA" } });
    expect(submitBtn.disabled).toBe(false);

    fireEvent.click(submitBtn);
    await waitFor(() => {
      expect(api.executeFullUninstall).toHaveBeenCalledWith("XOA");
    });
  });

  it("blocks uninstall and shows warning when active work exists", async () => {
    vi.mocked(api.getUninstallPreview).mockResolvedValueOnce({
      ...baseReport,
      canProceed: false,
      blockers: {
        activeRecordings: 2,
        finalizingSessions: 0,
        startingRecordings: 0,
        activeEditorExport: false,
        activeAnalysis: false,
      },
      blockerMessage: "Không thể xóa StreamVault lúc này vì còn 2 phiên ghi hình đang chạy.",
    });

    render(<UninstallAppModal open={true} onClose={vi.fn()} />);

    expect(await screen.findByText(/2 phiên ghi hình đang chạy/i)).toBeTruthy();
    const input = screen.getByPlaceholderText(/Gõ XOA/i) as HTMLInputElement;
    const submitBtn = screen.getByRole("button", {
      name: /Xóa vĩnh viễn StreamVault/i,
    }) as HTMLButtonElement;
    expect(input.disabled).toBe(true);
    expect(submitBtn.disabled).toBe(true);
  });
});
