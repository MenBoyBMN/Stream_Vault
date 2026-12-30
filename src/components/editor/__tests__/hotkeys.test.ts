import { beforeEach, describe, expect, it } from "vitest";
import {
  DEFAULT_EDITOR_HOTKEYS,
  EDITOR_HOTKEYS_STORAGE_KEY,
  findConflictingAction,
  formatHotkeyBadge,
  isLayoutHotkeyAction,
  loadEditorHotkeys,
  normalizeKeyFromEvent,
  resetEditorHotkeys,
  saveEditorHotkeys,
} from "../hotkeys";

describe("editor hotkeys helper", () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it("loads defaults when storage is empty and persists custom bindings", () => {
    expect(loadEditorHotkeys()).toEqual(DEFAULT_EDITOR_HOTKEYS);

    const updated = { ...DEFAULT_EDITOR_HOTKEYS, split: "X", toggleFocusVideo: "Z" };
    saveEditorHotkeys(updated);

    const loaded = loadEditorHotkeys();
    expect(loaded.split).toBe("X");
    expect(loaded.toggleFocusVideo).toBe("Z");
    expect(window.localStorage.getItem(EDITOR_HOTKEYS_STORAGE_KEY)).toBeTruthy();

    const reset = resetEditorHotkeys();
    expect(reset).toEqual(DEFAULT_EDITOR_HOTKEYS);
    expect(loadEditorHotkeys()).toEqual(DEFAULT_EDITOR_HOTKEYS);
  });

  it("detects conflicts across actions and excludes the target action itself", () => {
    expect(
      findConflictingAction(DEFAULT_EDITOR_HOTKEYS, "split", "S")
    ).toBeNull();

    const conflict = findConflictingAction(
      DEFAULT_EDITOR_HOTKEYS,
      "split",
      "F"
    );
    expect(conflict?.id).toBe("toggleFocusVideo");
  });

  it("normalizes and formats key names properly", () => {
    expect(normalizeKeyFromEvent({ code: "Space", key: " " })).toBe("Space");
    expect(normalizeKeyFromEvent({ key: "k" })).toBe("K");
    expect(normalizeKeyFromEvent({ key: "ArrowLeft" })).toBe("ArrowLeft");
    expect(formatHotkeyBadge("ArrowLeft")).toBe("←");
    expect(formatHotkeyBadge("Delete")).toBe("Del");
    expect(isLayoutHotkeyAction("toggleFocusVideo")).toBe(true);
    expect(isLayoutHotkeyAction("split")).toBe(false);
  });
});
