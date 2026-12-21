import { useEffect, useRef, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  BellRing,
  Camera,
  CheckCircle2,
  Cpu,
  Download,
  FileText,
  Folder,
  Ghost,
  Globe,
  HardDrive,
  Network,
  RefreshCw,
  Save,
  Shield,
  ShieldAlert,
  Sparkles,
  Trash2,
  XCircle,
} from "lucide-react";
import type {
  AppSettings,
  CleanJunkRequest,
  EngineStatus,
  JunkScanReport,
  NetworkDiagnosticReport,
  Platform,
  PlatformConfig,
  PlatformSpec,
  RecordMode,
  ResolutionCap,
} from "../types";
import { api } from "../lib/api";
import { formatBytes, formatDateTime } from "../lib/format";
import { ToggleSwitch } from "./ui/ToggleSwitch";
import { UninstallAppModal } from "./UninstallAppModal";
import type { AppUpdaterState } from "../hooks/useAppUpdater";

interface SettingsViewProps {
  settings: AppSettings;
  engineStatus: EngineStatus;
  supportedPlatforms: PlatformSpec[];
  onSaveSettings: (s: AppSettings) => Promise<void>;
  onToggleAutoStart: (enabled: boolean) => Promise<void>;
  onRefreshEngine: () => Promise<EngineStatus | void>;
  onDownloadYtdlp: () => Promise<string>;
  onDownloadFfmpeg: () => Promise<string>;
  updater: AppUpdaterState;
}

const DEFAULT_PLAT_CFG: PlatformConfig = {
  cookiesPath: null,
  cookiesFromBrowser: null,
  proxyUrl: null,
  impersonateBrowser: false,
};

