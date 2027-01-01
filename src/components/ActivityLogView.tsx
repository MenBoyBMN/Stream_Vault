import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ModalPortal } from "./ui/ModalPortal";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  AlertOctagon,
  AlertTriangle,
  Bug,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Copy,
  Download,
  FileCode2,
  FileJson,
  FileText,
  Filter,
  FolderOpen,
  GitBranch,
  HeartPulse,
  Loader2,
  Pause,
  Play,
  RefreshCw,
  ScrollText,
  Search,
  ShieldAlert,
  Sparkles,
  Trash2,
  Wrench,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import {
  LOG_CATEGORIES,
  formatEntryMarkdown,
  formatIssueClusterMarkdown,
  formatLogDurationMs,
  formatLogTimePrecise,
  logCategoryMeta,
  logLevelMeta,
} from "../lib/activityLogFormat";
import {
  diagnoseLogItem,
  groupConsecutiveEntries,
  type DiagnosisResult,
  type RemediationAction,
  type RemediationActionId,
} from "../lib/logTroubleshooter";
import { formatBytes, formatDateTime, formatError } from "../lib/format";
import { ConfirmDialog } from "./ConfirmDialog";
import type { SettingsCategory } from "./SettingsView";
import type {
  ActivityLogEntry,
  ActivityLogNavigationTarget,
  ActivityLogQuery,
  ActivityLogSummary,
  AppSettings,
  Channel,
  EngineStatus,
  ExportActivityLogsResult,
  ExportLogFormat,
  ExportLogScope,
  HealthCheckItem,
  IssueCluster,
  LogCategory,
  LogLevel,
  Platform,
  SystemHealthReport,
} from "../types";

interface ActivityLogViewProps {
  channels: Channel[];
  settings?: AppSettings;
  engineStatus?: EngineStatus;
  navigationTarget: ActivityLogNavigationTarget | null;
  onConsumeNavigationTarget: () => void;
  onOpenSettings?: (category: SettingsCategory) => void;
  onOpenPlatformLogin?: (
    platform: Platform,
    channelId?: string | null,
    isRelogin?: boolean
  ) => void;
  onSettingsUpdated?: (settings: AppSettings) => void;
}

type ViewMode = "issues" | "events";

interface ActionFeedback {
  type: "ok" | "err";
  text: string;
}

function clusterKey(cl: IssueCluster): string {
  return `${cl.category}|${cl.stage}|${cl.errorCode}`;
}

