import {
  BellRing,
  Download,
  Film,
  HardDrive,
  PauseCircle,
  PlayCircle,
  Radio,
  Scissors,
  ScrollText,
  Settings,
  Shield,
  StickyNote,
} from "lucide-react";
import { formatBytes } from "../lib/format";
import type { EngineStatus } from "../types";

export type NavTab = "channels" | "library" | "editor" | "logs" | "settings";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  recordingCount: number;
  pendingApprovalCount: number;
  onClickPending?: () => void;
  channelCount: number;
  recordingLibraryCount: number;
  exportQueueCount?: number;
  unreadLogErrorCount?: number;
  notesCount?: number;
  onOpenNotes?: () => void;
  globalPaused: boolean;
  onToggleGlobalPause: () => void;
  engineStatus: EngineStatus;
  maxFolderSizeGb: number;
  discreetMode: boolean;
  availableUpdateVersion?: string | null;
  onOpenUpdateModal?: () => void;
}

export function Sidebar({
  activeTab,
  onSelectTab,
  recordingCount,
  pendingApprovalCount,
  onClickPending,
  channelCount,
  recordingLibraryCount,
  exportQueueCount = 0,
  unreadLogErrorCount = 0,
  notesCount = 0,
  onOpenNotes,
  globalPaused,
  onToggleGlobalPause,
  engineStatus,
  maxFolderSizeGb,
  discreetMode,
  availableUpdateVersion,
  onOpenUpdateModal,
}: SidebarProps) {
  const navItems: {
    id: NavTab;
    label: string;
    icon: typeof Radio;
    badge?: string;
    liveDot?: boolean;
    liveDotTitle?: string;
    liveDotTone?: "rose" | "teal";
  }[] = [
    {
      id: "channels",
      label: "Theo dõi",
      icon: Radio,
      badge: `${channelCount}`,
      liveDot: recordingCount > 0,
      liveDotTitle: "Đang có kênh ghi hình",
      liveDotTone: "rose",
    },
    {
      id: "library",
      label: "Thư viện",
      icon: Film,
      badge: recordingLibraryCount > 0 ? `${recordingLibraryCount}` : undefined,
    },
    {
      id: "editor",
      label: "Chỉnh sửa",
      icon: Scissors,
      badge: exportQueueCount > 0 ? `${exportQueueCount}` : undefined,
      liveDot: exportQueueCount > 0,
      liveDotTitle: "Đang xuất video trong hàng đợi",
      liveDotTone: "teal",
    },
    {
      id: "logs",
      label: "Nhật ký",
      icon: ScrollText,
      badge:
        unreadLogErrorCount > 0
          ? unreadLogErrorCount > 99
            ? "99+"
            : `${unreadLogErrorCount}`
          : undefined,
      liveDot: unreadLogErrorCount > 0,
      liveDotTitle: "Có lỗi mới trong nhật ký hoạt động",
      liveDotTone: "rose",
    },
    {
      id: "settings",
      label: "Cài đặt",
      icon: Settings,
      badge: availableUpdateVersion ? "Mới" : undefined,
    },
  ];

  const diskPercent =
    engineStatus.diskTotalBytes > 0
      ? Math.min(
          100,
          Math.max(
            0,
            ((engineStatus.diskTotalBytes - engineStatus.diskFreeBytes) /
              engineStatus.diskTotalBytes) *
              100
          )
        )
      : 0;

  const maxFolderBytes =
    maxFolderSizeGb > 0 ? maxFolderSizeGb * 1024 * 1024 * 1024 : 0;
  const folderOverLimit =
    maxFolderBytes > 0 && engineStatus.saveDirUsedBytes > maxFolderBytes;
  const folderPercent =
    maxFolderBytes > 0
      ? Math.min(
          100,
          Math.max(0, (engineStatus.saveDirUsedBytes / maxFolderBytes) * 100)
        )
      : 0;
  const folderNearLimit = !folderOverLimit && folderPercent >= 85;

  return (
    <aside className="w-[248px] shrink-0 bg-[#0D1017] border-r border-white/[0.07] flex flex-col justify-between p-3.5 select-none">
      <div>
        <div className="flex items-center gap-3 px-2 py-2.5 mb-5">
          <div
            className={`relative w-9 h-9 rounded-xl flex items-center justify-center border transition-colors ${
              recordingCount > 0
                ? "bg-gradient-to-br from-rose-500/20 to-teal-500/15 border-rose-500/40 shadow-[0_0_16px_rgba(244,63,94,0.2)]"
                : "bg-gradient-to-br from-teal-500/20 to-cyan-500/10 border-teal-500/30 shadow-[0_0_14px_rgba(20,184,166,0.14)]"
            }`}
          >
            <svg
              viewBox="0 0 24 24"
              className="w-5 h-5"
              fill="none"
              aria-hidden="true"
            >
              <circle
                cx="12"
                cy="12"
                r="8.5"
                stroke={recordingCount > 0 ? "#FB7185" : "#2DD4BF"}
                strokeWidth="1.75"
                strokeOpacity="0.85"
              />
              <circle
                cx="12"
                cy="12"
                r="4"
                fill={recordingCount > 0 ? "#F43F5E" : "#14B8A6"}
              />
            </svg>
            {recordingCount > 0 && (
              <span className="absolute -top-0.5 -right-0.5 flex h-2.5 w-2.5">
                <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-rose-400 opacity-75" />
                <span className="relative inline-flex rounded-full h-2.5 w-2.5 bg-rose-500 ring-2 ring-[#0D1017]" />
              </span>
            )}
          </div>

          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <span className="text-[15px] font-semibold tracking-tight text-zinc-100">
                StreamVault
              </span>
            </div>
            <div className="text-[11px] text-zinc-400 flex items-center gap-1 mt-0.5">
              {discreetMode ? (
                <>
                  <Shield className="w-3 h-3 text-teal-400 shrink-0" />
                  <span className="truncate text-teal-300/90">Chế độ kín đáo</span>
                </>
              ) : (
                <span className="truncate">Broadcast Recorder</span>
              )}
            </div>
          </div>
        </div>

        <div className="px-2.5 mb-2 text-[10px] font-semibold uppercase tracking-[0.12em] text-zinc-500">
          Không gian làm việc
        </div>

        <nav className="space-y-1" aria-label="Điều hướng chính">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = activeTab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                aria-current={active ? "page" : undefined}
                onClick={() => onSelectTab(item.id)}
                className={`group relative w-full flex items-center justify-between px-3 py-2.5 rounded-lg text-[13px] font-medium transition-all duration-150 cursor-pointer ${
                  active
                    ? "bg-white/[0.07] text-zinc-50 border border-white/[0.09] shadow-[inset_0_1px_0_rgba(255,255,255,0.06)]"
                    : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-100 border border-transparent"
                }`}
              >
                {active && (
                  <span
                    aria-hidden="true"
                    className="absolute left-0 top-2 bottom-2 w-[3px] rounded-r-full bg-teal-400 shadow-[0_0_8px_rgba(45,212,191,0.65)]"
                  />
                )}
                <span className="flex items-center gap-2.5">
                  <Icon
                    className={`w-4 h-4 transition-colors ${
                      active
                        ? "text-teal-400"
                        : "text-zinc-500 group-hover:text-zinc-300"
                    }`}
                  />
                  <span>{item.label}</span>
                  {item.liveDot && (
                    <span
                      title={item.liveDotTitle ?? "Đang hoạt động"}
                      className={`w-1.5 h-1.5 rounded-full animate-pulse ${
                        item.liveDotTone === "teal" ? "bg-teal-400" : "bg-rose-500"
                      }`}
                    />
                  )}
                </span>
                {item.badge !== undefined && (
                  <span
                    className={`text-[11px] font-mono tabular-nums px-1.5 py-0.5 rounded-md ${
                      item.id === "logs" && !active && unreadLogErrorCount > 0
                        ? "bg-rose-500/20 text-rose-300 border border-rose-500/35"
                        : active
                        ? "bg-teal-500/15 text-teal-300 border border-teal-500/25"
                        : "bg-white/[0.05] text-zinc-400"
                    }`}
                  >
                    {item.badge}
                  </span>
                )}
              </button>
            );
          })}
        </nav>
      </div>

      <div className="space-y-2.5 pt-3.5 border-t border-white/[0.06]">
        {onOpenNotes && (
          <button
            type="button"
            onClick={onOpenNotes}
            title="Mở nhanh Ghi chú & Ý tưởng (Ctrl+Shift+N)"
            className="w-full flex items-center justify-between gap-2 px-3 py-2 rounded-xl bg-white/[0.04] hover:bg-teal-500/12 border border-white/[0.07] hover:border-teal-500/35 text-zinc-200 hover:text-teal-100 transition-colors cursor-pointer"
          >
            <span className="flex items-center gap-2 text-xs font-medium min-w-0">
              <StickyNote className="w-3.5 h-3.5 text-teal-400 shrink-0" />
              <span className="truncate">Ghi chú nhanh</span>
            </span>
            <span className="flex items-center gap-1.5 shrink-0">
              {notesCount > 0 && (
                <span className="text-[10px] font-mono tabular-nums px-1.5 py-0.5 rounded bg-white/[0.06] text-zinc-300">
                  {notesCount}
                </span>
              )}
              <span className="text-[9px] font-mono text-zinc-500 hidden sm:inline">
                Ctrl+Shift+N
              </span>
            </span>
          </button>
        )}

        {availableUpdateVersion && onOpenUpdateModal && (
          <button
            type="button"
            onClick={onOpenUpdateModal}
            className="w-full flex items-center justify-between gap-2 px-3 py-2 rounded-xl bg-teal-500/12 hover:bg-teal-500/20 border border-teal-500/30 text-teal-200 transition-colors cursor-pointer"
          >
            <span className="flex items-center gap-2 text-xs font-medium min-w-0">
              <Download className="w-3.5 h-3.5 text-teal-400 shrink-0" />
              <span className="truncate">Cập nhật v{availableUpdateVersion}</span>
            </span>
            <span className="w-2 h-2 rounded-full bg-teal-400 animate-pulse shrink-0" />
          </button>
        )}

        <div className="rounded-xl bg-[#0A0D13] border border-white/[0.07] p-3 space-y-2.5">
          <div className="flex items-center justify-between text-xs">
            <span className="text-zinc-400 flex items-center gap-1.5">
              <span
                className={`w-2 h-2 rounded-full ${
                  recordingCount > 0
                    ? "bg-rose-500 animate-pulse shadow-[0_0_8px_rgba(244,63,94,0.8)]"
                    : globalPaused
                    ? "bg-amber-400"
                    : "bg-emerald-400/80"
                }`}
              />
              <span>Đang ghi hình</span>
            </span>
            <span
              className={`font-mono tabular-nums font-semibold ${
                recordingCount > 0 ? "text-rose-400" : "text-zinc-200"
              }`}
            >
              {recordingCount} kênh
            </span>
          </div>

          {pendingApprovalCount > 0 && (
            <button
              type="button"
              onClick={onClickPending}
              className="w-full flex items-center justify-between text-xs px-2.5 py-1.5 rounded-lg bg-amber-500/12 border border-amber-500/30 text-amber-200 hover:bg-amber-500/20 transition-colors cursor-pointer"
            >
              <span className="flex items-center gap-1.5 font-medium">
                <BellRing className="w-3.5 h-3.5 text-amber-400" />
                <span>Chờ duyệt</span>
              </span>
              <span className="font-mono tabular-nums font-semibold">
                {pendingApprovalCount}
              </span>
            </button>
          )}

          <button
            type="button"
            onClick={onToggleGlobalPause}
            className={`w-full flex items-center justify-center gap-1.5 px-2.5 py-2 rounded-lg text-xs font-medium transition-colors cursor-pointer ${
              globalPaused
                ? "bg-amber-500/15 text-amber-200 border border-amber-500/35 hover:bg-amber-500/25"
                : "bg-white/[0.05] text-zinc-200 hover:bg-white/[0.09] border border-white/[0.08]"
            }`}
          >
            {globalPaused ? (
              <>
                <PlayCircle className="w-3.5 h-3.5 text-amber-300" />
                <span>Tiếp tục quét</span>
              </>
            ) : (
              <>
                <PauseCircle className="w-3.5 h-3.5 text-zinc-400" />
                <span>Tạm dừng quét</span>
              </>
            )}
          </button>
        </div>

        <div className="rounded-xl bg-[#0A0D13] border border-white/[0.07] p-3 space-y-2.5">
          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-[11px]">
              <span className="flex items-center gap-1.5 text-zinc-400">
                <HardDrive className="w-3.5 h-3.5 text-zinc-500" />
                <span>Ổ đĩa trống</span>
              </span>
              <span className="font-mono tabular-nums text-zinc-200 font-medium">
                {formatBytes(engineStatus.diskFreeBytes)}
              </span>
            </div>
            <div className="w-full h-1.5 bg-white/[0.06] rounded-full overflow-hidden">
              <div
                className={`h-full rounded-full transition-all duration-300 ${
                  diskPercent > 90
                    ? "bg-rose-500"
                    : diskPercent > 75
                    ? "bg-amber-400"
                    : "bg-teal-400/80"
                }`}
                style={{ width: `${diskPercent}%` }}
              />
            </div>
          </div>

          <div className="pt-2 border-t border-white/[0.06] space-y-1.5">
            <div className="flex items-center justify-between text-[11px] gap-2">
              <span className="text-zinc-400 whitespace-nowrap">Thư mục</span>
              <span
                className={`font-mono tabular-nums font-medium whitespace-nowrap ${
                  folderOverLimit
                    ? "text-rose-400"
                    : folderNearLimit
                    ? "text-amber-300"
                    : "text-zinc-200"
                }`}
              >
                {maxFolderSizeGb > 0
                  ? `${formatBytes(engineStatus.saveDirUsedBytes)} / ${maxFolderSizeGb} GB`
                  : formatBytes(engineStatus.saveDirUsedBytes)}
              </span>
            </div>
            {maxFolderSizeGb > 0 && (
              <div className="w-full h-1.5 bg-white/[0.06] rounded-full overflow-hidden">
                <div
                  className={`h-full rounded-full transition-all duration-300 ${
                    folderOverLimit
                      ? "bg-rose-500"
                      : folderNearLimit
                      ? "bg-amber-400"
                      : "bg-teal-400/80"
                  }`}
                  style={{ width: `${folderPercent}%` }}
                />
              </div>
            )}
          </div>

          <div className="pt-2 border-t border-white/[0.06] flex items-center justify-between text-[10px] text-zinc-500 font-mono">
            <span className="flex items-center gap-1" title="Trạng thái FFmpeg">
              <span
                className={`w-1.5 h-1.5 rounded-full ${
                  engineStatus.ffmpegAvailable ? "bg-emerald-400" : "bg-rose-500"
                }`}
              />
              <span>FFmpeg</span>
            </span>
            <span className="flex items-center gap-1" title="Trạng thái yt-dlp">
              <span
                className={`w-1.5 h-1.5 rounded-full ${
                  engineStatus.ytdlpAvailable ? "bg-emerald-400" : "bg-rose-500"
                }`}
              />
              <span>yt-dlp</span>
            </span>
            <span
              className="flex items-center gap-1"
              title="Trạng thái Streamlink (tùy chọn)"
            >
              <span
                className={`w-1.5 h-1.5 rounded-full ${
                  engineStatus.streamlinkAvailable
                    ? "bg-emerald-400"
                    : "bg-zinc-600"
                }`}
              />
              <span>SL</span>
            </span>
          </div>
        </div>
      </div>
    </aside>
  );
}
