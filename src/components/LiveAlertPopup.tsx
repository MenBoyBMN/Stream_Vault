import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { formatCompactCount, formatDateTime, formatError, platformMeta } from "../lib/format";
import { playAlertChime } from "../lib/sound";
import { useTheme } from "../hooks/useTheme";
import {
  SvCheckIcon,
  SvCloseIcon,
  SvExportIcon,
  SvRadarIcon,
} from "./icons/StreamVaultIcons";
import type { AppStateSnapshot } from "../types";

const AUTO_DISMISS_MS = 5000;

export function LiveAlertPopup() {
  useTheme();
  const [state, setState] = useState<AppStateSnapshot | null>(null);
  const [busyIds, setBusyIds] = useState<Record<string, boolean>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [batchBusy, setBatchBusy] = useState(false);
  const [alertActive, setAlertActive] = useState(false);
  const [remainingMs, setRemainingMs] = useState(AUTO_DISMISS_MS);
  const [isHovered, setIsHovered] = useState(false);
  const prevPendingCountRef = useRef(0);

  useEffect(() => {
    let mounted = true;
    api
      .getAppState()
      .then((snap) => {
        if (!mounted) return;
        setState(snap);
        const count = snap.channels.filter(
          (c) => c.status === "pendingApproval"
        ).length;
        prevPendingCountRef.current = count;
        if (count > 0) {
          setRemainingMs(AUTO_DISMISS_MS);
          setAlertActive(true);
        }
      })
      .catch(() => {});

    const unlistenState = api.onStateUpdated((snap) => {
      if (!mounted) return;
      setState(snap);
      const count = snap.channels.filter(
        (c) => c.status === "pendingApproval"
      ).length;
      if (count === 0) {
        setAlertActive(false);
        setIsHovered(false);
        setErrors({});
      } else if (prevPendingCountRef.current === 0 && count > 0) {
        setRemainingMs(AUTO_DISMISS_MS);
        setAlertActive(true);
        setIsHovered(false);
      }
      prevPendingCountRef.current = count;
    });
    const unlistenTrigger = api.onLiveAlertTriggered((payload) => {
      if (!mounted) return;
      setRemainingMs(AUTO_DISMISS_MS);
      setAlertActive(true);
      setIsHovered(false);
      setErrors({});
      if (payload.playSound) {
        playAlertChime();
      }
    });

    const resetHover = () => setIsHovered(false);
    const onVisibility = () => {
      if (document.hidden) setIsHovered(false);
    };
    window.addEventListener("blur", resetHover);
    document.addEventListener("visibilitychange", onVisibility);

    return () => {
      mounted = false;
      window.removeEventListener("blur", resetHover);
      document.removeEventListener("visibilitychange", onVisibility);
      unlistenState.then((u) => u()).catch(() => {});
      unlistenTrigger.then((u) => u()).catch(() => {});
    };
  }, []);

  const pendingChannels =
    state?.channels.filter((c) => c.status === "pendingApproval") ?? [];
  const maskDetails = state?.settings.alertMaskDetails ?? false;
  const hasBusyAction =
    batchBusy || Object.values(busyIds).some(Boolean) || Object.keys(errors).length > 0;

  useEffect(() => {
    if (!alertActive || pendingChannels.length === 0 || isHovered || hasBusyAction) {
      return;
    }

    const timer = window.setInterval(() => {
      setRemainingMs((prev) => Math.max(0, prev - 100));
    }, 100);

    return () => window.clearInterval(timer);
  }, [alertActive, pendingChannels.length, isHovered, hasBusyAction]);

  useEffect(() => {
    if (alertActive && remainingMs <= 0 && !isHovered && !hasBusyAction) {
      setAlertActive(false);
      api.dismissAlertPopup().catch(() => {});
    }
  }, [alertActive, remainingMs, isHovered, hasBusyAction]);

  const handleApprove = async (id: string) => {
    setBusyIds((prev) => ({ ...prev, [id]: true }));
    setErrors((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    try {
      await api.approveChannelRecording(id);
    } catch (err) {
      setErrors((prev) => ({
        ...prev,
        [id]: typeof err === "string" ? err : String(err),
      }));
    } finally {
      setBusyIds((prev) => ({ ...prev, [id]: false }));
    }
  };

  const handleDecline = async (id: string) => {
    setBusyIds((prev) => ({ ...prev, [id]: true }));
    setErrors((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    try {
      await api.declineChannelRecording(id);
    } catch (err) {
      setErrors((prev) => ({
        ...prev,
        [id]: formatError(err),
      }));
    } finally {
      setBusyIds((prev) => ({ ...prev, [id]: false }));
    }
  };

  const handleApproveAll = async () => {
    setBatchBusy(true);
    for (const ch of pendingChannels) {
      await handleApprove(ch.id);
    }
    setBatchBusy(false);
  };

  const handleDeclineAll = async () => {
    setBatchBusy(true);
    for (const ch of pendingChannels) {
      await handleDecline(ch.id);
    }
    setBatchBusy(false);
  };

  const countdownSecs = Math.max(1, Math.ceil(remainingMs / 1000));
  const countdownPct = Math.max(
    0,
    Math.min(100, (remainingMs / AUTO_DISMISS_MS) * 100)
  );

  return (
    <div
      onMouseEnter={() => setIsHovered(true)}
      onMouseLeave={() => setIsHovered(false)}
      className="h-full w-full flex flex-col bg-[var(--sv-bg)] text-[var(--sv-ink)] border border-[var(--sv-border-strong)] border-l-[3px] border-l-[var(--sv-pend)] rounded-[14px] overflow-hidden shadow-2xl select-none sv-modal-in"
    >
      {/* Compact Header synced with active DesignStyle & Light/Dark mode */}
      <div className="relative flex items-center justify-between px-3 py-2 sv-glass-float border-b border-[var(--sv-border)] shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <span className="w-2 h-2 rounded-full bg-[var(--sv-pend)] animate-pulse shrink-0" />
          <span className="text-[12px] font-semibold text-[var(--sv-ink)] truncate font-num tabular-nums">
            Live chờ duyệt ({pendingChannels.length})
          </span>
        </div>

        <div className="flex items-center gap-1 shrink-0">
          {alertActive && pendingChannels.length > 0 && (
            <span
              title={
                isHovered || hasBusyAction
                  ? "Đang tạm giữ khi bạn rê chuột vào"
                  : `Tự ẩn sau ${countdownSecs} giây`
              }
              className="px-1.5 py-[1px] rounded-[5px] bg-[var(--sv-bg-well)] border border-[var(--sv-border)] text-[10px] font-num tabular-nums text-[var(--sv-ink-3)]"
            >
              {isHovered || hasBusyAction ? "Giữ" : `${countdownSecs}s`}
            </span>
          )}
          <button
            type="button"
            onClick={() => {
              setAlertActive(false);
              setIsHovered(false);
              api.dismissAlertPopup().catch(() => {});
              api.showMainWindow().catch(() => {});
            }}
            title="Mở cửa sổ chính StreamVault"
            aria-label="Mở app"
            className="sv-btn h-[24px] px-2 text-[10.5px]"
          >
            <SvExportIcon className="w-3 h-3" />
            <span>Mở app</span>
          </button>
          <button
            type="button"
            onClick={() => {
              setAlertActive(false);
              setIsHovered(false);
              api.dismissAlertPopup().catch(() => {});
            }}
            title="Thu gọn thông báo (vẫn giữ chờ duyệt trong app)"
            aria-label="Thu gọn thông báo"
            className="sv-btn w-[24px] h-[24px] p-0"
          >
            <SvCloseIcon className="w-3 h-3" />
          </button>
        </div>

        {alertActive && pendingChannels.length > 0 && (
          <div className="absolute left-0 right-0 bottom-0 h-[2px] bg-[var(--sv-bg-well)]">
            <div
              style={{
                width: `${countdownPct}%`,
                background:
                  isHovered || hasBusyAction
                    ? "var(--sv-pend)"
                    : "var(--sv-accent)",
              }}
              className="h-full transition-[width] duration-100 linear"
            />
          </div>
        )}
      </div>

      {/* Compact scannable pending list */}
      <div className="flex-1 overflow-y-auto p-2 space-y-1.5">
        {pendingChannels.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center text-center text-xs text-[var(--sv-ink-3)] py-5">
            <SvRadarIcon className="w-5 h-5 opacity-50 mb-1.5" />
            <span>Không còn kênh chờ duyệt.</span>
          </div>
        ) : (
          pendingChannels.map((ch, idx) => {
            const pMeta = platformMeta(ch.platform);
            const busy = batchBusy || Boolean(busyIds[ch.id]);
            const errMsg = errors[ch.id];

            return (
              <div
                key={ch.id}
                className="rounded-[10px] sv-card px-2.5 py-2 space-y-1.5"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    {maskDetails ? (
                      <>
                        <div className="text-[12px] font-semibold text-[var(--sv-ink)] truncate">
                          Kênh đang hoạt động #{idx + 1}
                        </div>
                        <div className="text-[10.5px] text-[var(--sv-ink-3)]">
                          Mở app để xem chi tiết
                        </div>
                      </>
                    ) : (
                      <>
                        <div className="flex items-center gap-1.5 min-w-0">
                          <span
                            className={`text-[10px] font-medium px-1.5 py-[1px] rounded-[5px] whitespace-nowrap shrink-0 ${pMeta.badgeClass}`}
                          >
                            {pMeta.label}
                          </span>
                          <span className="text-[12px] font-semibold text-[var(--sv-ink)] truncate">
                            {ch.displayName}
                          </span>
                        </div>
                        <div className="text-[10px] text-[var(--sv-ink-3)] mt-0.5 flex items-center gap-1.5 font-num tabular-nums truncate">
                          {ch.resolvedResolution && (
                            <span>{ch.resolvedResolution}</span>
                          )}
                          {typeof ch.liveViewerCount === "number" &&
                            ch.liveViewerCount > 0 && (
                              <span>· {formatCompactCount(ch.liveViewerCount)} xem</span>
                            )}
                          {ch.liveDetectedAt && (
                            <span>· {formatDateTime(ch.liveDetectedAt)}</span>
                          )}
                        </div>
                        {ch.liveTitle && (
                          <div
                            title={ch.liveTitle}
                            className="text-[10.5px] text-[var(--sv-ink-2)] truncate mt-0.5"
                          >
                            {ch.liveTitle}
                          </div>
                        )}
                      </>
                    )}
                  </div>

                  <div className="flex items-center gap-1 shrink-0">
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => handleApprove(ch.id)}
                      className="sv-btn sv-btn-pend h-[25px] px-2.5 text-[11px]"
                    >
                      <SvCheckIcon className="w-3 h-3" />
                      <span>{busy ? "..." : "Ghi"}</span>
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => handleDecline(ch.id)}
                      className="sv-btn h-[25px] px-2 text-[11px]"
                    >
                      Bỏ
                    </button>
                  </div>
                </div>

                {errMsg && (
                  <div
                    className="text-[10.5px] rounded-[7px] px-2 py-1 border truncate"
                    style={{
                      background: "var(--sv-rec-soft)",
                      borderColor: "var(--sv-rec-line)",
                      color: "var(--sv-rec)",
                    }}
                  >
                    {errMsg}
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>

      {/* Slim batch footer when multiple pending */}
      {pendingChannels.length > 1 && (
        <div className="px-2.5 py-2 sv-glass-float border-t border-[var(--sv-border)] flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            disabled={batchBusy}
            onClick={handleApproveAll}
            className="sv-btn sv-btn-pend flex-1 h-[28px] text-[11.5px]"
          >
            <SvCheckIcon className="w-3 h-3" />
            <span>Ghi tất cả ({pendingChannels.length})</span>
          </button>
          <button
            type="button"
            disabled={batchBusy}
            onClick={handleDeclineAll}
            className="sv-btn h-[28px] px-3 text-[11.5px]"
          >
            Bỏ qua hết
          </button>
        </div>
      )}
    </div>
  );
}