export function ActivityLogView({
  channels,
  settings,
  onOpenSettings,
  onOpenPlatformLogin,
  onSettingsUpdated,
  navigationTarget,
  onConsumeNavigationTarget,
}: ActivityLogViewProps) {
  const [viewMode, setViewMode] = useState<ViewMode>("issues");
  const [categoryFilter, setCategoryFilter] = useState<LogCategory | "all">("all");
  const [levelFilter, setLevelFilter] = useState<LogLevel | "all">("all");
  const [channelFilter, setChannelFilter] = useState<string>("all");
  const [searchText, setSearchText] = useState("");
  const [debouncedSearch, setDebouncedSearch] = useState("");
  const [traceFilter, setTraceFilter] = useState<{
    sessionId: string | null;
    jobId: string | null;
    errorCode: string | null;
  }>({ sessionId: null, jobId: null, errorCode: null });

  const [entries, setEntries] = useState<ActivityLogEntry[]>([]);
  const [totalMatched, setTotalMatched] = useState(0);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [summary, setSummary] = useState<ActivityLogSummary | null>(null);
  const [debugMode, setDebugMode] = useState(false);
  const [livePaused, setLivePaused] = useState(false);
  const [queuedLiveCount, setQueuedLiveCount] = useState(0);
  const [selectedEntryId, setSelectedEntryId] = useState<number | null>(null);
  const [selectedClusterKey, setSelectedClusterKey] = useState<string | null>(null);
  const [techExpanded, setTechExpanded] = useState(false);

  const [healthReport, setHealthReport] = useState<SystemHealthReport | null>(null);
  const [healthLoading, setHealthLoading] = useState(false);
  const [selfHealEnabled, setSelfHealEnabled] = useState<boolean>(
    settings?.autoSelfHealEnabled ?? true
  );
  const [togglingSelfHeal, setTogglingSelfHeal] = useState(false);

  const [runningActionKey, setRunningActionKey] = useState<string | null>(null);
  const [actionFeedback, setActionFeedback] = useState<ActionFeedback | null>(null);
  const [pendingConfirmAction, setPendingConfirmAction] = useState<{
    action: RemediationAction;
    feedbackScope: string;
  } | null>(null);

  const [traceEntries, setTraceEntries] = useState<ActivityLogEntry[] | null>(null);
  const [traceModalMeta, setTraceModalMeta] = useState<{
    title: string;
    sessionId: string | null;
    jobId: string | null;
  } | null>(null);
  const [traceLoading, setTraceLoading] = useState(false);

  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [confirmClearOpen, setConfirmClearOpen] = useState(false);
  const [clearing, setClearing] = useState(false);
  const [exportModalOpen, setExportModalOpen] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);

  useEffect(() => {
    if (settings?.autoSelfHealEnabled !== undefined) {
      setSelfHealEnabled(settings.autoSelfHealEnabled);
    }
  }, [settings?.autoSelfHealEnabled]);

  useEffect(() => {
    setTechExpanded(false);
    setActionFeedback(null);
  }, [selectedEntryId, selectedClusterKey, viewMode]);

  useEffect(() => {
    const t = setTimeout(() => setDebouncedSearch(searchText.trim()), 220);
    return () => clearTimeout(t);
  }, [searchText]);

  // External jump targets (e.g. from ChannelCard or ExportQueueDrawer) go straight to filtered Events
  useEffect(() => {
    if (!navigationTarget) return;
    setViewMode("events");
    setCategoryFilter(navigationTarget.category ?? "all");
    setLevelFilter(navigationTarget.level ?? "all");
    setChannelFilter(navigationTarget.channelId ?? "all");
    setTraceFilter({
      sessionId: navigationTarget.sessionId ?? null,
      jobId: navigationTarget.jobId ?? null,
      errorCode: null,
    });
    setSearchText("");
    setDebouncedSearch("");
    onConsumeNavigationTarget();
  }, [navigationTarget, onConsumeNavigationTarget]);

  const currentQuery = useMemo<ActivityLogQuery>(() => {
    const q: ActivityLogQuery = { limit: 150 };
    if (categoryFilter !== "all") q.category = categoryFilter;
    if (levelFilter !== "all") q.levels = [levelFilter];
    if (channelFilter !== "all") q.channelId = channelFilter;
    if (traceFilter.sessionId) q.sessionId = traceFilter.sessionId;
    if (traceFilter.jobId) q.jobId = traceFilter.jobId;
    if (traceFilter.errorCode) q.errorCode = traceFilter.errorCode;
    if (debouncedSearch) q.search = debouncedSearch;
    return q;
  }, [categoryFilter, levelFilter, channelFilter, traceFilter, debouncedSearch]);

  const currentQueryRef = useRef(currentQuery);
  const livePausedRef = useRef(livePaused);
  const debugModeRef = useRef(debugMode);

  useEffect(() => {
    currentQueryRef.current = currentQuery;
  }, [currentQuery]);

  useEffect(() => {
    livePausedRef.current = livePaused;
  }, [livePaused]);

  useEffect(() => {
    debugModeRef.current = debugMode;
  }, [debugMode]);

  const refreshSummary = useCallback(async () => {
    try {
      const s = await api.getActivityLogSummary(24);
      setSummary(s);
      setDebugMode(s.debugMode);
    } catch {
      // Non-fatal
    }
  }, []);

  const loadLogsSeqRef = useRef(0);

  const loadLogs = useCallback(
    async (queryOverride?: ActivityLogQuery) => {
      const seq = loadLogsSeqRef.current + 1;
      loadLogsSeqRef.current = seq;
      setLoading(true);
      setErrorBanner(null);
      try {
        const page = await api.queryActivityLogs(queryOverride ?? currentQuery);
        if (loadLogsSeqRef.current !== seq) return;
        setEntries(page.entries);
        setTotalMatched(page.totalMatched);
        setHasMore(page.hasMore);
        setDebugMode(page.debugMode);
        setQueuedLiveCount(0);
        setSelectedEntryId((prev) => {
          if (prev && page.entries.some((e) => e.id === prev)) return prev;
          return page.entries[0]?.id ?? null;
        });
      } catch (err) {
        if (loadLogsSeqRef.current !== seq) return;
        setErrorBanner(formatError(err));
      } finally {
        if (loadLogsSeqRef.current === seq) {
          setLoading(false);
        }
      }
    },
    [currentQuery]
  );

  useEffect(() => {
    void loadLogs();
  }, [loadLogs]);

  useEffect(() => {
    void refreshSummary();
    const timer = setInterval(() => {
      if (livePausedRef.current || document.hidden) return;
      void refreshSummary();
    }, 5000);
    return () => clearInterval(timer);
  }, [refreshSummary]);

  const matchesActiveFilter = useCallback(
    (entry: ActivityLogEntry, q: ActivityLogQuery): boolean => {
      if (!debugModeRef.current && entry.level === "debug") return false;
      if (q.category && entry.category !== q.category) return false;
      if (q.levels && q.levels.length > 0 && !q.levels.includes(entry.level)) return false;
      if (q.channelId && entry.channelId !== q.channelId) return false;
      if (q.sessionId && entry.sessionId !== q.sessionId) return false;
      if (q.jobId && entry.jobId !== q.jobId) return false;
      if (q.errorCode && entry.errorCode !== q.errorCode) return false;
      if (q.search) {
        const needle = q.search.toLowerCase();
        const hay = [
          entry.summary,
          entry.details ?? "",
          entry.command ?? "",
          entry.channelName ?? "",
          entry.errorCode ?? "",
          entry.stage,
        ]
          .join("\n")
          .toLowerCase();
        if (!hay.includes(needle)) return false;
      }
      return true;
    },
    []
  );

  useEffect(() => {
    let active = true;
    const unlistenPromise = api.onActivityLogBatch((batch) => {
      if (!active || batch.length === 0) return;
      const q = currentQueryRef.current;
      const matching = batch.filter((e) => matchesActiveFilter(e, q));
      if (matching.length === 0) return;

      if (livePausedRef.current) {
        setQueuedLiveCount((c) => c + matching.length);
        return;
      }

      const incomingDesc = matching.slice().reverse();
      setEntries((prev) => {
        const existingIds = new Set(prev.map((e) => e.id));
        const unique = incomingDesc.filter((e) => !existingIds.has(e.id));
        if (unique.length === 0) return prev;
        setTotalMatched((tm) => tm + unique.length);
        // Only cap to 500 when not already expanded with older paginated history.
        const combined = [...unique, ...prev];
        return prev.length <= 500 ? combined.slice(0, 500) : combined;
      });
    });

    return () => {
      active = false;
      unlistenPromise.then((u) => u()).catch(() => {});
    };
  }, [matchesActiveFilter]);

  const handleLoadMore = async () => {
    if (!hasMore || loadingMore || entries.length === 0) return;
    const oldestId = entries[entries.length - 1].id;
    setLoadingMore(true);
    try {
      const page = await api.queryActivityLogs({
        ...currentQuery,
        beforeId: oldestId,
      });
      setEntries((prev) => {
        const seen = new Set(prev.map((e) => e.id));
        const extra = page.entries.filter((e) => !seen.has(e.id));
        return [...prev, ...extra];
      });
      setHasMore(page.hasMore);
    } catch (err) {
      setErrorBanner(formatError(err));
    } finally {
      setLoadingMore(false);
    }
  };

  const handleToggleDebugMode = async () => {
    try {
      const next = await api.setActivityLogDebugMode(!debugMode);
      setDebugMode(next);
      void loadLogs();
      void refreshSummary();
    } catch (err) {
      setErrorBanner(formatError(err));
    }
  };

  const handleToggleSelfHeal = async () => {
    if (togglingSelfHeal) return;
    const next = !selfHealEnabled;
    setTogglingSelfHeal(true);
    try {
      const updated = await api.setAutoSelfHeal(next);
      setSelfHealEnabled(updated.autoSelfHealEnabled ?? next);
      onSettingsUpdated?.(updated);
      setActionFeedback({
        type: "ok",
        text: next
          ? "Đã bật Tự sửa ngầm an toàn."
          : "Đã tắt Tự sửa ngầm an toàn.",
      });
    } catch (err) {
      setErrorBanner(formatError(err));
    } finally {
      setTogglingSelfHeal(false);
    }
  };

  const handleRunHealthCheck = useCallback(async () => {
    setHealthLoading(true);
    setViewMode("issues");
    setErrorBanner(null);
    try {
      const report = await api.runSystemHealthCheck(true);
      setHealthReport(report);
      void refreshSummary();
    } catch (err) {
      setErrorBanner(formatError(err));
    } finally {
      setHealthLoading(false);
    }
  }, [refreshSummary]);

  const handleOpenTrace = async (
    sessionId: string | null,
    jobId: string | null,
    title: string
  ) => {
    if (!sessionId && !jobId) return;
    setTraceModalMeta({ title, sessionId, jobId });
    setTraceLoading(true);
    try {
      const items = await api.getActivityLogTrace(sessionId, jobId);
      setTraceEntries(items);
    } catch (err) {
      setErrorBanner(formatError(err));
      setTraceModalMeta(null);
    } finally {
      setTraceLoading(false);
    }
  };

  const handleCopyText = async (key: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedId(key);
      setTimeout(() => {
        setCopiedId((curr) => (curr === key ? null : curr));
      }, 1600);
    } catch {
      // Ignore clipboard permission errors
    }
  };

  const handleConfirmClear = async () => {
    setClearing(true);
    try {
      await api.clearActivityLogs(categoryFilter === "all" ? null : categoryFilter);
      setConfirmClearOpen(false);
      await loadLogs();
      await refreshSummary();
    } catch (err) {
      setErrorBanner(formatError(err));
    } finally {
      setClearing(false);
    }
  };

  const runActionNow = useCallback(
    async (action: RemediationAction, actionKey: string) => {
      setRunningActionKey(actionKey);
      setActionFeedback(null);
      try {
        let feedbackText = "Đã thực thi thành công.";

        switch (action.id) {
          case "install_ytdlp": {
            const ver = await api.downloadOrUpdateYtdlp();
            await api.refreshEngineStatus(false);
            feedbackText = `Đã cập nhật yt-dlp (${ver}).`;
            break;
          }
          case "install_ffmpeg": {
            const ver = await api.downloadOrUpdateFfmpeg();
            await api.refreshEngineStatus(false);
            feedbackText = `Đã cập nhật FFmpeg (${ver}).`;
            break;
          }
          case "refresh_engines": {
            await api.refreshEngineStatus(true);
            feedbackText = "Đã kiểm tra lại trạng thái FFmpeg / yt-dlp / Streamlink.";
            break;
          }
          case "open_settings_engines":
            onOpenSettings?.("engines");
            return;
          case "run_network_diagnostic": {
            const rep = await api.diagnoseAdultNetwork();
            feedbackText = `Chẩn đoán mạng: ${rep.summary}`;
            break;
          }
          case "enable_force_ipv4": {
            if (!settings) {
              onOpenSettings?.("network");
              return;
            }
            const updated = await api.updateSettings({
              ...settings,
              forceIpv4: true,
            });
            onSettingsUpdated?.(updated);
            feedbackText = "Đã bật ưu tiên Force IPv4.";
            break;
          }
          case "open_settings_network":
            onOpenSettings?.("network");
            return;
          case "open_platform_login": {
            if (action.targetPlatform && onOpenPlatformLogin) {
              onOpenPlatformLogin(
                action.targetPlatform,
                action.targetChannelId ?? null,
                true
              );
              return;
            }
            onOpenSettings?.("accounts");
            return;
          }
          case "open_settings_accounts":
            onOpenSettings?.("accounts");
            return;
          case "recheck_channel": {
            if (action.targetChannelId) {
              await api.checkChannelNow(action.targetChannelId);
              feedbackText = "Đã gửi yêu cầu quét lại kênh ngay.";
            } else {
              const res = await api.checkAllChannelsNow();
              feedbackText = `Đã xếp hàng quét lại ${res.queued} kênh.`;
            }
            break;
          }
          case "recheck_all_channels": {
            const res = await api.checkAllChannelsNow();
            feedbackText = `Đã xếp hàng quét lại ${res.queued} kênh (bỏ qua ${res.skipped}).`;
            break;
          }
          case "switch_channel_engine": {
            if (!action.targetChannelId) {
              throw new Error("Không xác định được kênh cần đổi engine.");
            }
            const ch = channels.find((c) => c.id === action.targetChannelId);
            if (!ch) {
              throw new Error("Kênh này không còn trong danh sách theo dõi.");
            }
            const noStreamlink = [
              "tiktok",
              "facebook",
              "directStream",
              "myFreeCams",
              "sinParty",
            ];
            if (
              ch.engineOverride !== "streamlink" &&
              noStreamlink.includes(ch.platform)
            ) {
              throw new Error(
                `Nền tảng ${ch.platform} không hỗ trợ Streamlink — tiếp tục dùng yt-dlp.`
              );
            }
            const nextEngine =
              ch.engineOverride === "streamlink" ? "ytDlp" : "streamlink";
            await api.updateChannel(
              ch.id,
              ch.displayName,
              ch.resolutionOverride,
              nextEngine,
              ch.recordModeOverride,
              ch.enabled
            );
            feedbackText = `Đã chuyển kênh "${ch.displayName}" sang Engine ${
              nextEngine === "streamlink" ? "Streamlink" : "yt-dlp"
            }.`;
            break;
          }
          case "increase_poll_interval": {
            if (!settings) {
              onOpenSettings?.("network");
              return;
            }
            const curPoll = settings.pollIntervalSecs || 45;
            const nextSecs = Math.min(3600, Math.max(curPoll, curPoll + 15));
            const updated = await api.updateSettings({
              ...settings,
              pollIntervalSecs: nextSecs,
            });
            onSettingsUpdated?.(updated);
            feedbackText = `Đã tăng khoảng quét lên ${nextSecs} giây.`;
            break;
          }
          case "clean_junk": {
            const res = await api.cleanSystemJunk({
              proxies: true,
              editorJobs: true,
              brokenSessions: true,
              orphanedAssets: true,
              analysisCache: true,
            });
            feedbackText = `Đã dọn ${res.removedFiles} file rác, giải phóng ${formatBytes(
              res.freedBytes
            )}.`;
            break;
          }
          case "run_auto_prune": {
            const res = await api.runAutoPruneNow();
            feedbackText =
              res.deletedCount > 0
                ? `Auto-Prune đã xóa ${res.deletedCount} video cũ chưa ghim (${formatBytes(
                    res.freedBytes
                  )}).`
                : "Không có video thô chưa ghim nào đủ điều kiện xóa.";
            break;
          }
          case "recover_orphaned_sessions": {
            const recovered = await api.recoverOrphanedSessions();
            feedbackText =
              recovered > 0
                ? `Đã khôi phục thành công ${recovered} phiên ghi hình tạm thành MP4.`
                : "Không tìm thấy phiên .ts mồ côi nào có thể khôi phục thêm.";
            break;
          }
          case "open_save_folder": {
            if (settings?.saveDir) {
              await api.openPathInFolder(settings.saveDir);
              return;
            }
            await api.openLogsFolder();
            return;
          }
          case "open_settings_recording":
            onOpenSettings?.("recording");
            return;
          case "retry_export_job": {
            if (!action.targetJobId) {
              throw new Error("Không tìm thấy mã tác vụ xuất video.");
            }
            await api.retryEditorExportJob(action.targetJobId);
            feedbackText = "Đã đưa tác vụ xuất video vào hàng đợi thử lại.";
            break;
          }
          case "test_notification": {
            const msg = await api.testNotificationChannel(
              action.notificationTarget ?? "telegram"
            );
            feedbackText = msg;
            break;
          }
          case "open_settings_notifications":
            onOpenSettings?.("notifications");
            return;
        }

        setActionFeedback({ type: "ok", text: feedbackText });
        void refreshSummary();
        void loadLogs();
        if (healthReport) {
          void api
            .runSystemHealthCheck(false)
            .then(setHealthReport)
            .catch(() => {});
        }
      } catch (err) {
        setActionFeedback({ type: "err", text: formatError(err) });
      } finally {
        setRunningActionKey(null);
      }
    },
    [
      channels,
      healthReport,
      loadLogs,
      onOpenPlatformLogin,
      onOpenSettings,
      onSettingsUpdated,
      refreshSummary,
      settings,
    ]
  );

  const triggerRemediationAction = useCallback(
    (action: RemediationAction, actionKey: string) => {
      if (action.requiresConfirm) {
        setPendingConfirmAction({ action, feedbackScope: actionKey });
        return;
      }
      void runActionNow(action, actionKey);
    },
    [runActionNow]
  );

  const filteredClusters = useMemo(() => {
    const list = summary?.issueClusters ?? [];
    return list.filter(
      (cl) => categoryFilter === "all" || cl.category === categoryFilter
    );
  }, [summary, categoryFilter]);

  useEffect(() => {
    if (filteredClusters.length === 0) {
      setSelectedClusterKey(null);
      return;
    }
    setSelectedClusterKey((prev) => {
      if (prev && filteredClusters.some((c) => clusterKey(c) === prev)) return prev;
      return clusterKey(filteredClusters[0]);
    });
  }, [filteredClusters]);

  const selectedCluster = useMemo(
    () =>
      filteredClusters.find((c) => clusterKey(c) === selectedClusterKey) ??
      filteredClusters[0] ??
      null,
    [filteredClusters, selectedClusterKey]
  );

  const groupedEntries = useMemo(
    () => groupConsecutiveEntries(entries),
    [entries]
  );

  const selectedGroup = useMemo(
    () =>
      groupedEntries.find((g) => g.entry.id === selectedEntryId) ??
      groupedEntries[0] ??
      null,
    [groupedEntries, selectedEntryId]
  );

  const selectedEntry = selectedGroup?.entry ?? null;

  const clusterDiagnosis = useMemo<DiagnosisResult | null>(() => {
    if (!selectedCluster) return null;
    return diagnoseLogItem({
      level: selectedCluster.latestLevel ?? "warn",
      category: selectedCluster.category,
      stage: selectedCluster.stage,
      errorCode: selectedCluster.errorCode,
      summary: selectedCluster.sampleSummary,
      details: selectedCluster.sampleDetails ?? null,
      channelId: selectedCluster.sampleChannelId ?? null,
      platform: selectedCluster.samplePlatform ?? null,
      jobId: selectedCluster.sampleJobId ?? null,
    });
  }, [selectedCluster]);

  const entryDiagnosis = useMemo<DiagnosisResult | null>(() => {
    if (!selectedEntry) return null;
    return diagnoseLogItem({
      level: selectedEntry.level,
      category: selectedEntry.category,
      stage: selectedEntry.stage,
      errorCode: selectedEntry.errorCode,
      summary: selectedEntry.summary,
      details: selectedEntry.details,
      channelId: selectedEntry.channelId,
      platform: selectedEntry.platform,
      jobId: selectedEntry.jobId,
    });
  }, [selectedEntry]);

  const hasTraceFilter =
    Boolean(traceFilter.sessionId) ||
    Boolean(traceFilter.jobId) ||
    Boolean(traceFilter.errorCode);

  const resetAllFilters = () => {
    setCategoryFilter("all");
    setLevelFilter("all");
    setChannelFilter("all");
    setSearchText("");
    setDebouncedSearch("");
    setTraceFilter({ sessionId: null, jobId: null, errorCode: null });
  };

  const renderRemediationCard = (
    diag: DiagnosisResult,
    scopePrefix: string
  ) => {
    const toneClass = diag.isSelfHealed
      ? "bg-emerald-500/[0.07] border-emerald-500/25"
      : diag.severity === "error"
      ? "bg-rose-500/[0.08] border-rose-500/30"
      : diag.severity === "warn"
      ? "bg-amber-500/[0.08] border-amber-500/30"
      : "bg-[var(--sv-bg-well)] border-[var(--sv-border)]";

    const titleColor = diag.isSelfHealed
      ? "text-[var(--sv-ok)]"
      : diag.severity === "error"
      ? "text-[var(--sv-rec)]"
      : diag.severity === "warn"
      ? "text-[var(--sv-pend)]"
      : "text-[var(--sv-ink)]";

    return (
      <div className={`rounded-xl border p-3.5 space-y-2.5 ${toneClass}`}>
        <div className="flex items-start gap-2">
          {diag.isSelfHealed ? (
            <Sparkles className="w-4 h-4 text-[var(--sv-ok)] shrink-0 mt-0.5" />
          ) : diag.severity === "error" ? (
            <AlertOctagon className="w-4 h-4 text-[var(--sv-rec)] shrink-0 mt-0.5" />
          ) : diag.severity === "warn" ? (
            <AlertTriangle className="w-4 h-4 text-[var(--sv-pend)] shrink-0 mt-0.5" />
          ) : (
            <CheckCircle2 className="w-4 h-4 text-[var(--sv-accent)] shrink-0 mt-0.5" />
          )}
          <div className="min-w-0">
            <div className={`text-xs font-semibold ${titleColor}`}>
              {diag.title}
            </div>
            <p className="text-[11px] text-[var(--sv-ink-2)] mt-1 leading-relaxed">
              {diag.cause}
            </p>
          </div>
        </div>

        {diag.steps.length > 0 && (
          <ul className="space-y-1 pl-5 list-disc text-[11px] text-[var(--sv-ink-2)]">
            {diag.steps.map((step, idx) => (
              <li key={idx} className="leading-relaxed">
                {step}
              </li>
            ))}
          </ul>
        )}

        {diag.actions.length > 0 && (
          <div className="flex items-center gap-1.5 flex-wrap pt-1">
            {diag.actions.map((action) => {
              const key = `${scopePrefix}-${action.id}`;
              const busy = runningActionKey === key;
              return (
                <button
                  key={key}
                  type="button"
                  disabled={busy || runningActionKey !== null}
                  onClick={() => triggerRemediationAction(action, key)}
                  className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-[11px] font-medium transition-colors cursor-pointer disabled:opacity-50 ${
                    action.primary
                      ? "sv-btn-primary text-white shadow-sm"
                      : "bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[var(--sv-ink-2)]"
                  }`}
                >
                  {busy ? (
                    <Loader2 className="w-3 h-3 animate-spin" />
                  ) : (
                    <Wrench className="w-3 h-3" />
                  )}
                  <span>{action.label}</span>
                </button>
              );
            })}
          </div>
        )}

        {actionFeedback && (
          <div
            className={`rounded-lg px-2.5 py-1.5 text-[11px] border ${
              actionFeedback.type === "ok"
                ? "bg-emerald-500/12 border-emerald-500/30 text-[var(--sv-ok)]"
                : "bg-rose-500/12 border-rose-500/30 text-[var(--sv-rec)]"
            }`}
          >
            {actionFeedback.text}
          </div>
        )}
      </div>
    );
  };

  const renderHealthItemFixButton = (item: HealthCheckItem) => {
    if (!item.fixActionId || !item.fixLabel) return null;
    const action: RemediationAction = {
      id: item.fixActionId as RemediationActionId,
      label: item.fixLabel,
      primary: item.status === "error",
      targetPlatform: item.affectedPlatform as Platform | undefined,
      targetChannelId: item.affectedChannelId,
      requiresConfirm:
        item.fixActionId === "clean_junk" ||
        item.fixActionId === "run_auto_prune",
      confirmTitle:
        item.fixActionId === "clean_junk"
          ? "Dọn rác hệ thống ngay?"
          : item.fixActionId === "run_auto_prune"
          ? "Chạy Auto-Prune giải phóng dung lượng?"
          : undefined,
      confirmMessage:
        item.fixActionId === "clean_junk"
          ? "Chỉ dọn cache tạm và dữ liệu mồ côi. Không xóa video đã ghi trong thư viện."
          : item.fixActionId === "run_auto_prune"
          ? "Chỉ xóa video thô cũ chưa ghim (bỏ qua video đã ghim, đã chỉnh sửa hoặc đang xuất)."
          : undefined,
    };
    const key = `health-${item.id}`;
    const busy = runningActionKey === key;
    return (
      <button
        type="button"
        disabled={busy || runningActionKey !== null}
        onClick={() => triggerRemediationAction(action, key)}
        className={`shrink-0 inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11px] font-medium cursor-pointer disabled:opacity-50 ${
          item.status === "error"
            ? "sv-btn-primary text-white"
            : "bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[var(--sv-ink)]"
        }`}
      >
        {busy && <Loader2 className="w-3 h-3 animate-spin" />}
        <span>{item.fixLabel}</span>
      </button>
    );
  };

  return (
    <div className="flex-1 min-h-0 flex flex-col gap-2.5 overflow-hidden">
      {/* Slim 2-row Header */}
      <div className="shrink-0 flex flex-col gap-2">
        {/* Row 1: Title + Status + 2 Primary Tabs + Compact Actions */}
        <div className="flex items-center justify-between gap-2.5 flex-wrap">
          <div className="flex items-center gap-2.5 min-w-0 flex-wrap">
            <h1 className="text-lg font-semibold tracking-tight text-[var(--sv-ink)]">
              Nhật ký hoạt động
            </h1>
            {summary && (
              <span
                className={`inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[11px] font-medium border ${
                  summary.globalMonitoringPaused
                    ? "bg-amber-500/12 border-amber-500/30 text-[var(--sv-pend)]"
                    : "bg-emerald-500/12 border-emerald-500/30 text-[var(--sv-ok)]"
                }`}
              >
                <span
                  className={`w-1.5 h-1.5 rounded-full ${
                    summary.globalMonitoringPaused
                      ? "bg-amber-400"
                      : "bg-emerald-400 animate-pulse"
                  }`}
                />
                {summary.globalMonitoringPaused ? "Tạm dừng" : "Đang chạy"}
                {summary.activeRecordings > 0 && (
                  <span className="font-mono text-[10px] opacity-85">
                    • {summary.activeRecordings} ghi
                  </span>
                )}
              </span>
            )}

            <div className="inline-flex rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-0.5">
              <button
                type="button"
                onClick={() => setViewMode("issues")}
                className={`flex items-center gap-1.5 px-2.5 py-1 rounded-md text-xs font-medium transition-colors cursor-pointer ${
                  viewMode === "issues"
                    ? "bg-white/[0.1] text-[var(--sv-ink)]"
                    : "text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                }`}
              >
                <Wrench className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
                <span>Sự cố & Sửa lỗi</span>
                {summary && summary.issueClusters.length > 0 && (
                  <span className="px-1.5 rounded bg-rose-500/20 text-[var(--sv-rec)] text-[10px] font-mono tabular-nums">
                    {summary.issueClusters.length}
                  </span>
                )}
              </button>
              <button
                type="button"
                onClick={() => setViewMode("events")}
                className={`flex items-center gap-1.5 px-2.5 py-1 rounded-md text-xs font-medium transition-colors cursor-pointer ${
                  viewMode === "events"
                    ? "bg-white/[0.1] text-[var(--sv-ink)]"
                    : "text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                }`}
              >
                <ScrollText className="w-3.5 h-3.5 text-[var(--sv-ink-3)]" />
                <span>Luồng sự kiện</span>
              </button>
            </div>
          </div>

          <div className="flex items-center gap-1.5 flex-wrap">
            <button
              type="button"
              disabled={healthLoading}
              onClick={handleRunHealthCheck}
              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-[var(--sv-accent-soft)] hover:bg-teal-500/25 border border-[var(--sv-accent-line)] text-xs font-medium text-[var(--sv-accent)] transition-colors cursor-pointer disabled:opacity-50"
            >
              {healthLoading ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <HeartPulse className="w-3.5 h-3.5" />
              )}
              <span>Quét sức khỏe</span>
            </button>

            <button
              type="button"
              onClick={() => setExportModalOpen(true)}
              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg sv-btn-primary text-xs font-semibold text-white transition-colors cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
              <span>Xuất file log</span>
            </button>

            <button
              type="button"
              onClick={() => {
                void loadLogs();
                void refreshSummary();
              }}
              title="Làm mới nhật ký"
              className="p-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-pill)] border border-[var(--sv-border)] text-[var(--sv-ink-2)] transition-colors cursor-pointer"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
            </button>

            <button
              type="button"
              onClick={() => {
                if (livePaused) {
                  setLivePaused(false);
                  if (queuedLiveCount > 0) void loadLogs();
                } else {
                  setLivePaused(true);
                }
              }}
              title={
                livePaused
                  ? `Tiếp tục luồng${queuedLiveCount > 0 ? ` (+${queuedLiveCount})` : ""}`
                  : "Tạm giữ màn hình"
              }
              className={`p-1.5 rounded-lg border transition-colors cursor-pointer ${
                livePaused
                  ? "bg-amber-500/15 border-amber-500/35 text-[var(--sv-pend)]"
                  : "bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-pill)] border-[var(--sv-border)] text-[var(--sv-ink-2)]"
              }`}
            >
              {livePaused ? (
                <Play className="w-3.5 h-3.5" />
              ) : (
                <Pause className="w-3.5 h-3.5" />
              )}
            </button>

            <button
              type="button"
              onClick={handleToggleDebugMode}
              title={`Chế độ Debug: ${debugMode ? "Bật" : "Tắt"}`}
              className={`p-1.5 rounded-lg border transition-colors cursor-pointer ${
                debugMode
                  ? "bg-[var(--sv-accent-soft)] border-teal-500/40 text-[var(--sv-accent)]"
                  : "bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-pill)] border-[var(--sv-border)] text-[var(--sv-ink-3)]"
              }`}
            >
              <Bug className="w-3.5 h-3.5" />
            </button>

            <button
              type="button"
              onClick={() => void api.openLogsFolder()}
              title="Mở thư mục chứa streamvault.log & activity_logs.db"
              className="p-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-pill)] border border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] transition-colors cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5" />
            </button>

            <button
              type="button"
              onClick={() => setConfirmClearOpen(true)}
              title={
                categoryFilter === "all"
                  ? "Xóa toàn bộ nhật ký"
                  : `Xóa nhật ký luồng ${logCategoryMeta(categoryFilter).label}`
              }
              className="p-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-rose-500/15 border border-[var(--sv-border)] hover:border-rose-500/35 text-[var(--sv-ink-3)] hover:text-[var(--sv-rec)] transition-colors cursor-pointer"
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        {/* Row 2: Contextual Compact Bar */}
        {viewMode === "issues" ? (
          <div className="flex items-center justify-between gap-2 flex-wrap sv-glass-float border border-[var(--sv-border)] rounded-xl px-3 py-1.5">
            <div className="flex items-center gap-2 flex-wrap text-xs">
              {summary && (
                <>
                  <span className="inline-flex items-center gap-1 text-[11px] font-mono">
                    <span className="text-[var(--sv-ink-3)]">Lỗi 24h:</span>
                    <span
                      className={
                        summary.errorCount24h > 0
                          ? "text-[var(--sv-rec)] font-semibold"
                          : "text-[var(--sv-ok)]"
                      }
                    >
                      {summary.errorCount24h}
                    </span>
                  </span>
                  <span className="text-[var(--sv-border-strong)]">•</span>
                  <span className="inline-flex items-center gap-1 text-[11px] font-mono">
                    <span className="text-[var(--sv-ink-3)]">Cảnh báo 24h:</span>
                    <span
                      className={
                        summary.warnCount24h > 0
                          ? "text-[var(--sv-pend)] font-semibold"
                          : "text-[var(--sv-ink-2)]"
                      }
                    >
                      {summary.warnCount24h}
                    </span>
                  </span>
                </>
              )}

              <select
                aria-label="Lọc theo luồng"
                value={categoryFilter}
                onChange={(e) =>
                  setCategoryFilter(e.target.value as LogCategory | "all")
                }
                className="bg-[var(--sv-bg-well)] border border-[var(--sv-border)] rounded-lg px-2 py-1 text-[11px] text-[var(--sv-ink-2)] focus:outline-none focus:border-teal-500/50"
              >
                <option value="all">Tất cả luồng</option>
                {LOG_CATEGORIES.map((cat) => (
                  <option key={cat.id} value={cat.id}>
                    {cat.label}
                  </option>
                ))}
              </select>
            </div>

            <button
              type="button"
              role="switch"
              aria-checked={selfHealEnabled}
              disabled={togglingSelfHeal}
              onClick={handleToggleSelfHeal}
              title="Tự động cập nhật yt-dlp khi lỗi parse lặp lại và chuyển sang Streamlink khi CDN 403 liên tiếp. Không bao giờ tự xóa file hay đổi tài khoản/proxy."
              className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg border text-[11px] font-medium transition-colors cursor-pointer disabled:opacity-50 ${
                selfHealEnabled
                  ? "bg-emerald-500/12 border-emerald-500/35 text-[var(--sv-ok)]"
                  : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-3)]"
              }`}
            >
              <Sparkles className="w-3 h-3" />
              <span>Tự sửa ngầm: {selfHealEnabled ? "Bật" : "Tắt"}</span>
            </button>
          </div>
        ) : (
          <div className="flex items-center justify-between gap-2 flex-wrap sv-glass-float border border-[var(--sv-border)] rounded-xl px-2.5 py-1.5">
            <div className="flex items-center gap-1.5 flex-wrap">
              <select
                aria-label="Lọc theo luồng"
                value={categoryFilter}
                onChange={(e) =>
                  setCategoryFilter(e.target.value as LogCategory | "all")
                }
                className="bg-[var(--sv-bg-well)] border border-[var(--sv-border)] rounded-lg px-2 py-1 text-[11px] text-[var(--sv-ink-2)] focus:outline-none focus:border-teal-500/50"
              >
                <option value="all">Tất cả luồng</option>
                {LOG_CATEGORIES.map((cat) => (
                  <option key={cat.id} value={cat.id}>
                    {cat.label}
                  </option>
                ))}
              </select>

              <div className="flex items-center gap-1">
                {(
                  [
                    { id: "all", label: "Mọi mức" },
                    { id: "error", label: "Lỗi" },
                    { id: "warn", label: "Cảnh báo" },
                    { id: "info", label: "Thông tin" },
                    { id: "debug", label: "Debug" },
                  ] as const
                ).map((lvl) => (
                  <button
                    key={lvl.id}
                    type="button"
                    onClick={() => setLevelFilter(lvl.id)}
                    className={`px-2 py-1 rounded-md text-[11px] font-medium border transition-colors cursor-pointer ${
                      levelFilter === lvl.id
                        ? lvl.id === "error"
                          ? "bg-rose-500/20 border-rose-500/40 text-[var(--sv-rec)]"
                          : lvl.id === "warn"
                          ? "bg-amber-500/20 border-amber-500/40 text-[var(--sv-pend)]"
                          : "bg-[var(--sv-accent-soft)] border-[var(--sv-accent-line)] text-[var(--sv-accent)]"
                        : "bg-transparent border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                    }`}
                  >
                    {lvl.label}
                  </button>
                ))}
              </div>

              <select
                aria-label="Lọc theo kênh"
                value={channelFilter}
                onChange={(e) => setChannelFilter(e.target.value)}
                className="bg-[var(--sv-bg-well)] border border-[var(--sv-border)] rounded-lg px-2 py-1 text-[11px] text-[var(--sv-ink-2)] focus:outline-none focus:border-teal-500/50"
              >
                <option value="all">Tất cả kênh ({channels.length})</option>
                {channels.map((ch) => (
                  <option key={ch.id} value={ch.id}>
                    {ch.displayName} ({ch.platform})
                  </option>
                ))}
              </select>
            </div>

            <div className="flex items-center gap-2 flex-1 min-w-[190px] max-w-xs">
              <div className="relative flex-1">
                <Search className="w-3.5 h-3.5 text-[var(--sv-ink-3)] absolute left-2.5 top-1/2 -translate-y-1/2" />
                <input
                  type="text"
                  value={searchText}
                  onChange={(e) => setSearchText(e.target.value)}
                  placeholder="Tìm mã lỗi, kênh, stderr..."
                  className="w-full bg-[var(--sv-bg-well)] border border-[var(--sv-border)] rounded-lg pl-8 pr-7 py-1 text-xs text-[var(--sv-ink-2)] placeholder:text-[var(--sv-ink-3)] focus:outline-none focus:border-teal-500/50"
                />
                {searchText && (
                  <button
                    type="button"
                    onClick={() => setSearchText("")}
                    aria-label="Xóa tìm kiếm"
                    className="absolute right-2 top-1/2 -translate-y-1/2 text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] cursor-pointer"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                )}
              </div>
              <span className="text-[11px] font-mono text-[var(--sv-ink-3)] tabular-nums shrink-0">
                {totalMatched} dòng
              </span>
            </div>
          </div>
        )}

        {hasTraceFilter && viewMode === "events" && (
          <div className="flex items-center gap-2 flex-wrap px-3 py-1 rounded-lg bg-[var(--sv-accent-soft)] border border-teal-500/25 text-[11px] text-[var(--sv-accent)]">
            <Filter className="w-3.5 h-3.5" />
            <span>Đang lọc truy vết:</span>
            {traceFilter.sessionId && (
              <span className="font-mono bg-[var(--sv-bg-well)] px-1.5 py-0.5 rounded">
                session={traceFilter.sessionId.slice(0, 12)}…
              </span>
            )}
            {traceFilter.jobId && (
              <span className="font-mono bg-[var(--sv-bg-well)] px-1.5 py-0.5 rounded">
                job={traceFilter.jobId.slice(0, 12)}…
              </span>
            )}
            {traceFilter.errorCode && (
              <span className="font-mono bg-[var(--sv-bg-well)] px-1.5 py-0.5 rounded">
                code={traceFilter.errorCode}
              </span>
            )}
            <button
              type="button"
              onClick={resetAllFilters}
              className="ml-auto flex items-center gap-1 hover:text-white cursor-pointer"
            >
              <X className="w-3 h-3" />
              <span>Bỏ lọc</span>
            </button>
          </div>
        )}

        {errorBanner && (
          <div className="rounded-xl bg-rose-500/10 border border-rose-500/30 px-3 py-1.5 text-xs text-[var(--sv-rec)] flex items-center justify-between gap-2">
            <span>{errorBanner}</span>
            <button
              type="button"
              onClick={() => setErrorBanner(null)}
              className="hover:text-white cursor-pointer"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        )}
      </div>

      {/* Main Workspace */}
      {viewMode === "issues" ? (
        <div className="flex-1 min-h-0 flex flex-col gap-2.5 overflow-hidden">
          {/* Optional System Health Check Panel */}
          {healthReport && (
            <div className="shrink-0 rounded-[14px] sv-glass-float border border-[var(--sv-border-strong)] p-3 space-y-2">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-2 text-xs font-semibold text-[var(--sv-ink)]">
                  <HeartPulse
                    className={`w-4 h-4 ${
                      healthReport.overallStatus === "error"
                        ? "text-[var(--sv-rec)]"
                        : healthReport.overallStatus === "warn"
                        ? "text-[var(--sv-pend)]"
                        : "text-[var(--sv-ok)]"
                    }`}
                  />
                  <span>Kết quả quét sức khỏe hệ thống</span>
                  <span className="text-[10px] font-normal font-mono text-[var(--sv-ink-3)]">
                    {formatLogTimePrecise(healthReport.checkedAt)}
                  </span>
                </div>
                <button
                  type="button"
                  onClick={() => setHealthReport(null)}
                  aria-label="Đóng bảng sức khỏe"
                  className="p-1 rounded text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>

              <div className="grid grid-cols-1 md:grid-cols-2 gap-1.5">
                {healthReport.items.map((item) => (
                  <div
                    key={item.id}
                    className="rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2.5 py-2 flex items-center justify-between gap-2"
                  >
                    <div className="flex items-start gap-2 min-w-0">
                      {item.status === "ok" ? (
                        <CheckCircle2 className="w-3.5 h-3.5 text-[var(--sv-ok)] shrink-0 mt-0.5" />
                      ) : item.status === "warn" ? (
                        <AlertTriangle className="w-3.5 h-3.5 text-[var(--sv-pend)] shrink-0 mt-0.5" />
                      ) : (
                        <AlertOctagon className="w-3.5 h-3.5 text-[var(--sv-rec)] shrink-0 mt-0.5" />
                      )}
                      <div className="min-w-0">
                        <div className="text-[11px] font-medium text-[var(--sv-ink)] truncate">
                          {item.title}
                        </div>
                        <div className="text-[11px] text-[var(--sv-ink-3)] line-clamp-2">
                          {item.summary}
                        </div>
                      </div>
                    </div>
                    {renderHealthItemFixButton(item)}
                  </div>
                ))}
              </div>
            </div>
          )}

          {filteredClusters.length === 0 ? (
            <div className="flex-1 rounded-[16px] sv-glass-float border border-[var(--sv-border)] flex flex-col items-center justify-center gap-3 px-6 text-center">
              <CheckCircle2 className="w-9 h-9 text-[var(--sv-ok)]" />
              <div className="space-y-1">
                <div className="text-sm font-semibold text-[var(--sv-ink)]">
                  Hệ thống đang hoạt động ổn định
                </div>
                <p className="text-xs text-[var(--sv-ink-3)] max-w-md">
                  Không có cụm lỗi hay cảnh báo nào trong 24 giờ gần nhất. Bạn có thể chủ động kiểm tra công cụ, ổ đĩa, mạng và phiên .ts kẹt bất cứ lúc nào.
                </p>
              </div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  disabled={healthLoading}
                  onClick={handleRunHealthCheck}
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-btn-primary text-xs font-semibold text-white cursor-pointer disabled:opacity-50"
                >
                  {healthLoading ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <HeartPulse className="w-3.5 h-3.5" />
                  )}
                  <span>Quét sức khỏe hệ thống</span>
                </button>
                <button
                  type="button"
                  onClick={() => setViewMode("events")}
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs font-medium text-[var(--sv-ink-2)] cursor-pointer"
                >
                  <ScrollText className="w-3.5 h-3.5" />
                  <span>Xem luồng sự kiện</span>
                </button>
              </div>
            </div>
          ) : (
            <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-12 gap-3 overflow-hidden">
              {/* Left: Issue Clusters */}
              <div className="lg:col-span-7 min-h-0 flex flex-col rounded-[16px] sv-glass-float border border-[var(--sv-border)] overflow-hidden">
                <div className="flex-1 overflow-y-auto divide-y divide-[var(--sv-border)]">
                  {filteredClusters.map((cl) => {
                    const key = clusterKey(cl);
                    const selected =
                      selectedCluster && clusterKey(selectedCluster) === key;
                    const cat = logCategoryMeta(cl.category);
                    const lvl = logLevelMeta(cl.latestLevel ?? "warn");
                    const diag = diagnoseLogItem({
                      level: cl.latestLevel ?? "warn",
                      category: cl.category,
                      stage: cl.stage,
                      errorCode: cl.errorCode,
                      summary: cl.sampleSummary,
                      details: cl.sampleDetails ?? null,
                      channelId: cl.sampleChannelId ?? null,
                      platform: cl.samplePlatform ?? null,
                      jobId: cl.sampleJobId ?? null,
                    });
                    return (
                      <button
                        key={key}
                        type="button"
                        onClick={() => setSelectedClusterKey(key)}
                        className={`w-full text-left px-3.5 py-3 transition-colors cursor-pointer ${
                          lvl.rowBorderClass
                        } ${
                          selected
                            ? "bg-[var(--sv-accent-soft)]"
                            : "hover:bg-[var(--sv-bg-well)]"
                        }`}
                      >
                        <div className="flex items-start justify-between gap-2">
                          <div className="min-w-0 space-y-1">
                            <div className="flex items-center gap-1.5 flex-wrap">
                              <span
                                className={`px-1.5 py-0.2 rounded text-[10px] font-mono font-semibold border ${lvl.badgeClass}`}
                              >
                                {lvl.short}
                              </span>
                              <span
                                className={`px-1.5 py-0.2 rounded text-[10px] font-medium border ${cat.badgeClass}`}
                              >
                                {cat.shortLabel}
                              </span>
                              <span className="text-xs font-semibold text-[var(--sv-ink)] truncate">
                                {diag.title}
                              </span>
                            </div>
                            <div className="text-[11px] text-[var(--sv-ink-2)] line-clamp-2">
                              {cl.sampleSummary}
                            </div>
                            {cl.affectedChannels.length > 0 && (
                              <div className="flex items-center gap-1 flex-wrap pt-0.5">
                                {cl.affectedChannels.slice(0, 4).map((ch) => (
                                  <span
                                    key={ch}
                                    className="px-1.5 py-0.2 rounded bg-[var(--sv-glass-card)] text-[10px] text-[var(--sv-ink-3)]"
                                  >
                                    {ch}
                                  </span>
                                ))}
                                {cl.affectedChannels.length > 4 && (
                                  <span className="text-[10px] text-[var(--sv-ink-3)]">
                                    +{cl.affectedChannels.length - 4}
                                  </span>
                                )}
                              </div>
                            )}
                          </div>
                          <div className="shrink-0 text-right">
                            <div className="text-xs font-mono font-bold text-[var(--sv-rec)] tabular-nums">
                              {cl.count} lần
                            </div>
                            <div className="text-[10px] text-[var(--sv-ink-3)] mt-0.5">
                              {formatLogTimePrecise(cl.latestTs)}
                            </div>
                          </div>
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Right: Cluster Diagnosis & Remediation Inspector */}
              <div className="lg:col-span-5 min-h-0 flex flex-col rounded-[16px] sv-glass-float border border-[var(--sv-border)] overflow-hidden">
                {selectedCluster && clusterDiagnosis ? (
                  <div className="flex-1 overflow-y-auto p-3.5 space-y-3">
                    {/* 1. Top: Diagnosis & 1-click Fix */}
                    {renderRemediationCard(
                      clusterDiagnosis,
                      `cl-${selectedCluster.errorCode}`
                    )}

                    {/* 2. Middle: Compact Context */}
                    <div className="rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-3 space-y-2.5 text-xs">
                      <div className="flex items-center justify-between gap-2 flex-wrap">
                        <span className="font-mono text-[11px] text-[var(--sv-rec)]">
                          {selectedCluster.errorCode}
                        </span>
                        <span className="text-[11px] text-[var(--sv-ink-3)]">
                          Gần nhất: {formatDateTime(selectedCluster.latestTs)}
                        </span>
                      </div>
                      <div className="flex items-center gap-2 flex-wrap">
                        <button
                          type="button"
                          onClick={() => {
                            setCategoryFilter(selectedCluster.category);
                            setLevelFilter("all");
                            setTraceFilter({
                              sessionId: null,
                              jobId: null,
                              errorCode: selectedCluster.errorCode,
                            });
                            setViewMode("events");
                          }}
                          className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[11px] font-medium text-[var(--sv-ink)] cursor-pointer"
                        >
                          <Search className="w-3 h-3 text-[var(--sv-accent)]" />
                          <span>Xem các dòng lỗi này</span>
                        </button>

                        {(selectedCluster.sampleSessionId ||
                          selectedCluster.sampleJobId) && (
                          <button
                            type="button"
                            onClick={() =>
                              handleOpenTrace(
                                selectedCluster.sampleSessionId,
                                selectedCluster.sampleJobId,
                                `Chuỗi phiên lỗi ${selectedCluster.errorCode}`
                              )
                            }
                            className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-[var(--sv-accent-soft)] hover:bg-teal-500/25 border border-[var(--sv-accent-line)] text-[11px] font-medium text-[var(--sv-accent)] cursor-pointer"
                          >
                            <GitBranch className="w-3 h-3" />
                            <span>Soi phiên lỗi</span>
                          </button>
                        )}

                        <button
                          type="button"
                          onClick={() =>
                            handleCopyText(
                              `cl-md-${clusterKey(selectedCluster)}`,
                              formatIssueClusterMarkdown(selectedCluster)
                            )
                          }
                          className="ml-auto inline-flex items-center gap-1 px-2 py-1 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-pill)] border border-[var(--sv-border)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer"
                        >
                          {copiedId === `cl-md-${clusterKey(selectedCluster)}` ? (
                            <>
                              <Check className="w-3 h-3 text-[var(--sv-ok)]" />
                              <span>Đã chép</span>
                            </>
                          ) : (
                            <>
                              <Copy className="w-3 h-3 text-[var(--sv-ink-3)]" />
                              <span>Copy .md</span>
                            </>
                          )}
                        </button>
                      </div>
                    </div>

                    {/* 3. Bottom: Collapsible Technical Details (default collapsed) */}
                    <div className="rounded-xl border border-[var(--sv-border)] bg-[var(--sv-bg-well)] overflow-hidden">
                      <button
                        type="button"
                        onClick={() => setTechExpanded((v) => !v)}
                        aria-expanded={techExpanded}
                        className="w-full px-3 py-2 flex items-center justify-between text-[11px] font-medium text-[var(--sv-ink-2)] hover:bg-white/[0.03] cursor-pointer"
                      >
                        <span>Chi tiết kỹ thuật (stage & stderr mẫu)</span>
                        {techExpanded ? (
                          <ChevronDown className="w-3.5 h-3.5 text-[var(--sv-ink-3)]" />
                        ) : (
                          <ChevronRight className="w-3.5 h-3.5 text-[var(--sv-ink-3)]" />
                        )}
                      </button>
                      {techExpanded && (
                        <div className="px-3 pb-3 pt-1 border-t border-[var(--sv-border)] space-y-2">
                          <div className="text-[11px] font-mono text-[var(--sv-ink-3)]">
                            stage: {selectedCluster.stage}
                          </div>
                          {selectedCluster.sampleDetails ? (
                            <pre className="rounded-lg bg-black/25 border border-[var(--sv-border)] p-2.5 text-[11px] font-mono text-[var(--sv-rec)]/90 whitespace-pre-wrap break-all max-h-52 overflow-y-auto">
                              {selectedCluster.sampleDetails}
                            </pre>
                          ) : (
                            <div className="text-[11px] text-[var(--sv-ink-3)]">
                              Không có stderr mẫu kèm theo. Bấm &quot;Xem các dòng lỗi này&quot; để kiểm tra từng bản ghi.
                            </div>
                          )}
                        </div>
                      )}
                    </div>
                  </div>
                ) : null}
              </div>
            </div>
          )}
        </div>
      ) : (
        /* Events Stream View */
        <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-12 gap-3 overflow-hidden">
          {/* Left Event Stream (deduplicated consecutive rows with ×N badge) */}
          <div className="lg:col-span-7 min-h-0 flex flex-col rounded-[16px] sv-glass-float border border-[var(--sv-border)] overflow-hidden">
            <div className="flex-1 overflow-y-auto divide-y divide-[var(--sv-border)]">
              {loading && entries.length === 0 ? (
                <div className="h-48 flex items-center justify-center gap-2 text-xs text-[var(--sv-ink-3)]">
                  <Loader2 className="w-4 h-4 animate-spin text-[var(--sv-accent)]" />
                  <span>Đang tải nhật ký hoạt động...</span>
                </div>
              ) : groupedEntries.length === 0 ? (
                <div className="h-60 flex flex-col items-center justify-center gap-2 px-6 text-center">
                  <Activity className="w-7 h-7 text-zinc-600" />
                  <div className="text-sm font-medium text-[var(--sv-ink-2)]">
                    Chưa có sự kiện nào khớp bộ lọc
                  </div>
                  <p className="text-xs text-[var(--sv-ink-3)] max-w-sm">
                    Hệ thống tự ẩn các lượt quét offline lặp lại để đỡ rối mắt. Bật{" "}
                    <span className="text-[var(--sv-ink-2)]">Debug</span> nếu muốn xem từng nhịp kiểm tra kênh.
                  </p>
                </div>
              ) : (
                groupedEntries.map((grp) => {
                  const { entry, repeatCount } = grp;
                  const cat = logCategoryMeta(entry.category);
                  const lvl = logLevelMeta(entry.level);
                  const selected = selectedEntry?.id === entry.id;
                  const durLabel = formatLogDurationMs(entry.durationMs);
                  return (
                    <button
                      key={entry.id}
                      type="button"
                      onClick={() => setSelectedEntryId(entry.id)}
                      className={`w-full text-left px-3.5 py-2 transition-colors cursor-pointer ${
                        lvl.rowBorderClass
                      } ${
                        selected
                          ? "bg-[var(--sv-accent-soft)]"
                          : "hover:bg-[var(--sv-bg-well)]"
                      }`}
                    >
                      <div className="flex items-center gap-1.5 flex-wrap">
                        <span className="text-[11px] font-mono tabular-nums text-[var(--sv-ink-3)]">
                          {formatLogTimePrecise(entry.ts)}
                        </span>
                        <span
                          className={`px-1.5 py-0.2 rounded text-[10px] font-mono font-semibold border ${lvl.badgeClass}`}
                        >
                          {lvl.short}
                        </span>
                        <span
                          className={`px-1.5 py-0.2 rounded text-[10px] font-medium border ${cat.badgeClass}`}
                        >
                          {cat.shortLabel}
                        </span>
                        {entry.channelName && (
                          <span className="px-1.5 py-0.2 rounded bg-[var(--sv-glass-card)] text-[10px] text-[var(--sv-ink-2)] truncate max-w-[140px]">
                            {entry.channelName}
                          </span>
                        )}
                        {entry.errorCode && (
                          <span className="px-1.5 py-0.2 rounded bg-rose-500/15 border border-rose-500/30 text-[10px] font-mono text-[var(--sv-rec)]">
                            {entry.errorCode}
                          </span>
                        )}
                        {repeatCount > 1 && (
                          <span className="px-1.5 py-0.2 rounded-full bg-amber-500/20 border border-amber-500/35 text-[10px] font-mono font-semibold text-[var(--sv-pend)] tabular-nums">
                            ×{repeatCount}
                          </span>
                        )}
                        {durLabel && (
                          <span className="ml-auto text-[10px] font-mono text-[var(--sv-ink-3)] tabular-nums">
                            {durLabel}
                          </span>
                        )}
                      </div>
                      <div className="mt-1 text-xs text-[var(--sv-ink-2)] line-clamp-2 break-words">
                        {entry.summary}
                      </div>
                    </button>
                  );
                })
              )}
            </div>

            {hasMore && (
              <div className="shrink-0 p-2 border-t border-[var(--sv-border)] bg-[var(--sv-bg-well)] flex justify-center">
                <button
                  type="button"
                  disabled={loadingMore}
                  onClick={handleLoadMore}
                  className="flex items-center gap-1.5 px-4 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs font-medium text-[var(--sv-ink-2)] disabled:opacity-50 cursor-pointer"
                >
                  {loadingMore && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                  <span>Tải thêm nhật ký cũ hơn</span>
                </button>
              </div>
            )}
          </div>

          {/* Right Detail Inspector: Diagnosis -> Context -> Collapsible Raw Technical */}
          <div className="lg:col-span-5 min-h-0 flex flex-col rounded-[16px] sv-glass-float border border-[var(--sv-border)] overflow-hidden">
            {selectedEntry && selectedGroup && entryDiagnosis ? (
              <div className="flex-1 overflow-y-auto p-3.5 space-y-3">
                {/* 1. Top: Diagnosis & Remediation */}
                {renderRemediationCard(entryDiagnosis, `ev-${selectedEntry.id}`)}

                {/* 2. Middle: Compact Context */}
                <div className="rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-3 space-y-2.5 text-xs">
                  <div className="flex items-start justify-between gap-2">
                    <div className="space-y-1 min-w-0">
                      <div className="flex items-center gap-1.5 flex-wrap">
                        <span
                          className={`px-1.5 py-0.5 rounded text-[10px] font-mono font-semibold border ${
                            logLevelMeta(selectedEntry.level).badgeClass
                          }`}
                        >
                          {logLevelMeta(selectedEntry.level).label}
                        </span>
                        <span
                          className={`px-1.5 py-0.5 rounded text-[10px] font-medium border ${
                            logCategoryMeta(selectedEntry.category).badgeClass
                          }`}
                        >
                          {logCategoryMeta(selectedEntry.category).shortLabel}
                        </span>
                        <span className="text-[11px] font-mono text-[var(--sv-ink-3)]">
                          #{selectedEntry.id}
                        </span>
                        {selectedGroup.repeatCount > 1 && (
                          <span className="px-1.5 py-0.2 rounded-full bg-amber-500/20 border border-amber-500/35 text-[10px] font-mono text-[var(--sv-pend)]">
                            Lặp ×{selectedGroup.repeatCount}
                          </span>
                        )}
                      </div>
                      <div className="text-[11px] font-mono text-[var(--sv-ink-3)]">
                        {formatDateTime(selectedEntry.ts)}
                        {selectedGroup.repeatCount > 1
                          ? ` (từ ${formatLogTimePrecise(selectedGroup.firstTs)})`
                          : ""}
                      </div>
                    </div>

                    <button
                      type="button"
                      onClick={() =>
                        handleCopyText(
                          `entry-${selectedEntry.id}`,
                          formatEntryMarkdown(selectedEntry)
                        )
                      }
                      className="shrink-0 flex items-center gap-1 px-2 py-1 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer"
                    >
                      {copiedId === `entry-${selectedEntry.id}` ? (
                        <>
                          <Check className="w-3 h-3 text-[var(--sv-ok)]" />
                          <span>Đã chép</span>
                        </>
                      ) : (
                        <>
                          <Copy className="w-3 h-3 text-[var(--sv-ink-3)]" />
                          <span>Copy .md</span>
                        </>
                      )}
                    </button>
                  </div>

                  <div className="text-xs text-[var(--sv-ink)] leading-relaxed break-words">
                    {selectedEntry.summary}
                  </div>

                  <div className="grid grid-cols-2 gap-2 text-[11px]">
                    <div>
                      <span className="text-[var(--sv-ink-3)]">Kênh: </span>
                      <span className="text-[var(--sv-ink-2)]">
                        {selectedEntry.channelName
                          ? `${selectedEntry.channelName}${
                              selectedEntry.platform
                                ? ` (${selectedEntry.platform})`
                                : ""
                            }`
                          : "Hệ thống chung"}
                      </span>
                    </div>
                    {selectedEntry.durationMs !== null && (
                      <div>
                        <span className="text-[var(--sv-ink-3)]">Thời gian: </span>
                        <span className="font-mono text-[var(--sv-ink-2)]">
                          {formatLogDurationMs(selectedEntry.durationMs)}
                        </span>
                      </div>
                    )}
                  </div>

                  {(selectedEntry.sessionId ||
                    selectedEntry.jobId ||
                    selectedEntry.channelId) && (
                    <div className="flex items-center gap-1.5 flex-wrap pt-1">
                      {(selectedEntry.sessionId || selectedEntry.jobId) && (
                        <button
                          type="button"
                          onClick={() =>
                            handleOpenTrace(
                              selectedEntry.sessionId,
                              selectedEntry.jobId,
                              selectedEntry.channelName
                                ? `Chuỗi phiên: ${selectedEntry.channelName}`
                                : "Chuỗi tác vụ xuất video"
                            )
                          }
                          className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-[var(--sv-accent-soft)] hover:bg-teal-500/25 border border-[var(--sv-accent-line)] text-[11px] font-medium text-[var(--sv-accent)] cursor-pointer"
                        >
                          <GitBranch className="w-3 h-3" />
                          <span>Xem toàn bộ chuỗi phiên này</span>
                        </button>
                      )}
                      {selectedEntry.channelId && (
                        <button
                          type="button"
                          onClick={() => setChannelFilter(selectedEntry.channelId!)}
                          className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer"
                        >
                          <Filter className="w-3 h-3 text-[var(--sv-ink-3)]" />
                          <span>Lọc theo kênh này</span>
                        </button>
                      )}
                    </div>
                  )}
                </div>

                {/* 3. Bottom: Collapsible Technical Details (collapsed by default) */}
                <div className="rounded-xl border border-[var(--sv-border)] bg-[var(--sv-bg-well)] overflow-hidden">
                  <button
                    type="button"
                    onClick={() => setTechExpanded((v) => !v)}
                    aria-expanded={techExpanded}
                    className="w-full px-3 py-2 flex items-center justify-between text-[11px] font-medium text-[var(--sv-ink-2)] hover:bg-white/[0.03] cursor-pointer"
                  >
                    <span>Chi tiết kỹ thuật (Lệnh chạy & Stderr gốc)</span>
                    {techExpanded ? (
                      <ChevronDown className="w-3.5 h-3.5 text-[var(--sv-ink-3)]" />
                    ) : (
                      <ChevronRight className="w-3.5 h-3.5 text-[var(--sv-ink-3)]" />
                    )}
                  </button>

                  {techExpanded && (
                    <div className="px-3 pb-3 pt-2 border-t border-[var(--sv-border)] space-y-2.5">
                      <div className="flex items-center gap-2 flex-wrap text-[11px] font-mono text-[var(--sv-ink-3)]">
                        <span>stage: {selectedEntry.stage}</span>
                        {selectedEntry.errorCode && (
                          <span className="text-[var(--sv-rec)]">
                            code: {selectedEntry.errorCode}
                          </span>
                        )}
                        {selectedEntry.exitCode !== null && (
                          <span>exit: {selectedEntry.exitCode}</span>
                        )}
                      </div>

                      {selectedEntry.command && (
                        <div className="space-y-1">
                          <div className="flex items-center justify-between">
                            <span className="text-[11px] text-[var(--sv-ink-3)]">
                              Lệnh thực thi (đã ẩn thông tin nhạy cảm)
                            </span>
                            <button
                              type="button"
                              onClick={() =>
                                handleCopyText(
                                  `cmd-${selectedEntry.id}`,
                                  selectedEntry.command!
                                )
                              }
                              className="text-[11px] text-[var(--sv-accent)] cursor-pointer"
                            >
                              {copiedId === `cmd-${selectedEntry.id}`
                                ? "Đã chép"
                                : "Copy lệnh"}
                            </button>
                          </div>
                          <pre className="rounded-lg bg-black/25 border border-[var(--sv-border)] p-2.5 text-[11px] font-mono text-[var(--sv-ink-2)] whitespace-pre-wrap break-all max-h-36 overflow-y-auto">
                            {selectedEntry.command}
                          </pre>
                        </div>
                      )}

                      {selectedEntry.details && (
                        <div className="space-y-1">
                          <div className="flex items-center justify-between">
                            <span className="text-[11px] text-[var(--sv-ink-3)]">
                              Chi tiết kỹ thuật / stderr gốc
                            </span>
                            <button
                              type="button"
                              onClick={() =>
                                handleCopyText(
                                  `det-${selectedEntry.id}`,
                                  selectedEntry.details!
                                )
                              }
                              className="text-[11px] text-[var(--sv-accent)] cursor-pointer"
                            >
                              {copiedId === `det-${selectedEntry.id}`
                                ? "Đã chép"
                                : "Copy stderr"}
                            </button>
                          </div>
                          <pre className="rounded-lg bg-black/25 border border-[var(--sv-border)] p-2.5 text-[11px] font-mono text-[var(--sv-rec)]/90 whitespace-pre-wrap break-all max-h-60 overflow-y-auto">
                            {selectedEntry.details}
                          </pre>
                        </div>
                      )}

                      {!selectedEntry.command && !selectedEntry.details && (
                        <div className="text-[11px] text-[var(--sv-ink-3)]">
                          Bản ghi này không có lệnh chạy hay stderr đính kèm.
                        </div>
                      )}
                    </div>
                  )}
                </div>
              </div>
            ) : (
              <div className="flex-1 flex flex-col items-center justify-center p-6 text-center text-xs text-[var(--sv-ink-3)]">
                Chọn một dòng nhật ký bên trái để xem chẩn đoán, nút sửa nhanh và chi tiết kỹ thuật.
              </div>
            )}
          </div>
        </div>
      )}

      {/* Session / Job Trace Modal */}
      {traceModalMeta && (
        <ModalPortal>
          <div
            onClick={() => setTraceModalMeta(null)}
            className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4 sv-backdrop-in"
          >
          <div
            onClick={(e) => e.stopPropagation()}
            role="dialog"
            aria-modal="true"
            aria-label={traceModalMeta.title}
            className="w-full max-w-3xl max-h-[82vh] rounded-[16px] sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl flex flex-col overflow-hidden sv-modal-in"
          >
            <div className="px-5 py-3.5 border-b border-[var(--sv-border)] sv-glass-float flex items-center justify-between gap-3">
              <div className="flex items-center gap-2.5 min-w-0">
                <GitBranch className="w-4 h-4 text-[var(--sv-accent)] shrink-0" />
                <div className="min-w-0">
                  <h2 className="text-sm font-semibold text-[var(--sv-ink)] truncate">
                    {traceModalMeta.title}
                  </h2>
                  <div className="text-[11px] font-mono text-[var(--sv-ink-3)] truncate">
                    {traceModalMeta.sessionId
                      ? `sessionId: ${traceModalMeta.sessionId}`
                      : `jobId: ${traceModalMeta.jobId}`}
                  </div>
                </div>
              </div>
              <button
                type="button"
                onClick={() => setTraceModalMeta(null)}
                aria-label="Đóng truy vết"
                className="p-1.5 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card-hover)] cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="flex-1 overflow-y-auto p-4 space-y-3">
              {traceLoading ? (
                <div className="h-36 flex items-center justify-center gap-2 text-xs text-[var(--sv-ink-3)]">
                  <Loader2 className="w-4 h-4 animate-spin text-[var(--sv-accent)]" />
                  <span>Đang dựng lại toàn bộ chuỗi xử lý...</span>
                </div>
              ) : !traceEntries || traceEntries.length === 0 ? (
                <div className="text-center text-xs text-[var(--sv-ink-3)] py-10">
                  Không tìm thấy thêm sự kiện nào thuộc phiên này.
                </div>
              ) : (
                traceEntries.map((item, idx) => {
                  const cat = logCategoryMeta(item.category);
                  const lvl = logLevelMeta(item.level);
                  return (
                    <div
                      key={item.id}
                      className="rounded-xl sv-glass-float border border-[var(--sv-border)] p-3 space-y-2"
                    >
                      <div className="flex items-center gap-2 flex-wrap">
                        <span className="text-[11px] font-mono text-[var(--sv-ink-3)]">
                          #{idx + 1} • {formatLogTimePrecise(item.ts)}
                        </span>
                        <span
                          className={`px-1.5 py-0.2 rounded text-[10px] font-mono font-semibold border ${lvl.badgeClass}`}
                        >
                          {lvl.short}
                        </span>
                        <span
                          className={`px-1.5 py-0.2 rounded text-[10px] font-medium border ${cat.badgeClass}`}
                        >
                          {cat.label}
                        </span>
                        <span className="text-[11px] font-mono text-[var(--sv-ink-2)]">
                          {item.stage}
                        </span>
                        {item.errorCode && (
                          <span className="px-1.5 py-0.2 rounded bg-rose-500/15 border border-rose-500/30 text-[10px] font-mono text-[var(--sv-rec)]">
                            {item.errorCode}
                          </span>
                        )}
                      </div>
                      <div className="text-xs text-[var(--sv-ink)]">{item.summary}</div>
                      {item.command && (
                        <pre className="rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-2 text-[11px] font-mono text-[var(--sv-ink-2)] whitespace-pre-wrap break-all">
                          {item.command}
                        </pre>
                      )}
                      {item.details && (
                        <pre className="rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-2 text-[11px] font-mono text-[var(--sv-rec)]/90 whitespace-pre-wrap break-all max-h-40 overflow-y-auto">
                          {item.details}
                        </pre>
                      )}
                    </div>
                  );
                })
              )}
            </div>
          </div>
        </div>
        </ModalPortal>
      )}

      {/* Export Logs Modal */}
      <ExportLogsModal
        open={exportModalOpen}
        currentFilter={currentQuery}
        totalMatched={totalMatched}
        totalEntries={summary?.totalEntries ?? entries.length}
        onClose={() => setExportModalOpen(false)}
      />

      {/* Remediation Confirmation */}
      <ConfirmDialog
        open={Boolean(pendingConfirmAction)}
        title={pendingConfirmAction?.action.confirmTitle ?? "Xác nhận thao tác"}
        description={
          pendingConfirmAction?.action.confirmMessage ??
          "Bạn có chắc muốn thực hiện thao tác sửa lỗi này?"
        }
        confirmLabel="Thực hiện"
        busy={runningActionKey !== null}
        onConfirm={() => {
          if (!pendingConfirmAction) return;
          const { action, feedbackScope } = pendingConfirmAction;
          setPendingConfirmAction(null);
          void runActionNow(action, feedbackScope);
        }}
        onCancel={() => setPendingConfirmAction(null)}
      />

      {/* Clear Confirmation */}
      <ConfirmDialog
        open={confirmClearOpen}
        title="Xác nhận xóa nhật ký"
        description={
          categoryFilter === "all"
            ? "Bạn có chắc muốn xóa toàn bộ dữ liệu nhật ký hoạt động trong cơ sở dữ liệu?\nHành động này không ảnh hưởng đến video hay danh sách kênh."
            : `Bạn có chắc muốn xóa toàn bộ nhật ký thuộc luồng "${logCategoryMeta(categoryFilter).label}"?`
        }
        confirmLabel="Xóa nhật ký"
        busy={clearing}
        onConfirm={handleConfirmClear}
        onCancel={() => setConfirmClearOpen(false)}
      />
    </div>
  );
}

interface ExportLogsModalProps {
  open: boolean;
  currentFilter: ActivityLogQuery;
  totalMatched: number;
  totalEntries: number;
  onClose: () => void;
}

function ExportLogsModal({
  open,
  currentFilter,
  totalMatched,
  totalEntries,
  onClose,
}: ExportLogsModalProps) {
  const [format, setFormat] = useState<ExportLogFormat>("markdown");
  const [scope, setScope] = useState<ExportLogScope>("filtered");
  const [maskIdentity, setMaskIdentity] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<ExportActivityLogsResult | null>(null);

  useEffect(() => {
    if (open) {
      setError(null);
      setResult(null);
    }
  }, [open]);

  if (!open) return null;

  const formatMeta: {
    id: ExportLogFormat;
    ext: string;
    title: string;
    desc: string;
    icon: typeof FileText;
  }[] = [
    {
      id: "markdown",
      ext: "md",
      title: "Báo cáo chẩn đoán (.md)",
      desc: "Kèm thông tin môi trường, bảng cụm lỗi 24h và chi tiết stderr dễ đọc / lập kế hoạch sửa.",
      icon: FileCode2,
    },
    {
      id: "json",
      ext: "json",
      title: "Dữ liệu cấu trúc (.json)",
      desc: "Đầy đủ trường metadata (sessionId, jobId, exitCode, durationMs) để phân tích tự động.",
      icon: FileJson,
    },
    {
      id: "text",
      ext: "txt",
      title: "Log phẳng (.txt)",
      desc: "Định dạng văn bản thuần từng dòng kèm phần đầu tóm tắt hệ thống.",
      icon: FileText,
    },
  ];

  const handleExport = async () => {
    const ext = formatMeta.find((f) => f.id === format)?.ext ?? "md";
    const today = new Date().toISOString().slice(0, 10);
    setError(null);
    let chosenPath: string | string[] | null;
    try {
      chosenPath = await saveDialog({
        defaultPath: `streamvault-diagnostic-${today}.${ext}`,
        filters: [
          {
            name: `Diagnostic Log (.${ext})`,
            extensions: [ext],
          },
        ],
      });
    } catch (err) {
      setError(formatError(err));
      return;
    }
    if (!chosenPath || Array.isArray(chosenPath)) return;

    setBusy(true);
    try {
      const res = await api.exportActivityLogsToFile({
        filePath: chosenPath,
        format,
        scope,
        filter: scope === "filtered" ? currentFilter : undefined,
        maskIdentity,
      });
      setResult(res);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <ModalPortal>
      <div
        onClick={onClose}
        className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4 sv-backdrop-in"
      >
      <div
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label="Xuất file nhật ký hoạt động"
        className="w-full max-w-lg rounded-[16px] sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl overflow-hidden sv-modal-in"
      >
        <div className="px-5 py-3.5 border-b border-[var(--sv-border)] sv-glass-float flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Download className="w-4 h-4 text-[var(--sv-accent)]" />
            <h2 className="text-sm font-semibold text-[var(--sv-ink)]">
              Xuất file nhật ký chẩn đoán
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng hộp thoại xuất log"
            className="p-1.5 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card-hover)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-4">
          <div className="space-y-2">
            <div className="text-xs font-medium text-[var(--sv-ink-2)]">Định dạng xuất</div>
            <div className="space-y-2">
              {formatMeta.map((item) => {
                const Icon = item.icon;
                const active = format === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => setFormat(item.id)}
                    className={`w-full text-left flex items-start gap-3 p-3 rounded-xl border transition-colors cursor-pointer ${
                      active
                        ? "bg-[var(--sv-accent-soft)] border-teal-500/40"
                        : "sv-glass-float border-[var(--sv-border)] hover:border-white/[0.15]"
                    }`}
                  >
                    <Icon
                      className={`w-4 h-4 mt-0.5 shrink-0 ${
                        active ? "text-[var(--sv-accent)]" : "text-[var(--sv-ink-3)]"
                      }`}
                    />
                    <div className="min-w-0">
                      <div className="text-xs font-semibold text-[var(--sv-ink)]">
                        {item.title}
                      </div>
                      <div className="text-[11px] text-[var(--sv-ink-3)] mt-0.5">
                        {item.desc}
                      </div>
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          <div className="space-y-2">
            <div className="text-xs font-medium text-[var(--sv-ink-2)]">Phạm vi dữ liệu</div>
            <div className="grid grid-cols-2 gap-2">
              <button
                type="button"
                onClick={() => setScope("filtered")}
                className={`p-2.5 rounded-xl border text-left transition-colors cursor-pointer ${
                  scope === "filtered"
                    ? "bg-[var(--sv-accent-soft)] border-teal-500/40 text-[var(--sv-ink)]"
                    : "sv-glass-float border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                }`}
              >
                <div className="text-xs font-semibold">Theo bộ lọc hiện tại</div>
                <div className="text-[11px] font-mono text-[var(--sv-ink-3)] mt-0.5">
                  {totalMatched} dòng khớp
                </div>
              </button>
              <button
                type="button"
                onClick={() => setScope("all")}
                className={`p-2.5 rounded-xl border text-left transition-colors cursor-pointer ${
                  scope === "all"
                    ? "bg-[var(--sv-accent-soft)] border-teal-500/40 text-[var(--sv-ink)]"
                    : "sv-glass-float border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                }`}
              >
                <div className="text-xs font-semibold">Toàn bộ nhật ký</div>
                <div className="text-[11px] font-mono text-[var(--sv-ink-3)] mt-0.5">
                  {totalEntries} dòng (tối đa 7 ngày)
                </div>
              </button>
            </div>
          </div>

          <label className="flex items-start gap-2.5 p-3 rounded-xl sv-glass-float border border-[var(--sv-border)] cursor-pointer">
            <input
              type="checkbox"
              checked={maskIdentity}
              onChange={(e) => setMaskIdentity(e.target.checked)}
              className="mt-0.5 accent-teal-500"
            />
            <div className="min-w-0">
              <div className="text-xs font-medium text-[var(--sv-ink-2)] flex items-center gap-1.5">
                <ShieldAlert className="w-3.5 h-3.5 text-[var(--sv-accent)] shrink-0" />
                <span>Ẩn tên kênh & đường dẫn máy (an toàn khi chia sẻ)</span>
              </div>
              <div className="text-[11px] text-[var(--sv-ink-3)] mt-0.5">
                Mật khẩu proxy, cookie và token luôn được che tự động. Bật thêm tùy chọn này để thay tên kênh thành Channel #1, #2 và che đường dẫn ổ đĩa cá nhân.
              </div>
            </div>
          </label>

          {error && (
            <div className="rounded-xl bg-rose-500/10 border border-rose-500/30 px-3 py-2 text-xs text-[var(--sv-rec)]">
              {error}
            </div>
          )}

          {result && (
            <div className="rounded-xl bg-emerald-500/10 border border-emerald-500/30 p-3 text-xs text-[var(--sv-ok)] space-y-2">
              <div>
                Đã xuất <strong>{result.exportedCount}</strong> dòng ({formatBytes(result.fileSizeBytes)}) ra:
                <div className="font-mono text-[11px] text-emerald-100/90 break-all mt-1">
                  {result.filePath}
                </div>
              </div>
              <button
                type="button"
                onClick={() => void api.openPathInFolder(result.filePath)}
                className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-emerald-500/20 hover:bg-emerald-500/30 text-xs font-medium text-emerald-100 cursor-pointer"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                <span>Mở thư mục chứa file</span>
              </button>
            </div>
          )}

          <div className="flex items-center justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={onClose}
              className="px-3.5 py-2 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] text-xs font-medium text-[var(--sv-ink-2)] cursor-pointer"
            >
              Đóng
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={handleExport}
              className="flex items-center gap-1.5 px-4 py-2 rounded-lg sv-btn-primary disabled:opacity-50 text-xs font-semibold text-white cursor-pointer"
            >
              {busy ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Download className="w-3.5 h-3.5" />
              )}
              <span>Chọn nơi lưu & Xuất</span>
            </button>
          </div>
        </div>
      </div>
    </div>
    </ModalPortal>
  );
}
