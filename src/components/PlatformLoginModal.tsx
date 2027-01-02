import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  SvAlertIcon,
  SvCloseIcon,
  SvGlobeIcon,
  SvRefreshIcon,
  SvShieldIcon,
} from "./icons/StreamVaultIcons";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { api } from "../lib/api";
import { formatError } from "../lib/format";
import type {
  OpenLoginWindowResult,
  Platform,
  PlatformAuthSession,
  PlatformSpec,
} from "../types";

interface PlatformLoginModalProps {
  platform: Platform | null;
  platformSpec?: PlatformSpec;
  triggerChannelId?: string | null;
  isRelogin?: boolean;
  onClose: () => void;
  onCompleted: (platform: Platform, session: PlatformAuthSession) => void;
  onOpenSettingsAccounts?: () => void;
}

export function PlatformLoginModal({
  platform,
  platformSpec,
  triggerChannelId,
  isRelogin = false,
  onClose,
  onCompleted,
  onOpenSettingsAccounts,
}: PlatformLoginModalProps) {
  const [opening, setOpening] = useState(false);
  const [saving, setSaving] = useState(false);
  const [windowClosed, setWindowClosed] = useState(false);
  const [openInfo, setOpenInfo] = useState<OpenLoginWindowResult | null>(null);
  const [error, setError] = useState<string | null>(null);

  const label = platformSpec?.label ?? platform ?? "";
  const shortTag = platformSpec?.shortTag ?? "";

  const openWindow = async (targetPlatform: Platform) => {
    setOpening(true);
    setWindowClosed(false);
    setError(null);
    try {
      const info = await api.openPlatformLoginWindow(targetPlatform);
      setOpenInfo(info);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setOpening(false);
    }
  };

  useEffect(() => {
    if (!platform) {
      setOpenInfo(null);
      setError(null);
      setWindowClosed(false);
      setOpening(false);
      setSaving(false);
      return;
    }

    let cancelled = false;
    let unlisten: (() => void) | null = null;

    const isCancelled = () => cancelled;
    void (async () => {
      setOpening(true);
      setWindowClosed(false);
      setError(null);
      try {
        const info = await api.openPlatformLoginWindow(platform);
        if (isCancelled()) {
          await api.cancelPlatformLogin(platform).catch(() => {});
          return;
        }
        setOpenInfo(info);
      } catch (err) {
        if (!isCancelled()) {
          setError(formatError(err));
        }
      } finally {
        if (!isCancelled()) {
          setOpening(false);
        }
      }
    })();

    void api
      .onPlatformLoginClosed((payload) => {
        if (!cancelled && payload.platform === platform) {
          setWindowClosed(true);
        }
      })
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {});

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [platform]);

  const handleCancel = async () => {
    if (platform) {
      try {
        await api.cancelPlatformLogin(platform);
      } catch {
        // Best effort close
      }
    }
    onClose();
  };

  useEscapeKey(platform !== null && !saving, () => {
    void handleCancel();
  });

  const handleComplete = async () => {
    if (!platform || saving) return;
    setSaving(true);
    setError(null);
    try {
      const session = await api.completePlatformLogin(
        platform,
        triggerChannelId ?? null
      );
      onCompleted(platform, session);
      onClose();
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const caveat = openInfo?.caveat ?? platformSpec?.webviewLoginCaveat ?? null;

  return (
    <AnimatePresence>
      {platform && (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.16 }}
          className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-[var(--sv-overlay)]"
          role="dialog"
          aria-modal="true"
          aria-labelledby="sv-platform-login-title"
        >
          <motion.div
            initial={{ opacity: 0, scale: 0.96, y: 10 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 8 }}
            transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
            className="w-full max-w-[460px] rounded-[18px] sv-card border border-[var(--sv-border-strong)] shadow-2xl overflow-hidden"
          >
            {/* Header */}
            <div className="px-5 py-4 border-b border-[var(--sv-border)] flex items-center justify-between gap-3">
              <div className="flex items-center gap-2.5 min-w-0">
                <div className="w-8 h-8 rounded-[10px] sv-icon-box flex items-center justify-center shrink-0">
                  <SvShieldIcon className="w-4 h-4 text-[var(--sv-accent)]" />
                </div>
                <div className="min-w-0">
                  <h2
                    id="sv-platform-login-title"
                    className="text-[14.5px] font-bold text-[var(--sv-ink)] truncate"
                  >
                    {isRelogin ? `Đăng nhập lại ${label}` : `Đăng nhập ${label}`}
                  </h2>
                  <p className="text-[11px] text-[var(--sv-ink-3)] truncate">
                    {shortTag ? `[${shortTag}] ` : ""}Cửa sổ WebView2 riêng biệt • Không lưu mật khẩu
                  </p>
                </div>
              </div>
              <button
                type="button"
                disabled={saving}
                onClick={() => void handleCancel()}
                aria-label="Đóng"
                className="w-7 h-7 rounded-[8px] flex items-center justify-center text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-bg-well)] cursor-pointer transition-colors disabled:opacity-40"
              >
                <SvCloseIcon className="w-4 h-4" />
              </button>
            </div>

            {/* Body */}
            <div className="p-5 space-y-3.5 text-xs">
              {openInfo?.proxyApplied && (
                <div className="sv-status-chip text-[11px]">
  <span className="w-1.5 h-1.5 rounded-full bg-[var(--sv-ok)]" />
                  <SvGlobeIcon className="w-3.5 h-3.5" />
                  <span>Đang dùng Proxy của ứng dụng</span>
                </div>
              )}

              {caveat && (
                <div className="rounded-[12px] p-3 sv-banner sv-banner-pend space-y-1.5">
                  <div className="flex items-start gap-2">
                    <SvAlertIcon className="w-4 h-4 shrink-0 mt-0.5" />
                    <div className="leading-relaxed text-[11.5px]">{caveat}</div>
                  </div>
                  {onOpenSettingsAccounts && (
                    <button
                      type="button"
                      onClick={() => {
                        void handleCancel();
                        onOpenSettingsAccounts();
                      }}
                      className="text-[11px] font-semibold underline cursor-pointer ml-6"
                    >
                      Mở mục Cookie chung dự phòng
                    </button>
                  )}
                </div>
              )}

              <ol className="space-y-2.5 rounded-[12px] bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-3.5 text-[var(--sv-ink-2)] leading-relaxed">
                <li className="flex items-start gap-2.5">
                  <span className="w-5 h-5 rounded-full bg-[var(--sv-bg-well)] border border-[var(--sv-border-strong)] text-[var(--sv-ink)] font-num text-[10.5px] font-bold flex items-center justify-center shrink-0 mt-0.5">
                    1
                  </span>
                  <span>
                    Đăng nhập vào <strong className="text-[var(--sv-ink)]">{label}</strong> trên cửa sổ vừa mở (hỗ trợ 2FA, quét QR, CAPTCHA). Nên dùng <strong className="text-[var(--sv-ink)]">tài khoản phụ</strong> để an toàn.
                  </span>
                </li>
                <li className="flex items-start gap-2.5">
                  <span className="w-5 h-5 rounded-full bg-[var(--sv-bg-well)] border border-[var(--sv-border-strong)] text-[var(--sv-ink)] font-num text-[10.5px] font-bold flex items-center justify-center shrink-0 mt-0.5">
                    2
                  </span>
                  <span>
                    Sau khi thấy đã vào được tài khoản, bấm nút{" "}
                    <strong className="text-[var(--sv-ink)]">Đã đăng nhập xong — Lưu phiên</strong> bên dưới.
                  </span>
                </li>
              </ol>

              {windowClosed && (
                <div className="rounded-[11px] p-3 border border-[var(--sv-border-strong)] bg-[var(--sv-bg-well)] flex items-center justify-between gap-3">
                  <span className="text-[11.5px] text-[var(--sv-ink-2)]">
                    Cửa sổ đăng nhập đã đóng.
                  </span>
                  <button
                    type="button"
                    disabled={opening}
                    onClick={() => void openWindow(platform)}
                    className="sv-btn h-[28px] px-2.5 text-[11px] shrink-0"
                  >
                    <SvRefreshIcon className={`w-3 h-3 ${opening ? "animate-spin" : ""}`} />
                    <span>Mở lại cửa sổ</span>
                  </button>
                </div>
              )}

              {error && (
                <div
                  role="alert"
                  className="rounded-[11px] p-3 sv-banner sv-banner-rec text-[11.5px] leading-relaxed"
                >
                  {error}
                </div>
              )}
            </div>

            {/* Footer */}
            <div className="px-5 py-3.5 border-t border-[var(--sv-border)] bg-[var(--sv-bg-well)]/60 flex items-center justify-end gap-2">
              <button
                type="button"
                disabled={saving}
                onClick={() => void handleCancel()}
                className="sv-btn h-[34px] px-3.5 text-xs"
              >
                Hủy
              </button>
              <button
                type="button"
                disabled={saving || opening || windowClosed}
                onClick={() => void handleComplete()}
                className="sv-btn sv-btn-primary h-[34px] px-4 text-xs"
              >
                {saving && <SvRefreshIcon className="w-3.5 h-3.5 animate-spin" />}
                <span>
                  {saving ? "Đang lưu phiên..." : "Đã đăng nhập xong — Lưu phiên"}
                </span>
              </button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
