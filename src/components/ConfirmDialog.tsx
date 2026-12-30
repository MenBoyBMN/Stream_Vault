import { useId } from "react";
import { AlertTriangle, X } from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { ModalPortal } from "./ui/ModalPortal";

interface ConfirmDialogProps {
  open: boolean;
  title: string;
  description: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
  busy?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ConfirmDialog({
  open,
  title,
  description,
  confirmLabel = "Xác nhận",
  cancelLabel = "Hủy",
  danger = true,
  busy = false,
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  const titleId = useId();
  useEscapeKey(open && !busy, onCancel);

  if (!open) return null;

  return (
    <ModalPortal>
      <div
        onClick={() => {
          if (!busy) onCancel();
        }}
        className="fixed inset-0 z-50 bg-[var(--sv-overlay)] backdrop-blur-sm flex items-center justify-center p-4 sv-backdrop-in"
      >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-md rounded-[16px] sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl overflow-hidden sv-modal-in"
      >
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-[var(--sv-border)] sv-glass-float">
          <div className="flex items-center gap-2.5 min-w-0">
            <div
              className={`p-1.5 rounded-lg border shrink-0 ${
                danger
                  ? "bg-rose-500/15 border-rose-500/30 text-[var(--sv-rec)]"
                  : "bg-amber-500/15 border-amber-500/30 text-[var(--sv-pend)]"
              }`}
            >
              <AlertTriangle className="w-4 h-4" />
            </div>
            <h2 id={titleId} className="text-sm font-semibold text-[var(--sv-ink)] truncate">
              {title}
            </h2>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={onCancel}
            aria-label="Đóng hộp thoại xác nhận"
            className="p-1.5 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card)] disabled:opacity-40 cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-4">
          <p className="text-xs text-[var(--sv-ink-2)] leading-relaxed whitespace-pre-line">
            {description}
          </p>

          <div className="flex items-center justify-end gap-2 pt-1">
            <button
              type="button"
              disabled={busy}
              onClick={onCancel}
              className="px-3.5 py-2 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] disabled:opacity-50 text-xs font-medium text-[var(--sv-ink-2)] transition-colors cursor-pointer"
            >
              {cancelLabel}
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={onConfirm}
              className={`px-4 py-2 rounded-lg disabled:opacity-50 text-xs font-semibold text-white transition-colors cursor-pointer ${
                danger
                  ? "bg-rose-600 hover:bg-rose-500"
                  : "sv-btn-primary"
              }`}
            >
              {busy ? "Đang xử lý..." : confirmLabel}
            </button>
          </div>
        </div>
      </div>
    </div>
    </ModalPortal>
  );
}
