import { useState } from "react";
import {
  Check,
  Eye,
  Pencil,
  Play,
  Power,
  RefreshCw,
  Square,
  Trash2,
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
import type { Channel, EnginePreference, ResolutionCap } from "../types";

interface ChannelCardProps {
  channel: Channel;
  defaultResolution: ResolutionCap;
  onWatch: (channel: Channel) => void;
  onStop: (id: string) => void;
  onResume: (id: string) => void;
  onCheckNow: (id: string) => void;
  onToggleEnabled: (channel: Channel) => void;
  onChangeResolution: (channel: Channel, res: ResolutionCap | null) => void;
  onChangeEngine: (channel: Channel, engine: EnginePreference | null) => void;
  onRename: (channel: Channel, newName: string) => Promise<void>;
  onDelete: (channel: Channel) => void;
}

export function ChannelCard({
  channel,
  defaultResolution,
  onWatch,
  onStop,
  onResume,
  onCheckNow,
  onToggleEnabled,
  onChangeResolution,
  onChangeEngine,
  onRename,
  onDelete,
}: ChannelCardProps) {
  const [editingName, setEditingName] = useState(false);
  const [draftName, setDraftName] = useState(channel.displayName);

  const pMeta = platformMeta(channel.platform);
  const sMeta = statusMeta(channel.status);
  const isRecordingOrGrace =
    channel.status === "recording" || channel.status === "graceWait";
  const canWatch = Boolean(channel.activeSessionId);

  const saveRename = async () => {
    const trimmed = draftName.trim();
    if (trimmed && trimmed !== channel.displayName) {
      await onRename(channel, trimmed);
    }
    setEditingName(false);
  };

  return (
    <div className="rounded-xl bg-slate-900/90 border border-slate-800 hover:border-slate-700/90 transition-colors p-4 flex flex-col gap-3">
      <div className="flex items-start justify-between gap-3 flex-wrap">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2 flex-wrap">
            <span
              className={`text-[11px] font-semibold px-2 py-0.5 rounded border ${pMeta.badgeClass}`}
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
                  className="px-2 py-0.5 rounded bg-slate-950 border border-teal-500 text-sm text-slate-100 focus:outline-none"
                />
                <button
                  type="button"
                  onClick={saveRename}
                  title="Lưu tên mới"
                  className="p-1 rounded bg-teal-600/20 text-teal-300 hover:bg-teal-600/40 cursor-pointer"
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
                  className="p-1 rounded bg-slate-800 text-slate-400 hover:text-slate-200 cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
            ) : (
              <div className="flex items-center gap-1.5 min-w-0">
                <h3 className="text-base font-semibold text-slate-100 truncate">
                  {channel.displayName}
                </h3>
                <button
                  type="button"
                  onClick={() => {
                    setDraftName(channel.displayName);
                    setEditingName(true);
                  }}
                  title="Đổi tên hiển thị (cũng là tên thư mục lưu video)"
                  className="p-1 rounded text-slate-500 hover:text-slate-200 hover:bg-slate-800 cursor-pointer"
                >
                  <Pencil className="w-3 h-3" />
                </button>
              </div>
            )}

            <span
              className={`inline-flex items-center gap-1.5 text-xs px-2.5 py-0.5 rounded-full border ${sMeta.pillClass}`}
            >
              <span className={`w-1.5 h-1.5 rounded-full ${sMeta.dotClass}`} />
              <span>{sMeta.label}</span>
            </span>
            {channel.engineOverride && channel.engineOverride !== "auto" && (
              <span className="text-[10px] px-1.5 py-0.5 rounded bg-slate-800 text-slate-300 border border-slate-700 font-mono">
                {engineLabel(channel.engineOverride)}
              </span>
            )}
          </div>

          <div className="mt-1 flex items-center gap-3 text-xs text-slate-400 flex-wrap">
            <span className="truncate max-w-md font-mono text-[11px] text-slate-500">
              {channel.url}
            </span>
            {channel.statusDetail && (
              <span className="text-slate-300">• {channel.statusDetail}</span>
            )}
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0 flex-wrap">
          <select
            title="Engine bắt luồng"
            value={channel.engineOverride ?? ""}
            onChange={(e) =>
              onChangeEngine(
                channel,
                e.target.value ? (e.target.value as EnginePreference) : null
              )
            }
            className="px-2 py-1.5 rounded-lg bg-slate-950 border border-slate-700/80 text-xs text-slate-300 focus:outline-none focus:border-teal-500"
          >
            <option value="">Engine: Tự động</option>
            <option value="ytDlp">yt-dlp</option>
            <option value="streamlink">Streamlink</option>
            <option value="directFfmpeg">Direct FFmpeg</option>
          </select>

          <select
            title="Giới hạn độ phân giải"
            value={channel.resolutionOverride ?? ""}
            onChange={(e) =>
              onChangeResolution(
                channel,
                e.target.value ? (e.target.value as ResolutionCap) : null
              )
            }
            className="px-2.5 py-1.5 rounded-lg bg-slate-950 border border-slate-700/80 text-xs text-slate-200 focus:outline-none focus:border-teal-500"
          >
            <option value="">Mặc định ({defaultResolution})</option>
            <option value="1080p">≤ 1080p</option>
            <option value="720p">≤ 720p</option>
            <option value="480p">≤ 480p</option>
            <option value="360p">≤ 360p</option>
          </select>

          <button
            onClick={() => onWatch(channel)}
            disabled={!canWatch}
            title={
              canWatch
                ? "Mở cửa sổ xem trực tiếp tiến độ đang quay"
                : "Chỉ xem được khi kênh đang quay"
            }
            className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:bg-slate-800 disabled:text-slate-500 text-xs font-medium text-white transition-colors cursor-pointer disabled:cursor-not-allowed"
          >
            <Eye className="w-3.5 h-3.5" />
            <span>Xem</span>
          </button>

          {isRecordingOrGrace && (
            <button
              onClick={() => onStop(channel.id)}
              title="Ngừng quay và lưu thành file video"
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-rose-600/90 hover:bg-rose-500 text-xs font-medium text-white transition-colors cursor-pointer"
            >
              <Square className="w-3.5 h-3.5 fill-current" />
              <span>Ngừng</span>
            </button>
          )}

          {channel.status === "pausedByUser" && (
            <button
              onClick={() => onResume(channel.id)}
              title="Quay tiếp (tạo phần mới nếu vẫn đang live)"
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white transition-colors cursor-pointer"
            >
              <Play className="w-3.5 h-3.5 fill-current" />
              <span>Quay tiếp</span>
            </button>
          )}

          <button
            onClick={() => onCheckNow(channel.id)}
            disabled={channel.status === "checking" || isRecordingOrGrace}
            title="Kiểm tra trạng thái ngay"
            className="p-1.5 rounded-lg bg-slate-800 hover:bg-slate-700 disabled:opacity-40 text-slate-300 cursor-pointer disabled:cursor-not-allowed"
          >
            <RefreshCw
              className={`w-4 h-4 ${
                channel.status === "checking" ? "animate-spin" : ""
              }`}
            />
          </button>

          <button
            onClick={() => onToggleEnabled(channel)}
            title={channel.enabled ? "Tắt theo dõi kênh" : "Bật theo dõi kênh"}
            className={`p-1.5 rounded-lg border transition-colors cursor-pointer ${
              channel.enabled
                ? "bg-emerald-500/10 border-emerald-500/30 text-emerald-300 hover:bg-emerald-500/20"
                : "bg-slate-800 border-slate-700 text-slate-400 hover:text-slate-200"
            }`}
          >
            <Power className="w-4 h-4" />
          </button>

          <button
            onClick={() => onDelete(channel)}
            title="Xóa kênh"
            className="p-1.5 rounded-lg bg-slate-800 hover:bg-rose-500/20 hover:text-rose-300 text-slate-400 transition-colors cursor-pointer"
          >
            <Trash2 className="w-4 h-4" />
          </button>
        </div>
      </div>

      <div className="flex items-center justify-between text-xs pt-2 border-t border-slate-800/80 text-slate-400 flex-wrap gap-2">
        {isRecordingOrGrace || channel.status === "finalizing" ? (
          <div className="flex items-center gap-4 font-mono text-slate-200">
            <span>
              Thời lượng:{" "}
              <strong className="text-teal-300">
                {formatDuration(channel.recordedDurationSecs)}
              </strong>
            </span>
            <span>
              Dung lượng:{" "}
              <strong className="text-slate-100">
                {formatBytes(channel.recordedBytes)}
              </strong>
            </span>
            {channel.resolvedResolution && (
              <span>Chất lượng: {channel.resolvedResolution}</span>
            )}
            <span>Part #{channel.currentPart}</span>
          </div>
        ) : (
          <div className="flex items-center gap-4">
            <span>
              Kiểm tra gần nhất: {formatDateTime(channel.lastCheckedAt)}
            </span>
            {channel.currentPart > 0 && (
              <span>Đã quay: {channel.currentPart} phần</span>
            )}
          </div>
        )}

        <span className="text-[11px] text-slate-500">{pMeta.label}</span>
      </div>
    </div>
  );
}
