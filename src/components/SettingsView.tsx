import { useEffect, useRef, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  SvBellIcon,
  SvCheckIcon,
  SvChevronIcon,
  SvDiskIcon,
  SvFolderIcon,
  SvGlobeIcon,
  SvImportIcon,
  SvLogsIcon,
  SvRefreshIcon,
  SvShieldIcon,
  SvSparklesIcon,
  SvTrashIcon,
  SvWrenchIcon,
} from "./icons/StreamVaultIcons";
import {
  COLOR_MODE_OPTIONS,
  DESIGN_STYLE_OPTIONS,
  GLASS_ACCENT_PRESETS,
  DEFAULT_GLASS_OPACITY,
  GLASS_OPACITY_MIN,
  GLASS_OPACITY_MAX,
  contrastInkForHex,
  isValidHexColor,
  resolveGlassAccentHex,
  type ColorModePreference,
  type DesignStyle,
  type ResolvedColorMode,
} from "../hooks/useTheme";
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
import { formatBytes, formatDateTime, formatError } from "../lib/format";
import { ToggleSwitch } from "./ui/ToggleSwitch";
import { UninstallAppModal } from "./UninstallAppModal";
import { StorageAutomationSection } from "./settings/StorageAutomationSection";
import { NotificationSettingsSection } from "./settings/NotificationSettingsSection";
import { CloudSyncSettingsSection } from "./settings/CloudSyncSettingsSection";
import { PrivacyBossPinSection } from "./settings/PrivacyBossPinSection";
import type { AppUpdaterState } from "../hooks/useAppUpdater";

export type SettingsCategory =
  | "appearance"
  | "recording"
  | "cloud"
  | "notifications"
  | "privacy"
  | "accounts"
  | "engines"
  | "network"
  | "system";

