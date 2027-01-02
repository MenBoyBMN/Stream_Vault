import { useEffect, useRef, useState } from "react";
import { motion } from "motion/react";
import { api } from "../lib/api";
import {
  formatBytes,
  formatCompactCount,
  formatDateTime,
  formatDuration,
  formatError,
  platformMeta,
  statusMeta,
} from "../lib/format";
import { useEscapeKey } from "../hooks/useEscapeKey";
import type {
  Channel,
  EnginePreference,
  Platform,
  PlatformAuthSession,
  RecordMode,
  ResolutionCap,
} from "../types";
import { ToggleSwitch } from "./ui/ToggleSwitch";
import {
  SvCameraOffIcon,
  SvCheckIcon,
  SvCloseIcon,
  SvImagePlusIcon,
  SvLeaveGroupIcon,
  SvLogsIcon,
  SvPlayIcon,
  SvRefreshIcon,
  SvShutterIcon,
  SvStopIcon,
  SvTrashIcon,
} from "./icons/StreamVaultIcons";

const SCREENSHOT_INTERVAL_PRESETS = [5, 10, 15, 30, 60, 120] as const;

interface ChannelDetailInspectorProps {
  channel: Channel;
  previewPort: number;
  defaultResolution: ResolutionCap;
  defaultRecordMode: RecordMode;
  defaultScreenshotEnabled: boolean;
  defaultScreenshotIntervalSecs: number;
  approvalBusy?: boolean;
  inGroup?: boolean;
  escapeDisabled?: boolean;
  onClose: () => void;
  onWatch: (channel: Channel) => void;
  onStop: (id: string) => void;
  onResume: (id: string) => void;
  onApprove: (id: string) => void;
  onDecline: (id: string) => void;
  onCheckNow: (id: string) => void;
  onToggleEnabled: (channel: Channel) => void;
  onToggleStar: (channel: Channel) => void;
  onChangeResolution: (channel: Channel, res: ResolutionCap | null) => void;
  onChangeEngine: (channel: Channel, engine: EnginePreference | null) => void;
  onChangeRecordMode: (channel: Channel, mode: RecordMode | null) => void;
  onChangeScreenshotConfig: (
    channel: Channel,
    enabledOverride: boolean | null,
    intervalOverride: number | null
  ) => void;
  onCaptureScreenshotNow: (id: string) => Promise<void> | void;
  onPreviewScreenshot: (channel: Channel) => void;
  onRename: (channel: Channel, newName: string) => Promise<void>;
  onDelete: (channel: Channel) => void;
  onAddImages: (channel: Channel) => void;
  onRemoveImage: (channelId: string, imageName: string) => void;
  onPreviewImage: (channel: Channel, index: number) => void;
  onViewLogs: (channel: Channel) => void;
  onLoginPlatform?: (platform: Platform, channelId: string, isRelogin: boolean) => void;
  platformAuthSessions?: Partial<Record<Platform, PlatformAuthSession>>;
  onRemoveFromGroup?: (channelId: string) => void;
}

