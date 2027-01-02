import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { AnimatePresence, motion } from "motion/react";
import {
  ChevronLeft,
  ChevronRight,
  Eye,
  Loader2,
  Pause,
  Play,
  RefreshCw,
} from "lucide-react";
import {
  SvAlertIcon,
  SvBellIcon,
  SvCheckIcon,
  SvCheckSquareIcon,
  SvChevronIcon,
  SvCloseIcon,
  SvFolderPlusIcon,
  SvImportIcon,
  SvPauseIcon,
  SvPlusIcon,
  SvRadarIcon,
  SvRefreshIcon,
  SvSearchIcon,
  SvShutterIcon,
  SvTrashIcon,
  SvVaultIcon,
} from "./components/icons/StreamVaultIcons";
import { api } from "./lib/api";
import {
  assignChannelToGroup,
  setAllChannelGroupsCollapsed,
} from "./lib/channelGroups";
import {
  formatBytes,
  formatDateTime,
  formatDuration,
  formatError,
  platformMeta,
} from "./lib/format";
import {
  DEFAULT_MEDIA_ASPECT,
  aspectRatioNumber,
  formatMediaAspect,
  parseResolutionAspect,
} from "./lib/mediaAspect";
import { ModalPortal } from "./components/ui/ModalPortal";
import { WindowTitleBar } from "./components/WindowTitleBar";
import { Sidebar, type NavTab } from "./components/Sidebar";
import { ChannelCard } from "./components/ChannelCard";
import { ChannelDetailInspector } from "./components/ChannelDetailInspector";
import { ChannelMonitorHeading } from "./components/ChannelMonitorHeading";
import { ChannelMonitorList } from "./components/ChannelMonitorList";
import { DateGroupToggleAllButton } from "./components/DateGroupSection";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { AddChannelModal } from "./components/AddChannelModal";
import {
  ExportChannelsModal,
  ImportChannelsModal,
} from "./components/ChannelShareModals";
import { PreviewModal } from "./components/PreviewModal";
import { MultiViewModal } from "./components/MultiViewModal";
import { CloudUploadQueueDrawer } from "./components/CloudUploadQueueDrawer";
import { QuickMergeModal } from "./components/QuickMergeModal";
import { VodDownloaderModal } from "./components/VodDownloaderModal";
import { PinLockOverlay } from "./components/PinLockOverlay";
import { PlatformLoginModal } from "./components/PlatformLoginModal";
import { LibraryView } from "./components/LibraryView";
import { ActivityLogView } from "./components/ActivityLogView";
import { NotesDrawer } from "./components/NotesDrawer";
import { SettingsView, type SettingsCategory } from "./components/SettingsView";
import { VideoEditorView } from "./components/VideoEditorView";
import { UpdateModal } from "./components/UpdateModal";
import { useAppUpdater } from "./hooks/useAppUpdater";
import { useEscapeKey } from "./hooks/useEscapeKey";
import { useTheme } from "./hooks/useTheme";
import type {
  ActivityLogNavigationTarget,
  AppSettings,
  AppStateSnapshot,
  Channel,
  ChannelGroup,
  CloudUploadJob,
  EditorExportQueueJob,
  EnginePreference,
  Platform,
  PlatformSpec,
  QuickMergeJob,
  QuickMergeQueueSnapshot,
  RecordMode,
  RecordingEntry,
  ResolutionCap,
  VodDownloadJob,
} from "./types";

type StatusFilter =
  | "all"
  | "pendingApproval"
  | "recording"
  | "monitoring"
  | "issues";

const ISSUE_STATUSES = [
  "error",
  "rateLimited",
  "loginRequired",
  "geoBlocked",
  "diskFull",
  "storageFull",
  "pausedByUser",
  "idle",
];