export function SettingsView({
  settings,
  engineStatus,
  supportedPlatforms,
  onSaveSettings,
  onToggleAutoStart,
  onRefreshEngine,
  onDownloadYtdlp,
  onDownloadFfmpeg,
  updater,
}: SettingsViewProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [selectedPlatform, setSelectedPlatform] =
    useState<Platform>("chaturbate");
  const [saving, setSaving] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [togglingAutoStart, setTogglingAutoStart] = useState(false);
  const [savingToggleKey, setSavingToggleKey] = useState<string | null>(null);
  const [downloadingYtdlp, setDownloadingYtdlp] = useState(false);
  const [downloadingFfmpeg, setDownloadingFfmpeg] = useState(false);
  const [checkingEngine, setCheckingEngine] = useState(false);
  const [engineScanState, setEngineScanState] = useState<
    "idle" | "scanning" | "done" | "error"
  >("idle");
  const [lastEngineScanAt, setLastEngineScanAt] = useState<string | null>(null);
  const [showCustomToolPaths, setShowCustomToolPaths] = useState(
    () =>
      Boolean(
        settings.ytdlpPathOverride ||
          settings.ffmpegPathOverride ||
          settings.streamlinkPathOverride
      )
  );
  const [savingToolOverride, setSavingToolOverride] = useState<string | null>(
    null
  );
  const [diagnosingNet, setDiagnosingNet] = useState(false);
  const [netReport, setNetReport] = useState<NetworkDiagnosticReport | null>(
    null
  );
  const [junkReport, setJunkReport] = useState<JunkScanReport | null>(null);
  const [scanningJunk, setScanningJunk] = useState(false);
  const [cleaningJunk, setCleaningJunk] = useState(false);
  const [selectedJunk, setSelectedJunk] = useState<CleanJunkRequest>({
    proxies: true,
    editorJobs: true,
    brokenSessions: true,
    orphanedAssets: true,
  });
  const [cleanFeedback, setCleanFeedback] = useState<{
    type: "ok" | "err";
    text: string;
  } | null>(null);
  const [uninstallModalOpen, setUninstallModalOpen] = useState(false);
  const [notice, setNotice] = useState<{
    type: "ok" | "err";
    text: string;
  } | null>(null);

  const lastSyncedJsonRef = useRef<string>(JSON.stringify(settings));
  const lastSettingsRef = useRef<AppSettings>(settings);
  const dirtyRef = useRef<boolean>(false);
  const engineScanTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (engineScanTimerRef.current !== null) {
        window.clearTimeout(engineScanTimerRef.current);
      }
    };
  }, []);

  const updateDraft = (updater: (prev: AppSettings) => AppSettings) => {
    dirtyRef.current = true;
    setDirty(true);
    setDraft(updater);
  };

  useEffect(() => {
    const prev = lastSettingsRef.current;
    const sameShallow =
      prev === settings ||
      (prev.saveDir === settings.saveDir &&
        prev.defaultResolution === settings.defaultResolution &&
        prev.defaultRecordMode === settings.defaultRecordMode &&
        prev.pollIntervalSecs === settings.pollIntervalSecs &&
        prev.gracePeriodSecs === settings.gracePeriodSecs &&
        prev.maxConcurrentRecordings === settings.maxConcurrentRecordings &&
        prev.minFreeDiskGb === settings.minFreeDiskGb &&
        prev.maxFolderSizeGb === settings.maxFolderSizeGb &&
        prev.autoStart === settings.autoStart &&
        prev.minimizeToTray === settings.minimizeToTray &&
        prev.globalMonitoringPaused === settings.globalMonitoringPaused &&
        prev.alertSoundEnabled === settings.alertSoundEnabled &&
        prev.alertMaskDetails === settings.alertMaskDetails &&
        prev.discreetMode === settings.discreetMode &&
        prev.ghostMode === settings.ghostMode &&
        prev.liveScreenshotEnabled === settings.liveScreenshotEnabled &&
        prev.liveScreenshotIntervalSecs === settings.liveScreenshotIntervalSecs &&
        prev.autoCleanupJunk === settings.autoCleanupJunk &&
        prev.autoCheckUpdates === settings.autoCheckUpdates &&
        prev.skippedUpdateVersion === settings.skippedUpdateVersion &&
        prev.ffmpegPathOverride === settings.ffmpegPathOverride &&
        prev.ytdlpPathOverride === settings.ytdlpPathOverride &&
        prev.streamlinkPathOverride === settings.streamlinkPathOverride &&
        prev.globalProxyUrl === settings.globalProxyUrl &&
        prev.adultProxyUrl === settings.adultProxyUrl &&
        prev.forceIpv4 === settings.forceIpv4 &&
        prev.useSystemProxy === settings.useSystemProxy &&
        Object.keys(prev.platforms).length === Object.keys(settings.platforms).length &&
        Object.keys(prev.platforms).every((k) => {
          const a = prev.platforms[k as keyof typeof prev.platforms];
          const b = settings.platforms[k as keyof typeof settings.platforms];
          return (
            a?.cookiesPath === b?.cookiesPath &&
            a?.cookiesFromBrowser === b?.cookiesFromBrowser &&
            a?.proxyUrl === b?.proxyUrl &&
            a?.impersonateBrowser === b?.impersonateBrowser
          );
        }));
    if (sameShallow) {
      lastSettingsRef.current = settings;
      return;
    }
    lastSettingsRef.current = settings;

    const nextJson = JSON.stringify(settings);
    if (nextJson === lastSyncedJsonRef.current) return;
    lastSyncedJsonRef.current = nextJson;

    if (!dirtyRef.current) {
      setDraft(settings);
    } else {
      // Preserve unsaved form edits while syncing externally mutated flags
      setDraft((prev) => ({
        ...prev,
        autoStart: settings.autoStart,
        globalMonitoringPaused: settings.globalMonitoringPaused,
        alertMaskDetails: settings.alertMaskDetails,
        alertSoundEnabled: settings.alertSoundEnabled,
        liveScreenshotEnabled: settings.liveScreenshotEnabled,
        autoCleanupJunk: settings.autoCleanupJunk,
        autoCheckUpdates: settings.autoCheckUpdates,
        skippedUpdateVersion: settings.skippedUpdateVersion,
        minimizeToTray: settings.minimizeToTray,
        discreetMode: settings.discreetMode,
        ghostMode: settings.ghostMode,
      }));
    }
  }, [settings]);

  const currentPlatCfg: PlatformConfig =
    draft.platforms[selectedPlatform] ?? DEFAULT_PLAT_CFG;

  const updatePlatCfg = (patch: Partial<PlatformConfig>) => {
    updateDraft((prev) => ({
      ...prev,
      platforms: {
        ...prev.platforms,
        [selectedPlatform]: {
          ...(prev.platforms[selectedPlatform] ?? DEFAULT_PLAT_CFG),
          ...patch,
        },
      },
    }));
  };

  const pickSaveDir = async () => {
    try {
      const selected = await openDialog({
        directory: true,
        multiple: false,
        defaultPath: draft.saveDir,
        title: "Chọn thư mục lưu video livestream",
      });
      if (typeof selected === "string") {
        updateDraft((prev) => ({ ...prev, saveDir: selected }));
      }
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    }
  };

  const pickCookiesFile = async () => {
    try {
      const selected = await openDialog({
        directory: false,
        multiple: false,
        filters: [{ name: "Cookies TXT", extensions: ["txt"] }],
        title: `Chọn file cookies.txt cho ${selectedPlatform}`,
      });
      if (typeof selected === "string") {
        updatePlatCfg({ cookiesPath: selected });
      }
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setNotice(null);
    try {
      await onSaveSettings(draft);
      lastSyncedJsonRef.current = JSON.stringify(draft);
      dirtyRef.current = false;
      setDirty(false);
      setNotice({ type: "ok", text: "Đã lưu cấu hình thành công." });
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setSaving(false);
    }
  };

  const handleImmediateToggle = async (
    key:
      | "alertMaskDetails"
      | "alertSoundEnabled"
      | "liveScreenshotEnabled"
      | "autoCleanupJunk"
      | "autoCheckUpdates"
      | "minimizeToTray"
      | "discreetMode"
      | "ghostMode",
    enabled: boolean
  ) => {
    const prevDraft = draft;
    const patch: Partial<AppSettings> =
      key === "ghostMode" && enabled
        ? { ghostMode: true, autoStart: true, minimizeToTray: true }
        : { [key]: enabled };

    setDraft((p) => ({ ...p, ...patch }));
    setSavingToggleKey(key);
    setNotice(null);

    const payload: AppSettings = dirtyRef.current
      ? { ...settings, ...patch }
      : { ...draft, ...patch };

    try {
      lastSyncedJsonRef.current = JSON.stringify(payload);
      await onSaveSettings(payload);
      if (key === "ghostMode") {
        setNotice({
          type: "ok",
          text: enabled
            ? "Đã bật Chế độ Bóng Ma: tự động ghi hình ngầm không cần duyệt và tắt toàn bộ thông báo."
            : "Đã tắt Chế độ Bóng Ma. Cài đặt xét duyệt và thông báo trước đó đã được khôi phục.",
        });
      }
    } catch (err) {
      setDraft(prevDraft);
      lastSyncedJsonRef.current = JSON.stringify(settings);
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setSavingToggleKey(null);
    }
  };

  const handleToggleAutoStart = async (enabled: boolean) => {
    const prev = draft.autoStart;
    setDraft((p) => ({ ...p, autoStart: enabled }));
    setTogglingAutoStart(true);
    setNotice(null);
    try {
      await onToggleAutoStart(enabled);
      setNotice({
        type: "ok",
        text: enabled
          ? "Đã bật khởi động ngầm cùng Windows. Khi mở máy, app sẽ chạy ẩn và chỉ hiện biểu tượng ở khay hệ thống (System Tray)."
          : "Đã tắt tự khởi động cùng Windows.",
      });
    } catch (err) {
      setDraft((p) => ({ ...p, autoStart: prev }));
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setTogglingAutoStart(false);
    }
  };

  const handleRefreshEngine = async () => {
    if (checkingEngine) return;
    if (engineScanTimerRef.current !== null) {
      window.clearTimeout(engineScanTimerRef.current);
      engineScanTimerRef.current = null;
    }
    setCheckingEngine(true);
    setEngineScanState("scanning");
    try {
      await Promise.all([
        onRefreshEngine(),
        new Promise((resolve) => window.setTimeout(resolve, 480)),
      ]);
      setLastEngineScanAt(new Date().toISOString());
      setEngineScanState("done");
      engineScanTimerRef.current = window.setTimeout(() => {
        setEngineScanState("idle");
        engineScanTimerRef.current = null;
      }, 2800);
    } catch {
      setEngineScanState("error");
    } finally {
      setCheckingEngine(false);
    }
  };

  const handleApplyToolOverride = async (
    key: "ytdlpPathOverride" | "ffmpegPathOverride" | "streamlinkPathOverride",
    nextPath: string | null
  ) => {
    const prevDraft = draft;
    const normalized = nextPath?.trim() ? nextPath.trim() : null;
    const patch = { [key]: normalized };
    setDraft((p) => ({ ...p, ...patch }));
    setSavingToolOverride(key);
    setNotice(null);

    const payload: AppSettings = dirtyRef.current
      ? { ...settings, ...patch }
      : { ...draft, ...patch };

    try {
      lastSyncedJsonRef.current = JSON.stringify(payload);
      await onSaveSettings(payload);
      setLastEngineScanAt(new Date().toISOString());
      setEngineScanState("done");
      if (engineScanTimerRef.current !== null) {
        window.clearTimeout(engineScanTimerRef.current);
      }
      engineScanTimerRef.current = window.setTimeout(() => {
        setEngineScanState("idle");
        engineScanTimerRef.current = null;
      }, 2500);
    } catch (err) {
      setDraft(prevDraft);
      lastSyncedJsonRef.current = JSON.stringify(settings);
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setSavingToolOverride(null);
    }
  };

  const handlePickToolBinary = async (
    key: "ytdlpPathOverride" | "ffmpegPathOverride" | "streamlinkPathOverride",
    label: string,
    defaultFileName: string
  ) => {
    try {
      const selected = await openDialog({
        directory: false,
        multiple: false,
        filters: [{ name: `${label} Executable`, extensions: ["exe"] }],
        title: `Chọn file ${defaultFileName}`,
      });
      if (typeof selected === "string") {
        await handleApplyToolOverride(key, selected);
      }
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    }
  };

  const handleDownloadYtdlp = async () => {
    setDownloadingYtdlp(true);
    setNotice(null);
    try {
      const ver = await onDownloadYtdlp();
      setNotice({
        type: "ok",
        text: `Đã cài đặt / cập nhật yt-dlp thành công (phiên bản ${ver}).`,
      });
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setDownloadingYtdlp(false);
    }
  };

  const handleDownloadFfmpeg = async () => {
    setDownloadingFfmpeg(true);
    setNotice(null);
    try {
      const ver = await onDownloadFfmpeg();
      setNotice({
        type: "ok",
        text: `Đã cài đặt / cập nhật FFmpeg thành công (${ver}).`,
      });
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setDownloadingFfmpeg(false);
    }
  };

  const handleDiagnoseAdultNetwork = async () => {
    setDiagnosingNet(true);
    setNotice(null);
    try {
      if (dirtyRef.current) {
        await onSaveSettings(draft);
        lastSyncedJsonRef.current = JSON.stringify(draft);
        dirtyRef.current = false;
        setDirty(false);
      }
      const report = await api.diagnoseAdultNetwork();
      setNetReport(report);
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setDiagnosingNet(false);
    }
  };

  const handleOpenLogsFolder = async () => {
    try {
      await api.openLogsFolder();
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    }
  };

  const handleScanJunk = async () => {
    setScanningJunk(true);
    setCleanFeedback(null);
    try {
      const report = await api.scanSystemJunk();
      setJunkReport(report);
    } catch (err) {
      setCleanFeedback({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setScanningJunk(false);
    }
  };

  useEffect(() => {
    void handleScanJunk();
  }, [settings.saveDir]);

  const handleCleanJunk = async () => {
    setCleaningJunk(true);
    setCleanFeedback(null);
    try {
      const res = await api.cleanSystemJunk(selectedJunk);
      setJunkReport(res.remaining);
      if (res.removedFiles === 0 && res.removedDirs === 0) {
        setCleanFeedback({
          type: "ok",
          text: "Không có file rác nào cần xóa trong các mục đã chọn.",
        });
      } else {
        setCleanFeedback({
          type: "ok",
          text: `Đã dọn sạch ${res.removedFiles} file${
            res.removedDirs > 0 ? ` (${res.removedDirs} thư mục)` : ""
          }, giải phóng ${formatBytes(res.freedBytes)}.`,
        });
      }
    } catch (err) {
      setCleanFeedback({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setCleaningJunk(false);
    }
  };

  const selectedJunkBytes = junkReport
    ? junkReport.categories.reduce(
        (sum, cat) => (selectedJunk[cat.id] ? sum + cat.totalBytes : sum),
        0
      )
    : 0;
  const selectedJunkFiles = junkReport
    ? junkReport.categories.reduce(
        (sum, cat) => (selectedJunk[cat.id] ? sum + cat.fileCount : sum),
        0
      )
    : 0;

  const selectedSpec = supportedPlatforms.find((p) => p.id === selectedPlatform);

  return (
    <form onSubmit={handleSave} className="space-y-5 w-full">
      {/* Header */}
      <div className="flex items-center justify-between gap-4 flex-wrap">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-zinc-50">
            Cài đặt hệ thống
          </h1>
          <p className="text-xs text-zinc-400 mt-1">
            Tùy chỉnh thư mục lưu, cơ chế theo dõi đa nền tảng, Cookie trình duyệt, Proxy và công cụ ghi luồng.
          </p>
        </div>

        <button
          type="submit"
          disabled={saving}
          className={`flex items-center gap-1.5 px-4 py-2 rounded-lg disabled:opacity-50 text-xs font-semibold text-white transition-colors cursor-pointer shrink-0 ${
            dirty
              ? "bg-amber-600 hover:bg-amber-500 shadow-[0_1px_12px_rgba(217,119,6,0.35)]"
              : "bg-teal-600 hover:bg-teal-500 shadow-[0_1px_12px_rgba(20,184,166,0.28)]"
          }`}
        >
          <Save className="w-4 h-4" />
          <span>
            {saving
              ? "Đang lưu..."
              : dirty
              ? "Lưu thay đổi"
              : "Lưu cài đặt"}
          </span>
        </button>
      </div>

      {notice && (
        <div
          className={`px-4 py-2.5 rounded-xl border text-xs ${
            notice.type === "ok"
              ? "bg-emerald-500/12 border-emerald-500/30 text-emerald-300"
              : "bg-rose-500/12 border-rose-500/30 text-rose-300"
          }`}
        >
          {notice.text}
        </div>
      )}

      {/* App Auto-Update Panel */}
      <section className="rounded-xl sv-card p-5 space-y-4">
        <div className="flex items-center justify-between flex-wrap gap-3">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-teal-500/12 border border-teal-500/25 flex items-center justify-center text-teal-400">
              <Sparkles className="w-4 h-4" />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <h2 className="text-sm font-semibold text-zinc-100">
                  Cập nhật ứng dụng
                </h2>
                <span className="px-2 py-0.5 rounded-md bg-white/[0.06] border border-white/[0.08] text-[11px] font-mono text-zinc-300">
                  v{updater.currentVersion}
                </span>
              </div>
              <p className="text-[11px] text-zinc-400 mt-0.5">
                Tự động quét bản phát hành mới từ GitHub Releases, tải về và cài đè không cần gỡ bản cũ.
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            {updater.availableUpdate && (
              <button
                type="button"
                onClick={updater.openUpdateModal}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-500 hover:bg-teal-400 text-xs font-semibold text-zinc-950 transition-colors cursor-pointer"
              >
                <Download className="w-3.5 h-3.5" />
                <span>Cập nhật v{updater.availableUpdate.version}</span>
              </button>
            )}
            <button
              type="button"
              disabled={
                updater.status === "checking" ||
                updater.status === "preparing" ||
                updater.status === "downloading" ||
                updater.status === "installing"
              }
              onClick={() => void updater.checkForUpdates(true)}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.09] disabled:opacity-50 text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
            >
              <RefreshCw
                className={`w-3.5 h-3.5 ${
                  updater.status === "checking" ? "animate-spin text-teal-400" : ""
                }`}
              />
              <span>
                {updater.status === "checking"
                  ? "Đang kiểm tra..."
                  : "Kiểm tra cập nhật"}
              </span>
            </button>
          </div>
        </div>

        <div className="flex items-center justify-between gap-4 pt-3 border-t border-white/[0.06]">
          <div>
            <div className="text-xs font-medium text-zinc-200">
              Tự động quét bản cập nhật mới
            </div>
            <div className="text-[11px] text-zinc-400 mt-0.5">
              Kiểm tra khi mở ứng dụng và định kỳ nền mỗi 6 giờ (không tự bật cửa sổ khi đang ẩn ở khay hệ thống hoặc Ghost Mode).
            </div>
          </div>
          <ToggleSwitch
            checked={draft.autoCheckUpdates}
            disabled={savingToggleKey === "autoCheckUpdates"}
            onChange={(checked) =>
              void handleImmediateToggle("autoCheckUpdates", checked)
            }
            ariaLabel="Tự động quét bản cập nhật mới"
          />
        </div>

        <div className="flex items-center justify-between gap-3 flex-wrap pt-2.5 border-t border-white/[0.05] text-[11px]">
          <div className="flex items-center gap-1.5">
            {updater.status === "available" && updater.availableUpdate ? (
              <>
                <Sparkles className="w-3.5 h-3.5 text-teal-400 shrink-0" />
                <span className="text-teal-300 font-medium">
                  Đã tìm thấy bản mới v{updater.availableUpdate.version}.
                </span>
              </>
            ) : updater.status === "upToDate" ? (
              <>
                <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                <span className="text-emerald-300">
                  Bạn đang dùng phiên bản mới nhất (v{updater.currentVersion}).
                </span>
              </>
            ) : updater.status === "error" && updater.errorMessage ? (
              <>
                <XCircle className="w-3.5 h-3.5 text-rose-400 shrink-0" />
                <span className="text-rose-300 break-words">
                  Lỗi kiểm tra cập nhật: {updater.errorMessage}
                </span>
              </>
            ) : (
              <span className="text-zinc-500">
                Nguồn: GitHub Releases (MenBoyBMN/Stream_Vault)
              </span>
            )}
          </div>

          {updater.lastCheckedAt && (
            <span className="text-zinc-500 font-mono tabular-nums">
              Kiểm tra lúc {formatDateTime(updater.lastCheckedAt)}
            </span>
          )}
        </div>
      </section>

      {/* Engine Status Panel */}
      <section className="rounded-xl sv-card p-5 space-y-4">
        <div className="flex items-center justify-between flex-wrap gap-3">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-teal-500/12 border border-teal-500/25 flex items-center justify-center text-teal-400">
              <Cpu className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">
                Công cụ bắt luồng & Ghi hình
              </h2>
              <p className="text-[11px] text-zinc-400">
                yt-dlp, FFmpeg và Streamlink dùng để phân giải & ghi luồng HLS/RTMP.
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2 flex-wrap">
            <button
              type="button"
              onClick={handleOpenLogsFolder}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs text-zinc-200 transition-colors cursor-pointer"
            >
              <FileText className="w-3.5 h-3.5 text-zinc-400" />
              <span>Mở thư mục Log</span>
            </button>
            <button
              type="button"
              disabled={checkingEngine}
              onClick={() => void handleRefreshEngine()}
              className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-xs font-medium transition-all duration-200 cursor-pointer disabled:cursor-wait ${
                checkingEngine
                  ? "bg-teal-500/15 border-teal-500/45 text-teal-200 shadow-[0_0_12px_rgba(20,184,166,0.2)]"
                  : engineScanState === "done"
                  ? "bg-emerald-500/15 border-emerald-500/45 text-emerald-200 shadow-[0_0_12px_rgba(16,185,129,0.18)]"
                  : "bg-white/[0.05] hover:bg-white/[0.1] border-white/[0.08] text-zinc-200"
              }`}
            >
              {engineScanState === "done" && !checkingEngine ? (
                <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 transition-transform duration-200 scale-110" />
              ) : (
                <RefreshCw
                  className={`w-3.5 h-3.5 transition-transform duration-200 ${
                    checkingEngine ? "animate-spin text-teal-400" : ""
                  }`}
                />
              )}
              <span>
                {checkingEngine
                  ? "Đang quét..."
                  : engineScanState === "done"
                  ? "Đã quét xong"
                  : "Kiểm tra lại"}
              </span>
            </button>
            <button
              type="button"
              disabled={downloadingFfmpeg}
              onClick={handleDownloadFfmpeg}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-sky-600 hover:bg-sky-500 disabled:opacity-50 text-xs font-medium text-white transition-colors cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
              <span>
                {downloadingFfmpeg
                  ? "Đang tải FFmpeg..."
                  : engineStatus.ffmpegAvailable
                  ? "Cập nhật FFmpeg"
                  : "Tải FFmpeg tự động"}
              </span>
            </button>
            <button
              type="button"
              disabled={downloadingYtdlp}
              onClick={handleDownloadYtdlp}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:opacity-50 text-xs font-medium text-white transition-colors cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
              <span>
                {downloadingYtdlp
                  ? "Đang tải yt-dlp..."
                  : engineStatus.ytdlpAvailable
                  ? "Cập nhật yt-dlp"
                  : "Tải yt-dlp.exe tự động"}
              </span>
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-3 text-xs">
          <div
            className={`rounded-xl sv-well p-3.5 flex items-start gap-2.5 border transition-all duration-300 ${
              checkingEngine
                ? "border-teal-500/35 animate-pulse"
                : engineScanState === "done" && engineStatus.ytdlpAvailable
                ? "border-emerald-500/35"
                : "border-transparent"
            }`}
          >
            {engineStatus.ytdlpAvailable ? (
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
            ) : (
              <XCircle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
            )}
            <div className="min-w-0 flex-1">
              <div className="font-semibold text-zinc-100 flex items-center gap-1.5 flex-wrap">
                <span>yt-dlp</span>
                <span
                  className={`text-[10px] font-mono px-1.5 py-0.5 rounded ${
                    engineStatus.ytdlpAvailable
                      ? "bg-emerald-500/12 text-emerald-300"
                      : "bg-rose-500/12 text-rose-300"
                  }`}
                >
                  {engineStatus.ytdlpVersion ??
                    (engineStatus.ytdlpPath ? "Lỗi chạy" : "Chưa nhận diện")}
                </span>
              </div>
              <div
                title={engineStatus.ytdlpPath ?? undefined}
                className="text-[11px] font-mono text-zinc-500 truncate mt-1"
              >
                {engineStatus.ytdlpPath ?? "Bấm 'Tải yt-dlp.exe' hoặc chọn đường dẫn"}
              </div>
            </div>
          </div>

          <div
            className={`rounded-xl sv-well p-3.5 flex items-start gap-2.5 border transition-all duration-300 ${
              checkingEngine
                ? "border-teal-500/35 animate-pulse"
                : engineScanState === "done" && engineStatus.ffmpegAvailable
                ? "border-emerald-500/35"
                : "border-transparent"
            }`}
          >
            {engineStatus.ffmpegAvailable ? (
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
            ) : (
              <XCircle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
            )}
            <div className="min-w-0 flex-1">
              <div className="font-semibold text-zinc-100 flex items-center gap-1.5">
                <span>FFmpeg</span>
                <span
                  className={`text-[10px] px-1.5 py-0.5 rounded ${
                    engineStatus.ffmpegAvailable
                      ? "bg-emerald-500/12 text-emerald-300"
                      : "bg-rose-500/12 text-rose-300"
                  }`}
                >
                  {engineStatus.ffmpegAvailable ? "Sẵn sàng" : "Thiếu"}
                </span>
              </div>
              <div
                title={engineStatus.ffmpegPath ?? undefined}
                className="text-[11px] font-mono text-zinc-500 truncate mt-1"
              >
                {engineStatus.ffmpegPath ?? "Chưa tìm thấy ffmpeg.exe"}
              </div>
            </div>
          </div>

          <div
            className={`rounded-xl sv-well p-3.5 flex items-start gap-2.5 border transition-all duration-300 ${
              checkingEngine
                ? "border-teal-500/35 animate-pulse"
                : engineScanState === "done" && engineStatus.streamlinkAvailable
                ? "border-emerald-500/35"
                : "border-transparent"
            }`}
          >
            {engineStatus.streamlinkAvailable ? (
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
            ) : (
              <XCircle className="w-4 h-4 text-zinc-500 shrink-0 mt-0.5" />
            )}
            <div className="min-w-0 flex-1">
              <div className="font-semibold text-zinc-100 flex items-center gap-1.5 flex-wrap">
                <span>Streamlink</span>
                <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-white/[0.05] text-zinc-400">
                  {engineStatus.streamlinkVersion ?? "Tùy chọn"}
                </span>
              </div>
              <div
                title={engineStatus.streamlinkPath ?? undefined}
                className="text-[11px] font-mono text-zinc-500 truncate mt-1"
              >
                {engineStatus.streamlinkPath ??
                  "Dự phòng cho Trovo / Twitch"}
              </div>
            </div>
          </div>
        </div>

        <div className="flex items-center justify-between gap-3 flex-wrap pt-2 border-t border-white/[0.05] text-[11px]">
          <div className="flex items-center gap-1.5">
            {checkingEngine ? (
              <>
                <RefreshCw className="w-3.5 h-3.5 animate-spin text-teal-400 shrink-0" />
                <span className="text-teal-300">
                  Đang quét PATH, Registry, WinGet, Python &amp; thư mục cục bộ...
                </span>
              </>
            ) : engineScanState === "done" ? (
              <>
                <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                <span
                  className={
                    engineStatus.ytdlpAvailable && engineStatus.ffmpegAvailable
                      ? "text-emerald-300"
                      : "text-amber-300"
                  }
                >
                  {engineStatus.ytdlpAvailable && engineStatus.ffmpegAvailable
                    ? `Đã quét xong: yt-dlp (${engineStatus.ytdlpVersion}) & FFmpeg sẵn sàng.`
                    : !engineStatus.ytdlpAvailable
                    ? "Đã quét xong nhưng chưa chạy được yt-dlp — hãy chọn đường dẫn .exe thủ công hoặc bấm Tải yt-dlp.exe tự động."
                    : "Đã quét xong nhưng chưa thấy FFmpeg."}
                </span>
              </>
            ) : (
              <span className="text-zinc-500">
                Tự động quét PATH, Windows Registry, WinGet, Scoop, Chocolatey &amp; Python Scripts.
              </span>
            )}
          </div>

          <div className="flex items-center gap-3">
            {lastEngineScanAt && (
              <span className="text-zinc-500 font-mono tabular-nums">
                Quét lúc {formatDateTime(lastEngineScanAt)}
              </span>
            )}
            <button
              type="button"
              onClick={() => setShowCustomToolPaths((v) => !v)}
              className="text-[11px] text-teal-400 hover:text-teal-300 underline-offset-2 hover:underline cursor-pointer"
            >
              {showCustomToolPaths
                ? "Ẩn đường dẫn thủ công"
                : "Chọn đường dẫn .exe thủ công"}
            </button>
          </div>
        </div>

        {showCustomToolPaths && (
          <div className="rounded-xl sv-well p-3.5 space-y-2.5 border border-white/[0.06] text-xs">
            <div className="text-[11px] text-zinc-400">
              Nếu bạn cài <code className="text-zinc-200">yt-dlp.exe</code> hoặc{" "}
              <code className="text-zinc-200">ffmpeg.exe</code> trong thư mục riêng không nằm trong PATH, hãy trỏ trực tiếp tới tệp tin ở đây (để trống để tự động quét).
            </div>
            {(
              [
                {
                  key: "ytdlpPathOverride" as const,
                  label: "yt-dlp.exe",
                  fileName: "yt-dlp.exe",
                  value: draft.ytdlpPathOverride ?? "",
                },
                {
                  key: "ffmpegPathOverride" as const,
                  label: "ffmpeg.exe",
                  fileName: "ffmpeg.exe",
                  value: draft.ffmpegPathOverride ?? "",
                },
                {
                  key: "streamlinkPathOverride" as const,
                  label: "streamlink.exe",
                  fileName: "streamlink.exe",
                  value: draft.streamlinkPathOverride ?? "",
                },
              ] as const
            ).map((item) => (
              <div
                key={item.key}
                className="flex items-center gap-2 flex-wrap sm:flex-nowrap"
              >
                <span className="w-28 shrink-0 text-[11px] font-mono text-zinc-300">
                  {item.label}
                </span>
                <input
                  type="text"
                  value={item.value}
                  onChange={(e) => {
                    const val = e.target.value;
                    updateDraft((p) => ({
                      ...p,
                      [item.key]: val.trim() ? val : null,
                    }));
                  }}
                  placeholder={`Tự động tìm ${item.fileName}`}
                  className="flex-1 min-w-0 px-2.5 py-1.5 rounded-lg sv-input text-[11px] font-mono placeholder:text-zinc-600"
                />
                <button
                  type="button"
                  disabled={savingToolOverride === item.key}
                  onClick={() =>
                    void handlePickToolBinary(item.key, item.label, item.fileName)
                  }
                  className="px-2.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-[11px] text-zinc-200 cursor-pointer shrink-0 disabled:opacity-50"
                >
                  {savingToolOverride === item.key ? "Đang lưu..." : "Chọn file"}
                </button>
                {item.value && (
                  <button
                    type="button"
                    disabled={savingToolOverride === item.key}
                    onClick={() => void handleApplyToolOverride(item.key, null)}
                    className="px-2 py-1.5 rounded-lg bg-white/[0.04] hover:bg-rose-500/15 border border-white/[0.08] text-[11px] text-zinc-400 hover:text-rose-300 cursor-pointer shrink-0"
                  >
                    Tự động
                  </button>
                )}
              </div>
            ))}
          </div>
        )}
      </section>

      {/* General Recording Settings */}
      <section className="rounded-xl sv-card p-5 space-y-4">
        <div className="flex items-center gap-2.5">
          <div className="w-8 h-8 rounded-lg bg-sky-500/12 border border-sky-500/25 flex items-center justify-center text-sky-400">
            <HardDrive className="w-4 h-4" />
          </div>
          <div>
            <h2 className="text-sm font-semibold text-zinc-100">
              Lưu trữ & Chất lượng quay
            </h2>
            <p className="text-[11px] text-zinc-400">
              Thiết lập thư mục đích, độ phân giải mặc định và ngưỡng bảo vệ ổ cứng.
            </p>
          </div>
        </div>

        <div>
          <label className="block text-xs font-medium text-zinc-300 mb-1.5">
            Thư mục lưu video
          </label>
          <div className="flex gap-2">
            <input
              type="text"
              value={draft.saveDir}
              onChange={(e) =>
                updateDraft((p) => ({ ...p, saveDir: e.target.value }))
              }
              className="flex-1 px-3 py-2 rounded-lg sv-input text-xs font-mono"
            />
            <button
              type="button"
              onClick={pickSaveDir}
              className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs text-zinc-200 transition-colors cursor-pointer shrink-0"
            >
              <Folder className="w-3.5 h-3.5 text-teal-400" />
              <span>Chọn thư mục</span>
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
          <div>
            <label className="block text-xs font-medium text-zinc-300 mb-1.5">
              Độ phân giải mặc định
            </label>
            <select
              value={draft.defaultResolution}
              onChange={(e) =>
                updateDraft((p) => ({
                  ...p,
                  defaultResolution: e.target.value as ResolutionCap,
                }))
              }
              className="w-full px-3 py-2 rounded-lg sv-input text-xs cursor-pointer"
            >
              <option value="best">Cao nhất — Chất lượng gốc (4K/2K/1080p)</option>
              <option value="1080p">Tối đa 1080p (Full HD)</option>
              <option value="720p">Tối đa 720p (HD)</option>
              <option value="480p">Tối đa 480p</option>
              <option value="360p">Tối đa 360p</option>
            </select>
          </div>

          <div>
            <label className="block text-xs font-medium text-zinc-300 mb-1.5">
              Chu kỳ kiểm tra live (giây)
            </label>
            <input
              type="number"
              min={15}
              max={3600}
              value={draft.pollIntervalSecs}
              onChange={(e) =>
                updateDraft((p) => ({
                  ...p,
                  pollIntervalSecs: Number(e.target.value) || 45,
                }))
              }
              className="w-full px-3 py-2 rounded-lg sv-input text-xs font-mono tabular-nums"
            />
          </div>

          <div>
            <label className="block text-xs font-medium text-zinc-300 mb-1.5">
              Chờ nối lại khi rớt/away (giây)
            </label>
            <input
              type="number"
              min={30}
              max={1800}
              value={draft.gracePeriodSecs}
              onChange={(e) =>
                updateDraft((p) => ({
                  ...p,
                  gracePeriodSecs: Number(e.target.value) || 240,
                }))
              }
              className="w-full px-3 py-2 rounded-lg sv-input text-xs font-mono tabular-nums"
            />
          </div>

          <div>
            <label className="block text-xs font-medium text-zinc-300 mb-1.5">
              Số kênh quay song song tối đa (1–60)
            </label>
            <input
              type="number"
              min={1}
              max={60}
              value={draft.maxConcurrentRecordings}
              onChange={(e) =>
                updateDraft((p) => ({
                  ...p,
                  maxConcurrentRecordings: Number(e.target.value) || 5,
                }))
              }
              className="w-full px-3 py-2 rounded-lg sv-input text-xs font-mono tabular-nums"
            />
          </div>

          <div>
            <label className="block text-xs font-medium text-zinc-300 mb-1.5">
              Dừng an toàn khi ổ đĩa dưới (GB)
            </label>
            <input
              type="number"
              min={1}
              max={500}
              value={draft.minFreeDiskGb}
              onChange={(e) =>
                updateDraft((p) => ({
                  ...p,
                  minFreeDiskGb: Number(e.target.value) || 5,
                }))
              }
              className="w-full px-3 py-2 rounded-lg sv-input text-xs font-mono tabular-nums"
            />
          </div>

          <div>
            <label className="block text-xs font-medium text-zinc-300 mb-1.5">
              Dung lượng thư mục tối đa (GB)
            </label>
            <input
              type="number"
              min={0}
              max={100000}
              value={draft.maxFolderSizeGb}
              onChange={(e) => {
                const raw = Number(e.target.value);
                const val = Number.isFinite(raw)
                  ? Math.max(0, Math.min(100000, Math.floor(raw)))
                  : 0;
                updateDraft((p) => ({
                  ...p,
                  maxFolderSizeGb: val,
                }));
              }}
              className="w-full px-3 py-2 rounded-lg sv-input text-xs font-mono tabular-nums"
            />
            {(() => {
              const limitBytes =
                draft.maxFolderSizeGb > 0
                  ? draft.maxFolderSizeGb * 1024 * 1024 * 1024
                  : 0;
              const isOver =
                limitBytes > 0 && engineStatus.saveDirUsedBytes > limitBytes;
              return (
                <p
                  className={`mt-1 text-[11px] font-mono tabular-nums ${
                    isOver ? "text-rose-400" : "text-zinc-500"
                  }`}
                >
                  Đang dùng: {formatBytes(engineStatus.saveDirUsedBytes)}
                  {draft.maxFolderSizeGb > 0
                    ? ` / ${draft.maxFolderSizeGb} GB${isOver ? " (Quá tải)" : ""}`
                    : " (0 = không giới hạn)"}
                </p>
              );
            })()}
          </div>
        </div>
      </section>

      {/* System Junk & Cache Cleaner */}
      <section className="rounded-xl sv-card p-5 space-y-4">
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-emerald-500/12 border border-emerald-500/25 flex items-center justify-center text-emerald-400">
              <Sparkles className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">
                Dọn rác & Cache hệ thống
              </h2>
              <p className="text-[11px] text-zinc-400">
                Quét và dọn các file tạm phát sinh khi quay livestream, dựng/xuất video (không đụng tới video đã quay hay bản Recovered).
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handleScanJunk}
              disabled={scanningJunk || cleaningJunk}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] disabled:opacity-50 border border-white/[0.08] text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
            >
              <RefreshCw
                className={`w-3.5 h-3.5 ${scanningJunk ? "animate-spin" : ""}`}
              />
              <span>{scanningJunk ? "Đang quét..." : "Quét lại"}</span>
            </button>
            <button
              type="button"
              onClick={handleCleanJunk}
              disabled={cleaningJunk || scanningJunk || selectedJunkFiles === 0}
              className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-45 text-xs font-semibold text-white transition-colors cursor-pointer disabled:cursor-not-allowed"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>
                {cleaningJunk
                  ? "Đang dọn..."
                  : selectedJunkBytes > 0
                  ? `Dọn ngay (${formatBytes(selectedJunkBytes)})`
                  : "Dọn rác ngay"}
              </span>
            </button>
          </div>
        </div>

        <div className="flex items-center justify-between gap-4 rounded-lg sv-well p-3">
          <div className="space-y-0.5">
            <div className="text-xs font-medium text-zinc-200">
              Tự động dọn rác thông minh (khi mở app & định kỳ mỗi 6 giờ)
            </div>
            <div className="text-[11px] text-zinc-500">
              Tự xóa ngay job xuất lỗi, phiên quay rỗng, ảnh mồ côi; xóa Proxy không dùng quá 7 ngày và tự xóa Proxy ngay khi bạn xóa video gốc.
            </div>
          </div>
          <ToggleSwitch
            checked={draft.autoCleanupJunk}
            ariaLabel="Tự động dọn rác thông minh"
            disabled={savingToggleKey === "autoCleanupJunk"}
            onChange={(v) => handleImmediateToggle("autoCleanupJunk", v)}
          />
        </div>

        {junkReport && (junkReport.activeRecordingsSkipped > 0 || junkReport.activeExportSkipped) && (
          <div className="rounded-lg bg-amber-500/10 border border-amber-500/25 px-3 py-2 text-[11px] text-amber-200">
            Đang tự động bỏ qua{" "}
            {junkReport.activeRecordingsSkipped > 0
              ? `${junkReport.activeRecordingsSkipped} phiên quay đang chạy`
              : ""}
            {junkReport.activeRecordingsSkipped > 0 && junkReport.activeExportSkipped
              ? " và "
              : ""}
            {junkReport.activeExportSkipped
              ? "tiến trình xuất video đang hoạt động"
              : ""}{" "}
            để đảm bảo an toàn.
          </div>
        )}

        <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5">
          {(junkReport?.categories ?? []).map((cat) => {
            const checked = selectedJunk[cat.id];
            const hasJunk = cat.fileCount > 0 || cat.totalBytes > 0;
            return (
              <label
                key={cat.id}
                className={`rounded-lg border p-3 flex items-start gap-2.5 cursor-pointer transition-colors ${
                  checked
                    ? "bg-white/[0.04] border-emerald-500/35"
                    : "bg-black/20 border-white/[0.06] opacity-70"
                }`}
              >
                <input
                  type="checkbox"
                  checked={checked}
                  onChange={(e) =>
                    setSelectedJunk((prev) => ({
                      ...prev,
                      [cat.id]: e.target.checked,
                    }))
                  }
                  className="mt-0.5 accent-emerald-500 cursor-pointer"
                />
                <div className="min-w-0 flex-1 space-y-1">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-medium text-zinc-200 truncate">
                      {cat.label}
                    </span>
                    <span
                      className={`text-[11px] font-mono tabular-nums shrink-0 ${
                        hasJunk ? "text-emerald-300 font-semibold" : "text-zinc-500"
                      }`}
                    >
                      {cat.fileCount} mục • {formatBytes(cat.totalBytes)}
                    </span>
                  </div>
                  <p className="text-[11px] text-zinc-500 leading-relaxed">
                    {cat.description}
                  </p>
                </div>
              </label>
            );
          })}
        </div>

        {cleanFeedback && (
          <div
            className={`rounded-lg px-3 py-2 text-xs flex items-center gap-2 border ${
              cleanFeedback.type === "ok"
                ? "bg-emerald-500/10 border-emerald-500/30 text-emerald-200"
                : "bg-rose-500/10 border-rose-500/30 text-rose-200"
            }`}
          >
            {cleanFeedback.type === "ok" ? (
              <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
            ) : (
              <XCircle className="w-3.5 h-3.5 shrink-0" />
            )}
            <span>{cleanFeedback.text}</span>
          </div>
        )}
      </section>

      {/* Approval & Live Notification Settings */}
      <section className="rounded-xl sv-card p-5 space-y-4">
        <div className="flex items-center gap-2.5">
          <div className="w-8 h-8 rounded-lg bg-amber-500/12 border border-amber-500/25 flex items-center justify-center text-amber-400">
            <BellRing className="w-4 h-4" />
          </div>
          <div>
            <h2 className="text-sm font-semibold text-zinc-100">
              Xét duyệt ghi hình & Thông báo live
            </h2>
            <p className="text-[11px] text-zinc-400">
              Chọn hành động mặc định khi phát hiện kênh bật livestream và cách hiển thị popup góc màn hình.
            </p>
          </div>
        </div>

        {draft.ghostMode && (
          <div className="rounded-lg bg-violet-500/10 border border-violet-500/30 px-3.5 py-2 text-[11px] text-violet-200 flex items-center gap-2">
            <Ghost className="w-3.5 h-3.5 text-violet-300 shrink-0" />
            <span>
              Chế độ Bóng Ma đang bật: mọi kênh tự động ghi hình ngầm và tắt hoàn toàn popup/âm thanh (các tùy chọn bên dưới vẫn được giữ nguyên cho tới khi bạn tắt Bóng Ma).
            </span>
          </div>
        )}

        <div>
          <label className="block text-xs font-medium text-zinc-300 mb-1.5">
            Chế độ mặc định khi phát hiện livestream
          </label>
          <select
            value={draft.defaultRecordMode}
            onChange={(e) =>
              updateDraft((p) => ({
                ...p,
                defaultRecordMode: e.target.value as RecordMode,
              }))
            }
            className="w-full max-w-md px-3 py-2 rounded-lg sv-input text-xs cursor-pointer"
          >
            <option value="askApproval">
              Hỏi duyệt trước khi ghi hình (Khuyên dùng)
            </option>
            <option value="auto">Tự động ghi hình ngay</option>
          </select>
        </div>

        <div className="flex items-center justify-between gap-4 pt-3 border-t border-white/[0.06]">
          <div>
            <div className="text-xs font-medium text-zinc-200">
              Ẩn tên kênh & nền tảng trên popup góc màn hình
            </div>
            <div className="text-[11px] text-zinc-400 mt-0.5">
              Popup chỉ hiện thông báo trung tính ("Kênh đang hoạt động #1"), bảo mật hơn khi có người xung quanh.
            </div>
          </div>
          <ToggleSwitch
            disabled={savingToggleKey === "alertMaskDetails"}
            checked={draft.alertMaskDetails}
            onChange={(checked) =>
              handleImmediateToggle("alertMaskDetails", checked)
            }
            ariaLabel="Ẩn tên kênh trên popup"
          />
        </div>

        <div className="flex items-center justify-between gap-4 pt-3 border-t border-white/[0.06]">
          <div>
            <div className="text-xs font-medium text-zinc-200">
              Phát âm thanh báo nhẹ khi phát hiện kênh live
            </div>
            <div className="text-[11px] text-zinc-400 mt-0.5">
              Phát tiếng chuông ngắn nhẹ nhàng mỗi khi có kênh mới chuyển sang chờ duyệt.
            </div>
          </div>
          <ToggleSwitch
            disabled={savingToggleKey === "alertSoundEnabled"}
            checked={draft.alertSoundEnabled}
            onChange={(checked) =>
              handleImmediateToggle("alertSoundEnabled", checked)
            }
            ariaLabel="Phát âm thanh báo nhẹ"
          />
        </div>
      </section>

      {/* Live Screenshot Settings */}
      <section className="rounded-xl sv-card p-5 space-y-4">
        <div className="flex items-center gap-2.5">
          <div className="w-8 h-8 rounded-lg bg-teal-500/12 border border-teal-500/25 flex items-center justify-center text-teal-400">
            <Camera className="w-4 h-4" />
          </div>
          <div>
            <h2 className="text-sm font-semibold text-zinc-100">
              Ảnh chụp xem nhanh khi đang ghi hình (Live Screenshot)
            </h2>
            <p className="text-[11px] text-zinc-400">
              Tự động trích 1 khung hình trực tiếp từ phân đoạn đang ghi trên đĩa (không tốn băng thông mạng, chỉ giữ 1 ảnh mới nhất).
            </p>
          </div>
        </div>

        <div className="flex items-center justify-between gap-4 pt-1">
          <div>
            <div className="text-xs font-medium text-zinc-200">
              Mặc định bật tự động chụp ảnh trên các thẻ kênh đang ghi hình
            </div>
            <div className="text-[11px] text-zinc-400 mt-0.5">
              Vẫn có thể bật/tắt hoặc đổi chu kỳ riêng cho từng kênh ở Trung tâm theo dõi.
            </div>
          </div>
          <ToggleSwitch
            disabled={savingToggleKey === "liveScreenshotEnabled"}
            checked={draft.liveScreenshotEnabled}
            onChange={(checked) =>
              handleImmediateToggle("liveScreenshotEnabled", checked)
            }
            ariaLabel="Mặc định bật chụp ảnh xem nhanh"
          />
        </div>

        <div className="pt-3 border-t border-white/[0.06] flex items-center justify-between gap-4 flex-wrap">
          <div>
            <label
              htmlFor="default-screenshot-interval"
              className="block text-xs font-medium text-zinc-200"
            >
              Chu kỳ chụp mặc định (4 – 3600 giây)
            </label>
            <p className="text-[11px] text-zinc-400 mt-0.5">
              Hệ thống sẽ lặp lại việc cập nhật ảnh trên thẻ theo khoảng thời gian này cho tới khi ngừng live hoặc tắt.
            </p>
          </div>

          <div className="flex items-center gap-2 flex-wrap">
            <div className="inline-flex items-center gap-1">
              {[5, 10, 15, 30, 60].map((secs) => (
                <button
                  key={secs}
                  type="button"
                  onClick={() =>
                    updateDraft((p) => ({
                      ...p,
                      liveScreenshotIntervalSecs: secs,
                    }))
                  }
                  className={`px-2 py-1 rounded-md text-[11px] font-mono cursor-pointer transition-colors border ${
                    draft.liveScreenshotIntervalSecs === secs
                      ? "bg-teal-500/20 border-teal-400/50 text-teal-200"
                      : "bg-white/[0.04] border-white/[0.07] text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {secs}s
                </button>
              ))}
            </div>
            <div className="inline-flex items-center gap-1.5">
              <input
                id="default-screenshot-interval"
                type="number"
                min={4}
                max={3600}
                value={draft.liveScreenshotIntervalSecs}
                onChange={(e) => {
                  const raw = Number(e.target.value);
                  const val = Number.isFinite(raw)
                    ? Math.max(4, Math.min(3600, Math.floor(raw)))
                    : 15;
                  updateDraft((p) => ({
                    ...p,
                    liveScreenshotIntervalSecs: val,
                  }));
                }}
                className="w-20 px-2.5 py-1.5 rounded-lg sv-input text-xs font-mono tabular-nums"
              />
              <span className="text-xs text-zinc-400 font-mono">giây</span>
            </div>
          </div>
        </div>
      </section>

      {/* Discreet & Tray Behavior */}
      <section className="rounded-xl sv-card p-5 space-y-3.5">
        <div className="flex items-center gap-2.5">
          <div className="w-8 h-8 rounded-lg bg-emerald-500/12 border border-emerald-500/25 flex items-center justify-center text-emerald-400">
            <Shield className="w-4 h-4" />
          </div>
          <div>
            <h2 className="text-sm font-semibold text-zinc-100">
              Chạy ngầm & Quyền riêng tư
            </h2>
            <p className="text-[11px] text-zinc-400">
              Kiểm soát System Tray, chế độ kín đáo và tự khởi động cùng Windows.
            </p>
          </div>
        </div>

        <div className="flex items-center justify-between gap-4 pt-2">
          <div>
            <div className="text-xs font-medium text-zinc-200">
              Thu nhỏ xuống khay hệ thống (System Tray) khi bấm X đóng cửa sổ
            </div>
            <div className="text-[11px] text-zinc-400 mt-0.5">
              App vẫn tiếp tục theo dõi và quay ngầm ở khay đồng hồ Windows.
            </div>
          </div>
          <ToggleSwitch
            disabled={savingToggleKey === "minimizeToTray" || draft.ghostMode}
            checked={draft.minimizeToTray}
            onChange={(checked) =>
              handleImmediateToggle("minimizeToTray", checked)
            }
            ariaLabel="Thu nhỏ xuống khay hệ thống"
          />
        </div>

        <div className="flex items-center justify-between gap-4 pt-3 border-t border-white/[0.06]">
          <div>
            <div className="text-xs font-medium text-zinc-200">
              Chế độ kín đáo mặc định (tắt tiếng khi mở cửa sổ Xem)
            </div>
            <div className="text-[11px] text-zinc-400 mt-0.5">
              Cửa sổ Xem và trình phát thư viện luôn tắt âm thanh ban đầu khi mở.
            </div>
          </div>
          <ToggleSwitch
            disabled={savingToggleKey === "discreetMode"}
            checked={draft.discreetMode}
            onChange={(checked) =>
              handleImmediateToggle("discreetMode", checked)
            }
            ariaLabel="Chế độ kín đáo mặc định"
          />
        </div>

        <div className="flex items-center justify-between gap-4 pt-3 border-t border-white/[0.06]">
          <div>
            <div className="flex items-center gap-2">
              <span className="text-xs font-medium text-zinc-200">
                Khởi động ngầm cùng Windows (chỉ hiện icon khay hệ thống)
              </span>
              <span
                className={`text-[10px] px-1.5 py-0.5 rounded font-medium ${
                  draft.autoStart
                    ? "bg-teal-500/15 text-teal-300 border border-teal-500/30"
                    : "bg-white/[0.05] text-zinc-400 border border-white/[0.08]"
                }`}
              >
                {draft.autoStart ? "Đang bật" : "Đang tắt"}
              </span>
            </div>
            <div className="text-[11px] text-zinc-400 mt-0.5">
              Khi mở máy lên, app chạy ẩn dưới nền và chỉ hiện biểu tượng ở System Tray. Áp dụng ngay khi gạt nút.
            </div>
          </div>
          <ToggleSwitch
            disabled={togglingAutoStart || draft.ghostMode}
            checked={draft.autoStart}
            onChange={handleToggleAutoStart}
            ariaLabel="Khởi động ngầm cùng Windows"
          />
        </div>

        <div className="flex items-center justify-between gap-4 pt-3 border-t border-white/[0.06]">
          <div className="space-y-1">
            <div className="flex items-center gap-2 flex-wrap">
              <Ghost className="w-3.5 h-3.5 text-violet-400 shrink-0" />
              <span className="text-xs font-semibold text-zinc-100">
                Chế độ Bóng Ma (Ẩn hoàn toàn & Tự ghi hình ngầm)
              </span>
              <span
                className={`text-[10px] px-1.5 py-0.5 rounded font-medium ${
                  draft.ghostMode
                    ? "bg-violet-500/20 text-violet-200 border border-violet-500/35"
                    : "bg-white/[0.05] text-zinc-400 border border-white/[0.08]"
                }`}
              >
                {draft.ghostMode ? "Đang kích hoạt" : "Đang tắt"}
              </span>
            </div>
            <div className="text-[11px] text-zinc-400 leading-relaxed">
              Tự động ghi hình tất cả kênh khi phát hiện live mà không cần duyệt, tắt hoàn toàn popup và âm thanh, tự bật khởi động ngầm cùng Windows và ẩn cửa sổ xuống khay hệ thống ngay lập tức. Khi đang bật, nhấp chuột trái vào icon khay sẽ không mở app (chuột phải → Mở để vào lại).
            </div>
          </div>
          <ToggleSwitch
            disabled={savingToggleKey === "ghostMode"}
            checked={draft.ghostMode}
            onChange={(checked) => handleImmediateToggle("ghostMode", checked)}
            ariaLabel="Chế độ Bóng Ma"
          />
        </div>
      </section>

      {/* Network, Global/Adult Proxy & 18+ Connectivity Diagnostics */}
      <section className="rounded-xl sv-card p-5 space-y-4">
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-rose-500/12 border border-rose-500/25 flex items-center justify-center text-rose-400">
              <Network className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">
                Mạng, Proxy &amp; Chẩn đoán kết nối 18+
              </h2>
              <p className="text-[11px] text-zinc-400">
                Vượt chặn nhà mạng (DNS/SNI), đồng bộ IPv4 chống lỗi 403 CDN và hỗ trợ HTTP/HTTPS/SOCKS5.
              </p>
            </div>
          </div>

          <button
            type="button"
            disabled={diagnosingNet}
            onClick={handleDiagnoseAdultNetwork}
            className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 disabled:opacity-50 text-xs font-semibold text-white transition-colors cursor-pointer"
          >
            <Activity
              className={`w-3.5 h-3.5 ${diagnosingNet ? "animate-pulse" : ""}`}
            />
            <span>
              {diagnosingNet ? "Đang kiểm tra 5 site 18+..." : "Kiểm tra kết nối 18+"}
            </span>
          </button>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          <div>
            <label className="block text-xs font-medium text-zinc-300 mb-1.5">
              Proxy toàn cục (tùy chọn — áp dụng cho mọi nền tảng)
            </label>
            <input
              type="text"
              value={draft.globalProxyUrl ?? ""}
              onChange={(e) =>
                updateDraft((p) => ({
                  ...p,
                  globalProxyUrl: e.target.value || null,
                }))
              }
              placeholder="VD: http://127.0.0.1:7890 hoặc socks5h://127.0.0.1:1080"
              className="w-full px-3 py-2 rounded-lg sv-input text-xs font-mono placeholder:text-zinc-600"
            />
          </div>

          <div>
            <label className="block text-xs font-medium text-zinc-300 mb-1.5">
              Proxy riêng cho nhóm 18+ (ưu tiên cho CB, SC, BC, CAM4, CS)
            </label>
            <input
              type="text"
              value={draft.adultProxyUrl ?? ""}
              onChange={(e) =>
                updateDraft((p) => ({
                  ...p,
                  adultProxyUrl: e.target.value || null,
                }))
              }
              placeholder="Để trống nếu dùng Proxy toàn cục / WARP / VPN"
              className="w-full px-3 py-2 rounded-lg sv-input text-xs font-mono placeholder:text-zinc-600"
            />
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-1">
          <div className="flex items-center justify-between gap-3 rounded-lg sv-well p-3">
            <div>
              <div className="text-xs font-medium text-zinc-200">
                Tự động nhận System Proxy / VPN Windows
              </div>
              <div className="text-[11px] text-zinc-500 mt-0.5">
                Tự lấy Proxy hệ thống nếu không nhập tay Proxy riêng.
              </div>
            </div>
            <ToggleSwitch
              checked={draft.useSystemProxy}
              onChange={(checked) =>
                updateDraft((p) => ({ ...p, useSystemProxy: checked }))
              }
              ariaLabel="Tự động nhận System Proxy Windows"
            />
          </div>

          <div className="flex items-center justify-between gap-3 rounded-lg sv-well p-3">
            <div>
              <div className="text-xs font-medium text-zinc-200">
                Ép dùng IPv4 thống nhất (-4)
              </div>
              <div className="text-[11px] text-zinc-500 mt-0.5">
                Tránh dò bằng IPv6 rồi ghi bằng IPv4 gây lỗi 403 CDN.
              </div>
            </div>
            <ToggleSwitch
              checked={draft.forceIpv4}
              onChange={(checked) =>
                updateDraft((p) => ({ ...p, forceIpv4: checked }))
              }
              ariaLabel="Ép dùng IPv4 thống nhất"
            />
          </div>
        </div>

        {netReport && (
          <div className="rounded-xl sv-well p-3.5 space-y-3 border border-white/[0.06]">
            <div className="flex items-center justify-between gap-2 flex-wrap">
              <span className="text-xs font-medium text-zinc-100">
                {netReport.summary}
              </span>
              <span className="text-[11px] font-mono text-zinc-500">
                {netReport.effectiveProxy
                  ? `Proxy: ${netReport.effectiveProxy}`
                  : netReport.systemProxy
                  ? `System Proxy: ${netReport.systemProxy}`
                  : "Kết nối trực tiếp"}{" "}
                • {netReport.forceIpv4 ? "IPv4" : "Auto IP"}
              </span>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-2.5">
              {netReport.results.map((item) => {
                const isOk = item.status === "ok";
                return (
                  <div
                    key={item.platform}
                    className={`rounded-lg border p-2.5 space-y-1 text-xs ${
                      isOk
                        ? "bg-emerald-500/8 border-emerald-500/25"
                        : "bg-rose-500/10 border-rose-500/30"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-semibold text-zinc-100">
                        {item.label}
                      </span>
                      <span
                        className={`text-[10px] font-mono px-1.5 py-0.5 rounded ${
                          isOk
                            ? "bg-emerald-500/15 text-emerald-300"
                            : "bg-rose-500/20 text-rose-300"
                        }`}
                      >
                        {isOk ? `OK • ${item.latencyMs}ms` : item.status}
                      </span>
                    </div>
                    <p className="text-[11px] text-zinc-400 leading-snug">
                      {item.detail}
                    </p>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </section>

      {/* Platform Cookies, Browser Cookies, Impersonation & Proxy */}
      <section className="rounded-xl sv-card p-5 space-y-4">
        <div className="flex items-center justify-between flex-wrap gap-3">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-violet-500/12 border border-violet-500/25 flex items-center justify-center text-violet-400">
              <Globe className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">
                Cấu hình riêng theo từng nền tảng
              </h2>
              <p className="text-[11px] text-zinc-400">
                Cookie trình duyệt, Proxy và giả lập TLS cho TikTok, Facebook, Douyin, YouTube...
              </p>
            </div>
          </div>

          <select
            aria-label="Chọn nền tảng cần cấu hình"
            value={selectedPlatform}
            onChange={(e) => setSelectedPlatform(e.target.value as Platform)}
            className="px-3 py-1.5 rounded-lg bg-teal-500/10 border border-teal-500/35 text-xs font-medium text-teal-200 cursor-pointer focus:border-teal-400"
          >
            {supportedPlatforms.map((p) => (
              <option key={p.id} value={p.id}>
                [{p.shortTag}] {p.label} ({p.category})
              </option>
            ))}
          </select>
        </div>

        <div className="rounded-xl sv-well p-4 space-y-4">
          {selectedSpec && (
            <div className="text-[11px] text-zinc-400 flex items-center justify-between flex-wrap gap-2 pb-2 border-b border-white/[0.06]">
              <span>
                Ví dụ URL:{" "}
                <code className="text-zinc-200 font-mono">
                  {selectedSpec.urlExample}
                </code>
              </span>
              <span className="font-mono tabular-nums">
                Quét tối thiểu: {selectedSpec.minPollSecs}s
              </span>
            </div>
          )}

          <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
            <div>
              <label className="block text-xs font-medium text-zinc-300 mb-1.5">
                Đọc Cookie tự động từ trình duyệt
              </label>
              <select
                value={currentPlatCfg.cookiesFromBrowser ?? ""}
                onChange={(e) =>
                  updatePlatCfg({
                    cookiesFromBrowser: e.target.value || null,
                  })
                }
                className="w-full px-3 py-2 rounded-lg sv-input text-xs cursor-pointer"
              >
                <option value="">Không dùng (chỉ dùng cookies.txt nếu có)</option>
                <option value="chrome">Google Chrome</option>
                <option value="edge">Microsoft Edge</option>
                <option value="firefox">Mozilla Firefox</option>
                <option value="brave">Brave Browser</option>
              </select>
              <p className="text-[11px] text-zinc-500 mt-1">
                Trên Windows, Chrome/Edge/Brave hay khóa Cookie khi đang mở. Nền tảng công khai (Chaturbate...) nên để &quot;Không dùng&quot; hoặc xuất file cookies.txt.
              </p>
            </div>

            <div>
              <label className="block text-xs font-medium text-zinc-300 mb-1.5">
                Hoặc file cookies.txt (ưu tiên nếu đã chọn)
              </label>
              <div className="flex gap-1.5">
                <input
                  type="text"
                  value={currentPlatCfg.cookiesPath ?? ""}
                  onChange={(e) =>
                    updatePlatCfg({ cookiesPath: e.target.value || null })
                  }
                  placeholder="Đường dẫn cookies.txt"
                  className="flex-1 min-w-0 px-3 py-2 rounded-lg sv-input text-xs font-mono placeholder:text-zinc-600"
                />
                <button
                  type="button"
                  onClick={pickCookiesFile}
                  className="px-3 py-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs text-zinc-200 transition-colors cursor-pointer shrink-0"
                >
                  Chọn
                </button>
              </div>
            </div>
          </div>

          <div>
            <label className="block text-xs font-medium text-zinc-300 mb-1.5">
              Proxy URL (tùy chọn)
            </label>
            <input
              type="text"
              value={currentPlatCfg.proxyUrl ?? ""}
              onChange={(e) =>
                updatePlatCfg({ proxyUrl: e.target.value || null })
              }
              placeholder="VD: http://127.0.0.1:8080 hoặc socks5://127.0.0.1:1080"
              className="w-full px-3 py-2 rounded-lg sv-input text-xs font-mono placeholder:text-zinc-600"
            />
          </div>

          <div className="flex items-center justify-between gap-4 pt-3 border-t border-white/[0.06]">
            <div>
              <div className="text-xs font-medium text-zinc-200">
                Giả lập TLS trình duyệt Chrome (--impersonate chrome)
              </div>
              <div className="text-[11px] text-zinc-400 mt-0.5">
                Khuyên bật cho Kick, TikTok, Chaturbate, Stripchat, Douyin, Facebook để giảm bị chặn.
              </div>
            </div>
            <ToggleSwitch
              checked={currentPlatCfg.impersonateBrowser}
              onChange={(checked) =>
                updatePlatCfg({ impersonateBrowser: checked })
              }
              ariaLabel="Giả lập TLS trình duyệt Chrome"
            />
          </div>
        </div>
      </section>

      {/* Danger Zone: Complete Uninstall */}
      <section className="rounded-xl border border-rose-500/25 bg-rose-500/[0.04] p-5 space-y-3">
        <div className="flex items-center justify-between flex-wrap gap-4">
          <div className="flex items-start gap-2.5 min-w-0">
            <div className="w-8 h-8 rounded-lg bg-rose-500/15 border border-rose-500/30 flex items-center justify-center text-rose-400 shrink-0 mt-0.5">
              <ShieldAlert className="w-4 h-4" />
            </div>
            <div className="min-w-0">
              <h2 className="text-sm font-semibold text-rose-100">
                Vùng nguy hiểm — Xóa StreamVault
              </h2>
              <p className="text-[11px] text-zinc-400 mt-0.5 leading-relaxed">
                Gỡ bỏ ứng dụng và xóa sạch toàn bộ dữ liệu phát sinh (database, log, cache WebView2, ảnh kênh, khóa tự khởi động và các thư mục tạm <code className="text-zinc-300 font-mono">.tmp_sessions</code> / <code className="text-zinc-300 font-mono">.tmp_editor</code>). Toàn bộ video đã lưu vẫn được giữ nguyên.
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={() => setUninstallModalOpen(true)}
            className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-rose-600/90 hover:bg-rose-500 text-xs font-semibold text-white transition-colors cursor-pointer shrink-0 shadow-[0_1px_12px_rgba(225,29,72,0.28)]"
          >
            <Trash2 className="w-3.5 h-3.5" />
            <span>Xóa StreamVault</span>
          </button>
        </div>
      </section>

      <UninstallAppModal
        open={uninstallModalOpen}
        onClose={() => setUninstallModalOpen(false)}
      />
    </form>
  );
}
