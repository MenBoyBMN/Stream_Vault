import { useEffect, useState } from "react";
import { Package } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { api } from "../lib/api";
import { formatBytes } from "../lib/format";
import type { EngineStatus, SystemPerfMetrics } from "../types";
import {
  getDesignStyleName,
  type DesignStyle,
} from "../hooks/useTheme";
import {
  SvBellIcon,
  SvDiskIcon,
  SvEditorIcon,
  SvImportIcon,
  SvLogoIcon,
  SvLogsIcon,
  SvMoonIcon,
  SvNotesIcon,
  SvPauseIcon,
  SvPlayIcon,
  SvRadarIcon,
  SvSettingsIcon,
  SvShieldIcon,
  SvSunIcon,
  SvVaultIcon,
} from "./icons/StreamVaultIcons";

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
  cloudUploadActiveCount?: number;
  cloudUploadTotalCount?: number;
  onOpenCloudQueue?: () => void;
  vodDownloadActiveCount?: number;
  vodDownloadTotalCount?: number;
  onOpenVodModal?: () => void;
  globalPaused: boolean;
  onToggleGlobalPause: () => void;
  engineStatus: EngineStatus;
  systemPerf?: SystemPerfMetrics | null;
  maxFolderSizeGb: number;
  minFreeDiskGb?: number;
  scratchMinFreeGb?: number;
  onOpenStorageSettings?: () => void;
  discreetMode: boolean;
  availableUpdateVersion?: string | null;
  onOpenUpdateModal?: () => void;
  designStyle?: DesignStyle;
  isDark?: boolean;
  onToggleTheme?: () => void;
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
  cloudUploadActiveCount = 0,
  cloudUploadTotalCount = 0,
  onOpenCloudQueue,
  vodDownloadActiveCount = 0,
  vodDownloadTotalCount = 0,
  onOpenVodModal,
  globalPaused,
  onToggleGlobalPause,
  engineStatus,
  systemPerf: systemPerfProp,
  maxFolderSizeGb,
  minFreeDiskGb = 5,
  scratchMinFreeGb = 15,
  onOpenStorageSettings,
  discreetMode,
  availableUpdateVersion,
  onOpenUpdateModal,
  designStyle = "glass",
  isDark = true,
  onToggleTheme,
}: SidebarProps) {
  const [polledPerf, setPolledPerf] = useState<SystemPerfMetrics | null>(null);
  const systemPerf = systemPerfProp !== undefined ? systemPerfProp : polledPerf;

  useEffect(() => {
    if (systemPerfProp !== undefined) return;
    let active = true;
    const pollPerf = () => {
      if (document.visibilityState !== "visible") return;
      api
        .getSystemPerfMetrics()
        .then((metrics) => {
          if (active) setPolledPerf(metrics);
        })
        .catch(() => {});
    };
    pollPerf();
    const timer = window.setInterval(pollPerf, 2500);
    const onVisibility = () => {
      if (document.visibilityState === "visible") {
        pollPerf();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      active = false;
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [systemPerfProp]);

  const styleLabel = getDesignStyleName(designStyle);

  const navItems: {
    id: NavTab;
    label: string;
    icon: typeof SvRadarIcon;
    badge?: string;
    liveDot?: boolean;
    liveDotTitle?: string;
    liveDotTone?: "rec" | "accent";
  }[] = [
    {
      id: "channels",
      label: "Theo dõi",
      icon: SvRadarIcon,
      badge: `${recordingCount}`,
      liveDot: recordingCount > 0,
      liveDotTitle: "Đang có kênh ghi hình",
      liveDotTone: "rec",
    },
    {
      id: "library",
      label: "Thư viện",
      icon: SvVaultIcon,
      badge: recordingLibraryCount > 0 ? `${recordingLibraryCount}` : undefined,
    },
    {
      id: "editor",
      label: "Chỉnh sửa",
      icon: SvEditorIcon,
      badge: exportQueueCount > 0 ? `${exportQueueCount}` : undefined,
      liveDot: exportQueueCount > 0,
      liveDotTitle: "Đang xuất video trong hàng đợi",
      liveDotTone: "accent",
    },
    {
      id: "logs",
      label: "Nhật ký",
      icon: SvLogsIcon,
      badge:
        unreadLogErrorCount > 0
          ? unreadLogErrorCount > 99
            ? "99+"
            : `${unreadLogErrorCount}`
          : undefined,
      liveDot: unreadLogErrorCount > 0,
      liveDotTitle: "Có lỗi mới trong nhật ký hoạt động",
      liveDotTone: "rec",
    },
    {
      id: "settings",
      label: "Cài đặt",
      icon: SvSettingsIcon,
      badge: availableUpdateVersion ? "Mới" : undefined,
    },
  ];

  const GIB = 1024 * 1024 * 1024;
  const maxFolderBytes = maxFolderSizeGb > 0 ? maxFolderSizeGb * GIB : 0;
  const minFreeDiskBytes = minFreeDiskGb > 0 ? minFreeDiskGb * GIB : 0;
  const usedBytes = Math.max(0, engineStatus.saveDirUsedBytes);
  const diskFreeBytes = Math.max(0, engineStatus.diskFreeBytes);
  const diskTotalBytes = Math.max(0, engineStatus.diskTotalBytes);
  const diskUsedBytes = Math.max(0, diskTotalBytes - diskFreeBytes);

  const hasFolderLimit = maxFolderBytes > 0;
  const rawPercent = hasFolderLimit
    ? (usedBytes / maxFolderBytes) * 100
    : diskTotalBytes > 0
    ? (diskUsedBytes / diskTotalBytes) * 100
    : 0;
  const percentLabel =
    rawPercent > 0 && rawPercent < 1 ? "<1%" : `${Math.round(rawPercent)}%`;
  const clampedBarPercent =
    rawPercent <= 0 ? 0 : Math.min(100, Math.max(2, rawPercent));

  const folderOverLimit = hasFolderLimit && usedBytes > maxFolderBytes;
  const diskBelowSafe = minFreeDiskBytes > 0 && diskFreeBytes < minFreeDiskBytes;
  const scratchActive = Boolean(engineStatus.scratchDirActive);
  const scratchFreeBytes = Math.max(0, engineStatus.scratchDiskFreeBytes ?? 0);
  const scratchLowSpace =
    scratchActive &&
    scratchMinFreeGb > 0 &&
    scratchFreeBytes > 0 &&
    scratchFreeBytes < scratchMinFreeGb * GIB;
  const scratchCriticalSpace =
    scratchActive && scratchFreeBytes > 0 && scratchFreeBytes < 8 * GIB;

  const storageTone: "normal" | "warn" | "danger" =
    folderOverLimit || diskBelowSafe || rawPercent >= 95
      ? "danger"
      : rawPercent >= 75
      ? "warn"
      : "normal";

  const barColor =
    storageTone === "danger"
      ? "var(--sv-rec)"
      : storageTone === "warn"
      ? "var(--sv-pend)"
      : "var(--sv-accent)";

  const primaryTextClass =
    storageTone === "danger"
      ? "text-[var(--sv-rec)]"
      : storageTone === "warn"
      ? "text-[var(--sv-pend)]"
      : "text-[var(--sv-ink)]";

  const percentTextClass =
    storageTone === "danger"
      ? "text-[var(--sv-rec)] font-semibold"
      : storageTone === "warn"
      ? "text-[var(--sv-pend)] font-semibold"
      : "text-[var(--sv-ink-3)]";

  const quotaLabel = hasFolderLimit ? formatBytes(maxFolderBytes) : "∞";
  const folderFreeBytes = hasFolderLimit
    ? Math.max(0, maxFolderBytes - usedBytes)
    : 0;
  const formatCompactBytes = (bytes: number): string => {
    if (!bytes || bytes <= 0) return "0 B";
    const units = ["B", "KB", "MB", "GB", "TB"];
    let val = bytes;
    let idx = 0;
    while (val >= 1024 && idx < units.length - 1) {
      val /= 1024;
      idx++;
    }
    const decimals = val >= 100 || idx === 0 || Number.isInteger(val) ? 0 : 1;
    return `${val.toFixed(decimals)} ${units[idx]}`;
  };
  const rightMetaLabel = hasFolderLimit
    ? percentLabel
    : diskTotalBytes > 0
    ? `Ổ đĩa ${percentLabel}`
    : "Không giới hạn";

  const storageTooltip = hasFolderLimit
    ? [
        `Kho video đã lưu: ${formatBytes(usedBytes)} / ${formatBytes(maxFolderBytes)} (${percentLabel})`,
        folderOverLimit
          ? `Đã vượt hạn mức ${formatBytes(usedBytes - maxFolderBytes)}`
          : `Còn khả dụng trong kho: ${formatBytes(folderFreeBytes)}`,
        `Ổ đĩa còn trống: ${formatBytes(diskFreeBytes)}${
          diskTotalBytes > 0 ? ` / ${formatBytes(diskTotalBytes)}` : ""
        }`,
        diskBelowSafe
          ? `Cảnh báo: Dưới ngưỡng dừng an toàn (${minFreeDiskGb} GB)`
          : null,
        onOpenStorageSettings ? "Bấm để mở Cài đặt → Ghi hình & Lưu trữ" : null,
      ]
        .filter(Boolean)
        .join("\n")
    : [
        `Kho video đã lưu: ${formatBytes(usedBytes)} (không giới hạn thư mục)`,
        diskTotalBytes > 0
          ? `Ổ đĩa đã dùng: ${formatBytes(diskUsedBytes)} / ${formatBytes(diskTotalBytes)} (${percentLabel})`
          : null,
        `Ổ đĩa còn trống: ${formatBytes(diskFreeBytes)}`,
        diskBelowSafe
          ? `Cảnh báo: Dưới ngưỡng dừng an toàn (${minFreeDiskGb} GB)`
          : null,
        onOpenStorageSettings ? "Bấm để mở Cài đặt → Ghi hình & Lưu trữ" : null,
      ]
        .filter(Boolean)
        .join("\n");

  const formatCompactSpeed = (bps: number): string => {
    if (!bps || bps <= 0) return "0 KB/s";
    const mbps = bps / (1024 * 1024);
    if (mbps >= 1) {
      return `${mbps >= 100 ? mbps.toFixed(0) : mbps.toFixed(1)} MB/s`;
    }
    return `${Math.max(1, Math.round(bps / 1024))} KB/s`;
  };

  const perfColor = (pct: number | null | undefined): string => {
    if (pct === null || pct === undefined || Number.isNaN(pct)) {
      return "var(--sv-ink-3)";
    }
    if (pct >= 90) return "var(--sv-rec)";
    if (pct >= 70) return "var(--sv-pend)";
    return "var(--sv-accent)";
  };

  const perfTextClass = (pct: number | null | undefined): string => {
    if (pct === null || pct === undefined || Number.isNaN(pct)) {
      return "text-[var(--sv-ink-3)]";
    }
    if (pct >= 90) return "text-[var(--sv-rec)]";
    if (pct >= 70) return "text-[var(--sv-pend)]";
    return "text-[var(--sv-ink-2)]";
  };

  const perfTooltip = systemPerf
    ? [
        `CPU: ${Math.round(systemPerf.cpuPercent)}%`,
        `VGA (GPU): ${
          systemPerf.gpuPercent !== null && systemPerf.gpuPercent !== undefined
            ? `${Math.round(systemPerf.gpuPercent)}%`
            : "Không đọc được"
        }`,
        ...(systemPerf.saveDiskPercent !== null &&
        systemPerf.saveDiskPercent !== undefined &&
        systemPerf.scratchDiskPercent !== null &&
        systemPerf.scratchDiskPercent !== undefined &&
        systemPerf.scratchDriveLabel
          ? [
              `Ổ lưu (${systemPerf.saveDriveLabel ?? "HDD"}): ${Math.round(
                systemPerf.saveDiskPercent
              )}%`,
              `Ổ tạm SSD (${systemPerf.scratchDriveLabel}): ${Math.round(
                systemPerf.scratchDiskPercent
              )}%${
                scratchActive
                  ? ` (trống ${formatCompactBytes(scratchFreeBytes)})`
                  : ""
              }`,
            ]
          : [
              `Disk (${systemPerf.saveDriveLabel ?? "HDD/SSD"}): ${
                systemPerf.diskPercent !== null &&
                systemPerf.diskPercent !== undefined
                  ? `${Math.round(systemPerf.diskPercent)}%`
                  : "Không đọc được"
              }${
                scratchActive
                  ? ` · SSD trống ${formatCompactBytes(scratchFreeBytes)}`
                  : ""
              }`,
            ]),
        `Internet: ${
          systemPerf.netPercent > 0 && systemPerf.netPercent < 1
            ? "<1%"
            : `${Math.round(systemPerf.netPercent)}%`
        } (↓ ${formatCompactSpeed(systemPerf.netRxBps)} · ↑ ${formatCompactSpeed(
          systemPerf.netTxBps
        )}${systemPerf.netCapMbps ? ` / gói ${systemPerf.netCapMbps} Mbps` : ""})`,
        `RAM: ${Math.round(systemPerf.ramPercent)}% (${formatCompactBytes(
          systemPerf.ramUsedBytes
        )} / ${formatCompactBytes(systemPerf.ramTotalBytes)})`,
      ].join("\n")
    : undefined;

  // Keep channelCount referenced cleanly in case callers pass it for accessibility/layout
  void channelCount;

  const storageSummaryContent = (
    <>
      {/* Tier 1: Video Storage Quota (Box / Warehouse icon) */}
      <div className="space-y-1.5">
        <div className="flex items-center justify-between gap-2 min-w-0">
          <span className="flex items-center gap-1.5 min-w-0">
            <Package
              aria-hidden="true"
              className={`w-3.5 h-3.5 shrink-0 transition-colors ${
                storageTone === "danger"
                  ? "text-[var(--sv-rec)]"
                  : storageTone === "warn"
                  ? "text-[var(--sv-pend)]"
                  : "text-[var(--sv-accent)]"
              }`}
            />
            <span className="text-[11px] font-semibold text-[var(--sv-ink-2)] truncate">
              Kho video
            </span>
          </span>
          <span
            className={`shrink-0 font-num tabular-nums text-[10.5px] font-semibold ${
              storageTone === "normal"
                ? "text-[var(--sv-accent)]"
                : percentTextClass
            }`}
          >
            {rightMetaLabel}
          </span>
        </div>

        <div
          role="progressbar"
          aria-label={
            hasFolderLimit
              ? "Mức dung lượng thư mục đã dùng"
              : "Mức dung lượng ổ đĩa đã dùng"
          }
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.min(100, Math.round(rawPercent))}
          className="w-full h-[4px] rounded-full overflow-hidden"
          style={{
            background: "var(--sv-track)",
            boxShadow: "inset 0 0 0 0.5px rgba(255, 255, 255, 0.06)",
          }}
        >
          <div
            className="h-full rounded-full transition-[width,background-color] duration-300 ease-out"
            style={{
              width: `${clampedBarPercent}%`,
              background: barColor,
            }}
          />
        </div>

        <div className="flex items-baseline justify-between gap-1.5 min-w-0 text-[10px] font-num tabular-nums leading-none">
          <span className={`truncate font-semibold ${primaryTextClass}`}>
            {formatBytes(usedBytes)}
            <span className="text-[var(--sv-ink-3)] font-normal">
              {" "}
              / {quotaLabel}
            </span>
          </span>
          {hasFolderLimit && (
            <span
              className={`shrink-0 ${
                folderOverLimit
                  ? "text-[var(--sv-rec)] font-semibold"
                  : "text-[var(--sv-ink-3)]"
              }`}
            >
              {folderOverLimit
                ? `Vượt ${formatCompactBytes(usedBytes - maxFolderBytes)}`
                : `Còn ${formatCompactBytes(folderFreeBytes)}`}
            </span>
          )}
        </div>
      </div>

      {/* Hairline divider separating quota vs physical disk */}
      <div className="h-px bg-[var(--sv-border)]" aria-hidden="true" />

      {/* Tier 2: Physical Disk Free Space (Hard drive icon) */}
      <div className="flex items-center justify-between gap-1.5 min-w-0 leading-none">
        <span className="flex items-center gap-1 min-w-0">
          <SvDiskIcon
            aria-hidden="true"
            className={`w-3.5 h-3.5 shrink-0 transition-colors ${
              diskBelowSafe
                ? "text-[var(--sv-rec)]"
                : "text-[var(--sv-ink-3)] group-hover:text-[var(--sv-ink-2)]"
            }`}
          />
          <span
            className={`text-[10.5px] font-semibold truncate ${
              diskBelowSafe
                ? "text-[var(--sv-rec)]"
                : "text-[var(--sv-ink-3)]"
            }`}
          >
            Ổ đĩa
          </span>
        </span>
        <span className="flex items-center gap-1 shrink-0 min-w-0">
          {scratchActive && (
            <span
              data-testid="sidebar-ssd-badge"
              title={`SSD tạm còn trống: ${formatBytes(scratchFreeBytes)} (ngưỡng ${scratchMinFreeGb} GB)`}
              className={`px-1 py-[1px] rounded text-[9px] font-num tabular-nums font-semibold leading-tight border ${
                scratchCriticalSpace
                  ? "text-[var(--sv-rec)] bg-rose-500/12 border-rose-500/30"
                  : scratchLowSpace
                  ? "text-[var(--sv-pend)] bg-amber-500/12 border-amber-500/30"
                  : "text-[var(--sv-accent)] bg-[var(--sv-accent-soft)] border-[var(--sv-accent)]/25"
              }`}
            >
              SSD: {formatCompactBytes(scratchFreeBytes)}
            </span>
          )}
          <span
            className={`shrink-0 text-[10.5px] font-num tabular-nums font-semibold whitespace-nowrap ${
              diskBelowSafe
                ? "text-[var(--sv-rec)]"
                : "text-[var(--sv-ink-2)]"
            }`}
          >
            {formatBytes(diskFreeBytes)}
          </span>
        </span>
      </div>
    </>
  );

  return (
    <aside className="w-[222px] shrink-0 rounded-[15px] sv-glass-sidebar flex flex-col justify-between p-3 select-none">
      <div>
        <div className="flex items-center gap-2.5 px-2 pt-1.5 pb-4">
          <motion.div
            whileHover={{ scale: 1.07, rotate: -5 }}
            whileTap={{ scale: 0.93 }}
            transition={{ type: "spring", stiffness: 420, damping: 20 }}
            className="w-8 h-8 rounded-[10px] flex items-center justify-center shrink-0 transition-colors cursor-pointer"
            style={{
              background:
                recordingCount > 0
                  ? "var(--sv-rec)"
                  : "linear-gradient(145deg, var(--sv-accent), var(--sv-accent-2))",
              color: "#ffffff",
              boxShadow:
                recordingCount > 0
                  ? "0 6px 18px -6px var(--sv-rec)"
                  : "var(--sv-accent-glow)",
            }}
          >
            <SvLogoIcon className="w-[18px] h-[18px]" />
          </motion.div>

          <div className="min-w-0 flex-1">
            <div className="text-[14.5px] font-bold tracking-tight text-[var(--sv-ink)] leading-tight">
              StreamVault
            </div>
            <div className="text-[10.5px] text-[var(--sv-ink-3)] flex items-center gap-1 mt-0.5 truncate">
              {discreetMode ? (
                <>
                  <SvShieldIcon className="w-3 h-3 text-[var(--sv-accent)] shrink-0" />
                  <span className="truncate text-[var(--sv-accent)] font-medium">
                    Chế độ kín đáo
                  </span>
                </>
              ) : recordingCount > 0 ? (
                <span className="text-[var(--sv-rec)] font-medium font-num tabular-nums">
                  {recordingCount} kênh đang quay
                </span>
              ) : (
                <span className="truncate">Broadcast Studio</span>
              )}
            </div>
          </div>
        </div>

        <nav className="relative flex flex-col gap-0.5" aria-label="Điều hướng chính">
          {(() => {
            const activeNavIdx = navItems.findIndex((i) => i.id === activeTab);
            return activeNavIdx >= 0 ? (
              <span
                aria-hidden="true"
                className="sv-nav-indicator"
                style={{
                  transform: `translate3d(0, ${activeNavIdx * 40}px, 0)`,
                }}
              />
            ) : null;
          })()}
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = activeTab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                aria-current={active ? "page" : undefined}
                onClick={() => onSelectTab(item.id)}
                className={`group relative z-10 w-full h-[38px] flex items-center justify-between px-3 rounded-[11px] text-[13px] transition-[color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] active:scale-[0.98] cursor-pointer ${
                  active
                    ? "text-[var(--sv-ink)] font-semibold"
                    : "text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] font-medium"
                }`}
              >
                <span className="relative z-10 flex items-center gap-2.5 min-w-0">
                  <Icon
                    className={`w-4 h-4 transition-[color,transform] duration-150 group-hover:scale-110 ${
                      active
                        ? "text-[var(--sv-accent)]"
                        : "text-[var(--sv-ink-3)] group-hover:text-[var(--sv-ink)]"
                    }`}
                  />
                  <span className="truncate transition-transform duration-150 group-hover:translate-x-0.5">
                    {item.label}
                  </span>
                  {item.liveDot && (
                    <span
                      title={item.liveDotTitle ?? "Đang hoạt động"}
                      className={
                        item.liveDotTone === "accent"
                          ? "w-1.5 h-1.5 rounded-full bg-[var(--sv-accent)] animate-pulse"
                          : "sv-rec-halo"
                      }
                    />
                  )}
                </span>

                {item.badge !== undefined && (
                  <span
                    className={`relative z-10 text-[10.5px] font-num tabular-nums px-1.5 py-[1px] rounded-full border ${
                      item.id === "channels" && recordingCount > 0
                        ? "bg-[var(--sv-rec-soft)] text-[var(--sv-rec)] border-[var(--sv-rec-line)] font-semibold"
                        : item.id === "logs" && !active && unreadLogErrorCount > 0
                        ? "bg-[var(--sv-rec-soft)] text-[var(--sv-rec)] border-[var(--sv-rec-line)]"
                        : active
                        ? "bg-[var(--sv-accent-soft)] text-[var(--sv-accent)] border-[var(--sv-accent-line)]"
                        : "bg-[var(--sv-bg-well)] text-[var(--sv-ink-3)] border-[var(--sv-border)]"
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

      <div className="space-y-2 pt-3 border-t border-[var(--sv-border)]">
        {(onOpenCloudQueue || onOpenVodModal) && (
          <div className="grid grid-cols-2 gap-1.5">
            {onOpenCloudQueue && (
              <button
                type="button"
                onClick={onOpenCloudQueue}
                title="Mở hàng đợi đẩy Google Drive"
                className={`flex items-center justify-between gap-1 px-2 py-1.5 rounded-[9px] border text-[10.5px] font-medium cursor-pointer transition-colors ${
                  cloudUploadActiveCount > 0
                    ? "bg-[var(--sv-accent-soft)] border-[var(--sv-accent-line)] text-[var(--sv-accent)]"
                    : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-2)] hover:bg-[var(--sv-glass-pill)]"
                }`}
              >
                <span className="truncate">Drive</span>
                <span className="font-num tabular-nums text-[10px]">
                  {cloudUploadActiveCount > 0
                    ? `${cloudUploadActiveCount}↻`
                    : cloudUploadTotalCount > 0
                    ? cloudUploadTotalCount
                    : "—"}
                </span>
              </button>
            )}
            {onOpenVodModal && (
              <button
                type="button"
                onClick={onOpenVodModal}
                title="Mở trình tải video lẻ / VOD"
                className={`flex items-center justify-between gap-1 px-2 py-1.5 rounded-[9px] border text-[10.5px] font-medium cursor-pointer transition-colors ${
                  vodDownloadActiveCount > 0
                    ? "bg-[var(--sv-accent-soft)] border-[var(--sv-accent-line)] text-[var(--sv-accent)]"
                    : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-2)] hover:bg-[var(--sv-glass-pill)]"
                }`}
              >
                <span className="truncate">VOD</span>
                <span className="font-num tabular-nums text-[10px]">
                  {vodDownloadActiveCount > 0
                    ? `${vodDownloadActiveCount}↓`
                    : vodDownloadTotalCount > 0
                    ? vodDownloadTotalCount
                    : "+"}
                </span>
              </button>
            )}
          </div>
        )}

        {pendingApprovalCount > 0 && (
          <button
            type="button"
            onClick={onClickPending}
            className="w-full flex items-center justify-between text-xs px-3 py-2 rounded-[10px] sv-btn-pend cursor-pointer transition-[filter,transform] duration-150 active:scale-[0.98] hover:brightness-105"
          >
            <span className="flex items-center gap-2 font-semibold">
              <SvBellIcon className="w-3.5 h-3.5 sv-icon-wiggle-hover" />
              <span>Chờ duyệt</span>
            </span>
            <span className="font-num tabular-nums font-semibold">
              {pendingApprovalCount}
            </span>
          </button>
        )}

        {availableUpdateVersion && onOpenUpdateModal && (
          <button
            type="button"
            onClick={onOpenUpdateModal}
            className="w-full flex items-center justify-between gap-2 px-3 py-2 rounded-[10px] sv-btn-active text-xs font-medium cursor-pointer"
          >
            <span className="flex items-center gap-2 min-w-0">
              <SvImportIcon className="w-3.5 h-3.5 shrink-0" />
              <span className="truncate">Cập nhật v{availableUpdateVersion}</span>
            </span>
            <span className="w-2 h-2 rounded-full bg-[var(--sv-accent)] animate-pulse shrink-0" />
          </button>
        )}

        <div className="rounded-[12px] sv-well p-1.5 space-y-1.5 text-[10.5px]">
          {onOpenStorageSettings ? (
            <button
              type="button"
              onClick={onOpenStorageSettings}
              title={storageTooltip}
              className="group block w-full text-left space-y-1.5 rounded-[8px] px-2 py-1.5 cursor-pointer transition-colors hover:bg-[var(--sv-glass-pill)] focus:outline-none focus-visible:ring-1 focus-visible:ring-[var(--sv-accent)]"
            >
              {storageSummaryContent}
            </button>
          ) : (
            <div title={storageTooltip} className="group space-y-1.5 px-2 py-1.5">
              {storageSummaryContent}
            </div>
          )}

          {systemPerf && (
            <>
              <div className="h-px bg-[var(--sv-border)] mx-1" aria-hidden="true" />
              <div
                title={perfTooltip}
                aria-label="Hiệu năng máy tính"
                className="px-2 py-1 space-y-1.5"
              >
                <div className="grid grid-cols-2 gap-x-2.5 gap-y-1.5">
                  {(
                    [
                      {
                        label: "CPU",
                        value: systemPerf.cpuPercent,
                        text: `${Math.round(systemPerf.cpuPercent)}%`,
                      },
                      {
                        label: "VGA",
                        value: systemPerf.gpuPercent,
                        text:
                          systemPerf.gpuPercent !== null &&
                          systemPerf.gpuPercent !== undefined
                            ? `${Math.round(systemPerf.gpuPercent)}%`
                            : "—",
                      },
                      {
                        label: "Disk",
                        value: systemPerf.diskPercent,
                        text:
                          systemPerf.diskPercent !== null &&
                          systemPerf.diskPercent !== undefined
                            ? `${Math.round(systemPerf.diskPercent)}%`
                            : "—",
                      },
                      {
                        label: "Net",
                        value: systemPerf.netPercent,
                        text:
                          systemPerf.netPercent < 1 &&
                          systemPerf.netRxBps + systemPerf.netTxBps > 0
                            ? "<1%"
                            : `${Math.round(systemPerf.netPercent)}%`,
                      },
                    ] as const
                  ).map((metric) => {
                    const widthPct =
                      metric.value === null || metric.value === undefined
                        ? 0
                        : metric.value <= 0
                        ? 0
                        : Math.min(100, Math.max(4, Math.round(metric.value)));
                    return (
                      <div key={metric.label} className="space-y-0.5 min-w-0">
                        <div className="flex items-center justify-between gap-1 text-[10px] leading-none">
                          <span className="text-[var(--sv-ink-3)] font-medium">
                            {metric.label}
                          </span>
                          <span
                            className={`font-num tabular-nums font-semibold ${perfTextClass(
                              metric.value
                            )}`}
                          >
                            {metric.text}
                          </span>
                        </div>
                        <div
                          className="w-full h-[3px] rounded-full overflow-hidden"
                          style={{ background: "var(--sv-track)" }}
                        >
                          <div
                            className="h-full rounded-full transition-[width,background-color] duration-300 ease-out"
                            style={{
                              width: `${widthPct}%`,
                              background: perfColor(metric.value),
                            }}
                          />
                        </div>
                      </div>
                    );
                  })}
                </div>

                <div className="flex items-center gap-2 leading-none pt-0.5">
                  <span className="text-[9.5px] font-medium text-[var(--sv-ink-3)] shrink-0 w-6">
                    RAM
                  </span>
                  <div
                    className="flex-1 h-[3px] rounded-full overflow-hidden"
                    style={{ background: "var(--sv-track)" }}
                  >
                    <div
                      className="h-full rounded-full transition-[width,background-color] duration-300 ease-out"
                      style={{
                        width: `${
                          systemPerf.ramPercent <= 0
                            ? 0
                            : Math.min(100, Math.max(4, Math.round(systemPerf.ramPercent)))
                        }%`,
                        background: perfColor(systemPerf.ramPercent),
                      }}
                    />
                  </div>
                  <span
                    className={`text-[10px] font-num tabular-nums font-semibold shrink-0 w-7 text-right ${perfTextClass(
                      systemPerf.ramPercent
                    )}`}
                  >
                    {Math.round(systemPerf.ramPercent)}%
                  </span>
                </div>
              </div>
            </>
          )}

          <div className="grid grid-cols-3 gap-1 pt-0.5">
            {(
              [
                {
                  label: "FF",
                  ok: engineStatus.ffmpegAvailable,
                  optional: false,
                  title: engineStatus.ffmpegAvailable
                    ? `FFmpeg sẵn sàng${
                        engineStatus.ffmpegVersion
                          ? ` (${engineStatus.ffmpegVersion})`
                          : ""
                      }`
                    : "Thiếu FFmpeg",
                },
                {
                  label: "yt-dlp",
                  ok: engineStatus.ytdlpAvailable,
                  optional: false,
                  title: engineStatus.ytdlpAvailable
                    ? `yt-dlp sẵn sàng${
                        engineStatus.ytdlpVersion
                          ? ` (${engineStatus.ytdlpVersion})`
                          : ""
                      }`
                    : "Thiếu yt-dlp",
                },
                {
                  label: "SL",
                  ok: engineStatus.streamlinkAvailable,
                  optional: true,
                  title: engineStatus.streamlinkAvailable
                    ? `Streamlink sẵn sàng${
                        engineStatus.streamlinkVersion
                          ? ` (${engineStatus.streamlinkVersion})`
                          : ""
                      }`
                    : "Streamlink chưa cài (tùy chọn)",
                },
              ] as const
            ).map((tool) => (
              <span
                key={tool.label}
                title={tool.title}
                className={`inline-flex items-center justify-center gap-1.5 h-[20px] rounded-[7px] border text-[10px] font-mono leading-none ${
                  tool.ok
                    ? "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-2)]"
                    : tool.optional
                    ? "bg-transparent border-[var(--sv-border)]/70 text-[var(--sv-ink-3)]/70"
                    : "bg-[var(--sv-rec-soft)] border-[var(--sv-rec-line)] text-[var(--sv-rec)]"
                }`}
              >
                <span
                  className="w-1.5 h-1.5 rounded-full shrink-0"
                  style={{
                    background: tool.ok
                      ? "var(--sv-ok)"
                      : tool.optional
                      ? "var(--sv-ink-3)"
                      : "var(--sv-rec)",
                    opacity: !tool.ok && tool.optional ? 0.45 : 1,
                  }}
                />
                <span>{tool.label}</span>
              </span>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-1.5">
          {onOpenNotes && (
            <button
              type="button"
              onClick={onOpenNotes}
              title="Mở nhanh Ghi chú & Ý tưởng (Ctrl+Shift+N)"
              className="sv-btn flex-1 h-[32px] px-2.5 text-xs justify-between"
            >
              <span className="flex items-center gap-1.5 min-w-0">
                <SvNotesIcon className="w-3.5 h-3.5 text-[var(--sv-accent)] shrink-0" />
                <span className="truncate">Ghi chú</span>
              </span>
              {notesCount > 0 && (
                <span className="text-[10px] font-num tabular-nums text-[var(--sv-ink-3)]">
                  {notesCount}
                </span>
              )}
            </button>
          )}

          {onToggleTheme && (
            <button
              type="button"
              onClick={onToggleTheme}
              title={
                isDark
                  ? `Đang dùng ${styleLabel} · Chuyển sang chế độ Sáng`
                  : `Đang dùng ${styleLabel} · Chuyển sang chế độ Tối`
              }
              aria-label={
                isDark
                  ? `Chuyển ${styleLabel} sang chế độ Sáng`
                  : `Chuyển ${styleLabel} sang chế độ Tối`
              }
              className="sv-btn h-[32px] w-[34px] shrink-0 p-0 overflow-hidden"
            >
              <AnimatePresence mode="wait" initial={false}>
                <motion.span
                  key={isDark ? "sun" : "moon"}
                  initial={{ rotate: -80, scale: 0.5, opacity: 0 }}
                  animate={{ rotate: 0, scale: 1, opacity: 1 }}
                  exit={{ rotate: 80, scale: 0.5, opacity: 0 }}
                  transition={{ type: "spring", stiffness: 440, damping: 24 }}
                  className="flex items-center justify-center"
                >
                  {isDark ? (
                    <SvSunIcon className="w-4 h-4 text-[var(--sv-ink-2)]" />
                  ) : (
                    <SvMoonIcon className="w-4 h-4 text-[var(--sv-ink-2)]" />
                  )}
                </motion.span>
              </AnimatePresence>
            </button>
          )}
        </div>

        <button
          type="button"
          onClick={onToggleGlobalPause}
          className={`sv-btn w-full h-[32px] text-xs ${
            globalPaused ? "sv-btn-pend" : ""
          }`}
        >
          {globalPaused ? (
            <>
              <SvPlayIcon className="w-3.5 h-3.5" />
              <span>Tiếp tục quét</span>
            </>
          ) : (
            <>
              <SvPauseIcon className="w-3.5 h-3.5 text-[var(--sv-ink-3)]" />
              <span>Tạm dừng quét</span>
            </>
          )}
        </button>
      </div>
    </aside>
  );
}