export function App() {
  const {
    style,
    colorMode,
    resolvedMode,
    isDark,
    glassAccent,
    glassBlur,
    glassOpacity,
    setStyle,
    setColorMode,
    setGlassAccent,
    setGlassBlur,
    setGlassOpacity,
    toggleLightDark,
  } = useTheme();
  const [state, setState] = useState<AppStateSnapshot | null>(null);
  const [inspectedChannelId, setInspectedChannelId] = useState<string | null>(
    null
  );
  const [supportedPlatforms, setSupportedPlatforms] = useState<PlatformSpec[]>(
    []
  );
  const [recordings, setRecordings] = useState<RecordingEntry[]>([]);
  const [exportQueue, setExportQueue] = useState<EditorExportQueueJob[]>([]);
  const [activeTab, setActiveTab] = useState<NavTab>("channels");
  const [unreadLogErrorCount, setUnreadLogErrorCount] = useState(0);
  const [logNavigationTarget, setLogNavigationTarget] =
    useState<ActivityLogNavigationTarget | null>(null);
  const activeTabRef = useRef<NavTab>(activeTab);
  useEffect(() => {
    activeTabRef.current = activeTab;
  }, [activeTab]);
  const [editorHandoff, setEditorHandoff] = useState<{
    recording: RecordingEntry;
    seq: number;
  } | null>(null);
  const [addModalOpen, setAddModalOpen] = useState(false);
  const [exportModalOpen, setExportModalOpen] = useState(false);
  const [importModalOpen, setImportModalOpen] = useState(false);
  const [previewChannelId, setPreviewChannelId] = useState<string | null>(null);
  const [imageLightbox, setImageLightbox] = useState<{
    channelId: string;
    index: number;
  } | null>(null);
  const [screenshotLightboxChannelId, setScreenshotLightboxChannelId] =
    useState<string | null>(null);
  const [screenshotLightboxAspect, setScreenshotLightboxAspect] =
    useState<string>(DEFAULT_MEDIA_ASPECT);
  const [capturingLightbox, setCapturingLightbox] = useState(false);
  const [installingYtdlp, setInstallingYtdlp] = useState(false);
  const [installingFfmpeg, setInstallingFfmpeg] = useState(false);
  const [refreshingAll, setRefreshingAll] = useState(false);
  const [stoppingAll, setStoppingAll] = useState(false);
  const [resumingAll, setResumingAll] = useState(false);
  const [pendingStopAllIds, setPendingStopAllIds] = useState<string[] | null>(
    null
  );
  const [bannerError, setBannerError] = useState<string | null>(null);
  const [initError, setInitError] = useState<string | null>(null);
  const [pendingDeleteChannel, setPendingDeleteChannel] =
    useState<Channel | null>(null);
  const [pendingDeleteRecording, setPendingDeleteRecording] = useState<{
    entry: RecordingEntry;
    deleteFile: boolean;
  } | null>(null);
  const [confirmDeleteBusy, setConfirmDeleteBusy] = useState(false);
  const [approvalBusyIds, setApprovalBusyIds] = useState<
    Record<string, boolean>
  >({});
  const [approvalErrors, setApprovalErrors] = useState<Record<string, string>>(
    {}
  );
  const [pendingExpanded, setPendingExpanded] = useState(false);
  const [approvingAllPending, setApprovingAllPending] = useState(false);
  const [decliningAllPending, setDecliningAllPending] = useState(false);

  // Multi-channel filters & custom channel groups
  const [searchQuery, setSearchQuery] = useState("");
  const [platformFilter, setPlatformFilter] = useState<Platform | "all">("all");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const [channelGroups, setChannelGroups] = useState<ChannelGroup[]>([]);
  const channelGroupsRef = useRef<ChannelGroup[]>([]);
  const [creatingGroup, setCreatingGroup] = useState(false);

  // Bulk channel deletion & Quick Notes drawer
  const [channelSelectionMode, setChannelSelectionMode] = useState(false);
  const [selectedChannelIds, setSelectedChannelIds] = useState<Set<string>>(
    new Set()
  );
  const [bulkDeleteChannelsOpen, setBulkDeleteChannelsOpen] = useState(false);
  const [bulkDeleteChannelsBusy, setBulkDeleteChannelsBusy] = useState(false);
  const [notesOpen, setNotesOpen] = useState(false);
  const [notesCount, setNotesCount] = useState(0);
  const [loginModalState, setLoginModalState] = useState<{
    platform: Platform;
    channelId?: string | null;
    isRelogin?: boolean;
  } | null>(null);
  const [settingsInitialCategory, setSettingsInitialCategory] = useState<
    SettingsCategory | undefined
  >(undefined);
  const [settingsCategoryKey, setSettingsCategoryKey] = useState(0);

  // Package B & C state
  const [cloudUploadQueue, setCloudUploadQueue] = useState<CloudUploadJob[]>([]);
  const [cloudQueueOpen, setCloudQueueOpen] = useState(false);
  const [vodDownloadQueue, setVodDownloadQueue] = useState<VodDownloadJob[]>([]);
  const [vodDownloaderOpen, setVodDownloaderOpen] = useState(false);
  const [quickMergeEntries, setQuickMergeEntries] = useState<RecordingEntry[] | null>(null);
  const [quickMergeJob, setQuickMergeJob] = useState<QuickMergeJob | null>(null);
  const [quickMergeQueue, setQuickMergeQueue] =
    useState<QuickMergeQueueSnapshot | null>(null);
  const [quickMergeModalOpen, setQuickMergeModalOpen] = useState(false);
  const [multiViewOpen, setMultiViewOpen] = useState(false);
  const [appLocked, setAppLocked] = useState(false);
  const pinInitializedRef = useRef(false);
  const stateRef = useRef<AppStateSnapshot | null>(null);
  stateRef.current = state;

  const handleRefreshRecordings = useCallback(async () => {
    const list = await api.listRecordings();
    setRecordings(list);
  }, []);

  const lockAppNow = useCallback(() => {
    setMultiViewOpen(false);
    setPreviewChannelId(null);
    setScreenshotLightboxChannelId(null);
    setImageLightbox(null);
    setAppLocked(true);
  }, []);

  const effectiveLocked =
    appLocked || (!pinInitializedRef.current && Boolean(state?.settings.appPinEnabled));

  useEffect(() => {
    if (!state) return;
    if (!pinInitializedRef.current) {
      pinInitializedRef.current = true;
      if (state.settings.appPinEnabled) {
        lockAppNow();
      }
    }
  }, [state, lockAppNow]);

  useEffect(() => {
    if (!state) return;
    api.setAppLocked(effectiveLocked).catch(() => {});
  }, [state, effectiveLocked]);

  useEffect(() => {
    let active = true;
    api
      .listCloudUploadQueue()
      .then((jobs) => {
        if (active) setCloudUploadQueue(jobs);
      })
      .catch(() => {});
    api
      .listVodDownloadQueue()
      .then((jobs) => {
        if (active) setVodDownloadQueue(jobs);
      })
      .catch(() => {});
    const unlistenCloud = api.onCloudUploadQueueUpdated((jobs) => {
      if (active) setCloudUploadQueue(jobs);
    });
    const unlistenVod = api.onVodDownloadQueueUpdated((jobs) => {
      if (active) setVodDownloadQueue(jobs);
    });
    api
      .getQuickMergeQueue()
      .then((snap) => {
        if (!active) return;
        setQuickMergeQueue(snap);
        setQuickMergeJob(snap.activeJob);
      })
      .catch(() => {});
    const unlistenMergeQueue = api.onQuickMergeQueueUpdated((snap) => {
      if (!active) return;
      setQuickMergeQueue(snap);
      setQuickMergeJob(snap.activeJob);
    });
    const unlistenBoss = api.onBossKeyTriggered(({ hidden, lockPin }) => {
      if (!active) return;
      if (lockPin) {
        lockAppNow();
      } else if (hidden) {
        setMultiViewOpen(false);
        setPreviewChannelId(null);
        setScreenshotLightboxChannelId(null);
        setImageLightbox(null);
      }
    });
    return () => {
      active = false;
      unlistenCloud.then((u) => u()).catch(() => {});
      unlistenVod.then((u) => u()).catch(() => {});
      unlistenMergeQueue.then((u) => u()).catch(() => {});
      unlistenBoss.then((u) => u()).catch(() => {});
    };
  }, [lockAppNow]);

  useEffect(() => {
    const mins = state?.settings.pinIdleLockMinutes ?? 0;
    if (!state?.settings.appPinEnabled || mins <= 0 || appLocked) return;
    let timer: number | null = null;
    const reset = () => {
      if (timer !== null) window.clearTimeout(timer);
      timer = window.setTimeout(() => lockAppNow(), mins * 60 * 1000);
    };
    reset();
    const events = ["pointerdown", "keydown", "wheel"];
    for (const ev of events) window.addEventListener(ev, reset, { passive: true });
    return () => {
      if (timer !== null) window.clearTimeout(timer);
      for (const ev of events) window.removeEventListener(ev, reset);
    };
  }, [state?.settings.appPinEnabled, state?.settings.pinIdleLockMinutes, appLocked, lockAppNow]);

  const updateChannelGroups = useCallback(
    (updater: (prev: ChannelGroup[]) => ChannelGroup[]) => {
      const prev = channelGroupsRef.current;
      const next = updater(prev);
      channelGroupsRef.current = next;
      setChannelGroups(next);
      api
        .saveChannelGroups(next)
        .then((cleaned) => {
          channelGroupsRef.current = cleaned;
          setChannelGroups(cleaned);
        })
        .catch((err) => {
          channelGroupsRef.current = prev;
          setChannelGroups(prev);
          setBannerError(formatError(err));
        });
    },
    []
  );

  const loadInitialData = useCallback(() => {
    let active = true;
    setInitError(null);
    api
      .getAppState()
      .then((snap) => {
        if (active) setState(snap);
      })
      .catch((err) => {
        if (active) setInitError(formatError(err));
      });
    api
      .getSupportedPlatforms()
      .then((list) => {
        if (active) setSupportedPlatforms(list);
      })
      .catch((err) => {
        if (active) setBannerError(formatError(err));
      });
    api
      .listRecordings()
      .then((list) => {
        if (active) setRecordings(list);
      })
      .catch((err) => {
        if (active) setBannerError(formatError(err));
      });
    api
      .listEditorExportQueue()
      .then((jobs) => {
        if (active) setExportQueue(jobs);
      })
      .catch(() => {});
    api
      .getChannelGroups()
      .then((groups) => {
        if (active) {
          channelGroupsRef.current = groups;
          setChannelGroups(groups);
        }
      })
      .catch((err) => {
        if (active) setBannerError(formatError(err));
      });
    api
      .listNotes()
      .then((list) => {
        if (active) setNotesCount(list.length);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    let mounted = true;
    const cancelLoad = loadInitialData();

    const unlistenStatePromise = api.onStateUpdated((snap) => {
      if (!mounted) return;
      setState((prev) => {
        if (!prev) return snap;
        // Structural sharing: preserve unchanged Channel object references so React.memo
        // on ChannelCard avoids re-rendering every idle card on every recording tick.
        const prevById = new Map(prev.channels.map((c) => [c.id, c]));
        let channelsChanged = prev.channels.length !== snap.channels.length;
        const nextChannels = snap.channels.map((incoming, idx) => {
          const existing = prevById.get(incoming.id);
          if (existing) {
            const keys = Object.keys(incoming) as (keyof Channel)[];
            let same = true;
            for (const k of keys) {
              const a = existing[k];
              const b = incoming[k];
              if (a !== b) {
                if (Array.isArray(a) && Array.isArray(b)) {
                  if (a.length !== b.length || a.some((v, i) => v !== b[i])) {
                    same = false;
                    break;
                  }
                } else {
                  same = false;
                  break;
                }
              }
            }
            if (same) {
              if (prev.channels[idx] !== existing) channelsChanged = true;
              return existing;
            }
          }
          channelsChanged = true;
          return incoming;
        });
        const prevAuth = prev.settings.platformAuthSessions;
        const nextAuth = snap.settings.platformAuthSessions;
        const authSame =
          prevAuth === nextAuth ||
          (JSON.stringify(prevAuth ?? null) === JSON.stringify(nextAuth ?? null));
        return {
          ...snap,
          channels: channelsChanged ? nextChannels : prev.channels,
          settings: authSame
            ? { ...snap.settings, platformAuthSessions: prevAuth }
            : snap.settings,
        };
      });
    });
    const unlistenRecsPromise = api.onRecordingsUpdated((list) => {
      if (mounted) setRecordings(list);
    });
    const unlistenExportQueuePromise = api.onEditorExportQueueUpdated((jobs) => {
      if (!mounted) return;
      setExportQueue((prev) => {
        const prevById = new Map(prev.map((j) => [j.id, j]));
        return jobs.map((incoming) => {
          const existing = prevById.get(incoming.id);
          if (
            existing &&
            existing.status === "running" &&
            incoming.status === "running" &&
            existing.percent > incoming.percent
          ) {
            return {
              ...incoming,
              percent: existing.percent,
              statusText: existing.statusText || incoming.statusText,
              mode: existing.mode || incoming.mode,
            };
          }
          return incoming;
        });
      });
    });
    const unlistenExportProgressPromise = api.onEditorExportProgress((prog) => {
      if (!mounted) return;
      setExportQueue((prev) =>
        prev.map((j) =>
          j.id === prog.jobId && j.status === "running"
            ? {
                ...j,
                percent: prog.percent,
                statusText: prog.statusText,
                mode: prog.mode,
              }
            : j
        )
      );
    });
    const unlistenChannelGroupsPromise = api.onChannelGroupsUpdated((groups) => {
      if (!mounted) return;
      channelGroupsRef.current = groups;
      setChannelGroups(groups);
    });
    const unlistenActivityLogPromise = api.onActivityLogBatch((batch) => {
      if (!mounted) return;
      const errBatch = batch.filter((e) => e.level === "error");
      if (errBatch.length === 0) return;
      if (activeTabRef.current === "logs") {
        try {
          const maxErrId = Math.max(...errBatch.map((e) => e.id));
          const prevSeen = Number(window.localStorage.getItem("streamvault.lastSeenLogErrorId") || "0");
          if (maxErrId > prevSeen) {
            window.localStorage.setItem("streamvault.lastSeenLogErrorId", String(maxErrId));
          }
        } catch {
          // Ignore storage restrictions
        }
        return;
      }
      setUnreadLogErrorCount((c) => c + errBatch.length);
    });

    api
      .getActivityLogSummary(24)
      .then((summary) => {
        if (!mounted) return;
        try {
          const seenRaw = window.localStorage.getItem("streamvault.lastSeenLogErrorId");
          const seenId = seenRaw ? Number(seenRaw) : 0;
          if (summary.latestErrorId > seenId && activeTabRef.current !== "logs") {
            setUnreadLogErrorCount((c) => (c > 0 ? c : Math.min(summary.errorCount24h || 1, 99)));
          }
        } catch {
          // Ignore storage restrictions
        }
      })
      .catch(() => {});

    return () => {
      mounted = false;
      cancelLoad();
      unlistenStatePromise.then((u) => u()).catch(() => {});
      unlistenRecsPromise.then((u) => u()).catch(() => {});
      unlistenExportQueuePromise.then((u) => u()).catch(() => {});
      unlistenExportProgressPromise.then((u) => u()).catch(() => {});
      unlistenChannelGroupsPromise.then((u) => u()).catch(() => {});
      unlistenActivityLogPromise.then((u) => u()).catch(() => {});
    };
  }, [loadInitialData]);

  const handleSkipUpdateVersion = useCallback(async (version: string) => {
    const curr = stateRef.current;
    if (!curr) return;
    try {
      await api.updateSettings({
        ...curr.settings,
        skippedUpdateVersion: version,
      });
    } catch (err) {
      setBannerError(formatError(err));
    }
  }, []);

  const handleUploadExportJobToDrive = useCallback((job: EditorExportQueueJob) => {
    const recId = job.result?.recording?.id;
    if (!recId) return;
    api
      .enqueueCloudUpload(recId)
      .then((uploadJob) => {
        setCloudUploadQueue((prev) => [
          uploadJob,
          ...prev.filter((u) => u.jobId !== uploadJob.jobId),
        ]);
        setCloudQueueOpen(true);
      })
      .catch((err) => {
        setBannerError(formatError(err));
      });
  }, []);

  const updater = useAppUpdater({
    autoCheckUpdates: state?.settings.autoCheckUpdates ?? false,
    skippedUpdateVersion: state?.settings.skippedUpdateVersion ?? null,
    ghostMode: state?.settings.ghostMode ?? false,
    ready: state !== null,
    onSkipVersion: handleSkipUpdateVersion,
  });

  const presentPlatforms = useMemo(() => {
    if (!state) return [];
    return Array.from(new Set(state.channels.map((c) => c.platform)));
  }, [state]);

  const statusCounts = useMemo(() => {
    if (!state) {
      return {
        all: 0,
        recording: 0,
        pendingApproval: 0,
        monitoring: 0,
        issues: 0,
      };
    }
    let recording = 0;
    let pendingApproval = 0;
    let monitoring = 0;
    let issues = 0;
    for (const ch of state.channels) {
      if (
        ch.status === "recording" ||
        ch.status === "graceWait" ||
        ch.status === "finalizing"
      ) {
        recording++;
      } else if (ch.status === "pendingApproval") {
        pendingApproval++;
      } else if (
        ch.status === "monitoring" ||
        ch.status === "private" ||
        ch.status === "checking" ||
        ch.status === "declinedLive" ||
        ch.status === "filteredOut"
      ) {
        monitoring++;
      } else if (ISSUE_STATUSES.includes(ch.status)) {
        issues++;
      }
    }
    return {
      all: state.channels.length,
      recording,
      pendingApproval,
      monitoring,
      issues,
    };
  }, [state]);

  const filteredChannels = useMemo(() => {
    if (!state) return [];
    const q = searchQuery.trim().toLowerCase();
    return state.channels.filter((ch) => {
      if (platformFilter !== "all" && ch.platform !== platformFilter) {
        return false;
      }
      if (statusFilter === "pendingApproval") {
        if (ch.status !== "pendingApproval") return false;
      } else if (statusFilter === "recording") {
        if (
          ch.status !== "recording" &&
          ch.status !== "graceWait" &&
          ch.status !== "finalizing"
        )
          return false;
      } else if (statusFilter === "monitoring") {
        if (
          ch.status !== "monitoring" &&
          ch.status !== "private" &&
          ch.status !== "checking" &&
          ch.status !== "declinedLive" &&
          ch.status !== "filteredOut"
        ) {
          return false;
        }
      } else if (statusFilter === "issues") {
        if (!ISSUE_STATUSES.includes(ch.status)) {
          return false;
        }
      }
      if (!q) return true;
      return (
        ch.displayName.toLowerCase().includes(q) ||
        ch.url.toLowerCase().includes(q) ||
        ch.streamerSlug.toLowerCase().includes(q) ||
        platformMeta(ch.platform).label.toLowerCase().includes(q)
      );
    });
  }, [state, searchQuery, platformFilter, statusFilter]);

  const handleConsumeEditorHandoff = useCallback(() => {
    setEditorHandoff(null);
  }, []);

  const handleGoToLibrary = useCallback(() => {
    setActiveTab("library");
  }, []);

  const handleWatchChannel = useCallback((c: Channel) => {
    setPreviewChannelId(c.id);
  }, []);

  const handleStopChannel = useCallback((id: string) => {
    api.stopChannelRecording(id).catch((err) => {
      setBannerError(formatError(err));
    });
  }, []);

  const handleResumeChannel = useCallback((id: string) => {
    api.resumeChannelRecording(id).catch((err) => {
      setBannerError(formatError(err));
    });
  }, []);

  const handleCheckChannelNow = useCallback((id: string) => {
    api.checkChannelNow(id).catch((err) => {
      setBannerError(formatError(err));
    });
  }, []);

  const handleToggleEnabled = useCallback(async (ch: Channel) => {
    try {
      await api.updateChannel(
        ch.id,
        ch.displayName,
        ch.resolutionOverride,
        ch.engineOverride,
        ch.recordModeOverride,
        !ch.enabled
      );
    } catch (err) {
      setBannerError(formatError(err));
    }
  }, []);

  const handleToggleStar = useCallback(async (ch: Channel) => {
    try {
      await api.setChannelStarred(ch.id, !ch.isStarred);
    } catch (err) {
      setBannerError(formatError(err));
    }
  }, []);

  const handleChangeResolution = useCallback(
    async (ch: Channel, res: ResolutionCap | null) => {
      try {
        await api.updateChannel(
          ch.id,
          ch.displayName,
          res,
          ch.engineOverride,
          ch.recordModeOverride,
          ch.enabled
        );
      } catch (err) {
        setBannerError(formatError(err));
      }
    },
    []
  );

  const handleChangeEngine = useCallback(
    async (ch: Channel, engine: EnginePreference | null) => {
      try {
        await api.updateChannel(
          ch.id,
          ch.displayName,
          ch.resolutionOverride,
          engine,
          ch.recordModeOverride,
          ch.enabled
        );
      } catch (err) {
        setBannerError(formatError(err));
      }
    },
    []
  );

  const handleChangeRecordMode = useCallback(
    async (ch: Channel, recordMode: RecordMode | null) => {
      try {
        await api.updateChannel(
          ch.id,
          ch.displayName,
          ch.resolutionOverride,
          ch.engineOverride,
          recordMode,
          ch.enabled
        );
      } catch (err) {
        setBannerError(formatError(err));
      }
    },
    []
  );

  const handleRenameChannel = useCallback(
    async (ch: Channel, newName: string) => {
      try {
        await api.updateChannel(
          ch.id,
          newName,
          ch.resolutionOverride,
          ch.engineOverride,
          ch.recordModeOverride,
          ch.enabled
        );
      } catch (err) {
        setBannerError(formatError(err));
        throw err;
      }
    },
    []
  );

  const handleChangeScreenshotConfig = useCallback(
    async (
      ch: Channel,
      enabledOverride: boolean | null,
      intervalOverride: number | null
    ) => {
      try {
        const updated = await api.setChannelScreenshotConfig(
          ch.id,
          enabledOverride,
          intervalOverride
        );
        setState((prev) =>
          prev
            ? {
                ...prev,
                channels: prev.channels.map((c) =>
                  c.id === updated.id ? updated : c
                ),
              }
            : prev
        );
      } catch (err) {
        setBannerError(formatError(err));
      }
    },
    []
  );

  const handleCaptureScreenshotNow = useCallback(async (channelId: string) => {
    try {
      await api.captureChannelScreenshotNow(channelId);
    } catch (err) {
      setBannerError(formatError(err));
    }
  }, []);

  const handlePreviewScreenshot = useCallback((c: Channel) => {
    setScreenshotLightboxChannelId(c.id);
  }, []);

  const handleApproveChannel = useCallback(async (id: string) => {
    setApprovalBusyIds((prev) => ({ ...prev, [id]: true }));
    setApprovalErrors((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    try {
      await api.approveChannelRecording(id);
    } catch (err) {
      setApprovalErrors((prev) => ({
        ...prev,
        [id]: formatError(err),
      }));
    } finally {
      setApprovalBusyIds((prev) => ({ ...prev, [id]: false }));
    }
  }, []);

  const handleDeclineChannel = useCallback(async (id: string) => {
    setApprovalBusyIds((prev) => ({ ...prev, [id]: true }));
    setApprovalErrors((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    try {
      await api.declineChannelRecording(id);
    } catch (err) {
      const msg = formatError(err);
      setApprovalErrors((prev) => ({ ...prev, [id]: msg }));
      setBannerError(msg);
    } finally {
      setApprovalBusyIds((prev) => ({ ...prev, [id]: false }));
    }
  }, []);

  const handleApproveAllPending = useCallback(
    async (ids: string[]) => {
      if (ids.length === 0) return;
      setApprovingAllPending(true);
      try {
        for (const id of ids) {
          await handleApproveChannel(id);
        }
      } finally {
        setApprovingAllPending(false);
      }
    },
    [handleApproveChannel]
  );

  const handleDeclineAllPending = useCallback(
    async (ids: string[]) => {
      if (ids.length === 0) return;
      setDecliningAllPending(true);
      try {
        for (const id of ids) {
          await handleDeclineChannel(id);
        }
      } finally {
        setDecliningAllPending(false);
      }
    },
    [handleDeclineChannel]
  );

  const handleDeleteChannel = useCallback((ch: Channel) => {
    setPendingDeleteChannel(ch);
  }, []);

  const handleAddChannelImages = useCallback(async (ch: Channel) => {
    const remaining = 3 - (ch.avatarImages?.length ?? 0);
    if (remaining <= 0) return;
    try {
      const selected = await openDialog({
        directory: false,
        multiple: remaining > 1,
        filters: [
          {
            name: "Hình ảnh",
            extensions: ["png", "jpg", "jpeg", "webp", "gif", "bmp"],
          },
        ],
        title: `Chọn tối đa ${remaining} ảnh gợi nhớ cho ${ch.displayName}`,
      });
      if (!selected) return;
      const rawPaths: string[] = Array.isArray(selected)
        ? selected
        : [selected as string];
      const paths = rawPaths.slice(0, remaining);
      if (paths.length === 0) return;
      const updated = await api.addChannelImages(ch.id, paths);
      setState((prev) =>
        prev
          ? {
              ...prev,
              channels: prev.channels.map((c) =>
                c.id === updated.id ? updated : c
              ),
            }
          : prev
      );
    } catch (err) {
      setBannerError(formatError(err));
    }
  }, []);

  const handleRemoveChannelImage = useCallback(
    async (channelId: string, imageName: string) => {
      try {
        const updated = await api.removeChannelImage(channelId, imageName);
        setState((prev) =>
          prev
            ? {
                ...prev,
                channels: prev.channels.map((c) =>
                  c.id === updated.id ? updated : c
                ),
              }
            : prev
        );
        setImageLightbox((curr) => {
          if (curr?.channelId !== channelId) return curr;
          if (updated.avatarImages.length === 0) return null;
          return {
            channelId,
            index: Math.min(curr.index, updated.avatarImages.length - 1),
          };
        });
      } catch (err) {
        setBannerError(formatError(err));
      }
    },
    []
  );

  const handlePreviewImage = useCallback((c: Channel, index: number) => {
    setImageLightbox({ channelId: c.id, index });
  }, []);

  useEffect(() => {
    if (activeTab === "library") {
      api.listRecordings().then((list) => setRecordings(list)).catch(() => {});
    } else if (activeTab === "logs") {
      setUnreadLogErrorCount(0);
      api
        .getActivityLogSummary(24)
        .then((summary) => {
          try {
            window.localStorage.setItem(
              "streamvault.lastSeenLogErrorId",
              String(summary.latestErrorId)
            );
          } catch {
            // Ignore storage restrictions
          }
        })
        .catch(() => {});
    }
  }, [activeTab]);

  const handleOpenLogsFor = useCallback(
    (target: Omit<ActivityLogNavigationTarget, "seq">) => {
      setLogNavigationTarget((prev) => ({
        ...target,
        seq: (prev?.seq ?? 0) + 1,
      }));
      setActiveTab("logs");
    },
    []
  );

  const handleSelectChannel = useCallback((selectedCh: Channel) => {
    setInspectedChannelId((prev) =>
      prev === selectedCh.id ? null : selectedCh.id
    );
  }, []);

  const handleChannelViewLogs = useCallback(
    (channel: Channel) => {
      handleOpenLogsFor({
        channelId: channel.id,
        sessionId: channel.activeSessionId,
        level: "all",
      });
    },
    [handleOpenLogsFor]
  );

  const handleChannelLoginPlatform = useCallback(
    (platform: Platform, channelId: string, isRelogin: boolean) => {
      setLoginModalState({ platform, channelId, isRelogin });
    },
    []
  );

  const handleConsumeLogNavigation = useCallback(() => {
    setLogNavigationTarget(null);
  }, []);

  const handleViewEditorJobLogs = useCallback(
    (jobId: string) => {
      handleOpenLogsFor({
        category: "editor",
        jobId,
        level: "all",
      });
    },
    [handleOpenLogsFor]
  );

  // Auto-reset stale platform filter when all channels for that platform are deleted.
  useEffect(() => {
    if (!state || platformFilter === "all") return;
    if (!state.channels.some((c) => c.platform === platformFilter)) {
      setPlatformFilter("all");
    }
  }, [state, platformFilter]);

  // Pause decorative orb/halo CSS animations while document is hidden to save CPU/GPU.
  useEffect(() => {
    const syncVisibility = () => {
      document.documentElement.classList.toggle("sv-doc-hidden", document.hidden);
    };
    syncVisibility();
    document.addEventListener("visibilitychange", syncVisibility);
    return () => {
      document.removeEventListener("visibilitychange", syncVisibility);
      document.documentElement.classList.remove("sv-doc-hidden");
    };
  }, []);

  useEffect(() => {
    const onGlobalKey = (e: KeyboardEvent) => {
      if (appLocked) return;
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === "n") {
        e.preventDefault();
        setNotesOpen((prev) => !prev);
      }
    };
    window.addEventListener("keydown", onGlobalKey);
    return () => window.removeEventListener("keydown", onGlobalKey);
  }, [appLocked]);

  useEffect(() => {
    if (!state) return;
    const valid = new Set(state.channels.map((c) => c.id));
    setSelectedChannelIds((prev) => {
      if (prev.size === 0) return prev;
      const next = new Set(Array.from(prev).filter((id) => valid.has(id)));
      return next.size === prev.size ? prev : next;
    });
    setInspectedChannelId((prev) => (prev && !valid.has(prev) ? null : prev));
    setPreviewChannelId((prev) => (prev && !valid.has(prev) ? null : prev));
    setScreenshotLightboxChannelId((prev) => (prev && !valid.has(prev) ? null : prev));
    setImageLightbox((prev) => (prev && !valid.has(prev.channelId) ? null : prev));
  }, [state]);

  const toggleChannelSelect = useCallback((channelId: string) => {
    setSelectedChannelIds((prev) => {
      const next = new Set(prev);
      if (next.has(channelId)) next.delete(channelId);
      else next.add(channelId);
      return next;
    });
  }, []);

  const exitChannelSelectionMode = useCallback(() => {
    setChannelSelectionMode(false);
    setSelectedChannelIds(new Set());
  }, []);

  const confirmBulkDeleteChannels = async () => {
    const ids = Array.from(selectedChannelIds);
    if (ids.length === 0) return;
    setBulkDeleteChannelsBusy(true);
    try {
      const res = await api.deleteChannelsBulk(ids);
      if (res.errors.length > 0) {
        setBannerError(res.errors.join(" | "));
        api
          .getChannelGroups()
          .then((groups) => {
            channelGroupsRef.current = groups;
            setChannelGroups(groups);
          })
          .catch(() => {});
      } else {
        const removedSet = new Set(ids);
        const nextGroups = channelGroupsRef.current.map((g) => ({
          ...g,
          channelIds: g.channelIds.filter((cid) => !removedSet.has(cid)),
        }));
        channelGroupsRef.current = nextGroups;
        setChannelGroups(nextGroups);
      }
      if (previewChannelId && ids.includes(previewChannelId)) {
        setPreviewChannelId(null);
      }
      setBulkDeleteChannelsOpen(false);
      exitChannelSelectionMode();
    } catch (err) {
      setBannerError(formatError(err));
    } finally {
      setBulkDeleteChannelsBusy(false);
    }
  };

  const handleBulkDeleteRecordings = useCallback(
    async (entries: RecordingEntry[], deleteFile: boolean) => {
      try {
        const res = await api.deleteRecordingsBulk(
          entries.map((e) => e.id),
          deleteFile
        );
        if (res.errors.length > 0) {
          setBannerError(res.errors.join(" | "));
        }
      } catch (err) {
        setBannerError(formatError(err));
        throw err;
      }
    },
    []
  );

  useEffect(() => {
    if (!screenshotLightboxChannelId) return;
    const ch = state?.channels.find((c) => c.id === screenshotLightboxChannelId);
    setScreenshotLightboxAspect(
      parseResolutionAspect(ch?.resolvedResolution) ?? DEFAULT_MEDIA_ASPECT
    );
    // Reset only when opening or switching channels in screenshot lightbox
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [screenshotLightboxChannelId]);

  useEscapeKey(Boolean(imageLightbox), () => setImageLightbox(null));
  useEscapeKey(Boolean(screenshotLightboxChannelId), () =>
    setScreenshotLightboxChannelId(null)
  );

  if (!state) {
    if (initError) {
      return (
        <div className="h-full flex flex-col items-center justify-center gap-4 bg-[var(--sv-bg)] text-[var(--sv-ink)] p-6">
          <div className="max-w-md w-full rounded-[15px] sv-glass-float p-6 space-y-3 text-center">
            <SvAlertIcon className="w-7 h-7 text-[var(--sv-rec)] mx-auto" />
            <div className="text-sm font-semibold">
              Không thể khởi tạo StreamVault
            </div>
            <p className="text-xs text-[var(--sv-ink-3)] break-words">
              {initError}
            </p>
            <button
              type="button"
              onClick={loadInitialData}
              className="sv-btn sv-btn-primary h-[34px] px-4 text-xs mx-auto"
            >
              <SvRefreshIcon className="w-3.5 h-3.5" />
              <span>Thử lại</span>
            </button>
          </div>
        </div>
      );
    }
    return (
      <div className="h-full flex flex-col items-center justify-center gap-3 bg-[var(--sv-bg)] text-[var(--sv-ink-3)] text-sm">
        <div className="w-8 h-8 rounded-full border-2 border-[var(--sv-accent-soft)] border-t-[var(--sv-accent)] animate-spin" />
        <span>Đang khởi động StreamVault...</span>
      </div>
    );
  }

  const recordingCount = statusCounts.recording;
  const stoppableChannels = state.channels.filter(
    (c) => c.status === "recording" || c.status === "graceWait"
  );
  const pausedChannels = state.channels.filter(
    (c) => c.status === "pausedByUser"
  );
  const pendingChannels = state.channels.filter(
    (c) => c.status === "pendingApproval"
  );

  const previewChannel =
    previewChannelId !== null
      ? state.channels.find((c) => c.id === previewChannelId) ?? null
      : null;

  const handleQuickDownloadYtdlp = async () => {
    setInstallingYtdlp(true);
    setBannerError(null);
    try {
      await api.downloadOrUpdateYtdlp();
    } catch (err) {
      setBannerError(typeof err === "string" ? err : String(err));
    } finally {
      setInstallingYtdlp(false);
    }
  };

  const handleQuickDownloadFfmpeg = async () => {
    setInstallingFfmpeg(true);
    setBannerError(null);
    try {
      await api.downloadOrUpdateFfmpeg();
    } catch (err) {
      setBannerError(typeof err === "string" ? err : String(err));
    } finally {
      setInstallingFfmpeg(false);
    }
  };

  const handleToggleGlobalPause = async () => {
    try {
      await api.toggleGlobalMonitoring(!state.settings.globalMonitoringPaused);
    } catch (err) {
      setBannerError(formatError(err));
    }
  };

  const handleCheckAllChannelsNow = async () => {
    if (refreshingAll) return;
    setRefreshingAll(true);
    setBannerError(null);
    try {
      await Promise.all([
        api.checkAllChannelsNow(),
        new Promise((resolve) => setTimeout(resolve, 450)),
      ]);
    } catch (err) {
      setBannerError(typeof err === "string" ? err : String(err));
    } finally {
      setRefreshingAll(false);
    }
  };

  const executeStopAllChannels = async (ids: string[]) => {
    if (ids.length === 0 || stoppingAll) return;
    setStoppingAll(true);
    setBannerError(null);
    try {
      const results = await Promise.allSettled(
        ids.map((id) => api.stopChannelRecording(id))
      );
      const errors = results
        .filter((r): r is PromiseRejectedResult => r.status === "rejected")
        .map((r) => formatError(r.reason));
      if (errors.length > 0) {
        setBannerError(
          `Không thể dừng ${errors.length}/${ids.length} luồng: ${errors[0]}`
        );
      }
    } finally {
      setStoppingAll(false);
      setPendingStopAllIds(null);
    }
  };

  const handleRequestStopAll = () => {
    const ids = stoppableChannels.map((c) => c.id);
    if (ids.length === 0 || stoppingAll) return;
    if (ids.length >= 2) {
      setPendingStopAllIds(ids);
      return;
    }
    void executeStopAllChannels(ids);
  };

  const handleConfirmStopAll = () => {
    if (!pendingStopAllIds) return;
    const liveStoppable = new Set(stoppableChannels.map((c) => c.id));
    const targetIds = pendingStopAllIds.filter((id) => liveStoppable.has(id));
    if (targetIds.length === 0) {
      setPendingStopAllIds(null);
      return;
    }
    void executeStopAllChannels(targetIds);
  };

  const handleResumeAllPaused = async () => {
    if (resumingAll || state.settings.globalMonitoringPaused) return;
    const ids = pausedChannels.map((c) => c.id);
    if (ids.length === 0) return;
    setResumingAll(true);
    setBannerError(null);
    try {
      const results = await Promise.allSettled(
        ids.map((id) => api.resumeChannelRecording(id))
      );
      const errors = results
        .filter((r): r is PromiseRejectedResult => r.status === "rejected")
        .map((r) => formatError(r.reason));
      if (errors.length > 0) {
        setBannerError(
          `Không thể quay tiếp ${errors.length}/${ids.length} luồng: ${errors[0]}`
        );
      }
    } finally {
      setResumingAll(false);
    }
  };

  const handleAddChannel = async (
    url: string,
    displayName: string | null,
    res: ResolutionCap | null,
    engine: EnginePreference | null,
    recordMode: RecordMode | null
  ) => {
    await api.addChannel(url, displayName, res, engine, recordMode);
  };

  const handleAddChannelsBulk = async (
    urls: string[],
    res: ResolutionCap | null,
    engine: EnginePreference | null,
    recordMode: RecordMode | null
  ) => {
    return api.addChannelsBulk(urls, res, engine, recordMode);
  };

  const confirmDeleteChannel = async () => {
    if (!pendingDeleteChannel) return;
    const deletedId = pendingDeleteChannel.id;
    setConfirmDeleteBusy(true);
    try {
      await api.deleteChannel(deletedId);
      const prunedGroups = assignChannelToGroup(
        channelGroupsRef.current,
        deletedId,
        null
      );
      channelGroupsRef.current = prunedGroups;
      setChannelGroups(prunedGroups);
      if (previewChannelId === deletedId) {
        setPreviewChannelId(null);
      }
      setPendingDeleteChannel(null);
    } catch (err) {
      setBannerError(formatError(err));
    } finally {
      setConfirmDeleteBusy(false);
    }
  };

  const handleSaveSettings = async (next: AppSettings) => {
    const saved = await api.updateSettings(next);
    setState((prev) => (prev ? { ...prev, settings: saved } : prev));
  };

  const handleDeleteRecording = (
    entry: RecordingEntry,
    deleteFile: boolean
  ) => {
    setPendingDeleteRecording({ entry, deleteFile });
  };

  const confirmDeleteRecording = async () => {
    if (!pendingDeleteRecording) return;
    setConfirmDeleteBusy(true);
    try {
      await api.deleteRecording(
        pendingDeleteRecording.entry.id,
        pendingDeleteRecording.deleteFile
      );
      setPendingDeleteRecording(null);
    } catch (err) {
      setBannerError(formatError(err));
    } finally {
      setConfirmDeleteBusy(false);
    }
  };

  const lightboxChannel =
    imageLightbox !== null
      ? state.channels.find((c) => c.id === imageLightbox.channelId) ?? null
      : null;

  const screenshotLightboxChannel =
    screenshotLightboxChannelId !== null
      ? state.channels.find((c) => c.id === screenshotLightboxChannelId) ?? null
      : null;

  const filterTabs: { id: StatusFilter; label: string; count: number }[] = [
    { id: "all", label: "Tất cả", count: statusCounts.all },
    { id: "recording", label: "Đang quay", count: statusCounts.recording },
    {
      id: "pendingApproval",
      label: "Chờ duyệt",
      count: statusCounts.pendingApproval,
    },
    { id: "monitoring", label: "Theo dõi", count: statusCounts.monitoring },
    { id: "issues", label: "Cần chú ý", count: statusCounts.issues },
  ];

  const activeExportCount = exportQueue.filter(
    (j) => j.status === "running" || j.status === "queued"
  ).length;

  const enginesReady =
    state.engineStatus.ffmpegAvailable && state.engineStatus.ytdlpAvailable;

  const inspectedChannel =
    inspectedChannelId !== null
      ? state.channels.find((c) => c.id === inspectedChannelId) ?? null
      : null;

  const inspectedInGroup =
    inspectedChannel !== null &&
    channelGroups.some((g) => g.channelIds.includes(inspectedChannel.id));

  return (
    <div className="sv-app-shell h-screen w-screen flex flex-col bg-[var(--sv-bg)] text-[var(--sv-ink)] overflow-hidden relative isolate">
      {/* Subtle static zero-GPU ambient gradient behind studio surfaces */}
      <div className="sv-mesh-bg" aria-hidden="true" />

      {/* Integrated frameless desktop titlebar */}
      <WindowTitleBar
        ghostMode={state.settings.ghostMode}
        recordingCount={recordingCount}
        pendingApprovalCount={pendingChannels.length}
        pinEnabled={Boolean(state.settings.appPinEnabled)}
        onLockApp={lockAppNow}
      />

      <div className="relative z-10 flex flex-1 min-w-0 min-h-0 px-2 pb-2 gap-2 overflow-hidden">
      <Sidebar
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        recordingCount={recordingCount}
        pendingApprovalCount={pendingChannels.length}
        onClickPending={() => {
          setActiveTab("channels");
          setStatusFilter("pendingApproval");
        }}
        channelCount={state.channels.length}
        recordingLibraryCount={recordings.length}
        exportQueueCount={activeExportCount}
        unreadLogErrorCount={unreadLogErrorCount}
        notesCount={notesCount}
        onOpenNotes={() => setNotesOpen(true)}
        cloudUploadActiveCount={
          cloudUploadQueue.filter(
            (j) =>
              j.status === "queued" ||
              j.status === "uploading" ||
              j.status === "verifying"
          ).length
        }
        cloudUploadTotalCount={cloudUploadQueue.length}
        onOpenCloudQueue={() => setCloudQueueOpen(true)}
        vodDownloadActiveCount={
          vodDownloadQueue.filter(
            (j) =>
              j.status === "queued" ||
              j.status === "downloading" ||
              j.status === "processing"
          ).length
        }
        vodDownloadTotalCount={vodDownloadQueue.length}
        onOpenVodModal={() => setVodDownloaderOpen(true)}
        globalPaused={state.settings.globalMonitoringPaused}
        onToggleGlobalPause={handleToggleGlobalPause}
        engineStatus={state.engineStatus}
        maxFolderSizeGb={state.settings.maxFolderSizeGb}
        minFreeDiskGb={state.settings.minFreeDiskGb}
        scratchMinFreeGb={state.settings.scratchMinFreeGb ?? 15}
        onOpenStorageSettings={() => {
          setSettingsInitialCategory("recording");
          setSettingsCategoryKey((k) => k + 1);
          setActiveTab("settings");
        }}
        discreetMode={state.settings.discreetMode || state.settings.ghostMode}
        availableUpdateVersion={updater.availableUpdate?.version ?? null}
        onOpenUpdateModal={updater.openUpdateModal}
        designStyle={style}
        isDark={isDark}
        onToggleTheme={toggleLightDark}
      />

      <main
        className={`flex-1 min-w-0 rounded-[15px] sv-glass-sheet overflow-hidden flex flex-col`}
      >
        <div
          className={
            activeTab === "editor"
              ? "flex-1 min-h-0 flex flex-col p-3 gap-2.5"
              : activeTab === "logs"
              ? "flex-1 min-h-0 flex flex-col px-6 py-5 gap-4"
              : activeTab === "settings" || activeTab === "channels"
              ? "flex-1 min-h-0 flex flex-col"
              : "w-full px-6 py-5 space-y-5 overflow-y-auto flex-1 min-h-0"
          }
        >
          <AnimatePresence initial={false}>
            {bannerError && (
              <motion.div
                key="banner-error"
                role="alert"
                initial={{ opacity: 0, y: -8, scale: 0.99 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{ opacity: 0, y: -6, scale: 0.99 }}
                transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
                className="mx-5 mt-3 shrink-0 rounded-[11px] sv-banner sv-banner-rec px-4 py-2.5 flex items-center justify-between gap-3 text-xs"
              >
                <div className="flex items-center gap-2 min-w-0">
                  <SvAlertIcon className="w-4 h-4 text-[var(--sv-rec)] shrink-0" />
                  <span className="break-words text-[var(--sv-ink)]">{bannerError}</span>
                </div>
                <button
                  type="button"
                  onClick={() => setBannerError(null)}
                  aria-label="Ẩn thông báo lỗi"
                  className="p-1 rounded-md hover:opacity-80 shrink-0 cursor-pointer"
                >
                  <SvCloseIcon className="w-3.5 h-3.5" />
                </button>
              </motion.div>
            )}
          </AnimatePresence>

          {!enginesReady && (
            <div className="mx-5 mt-3 shrink-0 rounded-[11px] sv-banner sv-banner-pend p-3.5 flex items-center justify-between gap-4 flex-wrap">
              <div className="flex items-start gap-3">
                <SvAlertIcon className="w-4 h-4 text-[var(--sv-pend)] shrink-0 mt-0.5" />
                <div className="text-xs space-y-0.5">
                  <div className="font-semibold text-[var(--sv-ink)]">
                    Thiếu công cụ ghi luồng
                  </div>
                  <div className="text-[var(--sv-ink-2)]">
                    {!state.engineStatus.ytdlpAvailable &&
                      "Chưa có yt-dlp.exe để bắt link luồng. "}
                    {!state.engineStatus.ffmpegAvailable &&
                      "Chưa có FFmpeg để ghi hình và đóng gói MP4."}
                  </div>
                </div>
              </div>

              <div className="flex items-center gap-2 flex-wrap shrink-0">
                {!state.engineStatus.ytdlpAvailable && (
                  <button
                    type="button"
                    onClick={handleQuickDownloadYtdlp}
                    disabled={installingYtdlp}
                    className="sv-btn sv-btn-pend h-[30px] px-3 text-xs"
                  >
                    <SvImportIcon className="w-3.5 h-3.5" />
                    <span>
                      {installingYtdlp
                        ? "Đang tải yt-dlp..."
                        : "Tải yt-dlp ngay"}
                    </span>
                  </button>
                )}
                {!state.engineStatus.ffmpegAvailable && (
                  <button
                    type="button"
                    onClick={handleQuickDownloadFfmpeg}
                    disabled={installingFfmpeg}
                    className="sv-btn sv-btn-primary h-[30px] px-3 text-xs"
                  >
                    <SvImportIcon className="w-3.5 h-3.5" />
                    <span>
                      {installingFfmpeg
                        ? "Đang tải FFmpeg..."
                        : "Tải FFmpeg ngay"}
                    </span>
                  </button>
                )}
              </div>
            </div>
          )}

          {state.settings.globalMonitoringPaused && (
            <div className="mx-5 mt-3 shrink-0 rounded-[11px] sv-banner sv-banner-pend px-4 py-2 flex items-center justify-between gap-3 text-xs">
              <div className="flex items-center gap-2">
                <SvPauseIcon className="w-3.5 h-3.5 text-[var(--sv-pend)] shrink-0" />
                <span className="text-[var(--sv-ink)]">
                  Đang tạm dừng quét tự động toàn bộ kênh (các phiên đang quay vẫn tiếp tục).
                </span>
              </div>
              <button
                type="button"
                onClick={handleToggleGlobalPause}
                className="sv-btn sv-btn-pend h-[26px] px-2.5 text-[11px] shrink-0"
              >
                Tiếp tục quét
              </button>
            </div>
          )}

          {activeTab === "channels" && (
            <div
              key="tab-channels"
              className="flex-1 min-h-0 flex overflow-hidden sv-view-enter"
            >
              <div className="flex-1 min-w-0 overflow-y-auto px-6 py-5 space-y-4">
                <ChannelMonitorHeading
                  totalChannels={state.channels.length}
                  recordingCount={recordingCount}
                  stoppableCount={stoppableChannels.length}
                  pausedCount={pausedChannels.length}
                  globalMonitoringPaused={state.settings.globalMonitoringPaused}
                  refreshingAll={refreshingAll}
                  stoppingAll={stoppingAll}
                  resumingAll={resumingAll}
                  onImport={() => setImportModalOpen(true)}
                  onExport={() => setExportModalOpen(true)}
                  onRefreshAll={() => void handleCheckAllChannelsNow()}
                  onStopAll={handleRequestStopAll}
                  onResumeAll={() => void handleResumeAllPaused()}
                  onOpenMultiView={() => setMultiViewOpen(true)}
                  onAddChannel={() => setAddModalOpen(true)}
                />

                {/* Compact 4-Card Studio Stats Strip */}
                <div
                  className="grid grid-cols-2 lg:grid-cols-4 gap-2.5"
                  aria-label="Thống kê nhanh"
                >
                  <button
                    type="button"
                    onClick={() =>
                      setStatusFilter(
                        statusFilter === "recording" ? "all" : "recording"
                      )
                    }
                    className={`sv-card sv-card-interactive sv-spotlight text-left rounded-[12px] px-3.5 py-2.5 cursor-pointer ${
                      statusFilter === "recording"
                        ? "border-[var(--sv-rec)]"
                        : recordingCount > 0
                        ? "border-l-[2.5px] border-l-[var(--sv-rec)] border-[var(--sv-border-strong)]"
                        : ""
                    }`}
                  >
                    <div className="flex items-center justify-between text-[11px] font-medium text-[var(--sv-ink-3)]">
                      <span>Đang ghi hình</span>
                      {recordingCount > 0 ? (
                        <span className="sv-rec-halo" />
                      ) : (
                        <span className="w-1.5 h-1.5 rounded-full bg-[var(--sv-border-strong)]" />
                      )}
                    </div>
                    <div className="mt-1 flex items-baseline gap-1.5 font-num tabular-nums">
                      <span
                        className={`text-[20px] font-bold leading-none ${
                          recordingCount > 0
                            ? "text-[var(--sv-rec)]"
                            : "text-[var(--sv-ink)]"
                        }`}
                      >
                        {recordingCount}
                      </span>
                      <span className="text-[11px] text-[var(--sv-ink-3)]">
                        / {state.settings.maxConcurrentRecordings} luồng
                      </span>
                      {recordingCount > 0 && (
                        <span className="sv-live-eq ml-auto" aria-hidden="true">
                          <span />
                          <span />
                          <span />
                        </span>
                      )}
                    </div>
                  </button>

                  <button
                    type="button"
                    onClick={() =>
                      setStatusFilter(
                        statusFilter === "pendingApproval"
                          ? "all"
                          : "pendingApproval"
                      )
                    }
                    className={`sv-card sv-card-interactive sv-spotlight text-left rounded-[13px] px-3.5 py-2.5 cursor-pointer ${
                      statusFilter === "pendingApproval"
                        ? "border-[var(--sv-pend)] border-l-[2.5px] border-l-[var(--sv-pend)]"
                        : pendingChannels.length > 0
                        ? "border-l-[2.5px] border-l-[var(--sv-pend)] border-[var(--sv-border-strong)]"
                        : ""
                    }`}
                  >
                    <div className="flex items-center justify-between text-[11px] font-medium text-[var(--sv-ink-3)]">
                      <span>Chờ xét duyệt</span>
                      <SvBellIcon
                        className={`w-3.5 h-3.5 ${
                          pendingChannels.length > 0
                            ? "text-[var(--sv-pend)] sv-icon-wiggle-hover"
                            : "text-[var(--sv-ink-3)] opacity-60"
                        }`}
                      />
                    </div>
                    <div className="mt-1 flex items-baseline gap-1.5 font-num tabular-nums">
                      <span
                        className={`text-[20px] font-bold leading-none ${
                          pendingChannels.length > 0
                            ? "text-[var(--sv-pend)]"
                            : "text-[var(--sv-ink)]"
                        }`}
                      >
                        {pendingChannels.length}
                      </span>
                      <span className="text-[11px] text-[var(--sv-ink-3)]">
                        kênh live
                      </span>
                    </div>
                  </button>

                  <button
                    type="button"
                    onClick={() =>
                      setStatusFilter(
                        statusFilter === "monitoring" ? "all" : "monitoring"
                      )
                    }
                    className={`sv-card sv-card-interactive sv-spotlight text-left rounded-[13px] px-3.5 py-2.5 cursor-pointer ${
                      statusFilter === "monitoring"
                        ? "border-[var(--sv-ok)] border-l-[2.5px] border-l-[var(--sv-ok)]"
                        : ""
                    }`}
                  >
                    <div className="flex items-center justify-between text-[11px] font-medium text-[var(--sv-ink-3)]">
                      <span>Đang theo dõi</span>
                      <span
                        className="w-1.5 h-1.5 rounded-full"
                        style={{
                          background:
                            statusCounts.monitoring > 0
                              ? "var(--sv-ok)"
                              : "var(--sv-border-strong)",
                        }}
                      />
                    </div>
                    <div className="mt-1 flex items-baseline gap-1.5 font-num tabular-nums">
                      <span className="text-[20px] font-bold leading-none text-[var(--sv-ink)]">
                        {statusCounts.monitoring}
                      </span>
                      <span className="text-[11px] text-[var(--sv-ink-3)]">
                        / {state.channels.length} kênh
                      </span>
                    </div>
                  </button>

                  {statusCounts.issues > 0 ? (
                    <button
                      type="button"
                      onClick={() =>
                        setStatusFilter(
                          statusFilter === "issues" ? "all" : "issues"
                        )
                      }
                      className={`sv-card sv-card-interactive sv-spotlight text-left rounded-[13px] px-3.5 py-2.5 cursor-pointer ${
                        statusFilter === "issues"
                          ? "border-[var(--sv-rec)] border-l-[2.5px] border-l-[var(--sv-rec)]"
                          : "border-[var(--sv-rec-line)]"
                      }`}
                    >
                      <div className="flex items-center justify-between text-[11px] font-medium text-[var(--sv-ink-3)]">
                        <span>Cần chú ý</span>
                        <SvAlertIcon className="w-3.5 h-3.5 text-[var(--sv-rec)]" />
                      </div>
                      <div className="mt-1 flex items-baseline gap-1.5 font-num tabular-nums">
                        <span className="text-[20px] font-bold leading-none text-[var(--sv-rec)]">
                          {statusCounts.issues}
                        </span>
                        <span className="text-[11px] text-[var(--sv-ink-3)]">
                          cần xử lý
                        </span>
                      </div>
                    </button>
                  ) : (
                    <button
                      type="button"
                      onClick={() => setActiveTab("library")}
                      className="sv-card sv-card-interactive sv-spotlight text-left rounded-[13px] px-3.5 py-2.5 cursor-pointer"
                    >
                      <div className="flex items-center justify-between text-[11px] font-medium text-[var(--sv-ink-3)]">
                        <span>Thư viện</span>
                        <SvVaultIcon className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
                      </div>
                      <div className="mt-1 flex items-baseline gap-1.5 font-num tabular-nums min-w-0">
                        <span className="text-[20px] font-bold leading-none text-[var(--sv-ink)]">
                          {recordings.length}
                        </span>
                        <span className="text-[11px] text-[var(--sv-ink-3)] truncate">
                          video · {formatBytes(state.engineStatus.saveDirUsedBytes)}
                        </span>
                      </div>
                    </button>
                  )}
                </div>

                {/* Ultra-Compact Live-Detected Bar (1 slim line by default, scrollable max-h cap when expanded) */}
                <AnimatePresence initial={false}>
                  {pendingChannels.length > 0 && (() => {
                    const isSingle = pendingChannels.length === 1;
                    const singleCh = pendingChannels[0];
                    const singleMeta = platformMeta(singleCh.platform);
                    const batchPendingBusy =
                      approvingAllPending || decliningAllPending;
                    const singleBusy =
                      batchPendingBusy || Boolean(approvalBusyIds[singleCh.id]);
                    const singleErr = approvalErrors[singleCh.id];
                    const previewNames = pendingChannels
                      .slice(0, 2)
                      .map((c) => c.displayName)
                      .join(", ");
                    const extraCount = Math.max(0, pendingChannels.length - 2);

                    return (
                      <motion.div
                        key="pending-channels-banner"
                        initial={{ opacity: 0, y: -6, scale: 0.99 }}
                        animate={{ opacity: 1, y: 0, scale: 1 }}
                        exit={{ opacity: 0, y: -4, scale: 0.99 }}
                        transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
                        className="rounded-[11px] sv-banner sv-banner-pend overflow-hidden"
                      >
                        <div className="px-3 py-1.5 min-h-[38px] flex items-center justify-between gap-2.5 flex-wrap sm:flex-nowrap">
                          <div className="flex items-center gap-2 min-w-0 flex-1">
                            <span className="w-2 h-2 rounded-full bg-[var(--sv-pend)] animate-pulse shrink-0" />
                            {isSingle ? (
                              <>
                                <span
                                  className={`text-[10px] font-medium px-1.5 py-[1px] rounded-[5px] whitespace-nowrap shrink-0 ${singleMeta.badgeClass}`}
                                >
                                  {singleMeta.label}
                                </span>
                                <span className="text-xs font-semibold text-[var(--sv-ink)] truncate">
                                  {singleCh.displayName}
                                </span>
                                <span className="hidden sm:inline text-[11px] text-[var(--sv-ink-3)] shrink-0">
                                  đang live
                                </span>
                                {singleCh.resolvedResolution && (
                                  <span className="hidden md:inline text-[10.5px] font-num text-[var(--sv-ink-3)] shrink-0">
                                    · {singleCh.resolvedResolution}
                                  </span>
                                )}
                                {singleCh.liveDetectedAt && (
                                  <span className="hidden lg:inline text-[10.5px] font-num tabular-nums text-[var(--sv-ink-3)] shrink-0">
                                    · {formatDateTime(singleCh.liveDetectedAt)}
                                  </span>
                                )}
                                {singleErr && (
                                  <span className="text-[11px] text-[var(--sv-rec)] truncate">
                                    {singleErr}
                                  </span>
                                )}
                              </>
                            ) : (
                              <>
                                <span className="text-xs font-semibold text-[var(--sv-ink)] whitespace-nowrap shrink-0">
                                  {pendingChannels.length} live chờ duyệt
                                </span>
                                <span className="hidden sm:inline text-[11.5px] text-[var(--sv-ink-2)] truncate">
                                  {previewNames}
                                </span>
                                {extraCount > 0 && (
                                  <span className="hidden sm:inline-flex items-center sv-count-badge shrink-0">
                                    +{extraCount}
                                  </span>
                                )}
                              </>
                            )}
                          </div>

                          <div className="flex items-center gap-1.5 shrink-0">
                            {isSingle ? (
                              <>
                                <button
                                  type="button"
                                  disabled={singleBusy}
                                  onClick={() => handleApproveChannel(singleCh.id)}
                                  className="sv-btn sv-btn-pend h-[25px] px-2.5 text-[11px]"
                                >
                                  <SvCheckIcon className="w-3 h-3" />
                                  <span>{singleBusy ? "Đang bắt..." : "Ghi"}</span>
                                </button>
                                <button
                                  type="button"
                                  disabled={singleBusy}
                                  onClick={() => handleDeclineChannel(singleCh.id)}
                                  className="sv-btn h-[25px] px-2 text-[11px]"
                                >
                                  Bỏ
                                </button>
                              </>
                            ) : (
                              <>
                                <button
                                  type="button"
                                  disabled={batchPendingBusy}
                                  onClick={() =>
                                    handleApproveAllPending(
                                      pendingChannels.map((c) => c.id)
                                    )
                                  }
                                  className="sv-btn sv-btn-pend h-[25px] px-2.5 text-[11px]"
                                >
                                  <SvCheckIcon className="w-3 h-3" />
                                  <span>
                                    {approvingAllPending
                                      ? "Đang bắt..."
                                      : "Ghi tất cả"}
                                  </span>
                                </button>
                                <button
                                  type="button"
                                  disabled={batchPendingBusy}
                                  onClick={() =>
                                    handleDeclineAllPending(
                                      pendingChannels.map((c) => c.id)
                                    )
                                  }
                                  className="sv-btn h-[25px] px-2 text-[11px]"
                                >
                                  {decliningAllPending ? "..." : "Bỏ hết"}
                                </button>
                                <button
                                  type="button"
                                  onClick={() => setPendingExpanded((v) => !v)}
                                  className="sv-btn h-[25px] px-2 text-[11px]"
                                  aria-expanded={pendingExpanded}
                                >
                                  <SvChevronIcon
                                    className={`w-3 h-3 transition-transform duration-150 ${
                                      pendingExpanded ? "" : "-rotate-90"
                                    }`}
                                  />
                                  <span>
                                    {pendingExpanded
                                      ? "Thu gọn"
                                      : `Danh sách (${pendingChannels.length})`}
                                  </span>
                                </button>
                              </>
                            )}
                          </div>
                        </div>

                        <AnimatePresence initial={false}>
                          {!isSingle && pendingExpanded && (
                            <motion.div
                              key="pending-channels-list"
                              initial={{ opacity: 0, y: -4 }}
                              animate={{ opacity: 1, y: 0 }}
                              exit={{ opacity: 0, y: -4 }}
                              transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
                              className="max-h-[168px] overflow-y-auto divide-y divide-[var(--sv-border)] bg-[var(--sv-bg-well)] border-t border-[var(--sv-border)]"
                            >
                              {pendingChannels.map((ch) => {
                                const pMeta = platformMeta(ch.platform);
                                const busy =
                                  batchPendingBusy ||
                                  Boolean(approvalBusyIds[ch.id]);
                                const errMsg = approvalErrors[ch.id];
                                return (
                                  <div
                                    key={ch.id}
                                    className="px-3 py-1.5 flex items-center justify-between gap-2"
                                  >
                                    <div className="flex items-center gap-2 min-w-0 flex-1">
                                      <span
                                        className={`text-[10px] font-medium px-1.5 py-[1px] rounded-[5px] whitespace-nowrap shrink-0 ${pMeta.badgeClass}`}
                                      >
                                        {pMeta.label}
                                      </span>
                                      <span className="text-[12px] font-semibold text-[var(--sv-ink)] truncate">
                                        {ch.displayName}
                                      </span>
                                      {ch.resolvedResolution && (
                                        <span className="hidden sm:inline text-[10.5px] font-num text-[var(--sv-ink-3)] shrink-0">
                                          {ch.resolvedResolution}
                                        </span>
                                      )}
                                      {ch.liveDetectedAt && (
                                        <span className="hidden md:inline text-[10.5px] font-num tabular-nums text-[var(--sv-ink-3)] shrink-0">
                                          {formatDateTime(ch.liveDetectedAt)}
                                        </span>
                                      )}
                                      {errMsg && (
                                        <span className="text-[10.5px] text-[var(--sv-rec)] truncate">
                                          {errMsg}
                                        </span>
                                      )}
                                    </div>

                                    <div className="flex items-center gap-1 shrink-0">
                                      <button
                                        type="button"
                                        disabled={busy}
                                        onClick={() => handleApproveChannel(ch.id)}
                                        className="sv-btn sv-btn-pend h-[23px] px-2 text-[10.5px]"
                                      >
                                        <SvCheckIcon className="w-2.5 h-2.5" />
                                        <span>{busy ? "..." : "Ghi"}</span>
                                      </button>
                                      <button
                                        type="button"
                                        disabled={busy}
                                        onClick={() => handleDeclineChannel(ch.id)}
                                        className="sv-btn h-[23px] px-2 text-[10.5px]"
                                      >
                                        Bỏ
                                      </button>
                                    </div>
                                  </div>
                                );
                              })}
                            </motion.div>
                          )}
                        </AnimatePresence>
                      </motion.div>
                    );
                  })()}
                </AnimatePresence>

                {state.channels.length > 0 && (
                  <div className="flex items-center justify-between gap-3 flex-wrap">
                    <div
                      role="tablist"
                      aria-label="Lọc trạng thái kênh"
                      className="inline-flex items-center gap-0.5 p-[3px] rounded-full sv-well flex-wrap"
                    >
                      {filterTabs.map((tab) => {
                        const active = statusFilter === tab.id;
                        return (
                          <button
                            key={tab.id}
                            type="button"
                            role="tab"
                            aria-selected={active}
                            onClick={() => setStatusFilter(tab.id)}
                            className={`relative inline-flex items-center gap-1.5 h-[28px] px-3 rounded-full text-xs border transition-[background-color,border-color,color] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] cursor-pointer whitespace-nowrap ${
                              active
                                ? "bg-[var(--sv-glass-pill)] border-[var(--sv-border-strong)] text-[var(--sv-ink)] font-semibold"
                                : "border-transparent text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] font-medium"
                            }`}
                          >
                            <span className="relative z-10">{tab.label}</span>
                            <span
                              className={`relative z-10 text-[10.5px] font-num tabular-nums ${
                                active
                                  ? "text-[var(--sv-accent)]"
                                  : tab.id === "pendingApproval" && tab.count > 0
                                  ? "text-[var(--sv-pend)]"
                                  : tab.id === "recording" && tab.count > 0
                                  ? "text-[var(--sv-rec)]"
                                  : "text-[var(--sv-ink-3)] opacity-75"
                              }`}
                            >
                              {tab.count}
                            </span>
                          </button>
                        );
                      })}
                    </div>

                    <div className="flex items-center gap-2 flex-wrap flex-1 justify-end min-w-[240px]">
                      <div className="relative flex-1 min-w-[180px] max-w-[240px]">
                        <SvSearchIcon className="w-3.5 h-3.5 text-[var(--sv-ink-3)] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
                        <input
                          type="text"
                          value={searchQuery}
                          onChange={(e) => setSearchQuery(e.target.value)}
                          placeholder="Tìm kênh..."
                          className="w-full h-[32px] pl-8 pr-7 rounded-full sv-input text-xs"
                        />
                        {searchQuery && (
                          <button
                            type="button"
                            onClick={() => setSearchQuery("")}
                            aria-label="Xóa từ khóa tìm kiếm"
                            className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
                          >
                            <SvCloseIcon className="w-3 h-3" />
                          </button>
                        )}
                      </div>

                      <select
                        aria-label="Lọc theo nền tảng"
                        value={platformFilter}
                        onChange={(e) =>
                          setPlatformFilter(e.target.value as Platform | "all")
                        }
                        className="rounded-[10px] sv-input text-xs"
                      >
                        <option value="all">Tất cả nền tảng</option>
                        {presentPlatforms.map((p) => (
                          <option key={p} value={p}>
                            {platformMeta(p).label}
                          </option>
                        ))}
                      </select>

                      <button
                        type="button"
                        onClick={() => setCreatingGroup((prev) => !prev)}
                        title="Tạo nhóm kênh mới"
                        className={`sv-btn h-[32px] px-2.5 text-xs ${
                          creatingGroup ? "sv-btn-active" : ""
                        }`}
                      >
                        <SvFolderPlusIcon className="w-3.5 h-3.5" />
                        <span>Nhóm</span>
                      </button>

                      <button
                        type="button"
                        onClick={() =>
                          channelSelectionMode
                            ? exitChannelSelectionMode()
                            : setChannelSelectionMode(true)
                        }
                        className={`sv-btn h-[32px] px-2.5 text-xs ${
                          channelSelectionMode ? "sv-btn-active" : ""
                        }`}
                      >
                        <SvCheckSquareIcon className="w-3.5 h-3.5" />
                        <span>{channelSelectionMode ? "Xong" : "Chọn"}</span>
                      </button>

                      {channelSelectionMode && filteredChannels.length > 0 && (
                        <button
                          type="button"
                          onClick={() => {
                            const allSelected = filteredChannels.every((c) =>
                              selectedChannelIds.has(c.id)
                            );
                            setSelectedChannelIds(
                              allSelected
                                ? new Set()
                                : new Set(filteredChannels.map((c) => c.id))
                            );
                          }}
                          className="sv-btn h-[32px] px-2.5 text-xs"
                        >
                          {filteredChannels.every((c) =>
                            selectedChannelIds.has(c.id)
                          )
                            ? "Bỏ chọn"
                            : `Chọn hết (${filteredChannels.length})`}
                        </button>
                      )}

                      {channelGroups.length >= 2 &&
                        !searchQuery.trim() &&
                        platformFilter === "all" &&
                        statusFilter === "all" && (
                          <DateGroupToggleAllButton
                            allExpanded={channelGroups.every(
                              (g) => !g.collapsed
                            )}
                            onToggle={() => {
                              const allOpen = channelGroups.every(
                                (g) => !g.collapsed
                              );
                              updateChannelGroups((prev) =>
                                setAllChannelGroupsCollapsed(prev, allOpen)
                              );
                            }}
                          />
                        )}
                    </div>
                  </div>
                )}

                {state.channels.length === 0 ? (
                  <div className="rounded-[15px] border border-dashed border-[var(--sv-border-strong)] sv-well p-14 text-center">
                    <div className="w-12 h-12 rounded-[14px] sv-icon-box flex items-center justify-center mx-auto mb-3.5 text-[var(--sv-accent)]">
                      <SvRadarIcon className="w-6 h-6" />
                    </div>
                    <div className="text-base font-semibold text-[var(--sv-ink)]">
                      Chưa có kênh nào được theo dõi
                    </div>
                    <div className="text-xs text-[var(--sv-ink-3)] mt-1.5 mb-5 max-w-md mx-auto leading-relaxed">
                      Dán 1 đường dẫn livestream hoặc nhập hàng loạt danh sách URL từ 25+ nền tảng để StreamVault tự động theo dõi và ghi hình.
                    </div>
                    <button
                      type="button"
                      onClick={() => setAddModalOpen(true)}
                      className="sv-btn sv-btn-primary h-[34px] px-4 text-xs mx-auto"
                    >
                      <SvPlusIcon className="w-4 h-4" />
                      <span>Thêm kênh đầu tiên</span>
                    </button>
                  </div>
                ) : (
                  <ChannelMonitorList
                    channels={state.channels}
                    filteredChannels={filteredChannels}
                    isFiltering={
                      searchQuery.trim().length > 0 ||
                      platformFilter !== "all" ||
                      statusFilter !== "all"
                    }
                    groups={channelGroups}
                    creatingGroup={creatingGroup}
                    onCloseCreateGroup={() => setCreatingGroup(false)}
                    onUpdateGroups={updateChannelGroups}
                    onResetFilters={() => {
                      setSearchQuery("");
                      setPlatformFilter("all");
                      setStatusFilter("all");
                    }}
                    renderChannelCard={(ch, options) => (
                      <ChannelCard
                        key={ch.id}
                        channel={ch}
                        previewPort={state.previewPort}
                        defaultResolution={state.settings.defaultResolution}
                        defaultScreenshotEnabled={
                          state.settings.liveScreenshotEnabled
                        }
                        defaultScreenshotIntervalSecs={
                          state.settings.liveScreenshotIntervalSecs
                        }
                        approvalBusy={Boolean(approvalBusyIds[ch.id])}
                        isSelected={inspectedChannelId === ch.id}
                        onSelectChannel={handleSelectChannel}
                        onDragStartChannel={options.onDragStartChannel}
                        onDragEndChannel={options.onDragEndChannel}
                        onWatch={handleWatchChannel}
                        onStop={handleStopChannel}
                        onResume={handleResumeChannel}
                        onApprove={handleApproveChannel}
                        onDecline={handleDeclineChannel}
                        onCheckNow={handleCheckChannelNow}
                        onToggleStar={handleToggleStar}
                        onPreviewScreenshot={handlePreviewScreenshot}
                        onPreviewImage={handlePreviewImage}
                        onViewLogs={handleChannelViewLogs}
                        onLoginPlatform={handleChannelLoginPlatform}
                        platformAuthSessions={state.settings.platformAuthSessions}
                        selectionMode={channelSelectionMode}
                        selected={selectedChannelIds.has(ch.id)}
                        onToggleSelect={toggleChannelSelect}
                      />
                    )}
                  />
                )}

                {channelSelectionMode && (
                  <div className="sticky bottom-3 z-30 rounded-[14px] sv-glass-float px-4 py-3 flex items-center justify-between gap-3 flex-wrap">
                    <div className="text-xs text-[var(--sv-ink-2)]">
                      Đã chọn{" "}
                      <strong className="font-num text-[var(--sv-accent)]">
                        {selectedChannelIds.size}
                      </strong>{" "}
                      kênh
                    </div>
                    <div className="flex items-center gap-2">
                      <button
                        type="button"
                        onClick={exitChannelSelectionMode}
                        className="sv-btn h-[30px] px-3 text-xs"
                      >
                        Hủy chọn
                      </button>
                      <button
                        type="button"
                        disabled={
                          selectedChannelIds.size === 0 || bulkDeleteChannelsBusy
                        }
                        onClick={() => setBulkDeleteChannelsOpen(true)}
                        className="sv-btn sv-btn-danger h-[30px] px-3.5 text-xs"
                      >
                        <SvTrashIcon className="w-3.5 h-3.5" />
                        <span>Xóa đã chọn ({selectedChannelIds.size})</span>
                      </button>
                    </div>
                  </div>
                )}
              </div>

              <AnimatePresence initial={false}>
                {inspectedChannel && (
                  <ChannelDetailInspector
                    channel={inspectedChannel}
                    previewPort={state.previewPort}
                    defaultResolution={state.settings.defaultResolution}
                    defaultRecordMode={state.settings.defaultRecordMode}
                    defaultScreenshotEnabled={
                      state.settings.liveScreenshotEnabled
                    }
                    defaultScreenshotIntervalSecs={
                      state.settings.liveScreenshotIntervalSecs
                    }
                    approvalBusy={Boolean(approvalBusyIds[inspectedChannel.id])}
                    inGroup={inspectedInGroup}
            escapeDisabled={Boolean(
              imageLightbox ||
                screenshotLightboxChannelId ||
                multiViewOpen ||
                previewChannelId
            )}
                    onClose={() => setInspectedChannelId(null)}
                    onWatch={handleWatchChannel}
                    onStop={handleStopChannel}
                    onResume={handleResumeChannel}
                    onApprove={handleApproveChannel}
                    onDecline={handleDeclineChannel}
                    onCheckNow={handleCheckChannelNow}
                    onToggleEnabled={handleToggleEnabled}
                    onToggleStar={handleToggleStar}
                    onChangeResolution={handleChangeResolution}
                    onChangeEngine={handleChangeEngine}
                    onChangeRecordMode={handleChangeRecordMode}
                    onChangeScreenshotConfig={handleChangeScreenshotConfig}
                    onCaptureScreenshotNow={handleCaptureScreenshotNow}
                    onPreviewScreenshot={handlePreviewScreenshot}
                    onRename={handleRenameChannel}
                    onDelete={handleDeleteChannel}
                    onAddImages={handleAddChannelImages}
                    onRemoveImage={handleRemoveChannelImage}
                    onPreviewImage={handlePreviewImage}
                    onViewLogs={(channel) =>
                      handleOpenLogsFor({
                        channelId: channel.id,
                        sessionId: channel.activeSessionId,
                        level: "all",
                      })
                    }
                    onLoginPlatform={(platform, channelId, isRelogin) =>
                      setLoginModalState({ platform, channelId, isRelogin })
                    }
                    platformAuthSessions={state.settings.platformAuthSessions}
                    onRemoveFromGroup={(cid) =>
                      updateChannelGroups((prev) =>
                        assignChannelToGroup(prev, cid, null)
                      )
                    }
                  />
                )}
              </AnimatePresence>
            </div>
          )}

          {activeTab === "library" && (
            <div
              key="tab-library"
              className="space-y-5 sv-view-enter"
            >
            <LibraryView
              recordings={recordings}
              previewPort={state.previewPort}
              saveDir={state.settings.saveDir}
              discreetMode={state.settings.discreetMode || state.settings.ghostMode}
              appLocked={effectiveLocked}
              exportQueue={exportQueue}
              cloudUploadQueue={cloudUploadQueue}
              vodDownloadQueue={vodDownloadQueue}
              onRefresh={handleRefreshRecordings}
              onOpenFolder={(id) =>
                api.openRecordingInFolder(id).catch((err) => {
                  setBannerError(typeof err === "string" ? err : String(err));
                })
              }
              onEdit={(entry) => {
                setEditorHandoff((prev) => ({
                  recording: entry,
                  seq: (prev?.seq ?? 0) + 1,
                }));
                setActiveTab("editor");
              }}
              onTogglePin={(entry, pinned) =>
                api.setRecordingPinned(entry.id, pinned).catch((err) => {
                  setBannerError(formatError(err));
                })
              }
              onUploadToDrive={(entry) => {
                api
                  .enqueueCloudUpload(entry.id)
                  .then(() => setCloudQueueOpen(true))
                  .catch((err) => setBannerError(formatError(err)));
              }}
              onBulkUploadToDrive={(entries) => {
                api
                  .enqueueCloudUploadBulk(entries.map((e) => e.id))
                  .then(() => setCloudQueueOpen(true))
                  .catch((err) => setBannerError(formatError(err)));
              }}
              onOpenCloudQueue={() => setCloudQueueOpen(true)}
              onOpenQuickMerge={(entries) => {
                setQuickMergeEntries(entries);
                setQuickMergeModalOpen(true);
              }}
              onOpenVodDownloader={() => setVodDownloaderOpen(true)}
              onDelete={handleDeleteRecording}
              onBulkDelete={handleBulkDeleteRecordings}
            />
            </div>
          )}

          <div
            className={
              activeTab === "editor"
                ? "flex-1 min-h-0 flex flex-col sv-view-enter"
                : "hidden"
            }
          >
            <VideoEditorView
              isActive={activeTab === "editor"}
              recordings={recordings}
              previewPort={state.previewPort}
              saveDir={state.settings.saveDir}
              discreetMode={state.settings.discreetMode || state.settings.ghostMode}
              appLocked={effectiveLocked}
              ffmpegAvailable={state.engineStatus.ffmpegAvailable}
              cloudSyncEnabled={(state.settings.cloudSync?.mode ?? "disabled") !== "disabled"}
              cloudSyncAutoUpload={
                (state.settings.cloudSync?.mode ?? "disabled") !== "disabled" &&
                (state.settings.cloudSync?.trigger === "editedOnly" ||
                  state.settings.cloudSync?.trigger === "both")
              }
              pendingHandoff={editorHandoff}
              onConsumeHandoff={handleConsumeEditorHandoff}
              onGoToLibrary={handleGoToLibrary}
              exportQueue={exportQueue}
              onQueueUpdated={setExportQueue}
              onUploadExportJobToDrive={handleUploadExportJobToDrive}
              onViewJobLogs={handleViewEditorJobLogs}
            />
          </div>

          {activeTab === "logs" && (
            <div
              key="tab-logs"
              className="flex-1 min-h-0 flex flex-col gap-4 sv-view-enter"
            >
            <ActivityLogView
              channels={state.channels}
              settings={state.settings}
              engineStatus={state.engineStatus}
              supportedPlatforms={supportedPlatforms}
              navigationTarget={logNavigationTarget}
              onConsumeNavigationTarget={handleConsumeLogNavigation}
              onOpenSettings={(cat) => {
                setSettingsInitialCategory(cat);
                setSettingsCategoryKey((k) => k + 1);
                setActiveTab("settings");
              }}
              onOpenPlatformLogin={(platform, channelId, isRelogin) =>
                setLoginModalState({ platform, channelId, isRelogin })
              }
              onSettingsUpdated={(updated) =>
                setState((prev) => (prev ? { ...prev, settings: updated } : prev))
              }
            />
            </div>
          )}

          {activeTab === "settings" && (
            <div
              key="tab-settings"
              className="flex-1 min-h-0 flex flex-col sv-view-enter"
            >
            <SettingsView
              settings={state.settings}
              engineStatus={state.engineStatus}
              supportedPlatforms={supportedPlatforms}
              initialCategory={settingsInitialCategory}
              initialCategoryKey={settingsCategoryKey}
              onSaveSettings={handleSaveSettings}
              onOpenPlatformLogin={(platform, isRelogin) =>
                setLoginModalState({ platform, isRelogin })
              }
              onLogoutPlatformAuth={async (platform) => {
                const updated = await api.logoutPlatformAuth(platform);
                setState((prev) =>
                  prev ? { ...prev, settings: updated } : prev
                );
              }}
              onSettingsUpdated={(updated) =>
                setState((prev) => (prev ? { ...prev, settings: updated } : prev))
              }
              onLockApp={lockAppNow}
              updater={updater}
              designStyle={style}
              colorMode={colorMode}
              resolvedMode={resolvedMode}
              glassAccent={glassAccent}
              glassBlur={glassBlur}
              glassOpacity={glassOpacity}
              onChangeStyle={setStyle}
              onChangeColorMode={setColorMode}
              onChangeGlassAccent={setGlassAccent}
              onChangeGlassBlur={setGlassBlur}
              onChangeGlassOpacity={setGlassOpacity}
              onToggleAutoStart={async (enabled) => {
                try {
                  await api.setAutoStart(enabled);
                } catch (err) {
                  setBannerError(formatError(err));
                  throw err;
                }
              }}
              onRefreshEngine={async (checkRemoteUpdates = false) => {
                try {
                  const freshStatus = await api.refreshEngineStatus(checkRemoteUpdates);
                  setState((prev) =>
                    prev ? { ...prev, engineStatus: freshStatus } : prev
                  );
                  return freshStatus;
                } catch (err) {
                  setBannerError(formatError(err));
                  throw err;
                }
              }}
              onDownloadYtdlp={() => api.downloadOrUpdateYtdlp()}
              onDownloadFfmpeg={() => api.downloadOrUpdateFfmpeg()}
            />
            </div>
          )}
        </div>
      </main>
      </div>

      <AddChannelModal
        open={addModalOpen}
        supportedPlatforms={supportedPlatforms}
        defaultRecordMode={state.settings.defaultRecordMode}
        onClose={() => setAddModalOpen(false)}
        onAdd={handleAddChannel}
        onAddBulk={handleAddChannelsBulk}
      />

      <PlatformLoginModal
        platform={loginModalState?.platform ?? null}
        platformSpec={
          loginModalState
            ? supportedPlatforms.find((p) => p.id === loginModalState.platform)
            : undefined
        }
        triggerChannelId={loginModalState?.channelId ?? null}
        isRelogin={loginModalState?.isRelogin ?? false}
        onClose={() => setLoginModalState(null)}
        onCompleted={(platform, session) => {
          setBannerError(null);
          setState((prev) =>
            prev
              ? {
                  ...prev,
                  settings: {
                    ...prev.settings,
                    platformAuthSessions: {
                      ...(prev.settings.platformAuthSessions ?? {}),
                      [platform]: session,
                    },
                  },
                }
              : prev
          );
        }}
        onOpenSettingsAccounts={() => {
          setSettingsInitialCategory("accounts");
          setSettingsCategoryKey((k) => k + 1);
          setActiveTab("settings");
        }}
      />

      <ExportChannelsModal
        open={exportModalOpen}
        channels={state.channels}
        groups={channelGroups}
        onClose={() => setExportModalOpen(false)}
      />

      <ImportChannelsModal
        open={importModalOpen}
        onClose={() => setImportModalOpen(false)}
      />

      <PreviewModal
        channel={previewChannel}
        previewPort={state.previewPort}
        discreetMode={state.settings.discreetMode || state.settings.ghostMode}
        onClose={() => setPreviewChannelId(null)}
        onStop={(id) =>
          api.stopChannelRecording(id).catch((err) => {
            setBannerError(formatError(err));
          })
        }
        onResume={(id) =>
          api.resumeChannelRecording(id).catch((err) => {
            setBannerError(formatError(err));
          })
        }
      />

      <MultiViewModal
        open={multiViewOpen}
        channels={state.channels}
        previewPort={state.previewPort}
        onClose={() => setMultiViewOpen(false)}
        onOpenSingle={(id) => setPreviewChannelId(id)}
        onStopChannel={(id) =>
          api.stopChannelRecording(id).catch((err) => {
            setBannerError(formatError(err));
          })
        }
      />

      <CloudUploadQueueDrawer
        open={cloudQueueOpen}
        jobs={cloudUploadQueue}
        onClose={() => setCloudQueueOpen(false)}
        onCancelJob={(jobId) =>
          void api
            .cancelCloudUploadJob(jobId)
            .then(setCloudUploadQueue)
            .catch((err) => setBannerError(formatError(err)))
        }
        onRetryJob={(jobId) =>
          void api
            .retryCloudUploadJob(jobId)
            .then(() => api.listCloudUploadQueue().then(setCloudUploadQueue))
            .catch((err) => setBannerError(formatError(err)))
        }
        onClearFinished={() =>
          void api
            .clearFinishedCloudUploadJobs()
            .then(setCloudUploadQueue)
            .catch((err) => setBannerError(formatError(err)))
        }
      />

      <QuickMergeModal
        open={quickMergeModalOpen}
        initialEntries={quickMergeEntries ?? []}
        activeJob={quickMergeJob}
        queueSnapshot={quickMergeQueue}
        onJobUpdated={setQuickMergeJob}
        onQueueUpdated={setQuickMergeQueue}
        onClose={() => {
          setQuickMergeModalOpen(false);
          setQuickMergeEntries(null);
        }}
        onMerged={() => {
          void handleRefreshRecordings().catch(() => {});
        }}
      />

      {!quickMergeModalOpen &&
        quickMergeJob &&
        (quickMergeJob.status === "running" ||
          quickMergeJob.status === "verifying" ||
          (quickMergeQueue?.queuedCount ?? 0) > 0) && (
          <button
            type="button"
            onClick={() => {
              setQuickMergeEntries([]);
              setQuickMergeModalOpen(true);
            }}
            className="fixed bottom-4 right-4 z-40 inline-flex items-center gap-2 px-3.5 py-2 rounded-full sv-glass-float border border-[var(--sv-border-strong)] shadow-xl text-xs font-medium text-[var(--sv-ink)] hover:border-[var(--sv-accent)] cursor-pointer transition-colors"
            title="Mở lại hộp thoại ghép video đang chạy nền"
          >
            <Loader2 className="w-3.5 h-3.5 text-[var(--sv-accent)] animate-spin shrink-0" />
            <span>Ghép video</span>
            <span className="font-num tabular-nums font-semibold text-[var(--sv-accent)]">
              {Math.round(quickMergeJob.percent)}%
            </span>
            {(quickMergeQueue?.queuedCount ?? 0) > 0 && (
              <span className="text-[10.5px] text-[var(--sv-ink-3)] font-num tabular-nums">
                (+{quickMergeQueue?.queuedCount} chờ)
              </span>
            )}
          </button>
        )}

      {!quickMergeModalOpen &&
        (!quickMergeJob ||
          (quickMergeJob.status !== "running" &&
            quickMergeJob.status !== "verifying")) &&
        (quickMergeQueue?.queuedCount ?? 0) === 0 &&
        (quickMergeQueue?.pausedCount ?? 0) > 0 && (
          <button
            type="button"
            onClick={() => {
              setQuickMergeEntries([]);
              setQuickMergeModalOpen(true);
            }}
            className="fixed bottom-4 right-4 z-40 inline-flex items-center gap-2 px-3.5 py-2 rounded-full sv-glass-float border border-[var(--sv-border-strong)] shadow-xl text-xs font-medium text-[var(--sv-ink)] hover:border-[var(--sv-pend)] cursor-pointer transition-colors"
            title="Mở lại hàng đợi ghép bị gián đoạn để tiếp tục"
          >
            <span className="w-2 h-2 rounded-full bg-[var(--sv-pend)] shrink-0" />
            <span>
              Có {quickMergeQueue?.pausedCount} đợt ghép bị gián đoạn · Tiếp tục
            </span>
          </button>
        )}

      <VodDownloaderModal
        open={vodDownloaderOpen}
        jobs={vodDownloadQueue}
        onClose={() => setVodDownloaderOpen(false)}
        onQueueUpdated={setVodDownloadQueue}
      />

      <PinLockOverlay
        open={effectiveLocked}
        onUnlocked={() => setAppLocked(false)}
      />

      <ConfirmDialog
        open={
          pendingStopAllIds !== null &&
          pendingStopAllIds.some((id) =>
            stoppableChannels.some((c) => c.id === id)
          )
        }
        title="Xác nhận dừng tất cả luồng đang ghi"
        description={`Bạn có chắc muốn dừng ghi hình ${
          pendingStopAllIds
            ? pendingStopAllIds.filter((id) =>
                stoppableChannels.some((c) => c.id === id)
              ).length
            : 0
        } luồng đang quay?\nCác file đã ghi sẽ được đóng gói MP4 an toàn và bạn có thể bấm "Quay tiếp tất cả" bất cứ lúc nào.`}
        confirmLabel="Dừng tất cả"
        busy={stoppingAll}
        onConfirm={handleConfirmStopAll}
        onCancel={() => setPendingStopAllIds(null)}
      />

      <ConfirmDialog
        open={pendingDeleteChannel !== null}
        title="Xác nhận xóa kênh"
        description={
          pendingDeleteChannel
            ? `Bạn có chắc muốn xóa kênh "${pendingDeleteChannel.displayName}" khỏi danh sách theo dõi?\nCác file video đã quay trước đó vẫn được giữ lại trong Thư viện.`
            : ""
        }
        confirmLabel="Xóa kênh"
        busy={confirmDeleteBusy}
        onConfirm={confirmDeleteChannel}
        onCancel={() => setPendingDeleteChannel(null)}
      />

      <ConfirmDialog
        open={bulkDeleteChannelsOpen}
        title="Xác nhận xóa hàng loạt kênh"
        description={`Bạn có chắc muốn xóa ${selectedChannelIds.size} kênh đã chọn khỏi danh sách theo dõi?\nNếu có kênh đang quay dở, hệ thống sẽ tự đóng gói MP4 an toàn và giữ lại toàn bộ video trong Thư viện.`}
        confirmLabel={`Xóa ${selectedChannelIds.size} kênh`}
        busy={bulkDeleteChannelsBusy}
        onConfirm={confirmBulkDeleteChannels}
        onCancel={() => setBulkDeleteChannelsOpen(false)}
      />

      <NotesDrawer
        open={notesOpen}
        onClose={() => setNotesOpen(false)}
        onNotesCountChange={setNotesCount}
      />

      <ConfirmDialog
        open={pendingDeleteRecording !== null}
        title="Xác nhận xóa video"
        description={
          pendingDeleteRecording
            ? pendingDeleteRecording.deleteFile
              ? `Bạn có chắc muốn xóa vĩnh viễn "${pendingDeleteRecording.entry.fileName}" khỏi Thư viện và xóa file video trên ổ đĩa? Thao tác này không thể hoàn tác.`
              : `Bạn có chắc muốn xóa "${pendingDeleteRecording.entry.fileName}" khỏi danh sách Thư viện?`
            : ""
        }
        confirmLabel={
          pendingDeleteRecording?.deleteFile ? "Xóa vĩnh viễn" : "Xóa khỏi thư viện"
        }
        busy={confirmDeleteBusy}
        onConfirm={confirmDeleteRecording}
        onCancel={() => setPendingDeleteRecording(null)}
      />

      {lightboxChannel &&
        imageLightbox &&
        lightboxChannel.avatarImages.length > 0 && (
          <div
            onClick={() => setImageLightbox(null)}
            className="fixed inset-0 z-50 bg-black/88 flex items-center justify-center p-4 sv-backdrop-in"
          >
            <div
              onClick={(e) => e.stopPropagation()}
              role="dialog"
              aria-modal="true"
              aria-label={`Ảnh gợi nhớ của ${lightboxChannel.displayName}`}
              className="relative w-full max-w-xl rounded-[16px] sv-glass-float overflow-hidden"
            >
              <div className="flex items-center justify-between px-4 py-3 border-b border-[var(--sv-border)]">
                <div className="text-sm font-semibold text-[var(--sv-ink)] truncate">
                  {lightboxChannel.displayName} — Ảnh{" "}
                  {imageLightbox.index + 1}/{lightboxChannel.avatarImages.length}
                </div>
                <button
                  type="button"
                  onClick={() => setImageLightbox(null)}
                  aria-label="Đóng xem ảnh"
                  className="sv-btn w-7 h-7 p-0 rounded-[9px]"
                >
                  <SvCloseIcon className="w-4 h-4" />
                </button>
              </div>

              <div className="relative bg-black flex items-center justify-center aspect-square max-h-[70vh] w-full">
                <img
                  src={api.channelImageUrl(
                    state.previewPort,
                    lightboxChannel.id,
                    lightboxChannel.avatarImages[imageLightbox.index] ??
                      lightboxChannel.avatarImages[0]
                  )}
                  alt={lightboxChannel.displayName}
                  className="max-w-full max-h-full object-contain"
                />

                {lightboxChannel.avatarImages.length > 1 && (
                  <>
                    <button
                      type="button"
                      onClick={() =>
                        setImageLightbox({
                          channelId: lightboxChannel.id,
                          index:
                            (imageLightbox.index -
                              1 +
                              lightboxChannel.avatarImages.length) %
                            lightboxChannel.avatarImages.length,
                        })
                      }
                      aria-label="Ảnh trước"
                      className="absolute left-3 p-2 rounded-full bg-black/65 hover:bg-black/85 border border-white/[0.12] text-zinc-100 cursor-pointer"
                    >
                      <ChevronLeft className="w-4 h-4" />
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        setImageLightbox({
                          channelId: lightboxChannel.id,
                          index:
                            (imageLightbox.index + 1) %
                            lightboxChannel.avatarImages.length,
                        })
                      }
                      aria-label="Ảnh sau"
                      className="absolute right-3 p-2 rounded-full bg-black/65 hover:bg-black/85 border border-white/[0.12] text-zinc-100 cursor-pointer"
                    >
                      <ChevronRight className="w-4 h-4" />
                    </button>
                  </>
                )}
              </div>
            </div>
          </div>
        )}

      {screenshotLightboxChannel &&
        screenshotLightboxChannel.activeSessionId && (
          <ModalPortal>
            <div
              onClick={() => setScreenshotLightboxChannelId(null)}
              role="dialog"
              aria-modal="true"
              aria-label={`Ảnh chụp trực tiếp của ${screenshotLightboxChannel.displayName}`}
              className="fixed inset-0 z-50 bg-black/92 flex flex-col sv-backdrop-in"
            >
              <header
                onClick={(e) => e.stopPropagation()}
                className="flex items-center justify-between gap-3 px-4 h-12 border-b border-white/10 bg-black/55 shrink-0"
              >
                <div className="flex items-center gap-2.5 min-w-0">
                  <SvShutterIcon className="w-4 h-4 text-[var(--sv-accent)] shrink-0" />
                  <h2 className="text-sm font-semibold text-zinc-100 truncate">
                    {screenshotLightboxChannel.displayName} — Ảnh chụp trực tiếp
                  </h2>
                  {screenshotLightboxChannel.lastScreenshotAt && (
                    <span className="text-[11px] font-num tabular-nums text-zinc-400 shrink-0">
                      •{" "}
                      {screenshotLightboxChannel.lastScreenshotAt.startsWith(
                        "data:"
                      )
                        ? "Mẫu"
                        : formatDateTime(
                            screenshotLightboxChannel.lastScreenshotAt
                          )}
                    </span>
                  )}
                </div>

                <button
                  type="button"
                  onClick={() => setScreenshotLightboxChannelId(null)}
                  aria-label="Đóng cửa sổ ảnh chụp"
                  className="p-1.5 rounded-lg text-zinc-300 hover:text-white hover:bg-white/10 transition-colors cursor-pointer shrink-0"
                >
                  <SvCloseIcon className="w-4 h-4" />
                </button>
              </header>

              <div
                onClick={() => setScreenshotLightboxChannelId(null)}
                className="sv-cinema-stage relative flex-1 min-h-0 w-full p-3 sm:p-4 flex items-center justify-center overflow-hidden"
              >
                {screenshotLightboxChannel.lastScreenshotAt ? (
                  <div
                    onClick={(e) => e.stopPropagation()}
                    style={
                      {
                        aspectRatio: screenshotLightboxAspect,
                        "--sv-media-ratio": String(
                          aspectRatioNumber(screenshotLightboxAspect)
                        ),
                      } as React.CSSProperties
                    }
                    className="sv-cinema-media relative max-w-full max-h-full rounded-lg overflow-hidden bg-black"
                  >
                    <img
                      src={
                        api.liveScreenshotUrl(
                          state.previewPort,
                          screenshotLightboxChannel.activeSessionId,
                          screenshotLightboxChannel.lastScreenshotAt
                        ) ?? ""
                      }
                      alt={screenshotLightboxChannel.displayName}
                      onLoad={(e) => {
                        const { naturalWidth, naturalHeight } = e.currentTarget;
                        if (naturalWidth > 0 && naturalHeight > 0) {
                          setScreenshotLightboxAspect(
                            formatMediaAspect(naturalWidth, naturalHeight)
                          );
                        }
                      }}
                      className="absolute inset-0 w-full h-full object-contain"
                    />
                  </div>
                ) : (
                  <div
                    onClick={(e) => e.stopPropagation()}
                    className="px-5 py-4 rounded-xl sv-glass-float border border-white/15 text-sm text-zinc-300"
                  >
                    Đang chờ khung hình đầu tiên...
                  </div>
                )}
              </div>

              <footer
                onClick={(e) => e.stopPropagation()}
                className="px-4 py-2.5 bg-black/55 border-t border-white/10 flex items-center justify-between gap-3 flex-wrap shrink-0"
              >
                <div className="flex items-center gap-3 text-xs font-num tabular-nums text-zinc-300">
                  <span>
                    Đã quay:{" "}
                    <strong className="text-[var(--sv-accent)]">
                      {formatDuration(
                        screenshotLightboxChannel.recordedDurationSecs
                      )}
                    </strong>
                  </span>
                  {screenshotLightboxChannel.resolvedResolution && (
                    <>
                      <span className="text-zinc-600">•</span>
                      <span>
                        {screenshotLightboxChannel.resolvedResolution}
                      </span>
                    </>
                  )}
                  <span className="text-zinc-600">•</span>
                  <span>
                    Chu kỳ:{" "}
                    {screenshotLightboxChannel.screenshotIntervalOverride ??
                      state.settings.liveScreenshotIntervalSecs}
                    s
                  </span>
                </div>

                <div className="flex items-center gap-2">
                  {screenshotLightboxChannel.status === "recording" && (
                    <button
                      type="button"
                      disabled={capturingLightbox}
                      onClick={async () => {
                        setCapturingLightbox(true);
                        try {
                          await handleCaptureScreenshotNow(
                            screenshotLightboxChannel.id
                          );
                        } finally {
                          setCapturingLightbox(false);
                        }
                      }}
                      className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/10 hover:bg-white/15 border border-white/10 disabled:opacity-50 text-xs font-medium text-zinc-100 transition-colors cursor-pointer"
                    >
                      <RefreshCw
                        className={`w-3.5 h-3.5 ${
                          capturingLightbox ? "animate-spin" : ""
                        }`}
                      />
                      <span>Chụp ngay</span>
                    </button>
                  )}

                  {(() => {
                    const en =
                      screenshotLightboxChannel.screenshotEnabledOverride ??
                      state.settings.liveScreenshotEnabled;
                    return (
                      <button
                        type="button"
                        onClick={() =>
                          handleChangeScreenshotConfig(
                            screenshotLightboxChannel,
                            !en,
                            screenshotLightboxChannel.screenshotIntervalOverride
                          )
                        }
                        className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-xs font-medium transition-colors cursor-pointer ${
                          en
                            ? "bg-white/10 hover:bg-[var(--sv-rec)] border-white/12 hover:border-[var(--sv-rec)] text-white"
                            : "bg-[var(--sv-ok)] hover:opacity-90 border-transparent text-white"
                        }`}
                      >
                        {en ? (
                          <>
                            <Pause className="w-3.5 h-3.5" />
                            <span>Tắt chụp</span>
                          </>
                        ) : (
                          <>
                            <Play className="w-3.5 h-3.5 fill-current" />
                            <span>Bật chụp</span>
                          </>
                        )}
                      </button>
                    );
                  })()}

                  <button
                    type="button"
                    onClick={() => {
                      const id = screenshotLightboxChannel.id;
                      setScreenshotLightboxChannelId(null);
                      setPreviewChannelId(id);
                    }}
                    className="sv-btn sv-btn-primary px-3 py-1.5 text-xs"
                  >
                    <Eye className="w-3.5 h-3.5" />
                    <span>Xem video live</span>
                  </button>
                </div>
              </footer>
            </div>
          </ModalPortal>
        )}

      <UpdateModal
        open={updater.modalOpen}
        status={updater.status}
        update={updater.availableUpdate}
        progress={updater.downloadProgress}
        activeWorkWarning={updater.activeWorkWarning}
        errorMessage={updater.errorMessage}
        onInstallNow={() => void updater.startUpdate(false)}
        onForceStopAndInstall={() => void updater.startUpdate(true)}
        onDismissActiveWorkWarning={updater.dismissActiveWorkWarning}
        onDefer={updater.deferUpdate}
        onSkipVersion={() => void updater.skipCurrentUpdate()}
      />
    </div>
  );
}

export default App;
