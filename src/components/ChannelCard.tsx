import { memo, useEffect, useState, type DragEvent } from "react";
import {
  Camera,
  CameraOff,
  Check,
  Clock,
  Cpu,
  Eye,
  FolderMinus,
  GripVertical,
  HardDrive,
  ImagePlus,
  Maximize2,
  Pause,
  Pencil,
  Play,
  Power,
  RefreshCw,
  ScrollText,
  SlidersHorizontal,
  Square,
  Star,
  Trash2,
  Video,
  X,
} from "lucide-react";
import { CHANNEL_DRAG_MIME } from "./ChannelGroupBar";
import { api } from "../lib/api";
import {
  engineLabel,
  formatBytes,
  formatDateTime,
  formatDuration,
  platformMeta,
  statusMeta,
} from "../lib/format";
import type {
  Channel,
  EnginePreference,
  RecordMode,
  ResolutionCap,
} from "../types";

interface ChannelCardProps {
  channel: Channel;
  previewPort: number;
  defaultResolution: ResolutionCap;
  defaultRecordMode: RecordMode;
  defaultScreenshotEnabled: boolean;
  defaultScreenshotIntervalSecs: number;
  approvalBusy?: boolean;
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
  inGroup?: boolean;
  onRemoveFromGroup?: (channelId: string) => void;
  onDragStartChannel?: (channelId: string) => void;
  onDragEndChannel?: () => void;
  selectionMode?: boolean;
  selected?: boolean;
  onToggleSelect?: (channelId: string) => void;
}

const SCREENSHOT_INTERVAL_PRESETS = [5, 10, 15, 30, 60, 120] as const;

function formatSnapTime(iso: string | null): string {
  if (!iso) return "";
  if (iso.startsWith("data:")) return "Mẫu trực tiếp";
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
      className: "bg-white/[0.04] text-zinc-500 border-white/[0.08]",
      tooltip: "Chưa có dữ liệu lần cuối kênh này phát trực tiếp.",
    };
  }
  const ts = new Date(lastLiveAt).getTime();
  if (Number.isNaN(ts)) {
    return {
      label: "Offline: Chưa ghi nhận",
      className: "bg-white/[0.04] text-zinc-500 border-white/[0.08]",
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
      className: "bg-white/[0.05] text-zinc-300 border-white/[0.08]",
      tooltip: exactLabel,
    };
  }
  if (diffDays < 1) {
    return {
      label: `Offline ${diffHours} giờ`,
      className: "bg-white/[0.05] text-zinc-300 border-white/[0.08]",
      tooltip: exactLabel,
    };
  }
  if (diffDays >= 30) {
    return {
      label: `Offline ${diffDays} ngày`,
      className: "bg-rose-500/12 text-rose-300 border-rose-500/25",
      tooltip: exactLabel,
    };
  }
  if (diffDays >= 7) {
    return {
      label: `Offline ${diffDays} ngày`,
      className: "bg-amber-500/12 text-amber-300 border-amber-500/25",
      tooltip: exactLabel,
    };
  }
  return {
    label: `Offline ${diffDays} ngày`,
    className: "bg-white/[0.05] text-zinc-300 border-white/[0.08]",
    tooltip: exactLabel,
  };
}

