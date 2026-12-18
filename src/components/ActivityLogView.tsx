import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  AlertOctagon,
  AlertTriangle,
  Bug,
  Check,
  Copy,
  Download,
  FileCode2,
  FileJson,
  FileText,
  Filter,
  FolderOpen,
  GitBranch,
  Layers,
  Loader2,
  Pause,
  Play,
  RefreshCw,
  ScrollText,
  Search,
  ShieldAlert,
  Trash2,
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
import { formatBytes, formatDateTime, formatError } from "../lib/format";
import { ConfirmDialog } from "./ConfirmDialog";
import type {
  ActivityLogEntry,
  ActivityLogNavigationTarget,
  ActivityLogQuery,
  ActivityLogSummary,
  Channel,
  ExportActivityLogsResult,
  ExportLogFormat,
  ExportLogScope,
  LogCategory,
  LogLevel,
} from "../types";

interface ActivityLogViewProps {
  channels: Channel[];
  navigationTarget: ActivityLogNavigationTarget | null;
  onConsumeNavigationTarget: () => void;
}

type ViewMode = "events" | "clusters";

export function ActivityLogView({
  channels,
  navigationTarget,
  onConsumeNavigationTarget,
}: ActivityLogViewProps) {
  const [viewMode, setViewMode] = useState<ViewMode>("events");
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

  // Debounce keyword search
  useEffect(() => {
    const t = setTimeout(() => setDebouncedSearch(searchText.trim()), 220);
    return () => clearTimeout(t);
  }, [searchText]);

  // Apply external jump target (e.g. from ChannelCard error badge or ExportQueueDrawer failed job)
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

  const loadLogs = useCallback(
    async (queryOverride?: ActivityLogQuery) => {
      setLoading(true);
      setErrorBanner(null);
      try {
        const page = await api.queryActivityLogs(queryOverride ?? currentQuery);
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
        setErrorBanner(formatError(err));
      } finally {
        setLoading(false);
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
        return [...unique, ...prev].slice(0, 500);
      });
      setTotalMatched((prev) => prev + matching.length);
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

  const selectedEntry = useMemo(
    () => entries.find((e) => e.id === selectedEntryId) ?? entries[0] ?? null,
    [entries, selectedEntryId]
  );

  const categoryCountMap = useMemo(() => {
    const map = new Map<LogCategory, { total: number; errors: number; warns: number }>();
    for (const c of summary?.categoryCounts ?? []) {
      map.set(c.category, { total: c.total, errors: c.errors, warns: c.warns });
    }
    return map;
  }, [summary]);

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

  return (
    <div className="flex-1 min-h-0 flex flex-col gap-3.5 overflow-hidden">
      {/* Header & Live Pipeline Strip */}
      <div className="shrink-0 flex flex-col gap-3">
        <div className="flex items-start justify-between gap-3 flex-wrap">
          <div>
            <div className="flex items-center gap-2.5">
              <h1 className="text-xl font-semibold tracking-tight text-zinc-100">
                Nhật ký hoạt động
              </h1>
              {summary && (
                <span
                  className={`inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-[11px] font-medium border ${
                    summary.globalMonitoringPaused
                      ? "bg-amber-500/12 border-amber-500/30 text-amber-300"
                      : "bg-emerald-500/12 border-emerald-500/30 text-emerald-300"
                  }`}
                >
                  <span
                    className={`w-1.5 h-1.5 rounded-full ${
                      summary.globalMonitoringPaused
                        ? "bg-amber-400"
                        : "bg-emerald-400 animate-pulse"
                    }`}
                  />
                  {summary.globalMonitoringPaused ? "Đang tạm dừng quét" : "Hệ thống đang chạy"}
                </span>
              )}
            </div>
            <p className="text-xs text-zinc-400 mt-1">
              Theo dõi toàn bộ luồng xử lý phía sau để truy vết lỗi nhận tín hiệu, ghi hình, đóng gói MP4 và xuất video.
            </p>
          </div>

          <div className="flex items-center gap-2 flex-wrap">
            <button
              type="button"
              onClick={handleToggleDebugMode}
              title="Bật để ghi cả các lần kiểm tra offline bình thường và lệnh FFmpeg/yt-dlp chi tiết"
              className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-xs font-medium transition-colors cursor-pointer ${
                debugMode
                  ? "bg-teal-500/15 border-teal-500/40 text-teal-200"
                  : "bg-white/[0.04] hover:bg-white/[0.08] border-white/[0.08] text-zinc-300"
              }`}
            >
              <Bug className={`w-3.5 h-3.5 ${debugMode ? "text-teal-400" : "text-zinc-400"}`} />
              <span>Debug: {debugMode ? "Bật" : "Tắt"}</span>
            </button>

            <button
              type="button"
              onClick={() => {
                if (livePaused) {
                  setLivePaused(false);
                  if (queuedLiveCount > 0) {
                    void loadLogs();
                  }
                } else {
                  setLivePaused(true);
                }
              }}
              className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-xs font-medium transition-colors cursor-pointer ${
                livePaused
                  ? "bg-amber-500/15 border-amber-500/35 text-amber-200"
                  : "bg-white/[0.04] hover:bg-white/[0.08] border-white/[0.08] text-zinc-300"
              }`}
            >
              {livePaused ? (
                <>
                  <Play className="w-3.5 h-3.5 text-amber-300" />
                  <span>
                    Tiếp tục luồng{queuedLiveCount > 0 ? ` (+${queuedLiveCount})` : ""}
                  </span>
                </>
              ) : (
                <>
                  <Pause className="w-3.5 h-3.5 text-zinc-400" />
                  <span>Tạm giữ màn hình</span>
                </>
              )}
            </button>

            <button
              type="button"
              onClick={() => {
                void loadLogs();
                void refreshSummary();
              }}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.08] border border-white/[0.08] text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
              <span>Làm mới</span>
            </button>

            <button
              type="button"
              onClick={() => setExportModalOpen(true)}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-semibold text-white transition-colors cursor-pointer shadow-[0_0_16px_rgba(20,184,166,0.22)]"
            >
              <Download className="w-3.5 h-3.5" />
              <span>Xuất file log</span>
            </button>

            <button
              type="button"
              onClick={() => void api.openLogsFolder()}
              title="Mở thư mục chứa file streamvault.log & activity_logs.db"
              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.08] border border-white/[0.08] text-xs text-zinc-300 transition-colors cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5 text-zinc-400" />
            </button>

            <button
              type="button"
              onClick={() => setConfirmClearOpen(true)}
              title={
                categoryFilter === "all"
                  ? "Xóa toàn bộ nhật ký"
                  : `Xóa nhật ký luồng ${logCategoryMeta(categoryFilter).label}`
              }
              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/[0.04] hover:bg-rose-500/15 border border-white/[0.08] hover:border-rose-500/35 text-xs text-zinc-400 hover:text-rose-200 transition-colors cursor-pointer"
            >
              <Trash2 className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        {/* Live pipeline counters */}
        {summary && (
          <div className="grid grid-cols-2 sm:grid-cols-5 gap-2">
            <div className="rounded-xl bg-[#0D1017] border border-white/[0.07] px-3 py-2 flex items-center justify-between">
              <span className="text-[11px] text-zinc-400">Đang ghi hình</span>
              <span
                className={`text-xs font-mono font-semibold tabular-nums ${
                  summary.activeRecordings > 0 ? "text-rose-400" : "text-zinc-200"
                }`}
              >
                {summary.activeRecordings} phiên
              </span>
            </div>
            <div className="rounded-xl bg-[#0D1017] border border-white/[0.07] px-3 py-2 flex items-center justify-between">
              <span className="text-[11px] text-zinc-400">Đang tạo MP4</span>
              <span
                className={`text-xs font-mono font-semibold tabular-nums ${
                  summary.finalizingSessions > 0 ? "text-amber-300" : "text-zinc-200"
                }`}
              >
                {summary.finalizingSessions} phiên
              </span>
            </div>
            <div className="rounded-xl bg-[#0D1017] border border-white/[0.07] px-3 py-2 flex items-center justify-between">
              <span className="text-[11px] text-zinc-400">Hàng đợi xuất</span>
              <span
                className={`text-xs font-mono font-semibold tabular-nums ${
                  summary.activeExportJobs > 0 ? "text-teal-300" : "text-zinc-200"
                }`}
              >
                {summary.activeExportJobs} tác vụ
              </span>
            </div>
            <div className="rounded-xl bg-[#0D1017] border border-white/[0.07] px-3 py-2 flex items-center justify-between">
              <span className="text-[11px] text-zinc-400">Cảnh báo (24h)</span>
              <span
                className={`text-xs font-mono font-semibold tabular-nums ${
                  summary.warnCount24h > 0 ? "text-amber-300" : "text-zinc-200"
                }`}
              >
                {summary.warnCount24h}
              </span>
            </div>
            <div className="rounded-xl bg-[#0D1017] border border-white/[0.07] px-3 py-2 flex items-center justify-between">
              <span className="text-[11px] text-zinc-400">Lỗi (24h)</span>
              <span
                className={`text-xs font-mono font-semibold tabular-nums ${
                  summary.errorCount24h > 0 ? "text-rose-400" : "text-emerald-300"
                }`}
              >
                {summary.errorCount24h}
              </span>
            </div>
          </div>
        )}

        {/* Stream Category Tabs */}
        <div className="flex items-center gap-1.5 overflow-x-auto pb-0.5">
          <button
            type="button"
            onClick={() => setCategoryFilter("all")}
            className={`shrink-0 flex items-center gap-2 px-3 py-1.5 rounded-lg text-xs font-medium border transition-colors cursor-pointer ${
              categoryFilter === "all"
                ? "bg-white/[0.09] border-white/[0.15] text-zinc-100"
                : "bg-[#0D1017] border-white/[0.06] text-zinc-400 hover:text-zinc-200 hover:bg-white/[0.04]"
            }`}
          >
            <Layers className="w-3.5 h-3.5 text-teal-400" />
            <span>Tất cả luồng</span>
            {summary && (
              <span className="font-mono text-[11px] text-zinc-400 tabular-nums">
                {summary.totalEntries}
              </span>
            )}
          </button>

          {LOG_CATEGORIES.map((cat) => {
            const counts = categoryCountMap.get(cat.id);
            const active = categoryFilter === cat.id;
            return (
              <button
                key={cat.id}
                type="button"
                onClick={() => setCategoryFilter(cat.id)}
                className={`shrink-0 flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium border transition-colors cursor-pointer ${
                  active
                    ? "bg-white/[0.09] border-white/[0.15] text-zinc-100"
                    : "bg-[#0D1017] border-white/[0.06] text-zinc-400 hover:text-zinc-200 hover:bg-white/[0.04]"
                }`}
              >
                <span className={`w-1.5 h-1.5 rounded-full ${cat.dotClass}`} />
                <span>{cat.label}</span>
                {counts && counts.total > 0 && (
                  <span className="font-mono text-[11px] text-zinc-500 tabular-nums">
                    {counts.total}
                  </span>
                )}
                {counts && counts.errors > 0 && (
                  <span className="px-1.5 py-0.2 rounded-full bg-rose-500/20 border border-rose-500/35 text-[10px] font-mono text-rose-300 tabular-nums">
                    {counts.errors}
                  </span>
                )}
              </button>
            );
          })}
        </div>

        {/* View Mode Toggle + Filter Bar */}
        <div className="flex items-center justify-between gap-2.5 flex-wrap bg-[#0D1017] border border-white/[0.07] rounded-xl p-2.5">
          <div className="flex items-center gap-2 flex-wrap">
            <div className="inline-flex rounded-lg bg-[#090B10] border border-white/[0.07] p-0.5">
              <button
                type="button"
                onClick={() => setViewMode("events")}
                className={`flex items-center gap-1.5 px-2.5 py-1 rounded-md text-xs font-medium transition-colors cursor-pointer ${
                  viewMode === "events"
                    ? "bg-white/[0.09] text-zinc-100"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                <ScrollText className="w-3.5 h-3.5 text-teal-400" />
                <span>Dòng sự kiện</span>
              </button>
              <button
                type="button"
                onClick={() => setViewMode("clusters")}
                className={`flex items-center gap-1.5 px-2.5 py-1 rounded-md text-xs font-medium transition-colors cursor-pointer ${
                  viewMode === "clusters"
                    ? "bg-white/[0.09] text-zinc-100"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                <AlertOctagon className="w-3.5 h-3.5 text-rose-400" />
                <span>Tổng hợp sự cố</span>
                {summary && summary.issueClusters.length > 0 && (
                  <span className="px-1.5 rounded bg-rose-500/20 text-rose-300 text-[10px] font-mono tabular-nums">
                    {summary.issueClusters.length}
                  </span>
                )}
              </button>
            </div>

            {viewMode === "events" && (
              <>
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
                      className={`px-2.5 py-1 rounded-md text-[11px] font-medium border transition-colors cursor-pointer ${
                        levelFilter === lvl.id
                          ? lvl.id === "error"
                            ? "bg-rose-500/20 border-rose-500/40 text-rose-200"
                            : lvl.id === "warn"
                            ? "bg-amber-500/20 border-amber-500/40 text-amber-200"
                            : "bg-teal-500/15 border-teal-500/35 text-teal-200"
                          : "bg-transparent border-white/[0.06] text-zinc-400 hover:text-zinc-200"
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
                  className="bg-[#090B10] border border-white/[0.09] rounded-lg px-2.5 py-1 text-xs text-zinc-200 focus:outline-none focus:border-teal-500/50"
                >
                  <option value="all">Tất cả kênh ({channels.length})</option>
                  {channels.map((ch) => (
                    <option key={ch.id} value={ch.id}>
                      {ch.displayName} ({ch.platform})
                    </option>
                  ))}
                </select>
              </>
            )}
          </div>

          {viewMode === "events" && (
            <div className="flex items-center gap-2 flex-1 min-w-[220px] max-w-sm">
              <div className="relative flex-1">
                <Search className="w-3.5 h-3.5 text-zinc-500 absolute left-2.5 top-1/2 -translate-y-1/2" />
                <input
                  type="text"
                  value={searchText}
                  onChange={(e) => setSearchText(e.target.value)}
                  placeholder="Tìm mã lỗi, stderr, lệnh FFmpeg, tên kênh..."
                  className="w-full bg-[#090B10] border border-white/[0.09] rounded-lg pl-8 pr-7 py-1.5 text-xs text-zinc-200 placeholder:text-zinc-500 focus:outline-none focus:border-teal-500/50"
                />
                {searchText && (
                  <button
                    type="button"
                    onClick={() => setSearchText("")}
                    aria-label="Xóa tìm kiếm"
                    className="absolute right-2 top-1/2 -translate-y-1/2 text-zinc-500 hover:text-zinc-200 cursor-pointer"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                )}
              </div>
              <span className="text-[11px] font-mono text-zinc-500 tabular-nums shrink-0">
                {totalMatched} dòng
              </span>
            </div>
          )}
        </div>

        {/* Active trace / errorCode pill */}
        {hasTraceFilter && (
          <div className="flex items-center gap-2 flex-wrap px-3 py-1.5 rounded-lg bg-teal-500/10 border border-teal-500/25 text-xs text-teal-200">
            <Filter className="w-3.5 h-3.5 text-teal-400" />
            <span>Đang lọc truy vết:</span>
            {traceFilter.sessionId && (
              <span className="font-mono bg-black/30 px-2 py-0.5 rounded">
                session={traceFilter.sessionId.slice(0, 12)}…
              </span>
            )}
            {traceFilter.jobId && (
              <span className="font-mono bg-black/30 px-2 py-0.5 rounded">
                job={traceFilter.jobId.slice(0, 12)}…
              </span>
            )}
            {traceFilter.errorCode && (
              <span className="font-mono bg-black/30 px-2 py-0.5 rounded">
                code={traceFilter.errorCode}
              </span>
            )}
            <button
              type="button"
              onClick={resetAllFilters}
              className="ml-auto flex items-center gap-1 text-[11px] text-teal-300 hover:text-white cursor-pointer"
            >
              <X className="w-3.5 h-3.5" />
              <span>Bỏ lọc</span>
            </button>
          </div>
        )}

        {errorBanner && (
          <div className="rounded-xl bg-rose-500/10 border border-rose-500/30 px-3.5 py-2 text-xs text-rose-200 flex items-center justify-between gap-2">
            <span>{errorBanner}</span>
            <button
              type="button"
              onClick={() => setErrorBanner(null)}
              className="text-rose-300 hover:text-white cursor-pointer"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        )}
      </div>

      {/* Main Content Area */}
      {viewMode === "events" ? (
        <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-12 gap-3 overflow-hidden">
          {/* Left Event Stream */}
          <div className="lg:col-span-7 min-h-0 flex flex-col rounded-2xl bg-[#0D1017] border border-white/[0.07] overflow-hidden">
            <div className="flex-1 overflow-y-auto divide-y divide-white/[0.04]">
              {loading && entries.length === 0 ? (
                <div className="h-48 flex items-center justify-center gap-2 text-xs text-zinc-400">
                  <Loader2 className="w-4 h-4 animate-spin text-teal-400" />
                  <span>Đang tải nhật ký hoạt động...</span>
                </div>
              ) : entries.length === 0 ? (
                <div className="h-60 flex flex-col items-center justify-center gap-2 px-6 text-center">
                  <Activity className="w-7 h-7 text-zinc-600" />
                  <div className="text-sm font-medium text-zinc-300">
                    Chưa có sự kiện nào khớp bộ lọc
                  </div>
                  <p className="text-xs text-zinc-500 max-w-sm">
                    Hệ thống tự ẩn các lượt quét offline lặp lại để đỡ rối mắt. Bật{" "}
                    <span className="text-zinc-300">Debug</span> nếu muốn xem từng nhịp kiểm tra kênh.
                  </p>
                </div>
              ) : (
                entries.map((entry) => {
                  const cat = logCategoryMeta(entry.category);
                  const lvl = logLevelMeta(entry.level);
                  const selected = selectedEntry?.id === entry.id;
                  const durLabel = formatLogDurationMs(entry.durationMs);
                  return (
                    <button
                      key={entry.id}
                      type="button"
                      onClick={() => setSelectedEntryId(entry.id)}
                      className={`w-full text-left px-3.5 py-2.5 transition-colors cursor-pointer ${
                        lvl.rowBorderClass
                      } ${
                        selected
                          ? "bg-teal-500/[0.09]"
                          : "hover:bg-white/[0.03]"
                      }`}
                    >
                      <div className="flex items-center gap-2 flex-wrap">
                        <span className="text-[11px] font-mono tabular-nums text-zinc-500">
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
                        <span className="text-[11px] font-mono text-zinc-400">
                          {entry.stage}
                        </span>
                        {entry.channelName && (
                          <span className="px-1.5 py-0.2 rounded bg-white/[0.05] text-[11px] text-zinc-200 truncate max-w-[160px]">
                            {entry.channelName}
                          </span>
                        )}
                        {entry.errorCode && (
                          <span className="px-1.5 py-0.2 rounded bg-rose-500/15 border border-rose-500/30 text-[10px] font-mono text-rose-300">
                            {entry.errorCode}
                          </span>
                        )}
                        {durLabel && (
                          <span className="ml-auto text-[10px] font-mono text-zinc-500 tabular-nums">
                            {durLabel}
                          </span>
                        )}
                      </div>
                      <div className="mt-1 text-xs text-zinc-200 line-clamp-2 break-words">
                        {entry.summary}
                      </div>
                    </button>
                  );
                })
              )}
            </div>

            {hasMore && (
              <div className="shrink-0 p-2.5 border-t border-white/[0.06] bg-[#090B10] flex justify-center">
                <button
                  type="button"
                  disabled={loadingMore}
                  onClick={handleLoadMore}
                  className="flex items-center gap-1.5 px-4 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs font-medium text-zinc-200 disabled:opacity-50 cursor-pointer"
                >
                  {loadingMore && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                  <span>Tải thêm nhật ký cũ hơn</span>
                </button>
              </div>
            )}
          </div>

          {/* Right Detail Inspector */}
          <div className="lg:col-span-5 min-h-0 flex flex-col rounded-2xl bg-[#0D1017] border border-white/[0.07] overflow-hidden">
            {selectedEntry ? (
              <div className="flex-1 overflow-y-auto p-4 space-y-4">
                <div className="flex items-start justify-between gap-2">
                  <div className="space-y-1 min-w-0">
                    <div className="flex items-center gap-2 flex-wrap">
                      <span
                        className={`px-2 py-0.5 rounded text-[11px] font-mono font-semibold border ${
                          logLevelMeta(selectedEntry.level).badgeClass
                        }`}
                      >
                        {logLevelMeta(selectedEntry.level).label}
                      </span>
                      <span
                        className={`px-2 py-0.5 rounded text-[11px] font-medium border ${
                          logCategoryMeta(selectedEntry.category).badgeClass
                        }`}
                      >
                        {logCategoryMeta(selectedEntry.category).label}
                      </span>
                      <span className="text-xs font-mono text-zinc-400">
                        #{selectedEntry.id}
                      </span>
                    </div>
                    <div className="text-xs font-mono text-zinc-400">
                      {formatDateTime(selectedEntry.ts)} ({formatLogTimePrecise(selectedEntry.ts)})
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
                    className="shrink-0 flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-[11px] text-zinc-200 cursor-pointer"
                  >
                    {copiedId === `entry-${selectedEntry.id}` ? (
                      <>
                        <Check className="w-3.5 h-3.5 text-emerald-400" />
                        <span>Đã chép</span>
                      </>
                    ) : (
                      <>
                        <Copy className="w-3.5 h-3.5 text-zinc-400" />
                        <span>Copy .md</span>
                      </>
                    )}
                  </button>
                </div>

                <div className="rounded-xl bg-[#090B10] border border-white/[0.06] p-3 text-xs text-zinc-100 leading-relaxed break-words">
                  {selectedEntry.summary}
                </div>

                {/* Metadata Grid */}
                <div className="grid grid-cols-2 gap-2 text-xs">
                  <div className="rounded-lg bg-white/[0.03] border border-white/[0.05] p-2.5">
                    <div className="text-[10px] uppercase tracking-wider text-zinc-500">
                      Giai đoạn (Stage)
                    </div>
                    <div className="font-mono text-zinc-200 mt-0.5 break-all">
                      {selectedEntry.stage}
                    </div>
                  </div>
                  <div className="rounded-lg bg-white/[0.03] border border-white/[0.05] p-2.5">
                    <div className="text-[10px] uppercase tracking-wider text-zinc-500">
                      Kênh / Nền tảng
                    </div>
                    <div className="text-zinc-200 mt-0.5 truncate">
                      {selectedEntry.channelName
                        ? `${selectedEntry.channelName}${
                            selectedEntry.platform ? ` (${selectedEntry.platform})` : ""
                          }`
                        : "Hệ thống chung"}
                    </div>
                  </div>
                  {(selectedEntry.errorCode || selectedEntry.exitCode !== null) && (
                    <div className="rounded-lg bg-rose-500/[0.07] border border-rose-500/20 p-2.5">
                      <div className="text-[10px] uppercase tracking-wider text-rose-300/80">
                        Mã lỗi / Exit code
                      </div>
                      <div className="font-mono text-rose-200 mt-0.5">
                        {selectedEntry.errorCode ?? "—"}
                        {selectedEntry.exitCode !== null
                          ? ` (exit ${selectedEntry.exitCode})`
                          : ""}
                      </div>
                    </div>
                  )}
                  {selectedEntry.durationMs !== null && (
                    <div className="rounded-lg bg-white/[0.03] border border-white/[0.05] p-2.5">
                      <div className="text-[10px] uppercase tracking-wider text-zinc-500">
                        Thời gian xử lý
                      </div>
                      <div className="font-mono text-zinc-200 mt-0.5">
                        {formatLogDurationMs(selectedEntry.durationMs)} ({selectedEntry.durationMs}ms)
                      </div>
                    </div>
                  )}
                </div>

                {/* Trace & Quick Filter Actions */}
                {(selectedEntry.sessionId ||
                  selectedEntry.jobId ||
                  selectedEntry.channelId) && (
                  <div className="flex items-center gap-2 flex-wrap">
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
                        className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-500/15 hover:bg-teal-500/25 border border-teal-500/35 text-xs font-medium text-teal-200 cursor-pointer"
                      >
                        <GitBranch className="w-3.5 h-3.5 text-teal-400" />
                        <span>Xem toàn bộ chuỗi phiên này</span>
                      </button>
                    )}
                    {selectedEntry.channelId && (
                      <button
                        type="button"
                        onClick={() => setChannelFilter(selectedEntry.channelId!)}
                        className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs text-zinc-200 cursor-pointer"
                      >
                        <Filter className="w-3.5 h-3.5 text-zinc-400" />
                        <span>Lọc theo kênh này</span>
                      </button>
                    )}
                  </div>
                )}

                {selectedEntry.command && (
                  <div className="space-y-1.5">
                    <div className="flex items-center justify-between">
                      <span className="text-[11px] font-medium text-zinc-400">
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
                        className="text-[11px] text-teal-400 hover:text-teal-300 cursor-pointer"
                      >
                        {copiedId === `cmd-${selectedEntry.id}` ? "Đã chép" : "Copy lệnh"}
                      </button>
                    </div>
                    <pre className="rounded-xl bg-[#090B10] border border-white/[0.07] p-3 text-[11px] font-mono text-zinc-300 whitespace-pre-wrap break-all max-h-36 overflow-y-auto">
                      {selectedEntry.command}
                    </pre>
                  </div>
                )}

                {selectedEntry.details && (
                  <div className="space-y-1.5">
                    <div className="flex items-center justify-between">
                      <span className="text-[11px] font-medium text-zinc-400">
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
                        className="text-[11px] text-teal-400 hover:text-teal-300 cursor-pointer"
                      >
                        {copiedId === `det-${selectedEntry.id}` ? "Đã chép" : "Copy stderr"}
                      </button>
                    </div>
                    <pre className="rounded-xl bg-[#090B10] border border-white/[0.07] p-3 text-[11px] font-mono text-rose-200/90 whitespace-pre-wrap break-all max-h-64 overflow-y-auto">
                      {selectedEntry.details}
                    </pre>
                  </div>
                )}
              </div>
            ) : (
              <div className="flex-1 flex flex-col items-center justify-center p-6 text-center text-xs text-zinc-500">
                Chọn một dòng nhật ký bên trái để xem chi tiết lệnh chạy, stderr và truy vết theo phiên.
              </div>
            )}
          </div>
        </div>
      ) : (
        /* Grouped Issue Clusters View */
        <div className="flex-1 min-h-0 overflow-y-auto space-y-2.5 pr-1">
          {!summary || summary.issueClusters.length === 0 ? (
            <div className="h-64 rounded-2xl bg-[#0D1017] border border-white/[0.07] flex flex-col items-center justify-center gap-2 text-center px-6">
              <AlertTriangle className="w-7 h-7 text-emerald-400/70" />
              <div className="text-sm font-medium text-zinc-200">
                Không có cụm lỗi hay cảnh báo nào trong 24h gần nhất
              </div>
              <p className="text-xs text-zinc-500">
                Khi có sự cố ở bất kỳ luồng nào, hệ thống sẽ tự gom nhóm theo mã lỗi và giai đoạn tại đây để bạn lên kế hoạch sửa chữa.
              </p>
            </div>
          ) : (
            summary.issueClusters
              .filter(
                (cl) => categoryFilter === "all" || cl.category === categoryFilter
              )
              .map((cl) => {
                const cat = logCategoryMeta(cl.category);
                const copyKey = `cl-${cl.category}-${cl.stage}-${cl.errorCode}`;
                return (
                  <div
                    key={copyKey}
                    className="rounded-2xl bg-[#0D1017] border border-white/[0.07] p-4 space-y-3"
                  >
                    <div className="flex items-start justify-between gap-3 flex-wrap">
                      <div className="space-y-1">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span
                            className={`px-2 py-0.5 rounded text-[11px] font-medium border ${cat.badgeClass}`}
                          >
                            {cat.label}
                          </span>
                          <span className="px-2 py-0.5 rounded bg-rose-500/15 border border-rose-500/35 text-[11px] font-mono font-semibold text-rose-200">
                            {cl.errorCode}
                          </span>
                          <span className="text-xs font-mono text-zinc-400">
                            {cl.stage}
                          </span>
                        </div>
                        <div className="text-xs text-zinc-200 pt-1">
                          {cl.sampleSummary}
                        </div>
                      </div>

                      <div className="text-right shrink-0">
                        <div className="text-sm font-mono font-bold text-rose-300 tabular-nums">
                          {cl.count} lần
                        </div>
                        <div className="text-[11px] text-zinc-500">
                          Gần nhất: {formatDateTime(cl.latestTs)}
                        </div>
                      </div>
                    </div>

                    {cl.affectedChannels.length > 0 && (
                      <div className="flex items-center gap-1.5 flex-wrap text-[11px]">
                        <span className="text-zinc-500">Kênh ảnh hưởng:</span>
                        {cl.affectedChannels.map((ch) => (
                          <span
                            key={ch}
                            className="px-2 py-0.5 rounded-md bg-white/[0.05] text-zinc-300"
                          >
                            {ch}
                          </span>
                        ))}
                      </div>
                    )}

                    <div className="flex items-center gap-2 flex-wrap pt-1">
                      <button
                        type="button"
                        onClick={() => {
                          setCategoryFilter(cl.category);
                          setLevelFilter("all");
                          setTraceFilter({
                            sessionId: null,
                            jobId: null,
                            errorCode: cl.errorCode,
                          });
                          setViewMode("events");
                        }}
                        className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-xs font-medium text-zinc-100 cursor-pointer"
                      >
                        <Search className="w-3.5 h-3.5 text-teal-400" />
                        <span>Xem các dòng lỗi này</span>
                      </button>

                      {(cl.sampleSessionId || cl.sampleJobId) && (
                        <button
                          type="button"
                          onClick={() =>
                            handleOpenTrace(
                              cl.sampleSessionId,
                              cl.sampleJobId,
                              `Chuỗi phiên lỗi ${cl.errorCode}`
                            )
                          }
                          className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-500/15 hover:bg-teal-500/25 border border-teal-500/35 text-xs font-medium text-teal-200 cursor-pointer"
                        >
                          <GitBranch className="w-3.5 h-3.5 text-teal-400" />
                          <span>Soi phiên lỗi gần nhất</span>
                        </button>
                      )}

                      <button
                        type="button"
                        onClick={() =>
                          handleCopyText(copyKey, formatIssueClusterMarkdown(cl))
                        }
                        className="ml-auto flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-white/[0.04] hover:bg-white/[0.08] border border-white/[0.07] text-[11px] text-zinc-300 cursor-pointer"
                      >
                        {copiedId === copyKey ? (
                          <>
                            <Check className="w-3.5 h-3.5 text-emerald-400" />
                            <span>Đã chép</span>
                          </>
                        ) : (
                          <>
                            <Copy className="w-3.5 h-3.5 text-zinc-400" />
                            <span>Copy tóm tắt</span>
                          </>
                        )}
                      </button>
                    </div>
                  </div>
                );
              })
          )}
        </div>
      )}

      {/* Session / Job Trace Modal */}
      {traceModalMeta && (
        <div
          onClick={() => setTraceModalMeta(null)}
          className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            role="dialog"
            aria-modal="true"
            aria-label={traceModalMeta.title}
            className="w-full max-w-3xl max-h-[82vh] rounded-2xl bg-[#111520] border border-white/[0.12] shadow-2xl flex flex-col overflow-hidden"
          >
            <div className="px-5 py-3.5 border-b border-white/[0.07] bg-[#0D1017] flex items-center justify-between gap-3">
              <div className="flex items-center gap-2.5 min-w-0">
                <GitBranch className="w-4 h-4 text-teal-400 shrink-0" />
                <div className="min-w-0">
                  <h2 className="text-sm font-semibold text-zinc-100 truncate">
                    {traceModalMeta.title}
                  </h2>
                  <div className="text-[11px] font-mono text-zinc-400 truncate">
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
                className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.07] cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="flex-1 overflow-y-auto p-4 space-y-3">
              {traceLoading ? (
                <div className="h-36 flex items-center justify-center gap-2 text-xs text-zinc-400">
                  <Loader2 className="w-4 h-4 animate-spin text-teal-400" />
                  <span>Đang dựng lại toàn bộ chuỗi xử lý...</span>
                </div>
              ) : !traceEntries || traceEntries.length === 0 ? (
                <div className="text-center text-xs text-zinc-500 py-10">
                  Không tìm thấy thêm sự kiện nào thuộc phiên này.
                </div>
              ) : (
                traceEntries.map((item, idx) => {
                  const cat = logCategoryMeta(item.category);
                  const lvl = logLevelMeta(item.level);
                  return (
                    <div
                      key={item.id}
                      className="rounded-xl bg-[#0D1017] border border-white/[0.07] p-3 space-y-2"
                    >
                      <div className="flex items-center gap-2 flex-wrap">
                        <span className="text-[11px] font-mono text-zinc-500">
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
                        <span className="text-[11px] font-mono text-zinc-300">
                          {item.stage}
                        </span>
                        {item.errorCode && (
                          <span className="px-1.5 py-0.2 rounded bg-rose-500/15 border border-rose-500/30 text-[10px] font-mono text-rose-300">
                            {item.errorCode}
                          </span>
                        )}
                      </div>
                      <div className="text-xs text-zinc-100">{item.summary}</div>
                      {item.command && (
                        <pre className="rounded-lg bg-[#090B10] border border-white/[0.06] p-2 text-[11px] font-mono text-zinc-300 whitespace-pre-wrap break-all">
                          {item.command}
                        </pre>
                      )}
                      {item.details && (
                        <pre className="rounded-lg bg-[#090B10] border border-white/[0.06] p-2 text-[11px] font-mono text-rose-200/90 whitespace-pre-wrap break-all max-h-40 overflow-y-auto">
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
      )}

      {/* Export Logs Modal */}
      <ExportLogsModal
        open={exportModalOpen}
        currentFilter={currentQuery}
        totalMatched={totalMatched}
        totalEntries={summary?.totalEntries ?? entries.length}
        onClose={() => setExportModalOpen(false)}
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
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label="Xuất file nhật ký hoạt động"
        className="w-full max-w-lg rounded-2xl bg-[#111520] border border-white/[0.12] shadow-2xl overflow-hidden"
      >
        <div className="px-5 py-3.5 border-b border-white/[0.07] bg-[#0D1017] flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Download className="w-4 h-4 text-teal-400" />
            <h2 className="text-sm font-semibold text-zinc-100">
              Xuất file nhật ký chẩn đoán
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng hộp thoại xuất log"
            className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.07] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-4">
          <div className="space-y-2">
            <div className="text-xs font-medium text-zinc-300">Định dạng xuất</div>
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
                        ? "bg-teal-500/12 border-teal-500/40"
                        : "bg-[#0D1017] border-white/[0.07] hover:border-white/[0.15]"
                    }`}
                  >
                    <Icon
                      className={`w-4 h-4 mt-0.5 shrink-0 ${
                        active ? "text-teal-400" : "text-zinc-400"
                      }`}
                    />
                    <div className="min-w-0">
                      <div className="text-xs font-semibold text-zinc-100">
                        {item.title}
                      </div>
                      <div className="text-[11px] text-zinc-400 mt-0.5">
                        {item.desc}
                      </div>
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          <div className="space-y-2">
            <div className="text-xs font-medium text-zinc-300">Phạm vi dữ liệu</div>
            <div className="grid grid-cols-2 gap-2">
              <button
                type="button"
                onClick={() => setScope("filtered")}
                className={`p-2.5 rounded-xl border text-left transition-colors cursor-pointer ${
                  scope === "filtered"
                    ? "bg-teal-500/12 border-teal-500/40 text-zinc-100"
                    : "bg-[#0D1017] border-white/[0.07] text-zinc-400 hover:text-zinc-200"
                }`}
              >
                <div className="text-xs font-semibold">Theo bộ lọc hiện tại</div>
                <div className="text-[11px] font-mono text-zinc-400 mt-0.5">
                  {totalMatched} dòng khớp
                </div>
              </button>
              <button
                type="button"
                onClick={() => setScope("all")}
                className={`p-2.5 rounded-xl border text-left transition-colors cursor-pointer ${
                  scope === "all"
                    ? "bg-teal-500/12 border-teal-500/40 text-zinc-100"
                    : "bg-[#0D1017] border-white/[0.07] text-zinc-400 hover:text-zinc-200"
                }`}
              >
                <div className="text-xs font-semibold">Toàn bộ nhật ký</div>
                <div className="text-[11px] font-mono text-zinc-400 mt-0.5">
                  {totalEntries} dòng (tối đa 7 ngày)
                </div>
              </button>
            </div>
          </div>

          <label className="flex items-start gap-2.5 p-3 rounded-xl bg-[#0D1017] border border-white/[0.07] cursor-pointer">
            <input
              type="checkbox"
              checked={maskIdentity}
              onChange={(e) => setMaskIdentity(e.target.checked)}
              className="mt-0.5 accent-teal-500"
            />
            <div className="min-w-0">
              <div className="text-xs font-medium text-zinc-200 flex items-center gap-1.5">
                <ShieldAlert className="w-3.5 h-3.5 text-teal-400 shrink-0" />
                <span>Ẩn tên kênh & đường dẫn máy (an toàn khi chia sẻ)</span>
              </div>
              <div className="text-[11px] text-zinc-400 mt-0.5">
                Mật khẩu proxy, cookie và token luôn được che tự động. Bật thêm tùy chọn này để thay tên kênh thành Channel #1, #2 và che đường dẫn ổ đĩa cá nhân.
              </div>
            </div>
          </label>

          {error && (
            <div className="rounded-xl bg-rose-500/10 border border-rose-500/30 px-3 py-2 text-xs text-rose-200">
              {error}
            </div>
          )}

          {result && (
            <div className="rounded-xl bg-emerald-500/10 border border-emerald-500/30 p-3 text-xs text-emerald-200 space-y-2">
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
              className="px-3.5 py-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] text-xs font-medium text-zinc-300 cursor-pointer"
            >
              Đóng
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={handleExport}
              className="flex items-center gap-1.5 px-4 py-2 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:opacity-50 text-xs font-semibold text-white cursor-pointer"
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
  );
}
