import {
  Film,
  HardDrive,
  PauseCircle,
  PlayCircle,
  Radio,
  Settings,
  Shield,
} from "lucide-react";
import { formatBytes } from "../lib/format";
import type { EngineStatus } from "../types";

export type NavTab = "channels" | "library" | "settings";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  recordingCount: number;
  channelCount: number;
  recordingLibraryCount: number;
  globalPaused: boolean;
  onToggleGlobalPause: () => void;
  engineStatus: EngineStatus;
  discreetMode: boolean;
}

export function Sidebar({
  activeTab,
  onSelectTab,
  recordingCount,
  channelCount,
  recordingLibraryCount,
  globalPaused,
  onToggleGlobalPause,
  engineStatus,
  discreetMode,
}: SidebarProps) {
  const navItems: {
    id: NavTab;
    label: string;
    icon: typeof Radio;
    badge?: string;
  }[] = [
    {
      id: "channels",
      label: "Theo dõi",
      icon: Radio,
      badge: `${channelCount}`,
    },
    {
      id: "library",
      label: "Thư viện",
      icon: Film,
      badge: recordingLibraryCount > 0 ? `${recordingLibraryCount}` : undefined,
    },
    {
      id: "settings",
      label: "Cài đặt",
      icon: Settings,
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

  return (
    <aside className="w-60 shrink-0 bg-slate-900/80 border-r border-slate-800/90 flex flex-col justify-between p-4 select-none">
      <div>
        <div className="flex items-center gap-2.5 px-2 py-2 mb-6">
          <div className="w-8 h-8 rounded-lg bg-teal-500/15 border border-teal-500/40 flex items-center justify-center">
            <div className="w-3.5 h-3.5 rounded-full border-2 border-teal-400 flex items-center justify-center">
              <div className="w-1.5 h-1.5 rounded-full bg-teal-400" />
            </div>
          </div>
          <div>
            <div className="text-sm font-semibold tracking-tight text-slate-100">
              StreamVault
            </div>
            <div className="text-[11px] text-slate-400 flex items-center gap-1">
              {discreetMode ? (
                <>
                  <Shield className="w-3 h-3 text-teal-400" />
                  <span>Chế độ kín đáo</span>
                </>
              ) : (
                <span>Chạy ngầm System Tray</span>
              )}
            </div>
          </div>
        </div>

        <nav className="space-y-1">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = activeTab === item.id;
            return (
              <button
                key={item.id}
                onClick={() => onSelectTab(item.id)}
                className={`w-full flex items-center justify-between px-3 py-2.5 rounded-lg text-sm font-medium transition-colors cursor-pointer ${
                  active
                    ? "bg-teal-500/15 text-teal-300 border border-teal-500/30"
                    : "text-slate-300 hover:bg-slate-800/70 hover:text-slate-100 border border-transparent"
                }`}
              >
                <span className="flex items-center gap-2.5">
                  <Icon className="w-4 h-4" />
                  <span>{item.label}</span>
                </span>
                {item.badge !== undefined && (
                  <span
                    className={`text-xs px-1.5 py-0.5 rounded-md ${
                      active
                        ? "bg-teal-500/20 text-teal-200"
                        : "bg-slate-800 text-slate-400"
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

      <div className="space-y-3 pt-4 border-t border-slate-800/80">
        <div className="rounded-lg bg-slate-950/70 border border-slate-800 p-3 space-y-2.5">
          <div className="flex items-center justify-between text-xs">
            <span className="text-slate-400">Đang ghi hình</span>
            <span
              className={`font-mono font-semibold ${
                recordingCount > 0 ? "text-red-400" : "text-slate-300"
              }`}
            >
              {recordingCount} kênh
            </span>
          </div>

          <button
            onClick={onToggleGlobalPause}
            className={`w-full flex items-center justify-center gap-1.5 px-2.5 py-1.5 rounded-md text-xs font-medium transition-colors cursor-pointer ${
              globalPaused
                ? "bg-amber-500/15 text-amber-300 border border-amber-500/30 hover:bg-amber-500/25"
                : "bg-slate-800 text-slate-200 hover:bg-slate-700 border border-slate-700"
            }`}
          >
            {globalPaused ? (
              <>
                <PlayCircle className="w-3.5 h-3.5" />
                <span>Tiếp tục quét tự động</span>
              </>
            ) : (
              <>
                <PauseCircle className="w-3.5 h-3.5" />
                <span>Tạm dừng quét tất cả</span>
              </>
            )}
          </button>
        </div>

        <div className="rounded-lg bg-slate-950/70 border border-slate-800 p-3 space-y-1.5">
          <div className="flex items-center justify-between text-xs text-slate-400">
            <span className="flex items-center gap-1.5">
              <HardDrive className="w-3.5 h-3.5 text-slate-400" />
              <span>Ổ đĩa trống</span>
            </span>
            <span className="font-mono text-slate-200">
              {formatBytes(engineStatus.diskFreeBytes)}
            </span>
          </div>
          <div className="w-full h-1.5 bg-slate-800 rounded-full overflow-hidden">
            <div
              className="h-full bg-teal-500/70 rounded-full transition-all"
              style={{ width: `${diskPercent}%` }}
            />
          </div>
        </div>
      </div>
    </aside>
  );
}
