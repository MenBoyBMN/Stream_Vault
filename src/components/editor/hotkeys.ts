export type EditorHotkeyAction =
  | "playPause"
  | "shuttleForward"
  | "shuttlePause"
  | "shuttleBack"
  | "split"
  | "trimStart"
  | "trimEnd"
  | "markIn"
  | "markOut"
  | "prevBoundary"
  | "nextBoundary"
  | "deleteSegment"
  | "stepBack"
  | "stepForward"
  | "frameBack"
  | "frameForward"
  | "toggleLeftPanel"
  | "toggleRightPanel"
  | "toggleFocusVideo";

export type EditorHotkeyMap = Record<EditorHotkeyAction, string>;

export const EDITOR_HOTKEYS_STORAGE_KEY = "streamvault.editor.hotkeys.v1";

export const DEFAULT_EDITOR_HOTKEYS: EditorHotkeyMap = {
  playPause: "Space",
  shuttleForward: "L",
  shuttlePause: "K",
  shuttleBack: "J",
  split: "S",
  trimStart: "Q",
  trimEnd: "W",
  markIn: "I",
  markOut: "O",
  prevBoundary: "[",
  nextBoundary: "]",
  deleteSegment: "Delete",
  stepBack: "ArrowLeft",
  stepForward: "ArrowRight",
  frameBack: ",",
  frameForward: ".",
  toggleLeftPanel: "B",
  toggleRightPanel: "N",
  toggleFocusVideo: "F",
};

export const EDITOR_HOTKEY_GROUPS: {
  title: string;
  items: { id: EditorHotkeyAction; label: string }[];
}[] = [
  {
    title: "Bố cục khung nhìn",
    items: [
      { id: "toggleLeftPanel", label: "Ẩn / hiện Kho Clip bên trái" },
      { id: "toggleRightPanel", label: "Ẩn / hiện Công cụ bên phải" },
      { id: "toggleFocusVideo", label: "Mở rộng khung video chính (tắt cả 2 bên)" },
    ],
  },
  {
    title: "Phát lại & Di chuyển",
    items: [
      { id: "playPause", label: "Phát / Tạm dừng" },
      { id: "shuttleForward", label: "Phát / Tua nhanh tới (L)" },
      { id: "shuttlePause", label: "Dừng / Reset tốc độ xem trước" },
      { id: "shuttleBack", label: "Giảm tốc / Lùi nhanh" },
      { id: "stepBack", label: "Lùi 1 giây (giữ Shift: 5 giây)" },
      { id: "stepForward", label: "Tới 1 giây (giữ Shift: 5 giây)" },
      { id: "frameBack", label: "Lùi 1 khung hình" },
      { id: "frameForward", label: "Tới 1 khung hình" },
    ],
  },
  {
    title: "Cắt ghép",
    items: [
      { id: "split", label: "Tách đoạn tại đầu đọc" },
      { id: "trimStart", label: "Cắt bỏ phần đầu đoạn" },
      { id: "trimEnd", label: "Cắt bỏ phần cuối đoạn" },
      { id: "markIn", label: "Đánh dấu điểm vào (In)" },
      { id: "markOut", label: "Đánh dấu điểm ra (Out)" },
      { id: "prevBoundary", label: "Nhảy về mép đoạn trước" },
      { id: "nextBoundary", label: "Nhảy tới mép đoạn tiếp" },
      { id: "deleteSegment", label: "Xóa đoạn đang chọn" },
    ],
  },
];

export function normalizeKeyFromEvent(e: {
  code?: string;
  key: string;
}): string {
  if (e.code === "Space" || e.key === " ") return "Space";
  // Map physical KeyA..KeyZ via e.code so hotkeys continue working under Vietnamese IME (Telex/VNI).
  if (e.code && /^Key[A-Z]$/.test(e.code)) return e.code.slice(3);
  if (e.key.length === 1) return e.key.toUpperCase();
  return e.key;
}

export function formatHotkeyBadge(key: string): string {
  switch (key) {
    case "Space":
      return "Space";
    case "ArrowLeft":
      return "←";
    case "ArrowRight":
      return "→";
    case "ArrowUp":
      return "↑";
    case "ArrowDown":
      return "↓";
    case "Delete":
      return "Del";
    case "Backspace":
      return "Bksp";
    default:
      return key;
  }
}

export function loadEditorHotkeys(): EditorHotkeyMap {
  try {
    const raw = window.localStorage.getItem(EDITOR_HOTKEYS_STORAGE_KEY);
    if (!raw) return { ...DEFAULT_EDITOR_HOTKEYS };
    const parsed = JSON.parse(raw) as Partial<Record<string, unknown>>;
    const next: EditorHotkeyMap = { ...DEFAULT_EDITOR_HOTKEYS };
    for (const action of Object.keys(DEFAULT_EDITOR_HOTKEYS) as EditorHotkeyAction[]) {
      const val = parsed[action];
      if (typeof val === "string" && val.trim().length > 0) {
        next[action] = val.trim();
      }
    }
    return next;
  } catch {
    return { ...DEFAULT_EDITOR_HOTKEYS };
  }
}

export function saveEditorHotkeys(map: EditorHotkeyMap): void {
  try {
    window.localStorage.setItem(EDITOR_HOTKEYS_STORAGE_KEY, JSON.stringify(map));
  } catch {
    // Ignore storage quota / privacy mode errors
  }
}

export function resetEditorHotkeys(): EditorHotkeyMap {
  const fresh = { ...DEFAULT_EDITOR_HOTKEYS };
  saveEditorHotkeys(fresh);
  return fresh;
}

export function findConflictingAction(
  map: EditorHotkeyMap,
  targetAction: EditorHotkeyAction,
  candidateKey: string
): { id: EditorHotkeyAction; label: string } | null {
  for (const group of EDITOR_HOTKEY_GROUPS) {
    for (const item of group.items) {
      if (item.id !== targetAction && map[item.id] === candidateKey) {
        return item;
      }
    }
  }
  return null;
}

export function isLayoutHotkeyAction(action: EditorHotkeyAction): boolean {
  return (
    action === "toggleLeftPanel" ||
    action === "toggleRightPanel" ||
    action === "toggleFocusVideo"
  );
}