export const ChannelCard = memo(function ChannelCard({
  channel,
  previewPort,
  defaultResolution,
  defaultRecordMode,
  defaultScreenshotEnabled,
  defaultScreenshotIntervalSecs,
  approvalBusy = false,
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
  inGroup = false,
  onRemoveFromGroup,
  onDragStartChannel,
  onDragEndChannel,
  selectionMode = false,
  selected = false,
  onToggleSelect,
}: ChannelCardProps) {
  const [editingName, setEditingName] = useState(false);
  const [draftName, setDraftName] = useState(channel.displayName);
  const [capturingNow, setCapturingNow] = useState(false);
  const [customIntervalMode, setCustomIntervalMode] = useState(false);
  const [customIntervalDraft, setCustomIntervalDraft] = useState(
    String(
      channel.screenshotIntervalOverride ?? defaultScreenshotIntervalSecs
    )
  );

  useEffect(() => {
    setCustomIntervalDraft(
      String(
        channel.screenshotIntervalOverride ?? defaultScreenshotIntervalSecs
      )
    );
  }, [channel.screenshotIntervalOverride, defaultScreenshotIntervalSecs]);

  const pMeta = platformMeta(channel.platform);
  const sMeta = statusMeta(channel.status);
  const isRecordingOrGrace =
    channel.status === "recording" || channel.status === "graceWait";
  const isPendingApproval = channel.status === "pendingApproval";
  const isDeclinedLive = channel.status === "declinedLive";
  const isErrorLike = [
    "error",
    "rateLimited",
    "loginRequired",
    "geoBlocked",
    "diskFull",
    "storageFull",
  ].includes(channel.status);
  const canWatch = Boolean(channel.activeSessionId);
  const defaultModeText =
    defaultRecordMode === "askApproval" ? "Hỏi duyệt" : "Tự quay";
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
  const isCustomPreset =
    channel.screenshotIntervalOverride !== null &&
    !SCREENSHOT_INTERVAL_PRESETS.includes(
      channel.screenshotIntervalOverride as (typeof SCREENSHOT_INTERVAL_PRESETS)[number]
    );

  const handleManualSnap = async () => {
    if (capturingNow) return;
    setCapturingNow(true);
    try {
      await onCaptureScreenshotNow(channel.id);
    } finally {
      setCapturingNow(false);
    }
  };

  const commitCustomInterval = () => {
    const parsed = Number(customIntervalDraft);
    const clamped = Number.isFinite(parsed)
      ? Math.max(4, Math.min(3600, Math.round(parsed)))
      : effectiveScreenshotInterval;
    setCustomIntervalDraft(String(clamped));
    setCustomIntervalMode(false);
    onChangeScreenshotConfig(
      channel,
      channel.screenshotEnabledOverride,
      clamped
    );
  };

  const saveRename = async () => {
    const trimmed = draftName.trim();
    if (trimmed && trimmed !== channel.displayName) {
      try {
        await onRename(channel, trimmed);
      } catch {
        return;
      }
    }
    setEditingName(false);
  };

  const handleCardDragStart = (e: DragEvent<HTMLElement>) => {
    if (selectionMode || editingName || customIntervalMode) {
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

  return (
    <article
      draggable={!selectionMode && !editingName && !customIntervalMode}
      onDragStart={handleCardDragStart}
      onDragEnd={() => onDragEndChannel?.()}
      onClick={(e) => {
        if (!selectionMode || !onToggleSelect) return;
        const target = e.target as HTMLElement | null;
        if (target?.closest("button, input, select, textarea, a")) return;
        onToggleSelect(channel.id);
      }}
      className={`group relative rounded-xl sv-card sv-card-interactive overflow-hidden transition-all ${
        selectionMode ? "cursor-pointer" : ""
      } ${
        selectionMode && selected
          ? "border-teal-400/70 ring-1 ring-teal-400/40 bg-teal-500/[0.06]"
          : isPendingApproval
          ? "border-amber-400/50 ring-1 ring-amber-400/20"
          : channel.status === "recording"
          ? "border-rose-500/35"
          : !channel.enabled
          ? "opacity-75"
          : ""
      }`}
    >
      <div
        aria-hidden="true"
        className={`absolute left-0 top-0 bottom-0 w-[3px] ${sMeta.railClass}`}
      />

      <div className="pl-5 pr-4 pt-3.5 pb-3 flex items-center justify-between gap-4 flex-wrap">
        {/* Left: Channel Info & Telemetry */}
        <div className="min-w-[220px] flex-1 space-y-1.5">
          <div className="flex items-center gap-2 flex-wrap">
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
                className={`w-4 h-4 rounded border flex items-center justify-center shrink-0 transition-colors cursor-pointer -ml-1.5 ${
                  selected
                    ? "bg-teal-500 border-teal-400 text-zinc-950"
                    : "bg-white/[0.04] border-white/[0.25] hover:border-teal-400/70"
                }`}
              >
                {selected && <Check className="w-3 h-3 stroke-[3]" />}
              </button>
            ) : (
              onDragStartChannel && (
                <span
                  title="Kéo thẻ kênh vào nhóm để sắp xếp"
                  className="text-zinc-600 group-hover:text-zinc-400 transition-colors cursor-grab active:cursor-grabbing shrink-0 -ml-1.5"
                >
                  <GripVertical className="w-3.5 h-3.5" aria-hidden="true" />
                </span>
              )
            )}
            <span
              className={`text-[10px] font-mono font-bold tracking-wider px-2 py-0.5 rounded-md border ${pMeta.badgeClass}`}
            >
              {pMeta.tag}
            </span>

            {editingName ? (
              <div className="flex items-center gap-1">
                <input
                  type="text"
                  autoFocus
                  value={draftName}
                  onChange={(e) => setDraftName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") saveRename();
                    if (e.key === "Escape") {
                      setDraftName(channel.displayName);
                      setEditingName(false);
                    }
                  }}
                  className="px-2.5 py-0.5 rounded-md sv-input text-sm text-zinc-100"
                />
                <button
                  type="button"
                  onClick={saveRename}
                  title="Lưu tên mới"
                  className="p-1 rounded-md bg-teal-500/20 text-teal-300 hover:bg-teal-500/35 cursor-pointer"
                >
                  <Check className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setDraftName(channel.displayName);
                    setEditingName(false);
                  }}
                  title="Hủy"
                  className="p-1 rounded-md bg-white/[0.06] text-zinc-400 hover:text-zinc-200 cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
            ) : (
              <h3 className="text-[15px] font-semibold text-zinc-100 truncate tracking-tight">
                {channel.displayName}
              </h3>
            )}

            {onToggleStar && (
              <button
                type="button"
                aria-pressed={channel.isStarred}
                aria-label={
                  channel.isStarred
                    ? `Bỏ gắn sao ưu tiên cho ${channel.displayName}`
                    : `Gắn sao ưu tiên cho ${channel.displayName}`
                }
                title={
                  channel.isStarred
                    ? "Bỏ gắn sao (hủy ưu tiên lên đầu)"
                    : "Gắn sao ưu tiên (đẩy kênh lên đầu nhóm / ngoài nhóm)"
                }
                onClick={(e) => {
                  e.stopPropagation();
                  onToggleStar(channel);
                }}
                className={`p-1 rounded-md transition-colors cursor-pointer shrink-0 ${
                  channel.isStarred
                    ? "text-amber-400 hover:bg-amber-500/15"
                    : "text-zinc-500 hover:text-amber-300 hover:bg-white/[0.06]"
                }`}
              >
                <Star
                  className={`w-3.5 h-3.5 ${
                    channel.isStarred ? "fill-amber-400 text-amber-400" : ""
                  }`}
                />
              </button>
            )}

            <span
              className={`inline-flex items-center gap-1.5 text-[11px] font-medium px-2.5 py-0.5 rounded-full border ${sMeta.pillClass}`}
            >
              <span className={`w-1.5 h-1.5 rounded-full ${sMeta.dotClass}`} />
              <span>{sMeta.label}</span>
            </span>

            {channel.engineOverride && channel.engineOverride !== "auto" && (
              <span className="text-[10px] px-1.5 py-0.5 rounded-md bg-white/[0.05] text-zinc-300 border border-white/[0.08] font-mono">
                {engineLabel(channel.engineOverride)}
              </span>
            )}

            {!editingName && (
              <button
                type="button"
                onClick={() => {
                  setDraftName(channel.displayName);
                  setEditingName(true);
                }}
                title="Đổi tên hiển thị (cũng là tên thư mục lưu video)"
                aria-label="Đổi tên hiển thị"
                className="p-1 rounded-md text-zinc-500 opacity-0 group-hover:opacity-100 focus-visible:opacity-100 hover:text-zinc-200 hover:bg-white/[0.06] transition-opacity cursor-pointer"
              >
                <Pencil className="w-3 h-3" />
              </button>
            )}
          </div>

          <div className="flex items-center gap-2.5 text-xs flex-wrap">
            <span className="truncate max-w-md font-mono text-[11px] text-zinc-500">
              {channel.url}
            </span>
            {channel.statusDetail && (
              <span
                className={`text-[11px] px-2 py-0.5 rounded-md ${
                  isErrorLike
                    ? "bg-rose-500/10 text-rose-300 border border-rose-500/20"
                    : "text-zinc-300"
                }`}
              >
                {channel.statusDetail}
              </span>
            )}
            {channel.statusDetail && isErrorLike && onViewLogs && (
              <button
                type="button"
                onClick={() => onViewLogs(channel)}
                title="Mở nhật ký hoạt động lọc theo kênh này"
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md bg-white/[0.05] hover:bg-teal-500/15 border border-white/[0.08] hover:border-teal-500/35 text-[11px] text-zinc-300 hover:text-teal-200 transition-colors cursor-pointer"
              >
                <ScrollText className="w-3 h-3 text-teal-400" />
                <span>Xem log</span>
              </button>
            )}
          </div>

          {isRecordingOrGrace || channel.status === "finalizing" ? (
            <div className="pt-1 flex items-center gap-2 flex-wrap">
              <div className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-rose-500/10 border border-rose-500/20 text-xs font-mono tabular-nums">
                <Clock className="w-3.5 h-3.5 text-rose-400" />
                <span className="font-semibold text-rose-200">
                  {formatDuration(channel.recordedDurationSecs)}
                </span>
              </div>
              <div className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white/[0.04] border border-white/[0.07] text-xs font-mono tabular-nums text-zinc-200">
                <HardDrive className="w-3.5 h-3.5 text-zinc-400" />
                <span>{formatBytes(channel.recordedBytes)}</span>
              </div>
              {channel.resolvedResolution && (
                <span className="px-2 py-1 rounded-lg bg-teal-500/10 border border-teal-500/20 text-[11px] font-mono text-teal-300">
                  {channel.resolvedResolution}
                </span>
              )}
              <span className="px-2 py-1 rounded-lg bg-white/[0.04] border border-white/[0.07] text-[11px] font-mono text-zinc-400">
                Part #{channel.currentPart}
              </span>
            </div>
          ) : (
            <div className="pt-0.5 flex items-center gap-2.5 text-[11px] text-zinc-500 font-mono tabular-nums flex-wrap">
              <span>Kiểm tra: {formatDateTime(channel.lastCheckedAt)}</span>
              {channel.currentPart > 0 && (
                <span>• Đã quay {channel.currentPart} phần</span>
              )}
              {channel.status !== "pendingApproval" && (() => {
                const offlineBadge = getOfflineDurationBadge(channel.lastLiveAt);
                return (
                  <span
                    title={offlineBadge.tooltip}
                    className={`inline-flex items-center px-2 py-0.5 rounded-md border font-sans text-[11px] font-medium ${offlineBadge.className}`}
                  >
                    {offlineBadge.label}
                  </span>
                );
              })()}
            </div>
          )}
        </div>

        {/* Center: Live Realtime Screenshot Frame (only visible while recording / graceWait) */}
        {isRecordingOrGrace && (
          <div
            className={`group/snap relative w-[184px] h-[104px] rounded-xl overflow-hidden bg-[#07090E] border shrink-0 shadow-[0_4px_14px_rgba(0,0,0,0.45)] transition-colors ${
              effectiveScreenshotEnabled
                ? "border-teal-500/35 hover:border-teal-400/60"
                : "border-white/[0.1]"
            }`}
            aria-label="Ảnh chụp trực tiếp của kênh đang ghi hình"
          >
            {snapshotUrl ? (
              <button
                type="button"
                onClick={() => onPreviewScreenshot(channel)}
                title="Bấm để phóng to ảnh chụp màn hình"
                className="w-full h-full block cursor-pointer focus-visible:outline-none"
              >
                <img
                  src={snapshotUrl}
                  alt={`Screenshot ${channel.displayName}`}
                  draggable={false}
                  className={`w-full h-full object-cover transition-all duration-200 ${
                    effectiveScreenshotEnabled
                      ? "group-hover/snap:scale-[1.03]"
                      : "opacity-40 grayscale-[35%]"
                  }`}
                />
              </button>
            ) : (
              <div className="w-full h-full flex flex-col items-center justify-center gap-1.5 px-2 text-center text-zinc-500">
                {effectiveScreenshotEnabled && channel.status === "recording" ? (
                  <>
                    <span className="w-4 h-4 rounded-full border-2 border-teal-500/30 border-t-teal-400 animate-spin" />
                    <span className="text-[10px] leading-tight text-zinc-400">
                      Đang chờ ảnh đầu...
                    </span>
                  </>
                ) : (
                  <>
                    <CameraOff className="w-4 h-4 text-zinc-500" />
                    <span className="text-[10px] leading-tight">
                      {channel.status === "graceWait"
                        ? "Tạm gián đoạn"
                        : "Đã tắt chụp"}
                    </span>
                  </>
                )}
              </div>
            )}

            {/* Top-left Status Badge */}
            <div className="pointer-events-none absolute top-1.5 left-1.5 inline-flex items-center gap-1 px-1.5 py-0.5 rounded-md bg-black/70 backdrop-blur-sm border border-white/[0.08] text-[9px] font-mono text-zinc-200">
              <span
                className={`w-1.5 h-1.5 rounded-full ${
                  channel.status === "graceWait"
                    ? "bg-amber-400"
                    : effectiveScreenshotEnabled
                    ? "bg-emerald-400 animate-pulse"
                    : "bg-zinc-500"
                }`}
              />
              <span>
                {effectiveScreenshotEnabled
                  ? `${effectiveScreenshotInterval}s`
                  : "Tắt"}
              </span>
            </div>

            {/* Top-right Quick Controls */}
            <div className="absolute top-1.5 right-1.5 flex items-center gap-1 opacity-0 group-hover/snap:opacity-100 focus-within:opacity-100 transition-opacity">
              {channel.status === "recording" && (
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    handleManualSnap();
                  }}
                  disabled={capturingNow}
                  title="Chụp khung hình ngay bây giờ"
                  aria-label="Chụp khung hình ngay"
                  className="p-1 rounded-md bg-black/75 hover:bg-teal-600 border border-white/[0.12] text-zinc-200 hover:text-white transition-colors cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-3 h-3 ${capturingNow ? "animate-spin" : ""}`}
                  />
                </button>
              )}
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onChangeScreenshotConfig(
                    channel,
                    !effectiveScreenshotEnabled,
                    channel.screenshotIntervalOverride
                  );
                }}
                title={
                  effectiveScreenshotEnabled
                    ? "Tắt tự động chụp ảnh"
                    : "Bật tự động chụp ảnh"
                }
                aria-label={
                  effectiveScreenshotEnabled
                    ? "Tắt tự động chụp ảnh"
                    : "Bật tự động chụp ảnh"
                }
                className={`p-1 rounded-md border border-white/[0.12] transition-colors cursor-pointer ${
                  effectiveScreenshotEnabled
                    ? "bg-black/75 hover:bg-rose-600 text-zinc-200 hover:text-white"
                    : "bg-teal-600/90 hover:bg-teal-500 text-white"
                }`}
              >
                {effectiveScreenshotEnabled ? (
                  <Pause className="w-3 h-3" />
                ) : (
                  <Play className="w-3 h-3 fill-current" />
                )}
              </button>
            </div>

            {/* Bottom Timestamp & Zoom Hint */}
            {snapshotUrl && (
              <div className="pointer-events-none absolute inset-x-0 bottom-0 px-2 py-1 bg-gradient-to-t from-black/85 via-black/45 to-transparent flex items-center justify-between text-[10px] font-mono tabular-nums text-zinc-200">
                <span>{snapTimeText || "LIVE"}</span>
                <Maximize2 className="w-3 h-3 text-zinc-300 opacity-0 group-hover/snap:opacity-100 transition-opacity" />
              </div>
            )}
          </div>
        )}

        {/* Center-Right: Soft Rounded Square Reference Images (max 3) */}
        <div
          className="flex items-center gap-2.5 shrink-0"
          aria-label="Hình ảnh gợi nhớ kênh"
        >
          {images.map((imgName, idx) => (
            <div
              key={imgName}
              className="group/img relative w-[76px] h-[76px] rounded-2xl overflow-hidden bg-[#0A0D13] border border-white/[0.12] shadow-[0_2px_10px_rgba(0,0,0,0.35)] shrink-0"
            >
              <button
                type="button"
                onClick={() => onPreviewImage(channel, idx)}
                title={`Xem lớn ảnh #${idx + 1} của ${channel.displayName}`}
                className="w-full h-full block cursor-pointer focus-visible:outline-none"
              >
                <img
                  src={api.channelImageUrl(previewPort, channel.id, imgName)}
                  alt={`${channel.displayName} #${idx + 1}`}
                  loading="lazy"
                  draggable={false}
                  className="w-full h-full object-cover transition-transform duration-200 group-hover/img:scale-105"
                />
              </button>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onRemoveImage(channel.id, imgName);
                }}
                title="Xóa hình ảnh này"
                aria-label="Xóa hình ảnh"
                className="absolute top-1.5 right-1.5 w-5 h-5 rounded-full bg-black/75 hover:bg-rose-600 text-zinc-200 hover:text-white flex items-center justify-center opacity-0 group-hover/img:opacity-100 focus-visible:opacity-100 transition-opacity cursor-pointer"
              >
                <X className="w-3 h-3" />
              </button>
            </div>
          ))}

          {images.length < 3 && (
            <button
              type="button"
              onClick={() => onAddImages(channel)}
              title={`Thêm hình ảnh gợi nhớ (${images.length}/3)`}
              aria-label={`Thêm hình ảnh gợi nhớ (${images.length}/3)`}
              className="w-[76px] h-[76px] rounded-2xl border border-dashed border-white/[0.14] hover:border-teal-400/55 bg-white/[0.02] hover:bg-teal-500/[0.08] text-zinc-500 hover:text-teal-300 flex flex-col items-center justify-center gap-1 transition-colors cursor-pointer shrink-0"
            >
              <ImagePlus className="w-5 h-5" />
              <span className="text-[10px] font-mono tabular-nums leading-none">
                {images.length}/3
              </span>
            </button>
          )}
        </div>

        {/* Far Right: Action Buttons */}
        <div className="flex items-center gap-2 shrink-0 flex-wrap">
          {isPendingApproval && (
            <>
              <button
                type="button"
                onClick={() => onApprove(channel.id)}
                disabled={approvalBusy}
                title="Duyệt và bắt đầu ghi hình ngay"
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-semibold text-white shadow-sm transition-colors cursor-pointer"
              >
                <Video className="w-3.5 h-3.5" />
                <span>{approvalBusy ? "Đang bắt..." : "Ghi hình"}</span>
              </button>
              <button
                type="button"
                onClick={() => onDecline(channel.id)}
                disabled={approvalBusy}
                title="Bỏ qua buổi livestream hiện tại"
                className="px-3 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] disabled:opacity-50 text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
              >
                Bỏ qua
              </button>
            </>
          )}

          {isDeclinedLive && (
            <button
              type="button"
              onClick={() => onApprove(channel.id)}
              disabled={approvalBusy}
              title="Ghi hình ngay buổi livestream đang phát"
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:opacity-50 text-xs font-medium text-white transition-colors cursor-pointer"
            >
              <Video className="w-3.5 h-3.5" />
              <span>{approvalBusy ? "Đang bắt..." : "Ghi hình"}</span>
            </button>
          )}

          {canWatch && (
            <button
              type="button"
              onClick={() => onWatch(channel)}
              title="Mở cửa sổ xem trực tiếp tiến độ đang quay"
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-medium text-white shadow-sm transition-colors cursor-pointer"
            >
              <Eye className="w-3.5 h-3.5" />
              <span>Xem live</span>
            </button>
          )}

          {isRecordingOrGrace && (
            <button
              type="button"
              onClick={() => onStop(channel.id)}
              title="Ngừng quay và lưu thành file video"
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-rose-600/90 hover:bg-rose-500 text-xs font-medium text-white transition-colors cursor-pointer"
            >
              <Square className="w-3 h-3 fill-current" />
              <span>Ngừng</span>
            </button>
          )}

          {channel.status === "pausedByUser" && (
            <button
              type="button"
              onClick={() => onResume(channel.id)}
              title="Quay tiếp (tạo phần mới nếu vẫn đang live)"
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white transition-colors cursor-pointer"
            >
              <Play className="w-3 h-3 fill-current" />
              <span>Quay tiếp</span>
            </button>
          )}

          <div className="flex items-center gap-1 pl-1 border-l border-white/[0.08]">
            <button
              type="button"
              onClick={() => onCheckNow(channel.id)}
              disabled={channel.status === "checking" || isRecordingOrGrace}
              title="Kiểm tra trạng thái ngay"
              aria-label="Kiểm tra trạng thái ngay"
              className="p-1.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.06] disabled:opacity-35 text-zinc-300 transition-colors cursor-pointer disabled:cursor-not-allowed"
            >
              <RefreshCw
                className={`w-3.5 h-3.5 ${
                  channel.status === "checking" ? "animate-spin text-sky-400" : ""
                }`}
              />
            </button>

            <button
              type="button"
              onClick={() => onToggleEnabled(channel)}
              title={
                channel.enabled ? "Tắt theo dõi kênh" : "Bật theo dõi kênh"
              }
              aria-label={
                channel.enabled ? "Tắt theo dõi kênh" : "Bật theo dõi kênh"
              }
              className={`p-1.5 rounded-lg border transition-colors cursor-pointer ${
                channel.enabled
                  ? "bg-emerald-500/10 border-emerald-500/25 text-emerald-400 hover:bg-emerald-500/20"
                  : "bg-white/[0.04] border-white/[0.07] text-zinc-500 hover:text-zinc-200"
              }`}
            >
              <Power className="w-3.5 h-3.5" />
            </button>

            {inGroup && onRemoveFromGroup && (
              <button
                type="button"
                onClick={() => onRemoveFromGroup(channel.id)}
                title="Rời nhóm (đưa kênh ra danh sách tự do)"
                aria-label="Rời nhóm"
                className="p-1.5 rounded-lg bg-white/[0.04] border border-white/[0.06] hover:bg-amber-500/15 hover:border-amber-500/30 hover:text-amber-300 text-zinc-400 transition-colors cursor-pointer"
              >
                <FolderMinus className="w-3.5 h-3.5" />
              </button>
            )}

            <button
              type="button"
              onClick={() => onDelete(channel)}
              title="Xóa kênh"
              aria-label="Xóa kênh"
              className="p-1.5 rounded-lg bg-white/[0.04] border border-white/[0.06] hover:bg-rose-500/15 hover:border-rose-500/30 hover:text-rose-300 text-zinc-500 transition-colors cursor-pointer"
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      </div>

      <div className="pl-5 pr-4 py-2 bg-black/25 border-t border-white/[0.05] flex items-center justify-between gap-3 flex-wrap">
        <div className="flex items-center gap-2 flex-wrap">
          <label className="inline-flex items-center gap-1.5 text-[11px] text-zinc-500">
            <SlidersHorizontal className="w-3 h-3 shrink-0" aria-hidden="true" />
            <select
              title="Chế độ khi phát hiện livestream"
              aria-label="Chế độ khi phát hiện livestream"
              value={channel.recordModeOverride ?? ""}
              onChange={(e) =>
                onChangeRecordMode(
                  channel,
                  e.target.value ? (e.target.value as RecordMode) : null
                )
              }
              className="px-2 py-1 rounded-md bg-white/[0.04] hover:bg-white/[0.07] border border-white/[0.07] text-[11px] text-zinc-300 cursor-pointer focus:border-teal-500/60"
            >
              <option value="">Mặc định ({defaultModeText})</option>
              <option value="askApproval">Hỏi duyệt</option>
              <option value="auto">Tự quay</option>
            </select>
          </label>

          <label className="inline-flex items-center gap-1.5 text-[11px] text-zinc-500">
            <Cpu className="w-3 h-3 shrink-0" aria-hidden="true" />
            <select
              title="Engine bắt luồng"
              aria-label="Engine bắt luồng"
              value={channel.engineOverride ?? ""}
              onChange={(e) =>
                onChangeEngine(
                  channel,
                  e.target.value ? (e.target.value as EnginePreference) : null
                )
              }
              className="px-2 py-1 rounded-md bg-white/[0.04] hover:bg-white/[0.07] border border-white/[0.07] text-[11px] text-zinc-300 cursor-pointer focus:border-teal-500/60"
            >
              <option value="">Engine: Tự động</option>
              <option value="ytDlp">yt-dlp</option>
              <option value="streamlink">Streamlink</option>
              <option value="directFfmpeg">Direct FFmpeg</option>
            </select>
          </label>

          <select
            title="Giới hạn độ phân giải"
            aria-label="Giới hạn độ phân giải"
            value={channel.resolutionOverride ?? ""}
            onChange={(e) =>
              onChangeResolution(
                channel,
                e.target.value ? (e.target.value as ResolutionCap) : null
              )
            }
            className="px-2 py-1 rounded-md bg-white/[0.04] hover:bg-white/[0.07] border border-white/[0.07] text-[11px] font-mono text-zinc-300 cursor-pointer focus:border-teal-500/60"
          >
            <option value="">≤ {defaultResolution} (Mặc định)</option>
            <option value="best">Cao nhất (Gốc)</option>
            <option value="1080p">≤ 1080p</option>
            <option value="720p">≤ 720p</option>
            <option value="480p">≤ 480p</option>
            <option value="360p">≤ 360p</option>
          </select>

          <div className="inline-flex items-center gap-1.5 pl-1.5 border-l border-white/[0.07]">
            <Camera
              className={`w-3 h-3 shrink-0 ${
                effectiveScreenshotEnabled ? "text-teal-400" : "text-zinc-500"
              }`}
              aria-hidden="true"
            />
            <select
              title="Chế độ chụp ảnh xem nhanh khi đang quay"
              aria-label="Chế độ chụp ảnh xem nhanh"
              value={
                channel.screenshotEnabledOverride === null
                  ? ""
                  : channel.screenshotEnabledOverride
                  ? "on"
                  : "off"
              }
              onChange={(e) => {
                const v = e.target.value;
                const nextEnabled =
                  v === "" ? null : v === "on" ? true : false;
                onChangeScreenshotConfig(
                  channel,
                  nextEnabled,
                  channel.screenshotIntervalOverride
                );
              }}
              className="px-2 py-1 rounded-md bg-white/[0.04] hover:bg-white/[0.07] border border-white/[0.07] text-[11px] text-zinc-300 cursor-pointer focus:border-teal-500/60"
            >
              <option value="">
                Ảnh chụp: Mặc định ({defaultScreenshotEnabled ? "Bật" : "Tắt"})
              </option>
              <option value="on">Ảnh chụp: Bật</option>
              <option value="off">Ảnh chụp: Tắt</option>
            </select>

            {effectiveScreenshotEnabled &&
              (customIntervalMode ? (
                <div className="inline-flex items-center gap-1">
                  <input
                    type="number"
                    min={4}
                    max={3600}
                    autoFocus
                    aria-label="Số giây chu kỳ chụp ảnh"
                    value={customIntervalDraft}
                    onChange={(e) => setCustomIntervalDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        commitCustomInterval();
                      } else if (e.key === "Escape") {
                        setCustomIntervalMode(false);
                      }
                    }}
                    className="w-16 px-2 py-0.5 rounded-md sv-input text-[11px] font-mono tabular-nums text-zinc-100"
                  />
                  <span className="text-[11px] text-zinc-400 font-mono">s</span>
                  <button
                    type="button"
                    onClick={commitCustomInterval}
                    title="Áp dụng chu kỳ chụp"
                    aria-label="Áp dụng chu kỳ chụp"
                    className="p-1 rounded-md bg-teal-500/20 text-teal-300 hover:bg-teal-500/35 cursor-pointer"
                  >
                    <Check className="w-3 h-3" />
                  </button>
                </div>
              ) : (
                <select
                  title="Chu kỳ chụp ảnh khi đang ghi hình"
                  aria-label="Chu kỳ chụp ảnh"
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
                  className="px-2 py-1 rounded-md bg-white/[0.04] hover:bg-white/[0.07] border border-white/[0.07] text-[11px] font-mono text-zinc-300 cursor-pointer focus:border-teal-500/60"
                >
                  <option value="">
                    Mỗi {defaultScreenshotIntervalSecs}s (Mặc định)
                  </option>
                  {isCustomPreset && (
                    <option value="custom_value">
                      Mỗi {channel.screenshotIntervalOverride}s (Tùy chỉnh)
                    </option>
                  )}
                  <option value="5">Mỗi 5s</option>
                  <option value="10">Mỗi 10s</option>
                  <option value="15">Mỗi 15s</option>
                  <option value="30">Mỗi 30s</option>
                  <option value="60">Mỗi 60s</option>
                  <option value="120">Mỗi 120s</option>
                  <option value="custom">Nhập số giây...</option>
                </select>
              ))}
          </div>
        </div>

        <span className="text-[11px] text-zinc-500 font-medium">
          {pMeta.label}
        </span>
      </div>
    </article>
  );
});
