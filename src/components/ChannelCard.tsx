import { memo, useRef, type DragEvent } from "react";
import { motion } from "motion/react";
import { CHANNEL_DRAG_MIME } from "./ChannelGroupBar";
import { api } from "../lib/api";
import {
  formatBytes,
  formatCompactCount,
  formatDateTime,
  formatDuration,
  platformMeta,
  statusMeta,
} from "../lib/format";
import type {
  Channel,
  EnginePreference,
  Platform,
  PlatformAuthSession,
  RecordMode,
  ResolutionCap,
} from "../types";
import {
  SvCameraOffIcon,
  SvCheckIcon,
  SvGripIcon,
  SvPlayIcon,
  SvRefreshIcon,
  SvStarIcon,
  SvStopIcon,
} from "./icons/StreamVaultIcons";

export interface ChannelCardProps {
  channel: Channel;
  previewPort: number;
  defaultResolution: ResolutionCap;
  defaultRecordMode: RecordMode;
  defaultScreenshotEnabled: boolean;
  defaultScreenshotIntervalSecs: number;
  approvalBusy?: boolean;
  isSelected?: boolean;
  onSelectChannel?: (channel: Channel) => void;
  onWatch: (channel: Channel) => void;
  onStop: (id: string) => void;
  onResume: (id: string) => void;
  onApprove: (id: string) => void;
  onDecline: (id: string) => void;
  onCheckNow: (id: string) => void;
  onToggleEnabled: (channel: Channel) => void;
  onToggleStar?: (channel: Channel) => void;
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
  onViewLogs?: (channel: Channel) => void;
  onLoginPlatform?: (platform: Platform, channelId: string, isRelogin: boolean) => void;
  platformAuthSessions?: Partial<Record<Platform, PlatformAuthSession>>;
  inGroup?: boolean;
  onRemoveFromGroup?: (channelId: string) => void;
  onDragStartChannel?: (channelId: string) => void;
  onDragEndChannel?: () => void;
  selectionMode?: boolean;
  selected?: boolean;
  onToggleSelect?: (channelId: string) => void;
}

