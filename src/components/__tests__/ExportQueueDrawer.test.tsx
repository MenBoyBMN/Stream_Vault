import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ExportQueueDrawer } from "../editor/ExportQueueDrawer";
import type { EditorExportQueueJob } from "../../types";

const baseJob: EditorExportQueueJob = {
  id: "job-1",
  outputFileName: "clip_1.mp4",
  outputDir: "D:\\Videos\\Edited",
  clipCount: 1,
  segmentCount: 1,
  frameAccurate: true,
  quality: "balanced",
  encoder: "auto",
  deleteSourcesAfter: false,
  status: "running",
  percent: 42,
  statusText: "Đang xuất bằng GPU AMD (AMF)...",
  mode: "reencode",
  createdAt: "2026-12-18T14:00:00Z",
  startedAt: "2026-12-18T14:00:01Z",
  finishedAt: null,
  result: null,
  error: null,
  sourcePaths: ["D:\\Videos\\src1.mp4"],
};

describe("ExportQueueDrawer", () => {
  it("renders jobs by status and fires cancel, remove, retry, open folder, and clear callbacks", () => {
    const jobs: EditorExportQueueJob[] = [
      baseJob,
      {
        ...baseJob,
        id: "job-2",
        outputFileName: "clip_2.mp4",
        status: "queued",
        percent: 0,
        statusText: "Đang chờ trong hàng đợi...",
        startedAt: null,
      },
      {
        ...baseJob,
        id: "job-3",
        outputFileName: "clip_3.mp4",
        status: "failed",
        percent: 12,
        statusText: "Xuất video thất bại",
        error: "Không đủ dung lượng ổ đĩa",
      },
      {
        ...baseJob,
        id: "job-4",
        outputFileName: "clip_4.mp4",
        status: "completed",
        percent: 100,
        statusText: "Xuất video hoàn tất!",
        result: {
          outputPath: "D:\\Videos\\Edited\\clip_4.mp4",
          fileName: "clip_4.mp4",
          durationSecs: 95,
          fileSizeBytes: 24_000_000,
          resolution: "1080p",
          usedFastCopy: false,
          encoderUsed: "amf",
          recording: null,
          deletedSources: 0,
        },
      },
    ];

    const onClose = vi.fn();
    const onCancelOrRemove = vi.fn();
    const onRetry = vi.fn();
    const onClearFinished = vi.fn();
    const onOpenFolder = vi.fn();
    const onGoToLibrary = vi.fn();

    render(
      <ExportQueueDrawer
        open={true}
        jobs={jobs}
        onClose={onClose}
        onCancelOrRemove={onCancelOrRemove}
        onRetry={onRetry}
        onClearFinished={onClearFinished}
        onOpenFolder={onOpenFolder}
        onGoToLibrary={onGoToLibrary}
      />
    );

    expect(screen.getByText("42%")).toBeTruthy();
    expect(screen.getByText("clip_1.mp4")).toBeTruthy();
    expect(screen.getByText("clip_2.mp4")).toBeTruthy();
    expect(screen.getByText("Không đủ dung lượng ổ đĩa")).toBeTruthy();
    expect(screen.getByText(/1080p • GPU AMD \(AMF\)/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Hủy" }));
    expect(onCancelOrRemove).toHaveBeenCalledWith("job-1");

    fireEvent.click(screen.getByRole("button", { name: "Bỏ khỏi hàng đợi" }));
    expect(onCancelOrRemove).toHaveBeenCalledWith("job-2");

    fireEvent.click(screen.getByRole("button", { name: "Thử lại" }));
    expect(onRetry).toHaveBeenCalledWith("job-3");

    fireEvent.click(screen.getByRole("button", { name: "Mở thư mục" }));
    expect(onOpenFolder).toHaveBeenCalledWith(
      "D:\\Videos\\Edited\\clip_4.mp4"
    );

    fireEvent.click(screen.getByRole("button", { name: "Dọn đã xong" }));
    expect(onClearFinished).toHaveBeenCalledTimes(1);

    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
