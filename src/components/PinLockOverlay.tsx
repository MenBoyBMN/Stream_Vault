import { useEffect, useRef, useState, type FormEvent } from "react";
import { Lock, Loader2 } from "lucide-react";
import { api } from "../lib/api";

interface PinLockOverlayProps {
  open: boolean;
  onUnlocked: () => void;
}

export function PinLockOverlay({ open, onUnlocked }: PinLockOverlayProps) {
  const [pin, setPin] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  // Reset PIN input and error when overlay opens/closes and block keyboard shortcuts behind it.
  useEffect(() => {
    if (!open) {
      setPin("");
      setError(null);
      setBusy(false);
      return;
    }
    setPin("");
    setError(null);
    inputRef.current?.focus();
    const onKeyDown = (e: KeyboardEvent) => {
      const root = dialogRef.current;
      if (!root) return;
      if (e.key !== "Tab") {
        // Allow typing digits / submitting inside the PIN input, but never let keys leak behind the lock screen.
        const inInput = e.target === inputRef.current;
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          return;
        }
        if (!inInput) {
          e.preventDefault();
          e.stopPropagation();
        } else {
          e.stopPropagation();
        }
        return;
      }
      const focusables = Array.from(
        root.querySelectorAll<HTMLElement>(
          'input:not([disabled]), button:not([disabled]), [tabindex]:not([tabindex="-1"])'
        )
      );
      if (focusables.length === 0) return;
      const first = focusables[0];
      const last = focusables[focusables.length - 1];
      if (e.shiftKey) {
        if (document.activeElement === first || !root.contains(document.activeElement)) {
          e.preventDefault();
          last.focus();
        }
      } else if (document.activeElement === last || !root.contains(document.activeElement)) {
        e.preventDefault();
        first.focus();
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open]);

  if (!open) return null;

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (pin.trim().length < 4) {
      setError("Nhập đủ 4–6 chữ số PIN.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const ok = await api.verifyAppPin(pin.trim());
      if (ok) {
        setPin("");
        onUnlocked();
      } else {
        setError("Mã PIN không chính xác.");
      }
    } catch (err) {
      const msg = typeof err === "string" ? err : err instanceof Error ? err.message : "";
      setError(msg || "Không kiểm tra được mã PIN.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      ref={dialogRef}
      role="dialog"
      aria-modal="true"
      aria-label="Ứng dụng đang bị khóa PIN"
      className="fixed inset-x-0 top-[34px] bottom-0 z-[100] bg-zinc-950/95 backdrop-blur-2xl flex items-center justify-center p-4"
    >
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-xs rounded-2xl sv-glass-float border border-[var(--sv-border-strong)] p-6 space-y-4 text-center shadow-2xl"
      >
        <div className="w-12 h-12 rounded-2xl bg-[var(--sv-accent-soft)] border border-[var(--sv-accent-line)] flex items-center justify-center mx-auto">
          <Lock className="w-6 h-6 text-[var(--sv-accent)]" />
        </div>
        <div>
          <h2 className="text-base font-semibold text-[var(--sv-ink)]">
            StreamVault đã khóa
          </h2>
          <p className="text-xs text-[var(--sv-ink-3)] mt-1">
            Nhập mã PIN để tiếp tục (ghi hình vẫn chạy ngầm).
          </p>
        </div>

        <input
          ref={inputRef}
          type="password"
          inputMode="numeric"
          autoFocus
          maxLength={6}
          value={pin}
          onChange={(e) => setPin(e.target.value.replace(/\D/g, ""))}
          placeholder="••••"
          aria-label="Mã PIN"
          className="w-full text-center tracking-[0.5em] text-lg font-mono rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-4 py-2.5 text-[var(--sv-ink)] focus:outline-none focus:border-teal-500"
        />

        {error && (
          <div className="text-xs text-[var(--sv-rec)]">{error}</div>
        )}

        <button
          type="submit"
          disabled={busy}
          className="w-full inline-flex items-center justify-center gap-1.5 px-4 py-2.5 rounded-xl sv-btn-primary text-xs font-semibold text-white cursor-pointer disabled:opacity-50"
        >
          {busy && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
          <span>Mở khóa</span>
        </button>
      </form>
    </div>
  );
}
