import { useCallback, useEffect, useId, useRef, useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  FolderCheck,
  Loader2,
  RefreshCw,
  ShieldAlert,
  Trash2,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { formatBytes, formatError } from "../lib/format";
import { ModalPortal } from "./ui/ModalPortal";
import type { UninstallPreviewReport } from "../types";

interface UninstallAppModalProps {
  open: boolean;
  onClose: () => void;
}

const CONFIRM_KEYWORD = "XOA";

export function UninstallAppModal({ open, onClose }: UninstallAppModalProps) {
  const titleId = useId();
  const [loading, setLoading] = useState(false);
  const [report, setReport] = useState<UninstallPreviewReport | null>(null);
  const [confirmInput, setConfirmInput] = useState("");
  const [busyUninstall, setBusyUninstall] = useState(false);
  const [exportingBackup, setExportingBackup] = useState(false);
  const [feedback, setFeedback] = useState<{
    type: "ok" | "err";
    text: string;
  } | null>(null);

  const loadSeqRef = useRef(0);
  const loadPreview = useCallback(async () => {
    const seq = ++loadSeqRef.current;
    setLoading(true);
    setFeedback(null);
    setReport(null);
    try {
      const data = await api.getUninstallPreview();
      if (loadSeqRef.current === seq) {
        setReport(data);
      }
    } catch (err) {
      if (loadSeqRef.current === seq) {
        setFeedback({ type: "err", text: formatError(err) });
      }
    } finally {
      if (loadSeqRef.current === seq) {
        setLoading(false);
      }
    }
  }, []);

  useEffect(() => {
    if (!open) {
      loadSeqRef.current += 1;
      setReport(null);
      return;
    }
    setConfirmInput("");
    setBusyUninstall(false);
    setFeedback(null);
    void loadPreview();
  }, [open, loadPreview]);

  useEscapeKey(open && !busyUninstall && !exportingBackup, onClose);

  if (!open) return null;

  const isConfirmed = confirmInput.trim().toUpperCase() === CONFIRM_KEYWORD;
  const canSubmit =
    Boolean(report?.canProceed) && isConfirmed && !busyUninstall && !loading;

  const handleBackupChannels = async () => {
    const today = new Date().toISOString().slice(0, 10);
    let chosenPath: string | string[] | null;
    try {
      chosenPath = await saveDialog({
        defaultPath: `streamvault-channels-backup-${today}.json`,
        filters: [{ name: "StreamVault Channels JSON", extensions: ["json"] }],
        title: "Lưu bản dự phòng danh sách kênh trước khi xóa",
      });
    } catch (err) {
      setFeedback({ type: "err", text: formatError(err) });
      return;
    }
    if (typeof chosenPath !== "string" || !chosenPath.trim()) return;

    setExportingBackup(true);
    setFeedback(null);
    try {
      const count = await api.exportChannelsToFile(chosenPath, [], false, true);
      setFeedback({
        type: "ok",
        text: `Đã xuất dự phòng ${count} kênh (kèm nhóm kênh) thành công.`,
      });
    } catch (err) {
      setFeedback({ type: "err", text: formatError(err) });
    } finally {
      setExportingBackup(false);
    }
  };

  const handleConfirmUninstall = async () => {
    if (!canSubmit) return;
    setBusyUninstall(true);
    setFeedback(null);
    try {
      const res = await api.executeFullUninstall(confirmInput.trim());
      setFeedback({ type: "ok", text: res.message });
      if (!res.scheduled) {
        setBusyUninstall(false);
      }
    } catch (err) {
      setFeedback({ type: "err", text: formatError(err) });
      setBusyUninstall(false);
      void loadPreview();
    }
  };

  const installKindLabel =
    report?.installKind === "nsis"
      ? "Bản cài đặt Windows (NSIS)"
      : report?.installKind === "devBuild"
      ? "Bản chạy từ mã nguồn (Dev)"
      : "Bản chạy trực tiếp (Portable)";

  return (
    <ModalPortal>
      <div
        className="fixed inset-0 z-50 bg-[var(--sv-overlay)] flex items-center justify-center p-4 sv-backdrop-in"
        onClick={() => {
          if (!busyUninstall && !exportingBackup) onClose();
        }}
      >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-2xl max-h-[90vh] rounded-[16px] sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl flex flex-col overflow-hidden sv-modal-in"
      >
        {/* Header */}
        <div className="px-5 py-4 border-b border-[var(--sv-border)] flex items-center justify-between gap-3 bg-rose-500/[0.06]">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl sv-icon-box flex items-center justify-center text-[var(--sv-rec)] shrink-0">
              <ShieldAlert className="w-5 h-5" />
            </div>
            <div>
              <h3 id={titleId} className="text-sm font-semibold text-[var(--sv-ink)]">
                Xóa hoàn toàn StreamVault
              </h3>
              <p className="text-[11px] text-[var(--sv-rec)]/80 mt-0.5">
                Gỡ bỏ ứng dụng và toàn bộ dữ liệu phát sinh như chưa từng cài đặt trên máy này.
              </p>
            </div>
          </div>

          <button
            type="button"
            disabled={busyUninstall || exportingBackup}
            onClick={onClose}
            aria-label="Đóng hộp thoại"
            className="p-1.5 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-pill)] disabled:opacity-40 cursor-pointer transition-colors"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Body */}
        <div className="p-5 overflow-y-auto space-y-4 text-xs">
          {loading && !report ? (
            <div className="py-10 flex items-center justify-center gap-2 text-[var(--sv-ink-3)]">
              <Loader2 className="w-4 h-4 animate-spin text-[var(--sv-rec)]" />
              <span>Đang quét các thành phần liên quan đến StreamVault...</span>
            </div>
          ) : report ? (
            <>
              {/* Summary row */}
              <div className="flex items-center justify-between flex-wrap gap-2 rounded-xl sv-well px-3.5 py-2.5 border border-[var(--sv-border)]">
                <div className="flex items-center gap-2 text-[11px] text-[var(--sv-ink-2)]">
                  <span className="px-2 py-0.5 rounded bg-[var(--sv-tag-bg)] border border-[var(--sv-border)] text-[var(--sv-ink-2)] font-medium">
                    {installKindLabel}
                  </span>
                  <span className="text-[var(--sv-ink-3)]">•</span>
                  <span>
                    Dung lượng sẽ giải phóng:{" "}
                    <strong className="text-[var(--sv-rec)] font-num tabular-nums">
                      {formatBytes(report.totalRemoveBytes)}
                    </strong>
                  </span>
                </div>
                <button
                  type="button"
                  disabled={loading || busyUninstall}
                  onClick={() => void loadPreview()}
                  className="flex items-center gap-1 text-[11px] text-[var(--sv-ink-2)] hover:text-white cursor-pointer disabled:opacity-40"
                >
                  <RefreshCw className={`w-3 h-3 ${loading ? "animate-spin" : ""}`} />
                  <span>Quét lại</span>
                </button>
              </div>

              {/* Active blocker warning */}
              {!report.canProceed && report.blockerMessage && (
                <div className="rounded-xl sv-banner sv-banner-pend px-3.5 py-3 flex items-start gap-2.5">
                  <AlertTriangle className="w-4 h-4 text-[var(--sv-pend)] shrink-0 mt-0.5" />
                  <div className="space-y-1">
                    <div className="font-semibold text-[var(--sv-ink)]">
                      Đang có tác vụ hoạt động
                    </div>
                    <p className="text-[11px] leading-relaxed text-[var(--sv-pend)]/90">
                      {report.blockerMessage}
                    </p>
                  </div>
                </div>
              )}

              {/* Remove list */}
              <div className="space-y-2">
                <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-[var(--sv-rec)]">
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>Các mục sẽ bị xóa vĩnh viễn</span>
                </div>
                <div className="rounded-xl sv-card border-l-[2.5px] border-l-[var(--sv-rec)] divide-y divide-[var(--sv-border)]">
                  {report.removeItems.map((item) => (
                    <div
                      key={item.id}
                      className="px-3.5 py-2.5 flex items-start justify-between gap-3"
                    >
                      <div className="min-w-0">
                        <div className="text-[var(--sv-ink)] font-medium">{item.label}</div>
                        <div className="text-[11px] text-[var(--sv-ink-3)] font-mono truncate mt-0.5" title={item.path}>
                          {item.path}
                        </div>
                      </div>
                      <span className="text-[11px] font-num tabular-nums text-[var(--sv-ink-3)] shrink-0 mt-0.5">
                        {item.kind === "registry"
                          ? item.exists
                            ? "Đang bật"
                            : "Không có"
                          : item.exists
                          ? formatBytes(item.totalBytes)
                          : "Trống"}
                      </span>
                    </div>
                  ))}
                </div>
              </div>

              {/* Keep list */}
              <div className="space-y-2">
                <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-[var(--sv-ok)]">
                  <FolderCheck className="w-3.5 h-3.5" />
                  <span>Các mục được giữ nguyên an toàn</span>
                </div>
                <div className="rounded-xl sv-card border-l-[2.5px] border-l-[var(--sv-ok)] divide-y divide-[var(--sv-border)]">
                  {report.keepItems.map((item) => (
                    <div key={item.id} className="px-3.5 py-2.5 flex items-start gap-2.5">
                      <CheckCircle2 className="w-3.5 h-3.5 text-[var(--sv-ok)] shrink-0 mt-0.5" />
                      <div className="min-w-0">
                        <div className="text-[var(--sv-ink-2)] font-medium">{item.label}</div>
                        <div className="text-[11px] text-[var(--sv-ink-3)] font-mono truncate mt-0.5" title={item.path}>
                          {item.path}
                        </div>
                      </div>
                    </div>
                  ))}
                </div>
              </div>

              {/* Backup offer */}
              <div className="rounded-xl sv-well border border-[var(--sv-border)] px-3.5 py-3 flex items-center justify-between gap-3 flex-wrap">
                <div className="text-[11px] text-[var(--sv-ink-2)]">
                  Nên xuất dự phòng{" "}
                  <strong className="text-[var(--sv-ink)]">{report.channelCount} kênh</strong>{" "}
                  (và nhóm kênh) trước khi xóa để có thể nạp lại nếu cài mới.
                </div>
                <button
                  type="button"
                  disabled={exportingBackup || busyUninstall || report.channelCount === 0}
                  onClick={() => void handleBackupChannels()}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.07] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border-strong)] disabled:opacity-45 text-[11px] font-medium text-[var(--sv-ink)] transition-colors cursor-pointer shrink-0"
                >
                  {exportingBackup ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Download className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
                  )}
                  <span>Xuất danh sách kênh dự phòng</span>
                </button>
              </div>

              {/* Keyword confirmation */}
              <div className="space-y-1.5">
                <label
                  htmlFor="sv-uninstall-confirm-input"
                  className="block text-[11px] text-[var(--sv-ink-2)]"
                >
                  Nhập{" "}
                  <code className="px-1.5 py-0.5 rounded bg-[var(--sv-bg-well)] border border-[var(--sv-border-strong)] text-[var(--sv-rec)] font-mono font-semibold">
                    {CONFIRM_KEYWORD}
                  </code>{" "}
                  để mở khóa nút xóa vĩnh viễn:
                </label>
                <input
                  id="sv-uninstall-confirm-input"
                  type="text"
                  autoComplete="off"
                  spellCheck={false}
                  disabled={busyUninstall || !report.canProceed}
                  value={confirmInput}
                  onChange={(e) => setConfirmInput(e.target.value)}
                  placeholder={`Gõ ${CONFIRM_KEYWORD} tại đây...`}
                  className="w-full px-3 py-2 rounded-lg sv-input text-xs font-mono uppercase tracking-wider disabled:opacity-45 focus:border-rose-400"
                />
              </div>
            </>
          ) : null}

          {feedback && (
            <div
              className={`rounded-lg px-3.5 py-2.5 text-[11px] border ${
                feedback.type === "ok"
                  ? "sv-banner sv-banner-ok"
                  : "sv-banner sv-banner-rec"
              }`}
            >
              {feedback.text}
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="px-5 py-3.5 border-t border-[var(--sv-border)] flex items-center justify-end gap-2.5 bg-[var(--sv-bg-well)]">
          <button
            type="button"
            disabled={busyUninstall}
            onClick={onClose}
            className="px-3.5 py-2 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] disabled:opacity-45 text-xs font-medium text-[var(--sv-ink-2)] transition-colors cursor-pointer"
          >
            Hủy
          </button>
          <button
            type="button"
            disabled={!canSubmit}
            onClick={() => void handleConfirmUninstall()}
            className="flex items-center gap-1.5 px-4 py-2 rounded-lg bg-[var(--sv-rec)] hover:opacity-90 disabled:opacity-40 disabled:cursor-not-allowed text-xs font-semibold text-white transition-opacity cursor-pointer"
          >
            {busyUninstall ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Trash2 className="w-3.5 h-3.5" />
            )}
            <span>
              {busyUninstall ? "Đang đóng ứng dụng & xóa..." : "Xóa vĩnh viễn StreamVault"}
            </span>
          </button>
        </div>
      </div>
      </div>
    </ModalPortal>
  );
}