interface SettingsViewProps {
  settings: AppSettings;
  engineStatus: EngineStatus;
  supportedPlatforms: PlatformSpec[];
  initialCategory?: SettingsCategory;
  initialCategoryKey?: number;
  onSaveSettings: (s: AppSettings) => Promise<void>;
  onToggleAutoStart: (enabled: boolean) => Promise<void>;
  onRefreshEngine: (checkRemoteUpdates?: boolean) => Promise<EngineStatus | void>;
  onDownloadYtdlp: () => Promise<string>;
  onDownloadFfmpeg: () => Promise<string>;
  onOpenPlatformLogin?: (platform: Platform, isRelogin?: boolean) => void;
  onLogoutPlatformAuth?: (platform: Platform) => Promise<void>;
  onSettingsUpdated?: (updated: AppSettings) => void;
  onLockApp?: () => void;
  updater: AppUpdaterState;
  designStyle?: DesignStyle;
  colorMode?: ColorModePreference;
  resolvedMode?: ResolvedColorMode;
  glassAccent?: string;
  glassBlur?: boolean;
  glassOpacity?: number;
  onChangeStyle?: (style: DesignStyle) => void;
  onChangeColorMode?: (mode: ColorModePreference) => void;
  onChangeGlassAccent?: (accent: string) => void;
  onChangeGlassBlur?: (enabled: boolean) => void;
  onChangeGlassOpacity?: (opacity: number) => void;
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
  initialCategory,
  initialCategoryKey,
  onSaveSettings,
  onToggleAutoStart,
  onRefreshEngine,
  onDownloadYtdlp,
  onDownloadFfmpeg,
  onOpenPlatformLogin,
  onLogoutPlatformAuth,
  onSettingsUpdated,
  onLockApp,
  updater,
  designStyle = "glass",
  colorMode = "dark",
  resolvedMode = "dark",
  glassAccent = "default",
  glassBlur = false,
  glassOpacity = DEFAULT_GLASS_OPACITY,
  onChangeStyle,
  onChangeColorMode,
  onChangeGlassAccent,
  onChangeGlassBlur,
  onChangeGlassOpacity,
}: SettingsViewProps) {
  const [activeCategory, setActiveCategory] = useState<SettingsCategory>(
    initialCategory ?? "recording"
  );
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [selectedPlatform, setSelectedPlatform] =
    useState<Platform>("youtube");
  const [loginPickerPlatform, setLoginPickerPlatform] =
    useState<Platform>("tiktok");
  const [loggingOutPlatform, setLoggingOutPlatform] =
    useState<Platform | null>(null);
  const [showAdvancedPlatformOverrides, setShowAdvancedPlatformOverrides] =
    useState(false);
  const [autoSaveState, setAutoSaveState] = useState<
    "idle" | "pending" | "saving" | "saved" | "error"
  >("idle");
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
    analysisCache: true,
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
  const latestDraftRef = useRef<AppSettings>(settings);
  const onSaveSettingsRef = useRef(onSaveSettings);
  const dirtyRef = useRef<boolean>(false);
  const saveSeqRef = useRef<number>(0);
  const inFlightSaveRef = useRef<boolean>(false);
  const autoSaveTimerRef = useRef<number | null>(null);
  const savedBadgeTimerRef = useRef<number | null>(null);
  const mountedRef = useRef<boolean>(true);
  const engineScanTimerRef = useRef<number | null>(null);

  useEffect(() => {
    onSaveSettingsRef.current = onSaveSettings;
  }, [onSaveSettings]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (engineScanTimerRef.current !== null) {
        window.clearTimeout(engineScanTimerRef.current);
      }
      if (autoSaveTimerRef.current !== null) {
        window.clearTimeout(autoSaveTimerRef.current);
        autoSaveTimerRef.current = null;
      }
      if (savedBadgeTimerRef.current !== null) {
        window.clearTimeout(savedBadgeTimerRef.current);
        savedBadgeTimerRef.current = null;
      }
      if (dirtyRef.current && !inFlightSaveRef.current) {
        dirtyRef.current = false;
        void Promise.resolve(
          onSaveSettingsRef.current(latestDraftRef.current)
        ).catch(() => {});
      }
    };
  }, []);

  const scheduleSavedReset = () => {
    if (savedBadgeTimerRef.current !== null) {
      window.clearTimeout(savedBadgeTimerRef.current);
    }
    savedBadgeTimerRef.current = window.setTimeout(() => {
      savedBadgeTimerRef.current = null;
      if (mountedRef.current) {
        setAutoSaveState((prev) => (prev === "saved" ? "idle" : prev));
      }
    }, 2200);
  };

  const flushAutoSave = async () => {
    if (autoSaveTimerRef.current !== null) {
      window.clearTimeout(autoSaveTimerRef.current);
      autoSaveTimerRef.current = null;
    }
    if (inFlightSaveRef.current || !dirtyRef.current) return;

    inFlightSaveRef.current = true;
    try {
      while (dirtyRef.current) {
        const targetSeq = saveSeqRef.current;
        const snapshot = latestDraftRef.current;
        if (mountedRef.current) {
          setAutoSaveState("saving");
        }
        try {
          await onSaveSettingsRef.current(snapshot);
          lastSyncedJsonRef.current = JSON.stringify(snapshot);
          if (saveSeqRef.current === targetSeq) {
            dirtyRef.current = false;
            if (mountedRef.current) {
              setNotice((prev) => (prev?.type === "err" ? null : prev));
              setAutoSaveState("saved");
              scheduleSavedReset();
            }
            break;
          }
        } catch (err) {
          if (mountedRef.current) {
            setAutoSaveState("error");
            setNotice({
              type: "err",
              text: formatError(err),
            });
          }
          break;
        }
      }
    } finally {
      inFlightSaveRef.current = false;
    }
  };

  const updateDraft = (updater: (prev: AppSettings) => AppSettings) => {
    const next = updater(latestDraftRef.current);
    latestDraftRef.current = next;
    dirtyRef.current = true;
    saveSeqRef.current += 1;
    setDraft(next);
    setAutoSaveState("pending");
    if (savedBadgeTimerRef.current !== null) {
      window.clearTimeout(savedBadgeTimerRef.current);
      savedBadgeTimerRef.current = null;
    }
    if (autoSaveTimerRef.current !== null) {
      window.clearTimeout(autoSaveTimerRef.current);
    }
    autoSaveTimerRef.current = window.setTimeout(() => {
      autoSaveTimerRef.current = null;
      void flushAutoSave();
    }, 600);
  };

  useEffect(() => {
    const prev = lastSettingsRef.current;
    const sameShallow =
      prev === settings ||
      (prev.saveDir === settings.saveDir &&
        prev.scratchDir === settings.scratchDir &&
        prev.scratchMinFreeGb === settings.scratchMinFreeGb &&
        prev.proxyMaxCacheGb === settings.proxyMaxCacheGb &&
        prev.maxConcurrentFinalizes === settings.maxConcurrentFinalizes &&
        prev.internetSpeedMbps === settings.internetSpeedMbps &&
        prev.minDurationSkipSplitAndRecovery ===
          settings.minDurationSkipSplitAndRecovery &&
        prev.defaultResolution === settings.defaultResolution &&
        prev.defaultRecordMode === settings.defaultRecordMode &&
        prev.pollIntervalSecs === settings.pollIntervalSecs &&
        prev.gracePeriodSecs === settings.gracePeriodSecs &&
        prev.minRecordingDurationSecs === settings.minRecordingDurationSecs &&
        prev.maxConcurrentRecordings === settings.maxConcurrentRecordings &&
        prev.minFreeDiskGb === settings.minFreeDiskGb &&
        prev.maxFolderSizeGb === settings.maxFolderSizeGb &&
        prev.folderLayoutPreset === settings.folderLayoutPreset &&
        prev.filenameTemplate === settings.filenameTemplate &&
        prev.autoSplitMaxMinutes === settings.autoSplitMaxMinutes &&
        prev.autoSplitMaxMb === settings.autoSplitMaxMb &&
        prev.autoPruneEnabled === settings.autoPruneEnabled &&
        prev.autoPruneTargetPercent === settings.autoPruneTargetPercent &&
        prev.autoPruneMaxAgeDays === settings.autoPruneMaxAgeDays &&
        JSON.stringify(prev.notifications ?? {}) ===
          JSON.stringify(settings.notifications ?? {}) &&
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
        prev.autoUpdateTools === settings.autoUpdateTools &&
        prev.autoSelfHealEnabled === settings.autoSelfHealEnabled &&
        prev.lastToolsUpdateCheckAt === settings.lastToolsUpdateCheckAt &&
        JSON.stringify(prev.cloudSync ?? {}) ===
          JSON.stringify(settings.cloudSync ?? {}) &&
        prev.bossKeyEnabled === settings.bossKeyEnabled &&
        prev.bossKeyShortcut === settings.bossKeyShortcut &&
        prev.appPinEnabled === settings.appPinEnabled &&
        prev.pinIdleLockMinutes === settings.pinIdleLockMinutes &&
        prev.pinLockOnBossKey === settings.pinLockOnBossKey &&
        prev.ffmpegPathOverride === settings.ffmpegPathOverride &&
        prev.ytdlpPathOverride === settings.ytdlpPathOverride &&
        prev.streamlinkPathOverride === settings.streamlinkPathOverride &&
        prev.globalProxyUrl === settings.globalProxyUrl &&
        prev.adultProxyUrl === settings.adultProxyUrl &&
        prev.forceIpv4 === settings.forceIpv4 &&
        prev.useSystemProxy === settings.useSystemProxy &&
        prev.autoCookieOnDemand === settings.autoCookieOnDemand &&
        prev.globalCookiesPath === settings.globalCookiesPath &&
        prev.globalCookiesFromBrowser === settings.globalCookiesFromBrowser &&
        JSON.stringify(prev.platformAuthSessions ?? {}) ===
          JSON.stringify(settings.platformAuthSessions ?? {}) &&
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
      latestDraftRef.current = settings;
      setDraft(settings);
    } else {
      // Preserve unsaved form edits while syncing externally mutated flags
      const merged: AppSettings = {
        ...latestDraftRef.current,
        autoStart: settings.autoStart,
        globalMonitoringPaused: settings.globalMonitoringPaused,
        alertMaskDetails: settings.alertMaskDetails,
        alertSoundEnabled: settings.alertSoundEnabled,
        liveScreenshotEnabled: settings.liveScreenshotEnabled,
        autoCleanupJunk: settings.autoCleanupJunk,
        autoCheckUpdates: settings.autoCheckUpdates,
        skippedUpdateVersion: settings.skippedUpdateVersion,
        autoUpdateTools: settings.autoUpdateTools,
        autoSelfHealEnabled: settings.autoSelfHealEnabled,
        lastToolsUpdateCheckAt: settings.lastToolsUpdateCheckAt,
        bossKeyEnabled: settings.bossKeyEnabled,
        bossKeyShortcut: settings.bossKeyShortcut,
        appPinEnabled: settings.appPinEnabled,
        pinIdleLockMinutes: settings.pinIdleLockMinutes,
        pinLockOnBossKey: settings.pinLockOnBossKey,
        minimizeToTray: settings.minimizeToTray,
        discreetMode: settings.discreetMode,
        ghostMode: settings.ghostMode,
        autoCookieOnDemand: settings.autoCookieOnDemand,
        platformAuthSessions: settings.platformAuthSessions ?? {},
      };
      latestDraftRef.current = merged;
      setDraft(merged);
    }
  }, [settings]);

  useEffect(() => {
    if (initialCategory) {
      setActiveCategory(initialCategory);
    }
  }, [initialCategory, initialCategoryKey]);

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

  const pickGlobalCookiesFile = async () => {
    try {
      const selected = await openDialog({
        directory: false,
        multiple: false,
        filters: [{ name: "Cookies TXT", extensions: ["txt"] }],
        title: "Chọn file cookies.txt dùng chung toàn ứng dụng",
      });
      if (typeof selected === "string") {
        updateDraft((prev) => ({ ...prev, globalCookiesPath: selected }));
      }
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    }
  };

  const handleLogoutPlatform = async (platform: Platform) => {
    if (!onLogoutPlatformAuth) return;
    setLoggingOutPlatform(platform);
    setNotice(null);
    try {
      await onLogoutPlatformAuth(platform);
      const spec = supportedPlatforms.find((p) => p.id === platform);
      setNotice({
        type: "ok",
        text: `Đã đăng xuất và xóa phiên cookie của ${spec?.label ?? platform}.`,
      });
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setLoggingOutPlatform(null);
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
    await flushAutoSave();
  };

  const handleImmediateToggle = async (
    key:
      | "alertMaskDetails"
      | "alertSoundEnabled"
      | "liveScreenshotEnabled"
      | "autoCleanupJunk"
      | "autoCheckUpdates"
      | "autoUpdateTools"
      | "minimizeToTray"
      | "discreetMode"
      | "ghostMode"
      | "autoCookieOnDemand",
    enabled: boolean
  ) => {
    if (autoSaveTimerRef.current !== null) {
      window.clearTimeout(autoSaveTimerRef.current);
      autoSaveTimerRef.current = null;
    }
    const prevDraft = latestDraftRef.current;
    const patch: Partial<AppSettings> =
      key === "ghostMode" && enabled
        ? { ghostMode: true, autoStart: true, minimizeToTray: true }
        : { [key]: enabled };

    const prevVal = prevDraft[key];
    const nextDraft: AppSettings = { ...prevDraft, ...patch };
    latestDraftRef.current = nextDraft;
    setDraft(nextDraft);
    setSavingToggleKey(key);
    setAutoSaveState("saving");
    setNotice(null);

    try {
      // Wait for any in-flight save loop to settle so toggles don't race against auto-save.
      let waitLoops = 0;
      while (inFlightSaveRef.current && waitLoops < 100) {
        await new Promise((r) => window.setTimeout(r, 20));
        waitLoops += 1;
      }
      const baseToSave: AppSettings = { ...latestDraftRef.current, ...patch };
      const targetSeq = saveSeqRef.current + 1;
      saveSeqRef.current = targetSeq;
      latestDraftRef.current = baseToSave;
      lastSyncedJsonRef.current = JSON.stringify(baseToSave);
      inFlightSaveRef.current = true;
      try {
        await onSaveSettingsRef.current(baseToSave);
      } finally {
        inFlightSaveRef.current = false;
      }
      if (saveSeqRef.current === targetSeq) {
        dirtyRef.current = false;
        if (mountedRef.current) {
          setAutoSaveState("saved");
          scheduleSavedReset();
        }
      }
      if (key === "ghostMode") {
        setNotice({
          type: "ok",
          text: enabled
            ? "Đã bật Chế độ Bóng Ma: tự động ghi hình ngầm không cần duyệt và tắt toàn bộ thông báo."
            : "Đã tắt Chế độ Bóng Ma. Cài đặt xét duyệt và thông báo trước đó đã được khôi phục.",
        });
      }
    } catch (err) {
      inFlightSaveRef.current = false;
      const reverted: AppSettings =
        key === "ghostMode" && enabled
          ? {
              ...latestDraftRef.current,
              ghostMode: prevDraft.ghostMode,
              autoStart: prevDraft.autoStart,
              minimizeToTray: prevDraft.minimizeToTray,
            }
          : { ...latestDraftRef.current, [key]: prevVal };
      latestDraftRef.current = reverted;
      setDraft(reverted);
      lastSyncedJsonRef.current = JSON.stringify(settings);
      setAutoSaveState("error");
      setNotice({
        type: "err",
        text: formatError(err),
      });
    } finally {
      setSavingToggleKey(null);
    }
  };

  const handleToggleAutoStart = async (enabled: boolean) => {
    const prev = latestDraftRef.current.autoStart;
    const nextDraft = { ...latestDraftRef.current, autoStart: enabled };
    latestDraftRef.current = nextDraft;
    setDraft(nextDraft);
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
      setDraft((p) => {
        const reverted = { ...p, autoStart: prev };
        latestDraftRef.current = reverted;
        return reverted;
      });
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
        onRefreshEngine(true),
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
    if (autoSaveTimerRef.current !== null) {
      window.clearTimeout(autoSaveTimerRef.current);
      autoSaveTimerRef.current = null;
    }
    const prevDraft = latestDraftRef.current;
    const normalized = nextPath?.trim() ? nextPath.trim() : null;
    const patch = { [key]: normalized };
    const nextDraft: AppSettings = { ...prevDraft, ...patch };
    const targetSeq = saveSeqRef.current + 1;
    saveSeqRef.current = targetSeq;
    latestDraftRef.current = nextDraft;
    setDraft(nextDraft);
    setSavingToolOverride(key);
    setNotice(null);

    try {
      lastSyncedJsonRef.current = JSON.stringify(nextDraft);
      await onSaveSettings(nextDraft);
      if (saveSeqRef.current === targetSeq) {
        dirtyRef.current = false;
      }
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
      latestDraftRef.current = prevDraft;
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
        await flushAutoSave();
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
    if (activeCategory !== "system") return;
    void handleScanJunk();
  }, [activeCategory, settings.saveDir]);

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

  const categories: {
    id: SettingsCategory;
    label: string;
    icon: typeof SvFolderIcon;
  }[] = [
    { id: "appearance", label: "Giao diện", icon: SvSparklesIcon },
    { id: "recording", label: "Ghi hình & Lưu trữ", icon: SvFolderIcon },
    { id: "cloud", label: "Đồng bộ Cloud", icon: SvGlobeIcon },
    { id: "notifications", label: "Thông báo từ xa", icon: SvBellIcon },
    { id: "privacy", label: "Thông báo & Riêng tư", icon: SvShieldIcon },
    { id: "accounts", label: "Tài khoản & Cookie", icon: SvImportIcon },
    { id: "engines", label: "Công cụ ghi hình", icon: SvWrenchIcon },
    { id: "network", label: "Mạng & Proxy", icon: SvGlobeIcon },
    { id: "system", label: "Hệ thống & Bảo trì", icon: SvDiskIcon },
  ];

  const loginablePlatforms = supportedPlatforms.filter(
    (p) => p.supportsInAppLogin !== false && p.id !== "directStream" && p.id !== "generic"
  );
  const authSessionsEntries = Object.entries(
    settings.platformAuthSessions ?? {}
  ).filter((entry): entry is [Platform, NonNullable<AppSettings["platformAuthSessions"][Platform]>] =>
    Boolean(entry[1])
  );
  const customOverrideCount = supportedPlatforms.filter((pl) => {
    const cfg = draft.platforms[pl.id];
    if (!cfg) return false;
    return Boolean(
      cfg.cookiesPath?.trim() ||
        cfg.cookiesFromBrowser?.trim() ||
        cfg.proxyUrl?.trim() ||
        cfg.impersonateBrowser !== pl.defaultImpersonate
    );
  }).length;

  const limitBytes =
    draft.maxFolderSizeGb > 0
      ? draft.maxFolderSizeGb * 1024 * 1024 * 1024
      : 0;
  const folderOverLimit =
    limitBytes > 0 && engineStatus.saveDirUsedBytes > limitBytes;

  return (
    <form
      onSubmit={handleSave}
      className="flex-1 min-h-0 flex overflow-hidden"
    >
      {/* Left Category Navigation */}
      <nav
        aria-label="Nhóm cài đặt"
        className="w-[224px] shrink-0 border-r border-[var(--sv-border)] px-3 py-5 flex flex-col gap-1 overflow-y-auto"
      >
        <div className="px-2.5 pb-3 space-y-1">
          <div className="text-[19px] font-bold tracking-tight text-[var(--sv-ink)]">
            Cài đặt
          </div>
          <div
            aria-live="polite"
            className="min-h-[18px] flex items-center gap-1.5 text-[11px]"
          >
            {autoSaveState === "pending" || autoSaveState === "saving" ? (
              <span className="inline-flex items-center gap-1 text-[var(--sv-accent)]">
                <SvRefreshIcon className="w-3 h-3 animate-spin" />
                <span>Đang lưu...</span>
              </span>
            ) : autoSaveState === "saved" ? (
              <span className="inline-flex items-center gap-1 text-[var(--sv-ok)]">
                <SvCheckIcon className="w-3 h-3" />
                <span>Đã tự động lưu</span>
              </span>
            ) : autoSaveState === "error" ? (
              <span className="inline-flex items-center gap-1.5 text-[var(--sv-rec)]">
                <span>Chưa lưu được</span>
                <button
                  type="button"
                  onClick={() => void flushAutoSave()}
                  className="underline underline-offset-2 font-medium cursor-pointer hover:opacity-80"
                >
                  Thử lại
                </button>
              </span>
            ) : (
              <span className="text-[var(--sv-ink-3)]">
                Tự động lưu thay đổi
              </span>
            )}
          </div>
        </div>

        <div className="relative flex flex-col gap-0.5">
          {(() => {
            const activeCatIdx = categories.findIndex((c) => c.id === activeCategory);
            return activeCatIdx >= 0 ? (
              <span
                aria-hidden="true"
                className="sv-nav-indicator"
                style={{
                  transform: `translate3d(0, ${activeCatIdx * 40}px, 0)`,
                }}
              />
            ) : null;
          })()}
          {categories.map((cat) => {
            const Icon = cat.icon;
            const active = activeCategory === cat.id;
            return (
              <button
                key={cat.id}
                type="button"
                aria-current={active ? "true" : undefined}
                onClick={() => setActiveCategory(cat.id)}
                className={`relative z-10 w-full h-[38px] px-3 rounded-[11px] flex items-center gap-2.5 text-[13px] transition-[color,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] active:scale-[0.98] cursor-pointer text-left ${
                  active
                    ? "text-[var(--sv-ink)] font-semibold"
                    : "text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] font-medium"
                }`}
              >
                <Icon
                  className={`relative z-10 w-4 h-4 shrink-0 ${
                    active ? "text-[var(--sv-accent)]" : ""
                  }`}
                />
                <span className="relative z-10 truncate">{cat.label}</span>
              </button>
            );
          })}
        </div>
      </nav>

      {/* Right Focused Settings Pane */}
      <div className="flex-1 min-w-0 overflow-y-auto px-8 py-6 pb-12">
        <div
          key={activeCategory}
          className="max-w-[700px] space-y-5 pb-10 sv-view-enter"
        >
          {notice && (
            <div
              role="status"
              className={`px-4 py-2.5 rounded-[11px] sv-banner text-xs font-medium ${
                notice.type === "ok" ? "sv-banner-ok" : "sv-banner-rec"
              }`}
            >
              {notice.text}
            </div>
          )}

          {/* 1. GIAO DIỆN (2-Axis: Independent Color Mode × Design Style) */}
          {activeCategory === "appearance" && (
            <>
              <div className="pb-3 border-b border-[var(--sv-border)]">
                <h1 className="text-[19px] font-bold tracking-tight text-[var(--sv-ink)]">
                  Giao diện
                </h1>
                <p className="text-xs text-[var(--sv-ink-3)] mt-1">
                  Phong cách thiết kế và chế độ Sáng/Tối hoạt động độc lập. Mỗi phong cách có đủ bản Sáng và Tối riêng.
                </p>
              </div>

              {/* Part A: Color Mode */}
              <section className="rounded-[13px] sv-card p-4 flex items-center justify-between gap-4 flex-wrap">
                <div className="min-w-[180px] flex-1">
                  <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                    Chế độ màu
                  </div>
                  <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                    Giữ nguyên phong cách đang chọn khi đổi Sáng / Tối.
                  </div>
                </div>
                <div
                  role="group"
                  aria-label="Chọn chế độ màu"
                  className="relative grid grid-cols-3 items-center p-1 rounded-[10px] sv-well w-full sm:w-auto sm:min-w-[296px] max-w-full shrink-0"
                >
                  {(() => {
                    const activeIdx = Math.max(
                      0,
                      COLOR_MODE_OPTIONS.findIndex((o) => o.id === colorMode)
                    );
                    return (
                      <span
                        aria-hidden="true"
                        className="sv-segmented-thumb"
                        style={{
                          width: "calc((100% - 8px) / 3)",
                          transform: `translate3d(calc(${activeIdx} * 100%), 0, 0)`,
                        }}
                      />
                    );
                  })()}
                  {COLOR_MODE_OPTIONS.map((opt) => {
                    const active = colorMode === opt.id;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        onClick={() => onChangeColorMode?.(opt.id)}
                        aria-pressed={active}
                        className={`relative z-10 px-3 py-1.5 rounded-[7px] text-xs font-medium text-center transition-colors cursor-pointer whitespace-nowrap ${
                          active
                            ? "text-[var(--sv-ink)] font-semibold"
                            : "text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)]"
                        }`}
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>
              </section>

              {/* Part B: Design Styles (2×2 Grid) */}
              <div className="space-y-2.5">
                <div className="flex items-center justify-between">
                  <h2 className="text-[13px] font-semibold text-[var(--sv-ink)]">
                    Phong cách thiết kế
                  </h2>
                  <span className="text-[11px] text-[var(--sv-ink-3)]">
                    Đang xem bản {resolvedMode === "dark" ? "Tối" : "Sáng"}
                  </span>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  {DESIGN_STYLE_OPTIONS.map((opt) => {
                    const selected = designStyle === opt.id;
                    const basePreview = opt.preview[resolvedMode];
                    const liveGlassAccent =
                      opt.id === "glass"
                        ? resolveGlassAccentHex(glassAccent, resolvedMode)
                        : null;
                    const p = liveGlassAccent
                      ? { ...basePreview, accent: liveGlassAccent }
                      : basePreview;
                    const isAnime = opt.id === "anime";
                    const isMono = opt.id === "monochrome";
                    const isArt = opt.id === "art";
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        onClick={() => onChangeStyle?.(opt.id)}
                        aria-pressed={selected}
                        className={`group sv-style-card relative text-left rounded-[13px] p-3 border cursor-pointer space-y-2.5 ${
                          selected
                            ? "border-[var(--sv-accent)] bg-[var(--sv-glass-card-hover)]"
                            : "sv-card hover:border-[var(--sv-border-strong)]"
                        }`}
                      >
                        {/* Clean miniature UI skeleton preview synced to current Light/Dark mode */}
                        <div
                          className="h-[88px] p-2.5 flex gap-2 overflow-hidden transition-colors"
                          style={{
                            backgroundColor: p.bg,
                            backgroundImage: p.dotPattern,
                            backgroundSize: isAnime ? "10px 10px" : "14px 14px",
                            borderRadius: p.radius,
                            border: `${isAnime ? "1.5px" : "1px"} solid ${p.border}`,
                          }}
                        >
                          <div
                            className="w-10 h-full shrink-0 p-1.5 flex flex-col gap-1.5"
                            style={{
                              background: p.surface,
                              borderRadius: p.radius,
                              border: `${isAnime ? "1.5px" : "1px"} solid ${p.border}`,
                              boxShadow: p.shadow,
                            }}
                          >
                            <span
                              className="w-full h-1.5 rounded-full opacity-90"
                              style={{ background: p.accent }}
                            />
                            <span
                              className="w-4/5 h-1 rounded-full opacity-25"
                              style={{ background: p.ink }}
                            />
                            <span
                              className="w-3/5 h-1 rounded-full opacity-18"
                              style={{ background: p.ink }}
                            />
                          </div>

                          <div
                            className="flex-1 flex flex-col gap-1.5 min-w-0"
                          >
                            <div
                              className="flex-1 p-2 flex flex-col justify-between"
                              style={{
                                backgroundColor: p.surface,
                                borderRadius: p.radius,
                                border: `${isAnime ? "1.5px" : "1px"} solid ${p.border}`,
                                boxShadow: p.shadow,
                                backgroundImage: isArt
                                  ? "linear-gradient(90deg, #ff2291 0%, #c8ff00 50%, #00f0ff 100%)"
                                  : undefined,
                                backgroundSize: isArt ? "100% 2.5px" : undefined,
                                backgroundRepeat: isArt ? "no-repeat" : undefined,
                                backgroundPosition: isArt ? "top left" : undefined,
                              }}
                            >
                              <div className="flex items-center justify-between gap-2">
                                <span
                                  className="h-1.5 w-16 rounded-full opacity-65"
                                  style={{ background: p.ink }}
                                />
                                <span
                                  className="w-1.5 h-1.5 rounded-full shrink-0"
                                  style={{ background: p.accent }}
                                />
                              </div>
                              <div className="flex items-center justify-between gap-2">
                                <span
                                  className="h-1.5 flex-1 rounded-full opacity-16"
                                  style={{ background: p.ink }}
                                />
                                <span
                                  className="h-3 w-9 shrink-0 origin-right transition-transform duration-150 group-hover:scale-x-110"
                                  style={{
                                    background: p.accent,
                                    borderRadius: isArt
                                      ? "2px 6px 2px 6px"
                                      : isMono
                                      ? "2px"
                                      : isAnime
                                      ? "4px"
                                      : "9999px",
                                  }}
                                />
                              </div>
                            </div>
                          </div>
                        </div>

                        <div className="flex items-start justify-between gap-2">
                          <div className="min-w-0">
                            <div className="flex items-center gap-2 flex-wrap">
                              <span
                                className="text-[13.5px] font-semibold text-[var(--sv-ink)]"
                                style={
                                  isArt || isAnime
                                    ? {
                                        fontFamily:
                                          '"Bricolage Grotesque", "Be Vietnam Pro", sans-serif',
                                        fontWeight: 700,
                                      }
                                    : undefined
                                }
                              >
                                {opt.name}
                              </span>
                              <span className="sv-plat-tag text-[10px] px-1.5 py-[1px] rounded-[5px] font-medium">
                                {opt.badge}
                              </span>
                            </div>
                            <div className="text-[11px] text-[var(--sv-ink-3)] mt-0.5 leading-snug">
                              {opt.subtitle}
                            </div>
                          </div>
                          <span
                            className={`w-5 h-5 rounded-full flex items-center justify-center shrink-0 transition-[transform,opacity,background-color] duration-150 ${
                              selected
                                ? "bg-[var(--sv-accent)] text-[var(--sv-ink-inv)] scale-100 opacity-100"
                                : "scale-75 opacity-0 pointer-events-none"
                            }`}
                          >
                            <SvCheckIcon className="w-3 h-3" />
                          </span>
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Part C: Liquid Glass Customizer (Accent Colors + Native Windows Backdrop) */}
              {designStyle === "glass" && (() => {
                const isCustomHex =
                  glassAccent !== "default" &&
                  !GLASS_ACCENT_PRESETS.some((pr) => pr.id === glassAccent) &&
                  isValidHexColor(glassAccent);
                const currentHex =
                  resolveGlassAccentHex(glassAccent, resolvedMode) ??
                  (resolvedMode === "dark" ? "#4c8bf5" : "#2563eb");

                return (
                  <section className="rounded-[13px] sv-card overflow-hidden divide-y divide-[var(--sv-border)] sv-view-enter">
                    {/* Accent Color Row */}
                    <div className="p-4 space-y-3">
                      <div className="flex items-center justify-between gap-2 flex-wrap">
                        <div>
                          <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                            Màu chủ đạo Liquid Glass
                          </div>
                          <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                            Chọn màu nhấn sẵn hoặc pha màu tùy thích cho nút, viền focus và nền dịu.
                          </div>
                        </div>
                        {glassAccent !== "default" && (
                          <button
                            type="button"
                            onClick={() => onChangeGlassAccent?.("default")}
                            className="sv-btn h-[26px] px-2.5 text-[11px]"
                          >
                            Mặc định
                          </button>
                        )}
                      </div>

                      <div className="flex items-center gap-2 flex-wrap">
                        {GLASS_ACCENT_PRESETS.map((preset) => {
                          const active = glassAccent === preset.id;
                          const hex =
                            resolvedMode === "dark"
                              ? preset.darkHex
                              : preset.lightHex;
                          return (
                            <button
                              key={preset.id}
                              type="button"
                              onClick={() => onChangeGlassAccent?.(preset.id)}
                              title={preset.label}
                              aria-label={`Màu ${preset.label}`}
                              aria-pressed={active}
                              className={`group relative w-7 h-7 rounded-full flex items-center justify-center transition-transform duration-150 cursor-pointer hover:scale-110 active:scale-95 ${
                                active
                                  ? "ring-2 ring-[var(--sv-ink)] ring-offset-2 ring-offset-[var(--sv-bg-surface)]"
                                  : "border border-white/15"
                              }`}
                              style={{ backgroundColor: hex }}
                            >
                              {active && (
                                <SvCheckIcon
                                  className="w-3.5 h-3.5"
                                  style={{ color: contrastInkForHex(hex) }}
                                />
                              )}
                            </button>
                          );
                        })}

                        {/* Free custom hex color picker */}
                        <label
                          title="Chọn màu tùy thích bất kỳ"
                          className={`sv-btn h-[30px] px-2.5 text-xs gap-2 cursor-pointer ${
                            isCustomHex ? "sv-btn-active" : ""
                          }`}
                        >
                          <span
                            className="w-3.5 h-3.5 rounded-full border border-white/25 shrink-0"
                            style={{ backgroundColor: currentHex }}
                          />
                          <span className="font-mono text-[11px] uppercase">
                            {isCustomHex ? glassAccent : "Tùy chọn"}
                          </span>
                          <input
                            type="color"
                            value={currentHex}
                            onChange={(e) =>
                              onChangeGlassAccent?.(e.target.value)
                            }
                            aria-label="Chọn mã màu tùy thích cho Liquid Glass"
                            className="sr-only"
                          />
                        </label>
                      </div>
                    </div>

                    {/* Native Windows Backdrop Row */}
                    <div className="p-4">
                      <div className="flex items-center justify-between gap-4">
                        <div className="min-w-0">
                          <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                            Kính mờ xuyên nền
                          </div>
                          <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                            Làm trong suốt nhẹ vỏ nền ngoài và phủ lớp mờ bảo vệ độ đọc trên thanh bên.
                          </div>
                        </div>

                        <ToggleSwitch
                          checked={glassBlur}
                          onChange={(checked) => onChangeGlassBlur?.(checked)}
                          ariaLabel="Bật kính mờ xuyên nền"
                        />
                      </div>

                      <div
                        className="sv-accordion"
                        data-open={glassBlur ? "true" : "false"}
                      >
                        <div className="sv-accordion-inner">
                          <div className="pt-3 mt-3 border-t border-[var(--sv-border)] space-y-2">
                            <div className="flex items-center justify-between gap-2">
                              <span className="text-xs font-medium text-[var(--sv-ink-2)]">
                                Độ mờ đục thanh bên
                              </span>
                              <span className="text-xs font-num tabular-nums text-[var(--sv-ink)]">
                                {glassOpacity}%
                              </span>
                            </div>
                            <input
                              type="range"
                              min={GLASS_OPACITY_MIN}
                              max={GLASS_OPACITY_MAX}
                              step={1}
                              value={glassOpacity}
                              onChange={(e) =>
                                onChangeGlassOpacity?.(Number(e.target.value))
                              }
                              aria-label="Điều chỉnh độ mờ đục kính mờ"
                              className="sv-range w-full"
                            />
                            <div className="flex items-center justify-between text-[10.5px] text-[var(--sv-ink-3)]">
                              <span>Thoáng hơn ({GLASS_OPACITY_MIN}%)</span>
                              <span>Rõ nét nhất ({GLASS_OPACITY_MAX}%)</span>
                            </div>
                          </div>
                        </div>
                      </div>
                    </div>
                  </section>
                );
              })()}
            </>
          )}

          {/* 2. GHI HÌNH & LƯU TRỮ */}
          {activeCategory === "recording" && (
            <>
              <div className="pb-3 border-b border-[var(--sv-border)]">
                <h1 className="text-[19px] font-bold tracking-tight text-[var(--sv-ink)]">
                  Ghi hình & Lưu trữ
                </h1>
                <p className="text-xs text-[var(--sv-ink-3)] mt-1">
                  Thiết lập thư mục lưu MP4, chất lượng mặc định, ngưỡng bảo vệ ổ đĩa và ảnh chụp xem nhanh.
                </p>
              </div>

              <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
                <div className="p-4 flex items-center justify-between gap-4 flex-wrap">
                  <div className="min-w-0 flex-1">
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Thư mục lưu video
                    </div>
                    <input
                      type="text"
                      value={draft.saveDir}
                      onChange={(e) =>
                        updateDraft((p) => ({ ...p, saveDir: e.target.value }))
                      }
                      aria-label="Thư mục lưu video"
                      className="sv-input w-full mt-2 h-[32px] px-2.5 rounded-[9px] text-xs font-mono"
                    />
                  </div>
                  <button
                    type="button"
                    onClick={pickSaveDir}
                    className="sv-btn h-[32px] px-3 text-xs shrink-0 self-end"
                  >
                    <SvFolderIcon className="w-3.5 h-3.5" />
                    <span>Chọn</span>
                  </button>
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Độ phân giải mặc định
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Áp dụng cho kênh không đặt giới hạn riêng.
                    </div>
                  </div>
                  <select
                    value={draft.defaultResolution}
                    onChange={(e) =>
                      updateDraft((p) => ({
                        ...p,
                        defaultResolution: e.target.value as ResolutionCap,
                      }))
                    }
                    className="sv-input rounded-[10px] text-xs"
                  >
                    <option value="best">Cao nhất (Gốc)</option>
                    <option value="1080p">Tối đa 1080p</option>
                    <option value="720p">Tối đa 720p</option>
                    <option value="480p">Tối đa 480p</option>
                    <option value="360p">Tối đa 360p</option>
                  </select>
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Chế độ khi phát hiện livestream
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Tự động quay ngay hoặc hỏi xác nhận trước.
                    </div>
                  </div>
                  <select
                    value={draft.defaultRecordMode}
                    onChange={(e) =>
                      updateDraft((p) => ({
                        ...p,
                        defaultRecordMode: e.target.value as RecordMode,
                      }))
                    }
                    className="sv-input rounded-[10px] text-xs"
                  >
                    <option value="askApproval">Hỏi duyệt trước</option>
                    <option value="auto">Tự động quay</option>
                  </select>
                </div>

                <div className="p-4 grid grid-cols-1 sm:grid-cols-3 gap-3">
                  <label className="space-y-1 block">
                    <span className="text-xs font-medium text-[var(--sv-ink-2)] block">
                      Quét live (giây)
                    </span>
                    <input
                      type="number"
                      min={15}
                      max={3600}
                      value={draft.pollIntervalSecs}
                      onChange={(e) =>
                        updateDraft((p) => ({
                          ...p,
                          pollIntervalSecs: Math.max(
                            15,
                            Math.min(3600, Math.floor(Number(e.target.value) || 45))
                          ),
                        }))
                      }
                      className="sv-input w-full h-[32px] px-2.5 rounded-[9px] text-xs font-num tabular-nums"
                    />
                  </label>
                  <label className="space-y-1 block">
                    <span className="text-xs font-medium text-[var(--sv-ink-2)] block">
                      Chờ nối lại (giây)
                    </span>
                    <input
                      type="number"
                      min={30}
                      max={1800}
                      value={draft.gracePeriodSecs}
                      onChange={(e) =>
                        updateDraft((p) => ({
                          ...p,
                          gracePeriodSecs: Math.max(
                            30,
                            Math.min(1800, Math.floor(Number(e.target.value) || 240))
                          ),
                        }))
                      }
                      className="sv-input w-full h-[32px] px-2.5 rounded-[9px] text-xs font-num tabular-nums"
                    />
                  </label>
                  <label className="space-y-1 block">
                    <span className="text-xs font-medium text-[var(--sv-ink-2)] block">
                      Luồng song song
                    </span>
                    <input
                      type="number"
                      min={1}
                      max={60}
                      value={draft.maxConcurrentRecordings}
                      onChange={(e) =>
                        updateDraft((p) => ({
                          ...p,
                          maxConcurrentRecordings: Math.max(
                            1,
                            Math.min(60, Math.floor(Number(e.target.value) || 5))
                          ),
                        }))
                      }
                      className="sv-input w-full h-[32px] px-2.5 rounded-[9px] text-xs font-num tabular-nums"
                    />
                  </label>
                </div>
              </div>

              <div className="rounded-[14px] sv-card p-4 space-y-3">
                <div className="flex items-start justify-between gap-4 flex-wrap">
                  <div className="min-w-0 flex-1">
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Bỏ qua video ngắn (phút)
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Tự động bỏ không lưu các clip ngắn hơn ngưỡng này khi live tự kết thúc, rớt luồng hoặc tự chia (mặc định 5 phút). Video bấm Dừng tay thủ công vẫn được giữ nguyên.
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5 shrink-0">
                    <input
                      type="number"
                      min={0}
                      max={60}
                      aria-label="Ngưỡng bỏ qua video ngắn (phút)"
                      value={Math.round((draft.minRecordingDurationSecs ?? 300) / 60)}
                      onChange={(e) => {
                        const mins = Math.max(
                          0,
                          Math.min(60, Math.floor(Number(e.target.value) || 0))
                        );
                        updateDraft((p) => ({
                          ...p,
                          minRecordingDurationSecs: mins * 60,
                        }));
                      }}
                      className="sv-input w-[72px] h-[32px] px-2.5 rounded-[9px] text-xs font-num tabular-nums text-right"
                    />
                    <span className="text-xs text-[var(--sv-ink-3)]">phút</span>
                  </div>
                </div>
                <div className="flex items-center gap-1.5 flex-wrap">
                  {[
                    { label: "Tắt (0p)", mins: 0 },
                    { label: "1p", mins: 1 },
                    { label: "3p", mins: 3 },
                    { label: "5p", mins: 5 },
                    { label: "10p", mins: 10 },
                  ].map((preset) => {
                    const active =
                      Math.round((draft.minRecordingDurationSecs ?? 300) / 60) ===
                      preset.mins;
                    return (
                      <button
                        key={preset.mins}
                        type="button"
                        onClick={() =>
                          updateDraft((p) => ({
                            ...p,
                            minRecordingDurationSecs: preset.mins * 60,
                          }))
                        }
                        className={`px-2.5 py-1 rounded-[8px] border text-[11px] font-medium cursor-pointer transition-colors ${
                          active
                            ? "sv-btn-active"
                            : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-2)] hover:border-[var(--sv-border-strong)]"
                        }`}
                      >
                        {preset.label}
                      </button>
                    );
                  })}
                </div>
                <label className="flex items-start gap-2 pt-2 border-t border-[var(--sv-border)] text-[11.5px] text-[var(--sv-ink-2)] cursor-pointer">
                  <input
                    type="checkbox"
                    checked={draft.minDurationSkipSplitAndRecovery ?? true}
                    onChange={(e) =>
                      updateDraft((p) => ({
                        ...p,
                        minDurationSkipSplitAndRecovery: e.target.checked,
                      }))
                    }
                    className="mt-0.5 accent-teal-500"
                  />
                  <span>
                    Giữ lại phần đuôi Auto-Split &amp; phiên khôi phục sau crash/tắt app dù ngắn hơn ngưỡng trên
                  </span>
                </label>
              </div>

              <div className="rounded-[14px] sv-card p-4 space-y-3">
                <div className="flex items-start justify-between gap-3 flex-wrap">
                  <div className="min-w-0 flex-1">
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Thư mục tạm tốc độ cao (SSD / Scratch Dir)
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Tách 20 luồng ghi tạm (`.tmp_sessions`) và Proxy/xuất tạm (`.tmp_editor`) sang SSD; ổ lưu chính (HDD) chỉ nhận file MP4 hoàn chỉnh ghi tuần tự.
                    </div>
                  </div>
                  {engineStatus?.scratchDirActive &&
                    (engineStatus.scratchDiskTotalBytes ?? 0) > 0 && (
                      <span className="text-[11px] font-num tabular-nums text-[var(--sv-accent)] shrink-0">
                        Trống{" "}
                        {formatBytes(engineStatus.scratchDiskFreeBytes ?? 0)} /{" "}
                        {formatBytes(engineStatus.scratchDiskTotalBytes ?? 0)}
                      </span>
                    )}
                </div>

                <div className="flex items-center gap-2">
                  <input
                    type="text"
                    value={draft.scratchDir ?? ""}
                    onChange={(e) =>
                      updateDraft((p) => ({
                        ...p,
                        scratchDir: e.target.value.trim() ? e.target.value : null,
                      }))
                    }
                    placeholder="Để trống = dùng chung thư mục lưu chính (vd: E:\StreamVault_Scratch)"
                    className="sv-input flex-1 h-[34px] px-3 rounded-[9px] text-xs font-mono"
                  />
                  <button
                    type="button"
                    onClick={async () => {
                      try {
                        const selected = await openDialog({
                          directory: true,
                          multiple: false,
                          defaultPath: draft.scratchDir ?? undefined,
                          title: "Chọn thư mục tạm tốc độ cao trên SSD",
                        });
                        if (typeof selected === "string" && selected.trim()) {
                          updateDraft((p) => ({ ...p, scratchDir: selected.trim() }));
                        }
                      } catch (err) {
                        setNotice({
                          type: "err",
                          text: typeof err === "string" ? err : String(err),
                        });
                      }
                    }}
                    className="sv-btn h-[34px] px-3 rounded-[9px] text-xs shrink-0"
                  >
                    Chọn SSD
                  </button>
                  {draft.scratchDir && (
                    <button
                      type="button"
                      onClick={() => updateDraft((p) => ({ ...p, scratchDir: null }))}
                      className="sv-btn h-[34px] px-2.5 rounded-[9px] text-xs text-[var(--sv-ink-3)] hover:text-[var(--sv-rec)] shrink-0"
                    >
                      Xóa
                    </button>
                  )}
                </div>

                {Boolean(
                  engineStatus?.scratchDirActive &&
                    (engineStatus.scratchDiskTotalBytes ?? 0) > 0 &&
                    (engineStatus.scratchDiskTotalBytes ?? 0) <
                      180 * 1024 * 1024 * 1024 &&
                    !(
                      draft.autoSplitMaxMinutes === 45 &&
                      draft.autoSplitMaxMb === 1500 &&
                      (draft.scratchMinFreeGb ?? 15) === 18 &&
                      (draft.proxyMaxCacheGb ?? 12) === 12 &&
                      (draft.maxConcurrentFinalizes ?? 1) === 1
                    )
                ) && (
                  <div className="rounded-xl sv-banner sv-banner-ok p-3 flex items-center justify-between gap-3 flex-wrap">
                    <div className="text-[11.5px] text-[var(--sv-ink)]">
                      Phát hiện SSD dung lượng nhỏ (&lt;180 GB). Khuyên dùng preset chuẩn{" "}
                      <strong className="text-[var(--sv-ok)]">SSD 120GB</strong>: Auto-Split 45p / 1500 MB, trống tối thiểu 18 GB, trần Proxy 12 GB, Finalize 1 luồng.
                    </div>
                    <button
                      type="button"
                      onClick={() => {
                        updateDraft((p) => ({
                          ...p,
                          autoSplitMaxMinutes: 45,
                          autoSplitMaxMb: 1500,
                          scratchMinFreeGb: 18,
                          proxyMaxCacheGb: 12,
                          maxConcurrentFinalizes: 1,
                        }));
                        setNotice({
                          type: "ok",
                          text: "Đã áp dụng thông số chuẩn SSD 120GB (Auto-Split 45p / 1500 MB, trống tối thiểu 18 GB, Proxy 12 GB, Finalize 1 luồng).",
                        });
                      }}
                      className="sv-btn sv-btn-primary h-[30px] px-3 rounded-[8px] text-[11px] font-semibold shrink-0"
                    >
                      Áp dụng thông số chuẩn SSD 120GB
                    </button>
                  </div>
                )}

                <div className="grid grid-cols-2 md:grid-cols-4 gap-3 pt-1">
                  <label className="space-y-1">
                    <span className="text-[11px] text-[var(--sv-ink-3)] block">
                      Trống tối thiểu SSD (GB)
                    </span>
                    <input
                      type="number"
                      min={5}
                      max={100}
                      aria-label="Ngưỡng trống tối thiểu SSD (GB)"
                      value={draft.scratchMinFreeGb ?? 15}
                      onChange={(e) =>
                        updateDraft((p) => ({
                          ...p,
                          scratchMinFreeGb: Math.max(
                            5,
                            Math.min(100, Math.floor(Number(e.target.value) || 15))
                          ),
                        }))
                      }
                      className="sv-input w-full h-[32px] px-2.5 rounded-[9px] text-xs font-num tabular-nums"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] text-[var(--sv-ink-3)] block">
                      Trần cache Proxy (GB)
                    </span>
                    <input
                      type="number"
                      min={0}
                      max={200}
                      aria-label="Giới hạn cache Proxy (GB)"
                      value={draft.proxyMaxCacheGb ?? 12}
                      onChange={(e) =>
                        updateDraft((p) => ({
                          ...p,
                          proxyMaxCacheGb: Math.max(
                            0,
                            Math.min(200, Math.floor(Number(e.target.value) || 0))
                          ),
                        }))
                      }
                      className="sv-input w-full h-[32px] px-2.5 rounded-[9px] text-xs font-num tabular-nums"
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] text-[var(--sv-ink-3)] block">
                      Đóng gói MP4 song song
                    </span>
                    <select
                      aria-label="Số luồng đóng gói MP4 đồng thời"
                      value={draft.maxConcurrentFinalizes ?? 1}
                      onChange={(e) =>
                        updateDraft((p) => ({
                          ...p,
                          maxConcurrentFinalizes: Math.max(
                            1,
                            Math.min(4, Number(e.target.value) || 1)
                          ),
                        }))
                      }
                      className="sv-input w-full h-[32px] px-2 rounded-[9px] text-xs"
                    >
                      <option value={1}>1 luồng (khuyên dùng HDD)</option>
                      <option value={2}>2 luồng</option>
                      <option value={3}>3 luồng</option>
                      <option value={4}>4 luồng</option>
                    </select>
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] text-[var(--sv-ink-3)] block">
                      Gói mạng Internet (Mbps)
                    </span>
                    <input
                      type="number"
                      min={0}
                      max={100000}
                      aria-label="Tốc độ gói mạng Internet (Mbps)"
                      value={draft.internetSpeedMbps ?? 0}
                      onChange={(e) =>
                        updateDraft((p) => ({
                          ...p,
                          internetSpeedMbps: Math.max(
                            0,
                            Math.min(100000, Math.floor(Number(e.target.value) || 0))
                          ),
                        }))
                      }
                      placeholder="0 = theo card mạng"
                      className="sv-input w-full h-[32px] px-2.5 rounded-[9px] text-xs font-num tabular-nums"
                    />
                  </label>
                </div>
              </div>

              <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Dừng an toàn khi ổ đĩa trống dưới (GB)
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Ngăn lỗi hỏng file MP4 khi gần đầy ổ cứng.
                    </div>
                  </div>
                  <input
                    type="number"
                    min={1}
                    max={500}
                    value={draft.minFreeDiskGb}
                    onChange={(e) =>
                      updateDraft((p) => ({
                        ...p,
                        minFreeDiskGb: Math.max(
                          1,
                          Math.min(500, Math.floor(Number(e.target.value) || 5))
                        ),
                      }))
                    }
                    className="sv-input w-24 h-[32px] px-2.5 rounded-[9px] text-xs font-num tabular-nums"
                  />
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Giới hạn dung lượng thư mục (GB)
                    </div>
                    <div
                      className={`text-xs font-num tabular-nums mt-0.5 ${
                        folderOverLimit
                          ? "text-[var(--sv-rec)]"
                          : "text-[var(--sv-ink-3)]"
                      }`}
                    >
                      Đang dùng: {formatBytes(engineStatus.saveDirUsedBytes)}
                      {draft.maxFolderSizeGb > 0
                        ? ` / ${draft.maxFolderSizeGb} GB`
                        : " (0 = không giới hạn)"}
                    </div>
                  </div>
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
                      updateDraft((p) => ({ ...p, maxFolderSizeGb: val }));
                    }}
                    className="sv-input w-24 h-[32px] px-2.5 rounded-[9px] text-xs font-num tabular-nums"
                  />
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Chụp shot xem nhanh khi đang quay
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Cập nhật khung hình mẫu trên thẻ Theo dõi (không tốn băng thông mạng).
                    </div>
                  </div>
                  <ToggleSwitch
                    disabled={savingToggleKey === "liveScreenshotEnabled"}
                    checked={draft.liveScreenshotEnabled}
                    onChange={(checked) =>
                      void handleImmediateToggle("liveScreenshotEnabled", checked)
                    }
                    ariaLabel="Mặc định bật chụp ảnh xem nhanh"
                  />
                </div>

                <div className="p-4 flex items-center justify-between gap-4 flex-wrap">
                  <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                    Chu kỳ chụp shot mặc định
                  </div>
                  <div className="flex items-center gap-1.5 flex-wrap">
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
                        className={`sv-btn h-[28px] px-2.5 text-[11px] font-num ${
                          draft.liveScreenshotIntervalSecs === secs
                            ? "sv-btn-active"
                            : ""
                        }`}
                      >
                        {secs}s
                      </button>
                    ))}
                    <input
                      type="number"
                      min={4}
                      max={3600}
                      aria-label="Số giây chu kỳ chụp mặc định"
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
                      className="sv-input w-16 h-[28px] px-2 rounded-[8px] text-[11px] font-num tabular-nums"
                    />
                  </div>
                </div>
              </div>

              <StorageAutomationSection
                draft={draft}
                savedSettings={settings}
                onUpdateDraft={updateDraft}
                onFlushSave={flushAutoSave}
              />
            </>
          )}

          {/* 2a. ĐỒNG BỘ GOOGLE DRIVE & HẬU KỲ */}
          {activeCategory === "cloud" && (
            <div className="space-y-4">
              <div className="pb-3 border-b border-[var(--sv-border)]">
                <h1 className="text-[19px] font-bold tracking-tight text-[var(--sv-ink)]">
                  Đồng bộ Google Drive & Hậu kỳ
                </h1>
                <p className="text-xs text-[var(--sv-ink-3)] mt-1">
                  Tự động đẩy video MP4 lên Google Drive (qua Rclone tích hợp hoặc ổ Drive Desktop) sau khi ghi hình / cắt ghép xong. Thay đổi được tự động lưu.
                </p>
              </div>
              <CloudSyncSettingsSection
                value={draft.cloudSync}
                onChange={(next) =>
                  updateDraft((prev) => ({ ...prev, cloudSync: next }))
                }
              />
            </div>
          )}

          {/* 2b. THÔNG BÁO TỪ XA & BOT 2 CHIỀU */}
          {activeCategory === "notifications" && (
            <NotificationSettingsSection
              draft={draft}
              onUpdateDraft={updateDraft}
            />
          )}

          {/* 3. THÔNG BÁO & RIÊNG TƯ */}
          {activeCategory === "privacy" && (
            <>
              <div className="pb-3 border-b border-[var(--sv-border)]">
                <h1 className="text-[19px] font-bold tracking-tight text-[var(--sv-ink)]">
                  Thông báo & Riêng tư
                </h1>
                <p className="text-xs text-[var(--sv-ink-3)] mt-1">
                  Quản lý popup cảnh báo live, chạy ngầm ở khay hệ thống và chế độ kín đáo.
                </p>
              </div>

              {draft.ghostMode && (
                <div className="rounded-[12px] sv-banner sv-banner-pend px-4 py-2.5 text-xs">
                  Chế độ Bóng Ma đang bật: tự động ghi hình ngầm và tắt hoàn toàn popup/âm thanh.
                </div>
              )}

              <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Phát âm thanh báo nhẹ khi kênh live
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Tiếng chuông ngắn mỗi khi có kênh mới chờ duyệt.
                    </div>
                  </div>
                  <ToggleSwitch
                    disabled={savingToggleKey === "alertSoundEnabled"}
                    checked={draft.alertSoundEnabled}
                    onChange={(checked) =>
                      void handleImmediateToggle("alertSoundEnabled", checked)
                    }
                    ariaLabel="Phát âm thanh báo nhẹ"
                  />
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Ẩn tên kênh & nền tảng trên popup
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Chỉ hiện thông báo trung tính khi có người xung quanh.
                    </div>
                  </div>
                  <ToggleSwitch
                    disabled={savingToggleKey === "alertMaskDetails"}
                    checked={draft.alertMaskDetails}
                    onChange={(checked) =>
                      void handleImmediateToggle("alertMaskDetails", checked)
                    }
                    ariaLabel="Ẩn tên kênh trên popup"
                  />
                </div>
              </div>

              <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Thu nhỏ xuống khay hệ thống khi bấm X
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Tiếp tục theo dõi và quay ngầm ở khay đồng hồ Windows.
                    </div>
                  </div>
                  <ToggleSwitch
                    disabled={savingToggleKey === "minimizeToTray" || draft.ghostMode}
                    checked={draft.minimizeToTray}
                    onChange={(checked) =>
                      void handleImmediateToggle("minimizeToTray", checked)
                    }
                    ariaLabel="Thu nhỏ xuống khay hệ thống"
                  />
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Chế độ kín đáo (tắt tiếng khi xem trước)
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Cửa sổ Xem live và Thư viện luôn tắt âm ban đầu.
                    </div>
                  </div>
                  <ToggleSwitch
                    disabled={savingToggleKey === "discreetMode"}
                    checked={draft.discreetMode}
                    onChange={(checked) =>
                      void handleImmediateToggle("discreetMode", checked)
                    }
                    ariaLabel="Chế độ kín đáo mặc định"
                  />
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Khởi động ngầm cùng Windows
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Chạy ẩn dưới nền ở System Tray khi mở máy.
                    </div>
                  </div>
                  <ToggleSwitch
                    disabled={togglingAutoStart || draft.ghostMode}
                    checked={draft.autoStart}
                    onChange={handleToggleAutoStart}
                    ariaLabel="Khởi động ngầm cùng Windows"
                  />
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Chế độ Bóng Ma (Ghost Mode)
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5 leading-relaxed">
                      Tự ghi hình ngầm không cần duyệt, tắt toàn bộ thông báo và ẩn xuống khay hệ thống (chuột phải icon khay → Mở để vào lại).
                    </div>
                  </div>
                  <ToggleSwitch
                    disabled={savingToggleKey === "ghostMode"}
                    checked={draft.ghostMode}
                    onChange={(checked) =>
                      void handleImmediateToggle("ghostMode", checked)
                    }
                    ariaLabel="Chế độ Bóng Ma"
                  />
                </div>
              </div>

              <div className="pt-2">
                <PrivacyBossPinSection
                  settings={draft}
                  onSettingsUpdated={(updated) => {
                    // Merge only privacy/boss/PIN fields and keep latestDraftRef in sync so auto-save won't revert them.
                    const mergePrivacy = (prev: AppSettings): AppSettings => ({
                      ...prev,
                      bossKeyEnabled: updated.bossKeyEnabled,
                      bossKeyShortcut: updated.bossKeyShortcut,
                      appPinEnabled: updated.appPinEnabled,
                      pinIdleLockMinutes: updated.pinIdleLockMinutes,
                      pinLockOnBossKey: updated.pinLockOnBossKey,
                    });
                    latestDraftRef.current = mergePrivacy(latestDraftRef.current);
                    setDraft((prev) => mergePrivacy(prev));
                    onSettingsUpdated?.(updated);
                  }}
                  onLockNow={onLockApp}
                />
              </div>
            </>
          )}

          {/* 4. TÀI KHOẢN & COOKIE (Combined Approach 3 + Approach 1) */}
          {activeCategory === "accounts" && (
            <>
              <div className="pb-3 border-b border-[var(--sv-border)]">
                <h1 className="text-[19px] font-bold tracking-tight text-[var(--sv-ink)]">
                  Tài khoản & Cookie
                </h1>
                <p className="text-xs text-[var(--sv-ink-3)] mt-1">
                  Tự động quét ẩn danh trước, chỉ gửi Cookie khi kênh thực sự yêu cầu đăng nhập (ưu tiên: Ghi đè riêng → Phiên trong app → Cookie chung).
                </p>
              </div>

              {/* Section 1: In-App WebView2 Login Sessions (Approach 3) */}
              <section className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
                <div className="p-4 flex items-center justify-between gap-3 flex-wrap">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Phiên đăng nhập trong app
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Dùng WebView2 có sẵn trên Windows — tách biệt hoàn toàn khỏi trình duyệt chính, khuyên dùng tài khoản phụ.
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <select
                      aria-label="Chọn nền tảng để đăng nhập"
                      value={loginPickerPlatform}
                      onChange={(e) =>
                        setLoginPickerPlatform(e.target.value as Platform)
                      }
                      className="sv-input rounded-[9px] text-xs font-medium"
                    >
                      {loginablePlatforms.map((pl) => (
                        <option key={pl.id} value={pl.id}>
                          [{pl.shortTag}] {pl.label}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      onClick={() =>
                        onOpenPlatformLogin?.(
                          loginPickerPlatform,
                          Boolean(settings.platformAuthSessions?.[loginPickerPlatform])
                        )
                      }
                      className="sv-btn sv-btn-primary h-[32px] px-3 text-xs whitespace-nowrap"
                    >
                      + Đăng nhập
                    </button>
                  </div>
                </div>

                {authSessionsEntries.length === 0 ? (
                  <div className="p-5 text-xs text-[var(--sv-ink-3)] leading-relaxed">
                    Chưa đăng nhập nền tảng nào. Khi một kênh báo yêu cầu đăng nhập, bạn có thể bấm{" "}
                    <strong className="text-[var(--sv-ink-2)]">Đăng nhập</strong> ngay trên thẻ kênh hoặc chọn nền tảng phía trên để kết nối trước.
                  </div>
                ) : (
                  <div className="divide-y divide-[var(--sv-border)]">
                    {authSessionsEntries.map(([platId, sess]) => {
                      const spec = supportedPlatforms.find((p) => p.id === platId);
                      const isExpired = sess.status === "expired";
                      return (
                        <div
                          key={platId}
                          className="p-3.5 px-4 flex items-center justify-between gap-3 flex-wrap"
                        >
                          <div className="min-w-0 space-y-0.5">
                            <div className="flex items-center gap-2 flex-wrap">
                              <span className="px-1.5 py-0.5 rounded-[6px] bg-[var(--sv-bg-well)] border border-[var(--sv-border)] font-mono text-[10px] font-semibold text-[var(--sv-ink-2)]">
                                {spec?.shortTag ?? platId.toUpperCase()}
                              </span>
                              <span className="text-[13px] font-semibold text-[var(--sv-ink)]">
                                {spec?.label ?? platId}
                              </span>
                              <span
                                className={`inline-flex items-center px-2 py-0.5 rounded-full text-[10.5px] font-medium border ${
                                  isExpired
                                    ? "sv-banner sv-banner-rec"
                                    : "sv-banner sv-banner-ok"
                                }`}
                              >
                                {isExpired ? "Hết hạn" : "Đang hoạt động"}
                              </span>
                            </div>
                            <div className="text-[11px] font-num tabular-nums text-[var(--sv-ink-3)]">
                              {sess.cookieCount} cookie • Cập nhật:{" "}
                              {formatDateTime(sess.updatedAt)}
                            </div>
                            {isExpired && sess.lastError && (
                              <div className="text-[11px] text-[var(--sv-rec)]">
                                {sess.lastError}
                              </div>
                            )}
                          </div>
                          <div className="flex items-center gap-1.5 shrink-0">
                            <button
                              type="button"
                              onClick={() => onOpenPlatformLogin?.(platId, true)}
                              className={`sv-btn h-[30px] px-2.5 text-xs ${
                                isExpired ? "sv-btn-primary" : ""
                              }`}
                            >
                              Đăng nhập lại
                            </button>
                            <button
                              type="button"
                              disabled={loggingOutPlatform === platId}
                              onClick={() => void handleLogoutPlatform(platId)}
                              className="sv-btn sv-btn-danger h-[30px] px-2.5 text-xs"
                            >
                              {loggingOutPlatform === platId
                                ? "Đang xóa..."
                                : "Đăng xuất"}
                            </button>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
              </section>

              {/* Section 2: Global Fallback Cookie (Approach 1) */}
              <section className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
                <div className="p-4 flex items-center justify-between gap-4">
                  <div className="min-w-0">
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Tự động dùng Cookie khi kênh yêu cầu đăng nhập
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Khuyên bật: giữ kênh công khai quét ẩn danh, chỉ gắn Cookie tự động khi gặp yêu cầu đăng nhập hoặc phiên trong app hết hạn.
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={draft.autoCookieOnDemand}
                    disabled={savingToggleKey === "autoCookieOnDemand"}
                    onChange={(checked) =>
                      void handleImmediateToggle("autoCookieOnDemand", checked)
                    }
                    ariaLabel="Tự động dùng Cookie khi kênh yêu cầu đăng nhập"
                  />
                </div>

                <div className="p-4 space-y-3">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Cookie chung dự phòng
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Áp dụng tự động cho mọi nền tảng (tự lọc đúng tên miền). Rất hữu ích cho YouTube nếu Google chặn WebView nhúng.
                    </div>
                  </div>

                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                    <label className="space-y-1 block">
                      <span className="text-xs font-medium text-[var(--sv-ink-2)] block">
                        File cookies.txt tổng (khuyên dùng)
                      </span>
                      <div className="flex gap-1.5">
                        <input
                          type="text"
                          value={draft.globalCookiesPath ?? ""}
                          onChange={(e) =>
                            updateDraft((prev) => ({
                              ...prev,
                              globalCookiesPath: e.target.value || null,
                            }))
                          }
                          placeholder="Đường dẫn cookies.txt"
                          className="sv-input flex-1 min-w-0 h-[32px] px-2.5 rounded-[9px] text-xs font-mono"
                        />
                        <button
                          type="button"
                          onClick={() => void pickGlobalCookiesFile()}
                          className="sv-btn h-[32px] px-2.5 text-xs shrink-0"
                        >
                          Chọn
                        </button>
                        {draft.globalCookiesPath && (
                          <button
                            type="button"
                            onClick={() =>
                              updateDraft((prev) => ({
                                ...prev,
                                globalCookiesPath: null,
                              }))
                            }
                            className="sv-btn h-[32px] px-2.5 text-xs shrink-0"
                          >
                            Xóa
                          </button>
                        )}
                      </div>
                    </label>

                    <label className="space-y-1 block">
                      <span className="text-xs font-medium text-[var(--sv-ink-2)] block">
                        Hoặc trình duyệt mặc định
                      </span>
                      <select
                        value={draft.globalCookiesFromBrowser ?? ""}
                        onChange={(e) =>
                          updateDraft((prev) => ({
                            ...prev,
                            globalCookiesFromBrowser: e.target.value || null,
                          }))
                        }
                        className="sv-input w-full rounded-[9px] text-xs"
                      >
                        <option value="">Không dùng</option>
                        <option value="firefox">
                          Mozilla Firefox (Khuyên dùng trên Windows)
                        </option>
                        <option value="brave">Brave Browser</option>
                        <option value="chrome">
                          Google Chrome (dễ bị khóa file)
                        </option>
                        <option value="edge">
                          Microsoft Edge (dễ bị khóa file)
                        </option>
                      </select>
                    </label>
                  </div>

                  <p className="text-[11px] text-[var(--sv-ink-3)]">
                    Lưu ý Windows: Chrome và Edge đời mới mã hóa & khóa file cookie khi đang mở. Nên ưu tiên đăng nhập trong app ở trên, file <code className="font-mono text-[var(--sv-ink-2)]">cookies.txt</code> hoặc Firefox.
                  </p>
                </div>
              </section>

              {/* Section 3: Collapsible Advanced Per-Platform Overrides */}
              <section className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
                <button
                  type="button"
                  onClick={() =>
                    setShowAdvancedPlatformOverrides((prev) => !prev)
                  }
                  className="w-full p-4 flex items-center justify-between gap-3 text-left cursor-pointer hover:bg-[var(--sv-bg-well)]/50 transition-colors"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-2 flex-wrap">
                      <span className="text-[13px] font-semibold text-[var(--sv-ink)]">
                        Cấu hình nâng cao riêng theo từng nền tảng
                      </span>
                      {customOverrideCount > 0 && (
                        <span className="sv-count-badge">
                          {customOverrideCount} ghi đè
                        </span>
                      )}
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Mặc định đã tự tối ưu. Chỉ mở khi cần ghi đè Cookie, Proxy hoặc giả lập TLS riêng cho một nền tảng cụ thể.
                    </div>
                  </div>
                  <SvChevronIcon
                    className={`w-4 h-4 text-[var(--sv-ink-3)] shrink-0 transition-transform ${
                      showAdvancedPlatformOverrides ? "rotate-90" : ""
                    }`}
                  />
                </button>

                {showAdvancedPlatformOverrides && (
                  <div className="p-4 space-y-3.5 bg-[var(--sv-bg-well)]/40">
                    <div className="flex items-center justify-between gap-3 flex-wrap">
                      <span className="text-xs font-medium text-[var(--sv-ink-2)]">
                        Chọn nền tảng cần ghi đè
                      </span>
                      <select
                        aria-label="Chọn nền tảng cần cấu hình"
                        value={selectedPlatform}
                        onChange={(e) =>
                          setSelectedPlatform(e.target.value as Platform)
                        }
                        className="sv-input rounded-[9px] text-xs font-medium"
                      >
                        {supportedPlatforms.map((pl) => (
                          <option key={pl.id} value={pl.id}>
                            [{pl.shortTag}] {pl.label}
                          </option>
                        ))}
                      </select>
                    </div>

                    {selectedSpec && (
                      <div className="text-[11px] text-[var(--sv-ink-3)] flex items-center justify-between gap-2 flex-wrap">
                        <span>
                          URL mẫu:{" "}
                          <code className="font-mono text-[var(--sv-ink-2)]">
                            {selectedSpec.urlExample}
                          </code>
                        </span>
                        <span className="font-num tabular-nums">
                          Quét tối thiểu: {selectedSpec.minPollSecs}s
                        </span>
                      </div>
                    )}

                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                      <label className="space-y-1 block">
                        <span className="text-xs font-medium text-[var(--sv-ink-2)] block">
                          Cookie từ trình duyệt (ghi đè)
                        </span>
                        <select
                          value={currentPlatCfg.cookiesFromBrowser ?? ""}
                          onChange={(e) =>
                            updatePlatCfg({
                              cookiesFromBrowser: e.target.value || null,
                            })
                          }
                          className="sv-input w-full rounded-[9px] text-xs"
                        >
                          <option value="">Không dùng</option>
                          <option value="firefox">Mozilla Firefox</option>
                          <option value="brave">Brave Browser</option>
                          <option value="chrome">Google Chrome</option>
                          <option value="edge">Microsoft Edge</option>
                        </select>
                      </label>

                      <label className="space-y-1 block">
                        <span className="text-xs font-medium text-[var(--sv-ink-2)] block">
                          Hoặc file cookies.txt riêng
                        </span>
                        <div className="flex gap-1.5">
                          <input
                            type="text"
                            value={currentPlatCfg.cookiesPath ?? ""}
                            onChange={(e) =>
                              updatePlatCfg({
                                cookiesPath: e.target.value || null,
                              })
                            }
                            placeholder="Đường dẫn cookies.txt"
                            className="sv-input flex-1 min-w-0 h-[32px] px-2.5 rounded-[9px] text-xs font-mono"
                          />
                          <button
                            type="button"
                            onClick={pickCookiesFile}
                            className="sv-btn h-[32px] px-2.5 text-xs shrink-0"
                          >
                            Chọn
                          </button>
                        </div>
                      </label>
                    </div>

                    <label className="space-y-1 block">
                      <span className="text-xs font-medium text-[var(--sv-ink-2)] block">
                        Proxy riêng cho nền tảng này
                      </span>
                      <input
                        type="text"
                        value={currentPlatCfg.proxyUrl ?? ""}
                        onChange={(e) =>
                          updatePlatCfg({ proxyUrl: e.target.value || null })
                        }
                        placeholder="http://127.0.0.1:8080 hoặc socks5://..."
                        className="sv-input w-full h-[32px] px-2.5 rounded-[9px] text-xs font-mono"
                      />
                    </label>

                    <div className="flex items-center justify-between gap-4 pt-1">
                      <div>
                        <div className="text-xs font-medium text-[var(--sv-ink)]">
                          Giả lập TLS Chrome (--impersonate chrome)
                        </div>
                        <div className="text-[11px] text-[var(--sv-ink-3)] mt-0.5">
                          Khuyên bật cho Kick, TikTok, Bigo và các nền tảng có lớp bảo vệ Cloudflare.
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
                )}
              </section>
            </>
          )}

          {/* 5. CÔNG CỤ GHI HÌNH */}
          {activeCategory === "engines" && (() => {
            const autoStatus = engineStatus.toolAutoUpdate;
            const toolUpdatePhase = autoStatus?.phase ?? "idle";
            const isCheckingRemote = checkingEngine || toolUpdatePhase === "checking";
            const isUpdatingYtdlp =
              downloadingYtdlp || toolUpdatePhase === "updatingYtdlp";
            const isUpdatingFfmpeg =
              downloadingFfmpeg || toolUpdatePhase === "updatingFfmpeg";
            const lastToolCheckAt =
              autoStatus?.lastCheckedAt ?? settings.lastToolsUpdateCheckAt ?? null;
            const statusToneClass =
              toolUpdatePhase === "error"
                ? "text-[var(--sv-rec)]"
                : toolUpdatePhase === "deferredBusy"
                ? "text-[var(--sv-pend)]"
                : toolUpdatePhase === "checking" ||
                  toolUpdatePhase === "updatingYtdlp" ||
                  toolUpdatePhase === "updatingFfmpeg"
                ? "text-[var(--sv-accent)]"
                : "text-[var(--sv-ink-3)]";

            return (
            <>
              <div className="pb-3 border-b border-[var(--sv-border)] flex items-end justify-between gap-3 flex-wrap">
                <div>
                  <h1 className="text-[19px] font-bold tracking-tight text-[var(--sv-ink)]">
                    Công cụ ghi hình
                  </h1>
                  <p className="text-xs text-[var(--sv-ink-3)] mt-1">
                    Trạng thái FFmpeg, yt-dlp, Streamlink và đường dẫn tùy chỉnh. Cấu hình Cookie đã chuyển sang mục Tài khoản & Cookie.
                  </p>
                </div>
                <button
                  type="button"
                  disabled={isCheckingRemote}
                  onClick={() => void handleRefreshEngine()}
                  className="sv-btn h-[30px] px-3 text-xs"
                >
                  <SvRefreshIcon
                    className={`w-3.5 h-3.5 ${isCheckingRemote ? "animate-spin" : ""}`}
                  />
                  <span>
                    {isCheckingRemote
                      ? "Đang kiểm tra..."
                      : engineScanState === "done"
                      ? "Đã quét xong"
                      : "Kiểm tra lại"}
                  </span>
                </button>
              </div>

              <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
                <div className="p-4 flex items-center justify-between gap-4">
                  <div className="min-w-0">
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Tự động cập nhật yt-dlp & FFmpeg
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5 leading-relaxed">
                      Kiểm tra mỗi 24 giờ và tự cài ngầm khi không quay livestream hay xuất video (chỉ áp dụng cho bản trong thư mục tools của app).
                    </div>
                    {(autoStatus?.message || lastToolCheckAt) && (
                      <div
                        className={`mt-1.5 text-[11px] font-medium flex items-center gap-1.5 ${statusToneClass}`}
                      >
                        {(toolUpdatePhase === "checking" ||
                          toolUpdatePhase === "updatingYtdlp" ||
                          toolUpdatePhase === "updatingFfmpeg") && (
                          <SvRefreshIcon className="w-3 h-3 animate-spin shrink-0" />
                        )}
                        <span className="truncate">
                          {autoStatus?.message ??
                            (lastToolCheckAt
                              ? `Kiểm tra gần nhất: ${formatDateTime(lastToolCheckAt)}`
                              : "")}
                        </span>
                      </div>
                    )}
                  </div>
                  <ToggleSwitch
                    checked={draft.autoUpdateTools}
                    disabled={savingToggleKey === "autoUpdateTools"}
                    onChange={(checked) =>
                      void handleImmediateToggle("autoUpdateTools", checked)
                    }
                    ariaLabel="Tự động cập nhật yt-dlp và FFmpeg"
                  />
                </div>
                <div className="p-4 flex items-center justify-between gap-4">
                  <div className="min-w-0">
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)] flex items-center gap-2">
                      <span
                        className="w-2 h-2 rounded-full"
                        style={{
                          background: engineStatus.ytdlpAvailable
                            ? "var(--sv-ok)"
                            : "var(--sv-rec)",
                        }}
                      />
                      <span>yt-dlp</span>
                      <span className="text-[10.5px] font-mono sv-plat-tag px-1.5 py-[1px] rounded-[6px]">
                        {engineStatus.ytdlpVersion ??
                          (engineStatus.ytdlpAvailable ? "Sẵn sàng" : "Thiếu")}
                      </span>
                    </div>
                    <div className="text-[11px] font-mono text-[var(--sv-ink-3)] truncate mt-0.5">
                      {engineStatus.ytdlpPath ?? "Chưa nhận diện yt-dlp.exe"}
                    </div>
                  </div>
                  <button
                    type="button"
                    disabled={isUpdatingYtdlp}
                    onClick={handleDownloadYtdlp}
                    className="sv-btn h-[30px] px-3 text-xs shrink-0"
                  >
                    <SvImportIcon className="w-3.5 h-3.5" />
                    <span>
                      {toolUpdatePhase === "updatingYtdlp"
                        ? "Đang cập nhật..."
                        : downloadingYtdlp
                        ? "Đang tải..."
                        : engineStatus.ytdlpAvailable
                        ? "Cập nhật"
                        : "Tải tự động"}
                    </span>
                  </button>
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div className="min-w-0">
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)] flex items-center gap-2">
                      <span
                        className="w-2 h-2 rounded-full"
                        style={{
                          background: engineStatus.ffmpegAvailable
                            ? "var(--sv-ok)"
                            : "var(--sv-rec)",
                        }}
                      />
                      <span>FFmpeg</span>
                      <span
                        title={engineStatus.ffmpegVersion ?? undefined}
                        className="text-[10.5px] font-mono sv-plat-tag px-1.5 py-[1px] rounded-[6px]"
                      >
                        {engineStatus.ffmpegShortVersion ??
                          (engineStatus.ffmpegAvailable ? "Sẵn sàng" : "Thiếu")}
                      </span>
                    </div>
                    <div className="text-[11px] font-mono text-[var(--sv-ink-3)] truncate mt-0.5">
                      {engineStatus.ffmpegPath ?? "Chưa tìm thấy ffmpeg.exe"}
                    </div>
                  </div>
                  <button
                    type="button"
                    disabled={isUpdatingFfmpeg}
                    onClick={handleDownloadFfmpeg}
                    className="sv-btn h-[30px] px-3 text-xs shrink-0"
                  >
                    <SvImportIcon className="w-3.5 h-3.5" />
                    <span>
                      {toolUpdatePhase === "updatingFfmpeg"
                        ? "Đang cập nhật..."
                        : downloadingFfmpeg
                        ? "Đang tải..."
                        : engineStatus.ffmpegAvailable
                        ? "Cập nhật"
                        : "Tải tự động"}
                    </span>
                  </button>
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div className="min-w-0">
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)] flex items-center gap-2">
                      <span
                        className="w-2 h-2 rounded-full"
                        style={{
                          background: engineStatus.streamlinkAvailable
                            ? "var(--sv-ok)"
                            : "var(--sv-ink-3)",
                          opacity: engineStatus.streamlinkAvailable ? 1 : 0.45,
                        }}
                      />
                      <span>Streamlink</span>
                      <span className="text-[10.5px] font-mono sv-plat-tag px-1.5 py-[1px] rounded-[6px]">
                        {engineStatus.streamlinkVersion ?? "Tùy chọn"}
                      </span>
                    </div>
                    <div className="text-[11px] font-mono text-[var(--sv-ink-3)] truncate mt-0.5">
                      {engineStatus.streamlinkPath ?? "Dự phòng cho Twitch / Kick"}
                    </div>
                  </div>
                  {lastEngineScanAt && (
                    <span className="text-[10.5px] font-num text-[var(--sv-ink-3)] shrink-0">
                      {formatDateTime(lastEngineScanAt)}
                    </span>
                  )}
                </div>

                {/* Collapsible Custom Tool Paths Accordion */}
                <button
                  type="button"
                  onClick={() => setShowCustomToolPaths((v) => !v)}
                  className="w-full px-4 py-3 flex items-center justify-between text-xs font-semibold text-[var(--sv-ink-2)] bg-[var(--sv-bg-well)] hover:text-[var(--sv-ink)] transition-colors cursor-pointer"
                >
                  <span>Đường dẫn tùy chỉnh (nâng cao)</span>
                  <SvChevronIcon
                    className={`w-4 h-4 transition-transform duration-200 ${
                      showCustomToolPaths ? "" : "-rotate-90"
                    }`}
                  />
                </button>

                {showCustomToolPaths && (
                  <div className="p-4 space-y-2.5 bg-[var(--sv-bg-well)]">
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
                      <div key={item.key} className="flex items-center gap-2">
                        <span className="w-28 shrink-0 text-[11px] font-mono text-[var(--sv-ink-2)]">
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
                          className="sv-input flex-1 min-w-0 h-[30px] px-2.5 rounded-[8px] text-[11px] font-mono"
                        />
                        <button
                          type="button"
                          disabled={savingToolOverride === item.key}
                          onClick={() =>
                            void handlePickToolBinary(
                              item.key,
                              item.label,
                              item.fileName
                            )
                          }
                          className="sv-btn h-[30px] px-2.5 text-[11px]"
                        >
                          Chọn
                        </button>
                        {item.value && (
                          <button
                            type="button"
                            disabled={savingToolOverride === item.key}
                            onClick={() =>
                              void handleApplyToolOverride(item.key, null)
                            }
                            className="sv-btn h-[30px] px-2.5 text-[11px]"
                          >
                            Gỡ
                          </button>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </>
            );
          })()}

          {/* 6. MẠNG & PROXY */}
          {activeCategory === "network" && (
            <>
              <div className="pb-3 border-b border-[var(--sv-border)]">
                <h1 className="text-[19px] font-bold tracking-tight text-[var(--sv-ink)]">
                  Mạng & Proxy
                </h1>
                <p className="text-xs text-[var(--sv-ink-3)] mt-1">
                  Cấu hình proxy toàn cục, proxy chuyên dụng (vượt chặn nhà mạng), ép IPv4 và chẩn đoán kết nối.
                </p>
              </div>

              <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
                <div className="p-4 flex items-center justify-between gap-4 flex-wrap">
                  <div className="min-w-0">
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Proxy toàn cục
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Áp dụng cho mọi nền tảng khi không có proxy riêng.
                    </div>
                  </div>
                  <input
                    type="text"
                    value={draft.globalProxyUrl ?? ""}
                    onChange={(e) =>
                      updateDraft((p) => ({
                        ...p,
                        globalProxyUrl: e.target.value || null,
                      }))
                    }
                    placeholder="http://127.0.0.1:7890"
                    className="sv-input w-60 h-[32px] px-2.5 rounded-[9px] text-xs font-mono"
                  />
                </div>

                <div className="p-4 flex items-center justify-between gap-4 flex-wrap">
                  <div className="min-w-0">
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Proxy chuyên dụng (nhóm nền tảng hay bị chặn)
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Tự động ưu tiên áp dụng cho các nền tảng mở rộng hoặc hay bị nhà mạng chặn DNS.
                    </div>
                  </div>
                  <input
                    type="text"
                    value={draft.adultProxyUrl ?? ""}
                    onChange={(e) =>
                      updateDraft((p) => ({
                        ...p,
                        adultProxyUrl: e.target.value || null,
                      }))
                    }
                    placeholder="socks5h://127.0.0.1:1080"
                    className="sv-input w-60 h-[32px] px-2.5 rounded-[9px] text-xs font-mono"
                  />
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Tự động nhận System Proxy Windows
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Kế thừa Proxy / VPN hệ thống nếu không nhập tay.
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

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Ép dùng IPv4 thống nhất (-4)
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Tránh lệch IPv4/IPv6 gây lỗi 403 trên CDN.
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

              <div className="flex justify-end">
                <button
                  type="button"
                  disabled={diagnosingNet}
                  onClick={handleDiagnoseAdultNetwork}
                  className="sv-btn h-[34px] px-4 text-xs"
                >
                  <SvGlobeIcon className="w-3.5 h-3.5" />
                  <span>
                    {diagnosingNet
                      ? "Đang kiểm tra kết nối..."
                      : "Kiểm tra kết nối máy chủ"}
                  </span>
                </button>
              </div>

              {netReport && (
                <div className="rounded-[14px] sv-card p-4 space-y-3">
                  <div className="flex items-center justify-between gap-2 flex-wrap text-xs">
                    <span className="font-semibold text-[var(--sv-ink)]">
                      {netReport.summary}
                    </span>
                    <span className="font-mono text-[var(--sv-ink-3)]">
                      {netReport.effectiveProxy
                        ? `Proxy: ${netReport.effectiveProxy}`
                        : netReport.systemProxy
                        ? `System Proxy: ${netReport.systemProxy}`
                        : "Trực tiếp"}{" "}
                      · {netReport.forceIpv4 ? "IPv4" : "Auto IP"}
                    </span>
                  </div>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    {netReport.results.map((item) => {
                      const ok = item.status === "ok";
                      const statusLabel =
                        item.status === "httpError"
                          ? item.httpStatus
                            ? `HTTP ${item.httpStatus}`
                            : "Lỗi HTTP"
                          : item.status === "dnsBlocked"
                          ? "Chặn DNS"
                          : item.status === "sniOrTimeout"
                          ? "Chặn SNI / Timeout"
                          : item.status === "proxyError"
                          ? "Lỗi Proxy"
                          : item.status;
                      return (
                        <div
                          key={item.platform}
                          className={`rounded-[10px] border p-2.5 text-xs ${
                            ok
                              ? "sv-banner sv-banner-ok"
                              : item.status === "httpError"
                              ? "sv-banner sv-banner-pend"
                              : "sv-banner sv-banner-rec"
                          }`}
                        >
                          <div className="flex items-center justify-between gap-2 font-semibold text-[var(--sv-ink)]">
                            <span>{item.label}</span>
                            <span className="font-num text-[10.5px]">
                              {ok ? `${item.latencyMs}ms` : statusLabel}
                            </span>
                          </div>
                          <p className="text-[11px] text-[var(--sv-ink-2)] mt-1">
                            {item.detail}
                          </p>
                        </div>
                      );
                    })}
                  </div>
                </div>
              )}
            </>
          )}

          {/* 6. HỆ THỐNG & BẢO TRÌ */}
          {activeCategory === "system" && (
            <>
              <div className="pb-3 border-b border-[var(--sv-border)]">
                <h1 className="text-[19px] font-bold tracking-tight text-[var(--sv-ink)]">
                  Hệ thống & Bảo trì
                </h1>
                <p className="text-xs text-[var(--sv-ink-3)] mt-1">
                  Cập nhật phiên bản, dọn rác/cache, mở thư mục log và gỡ cài đặt ứng dụng.
                </p>
              </div>

              <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
                <div className="p-4 flex items-center justify-between gap-4 flex-wrap">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)] flex items-center gap-2">
                      <span>StreamVault</span>
                      <span className="sv-plat-tag font-mono text-[10.5px] px-1.5 py-[1px] rounded-[6px]">
                        v{updater.currentVersion}
                      </span>
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      {updater.status === "available" && updater.availableUpdate
                        ? `Có bản mới v${updater.availableUpdate.version}`
                        : updater.status === "upToDate"
                        ? "Bạn đang dùng phiên bản mới nhất."
                        : updater.status === "error" && updater.errorMessage
                        ? updater.errorMessage
                        : "Nguồn: GitHub Releases (MenBoyBMN/Stream_Vault)"}
                    </div>
                  </div>
                  <div className="flex items-center gap-2">
                    {updater.availableUpdate && (
                      <button
                        type="button"
                        onClick={updater.openUpdateModal}
                        className="sv-btn sv-btn-primary h-[30px] px-3 text-xs"
                      >
                        Cập nhật v{updater.availableUpdate.version}
                      </button>
                    )}
                    <button
                      type="button"
                      disabled={
                        updater.status === "checking" ||
                        updater.status === "downloading" ||
                        updater.status === "installing"
                      }
                      onClick={() => void updater.checkForUpdates(true)}
                      className="sv-btn h-[30px] px-3 text-xs"
                    >
                      <SvRefreshIcon
                        className={`w-3.5 h-3.5 ${
                          updater.status === "checking" ? "animate-spin" : ""
                        }`}
                      />
                      <span>
                        {updater.status === "checking"
                          ? "Đang kiểm tra..."
                          : "Kiểm tra"}
                      </span>
                    </button>
                  </div>
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Tự động quét bản cập nhật mới
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Kiểm tra nền mỗi 6 giờ khi app đang chạy.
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
              </div>

              <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
                <div className="p-4 flex items-center justify-between gap-4 flex-wrap">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Dọn rác & Cache hệ thống
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Không đụng tới video đã quay hoặc bản Recovered.
                    </div>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={handleScanJunk}
                      disabled={scanningJunk || cleaningJunk}
                      className="sv-btn h-[30px] px-3 text-xs"
                    >
                      <SvRefreshIcon
                        className={`w-3.5 h-3.5 ${
                          scanningJunk ? "animate-spin" : ""
                        }`}
                      />
                      <span>Quét lại</span>
                    </button>
                    <button
                      type="button"
                      onClick={handleCleanJunk}
                      disabled={
                        cleaningJunk || scanningJunk || selectedJunkFiles === 0
                      }
                      className="sv-btn sv-btn-primary h-[30px] px-3 text-xs"
                    >
                      <SvTrashIcon className="w-3.5 h-3.5" />
                      <span>
                        {cleaningJunk
                          ? "Đang dọn..."
                          : selectedJunkBytes > 0
                          ? `Dọn (${formatBytes(selectedJunkBytes)})`
                          : "Dọn ngay"}
                      </span>
                    </button>
                  </div>
                </div>

                {junkReport && (
                  <div className="p-4 grid grid-cols-1 sm:grid-cols-2 gap-2">
                    {junkReport.categories.map((cat) => (
                      <label
                        key={cat.id}
                        className="rounded-[10px] sv-well p-2.5 flex items-start gap-2.5 cursor-pointer text-xs"
                      >
                        <input
                          type="checkbox"
                          checked={selectedJunk[cat.id]}
                          onChange={(e) =>
                            setSelectedJunk((prev) => ({
                              ...prev,
                              [cat.id]: e.target.checked,
                            }))
                          }
                          className="mt-0.5 accent-[var(--sv-accent)]"
                        />
                        <div className="min-w-0 flex-1">
                          <div className="font-medium text-[var(--sv-ink)] truncate">
                            {cat.label}
                          </div>
                          <div className="text-[10.5px] font-num text-[var(--sv-ink-3)] mt-0.5">
                            {cat.fileCount} mục · {formatBytes(cat.totalBytes)}
                          </div>
                        </div>
                      </label>
                    ))}
                  </div>
                )}

                {cleanFeedback && (
                  <div
                    className={`px-4 py-2.5 text-xs ${
                      cleanFeedback.type === "ok"
                        ? "text-[var(--sv-ok)]"
                        : "text-[var(--sv-rec)]"
                    }`}
                  >
                    {cleanFeedback.text}
                  </div>
                )}

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Tự động dọn rác định kỳ
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Xóa file tạm lỗi và Proxy quá 7 ngày không dùng.
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={draft.autoCleanupJunk}
                    ariaLabel="Tự động dọn rác thông minh"
                    disabled={savingToggleKey === "autoCleanupJunk"}
                    onChange={(v) => void handleImmediateToggle("autoCleanupJunk", v)}
                  />
                </div>

                <div className="p-4 flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                      Thư mục log hệ thống
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                      Mở trực tiếp thư mục chứa nhật ký chẩn đoán.
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={handleOpenLogsFolder}
                    className="sv-btn h-[30px] px-3 text-xs"
                  >
                    <SvLogsIcon className="w-3.5 h-3.5" />
                    <span>Mở Log</span>
                  </button>
                </div>
              </div>

              <div className="rounded-[13px] sv-banner sv-banner-rec p-4 flex items-center justify-between gap-4 flex-wrap">
                <div className="min-w-0 flex-1">
                  <div className="text-[13px] font-semibold text-[var(--sv-rec)]">
                    Gỡ cài đặt StreamVault
                  </div>
                  <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                    Xóa toàn bộ cấu hình và cache ứng dụng. Toàn bộ video đã quay vẫn được giữ nguyên.
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => setUninstallModalOpen(true)}
                  className="sv-btn sv-btn-danger h-[32px] px-3.5 text-xs shrink-0"
                >
                  <SvTrashIcon className="w-3.5 h-3.5" />
                  <span>Xóa StreamVault</span>
                </button>
              </div>
            </>
          )}
        </div>
      </div>

      <UninstallAppModal
        open={uninstallModalOpen}
        onClose={() => setUninstallModalOpen(false)}
      />
    </form>
  );
}
