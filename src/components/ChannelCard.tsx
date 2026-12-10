import { useState } from "react";
import {
  Check,
  Clock,
  Cpu,
  Eye,
  HardDrive,
  Pencil,
  Play,
  Power,
  RefreshCw,
  SlidersHorizontal,
  Square,
  Trash2,
  Video,
  X,
} from "lucide-react";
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
  defaultResolution: ResolutionCap;
  defaultRecordMode: RecordMode;
  approvalBusy?: boolean;
  onWatch: (channel: Channel) => void;
  onStop: (id: string) => void;
  onResume: (id: string) => void;
  onApprove: (id: string) => void;
  onDecline: (id: string) => void;
  onCheckNow: (id: string) => void;
  onToggleEnabled: (channel: Channel) => void;
  onChangeResolution: (channel: Channel, res: ResolutionCap | null) => void;
  onChangeEngine: (channel: Channel, engine: EnginePreference | null) => void;
  onChangeRecordMode: (channel: Channel, mode: RecordMode | null) => void;
  onRename: (channel: Channel, newName: string) => Promise<void>;
  onDelete: (channel: Channel) => void;
}

export function ChannelCard({
  channel,
  defaultResolution,
  defaultRecordMode,
  approvalBusy = false,
  onWatch,
  onStop,
  onResume,
  onApprove,
  onDecline,
  onCheckNow,
  onToggleEnabled,
  onChangeResolution,
  onChangeEngine,
  onChangeRecordMode,
  onRename,
  onDelete,
}: ChannelCardProps) {
  const [editingName, setEditingName] = useState(false);
  const [draftName, setDraftName] = useState(channel.displayName);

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

  const saveRename = async () => {
    const trimmed = draftName.trim();
    if (trimmed && trimmed !== channel.displayName) {
      await onRename(channel, trimmed);
    }
    setEditingName(false);
  };

  return (
    <article
      className={`group relative rounded-xl sv-card sv-card-interactive overflow-hidden transition-all ${
        isPendingApproval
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

      <div className="pl-5 pr-4 pt-3.5 pb-3 flex items-start justify-between gap-4 flex-wrap">
        <div className="min-w-0 flex-1 space-y-1.5">
          <div className="flex items-center gap-2 flex-wrap">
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
            <div className="pt-0.5 flex items-center gap-3 text-[11px] text-zinc-500 font-mono tabular-nums flex-wrap">
              <span>Kiểm tra: {formatDateTime(channel.lastCheckedAt)}</span>
              {channel.currentPart > 0 && (
                <span>• Đã quay {channel.currentPart} phần</span>
              )}
            </div>
          )}
        </div>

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
            <option value="1080p">≤ 1080p</option>
            <option value="720p">≤ 720p</option>
            <option value="480p">≤ 480p</option>
            <option value="360p">≤ 360p</option>
          </select>
        </div>

        <span className="text-[11px] text-zinc-500 font-medium">
          {pMeta.label}
        </span>
      </div>
    </article>
  );
}