function formatSnapTime(iso: string | null): string {
  if (!iso) return "";
  if (iso.startsWith("data:")) return "LIVE";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleTimeString("vi-VN", {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

function getOfflineDurationBadge(
  lastLiveAt: string | null | undefined,
  nowMs: number = Date.now()
): { label: string; className: string; tooltip: string } {
  if (!lastLiveAt) {
    return {
      label: "Offline: Chưa ghi nhận",
      className: "text-[var(--sv-ink-3)]",
      tooltip: "Chưa có dữ liệu lần cuối kênh này phát trực tiếp.",
    };
  }
  const ts = new Date(lastLiveAt).getTime();
  if (Number.isNaN(ts)) {
    return {
      label: "Offline: Chưa ghi nhận",
      className: "text-[var(--sv-ink-3)]",
      tooltip: "Mốc thời gian lần cuối online không hợp lệ.",
    };
  }
  const diffMs = Math.max(0, nowMs - ts);
  const diffHours = Math.floor(diffMs / 3_600_000);
  const diffDays = Math.floor(diffMs / 86_400_000);
  const exactLabel = `Lần cuối online: ${formatDateTime(lastLiveAt)}`;

  if (diffHours < 1) {
    return {
      label: "Vừa offline",
      className: "text-[var(--sv-ink-3)]",
      tooltip: exactLabel,
    };
  }
  if (diffDays < 1) {
    return {
      label: `Offline ${diffHours} giờ`,
      className: "text-[var(--sv-ink-3)]",
      tooltip: exactLabel,
    };
  }
  if (diffDays >= 30) {
    return {
      label: `Offline ${diffDays} ngày`,
      className: "text-[var(--sv-rec)] font-medium",
      tooltip: exactLabel,
    };
  }
  if (diffDays >= 7) {
    return {
      label: `Offline ${diffDays} ngày`,
      className: "text-[var(--sv-pend)] font-medium",
      tooltip: exactLabel,
    };
  }
  return {
    label: `Offline ${diffDays} ngày`,
    className: "text-[var(--sv-ink-3)]",
    tooltip: exactLabel,
  };
}

export const ChannelCard = memo(function ChannelCard({
  channel,
  previewPort,
  defaultResolution,
  defaultScreenshotEnabled,
  defaultScreenshotIntervalSecs,
  approvalBusy = false,
  isSelected = false,
  onSelectChannel,
  onWatch,
  onStop,
  onResume,
  onApprove,
  onDecline,
  onCheckNow,
  onToggleStar,
  onPreviewScreenshot,
  onPreviewImage,
  onViewLogs,
  onLoginPlatform,
  platformAuthSessions,
  onDragStartChannel,
  onDragEndChannel,
  selectionMode = false,
  selected = false,
  onToggleSelect,
}: ChannelCardProps) {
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
  const isDeclinedLive = channel.status === "declinedLive";
  const canWatch = Boolean(channel.activeSessionId);
  const images = (channel.avatarImages ?? []).slice(0, 3);

  const effectiveScreenshotEnabled =
    channel.screenshotEnabledOverride ?? defaultScreenshotEnabled;
  const effectiveScreenshotInterval =
    channel.screenshotIntervalOverride ?? defaultScreenshotIntervalSecs;
  const snapshotUrl =
    isRecordingOrGrace && channel.activeSessionId && channel.lastScreenshotAt
      ? api.liveScreenshotUrl(
          previewPort,
          channel.activeSessionId,
          channel.lastScreenshotAt
        )
      : null;
  const snapTimeText = formatSnapTime(channel.lastScreenshotAt);
  const resolutionLabel =
    channel.resolvedResolution ??
    channel.resolutionOverride ??
    `≤${defaultResolution}`;

  const handleCardDragStart = (e: DragEvent<HTMLElement>) => {
    if (selectionMode) {
      e.preventDefault();
      return;
    }
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, select, textarea, button")) {
      e.preventDefault();
      return;
    }
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData(CHANNEL_DRAG_MIME, channel.id);
    e.dataTransfer.setData("text/plain", channel.id);
    onDragStartChannel?.(channel.id);
  };

  const handleCardClick = (e: React.MouseEvent<HTMLElement>) => {
    const target = e.target as HTMLElement | null;
    if (target?.closest("button, input, select, textarea, a")) return;
    if (selectionMode && onToggleSelect) {
      onToggleSelect(channel.id);
      return;
    }
    onSelectChannel?.(channel);
  };

  const cardRectRef = useRef<DOMRect | null>(null);
  const spotlightRef = useRef<HTMLSpanElement | null>(null);

  const handlePointerEnter = (e: React.PointerEvent<HTMLElement>) => {
    cardRectRef.current = e.currentTarget.getBoundingClientRect();
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLElement>) => {
    const orb = spotlightRef.current;
    if (!orb) return;
    const rect = cardRectRef.current ?? e.currentTarget.getBoundingClientRect();
    cardRectRef.current = rect;
    orb.style.transform = `translate3d(${e.clientX - rect.left}px, ${e.clientY - rect.top}px, 0)`;
  };

  const handlePointerLeave = () => {
    cardRectRef.current = null;
  };

  const isIssueStatus =
    channel.status === "error" ||
    channel.status === "rateLimited" ||
    channel.status === "loginRequired" ||
    channel.status === "geoBlocked" ||
    channel.status === "diskFull" ||
    channel.status === "storageFull";
  const offlineBadge =
    !isRecordingOrGrace &&
    channel.status !== "pendingApproval" &&
    channel.status !== "private" &&
    channel.status !== "declinedLive" &&
    channel.status !== "filteredOut" &&
    channel.status !== "checking" &&
    channel.status !== "finalizing"
      ? getOfflineDurationBadge(channel.lastLiveAt)
      : null;

  return (
    <article
      draggable={!selectionMode}
      onDragStart={handleCardDragStart}
      onDragEnd={() => onDragEndChannel?.()}
      onPointerEnter={handlePointerEnter}
      onPointerMove={handlePointerMove}
      onPointerLeave={handlePointerLeave}
      onClick={handleCardClick}
      aria-selected={isSelected || undefined}
      className={`group sv-spotlight sv-card sv-card-interactive relative rounded-[14px] px-3.5 py-3 flex items-center gap-3.5 cursor-pointer ${
        selectionMode && selected
          ? "border-[var(--sv-accent)] ring-2 ring-[var(--sv-accent-soft)]"
          : isSelected
          ? "border-[var(--sv-accent-line)] ring-[3px] ring-[var(--sv-accent-soft)]"
          : isPendingApproval
          ? "border-[var(--sv-pend-line)]"
          : !channel.enabled
          ? "opacity-70"
          : ""
      }`}
    >
      {/* Selection checkbox or subtle drag grip */}
      <span
        ref={spotlightRef}
        aria-hidden="true"
        className="sv-spotlight-orb"
      />
      {selectionMode ? (
        <button
          type="button"
          role="checkbox"
          aria-checked={selected}
          aria-label={`Chọn kênh ${channel.displayName}`}
          onClick={(e) => {
            e.stopPropagation();
            onToggleSelect?.(channel.id);
          }}
          className={`w-[18px] h-[18px] rounded-[6px] border flex items-center justify-center shrink-0 transition-colors cursor-pointer ${
            selected
              ? "bg-[var(--sv-accent)] border-[var(--sv-accent)] text-white"
              : "bg-[var(--sv-bg-well)] border-[var(--sv-border-strong)]"
          }`}
        >
          {selected && <SvCheckIcon className="w-3 h-3" />}
        </button>
      ) : (
        onDragStartChannel && (
          <span
            title="Kéo thả vào nhóm"
            className="text-[var(--sv-ink-3)] opacity-35 group-hover:opacity-80 transition-opacity cursor-grab active:cursor-grabbing shrink-0 -mr-1.5"
          >
            <SvGripIcon className="w-3.5 h-3.5" aria-hidden="true" />
          </span>
        )
      )}

      {/* Reference recognition photos (avatarImages) */}
      {images.length > 0 && (
        <div
          className="flex items-center gap-1.5 shrink-0"
          aria-label="Ảnh nhận diện kênh"
        >
          {images.map((imgName, idx) => (
            <button
              key={imgName}
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onPreviewImage(channel, idx);
              }}
              title={`Xem lớn ảnh #${idx + 1} của ${channel.displayName}`}
              className="w-[46px] h-[46px] rounded-[12px] overflow-hidden border border-[var(--sv-border-strong)] bg-[var(--sv-bg-well)] shrink-0 shadow-sm cursor-pointer transition-transform duration-200 hover:scale-105"
            >
              <img
                src={api.channelImageUrl(previewPort, channel.id, imgName)}
                alt={`${channel.displayName} #${idx + 1}`}
                loading="lazy"
                draggable={false}
                className="w-full h-full object-cover transition-transform duration-200 hover:scale-110"
              />
            </button>
          ))}
        </div>
      )}

      {/* Main glanceable metadata */}
      <div className="flex-1 min-w-0 space-y-1">
        <div className="flex items-center gap-2 min-w-0">
          <span className={`w-[7px] h-[7px] rounded-full shrink-0 ${sMeta.dotClass}`} />
          <h3 className="text-[14.5px] font-semibold tracking-tight text-[var(--sv-ink)] truncate">
            {channel.displayName}
          </h3>
          <span className={`text-[10px] font-medium px-1.5 py-[1px] rounded-[6px] whitespace-nowrap shrink-0 ${pMeta.badgeClass}`}>
            {pMeta.label}
          </span>
          {onToggleStar && (
            <motion.button
              type="button"
              whileHover={{ scale: 1.18 }}
              whileTap={{ scale: 0.78, rotate: -18 }}
              transition={{ type: "spring", stiffness: 500, damping: 18 }}
              aria-pressed={channel.isStarred}
              aria-label={
                channel.isStarred
                  ? `Bỏ gắn sao ưu tiên cho ${channel.displayName}`
                  : `Gắn sao ưu tiên cho ${channel.displayName}`
              }
              title={
                channel.isStarred
                  ? "Bỏ gắn sao ưu tiên"
                  : "Gắn sao ưu tiên lên đầu"
              }
              onClick={(e) => {
                e.stopPropagation();
                onToggleStar(channel);
              }}
              className={`p-1 rounded-md transition-colors cursor-pointer shrink-0 ${
                channel.isStarred
                  ? "text-[var(--sv-accent)]"
                  : "text-[var(--sv-ink-3)] opacity-45 hover:opacity-100 hover:text-[var(--sv-accent)]"
              }`}
            >
              <SvStarIcon className="w-3.5 h-3.5" filled={channel.isStarred} />
            </motion.button>
          )}
        </div>

        <div className="flex items-center gap-x-2.5 gap-y-0.5 flex-wrap text-[12px] text-[var(--sv-ink-3)]">
          {isFinalizing ? (
            <>
              <span className="inline-flex items-center gap-1.5 font-semibold text-[var(--sv-accent)] whitespace-nowrap">
                <SvRefreshIcon className="w-3 h-3 animate-spin" />
                <span>
                  Đang xuất MP4{finalizePct !== null ? ` · ${finalizePct}%` : "..."}
                </span>
              </span>
              <span className="font-num tabular-nums whitespace-nowrap">
                {formatDuration(channel.recordedDurationSecs)}
              </span>
              <span className="font-num tabular-nums whitespace-nowrap">
                {resolutionLabel}
              </span>
              <span className="font-num tabular-nums whitespace-nowrap">
                {formatBytes(channel.recordedBytes)}
              </span>
            </>
          ) : isRecordingOrGrace ? (
            <>
              <span className="inline-flex items-center gap-1.5 font-num tabular-nums font-semibold text-[var(--sv-rec)] whitespace-nowrap">
                {channel.status === "recording" && (
                  <span className="sv-live-eq" aria-hidden="true">
                    <span />
                    <span />
                    <span />
                  </span>
                )}
                {formatDuration(channel.recordedDurationSecs)}
              </span>
              <span className="font-num tabular-nums whitespace-nowrap">
                {resolutionLabel}
              </span>
              <span className="font-num tabular-nums whitespace-nowrap">
                {formatBytes(channel.recordedBytes)}
              </span>
            </>
          ) : (
            <>
              {offlineBadge ? (
                <span
                  title={offlineBadge.tooltip}
                  className={`whitespace-nowrap ${offlineBadge.className}`}
                >
                  {offlineBadge.label}
                </span>
              ) : (
                <span className="text-[var(--sv-pend)] font-semibold whitespace-nowrap">
                  {sMeta.label}
                </span>
              )}
              <span className="font-num tabular-nums whitespace-nowrap">
                {resolutionLabel}
              </span>
              {!offlineBadge && channel.liveDetectedAt && (
                <span className="font-num tabular-nums whitespace-nowrap">
                  {formatDateTime(channel.liveDetectedAt)}
                </span>
              )}
              {offlineBadge && (
                <span className="whitespace-nowrap">{sMeta.label}</span>
              )}
            </>
          )}
        </div>

        {(channel.liveTitle || typeof channel.liveViewerCount === "number") && (
          <div className="flex items-center gap-2 text-[11.5px] text-[var(--sv-ink-2)] min-w-0">
            {channel.liveTitle && (
              <span
                title={channel.liveTitle}
                className="truncate max-w-[420px]"
              >
                {channel.liveTitle}
              </span>
            )}
            {typeof channel.liveViewerCount === "number" &&
              channel.liveViewerCount > 0 && (
                <span className="shrink-0 font-num text-[10.5px] tabular-nums px-1.5 py-[1px] rounded bg-[var(--sv-bg-well)] border border-[var(--sv-border)] text-[var(--sv-ink-3)]">
                  {formatCompactCount(channel.liveViewerCount)} xem
                </span>
              )}
          </div>
        )}

        {isFinalizing && (
          <div className="pt-0.5 max-w-[320px]">
            <div
              role="progressbar"
              aria-label={`Tiến độ xuất MP4 của ${channel.displayName}`}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={finalizePct ?? undefined}
              className="h-[4px] w-full rounded-full overflow-hidden bg-[var(--sv-bg-well)] border border-[var(--sv-border)]"
            >
              <div
                className="h-full rounded-full bg-[var(--sv-accent)] transition-[width] duration-300 ease-out sv-progress-shimmer"
                style={{
                  width: `${finalizePct !== null ? Math.max(finalizePct, 2) : 18}%`,
                }}
              />
            </div>
          </div>
        )}

        {isIssueStatus && (channel.statusDetail || onViewLogs) && (
          <div className="flex items-center gap-2 min-w-0 text-[11px] text-[var(--sv-rec)]">
            {channel.statusDetail && (
              <span className="truncate flex-1 min-w-0" title={channel.statusDetail}>
                {channel.statusDetail}
              </span>
            )}
            {onViewLogs && (
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onViewLogs(channel);
                }}
                className="shrink-0 underline underline-offset-2 hover:opacity-80 cursor-pointer font-medium"
              >
                Xem log
              </button>
            )}
          </div>
        )}
      </div>

      {/* Live captured shot preview (only while recording / graceWait) */}
      {isRecordingOrGrace && (
        <div
          className="relative w-[124px] h-[70px] rounded-[11px] overflow-hidden border border-[var(--sv-border-strong)] bg-[var(--sv-bg-well)] shrink-0 shadow-sm"
          aria-label="Shot cắt trực tiếp"
        >
          {snapshotUrl ? (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onPreviewScreenshot(channel);
              }}
              title="Bấm để phóng to shot cắt trực tiếp"
              className="w-full h-full block cursor-pointer"
            >
              <img
                src={snapshotUrl}
                alt={`Shot ${channel.displayName}`}
                loading="lazy"
                decoding="async"
                draggable={false}
                className={`w-full h-full object-cover transition-transform duration-200 hover:scale-105 ${
                  effectiveScreenshotEnabled ? "" : "opacity-45 grayscale"
                }`}
              />
            </button>
          ) : (
            <div className="w-full h-full flex flex-col items-center justify-center gap-1 text-zinc-400">
              {effectiveScreenshotEnabled && channel.status === "recording" ? (
                <span className="w-3.5 h-3.5 rounded-full border-2 border-white/25 border-t-white animate-spin" />
              ) : (
                <SvCameraOffIcon className="w-4 h-4 opacity-70" />
              )}
              <span className="text-[9.5px] font-mono">
                {effectiveScreenshotEnabled ? "Chờ shot" : "Tắt shot"}
              </span>
            </div>
          )}

          <div className="pointer-events-none absolute bottom-1 left-1 px-1.5 py-[1px] rounded-full bg-black/68 backdrop-blur-sm border border-white/15 text-[9px] font-num tabular-nums text-white">
            {snapTimeText || `${effectiveScreenshotInterval}s`}
          </div>
        </div>
      )}

      {/* Essential primary action only (deep settings moved to Right Inspector) */}
      <div className="flex items-center gap-1.5 shrink-0">
        {isPendingApproval && (
          <>
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onApprove(channel.id);
              }}
              disabled={approvalBusy}
              className="sv-btn sv-btn-pend h-[30px] px-3 text-xs"
            >
              <SvCheckIcon className="w-3.5 h-3.5" />
              <span>{approvalBusy ? "Đang bắt..." : "Ghi hình"}</span>
            </button>
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onDecline(channel.id);
              }}
              disabled={approvalBusy}
              className="sv-btn h-[30px] px-2.5 text-xs"
            >
              Bỏ qua
            </button>
          </>
        )}

        {isDeclinedLive && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onApprove(channel.id);
            }}
            disabled={approvalBusy}
            className="sv-btn sv-btn-primary h-[30px] px-3 text-xs"
          >
            <span>{approvalBusy ? "Đang bắt..." : "Ghi hình"}</span>
          </button>
        )}

        {canWatch && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onWatch(channel);
            }}
            className="sv-btn h-[30px] px-2.5 text-xs"
          >
            <SvPlayIcon className="w-3 h-3" />
            <span>Xem live</span>
          </button>
        )}

        {isRecordingOrGrace && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onStop(channel.id);
            }}
            className="sv-btn sv-btn-danger h-[30px] px-2.5 text-xs"
          >
            <SvStopIcon className="w-3 h-3" />
            <span>Ngừng</span>
          </button>
        )}

        {channel.status === "pausedByUser" && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onResume(channel.id);
            }}
            className="sv-btn sv-btn-primary h-[30px] px-2.5 text-xs"
          >
            <SvPlayIcon className="w-3 h-3" />
            <span>Quay tiếp</span>
          </button>
        )}

        {isFinalizing && (
          <div
            className="inline-flex items-center gap-1.5 h-[30px] px-2.5 rounded-[9px] text-xs font-medium text-[var(--sv-accent)] bg-[var(--sv-accent-soft)] border border-[var(--sv-accent-line)] whitespace-nowrap"
            title={channel.statusDetail ?? "Đang đóng gói MP4..."}
          >
            <SvRefreshIcon className="w-3.5 h-3.5 animate-spin shrink-0" />
            <span className="font-num tabular-nums">
              {finalizePct !== null ? `Đang xuất ${finalizePct}%` : "Đang xuất MP4"}
            </span>
          </div>
        )}

        {!isRecordingOrGrace &&
          !isPendingApproval &&
          !isDeclinedLive &&
          channel.status !== "pausedByUser" &&
          channel.status !== "finalizing" && (
            <>
              {channel.status === "loginRequired" &&
                channel.platform !== "directStream" &&
                channel.platform !== "generic" &&
                onLoginPlatform && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      const isExpired =
                        platformAuthSessions?.[channel.platform]?.status ===
                        "expired";
                      onLoginPlatform(channel.platform, channel.id, isExpired);
                    }}
                    title="Đăng nhập nền tảng để lưu Cookie tự động"
                    className="sv-btn sv-btn-primary h-[30px] px-2.5 text-xs whitespace-nowrap"
                  >
                    <span>
                      {platformAuthSessions?.[channel.platform]?.status ===
                      "expired"
                        ? "Đăng nhập lại"
                        : "Đăng nhập"}
                    </span>
                  </button>
                )}
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onCheckNow(channel.id);
                }}
                disabled={channel.status === "checking"}
                title="Kiểm tra trạng thái ngay"
                aria-label="Kiểm tra trạng thái ngay"
                className="sv-btn h-[30px] px-2.5 text-xs"
              >
                <SvRefreshIcon
                  className={`w-3.5 h-3.5 ${
                    channel.status === "checking"
                      ? "animate-spin"
                      : "sv-icon-spin-hover"
                  }`}
                />
                <span>Quét</span>
              </button>
            </>
          )}
      </div>
    </article>
  );
});
