import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LibraryView } from "../LibraryView";
import { LibraryPickerModal } from "../editor/LibraryPickerModal";
import type { RecordingEntry } from "../../types";

function makeRecording(
  id: string,
  channelName: string,
  date: Date
): RecordingEntry {
  return {
    id,
    channelId: `ch-${id}`,
    channelName,
    platform: "chaturbate",
    streamerSlug: channelName,
    filePath: `D:\\Videos\\${id}.mp4`,
    fileName: `${id}.mp4`,
    partNumber: 1,
    durationSecs: 120,
    fileSizeBytes: 1024 * 1024 * 50,
    resolution: "1080p",
    startedAt: date.toISOString(),
    endedAt: date.toISOString(),
    isEdited: false,
    isExternal: false,
  };
}

describe("Library date grouping UI", () => {
  const today = new Date();
  const yesterday = new Date(
    today.getFullYear(),
    today.getMonth(),
    today.getDate() - 1,
    18,
    0,
    0
  );
  const older = new Date(
    today.getFullYear(),
    today.getMonth(),
    today.getDate() - 3,
    14,
    30,
    0
  );

  const sampleRecordings: RecordingEntry[] = [
    makeRecording("rec-today", "today_channel", today),
    makeRecording("rec-yesterday", "yesterday_channel", yesterday),
    makeRecording("rec-older", "older_channel", older),
  ];

  beforeEach(() => {
    window.sessionStorage.clear();
  });

  afterEach(() => {
    cleanup();
  });

  it("expands only the newest day by default, remembers toggles in session, and auto-expands on search", () => {
    const noop = vi.fn();
    const { unmount } = render(
      <LibraryView
        recordings={sampleRecordings}
        previewPort={0}
        saveDir="D:\\Videos"
        discreetMode={false}
        onRefresh={noop}
        onOpenFolder={noop}
        onEdit={noop}
        onDelete={noop}
      />
    );

    // Only newest day is expanded initially
    expect(screen.getByText("today_channel")).toBeTruthy();
    expect(screen.queryByText("yesterday_channel")).toBeNull();
    expect(screen.queryByText("older_channel")).toBeNull();

    // Search auto-expands matching older day
    const searchInput = screen.getByPlaceholderText("Tìm tên kênh, tên file...");
    fireEvent.change(searchInput, { target: { value: "older_channel" } });
    expect(screen.getByText("older_channel")).toBeTruthy();

    // Clearing search restores previous collapsed state
    fireEvent.change(searchInput, { target: { value: "" } });
    expect(screen.queryByText("older_channel")).toBeNull();

    // Manually expand yesterday, then unmount and remount to verify session persistence
    const yesterdayHeader = screen.getByRole("button", { name: /Hôm qua/i });
    fireEvent.click(yesterdayHeader);
    expect(screen.getByText("yesterday_channel")).toBeTruthy();

    unmount();
    render(
      <LibraryView
        recordings={sampleRecordings}
        previewPort={0}
        saveDir="D:\\Videos"
        discreetMode={false}
        onRefresh={noop}
        onOpenFolder={noop}
        onEdit={noop}
        onDelete={noop}
      />
    );
    expect(screen.getByText("today_channel")).toBeTruthy();
    expect(screen.getByText("yesterday_channel")).toBeTruthy();
    expect(screen.queryByText("older_channel")).toBeNull();

    // Expand all / collapse all toggle
    fireEvent.click(screen.getByRole("button", { name: "Mở tất cả" }));
    expect(screen.getByText("older_channel")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Thu gọn tất cả" }));
    expect(screen.queryByText("today_channel")).toBeNull();
    expect(screen.queryByText("yesterday_channel")).toBeNull();
    expect(screen.queryByText("older_channel")).toBeNull();
  });

  it("groups recordings by date in LibraryPickerModal", () => {
    const onSelect = vi.fn();
    render(
      <LibraryPickerModal
        open={true}
        recordings={sampleRecordings}
        previewPort={0}
        search=""
        onSearchChange={vi.fn()}
        onSelect={onSelect}
        onClose={vi.fn()}
      />
    );

    expect(screen.getByText("today_channel")).toBeTruthy();
    expect(screen.queryByText("yesterday_channel")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /Hôm qua/i }));
    expect(screen.getByText("yesterday_channel")).toBeTruthy();

    fireEvent.click(screen.getByText("yesterday_channel"));
    expect(onSelect).toHaveBeenCalledWith(sampleRecordings[1]);
  });
});