export function ChannelDetailInspector({
  channel,
  previewPort,
  defaultResolution,
  defaultRecordMode,
  defaultScreenshotEnabled,
  defaultScreenshotIntervalSecs,
  approvalBusy = false,
  inGroup = false,
  escapeDisabled = false,
  onClose,
  onWatch,
  onStop,
  onResume,
  onApprove,
  onDecline,
  onCheckNow,
  onToggleEnabled,
  onToggleStar,
  onChangeResolution,
  onChangeEngine,
  onChangeRecordMode,
  onChangeScreenshotConfig,
  onCaptureScreenshotNow,
  onPreviewScreenshot,
  onRename,
  onDelete,
  onAddImages,
  onRemoveImage,
  onPreviewImage,
  onViewLogs,
  onLoginPlatform,
  platformAuthSessions,
  onRemoveFromGroup,
}: ChannelDetailInspectorProps) {
  const [draftName, setDraftName] = useState(channel.displayName);
  const [savingName, setSavingName] = useState(false);
  const [capturingNow, setCapturingNow] = useState(false);
  const [flash, setFlash] = useState(false);
  const [customIntervalMode, setCustomIntervalMode] = useState(false);
  const [customIntervalDraft, setCustomIntervalDraft] = useState(
    String(channel.screenshotIntervalOverride ?? defaultScreenshotIntervalSecs)
  );
  const [incKeywordsDraft, setIncKeywordsDraft] = useState(
    (channel.titleIncludeKeywords ?? []).join(", ")
  );
  const [excKeywordsDraft, setExcKeywordsDraft] = useState(
    (channel.titleExcludeKeywords ?? []).join(", ")
  );
  const [splitMinsDraft, setSplitMinsDraft] = useState(
    channel.autoSplitMaxMinutesOverride ? String(channel.autoSplitMaxMinutesOverride) : ""
  );
  const [splitMbDraft, setSplitMbDraft] = useState(
    channel.autoSplitMaxMbOverride ? String(channel.autoSplitMaxMbOverride) : ""
  );
  const [savingAutomation, setSavingAutomation] = useState(false);
  const [automationNotice, setAutomationNotice] = useState<{
    type: "ok" | "err";
    text: string;
  } | null>(null);

  const activeChannelIdRef = useRef(channel.id);
  useEffect(() => {
    activeChannelIdRef.current = channel.id;
  }, [channel.id]);
  const flashTimerRef = useRef<number | null>(null);
  useEffect(() => {
    return () => {
      if (flashTimerRef.current !== null) {
        window.clearTimeout(flashTimerRef.current);
      }
    };
  }, []);

  useEscapeKey(!escapeDisabled && !customIntervalMode, onClose);
  useEscapeKey(customIntervalMode, () => setCustomIntervalMode(false));

  const incKey = (channel.titleIncludeKeywords ?? []).join("\0");
  const excKey = (channel.titleExcludeKeywords ?? []).join("\0");

  useEffect(() => {
    setDraftName(channel.displayName);
  }, [channel.id, channel.displayName]);

  useEffect(() => {
    setCustomIntervalMode(false);
    setAutomationNotice(null);
    setSavingName(false);
    setSavingAutomation(false);
    setCapturingNow(false);
    setFlash(false);
  }, [channel.id]);

  useEffect(() => {
    setIncKeywordsDraft((channel.titleIncludeKeywords ?? []).join(", "));
    setExcKeywordsDraft((channel.titleExcludeKeywords ?? []).join(", "));
    setSplitMinsDraft(
      channel.autoSplitMaxMinutesOverride ? String(channel.autoSplitMaxMinutesOverride) : ""
    );
    setSplitMbDraft(
      channel.autoSplitMaxMbOverride ? String(channel.autoSplitMaxMbOverride) : ""
    );
    // Use stable primitive keys so ~180ms state-updated broadcasts with fresh array refs do not wipe drafts.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    channel.id,
    incKey,
    excKey,
    channel.autoSplitMaxMinutesOverride,
    channel.autoSplitMaxMbOverride,
  ]);

  const handleSaveAutomation = async () => {
    const reqChannelId = channel.id;
    setSavingAutomation(true);
    setAutomationNotice(null);
    const parseKw = (raw: string) =>
      raw
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
    const parseClampedInt = (raw: string, max: number) => {
      const t = raw.trim();
      if (!t) return null;
      const n = Number(t);
      if (!Number.isFinite(n) || n <= 0) return null;
      return Math.max(1, Math.min(max, Math.floor(n)));
    };
    const nextMins = parseClampedInt(splitMinsDraft, 1440);
    const nextMb = parseClampedInt(splitMbDraft, 102400);
    try {
      await api.updateChannelAutomation(
        reqChannelId,
        parseKw(incKeywordsDraft),
        parseKw(excKeywordsDraft),
        nextMins,
        nextMb
      );
      if (activeChannelIdRef.current !== reqChannelId) return;
      setSplitMinsDraft(nextMins !== null ? String(nextMins) : "");
      setSplitMbDraft(nextMb !== null ? String(nextMb) : "");
      setAutomationNotice({ type: "ok", text: "Đã lưu tự động hóa kênh." });
    } catch (err) {
      if (activeChannelIdRef.current !== reqChannelId) return;
      setAutomationNotice({ type: "err", text: formatError(err) });
    } finally {
      if (activeChannelIdRef.current === reqChannelId) {
        setSavingAutomation(false);
      }
    }
  };

  useEffect(() => {
    setCustomIntervalDraft(
      String(channel.screenshotIntervalOverride ?? defaultScreenshotIntervalSecs)
    );
  }, [channel.screenshotIntervalOverride, defaultScreenshotIntervalSecs]);

  const pMeta = platformMeta(channel.platform);
  const sMeta = statusMeta(channel.status);
  const isRecordingOrGrace =
    channel.status === "recording" || channel.status === "graceWait";
  const isFinalizing = channel.status === "finalizing";
  const finalizePct =
    typeof channel.finalizeProgress === "number" &&
    Number.isFinite(channel.finalizeProgress)
      ? Math.max(0, Math.min(100, Math.round(channel.finalizeProgress)))
      : null;
  const isPendingApproval = channel.status === "pendingApproval";
  const defaultModeText =
    defaultRecordMode === "askApproval" ? "Hỏi duyệt" : "Tự quay";
  const effectiveScreenshotEnabled =
    channel.screenshotEnabledOverride ?? defaultScreenshotEnabled;
  const effectiveScreenshotInterval =
    channel.screenshotIntervalOverride ?? defaultScreenshotIntervalSecs;
  const isCustomPreset =
    channel.screenshotIntervalOverride !== null &&
    !SCREENSHOT_INTERVAL_PRESETS.includes(
      channel.screenshotIntervalOverride as (typeof SCREENSHOT_INTERVAL_PRESETS)[number]
    );
  const snapshotUrl =
    isRecordingOrGrace && channel.activeSessionId && channel.lastScreenshotAt
      ? api.liveScreenshotUrl(
          previewPort,
          channel.activeSessionId,
          channel.lastScreenshotAt
        )
      : null;
  const images = (channel.avatarImages ?? []).slice(0, 3);

  const commitName = async () => {
    if (savingName) return;
    const reqChannelId = channel.id;
    const trimmed = draftName.trim();
    if (!trimmed || trimmed === channel.displayName) {
      setDraftName(channel.displayName);
      return;
    }
    setSavingName(true);
    try {
      await onRename(channel, trimmed);
    } catch {
      if (activeChannelIdRef.current === reqChannelId) {
        setDraftName(channel.displayName);
      }
    } finally {
      if (activeChannelIdRef.current === reqChannelId) {
        setSavingName(false);
      }
    }
  };

  const handleManualSnap = async () => {
    if (capturingNow) return;
    const reqChannelId = channel.id;
    setCapturingNow(true);
    setFlash(true);
    try {
      await onCaptureScreenshotNow(reqChannelId);
    } finally {
      if (activeChannelIdRef.current === reqChannelId) {
        setCapturingNow(false);
        if (flashTimerRef.current !== null) {
          window.clearTimeout(flashTimerRef.current);
        }
        flashTimerRef.current = window.setTimeout(() => {
          setFlash(false);
          flashTimerRef.current = null;
        }, 380);
      }
    }
  };

  const commitCustomInterval = () => {
    const parsed = Number(customIntervalDraft);
    const clamped = Number.isFinite(parsed)
      ? Math.max(4, Math.min(3600, Math.round(parsed)))
      : effectiveScreenshotInterval;
    setCustomIntervalDraft(String(clamped));
    setCustomIntervalMode(false);
    onChangeScreenshotConfig(channel, channel.screenshotEnabledOverride, clamped);
  };

  return (
    <motion.aside
      key="channel-inspector"
      aria-label={`Chi tiết kênh ${channel.displayName}`}
      initial={{ opacity: 0, transform: "translate3d(20px, 0, 0) scale(0.985)" }}
      animate={{ opacity: 1, transform: "translate3d(0px, 0, 0) scale(1)" }}
      exit={{ opacity: 0, transform: "translate3d(20px, 0, 0) scale(0.985)" }}
      transition={{ duration: 0.21, ease: [0.23, 1, 0.32, 1] }}
      className="w-[348px] max-w-full shrink-0 m-2.5 ml-0 rounded-[15px] sv-glass-float flex flex-col overflow-hidden"
    >
      {/* Header */}
      <div className="px-4 py-3.5 border-b border-[var(--sv-border)] flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <span className={`w-[7px] h-[7px] rounded-full shrink-0 ${sMeta.dotClass}`} />
          <h2 className="text-[14px] font-semibold text-[var(--sv-ink)] truncate">
            {channel.displayName}
          </h2>
          {channel.status === "recording" && (
            <span className="sv-live-eq" aria-hidden="true">
              <span />
              <span />
              <span />
            </span>
          )}
          <span className={`text-[10px] font-medium px-1.5 py-[1px] rounded-[6px] whitespace-nowrap shrink-0 ${pMeta.badgeClass}`}>
            {pMeta.label}
          </span>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Đóng khung chi tiết"
          className="sv-btn w-7 h-7 p-0 rounded-[9px]"
        >
          <SvCloseIcon className="w-3.5 h-3.5" />
        </button>
      </div>

      {/* Body */}
      <div
        key={channel.id}
        className="flex-1 min-h-0 overflow-y-auto p-4 space-y-4 sv-view-enter"
      >
        {/* Live Snapshot Section */}
        <div className="space-y-2.5">
          <div
            className={`relative w-full aspect-video rounded-[12px] overflow-hidden border border-[var(--sv-border-strong)] bg-[var(--sv-bg-well)] ${
              flash ? "sv-flash" : ""
            }`}
          >
            {snapshotUrl ? (
              <button
                type="button"
                onClick={() => onPreviewScreenshot(channel)}
                title="Bấm để phóng to shot trực tiếp"
                className="w-full h-full block cursor-pointer"
              >
                <img
                  src={snapshotUrl}
                  alt={`Screenshot ${channel.displayName}`}
                  draggable={false}
                  className="w-full h-full object-cover"
                />
              </button>
            ) : (
              <div className="w-full h-full flex flex-col items-center justify-center gap-1.5 text-zinc-400 px-3 text-center">
                <SvCameraOffIcon className="w-5 h-5 opacity-70" />
                <span className="text-[11px]">
                  {isRecordingOrGrace
                    ? effectiveScreenshotEnabled
                      ? "Đang chờ ảnh chụp đầu..."
                      : "Đã tắt tự động chụp shot"
                    : "Chưa phát trực tiếp"}
                </span>
              </div>
            )}

            <div className="pointer-events-none absolute top-2 left-2 right-2 flex items-center justify-between gap-2">
              <span className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full bg-black/75 border border-white/12 text-[10px] font-mono text-white">
                <span
                  className="w-1.5 h-1.5 rounded-full"
                  style={{
                    background:
                      channel.status === "recording" ||
                      channel.status === "error" ||
                      channel.status === "diskFull" ||
                      channel.status === "storageFull"
                        ? "var(--sv-rec)"
                        : channel.status === "graceWait" ||
                          channel.status === "pendingApproval" ||
                          channel.status === "private" ||
                          channel.status === "rateLimited" ||
                          channel.status === "loginRequired" ||
                          channel.status === "geoBlocked"
                        ? "var(--sv-pend)"
                        : channel.status === "pausedByUser" ||
                          channel.status === "idle" ||
                          channel.status === "declinedLive" ||
                          channel.status === "finalizing"
                        ? "var(--sv-ink-3)"
                        : "var(--sv-ok)",
                  }}
                />
                {sMeta.label}
              </span>
              {channel.resolvedResolution && (
                <span className="px-2 py-0.5 rounded-full bg-black/75 border border-white/12 text-[10px] font-num text-white">
                  {channel.resolvedResolution}
                </span>
              )}
            </div>
          </div>

          {isRecordingOrGrace && (
            <div className="grid grid-cols-3 gap-1.5 text-center font-num tabular-nums">
              <div className="rounded-[9px] sv-well py-1.5 px-2">
                <div className="text-[9.5px] text-[var(--sv-ink-3)] uppercase">Thời lượng</div>
                <div className="text-xs font-semibold text-[var(--sv-rec)]">
                  {formatDuration(channel.recordedDurationSecs)}
                </div>
              </div>
              <div className="rounded-[9px] sv-well py-1.5 px-2">
                <div className="text-[9.5px] text-[var(--sv-ink-3)] uppercase">Dung lượng</div>
                <div className="text-xs font-semibold text-[var(--sv-ink)]">
                  {formatBytes(channel.recordedBytes)}
                </div>
              </div>
              <div className="rounded-[9px] sv-well py-1.5 px-2">
                <div className="text-[9.5px] text-[var(--sv-ink-3)] uppercase">Phần</div>
                <div className="text-xs font-semibold text-[var(--sv-ink)]">
                  #{channel.currentPart}
                </div>
              </div>
            </div>
          )}

          <div className="flex items-center gap-2">
            {isPendingApproval ? (
              <>
                <button
                  type="button"
                  disabled={approvalBusy}
                  onClick={() => onApprove(channel.id)}
                  className="sv-btn sv-btn-pend flex-1 h-[32px] text-xs"
                >
                  <SvCheckIcon className="w-3.5 h-3.5" />
                  <span>{approvalBusy ? "Đang bắt..." : "Ghi hình"}</span>
                </button>
                <button
                  type="button"
                  disabled={approvalBusy}
                  onClick={() => onDecline(channel.id)}
                  className="sv-btn h-[32px] px-3 text-xs"
                >
                  Bỏ qua
                </button>
              </>
            ) : channel.status === "declinedLive" ? (
              <button
                type="button"
                disabled={approvalBusy}
                onClick={() => onApprove(channel.id)}
                className="sv-btn sv-btn-primary flex-1 h-[32px] text-xs"
              >
                <SvCheckIcon className="w-3.5 h-3.5" />
                <span>{approvalBusy ? "Đang bắt..." : "Ghi hình"}</span>
              </button>
            ) : isRecordingOrGrace || Boolean(channel.activeSessionId) ? (
              <>
                {Boolean(channel.activeSessionId) && (
                  <button
                    type="button"
                    onClick={() => onWatch(channel)}
                    className="sv-btn sv-btn-primary flex-1 h-[32px] text-xs"
                  >
                    <SvPlayIcon className="w-3.5 h-3.5" />
                    <span>Xem live</span>
                  </button>
                )}
                {channel.status === "recording" && (
                  <button
                    type="button"
                    disabled={capturingNow}
                    onClick={() => void handleManualSnap()}
                    title="Chụp shot ngay"
                    className="sv-btn h-[32px] px-2.5 text-xs"
                  >
                    <SvShutterIcon className="w-3.5 h-3.5" />
                    <span>Chụp</span>
                  </button>
                )}
                {isRecordingOrGrace && (
                  <button
                    type="button"
                    onClick={() => onStop(channel.id)}
                    className="sv-btn sv-btn-danger h-[32px] px-2.5 text-xs"
                  >
                    <SvStopIcon className="w-3.5 h-3.5" />
                  </button>
                )}
              </>
            ) : channel.status === "pausedByUser" ? (
              <button
                type="button"
                onClick={() => onResume(channel.id)}
                className="sv-btn sv-btn-primary flex-1 h-[32px] text-xs"
              >
                <SvPlayIcon className="w-3.5 h-3.5" />
                <span>Quay tiếp</span>
              </button>
            ) : isFinalizing ? (
              <div className="flex-1 space-y-1.5">
                <button
                  type="button"
                  disabled
                  className="sv-btn w-full h-[32px] text-xs"
                >
                  <SvRefreshIcon className="w-3.5 h-3.5 animate-spin" />
                  <span className="font-num tabular-nums">
                    {finalizePct !== null
                      ? `Đang đóng gói MP4... ${finalizePct}%`
                      : "Đang đóng gói MP4..."}
                  </span>
                </button>
                <div
                  role="progressbar"
                  aria-label={`Tiến độ xuất MP4 của ${channel.displayName}`}
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={finalizePct ?? undefined}
                  className="h-[4px] w-full rounded-full overflow-hidden bg-[var(--sv-bg-well)] border border-[var(--sv-border)]"
                >
                  <div
                    className="h-full rounded-full bg-[var(--sv-accent)] transition-[width] duration-300 ease-out"
                    style={{
                      width: `${finalizePct !== null ? Math.max(finalizePct, 2) : 18}%`,
                    }}
                  />
                </div>
              </div>
            ) : (
              <button
                type="button"
                disabled={channel.status === "checking"}
                onClick={() => onCheckNow(channel.id)}
                className="sv-btn sv-btn-primary flex-1 h-[32px] text-xs"
              >
                <SvRefreshIcon
                  className={`w-3.5 h-3.5 ${
                    channel.status === "checking" ? "animate-spin" : ""
                  }`}
                />
                <span>Kiểm tra ngay</span>
              </button>
            )}
          </div>
        </div>

        {/* Basic Info */}
        <section className="pt-3.5 border-t border-[var(--sv-border)] space-y-2.5">
          <h3 className="text-[11px] font-semibold uppercase tracking-wider text-[var(--sv-ink-3)]">
            Thông tin cơ bản
          </h3>
          <div className="space-y-1.5">
            <label className="text-xs text-[var(--sv-ink-2)] font-medium block">
              Tên hiển thị (cũng là tên thư mục)
            </label>
            <div className="flex items-center gap-1.5">
              <input
                type="text"
                value={draftName}
                onChange={(e) => setDraftName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void commitName();
                }}
                className="sv-input flex-1 min-w-0 h-[32px] px-2.5 rounded-[10px] text-xs"
              />
              {draftName.trim() && draftName.trim() !== channel.displayName && (
                <button
                  type="button"
                  disabled={savingName}
                  onClick={() => void commitName()}
                  className="sv-btn sv-btn-primary h-[32px] px-2.5 text-xs"
                >
                  Lưu
                </button>
              )}
            </div>
            <div className="font-mono text-[10.5px] text-[var(--sv-ink-3)] truncate">
              {channel.url}
            </div>
            {channel.statusDetail && (() => {
              const isErrorBanner =
                channel.status === "error" ||
                channel.status === "rateLimited" ||
                channel.status === "loginRequired" ||
                channel.status === "geoBlocked" ||
                channel.status === "diskFull" ||
                channel.status === "storageFull";
              const isWarnBanner =
                channel.status === "graceWait" ||
                channel.status === "pendingApproval" ||
                channel.status === "private";
              return (
                <div
                  className={`text-[11px] rounded-[8px] px-2.5 py-1.5 border break-words space-y-2 ${
                    isErrorBanner
                      ? "text-[var(--sv-rec)] bg-[var(--sv-tag-bg)] border-[var(--sv-border-strong)]"
                      : isWarnBanner
                      ? "text-[var(--sv-pend)] bg-[var(--sv-tag-bg)] border-[var(--sv-border-strong)]"
                      : "text-[var(--sv-ink-2)] bg-[var(--sv-bg-well)] border-[var(--sv-border)]"
                  }`}
                >
                  <div>{channel.statusDetail}</div>
                  {channel.status === "loginRequired" &&
                    channel.platform !== "directStream" &&
                    channel.platform !== "generic" &&
                    onLoginPlatform && (
                      <button
                        type="button"
                        onClick={() => {
                          const isExpired =
                            platformAuthSessions?.[channel.platform]?.status ===
                            "expired";
                          onLoginPlatform(
                            channel.platform,
                            channel.id,
                            isExpired
                          );
                        }}
                        className="sv-btn sv-btn-primary h-[28px] px-2.5 text-[11px]"
                      >
                        {platformAuthSessions?.[channel.platform]?.status ===
                        "expired"
                          ? `Đăng nhập lại ${pMeta.label}`
                          : `Đăng nhập ${pMeta.label}`}
                      </button>
                    )}
                </div>
              );
            })()}
            <div className="text-[11px] font-num tabular-nums text-[var(--sv-ink-3)]">
              Kiểm tra gần nhất: {formatDateTime(channel.lastCheckedAt)}
            </div>
          </div>

          <div className="flex items-center justify-between gap-2 text-xs text-[var(--sv-ink-2)] pt-1">
            <span>Ghim ưu tiên lên đầu</span>
            <ToggleSwitch
              checked={channel.isStarred}
              onChange={() => onToggleStar(channel)}
              ariaLabel={`Ghim ưu tiên cho ${channel.displayName}`}
            />
          </div>

          <div className="flex items-center justify-between gap-2 text-xs text-[var(--sv-ink-2)]">
            <span>Bật theo dõi kênh</span>
            <ToggleSwitch
              checked={channel.enabled}
              onChange={() => onToggleEnabled(channel)}
              ariaLabel={`Bật theo dõi kênh ${channel.displayName}`}
            />
          </div>
        </section>

        {/* Deep Recording Config */}
        <section className="pt-3.5 border-t border-[var(--sv-border)] space-y-3">
          <h3 className="text-[11px] font-semibold uppercase tracking-wider text-[var(--sv-ink-3)]">
            Cấu hình ghi hình
          </h3>

          <div className="grid grid-cols-2 gap-2.5">
            <label className="space-y-1 block">
              <span className="text-[11.5px] text-[var(--sv-ink-2)] font-medium block">
                Chế độ ghi
              </span>
              <select
                value={channel.recordModeOverride ?? ""}
                onChange={(e) =>
                  onChangeRecordMode(
                    channel,
                    e.target.value ? (e.target.value as RecordMode) : null
                  )
                }
                className="sv-input w-full rounded-[10px] text-xs"
              >
                <option value="">Mặc định ({defaultModeText})</option>
                <option value="askApproval">Hỏi duyệt</option>
                <option value="auto">Tự quay</option>
              </select>
            </label>

            <label className="space-y-1 block">
              <span className="text-[11.5px] text-[var(--sv-ink-2)] font-medium block">
                Độ phân giải
              </span>
              <select
                value={channel.resolutionOverride ?? ""}
                onChange={(e) =>
                  onChangeResolution(
                    channel,
                    e.target.value ? (e.target.value as ResolutionCap) : null
                  )
                }
                className="sv-input w-full rounded-[10px] text-xs font-num"
              >
                <option value="">≤ {defaultResolution}</option>
                <option value="best">Cao nhất</option>
                <option value="1080p">≤ 1080p</option>
                <option value="720p">≤ 720p</option>
                <option value="480p">≤ 480p</option>
                <option value="360p">≤ 360p</option>
              </select>
            </label>
          </div>

          <label className="space-y-1 block">
            <span className="text-[11.5px] text-[var(--sv-ink-2)] font-medium block">
              Engine bắt luồng
            </span>
            <select
              value={channel.engineOverride ?? ""}
              onChange={(e) =>
                onChangeEngine(
                  channel,
                  e.target.value ? (e.target.value as EnginePreference) : null
                )
              }
              className="sv-input w-full rounded-[10px] text-xs"
            >
              <option value="">Tự động</option>
              <option value="ytDlp">yt-dlp</option>
              <option value="streamlink">Streamlink</option>
              <option value="directFfmpeg">Direct FFmpeg</option>
            </select>
          </label>

          <div className="space-y-2 pt-1">
            <div className="flex items-center justify-between gap-2 text-xs text-[var(--sv-ink-2)]">
              <span>Chụp shot xem nhanh</span>
              <select
                value={
                  channel.screenshotEnabledOverride === null
                    ? ""
                    : channel.screenshotEnabledOverride
                    ? "on"
                    : "off"
                }
                onChange={(e) => {
                  const v = e.target.value;
                  onChangeScreenshotConfig(
                    channel,
                    v === "" ? null : v === "on",
                    channel.screenshotIntervalOverride
                  );
                }}
                className="sv-input sv-select-sm rounded-[9px] text-xs"
              >
                <option value="">
                  Mặc định ({defaultScreenshotEnabled ? "Bật" : "Tắt"})
                </option>
                <option value="on">Bật</option>
                <option value="off">Tắt</option>
              </select>
            </div>

            {effectiveScreenshotEnabled && (
              <div className="flex items-center justify-between gap-2 text-xs text-[var(--sv-ink-2)]">
                <span>Chu kỳ chụp</span>
                {customIntervalMode ? (
                  <div className="flex items-center gap-1">
                    <input
                      type="number"
                      min={4}
                      max={3600}
                      autoFocus
                      value={customIntervalDraft}
                      onChange={(e) => setCustomIntervalDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") commitCustomInterval();
                        if (e.key === "Escape") setCustomIntervalMode(false);
                      }}
                      className="sv-input w-16 h-[30px] px-2 rounded-[9px] text-xs font-num"
                    />
                    <span className="font-num text-[11px] text-[var(--sv-ink-3)]">
                      s
                    </span>
                    <button
                      type="button"
                      onClick={commitCustomInterval}
                      className="sv-btn sv-btn-primary h-[30px] px-2 text-xs"
                    >
                      <SvCheckIcon className="w-3.5 h-3.5" />
                    </button>
                  </div>
                ) : (
                  <select
                    value={
                      channel.screenshotIntervalOverride === null
                        ? ""
                        : isCustomPreset
                        ? "custom_value"
                        : String(channel.screenshotIntervalOverride)
                    }
                    onChange={(e) => {
                      const v = e.target.value;
                      if (v === "") {
                        onChangeScreenshotConfig(
                          channel,
                          channel.screenshotEnabledOverride,
                          null
                        );
                      } else if (v === "custom" || v === "custom_value") {
                        setCustomIntervalDraft(String(effectiveScreenshotInterval));
                        setCustomIntervalMode(true);
                      } else {
                        const secs = Number(v);
                        if (Number.isFinite(secs)) {
                          onChangeScreenshotConfig(
                            channel,
                            channel.screenshotEnabledOverride,
                            secs
                          );
                        }
                      }
                    }}
                    className="sv-input sv-select-sm rounded-[9px] text-xs font-num"
                  >
                    <option value="">
                      Mỗi {defaultScreenshotIntervalSecs}s
                    </option>
                    {isCustomPreset && (
                      <option value="custom_value">
                        Mỗi {channel.screenshotIntervalOverride}s
                      </option>
                    )}
                    {SCREENSHOT_INTERVAL_PRESETS.map((s) => (
                      <option key={s} value={String(s)}>
                        Mỗi {s}s
                      </option>
                    ))}
                    <option value="custom">Tùy chỉnh...</option>
                  </select>
                )}
              </div>
            )}
          </div>
        </section>

        {/* Live Metadata Banner */}
        {(channel.liveTitle || typeof channel.liveViewerCount === "number") && (
          <div className="rounded-[10px] sv-well px-3 py-2 space-y-1 text-xs">
            <div className="flex items-center justify-between gap-2 text-[10.5px] text-[var(--sv-ink-3)]">
              <span>Thông tin phiên live</span>
              {typeof channel.liveViewerCount === "number" &&
                channel.liveViewerCount > 0 && (
                  <span className="font-num text-[var(--sv-ink-2)]">
                    {formatCompactCount(channel.liveViewerCount)} người xem
                  </span>
                )}
            </div>
            {channel.liveTitle && (
              <div className="text-[11.5px] text-[var(--sv-ink)] leading-snug break-words">
                {channel.liveTitle}
              </div>
            )}
          </div>
        )}

        {/* Per-channel Automation: Keyword Filters & Auto-Split Override */}
        <section className="pt-3.5 border-t border-[var(--sv-border)] space-y-2.5">
          <div className="flex items-center justify-between gap-2">
            <h3 className="text-[11px] font-semibold uppercase tracking-wider text-[var(--sv-ink-3)]">
              Lọc tiêu đề & Chia file riêng
            </h3>
            <button
              type="button"
              disabled={savingAutomation}
              onClick={() => void handleSaveAutomation()}
              className="sv-btn h-[24px] px-2 text-[10.5px]"
            >
              <SvCheckIcon className="w-3 h-3" />
              <span>{savingAutomation ? "Đang lưu..." : "Lưu"}</span>
            </button>
          </div>
          <div className="space-y-2 text-xs">
            <label className="block space-y-1">
              <span className="text-[10.5px] text-[var(--sv-ink-3)]">
                Chỉ quay khi tiêu đề chứa (phân cách bằng dấu phẩy)
              </span>
              <input
                type="text"
                aria-label="Từ khóa tiêu đề bắt buộc"
                value={incKeywordsDraft}
                onChange={(e) => setIncKeywordsDraft(e.target.value)}
                placeholder="VD: Valorant, Ranked"
                className="w-full px-2.5 py-1.5 rounded-lg sv-input text-[11px]"
              />
            </label>
            <label className="block space-y-1">
              <span className="text-[10.5px] text-[var(--sv-ink-3)]">
                Bỏ qua nếu tiêu đề chứa (phân cách bằng dấu phẩy)
              </span>
              <input
                type="text"
                aria-label="Từ khóa tiêu đề loại trừ"
                value={excKeywordsDraft}
                onChange={(e) => setExcKeywordsDraft(e.target.value)}
                placeholder="VD: Rerun, AFK, Rebroadcast"
                className="w-full px-2.5 py-1.5 rounded-lg sv-input text-[11px]"
              />
            </label>
            <div className="grid grid-cols-2 gap-2">
              <label className="block space-y-1">
                <span className="text-[10.5px] text-[var(--sv-ink-3)]">
                  Chia mỗi (phút)
                </span>
                <input
                  type="number"
                  min={1}
                  max={1440}
                  aria-label="Chia file riêng theo phút"
                  value={splitMinsDraft}
                  onChange={(e) => setSplitMinsDraft(e.target.value)}
                  placeholder="Theo chung"
                  className="w-full px-2 py-1 rounded-lg sv-input text-[11px] font-num"
                />
              </label>
              <label className="block space-y-1">
                <span className="text-[10.5px] text-[var(--sv-ink-3)]">
                  Chia mỗi (MB)
                </span>
                <input
                  type="number"
                  min={1}
                  max={102400}
                  aria-label="Chia file riêng theo MB"
                  value={splitMbDraft}
                  onChange={(e) => setSplitMbDraft(e.target.value)}
                  placeholder="Theo chung"
                  className="w-full px-2 py-1 rounded-lg sv-input text-[11px] font-num"
                />
              </label>
            </div>
            {automationNotice && (
              <div
                className={`text-[10.5px] ${
                  automationNotice.type === "ok"
                    ? "text-[var(--sv-ok)]"
                    : "text-[var(--sv-rec)]"
                }`}
              >
                {automationNotice.text}
              </div>
            )}
          </div>
        </section>

        {/* Reference Images */}
        <section className="pt-3.5 border-t border-[var(--sv-border)] space-y-2.5">
          <h3 className="text-[11px] font-semibold uppercase tracking-wider text-[var(--sv-ink-3)]">
            Ảnh nhận diện ({images.length}/3)
          </h3>
          <div className="flex items-center gap-2">
            {images.map((imgName, idx) => (
              <div
                key={imgName}
                className="group/ref relative w-[62px] h-[62px] rounded-[12px] overflow-hidden border border-[var(--sv-border-strong)] bg-[var(--sv-bg-well)] shrink-0"
              >
                <button
                  type="button"
                  onClick={() => onPreviewImage(channel, idx)}
                  className="w-full h-full block cursor-pointer"
                >
                  <img
                    src={api.channelImageUrl(previewPort, channel.id, imgName)}
                    alt={`${channel.displayName} #${idx + 1}`}
                    className="w-full h-full object-cover"
                  />
                </button>
                <button
                  type="button"
                  onClick={() => onRemoveImage(channel.id, imgName)}
                  aria-label="Xóa ảnh nhận diện"
                  className="absolute top-1 right-1 w-[18px] h-[18px] rounded-full bg-black/75 text-white flex items-center justify-center opacity-0 group-hover/ref:opacity-100 transition-opacity cursor-pointer"
                >
                  <SvCloseIcon className="w-2.5 h-2.5" />
                </button>
              </div>
            ))}
            {images.length < 3 && (
              <button
                type="button"
                onClick={() => onAddImages(channel)}
                title="Thêm ảnh nhận diện"
                className="w-[62px] h-[62px] rounded-[12px] border border-dashed border-[var(--sv-border-strong)] bg-[var(--sv-bg-well)] hover:border-[var(--sv-accent-line)] text-[var(--sv-ink-3)] hover:text-[var(--sv-accent)] flex flex-col items-center justify-center gap-1 transition-colors cursor-pointer shrink-0"
              >
                <SvImagePlusIcon className="w-4 h-4" />
                <span className="text-[9.5px] font-num">{images.length}/3</span>
              </button>
            )}
          </div>
        </section>

        {/* Footer Actions */}
        <section className="pt-3.5 border-t border-[var(--sv-border)] flex items-center justify-between gap-2 flex-wrap">
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => onViewLogs(channel)}
              className="sv-btn h-[30px] px-2.5 text-xs"
            >
              <SvLogsIcon className="w-3.5 h-3.5" />
              <span>Xem log</span>
            </button>
            {inGroup && onRemoveFromGroup && (
              <button
                type="button"
                onClick={() => onRemoveFromGroup(channel.id)}
                title="Rời nhóm"
                className="sv-btn h-[30px] px-2.5 text-xs"
              >
                <SvLeaveGroupIcon className="w-3.5 h-3.5" />
              </button>
            )}
          </div>
          <button
            type="button"
            onClick={() => onDelete(channel)}
            className="sv-btn sv-btn-danger h-[30px] px-2.5 text-xs"
          >
            <SvTrashIcon className="w-3.5 h-3.5" />
            <span>Xóa</span>
          </button>
        </section>
      </div>
    </motion.aside>
  );
}
