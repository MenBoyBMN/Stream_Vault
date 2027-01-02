import { useEffect, useState } from "react";
import { motion } from "motion/react";
import {
  EDITOR_HOTKEY_GROUPS,
  findConflictingAction,
  formatHotkeyBadge,
  normalizeKeyFromEvent,
  type EditorHotkeyAction,
  type EditorHotkeyMap,
} from "./hotkeys";
import { SvCloseIcon, SvKeyboardIcon } from "../icons/StreamVaultIcons";
import { ModalPortal } from "../ui/ModalPortal";

interface HotkeyModalProps {
  open: boolean;
  hotkeys: EditorHotkeyMap;
  onUpdate: (action: EditorHotkeyAction, key: string) => void;
  onReset: () => void;
  onClose: () => void;
}

const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta"]);

export function HotkeyModal({
  open,
  hotkeys,
  onUpdate,
  onReset,
  onClose,
}: HotkeyModalProps) {
  const [capturingId, setCapturingId] = useState<EditorHotkeyAction | null>(null);
  const [conflictText, setConflictText] = useState<string>("");

  useEffect(() => {
    if (!open) {
      setCapturingId(null);
      setConflictText("");
      return;
    }

    const onKeyDown = (e: KeyboardEvent) => {
      if (capturingId) {
        e.preventDefault();
        e.stopPropagation();
        if (e.key === "Escape") {
          setCapturingId(null);
          setConflictText("");
          return;
        }
        if (MODIFIER_KEYS.has(e.key)) return;
        if (e.ctrlKey || e.metaKey || e.altKey) {
          setConflictText(
            "Chỉ hỗ trợ phím đơn (không kèm Ctrl / Alt / Meta)."
          );
          return;
        }
        const nextKey = normalizeKeyFromEvent(e);
        const conflict = findConflictingAction(hotkeys, capturingId, nextKey);
        if (conflict) {
          setConflictText(
            `Phím "${formatHotkeyBadge(nextKey)}" đang được gán cho "${conflict.label}". Hãy chọn phím khác.`
          );
          return;
        }
        onUpdate(capturingId, nextKey);
        setCapturingId(null);
        setConflictText("");
        return;
      }

      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };

    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, capturingId, hotkeys, onUpdate, onClose]);

  if (!open) return null;

  return (
    <ModalPortal>
      <div
        onClick={onClose}
        className="fixed inset-0 z-50 flex items-center justify-center p-4"
        style={{ background: "var(--sv-overlay)", backdropFilter: "blur(10px)" }}
      >
      <motion.div
        role="dialog"
        aria-modal="true"
        aria-label="Tùy chỉnh phím tắt trình chỉnh sửa"
        initial={{ opacity: 0, scale: 0.96, y: 8 }}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        transition={{ type: "spring", stiffness: 400, damping: 32 }}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-lg max-h-[84vh] rounded-[18px] sv-glass-float flex flex-col overflow-hidden"
      >
        <div className="px-5 py-4 border-b border-[var(--sv-border)] flex items-center justify-between gap-3 shrink-0">
          <div className="flex items-center gap-2.5">
            <SvKeyboardIcon className="w-5 h-5 text-[var(--sv-accent)]" />
            <h2 className="text-[15.5px] font-bold text-[var(--sv-ink)]">
              Tùy chỉnh phím tắt
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng tùy chỉnh phím tắt"
            className="sv-btn w-7 h-7 p-0 rounded-[9px]"
          >
            <SvCloseIcon className="w-3.5 h-3.5" />
          </button>
        </div>

        <div className="flex-1 min-h-0 overflow-y-auto p-5 space-y-4">
          <div className="rounded-[11px] bg-[var(--sv-accent-soft)] border border-[var(--sv-accent-line)] px-3.5 py-2.5 text-xs text-[var(--sv-ink)] flex items-center gap-2.5">
            <SvKeyboardIcon className="w-4 h-4 text-[var(--sv-accent)] shrink-0" />
            <span>
              Phím tắt chỉ hoạt động khi bạn đang mở trang{" "}
              <strong>Chỉnh sửa</strong>.
            </span>
          </div>

          {conflictText && (
            <div
              role="alert"
              className="rounded-[10px] bg-[var(--sv-rec-soft)] border border-[var(--sv-rec-line)] px-3.5 py-2 text-xs font-medium text-[var(--sv-rec)]"
            >
              {conflictText}
            </div>
          )}

          {EDITOR_HOTKEY_GROUPS.map((group) => (
            <div key={group.title} className="space-y-1.5">
              <div className="text-[11px] font-semibold uppercase tracking-wider text-[var(--sv-ink-3)] px-1">
                {group.title}
              </div>
              <div className="rounded-[12px] sv-well overflow-hidden divide-y divide-[var(--sv-border)]">
                {group.items.map((item) => {
                  const listening = capturingId === item.id;
                  return (
                    <div
                      key={item.id}
                      className="px-3.5 py-2.5 flex items-center justify-between gap-3 text-xs text-[var(--sv-ink-2)]"
                    >
                      <span>{item.label}</span>
                      <button
                        type="button"
                        onClick={() => {
                          setCapturingId(listening ? null : item.id);
                          setConflictText("");
                        }}
                        className={`min-w-[116px] h-[29px] px-3 rounded-[8px] border text-[11px] transition-colors cursor-pointer ${
                          listening
                            ? "bg-[var(--sv-accent-soft)] border-[var(--sv-accent)] text-[var(--sv-accent)] font-semibold"
                            : "bg-[var(--sv-glass-card)] border-[var(--sv-border-strong)] text-[var(--sv-ink)] font-mono hover:border-[var(--sv-accent-line)]"
                        }`}
                      >
                        {listening
                          ? "Nhấn phím mới..."
                          : formatHotkeyBadge(hotkeys[item.id])}
                      </button>
                    </div>
                  );
                })}
              </div>
            </div>
          ))}
        </div>

        <div className="px-5 py-3 border-t border-[var(--sv-border)] flex items-center justify-between gap-2 shrink-0">
          <button
            type="button"
            onClick={() => {
              onReset();
              setCapturingId(null);
              setConflictText("");
            }}
            className="sv-btn h-[32px] px-3 text-xs"
          >
            Khôi phục mặc định
          </button>
          <button
            type="button"
            onClick={onClose}
            className="sv-btn sv-btn-primary h-[32px] px-4 text-xs"
          >
            Xong
          </button>
        </div>
      </motion.div>
    </div>
    </ModalPortal>
  );
}
