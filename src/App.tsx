import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  AlertTriangle,
  BellRing,
  Camera,
  CheckSquare,
  ChevronLeft,
  ChevronRight,
  Download,
  Eye,
  FolderPlus,
  Pause,
  PauseCircle,
  Play,
  Plus,
  Radio,
  RefreshCw,
  Search,
  Trash2,
  Upload,
  Video,
  X,
} from "lucide-react";
import { api } from "./lib/api";
import {
  assignChannelToGroup,
  setAllChannelGroupsCollapsed,
} from "./lib/channelGroups";
import {
  formatDateTime,
  formatDuration,
  formatError,
  platformMeta,
} from "./lib/format";
import { Sidebar, type NavTab } from "./components/Sidebar";
import { ChannelCard } from "./components/ChannelCard";
import { ChannelMonitorList } from "./components/ChannelMonitorList";
import { DateGroupToggleAllButton } from "./components/DateGroupSection";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { AddChannelModal } from "./components/AddChannelModal";
import {
  ExportChannelsModal,
  ImportChannelsModal,
} from "./components/ChannelShareModals";
import { PreviewModal } from "./components/PreviewModal";
import { LibraryView } from "./components/LibraryView";
import { ActivityLogView } from "./components/ActivityLogView";
import { NotesDrawer } from "./components/NotesDrawer";
import { SettingsView } from "./components/SettingsView";
import { VideoEditorView } from "./components/VideoEditorView";
import { UpdateModal } from "./components/UpdateModal";
import { useAppUpdater } from "./hooks/useAppUpdater";
import type {
  ActivityLogNavigationTarget,
  AppSettings,
  AppStateSnapshot,
  Channel,
  ChannelGroup,
  EditorExportQueueJob,
  EnginePreference,
  Platform,
  PlatformSpec,
  RecordMode,
  RecordingEntry,
  ResolutionCap,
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
  const [state, setState] = useState<AppStateSnapshot | null>(null);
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
  const [capturingLightbox, setCapturingLightbox] = useState(false);
  const [installingYtdlp, setInstallingYtdlp] = useState(false);
  const [installingFfmpeg, setInstallingFfmpeg] = useState(false);
  const [refreshingAll, setRefreshingAll] = useState(false);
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

  const updateChannelGroups = useCallback(
    (updater: (prev: ChannelGroup[]) => ChannelGroup[]) => {
      const next = updater(channelGroupsRef.current);
      channelGroupsRef.current = next;
      setChannelGroups(next);
      api.saveChannelGroups(next).catch((err) => {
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
      if (mounted) setState(snap);
    });
    const unlistenRecsPromise = api.onRecordingsUpdated((list) => {
      if (mounted) setRecordings(list);
    });
    const unlistenExportQueuePromise = api.onEditorExportQueueUpdated((jobs) => {
      if (mounted) setExportQueue(jobs);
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
      if (!mounted || activeTabRef.current === "logs") return;
      const errBatch = batch.filter((e) => e.level === "error");
      if (errBatch.length > 0) {
        setUnreadLogErrorCount((c) => c + errBatch.length);
      }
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

  const handleSkipUpdateVersion = useCallback(
    async (version: string) => {
      if (!state) return;
      try {
        await api.updateSettings({
          ...state.settings,
          skippedUpdateVersion: version,
        });
      } catch (err) {
        setBannerError(formatError(err));
      }
    },
    [state]
  );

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
      if (ch.status === "recording" || ch.status === "graceWait") {
        recording++;
      } else if (ch.status === "pendingApproval") {
        pendingApproval++;
      } else if (
        ch.status === "monitoring" ||
        ch.status === "private" ||
        ch.status === "checking" ||
        ch.status === "declinedLive"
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
        if (ch.status !== "recording" && ch.status !== "graceWait") return false;
      } else if (statusFilter === "monitoring") {
        if (
          ch.status !== "monitoring" &&
          ch.status !== "private" &&
          ch.status !== "checking" &&
          ch.status !== "declinedLive"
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

  const handleRefreshRecordings = useCallback(async () => {
    const list = await api.listRecordings();
    setRecordings(list);
  }, []);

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

  const handleConsumeLogNavigation = useCallback(() => {
    setLogNavigationTarget(null);
  }, []);

  useEffect(() => {
    const onGlobalKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === "n") {
        e.preventDefault();
        setNotesOpen((prev) => !prev);
      }
    };
    window.addEventListener("keydown", onGlobalKey);
    return () => window.removeEventListener("keydown", onGlobalKey);
  }, []);

  useEffect(() => {
    if (!state) return;
    const valid = new Set(state.channels.map((c) => c.id));
    setSelectedChannelIds((prev) => {
      if (prev.size === 0) return prev;
      const next = new Set(Array.from(prev).filter((id) => valid.has(id)));
      return next.size === prev.size ? prev : next;
    });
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
      }
      const removedSet = new Set(ids);
      const nextGroups = channelGroupsRef.current.map((g) => ({
        ...g,
        channelIds: g.channelIds.filter((cid) => !removedSet.has(cid)),
      }));
      channelGroupsRef.current = nextGroups;
      setChannelGroups(nextGroups);
      if (previewChannelId && removedSet.has(previewChannelId)) {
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
    if (!imageLightbox && !screenshotLightboxChannelId) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setImageLightbox(null);
        setScreenshotLightboxChannelId(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [imageLightbox, screenshotLightboxChannelId]);

  if (!state) {
    if (initError) {
      return (
        <div className="h-full flex flex-col items-center justify-center gap-4 bg-[#090B10] text-zinc-200 p-6">
          <div className="max-w-md w-full rounded-2xl bg-[#111520] border border-rose-500/30 p-5 space-y-3 text-center">
            <AlertTriangle className="w-7 h-7 text-rose-400 mx-auto" />
            <div className="text-sm font-semibold">
              Không thể khởi tạo StreamVault
            </div>
            <p className="text-xs text-zinc-400 break-words">{initError}</p>
            <button
              type="button"
              onClick={loadInitialData}
              className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-semibold text-white cursor-pointer"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              <span>Thử lại</span>
            </button>
          </div>
        </div>
      );
    }
    return (
      <div className="h-full flex flex-col items-center justify-center gap-3 bg-[#090B10] text-zinc-400 text-sm">
        <div className="w-8 h-8 rounded-full border-2 border-teal-500/30 border-t-teal-400 animate-spin" />
        <span>Đang khởi động StreamVault...</span>
      </div>
    );
  }

  const recordingCount = statusCounts.recording;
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

  return (
    <div className="h-full flex bg-[#090B10] text-zinc-100 overflow-hidden">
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
        globalPaused={state.settings.globalMonitoringPaused}
        onToggleGlobalPause={handleToggleGlobalPause}
        engineStatus={state.engineStatus}
        maxFolderSizeGb={state.settings.maxFolderSizeGb}
        discreetMode={state.settings.discreetMode || state.settings.ghostMode}
        availableUpdateVersion={updater.availableUpdate?.version ?? null}
        onOpenUpdateModal={updater.openUpdateModal}
      />

      <main
        className={`flex-1 bg-[radial-gradient(ellipse_at_top,_rgba(20,184,166,0.055),_transparent_55%)] ${
          activeTab === "editor" || activeTab === "logs"
            ? "overflow-y-auto md:overflow-hidden flex flex-col"
            : "overflow-y-auto"
        }`}
      >
        <div
          className={
            activeTab === "editor"
              ? "flex-1 min-h-0 flex flex-col p-3 gap-2.5"
              : activeTab === "logs"
              ? "flex-1 min-h-0 flex flex-col px-6 py-5 gap-4"
              : "w-full px-6 py-5 space-y-5"
          }
        >
          {bannerError && (
            <div
              role="alert"
              className="rounded-xl bg-rose-500/15 border border-rose-500/35 px-4 py-2.5 flex items-center justify-between gap-3 text-xs text-rose-200"
            >
              <div className="flex items-center gap-2 min-w-0">
                <AlertTriangle className="w-4 h-4 text-rose-400 shrink-0" />
                <span className="break-words">{bannerError}</span>
              </div>
              <button
                type="button"
                onClick={() => setBannerError(null)}
                aria-label="Ẩn thông báo lỗi"
                className="p-1 rounded-md hover:bg-rose-500/20 text-rose-300 shrink-0 cursor-pointer"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
          )}

          {!enginesReady && (
            <div className="rounded-xl bg-amber-500/10 border border-amber-500/30 p-4 flex items-center justify-between gap-4 flex-wrap">
              <div className="flex items-start gap-3">
                <div className="p-2 rounded-lg bg-amber-500/15 text-amber-400 shrink-0">
                  <AlertTriangle className="w-4 h-4" />
                </div>
                <div className="text-xs space-y-1">
                  <div className="font-semibold text-amber-200">
                    Thiếu công cụ ghi luồng
                  </div>
                  <div className="text-amber-200/80">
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
                    className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-amber-500 hover:bg-amber-400 disabled:opacity-50 text-xs font-semibold text-zinc-950 transition-colors cursor-pointer"
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>
                      {installingYtdlp
                        ? "Đang tải yt-dlp.exe..."
                        : "Tải yt-dlp.exe ngay"}
                    </span>
                  </button>
                )}
                {!state.engineStatus.ffmpegAvailable && (
                  <button
                    type="button"
                    onClick={handleQuickDownloadFfmpeg}
                    disabled={installingFfmpeg}
                    className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-teal-500 hover:bg-teal-400 disabled:opacity-50 text-xs font-semibold text-zinc-950 transition-colors cursor-pointer"
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>
                      {installingFfmpeg
                        ? "Đang tải FFmpeg (~80MB)..."
                        : "Tải FFmpeg ngay"}
                    </span>
                  </button>
                )}
              </div>
            </div>
          )}

          {state.settings.globalMonitoringPaused && (
            <div className="rounded-xl bg-amber-500/8 border border-amber-500/25 px-4 py-2.5 flex items-center justify-between gap-3 text-xs text-amber-200">
              <div className="flex items-center gap-2">
                <PauseCircle className="w-4 h-4 text-amber-400 shrink-0" />
                <span>
                  Đang tạm dừng quét tự động toàn bộ kênh (các phiên đang quay vẫn tiếp tục cho tới khi ngừng).
                </span>
              </div>
              <button
                type="button"
                onClick={handleToggleGlobalPause}
                className="px-3 py-1 rounded-md bg-amber-500/20 hover:bg-amber-500/30 font-medium text-amber-100 transition-colors cursor-pointer shrink-0"
              >
                Tiếp tục quét
              </button>
            </div>
          )}

          {activeTab === "channels" && (
            <div className="space-y-5">
              <div className="flex items-center justify-between gap-4 flex-wrap">
                <div>
                  <h1 className="text-xl font-semibold tracking-tight text-zinc-50">
                    Trung tâm theo dõi
                  </h1>
                  <p className="text-xs text-zinc-400 mt-1">
                    Giám sát đa nền tảng, tự động phát hiện và ghi hình livestream từ đầu tới cuối.
                  </p>
                </div>

                <div className="flex items-center gap-2.5 shrink-0 flex-wrap">
                  <button
                    type="button"
                    onClick={() => setImportModalOpen(true)}
                    title="Nạp danh sách kênh từ file .json hoặc mã chia sẻ"
                    className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.09] text-xs font-medium text-zinc-200 transition-colors cursor-pointer shrink-0"
                  >
                    <Upload className="w-3.5 h-3.5 text-teal-400" />
                    <span>Nạp</span>
                  </button>

                  <button
                    type="button"
                    onClick={() => setExportModalOpen(true)}
                    disabled={state.channels.length === 0}
                    title="Xuất danh sách kênh đang theo dõi để chia sẻ sang máy khác"
                    className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.09] disabled:opacity-45 disabled:cursor-not-allowed text-xs font-medium text-zinc-200 transition-colors cursor-pointer shrink-0"
                  >
                    <Download className="w-3.5 h-3.5 text-teal-400" />
                    <span>Xuất</span>
                  </button>

                  <button
                    type="button"
                    onClick={handleCheckAllChannelsNow}
                    disabled={
                      refreshingAll ||
                      state.settings.globalMonitoringPaused ||
                      state.channels.length === 0
                    }
                    title={
                      state.settings.globalMonitoringPaused
                        ? "Đang tạm dừng theo dõi toàn bộ"
                        : "Làm mới tất cả các kênh đang theo dõi (bỏ qua kênh đang quay, tạm ngừng hoặc không làm mới được)"
                    }
                    className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.09] disabled:opacity-45 disabled:cursor-not-allowed text-xs font-medium text-zinc-200 transition-colors cursor-pointer shrink-0"
                  >
                    <RefreshCw
                      className={`w-3.5 h-3.5 ${
                        refreshingAll ? "animate-spin text-teal-400" : ""
                      }`}
                    />
                    <span>Làm mới tất cả</span>
                  </button>

                  <button
                    type="button"
                    onClick={() => setAddModalOpen(true)}
                    className="flex items-center gap-1.5 px-4 py-2 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-semibold text-white shadow-[0_1px_12px_rgba(20,184,166,0.3)] transition-colors cursor-pointer shrink-0"
                  >
                    <Plus className="w-4 h-4" />
                    <span>Thêm kênh</span>
                  </button>
                </div>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-3 gap-3.5">
                <button
                  type="button"
                  onClick={() =>
                    setStatusFilter(
                      statusFilter === "recording" ? "all" : "recording"
                    )
                  }
                  className={`text-left rounded-xl sv-card p-4 transition-all cursor-pointer ${
                    recordingCount > 0
                      ? "border-rose-500/30 hover:border-rose-500/50"
                      : "hover:border-white/[0.14]"
                  }`}
                >
                  <div className="flex items-center justify-between text-[11px] text-zinc-400">
                    <span>Đang ghi hình</span>
                    <span
                      className={`w-2 h-2 rounded-full ${
                        recordingCount > 0
                          ? "bg-rose-500 animate-pulse shadow-[0_0_8px_rgba(244,63,94,0.85)]"
                          : "bg-zinc-600"
                      }`}
                    />
                  </div>
                  <div className="mt-1.5 flex items-baseline gap-1.5 font-mono tabular-nums">
                    <span
                      className={`text-2xl font-semibold ${
                        recordingCount > 0 ? "text-rose-400" : "text-zinc-100"
                      }`}
                    >
                      {recordingCount}
                    </span>
                    <span className="text-xs text-zinc-500">
                      / {state.settings.maxConcurrentRecordings} luồng
                    </span>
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
                  className={`text-left rounded-xl sv-card p-4 transition-all cursor-pointer ${
                    pendingChannels.length > 0
                      ? "border-amber-400/40 bg-amber-500/[0.06] hover:border-amber-400/60"
                      : "hover:border-white/[0.14]"
                  }`}
                >
                  <div className="flex items-center justify-between text-[11px] text-zinc-400">
                    <span>Chờ xét duyệt</span>
                    <BellRing
                      className={`w-3.5 h-3.5 ${
                        pendingChannels.length > 0
                          ? "text-amber-400"
                          : "text-zinc-600"
                      }`}
                    />
                  </div>
                  <div className="mt-1.5 flex items-baseline gap-1.5 font-mono tabular-nums">
                    <span
                      className={`text-2xl font-semibold ${
                        pendingChannels.length > 0
                          ? "text-amber-300"
                          : "text-zinc-100"
                      }`}
                    >
                      {pendingChannels.length}
                    </span>
                    <span className="text-xs text-zinc-500">kênh live</span>
                  </div>
                </button>

                <button
                  type="button"
                  onClick={() =>
                    setStatusFilter(
                      statusFilter === "monitoring" ? "all" : "monitoring"
                    )
                  }
                  className="text-left rounded-xl sv-card p-4 hover:border-white/[0.14] transition-all cursor-pointer"
                >
                  <div className="flex items-center justify-between text-[11px] text-zinc-400">
                    <span>Đang theo dõi</span>
                    <Activity className="w-3.5 h-3.5 text-emerald-400/80" />
                  </div>
                  <div className="mt-1.5 flex items-baseline gap-1.5 font-mono tabular-nums">
                    <span className="text-2xl font-semibold text-zinc-100">
                      {statusCounts.monitoring}
                    </span>
                    <span className="text-xs text-zinc-500">
                      / {state.channels.length} kênh
                    </span>
                  </div>
                </button>
              </div>

              {pendingChannels.length > 0 && (
                <div className="rounded-xl bg-amber-500/[0.08] border border-amber-400/35 p-4 space-y-3">
                  <div className="flex items-center justify-between gap-3 flex-wrap">
                    <div className="flex items-center gap-2">
                      <span className="relative flex h-2.5 w-2.5 shrink-0">
                        <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-amber-400 opacity-75" />
                        <span className="relative inline-flex rounded-full h-2.5 w-2.5 bg-amber-400" />
                      </span>
                      <span className="text-sm font-semibold text-amber-100">
                        Phát hiện {pendingChannels.length} kênh đang livestream — chờ xét duyệt ghi hình
                      </span>
                    </div>
                  </div>

                  <div className="space-y-2">
                    {pendingChannels.map((ch) => {
                      const pMeta = platformMeta(ch.platform);
                      const busy = Boolean(approvalBusyIds[ch.id]);
                      const errMsg = approvalErrors[ch.id];
                      return (
                        <div
                          key={ch.id}
                          className="rounded-lg bg-[#0B0E15]/90 border border-white/[0.08] px-3.5 py-2.5 flex items-center justify-between gap-3 flex-wrap"
                        >
                          <div className="min-w-0 flex-1 space-y-0.5">
                            <div className="flex items-center gap-2 flex-wrap">
                              <span
                                className={`text-[10px] font-mono font-bold px-1.5 py-0.5 rounded border ${pMeta.badgeClass}`}
                              >
                                {pMeta.tag}
                              </span>
                              <span className="text-sm font-semibold text-zinc-100 truncate">
                                {ch.displayName}
                              </span>
                              {ch.resolvedResolution && (
                                <span className="text-[11px] font-mono text-zinc-400">
                                  • {ch.resolvedResolution}
                                </span>
                              )}
                              {ch.liveDetectedAt && (
                                <span className="text-[11px] font-mono tabular-nums text-zinc-400">
                                  • {formatDateTime(ch.liveDetectedAt)}
                                </span>
                              )}
                            </div>
                            {errMsg && (
                              <div className="text-xs text-rose-300">
                                {errMsg}
                              </div>
                            )}
                          </div>

                          <div className="flex items-center gap-2 shrink-0">
                            <button
                              type="button"
                              disabled={busy}
                              onClick={() => handleApproveChannel(ch.id)}
                              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-semibold text-white transition-colors cursor-pointer"
                            >
                              <Video className="w-3.5 h-3.5" />
                              <span>
                                {busy ? "Đang bắt luồng..." : "Ghi hình"}
                              </span>
                            </button>
                            <button
                              type="button"
                              disabled={busy}
                              onClick={() => handleDeclineChannel(ch.id)}
                              className="px-3 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] disabled:opacity-50 text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
                            >
                              Bỏ qua
                            </button>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>
              )}

              {state.channels.length > 0 && (
                <div className="flex items-center justify-between gap-3 flex-wrap">
                  <div
                    role="tablist"
                    aria-label="Lọc trạng thái kênh"
                    className="inline-flex items-center gap-1 p-1 rounded-xl bg-[#0D1017] border border-white/[0.07] flex-wrap"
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
                          className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-xs font-medium transition-colors cursor-pointer ${
                            active
                              ? "bg-white/[0.1] text-zinc-50 shadow-sm"
                              : "text-zinc-400 hover:text-zinc-200 hover:bg-white/[0.04]"
                          }`}
                        >
                          <span>{tab.label}</span>
                          <span
                            className={`text-[10px] font-mono tabular-nums px-1.5 py-0.2 rounded-md ${
                              active
                                ? "bg-teal-500/20 text-teal-300"
                                : tab.id === "pendingApproval" && tab.count > 0
                                ? "bg-amber-500/20 text-amber-300"
                                : tab.id === "recording" && tab.count > 0
                                ? "bg-rose-500/20 text-rose-300"
                                : "bg-white/[0.05] text-zinc-500"
                            }`}
                          >
                            {tab.count}
                          </span>
                        </button>
                      );
                    })}
                  </div>

                  <div className="flex items-center gap-2 flex-wrap flex-1 justify-end min-w-[260px]">
                    <div className="relative flex-1 min-w-[200px] max-w-xs">
                      <Search className="w-3.5 h-3.5 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
                      <input
                        type="text"
                        value={searchQuery}
                        onChange={(e) => setSearchQuery(e.target.value)}
                        placeholder="Tìm tên kênh, URL, nền tảng..."
                        className="w-full pl-8 pr-7 py-1.5 rounded-lg sv-input text-xs placeholder:text-zinc-500"
                      />
                      {searchQuery && (
                        <button
                          type="button"
                          onClick={() => setSearchQuery("")}
                          aria-label="Xóa từ khóa tìm kiếm"
                          className="absolute right-2 top-1/2 -translate-y-1/2 p-0.5 rounded text-zinc-500 hover:text-zinc-200 cursor-pointer"
                        >
                          <X className="w-3 h-3" />
                        </button>
                      )}
                    </div>

                    <select
                      aria-label="Lọc theo nền tảng"
                      value={platformFilter}
                      onChange={(e) =>
                        setPlatformFilter(e.target.value as Platform | "all")
                      }
                      className="px-3 py-1.5 rounded-lg sv-input text-xs text-zinc-200 cursor-pointer"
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
                      title="Tạo thanh gom nhóm kênh mới"
                      className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border text-xs font-medium transition-colors shrink-0 cursor-pointer ${
                        creatingGroup
                          ? "bg-teal-500/15 border-teal-500/40 text-teal-200"
                          : "bg-white/[0.04] hover:bg-white/[0.09] border-white/[0.08] text-zinc-200"
                      }`}
                    >
                      <FolderPlus className="w-3.5 h-3.5 text-teal-400" />
                      <span>Tạo nhóm</span>
                    </button>

                    <button
                      type="button"
                      onClick={() =>
                        channelSelectionMode
                          ? exitChannelSelectionMode()
                          : setChannelSelectionMode(true)
                      }
                      className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border text-xs font-medium transition-colors shrink-0 cursor-pointer ${
                        channelSelectionMode
                          ? "bg-teal-500/15 border-teal-500/40 text-teal-200"
                          : "bg-white/[0.04] hover:bg-white/[0.09] border-white/[0.08] text-zinc-200"
                      }`}
                    >
                      <CheckSquare className="w-3.5 h-3.5 text-teal-400" />
                      <span>{channelSelectionMode ? "Xong" : "Chọn nhiều"}</span>
                    </button>

                    {channelSelectionMode && filteredChannels.length > 0 && (
                      <button
                        type="button"
                        onClick={() => {
                          const allSelected = filteredChannels.every((c) =>
                            selectedChannelIds.has(c.id)
                          );
                          if (allSelected) {
                            setSelectedChannelIds(new Set());
                          } else {
                            setSelectedChannelIds(
                              new Set(filteredChannels.map((c) => c.id))
                            );
                          }
                        }}
                        className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.1] text-xs font-medium text-zinc-200 shrink-0 cursor-pointer"
                      >
                        <span>
                          {filteredChannels.every((c) =>
                            selectedChannelIds.has(c.id)
                          )
                            ? "Bỏ chọn tất cả"
                            : `Chọn tất cả (${filteredChannels.length})`}
                        </span>
                      </button>
                    )}

                    {channelGroups.length >= 2 &&
                      !searchQuery.trim() &&
                      platformFilter === "all" &&
                      statusFilter === "all" && (
                        <DateGroupToggleAllButton
                          allExpanded={channelGroups.every((g) => !g.collapsed)}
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
                <div className="rounded-2xl border border-dashed border-white/[0.1] bg-[#0D1017]/70 p-14 text-center">
                  <div className="w-12 h-12 rounded-2xl bg-teal-500/10 border border-teal-500/25 flex items-center justify-center mx-auto mb-3.5">
                    <Radio className="w-6 h-6 text-teal-400" />
                  </div>
                  <div className="text-base font-semibold text-zinc-100">
                    Chưa có kênh nào được theo dõi
                  </div>
                  <div className="text-xs text-zinc-400 mt-1.5 mb-5 max-w-md mx-auto leading-relaxed">
                    Dán 1 đường dẫn livestream hoặc nhập hàng loạt danh sách URL từ 25+ nền tảng để StreamVault tự động theo dõi và ghi hình.
                  </div>
                  <button
                    type="button"
                    onClick={() => setAddModalOpen(true)}
                    className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-semibold text-white shadow-[0_1px_12px_rgba(20,184,166,0.3)] transition-colors cursor-pointer"
                  >
                    <Plus className="w-4 h-4" />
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
                      defaultRecordMode={state.settings.defaultRecordMode}
                      defaultScreenshotEnabled={
                        state.settings.liveScreenshotEnabled
                      }
                      defaultScreenshotIntervalSecs={
                        state.settings.liveScreenshotIntervalSecs
                      }
                      approvalBusy={Boolean(approvalBusyIds[ch.id])}
                      inGroup={options.inGroup}
                      onRemoveFromGroup={options.onRemoveFromGroup}
                      onDragStartChannel={options.onDragStartChannel}
                      onDragEndChannel={options.onDragEndChannel}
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
                      selectionMode={channelSelectionMode}
                      selected={selectedChannelIds.has(ch.id)}
                      onToggleSelect={toggleChannelSelect}
                    />
                  )}
                />
              )}

              {channelSelectionMode && (
                <div className="sticky bottom-4 z-30 rounded-2xl bg-[#111520]/95 backdrop-blur-md border border-white/[0.12] shadow-2xl px-4 py-3 flex items-center justify-between gap-3 flex-wrap">
                  <div className="text-xs text-zinc-200">
                    Đã chọn{" "}
                    <strong className="font-mono text-teal-300">
                      {selectedChannelIds.size}
                    </strong>{" "}
                    kênh
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={exitChannelSelectionMode}
                      className="px-3 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs font-medium text-zinc-300 cursor-pointer"
                    >
                      Hủy chọn
                    </button>
                    <button
                      type="button"
                      disabled={selectedChannelIds.size === 0 || bulkDeleteChannelsBusy}
                      onClick={() => setBulkDeleteChannelsOpen(true)}
                      className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 disabled:opacity-45 text-xs font-semibold text-white cursor-pointer disabled:cursor-not-allowed"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                      <span>Xóa đã chọn ({selectedChannelIds.size})</span>
                    </button>
                  </div>
                </div>
              )}
            </div>
          )}

          {activeTab === "library" && (
            <LibraryView
              recordings={recordings}
              previewPort={state.previewPort}
              saveDir={state.settings.saveDir}
              discreetMode={state.settings.discreetMode || state.settings.ghostMode}
              exportQueue={exportQueue}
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
              onDelete={handleDeleteRecording}
              onBulkDelete={handleBulkDeleteRecordings}
            />
          )}

          <div
            className={
              activeTab === "editor"
                ? "flex-1 min-h-0 flex flex-col"
                : "hidden"
            }
          >
            <VideoEditorView
              isActive={activeTab === "editor"}
              recordings={recordings}
              previewPort={state.previewPort}
              saveDir={state.settings.saveDir}
              discreetMode={state.settings.discreetMode || state.settings.ghostMode}
              ffmpegAvailable={state.engineStatus.ffmpegAvailable}
              pendingHandoff={editorHandoff}
              onConsumeHandoff={handleConsumeEditorHandoff}
              onGoToLibrary={handleGoToLibrary}
              exportQueue={exportQueue}
              onQueueUpdated={setExportQueue}
              onViewJobLogs={(jobId) =>
                handleOpenLogsFor({
                  category: "editor",
                  jobId,
                  level: "all",
                })
              }
            />
          </div>

          {activeTab === "logs" && (
            <ActivityLogView
              channels={state.channels}
              navigationTarget={logNavigationTarget}
              onConsumeNavigationTarget={handleConsumeLogNavigation}
            />
          )}

          {activeTab === "settings" && (
            <SettingsView
              settings={state.settings}
              engineStatus={state.engineStatus}
              supportedPlatforms={supportedPlatforms}
              onSaveSettings={handleSaveSettings}
              updater={updater}
              onToggleAutoStart={async (enabled) => {
                try {
                  await api.setAutoStart(enabled);
                } catch (err) {
                  setBannerError(formatError(err));
                }
              }}
              onRefreshEngine={async () => {
                try {
                  const freshStatus = await api.refreshEngineStatus();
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
          )}
        </div>
      </main>

      <AddChannelModal
        open={addModalOpen}
        supportedPlatforms={supportedPlatforms}
        defaultRecordMode={state.settings.defaultRecordMode}
        onClose={() => setAddModalOpen(false)}
        onAdd={handleAddChannel}
        onAddBulk={handleAddChannelsBulk}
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
            className="fixed inset-0 z-50 bg-black/85 backdrop-blur-md flex items-center justify-center p-4"
          >
            <div
              onClick={(e) => e.stopPropagation()}
              role="dialog"
              aria-modal="true"
              aria-label={`Ảnh gợi nhớ của ${lightboxChannel.displayName}`}
              className="relative w-full max-w-xl rounded-2xl bg-[#111520] border border-white/[0.12] shadow-2xl overflow-hidden"
            >
              <div className="flex items-center justify-between px-4 py-3 border-b border-white/[0.07] bg-[#0D1017]">
                <div className="text-sm font-semibold text-zinc-100 truncate">
                  {lightboxChannel.displayName} — Ảnh{" "}
                  {imageLightbox.index + 1}/{lightboxChannel.avatarImages.length}
                </div>
                <button
                  type="button"
                  onClick={() => setImageLightbox(null)}
                  aria-label="Đóng xem ảnh"
                  className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.07] cursor-pointer"
                >
                  <X className="w-4 h-4" />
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
          <div
            onClick={() => setScreenshotLightboxChannelId(null)}
            className="fixed inset-0 z-50 bg-black/85 backdrop-blur-md flex items-center justify-center p-4"
          >
            <div
              onClick={(e) => e.stopPropagation()}
              role="dialog"
              aria-modal="true"
              aria-label={`Ảnh chụp trực tiếp của ${screenshotLightboxChannel.displayName}`}
              className="w-full max-w-4xl rounded-2xl bg-[#111520] border border-white/[0.12] shadow-2xl overflow-hidden flex flex-col"
            >
              <div className="flex items-center justify-between px-5 py-3.5 border-b border-white/[0.07] bg-[#0D1017] gap-3 flex-wrap">
                <div className="flex items-center gap-2.5 min-w-0">
                  <Camera className="w-4 h-4 text-teal-400 shrink-0" />
                  <h2 className="text-sm font-semibold text-zinc-100 truncate">
                    {screenshotLightboxChannel.displayName} — Ảnh chụp trực tiếp
                  </h2>
                  {screenshotLightboxChannel.lastScreenshotAt && (
                    <span className="text-[11px] font-mono tabular-nums text-zinc-400 shrink-0">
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
                  className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.07] cursor-pointer"
                >
                  <X className="w-4 h-4" />
                </button>
              </div>

              <div className="relative bg-black aspect-video w-full flex items-center justify-center">
                {screenshotLightboxChannel.lastScreenshotAt ? (
                  <img
                    src={
                      api.liveScreenshotUrl(
                        state.previewPort,
                        screenshotLightboxChannel.activeSessionId,
                        screenshotLightboxChannel.lastScreenshotAt
                      ) ?? ""
                    }
                    alt={screenshotLightboxChannel.displayName}
                    className="w-full h-full object-contain"
                  />
                ) : (
                  <div className="text-sm text-zinc-400">
                    Đang chờ khung hình đầu tiên...
                  </div>
                )}
              </div>

              <div className="px-5 py-3 bg-[#0D1017] border-t border-white/[0.07] flex items-center justify-between gap-3 flex-wrap">
                <div className="flex items-center gap-3 text-xs font-mono tabular-nums text-zinc-300">
                  <span>
                    Đã quay:{" "}
                    <strong className="text-teal-300">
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
                      className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] disabled:opacity-50 text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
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
                            ? "bg-white/[0.06] hover:bg-rose-500/20 border-white/[0.08] hover:border-rose-500/35 text-zinc-200 hover:text-rose-200"
                            : "bg-emerald-600 hover:bg-emerald-500 border-emerald-500/40 text-white"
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
                    className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-semibold text-white transition-colors cursor-pointer"
                  >
                    <Eye className="w-3.5 h-3.5" />
                    <span>Xem video live</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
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
