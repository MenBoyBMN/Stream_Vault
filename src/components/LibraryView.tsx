import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import {
  Check,
  CheckSquare,
  ChevronDown,
  Clock,
  Cloud,
  Download,
  Film,
  FolderOpen,
  HardDrive,
  Layers,
  Loader2,
  Pin,
  PinOff,
  Play,
  RefreshCw,
  Scissors,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { useDateGroupCollapse } from "../hooks/useDateGroupCollapse";
import { api } from "../lib/api";
import { groupByRecordingDate } from "../lib/dateGroups";
import {
  formatBytes,
  formatDateTime,
  formatDuration,
  platformMeta,
} from "../lib/format";
import {
  DEFAULT_MEDIA_ASPECT,
  aspectRatioNumber,
  formatMediaAspect,
  parseResolutionAspect,
} from "../lib/mediaAspect";
import { ConfirmDialog } from "./ConfirmDialog";
import { ModalPortal } from "./ui/ModalPortal";
import { DateGroupSection, DateGroupToggleAllButton } from "./DateGroupSection";
import { VideoThumbnail } from "./VideoThumbnail";
import type {
  CloudUploadJob,
  EditorExportQueueJob,
  Platform,
  RecordingEntry,
  VodDownloadJob,
} from "../types";

type SourceFilter = "all" | "pinned" | "recorded" | "edited" | "external";

interface RecordingExportLock {
  status: "running" | "queued";
  percent: number;
  jobCount: number;
  outputNames: string[];
  tooltip: string;
}

function normalizePathKey(raw: string): string {
  const trimmed = raw.trim();
  let normalized = trimmed;
  if (normalized.startsWith("\\\\?\\UNC\\")) {
    normalized = "\\\\" + normalized.slice(8);
  } else if (normalized.startsWith("\\\\?\\")) {
    normalized = normalized.slice(4);
  }
  normalized = normalized.replace(/\//g, "\\").toLowerCase().replace(/\\+$/, "");
  if (normalized.length === 2 && normalized[1] === ":") {
    return normalized + "\\";
  }
  return normalized;
}

function QuickMergeGroupMenu({
  groups,
  onSelect,
}: {
  groups: RecordingEntry[][];
  onSelect: (parts: RecordingEntry[]) => void;
}) {
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  if (groups.length === 0) return null;

  if (groups.length === 1) {
    const only = groups[0];
    return (
      <button
        type="button"
        onClick={() => onSelect(only)}
        title={`Ghép nhanh ${only.length} phần của ${only[0].channelName}`}
        className="sv-btn h-[22px] px-2 text-[10.5px] whitespace-nowrap"
      >
        <Layers className="w-3 h-3 shrink-0" />
        <span>Ghép ({only.length}p)</span>
      </button>
    );
  }

  const normalizedSearch = search.trim().toLowerCase();
  const visibleGroups = normalizedSearch
    ? groups.filter((parts) =>
        parts[0].channelName.toLowerCase().includes(normalizedSearch)
      )
    : groups;

  return (
    <div ref={containerRef} className="relative">
      <button
        type="button"
        aria-expanded={open}
        aria-haspopup="menu"
        onClick={() => {
          setOpen((v) => !v);
          setSearch("");
        }}
        title={`${groups.length} nhóm video nhiều phần có thể ghép nhanh`}
        className={`inline-flex items-center gap-1 h-[22px] px-2 rounded-md border text-[10.5px] font-medium transition-colors cursor-pointer whitespace-nowrap ${
          open
            ? "border-[var(--sv-accent)] bg-[var(--sv-glass-pill)] text-[var(--sv-ink)] font-semibold"
            : "border-[var(--sv-border)] bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] text-[var(--sv-ink-2)] hover:text-[var(--sv-ink)]"
        }`}
      >
        <Layers className="w-3 h-3 shrink-0" />
        <span>Ghép nhanh ({groups.length})</span>
        <ChevronDown
          className={`w-3 h-3 shrink-0 transition-transform duration-150 ${
            open ? "rotate-180" : ""
          }`}
        />
      </button>

      {open && (
        <div
          role="menu"
          className="absolute right-0 top-full mt-1.5 z-40 w-[300px] max-w-[calc(100vw-2rem)] rounded-xl sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl overflow-hidden"
        >
          <div className="px-2.5 py-2 border-b border-[var(--sv-border)] flex items-center justify-between gap-2">
            <span className="text-[11px] font-semibold text-[var(--sv-ink-2)]">
              Chọn nhóm để ghép nhanh
            </span>
            <span className="text-[10px] font-num tabular-nums text-[var(--sv-ink-3)]">
              {groups.length} nhóm
            </span>
          </div>

          {groups.length > 5 && (
            <div className="p-2 border-b border-[var(--sv-border)]">
              <div className="relative">
                <Search className="w-3 h-3 text-[var(--sv-ink-3)] absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
                <input
                  type="text"
                  autoFocus
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  placeholder="Tìm kênh cần ghép..."
                  className="sv-input w-full h-7 pl-7 pr-2 rounded-md text-[11px]"
                />
              </div>
            </div>
          )}

          <div className="max-h-60 overflow-y-auto py-1">
            {visibleGroups.length === 0 ? (
              <div className="px-3 py-4 text-center text-[11px] text-[var(--sv-ink-3)]">
                Không tìm thấy kênh phù hợp
              </div>
            ) : (
              visibleGroups.map((parts, gIdx) => {
                const totalBytes = parts.reduce(
                  (acc, p) => acc + (p.fileSizeBytes || 0),
                  0
                );
                return (
                  <button
                    key={`${parts[0].channelId}-${parts[0].id}-${gIdx}`}
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setOpen(false);
                      setSearch("");
                      onSelect(parts);
                    }}
                    className="w-full px-2.5 py-1.5 flex items-center justify-between gap-2 text-left hover:bg-[var(--sv-accent-soft)] transition-colors cursor-pointer group/qmi"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="text-[11.5px] font-medium text-[var(--sv-ink)] truncate group-hover/qmi:text-[var(--sv-accent)]">
                        {parts[0].channelName}
                      </div>
                      <div className="text-[10px] font-num tabular-nums text-[var(--sv-ink-3)]">
                        {formatBytes(totalBytes)}
                      </div>
                    </div>
                    <span className="shrink-0 inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-num tabular-nums font-medium bg-[var(--sv-glass-card)] border border-[var(--sv-border)] text-[var(--sv-ink-2)] group-hover/qmi:border-[var(--sv-accent-line)] group-hover/qmi:text-[var(--sv-accent)]">
                      {parts.length} phần
                    </span>
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}

interface LibraryViewProps {
  recordings: RecordingEntry[];
  previewPort: number;
  saveDir: string;
  discreetMode: boolean;
  appLocked?: boolean;
  exportQueue?: EditorExportQueueJob[];
  cloudUploadQueue?: CloudUploadJob[];
  vodDownloadQueue?: VodDownloadJob[];
  onRefresh: () => Promise<void> | void;
  onOpenFolder: (id: string) => void;
  onEdit: (entry: RecordingEntry) => void;
  onTogglePin?: (entry: RecordingEntry, pinned: boolean) => Promise<void> | void;
  onUploadToDrive?: (entry: RecordingEntry) => void;
  onBulkUploadToDrive?: (entries: RecordingEntry[]) => void;
  onOpenCloudQueue?: () => void;
  onOpenQuickMerge?: (entries: RecordingEntry[]) => void;
  onOpenVodDownloader?: () => void;
  onDelete: (entry: RecordingEntry, deleteFile: boolean) => void;
  onBulkDelete?: (entries: RecordingEntry[], deleteFile: boolean) => Promise<void> | void;
}

export function LibraryView({
  recordings,
  previewPort,
  saveDir,
  discreetMode,
  appLocked = false,
  exportQueue = [],
  cloudUploadQueue = [],
  vodDownloadQueue = [],
  onRefresh,
  onOpenFolder,
  onEdit,
  onTogglePin,
  onUploadToDrive,
  onBulkUploadToDrive,
  onOpenCloudQueue,
  onOpenQuickMerge,
  onOpenVodDownloader,
  onDelete,
  onBulkDelete,
}: LibraryViewProps) {
  const [query, setQuery] = useState("");
  const [platformFilter, setPlatformFilter] = useState<Platform | "all">("all");
  const [sourceFilter, setSourceFilter] = useState<SourceFilter>("all");
  const [refreshing, setRefreshing] = useState(false);
  const [playingEntry, setPlayingEntry] = useState<RecordingEntry | null>(null);
  const [playbackError, setPlaybackError] = useState(false);
  const [playbackAspect, setPlaybackAspect] = useState<string>(DEFAULT_MEDIA_ASPECT);
  const [selectionMode, setSelectionMode] = useState(false);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [bulkConfirmOpen, setBulkConfirmOpen] = useState(false);
  const [bulkBusy, setBulkBusy] = useState(false);
  const playerTitleId = useId();

  useEffect(() => {
    setPlaybackError(false);
    setPlaybackAspect(
      parseResolutionAspect(playingEntry?.resolution) ?? DEFAULT_MEDIA_ASPECT
    );
  }, [playingEntry?.id, playingEntry?.resolution]);

  const exportLocksByPath = useMemo(() => {
    const map = new Map<string, RecordingExportLock>();
    for (const job of exportQueue) {
      if (job.status !== "running" && job.status !== "queued") continue;
      const seenInJob = new Set<string>();
      for (const rawPath of job.sourcePaths ?? []) {
        const key = normalizePathKey(rawPath);
        if (!key || seenInJob.has(key)) continue;
        seenInJob.add(key);

        const existing = map.get(key);
        if (!existing) {
          const pct = Math.max(0, Math.min(100, Math.round(job.percent || 0)));
          map.set(key, {
            status: job.status,
            percent: pct,
            jobCount: 1,
            outputNames: [job.outputFileName],
            tooltip: "",
          });
        } else {
          existing.jobCount += 1;
          if (!existing.outputNames.includes(job.outputFileName)) {
            existing.outputNames.push(job.outputFileName);
          }
          if (job.status === "running") {
            existing.status = "running";
            existing.percent = Math.max(0, Math.min(100, Math.round(job.percent || 0)));
          }
        }
      }
    }
    for (const lock of map.values()) {
      const label =
        lock.status === "running"
          ? `Đang xuất sau chỉnh sửa (${lock.percent}%)`
          : "Đang chờ xuất sau chỉnh sửa";
      const filePreview = lock.outputNames.slice(0, 2).join(", ");
      const extra =
        lock.outputNames.length > 2 ? ` và ${lock.outputNames.length - 2} file khác` : "";
      const countNote = lock.jobCount > 1 ? ` — ${lock.jobCount} tác vụ` : "";
      lock.tooltip = `${label}${countNote}: ${filePreview}${extra}. Không thể xóa cho tới khi xuất xong hoặc hủy tác vụ.`;
    }
    return map;
  }, [exportQueue]);

  const getExportLock = useCallback(
    (entry: RecordingEntry): RecordingExportLock | undefined =>
      exportLocksByPath.get(normalizePathKey(entry.filePath)),
    [exportLocksByPath]
  );

  const activeUploadByRecId = useMemo(() => {
    const map = new Map<string, CloudUploadJob>();
    for (const job of cloudUploadQueue) {
      if (
        job.status === "queued" ||
        job.status === "uploading" ||
        job.status === "verifying"
      ) {
        map.set(job.recordingId, job);
      }
    }
    return map;
  }, [cloudUploadQueue]);

  useEffect(() => {
    const valid = new Set(
      recordings
        .filter((r) => !getExportLock(r) && !activeUploadByRecId.has(r.id))
        .map((r) => r.id)
    );
    setSelectedIds((prev) => {
      if (prev.size === 0) return prev;
      const next = new Set(Array.from(prev).filter((id) => valid.has(id)));
      return next.size === prev.size ? prev : next;
    });
  }, [recordings, getExportLock, activeUploadByRecId]);

  const closePlayer = useCallback(() => setPlayingEntry(null), []);
  useEscapeKey(playingEntry !== null, closePlayer);

  useEffect(() => {
    if (appLocked && playingEntry !== null) {
      setPlayingEntry(null);
    }
  }, [appLocked, playingEntry]);

  const availablePlatforms = useMemo(
    () => Array.from(new Set(recordings.map((r) => r.platform))),
    [recordings]
  );

  // Close & pause library playback immediately when Boss Key hides the app.
  useEffect(() => {
    if (typeof api.onBossKeyTriggered !== "function") return;
    let mounted = true;
    const unlisten = api.onBossKeyTriggered((payload) => {
      if (mounted && payload.hidden) {
        setPlayingEntry(null);
      }
    });
    return () => {
      mounted = false;
      unlisten.then((fn) => fn()).catch(() => {});
    };
  }, []);

  const sourceCounts = useMemo(() => {
    let pinned = 0;
    let recorded = 0;
    let edited = 0;
    let external = 0;
    for (const r of recordings) {
      if (r.isPinned) pinned++;
      if (r.isExternal) external++;
      else if (r.isEdited) edited++;
      else recorded++;
    }
    return { all: recordings.length, pinned, recorded, edited, external };
  }, [recordings]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return recordings.filter((r) => {
      if (sourceFilter === "pinned" && !r.isPinned) return false;
      if (sourceFilter === "external" && !r.isExternal) return false;
      if (sourceFilter === "edited" && (!r.isEdited || r.isExternal)) return false;
      if (sourceFilter === "recorded" && (r.isEdited || r.isExternal)) return false;
      if (platformFilter !== "all" && r.platform !== platformFilter) return false;
      if (!q) return true;
      return (
        r.channelName.toLowerCase().includes(q) ||
        r.fileName.toLowerCase().includes(q) ||
        r.filePath.toLowerCase().includes(q) ||
        r.streamerSlug.toLowerCase().includes(q) ||
        (r.streamTitle?.toLowerCase().includes(q) ?? false) ||
        (r.isExternal && "bên ngoài ben ngoai".includes(q))
      );
    });
  }, [recordings, query, platformFilter, sourceFilter]);

  const totals = useMemo(() => {
    let duration = 0;
    let bytes = 0;
    for (const r of filtered) {
      duration += r.durationSecs || 0;
      bytes += r.fileSizeBytes || 0;
    }
    return { duration, bytes };
  }, [filtered]);

  const allDateGroups = useMemo(
    () => groupByRecordingDate(recordings, (r) => r.startedAt),
    [recordings]
  );

  const dateGroups = useMemo(
    () => groupByRecordingDate(filtered, (r) => r.startedAt),
    [filtered]
  );

  const isFiltering =
    query.trim().length > 0 ||
    platformFilter !== "all" ||
    sourceFilter !== "all";
  const filterSignature = `${sourceFilter}|${platformFilter}|${query.trim().toLowerCase()}`;

  const { isExpanded, toggleGroup, allExpanded, toggleAll } =
    useDateGroupCollapse({
      storageKey: "sv:library:dateGroups",
      groups: dateGroups,
      defaultExpandedKey: allDateGroups[0]?.key ?? null,
      isFiltering,
      filterSignature,
    });

  const activeVodCount = useMemo(
    () =>
      vodDownloadQueue.filter(
        (j) =>
          j.status === "queued" ||
          j.status === "downloading" ||
          j.status === "processing"
      ).length,
    [vodDownloadQueue]
  );

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await onRefresh();
    } catch {
      // Handled by parent or ignored on transient sync error
    } finally {
      setRefreshing(false);
    }
  };

  const toggleSelectId = (id: string) => {
    const target = recordings.find((r) => r.id === id);
    if (target && (getExportLock(target) || activeUploadByRecId.has(target.id))) return;
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const selectableFiltered = useMemo(
    () => filtered.filter((r) => !getExportLock(r) && !activeUploadByRecId.has(r.id)),
    [filtered, getExportLock, activeUploadByRecId]
  );

  const allFilteredSelected =
    selectableFiltered.length > 0 &&
    selectableFiltered.every((r) => selectedIds.has(r.id));

  const toggleSelectAllFiltered = () => {
    if (allFilteredSelected) {
      setSelectedIds(new Set());
    } else {
      setSelectedIds(new Set(selectableFiltered.map((r) => r.id)));
    }
  };

  // Scope bulk operations strictly to currently visible filtered items so hidden videos are never deleted accidentally.
  const selectedEntries = useMemo(
    () =>
      filtered.filter(
        (r) => selectedIds.has(r.id) && !getExportLock(r) && !activeUploadByRecId.has(r.id)
      ),
    [filtered, selectedIds, getExportLock, activeUploadByRecId]
  );

  useEffect(() => {
    if (platformFilter !== "all" && !recordings.some((r) => r.platform === platformFilter)) {
      setPlatformFilter("all");
    }
  }, [platformFilter, recordings]);

  useEffect(() => {
    if (playingEntry && !recordings.some((r) => r.id === playingEntry.id)) {
      setPlayingEntry(null);
    }
  }, [playingEntry, recordings]);

  const selectedTotalBytes = useMemo(
    () => selectedEntries.reduce((sum, r) => sum + (r.fileSizeBytes || 0), 0),
    [selectedEntries]
  );

  const exitSelectionMode = () => {
    setSelectionMode(false);
    setSelectedIds(new Set());
  };

  const handleConfirmBulkDelete = async () => {
    if (!onBulkDelete || selectedEntries.length === 0) return;
    setBulkBusy(true);
    try {
      await onBulkDelete(selectedEntries, true);
      setBulkConfirmOpen(false);
      exitSelectionMode();
    } catch {
      // Parent displays error banner; keep dialog/selection closed state safe.
    } finally {
      setBulkBusy(false);
    }
  };

  return (
    <div className="space-y-5">
      {/* Header */}
      <div className="flex items-start justify-between gap-4 flex-wrap">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-[var(--sv-ink)]">
            Thư viện video
          </h1>
          <p className="text-xs text-[var(--sv-ink-3)] mt-1">
            Đồng bộ trực tiếp với thư mục lưu video{" "}
            {saveDir && (
              <span className="font-mono text-[var(--sv-ink-2)]">{saveDir}</span>
            )}
            {" "}— gồm video đã quay, đã chỉnh sửa và video bên ngoài.
          </p>
        </div>

        {/* Summary pills + Refresh */}
        <div className="flex items-center gap-2 flex-wrap">
          {recordings.length > 0 && (
            <>
              <div className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-card text-xs font-num tabular-nums text-[var(--sv-ink-2)]">
                <Film className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
                <span>{filtered.length} video</span>
              </div>
              <div className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-card text-xs font-num tabular-nums text-[var(--sv-ink-2)]">
                <Clock className="w-3.5 h-3.5 text-[var(--sv-ink-3)]" />
                <span>{formatDuration(totals.duration)}</span>
              </div>
              <div className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-card text-xs font-num tabular-nums text-[var(--sv-ink-2)]">
                <HardDrive className="w-3.5 h-3.5 text-[var(--sv-ink-3)]" />
                <span>{formatBytes(totals.bytes)}</span>
              </div>
            </>
          )}
          {onOpenVodDownloader && (
            <button
              type="button"
              onClick={onOpenVodDownloader}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs font-medium text-[var(--sv-ink-2)] transition-colors cursor-pointer"
            >
              <Download className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
              <span>Tải video lẻ</span>
              {activeVodCount > 0 && (
                <span className="sv-count-badge">
                  {activeVodCount}
                </span>
              )}
            </button>
          )}
          {onOpenCloudQueue && cloudUploadQueue.length > 0 && (
            <button
              type="button"
              onClick={onOpenCloudQueue}
              className="sv-btn px-3 py-1.5 text-xs"
            >
              <Cloud className="w-3.5 h-3.5" />
              <span>Drive ({cloudUploadQueue.length})</span>
            </button>
          )}
          <button
            type="button"
            disabled={refreshing}
            onClick={handleRefresh}
            title="Quét lại thư mục lưu video"
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] disabled:opacity-50 text-xs font-medium text-[var(--sv-ink-2)] transition-colors cursor-pointer"
          >
            <RefreshCw
              className={`w-3.5 h-3.5 text-[var(--sv-accent)] ${
                refreshing ? "animate-spin" : ""
              }`}
            />
            <span>Làm mới</span>
          </button>
          {recordings.length > 0 && onBulkDelete && (
            <button
              type="button"
              onClick={() =>
                selectionMode ? exitSelectionMode() : setSelectionMode(true)
              }
              className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border text-xs font-medium transition-colors cursor-pointer ${
                selectionMode
                  ? "sv-btn-active text-[var(--sv-ink)]"
                  : "bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border-[var(--sv-border)] text-[var(--sv-ink-2)]"
              }`}
            >
              <CheckSquare className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
              <span>{selectionMode ? "Xong" : "Chọn nhiều"}</span>
            </button>
          )}
        </div>
      </div>

      {/* Filter Toolbar */}
      {recordings.length > 0 && (
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div className="inline-flex items-center gap-0.5 p-[3px] rounded-full sv-well flex-wrap">
            {(
              [
                { id: "all", label: "Tất cả", count: sourceCounts.all },
                { id: "pinned", label: "Đã ghim", count: sourceCounts.pinned },
                { id: "recorded", label: "App quay", count: sourceCounts.recorded },
                { id: "edited", label: "Đã chỉnh sửa", count: sourceCounts.edited },
                { id: "external", label: "Bên Ngoài", count: sourceCounts.external },
              ] as const
            ).map((tab) => {
              const active = sourceFilter === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => setSourceFilter(tab.id)}
                  className={`inline-flex items-center gap-1.5 h-[28px] px-3 rounded-full text-xs border transition-[background-color,border-color,color] duration-150 cursor-pointer whitespace-nowrap ${
                    active
                      ? "bg-[var(--sv-glass-pill)] border-[var(--sv-border-strong)] text-[var(--sv-ink)] font-semibold"
                      : "border-transparent text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] font-medium"
                  }`}
                >
                  <span>{tab.label}</span>
                  <span
                    className={`text-[10.5px] font-num tabular-nums ${
                      active
                        ? "text-[var(--sv-accent)]"
                        : tab.id === "external" && tab.count > 0
                        ? "text-[var(--sv-pend)]"
                        : "text-[var(--sv-ink-3)] opacity-75"
                    }`}
                  >
                    {tab.count}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="flex items-center gap-2.5 flex-wrap flex-1 justify-end min-w-[240px]">
            <div className="relative flex-1 min-w-[200px] max-w-sm">
              <Search className="w-3.5 h-3.5 text-[var(--sv-ink-3)] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Tìm tên kênh, tên file..."
                className="w-full pl-8 pr-7 py-1.5 rounded-lg sv-input text-xs placeholder:text-[var(--sv-ink-3)]"
              />
              {query && (
                <button
                  type="button"
                  onClick={() => setQuery("")}
                  aria-label="Xóa từ khóa tìm kiếm"
                  className="absolute right-2 top-1/2 -translate-y-1/2 p-0.5 rounded text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] cursor-pointer"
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
              className="rounded-lg sv-input text-xs text-[var(--sv-ink-2)]"
            >
              <option value="all">Tất cả nền tảng</option>
              {availablePlatforms.map((p) => (
                <option key={p} value={p}>
                  {platformMeta(p).label}
                </option>
              ))}
            </select>

            {dateGroups.length >= 2 && (
              <DateGroupToggleAllButton
                allExpanded={allExpanded}
                onToggle={toggleAll}
              />
            )}

            {selectionMode && selectableFiltered.length > 0 && (
              <button
                type="button"
                onClick={toggleSelectAllFiltered}
                className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border-strong)] text-xs font-medium text-[var(--sv-ink-2)] cursor-pointer"
              >
                <span>
                  {allFilteredSelected
                    ? "Bỏ chọn tất cả"
                    : `Chọn tất cả (${selectableFiltered.length})`}
                </span>
              </button>
            )}
          </div>
        </div>
      )}

      {/* List / Empty State */}
      {filtered.length === 0 ? (
        <div className="rounded-[14px] border border-dashed border-[var(--sv-border-strong)] sv-well p-14 text-center">
          <div className="w-12 h-12 rounded-[16px] bg-[var(--sv-glass-card)] border border-[var(--sv-border)] flex items-center justify-center mx-auto mb-3.5">
            <Film className="w-6 h-6 text-[var(--sv-ink-3)]" />
          </div>
          <div className="text-base font-semibold text-[var(--sv-ink-2)]">
            {recordings.length === 0
              ? "Chưa có video nào trong thư mục lưu"
              : "Không tìm thấy video khớp bộ lọc"}
          </div>
          <div className="text-xs text-[var(--sv-ink-3)] mt-1.5 max-w-md mx-auto">
            {recordings.length === 0
              ? "Video quay bởi app, video đã chỉnh sửa hoặc video bạn chép vào thư mục lưu video sẽ tự động xuất hiện tại đây."
              : "Thử thay đổi từ khóa tìm kiếm hoặc chọn bộ lọc khác."}
          </div>
        </div>
      ) : (
        <div className="space-y-3">
          {dateGroups.map((group) => {
            const selectableGroupItems = group.items.filter(
              (item) => !getExportLock(item) && !activeUploadByRecId.has(item.id)
            );
            const groupAllSelected =
              selectableGroupItems.length > 0 &&
              selectableGroupItems.every((item) => selectedIds.has(item.id));
            const groupSomeSelected =
              !groupAllSelected &&
              selectableGroupItems.some((item) => selectedIds.has(item.id));
            const toggleGroupSelection = () => {
              setSelectedIds((prev) => {
                const next = new Set(prev);
                if (groupAllSelected) {
                  for (const item of selectableGroupItems) next.delete(item.id);
                } else {
                  for (const item of selectableGroupItems) next.add(item.id);
                }
                return next;
              });
            };
            const multiPartGroups = onOpenQuickMerge
              ? (() => {
                  const byCh = new Map<string, RecordingEntry[]>();
                  for (const item of group.items) {
                    if (item.isEdited || item.isExternal || getExportLock(item)) continue;
                    const arr = byCh.get(item.channelId) ?? [];
                    arr.push(item);
                    byCh.set(item.channelId, arr);
                  }
                  const groups: RecordingEntry[][] = [];
                  for (const arr of byCh.values()) {
                    const sorted = [...arr].sort((a, b) => {
                      const cmpStart = a.startedAt.localeCompare(b.startedAt);
                      return cmpStart !== 0 ? cmpStart : a.partNumber - b.partNumber;
                    });
                    // Split distinct sessions so separate streams on the same day don't merge into one group.
                    let run: RecordingEntry[] = [];
                    for (const rec of sorted) {
                      const prev = run[run.length - 1];
                      if (!prev) {
                        run.push(rec);
                      } else if (rec.partNumber === prev.partNumber + 1) {
                        run.push(rec);
                      } else {
                        if (run.length >= 2) groups.push(run);
                        run = [rec];
                      }
                    }
                    if (run.length >= 2) groups.push(run);
                  }
                  return groups;
                })()
              : [];
            return (
            <DateGroupSection
              key={group.key}
              label={group.label}
              count={group.items.length}
              expanded={isExpanded(group.key)}
              onToggle={() => toggleGroup(group.key)}
              selectionMode={selectionMode}
              allSelected={groupAllSelected}
              someSelected={groupSomeSelected}
              onToggleSelectAll={toggleGroupSelection}
              headerAction={
                multiPartGroups.length > 0 && onOpenQuickMerge ? (
                  <QuickMergeGroupMenu
                    groups={multiPartGroups}
                    onSelect={onOpenQuickMerge}
                  />
                ) : undefined
              }
            >
              {group.items.map((entry, itemIdx) => {
                const pMeta = platformMeta(entry.platform);
                const cornerTag = entry.isExternal ? "NGOÀI" : pMeta.label;
                const cornerClass = entry.isExternal
                  ? "sv-status-chip text-[var(--sv-pend)]"
                  : pMeta.badgeClass;
                const exportLock = getExportLock(entry);
                const isSelected = !exportLock && selectedIds.has(entry.id);
                return (
                  <article
                    key={entry.id}
                    style={
                      itemIdx < 8
                        ? ({
                            "--sv-idx": itemIdx,
                            contentVisibility: "auto",
                            containIntrinsicSize: "auto 120px",
                          } as React.CSSProperties)
                        : {
                            contentVisibility: "auto",
                            containIntrinsicSize: "auto 120px",
                          }
                    }
                    onClick={(e) => {
                      if (!selectionMode || exportLock) return;
                      const target = e.target as HTMLElement | null;
                      if (target?.closest("button, a, input")) return;
                      toggleSelectId(entry.id);
                    }}
                    className={`group rounded-xl sv-card sv-card-interactive p-3.5 flex flex-col xl:flex-row xl:items-center justify-between gap-3 ${
                      itemIdx < 8 ? "sv-stagger-item" : ""
                    } ${
                      selectionMode && !exportLock ? "cursor-pointer" : ""
                    } ${
                      selectionMode && isSelected
                        ? "sv-card-selected"
                        : ""
                    }`}
                  >
                    <div className="flex items-center gap-3.5 min-w-0 flex-1">
                      {selectionMode && (
                        <button
                          type="button"
                          role="checkbox"
                          disabled={Boolean(exportLock)}
                          aria-checked={isSelected}
                          aria-label={
                            exportLock
                              ? `Không thể chọn video ${entry.fileName} (${exportLock.status === "running" ? "đang xuất" : "chờ xuất"})`
                              : `Chọn video ${entry.fileName}`
                          }
                          title={exportLock?.tooltip}
                          onClick={(e) => {
                            e.stopPropagation();
                            if (exportLock) return;
                            toggleSelectId(entry.id);
                          }}
                          className={`w-4 h-4 rounded border flex items-center justify-center shrink-0 transition-colors ${
                            exportLock
                              ? "bg-[var(--sv-bg-well)] border-[var(--sv-border-strong)] opacity-40 cursor-not-allowed"
                              : isSelected
                              ? "bg-[var(--sv-accent)] border-[var(--sv-accent)] text-[var(--sv-ink-inv)] cursor-pointer"
                              : "bg-[var(--sv-glass-card)] border-[var(--sv-border-strong)] hover:border-[var(--sv-accent)] cursor-pointer"
                          }`}
                        >
                          {isSelected && <Check className="w-3 h-3 stroke-[3]" />}
                        </button>
                      )}
                      {/* 16:9 Video Poster Tile */}
                      <button
                        type="button"
                        onClick={() => setPlayingEntry(entry)}
                        title={`Phát lại ${entry.fileName}`}
                        className="relative w-36 aspect-video rounded-lg border border-[var(--sv-border)] overflow-hidden shrink-0 cursor-pointer group/thumb"
                      >
                        <VideoThumbnail
                          recordingId={entry.id}
                          previewPort={previewPort}
                          alt={`${entry.channelName} — ${entry.fileName}`}
                          className="w-full h-full flex items-center justify-center"
                        >
                          {(hasImage) => (
                            <>
                              <span
                                className={`relative z-10 inline-flex items-center justify-center w-8 h-8 rounded-full transition-[background-color,color,opacity,transform] duration-150 shadow-sm ${
                                  hasImage
                                    ? "bg-black/62 text-white/95 opacity-85 group-hover/thumb:opacity-100 group-hover/thumb:bg-[var(--sv-accent)] group-hover/thumb:text-[var(--sv-ink-inv)]"
                                    : "bg-[var(--sv-glass-pill)] group-hover/thumb:bg-[var(--sv-accent)] text-[var(--sv-ink-2)] group-hover/thumb:text-[var(--sv-ink-inv)]"
                                }`}
                              >
                                <Play className="w-3.5 h-3.5 fill-current ml-0.5" />
                              </span>
                              <span
                                className={`absolute top-1.5 left-1.5 z-10 max-w-[calc(100%-12px)] truncate text-[9.5px] font-medium px-1.5 py-0.5 rounded border ${
                                  hasImage ? "bg-black/72 " : ""
                                }${cornerClass}`}
                              >
                                {cornerTag}
                              </span>
                              <span className="absolute bottom-1 right-1.5 z-10 px-1.5 py-0.5 rounded bg-black/75 text-[10px] font-num tabular-nums text-white">
                                {formatDuration(entry.durationSecs)}
                              </span>
                            </>
                          )}
                        </VideoThumbnail>
                      </button>

                      {/* Metadata */}
                      <div className="min-w-[220px] flex-1 space-y-1">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="text-[15px] font-semibold text-[var(--sv-ink)] truncate tracking-tight">
                            {entry.channelName}
                          </span>
                          {entry.isExternal ? (
                            <span className="sv-status-chip text-[11px]">
                              <span className="w-1.5 h-1.5 rounded-full bg-[var(--sv-pend)]" />
                              Bên Ngoài
                            </span>
                          ) : entry.isEdited ? (
                            <span className="sv-status-chip text-[11px]">
                              <span className="w-1.5 h-1.5 rounded-full bg-[var(--sv-ink-2)]" />
                              Đã chỉnh sửa
                            </span>
                          ) : (
                            <span className="text-[11px] px-2 py-0.5 rounded-md bg-[var(--sv-glass-card)] text-[var(--sv-ink-2)] border border-[var(--sv-border)] font-num">
                              Phần {entry.partNumber}
                            </span>
                          )}
                          {entry.isPinned && (
                            <span className="sv-status-chip text-[11px]">
                              <Pin className="w-3 h-3" />
                              <span>Đã ghim</span>
                            </span>
                          )}
                          {entry.cloudSyncedAt && (
                            <span
                              title={entry.cloudRemotePath ?? "Đã đồng bộ Google Drive"}
                              className="sv-status-chip text-[11px]"
                            >
                              <Cloud className="w-3 h-3" />
                              <span>Đã lên Drive</span>
                            </span>
                          )}
                          {activeUploadByRecId.has(entry.id) && (
                            <span className="sv-status-chip text-[11px] font-num tabular-nums">
                              <Loader2 className="w-3 h-3 animate-spin" />
                              <span>
                                Drive {Math.round(activeUploadByRecId.get(entry.id)!.percent)}%
                              </span>
                            </span>
                          )}
                          {entry.resolution && (
                            <span className="sv-status-chip text-[11px] font-num">
                              {entry.resolution}
                            </span>
                          )}
                          {exportLock && (
                            <span
                              title={exportLock.tooltip}
                              className={`inline-flex items-center gap-1 text-[11px] px-2 py-0.5 rounded-md border font-medium font-num tabular-nums ${
                                exportLock.status === "running"
                                  ? "sv-status-chip sv-status-chip-accent"
                                  : "sv-status-chip sv-status-chip-warn"
                              }`}
                            >
                              {exportLock.status === "running" ? (
                                <>
                                  <Loader2 className="w-3 h-3 animate-spin" />
                                  <span>Đang xuất {exportLock.percent}%</span>
                                </>
                              ) : (
                                <>
                                  <Clock className="w-3 h-3" />
                                  <span>Chờ xuất</span>
                                </>
                              )}
                            </span>
                          )}
                        </div>

                        <div className="flex items-center gap-3 text-xs text-[var(--sv-ink-3)] flex-wrap font-num tabular-nums">
                          <span>{formatBytes(entry.fileSizeBytes)}</span>
                          <span className="text-zinc-600">•</span>
                          <span>{formatDateTime(entry.startedAt)}</span>
                          <span className="text-zinc-600">•</span>
                          <span className="font-sans text-[var(--sv-ink-3)]">
                            {entry.isExternal ? "Video bên ngoài" : pMeta.label}
                          </span>
                        </div>

                        {entry.streamTitle && (
                          <div
                            title={entry.streamTitle}
                            className="text-xs text-[var(--sv-ink-2)] truncate max-w-2xl"
                          >
                            {entry.streamTitle}
                          </div>
                        )}

                        <div className="text-[11px] font-mono text-[var(--sv-ink-3)] truncate max-w-2xl">
                          {entry.filePath}
                        </div>
                      </div>
                    </div>

                    {/* Actions */}
                    <div className="flex items-center gap-1.5 flex-wrap justify-end shrink-0 max-w-full">
                      <button
                        type="button"
                        onClick={() => setPlayingEntry(entry)}
                        className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-btn-primary text-xs font-medium text-white transition-colors cursor-pointer"
                      >
                        <Play className="w-3.5 h-3.5 fill-current" />
                        <span>Phát lại</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => onEdit(entry)}
                        title="Đưa vào trình chỉnh sửa để cắt, ghép, xoay, chèn chữ"
                        className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs font-medium text-[var(--sv-ink-2)] transition-colors cursor-pointer"
                      >
                        <Scissors className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
                        <span>Chỉnh sửa</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => onOpenFolder(entry.id)}
                        title="Mở thư mục chứa file"
                        aria-label="Mở thư mục chứa file"
                        className="p-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[var(--sv-ink-2)] transition-colors cursor-pointer"
                      >
                        <FolderOpen className="w-4 h-4" />
                      </button>
                      {onUploadToDrive && (
                        <button
                          type="button"
                          disabled={activeUploadByRecId.has(entry.id)}
                          onClick={() => onUploadToDrive(entry)}
                          title={
                            entry.cloudSyncedAt
                              ? "Đẩy lại lên Google Drive"
                              : "Đẩy video lên Google Drive"
                          }
                          aria-label={`Đẩy lên Drive ${entry.fileName}`}
                          className={`p-1.5 rounded-lg border transition-colors cursor-pointer disabled:opacity-45 ${
                            entry.cloudSyncedAt
                              ? "bg-[var(--sv-tag-bg)] border-[var(--sv-border-strong)] text-[var(--sv-ink)]"
                              : "bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border-[var(--sv-border)] text-[var(--sv-ink-2)]"
                          }`}
                        >
                          <Cloud className="w-4 h-4" />
                        </button>
                      )}
                      {onTogglePin && (
                        <button
                          type="button"
                          onClick={() => void onTogglePin(entry, !entry.isPinned)}
                          title={
                            entry.isPinned
                              ? "Bỏ ghim bảo vệ (cho phép Auto-Prune xóa khi đầy đĩa)"
                              : "Ghim bảo vệ khỏi tự động dọn đĩa (Auto-Prune)"
                          }
                          aria-label={
                            entry.isPinned
                              ? `Bỏ ghim video ${entry.fileName}`
                              : `Ghim bảo vệ video ${entry.fileName}`
                          }
                          className={`p-1.5 rounded-lg border transition-colors cursor-pointer ${
                            entry.isPinned
                              ? "sv-btn-active"
                              : "bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border-[var(--sv-border)] text-[var(--sv-ink-2)]"
                          }`}
                        >
                          {entry.isPinned ? (
                            <PinOff className="w-4 h-4" />
                          ) : (
                            <Pin className="w-4 h-4" />
                          )}
                        </button>
                      )}
                      <button
                        type="button"
                        disabled={Boolean(exportLock) || activeUploadByRecId.has(entry.id)}
                        onClick={() => {
                          if (exportLock || activeUploadByRecId.has(entry.id)) return;
                          onDelete(entry, true);
                        }}
                        title={
                          exportLock
                            ? exportLock.tooltip
                            : activeUploadByRecId.has(entry.id)
                            ? "Video đang tải lên Google Drive — hãy hủy upload trước khi xóa"
                            : "Xóa thẻ và xóa file video trên đĩa"
                        }
                        aria-label={
                          exportLock
                            ? `Không thể xóa video ${entry.fileName} khi đang xuất`
                            : activeUploadByRecId.has(entry.id)
                            ? `Không thể xóa video ${entry.fileName} khi đang tải lên Drive`
                            : "Xóa thẻ và xóa file video trên đĩa"
                        }
                        className={`p-1.5 rounded-lg border transition-colors ${
                          exportLock || activeUploadByRecId.has(entry.id)
                            ? "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-zinc-600 opacity-45 cursor-not-allowed"
                            : "bg-[var(--sv-glass-card)] border-[var(--sv-border)] hover:bg-[var(--sv-rec)] hover:border-[var(--sv-rec)] hover:text-white text-[var(--sv-ink-3)] cursor-pointer"
                        }`}
                      >
                        <Trash2 className="w-4 h-4" />
                      </button>
                    </div>
                  </article>
                );
              })}
            </DateGroupSection>
            );
          })}
        </div>
      )}

      {selectionMode && (
        <div className="sticky bottom-4 z-30 rounded-[14px] sv-glass-float border border-[var(--sv-border-strong)] shadow-xl px-4 py-3 flex items-center justify-between gap-3 flex-wrap">
          <div className="text-xs text-[var(--sv-ink-2)] flex items-center gap-2 flex-wrap">
            <span>
              Đã chọn{" "}
              <strong className="font-num text-[var(--sv-accent)]">
                {selectedEntries.length}
              </strong>{" "}
              video
            </span>
            {selectedEntries.length > 0 && (
              <span className="text-[var(--sv-ink-3)] font-num">
                ({formatBytes(selectedTotalBytes)})
              </span>
            )}
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            <button
              type="button"
              onClick={exitSelectionMode}
              className="px-3 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs font-medium text-[var(--sv-ink-2)] cursor-pointer"
            >
              Hủy chọn
            </button>
            {onOpenQuickMerge && (
              <button
                type="button"
                disabled={selectedEntries.length < 2 || bulkBusy}
                onClick={() => {
                  onOpenQuickMerge(selectedEntries);
                  exitSelectionMode();
                }}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border-strong)] disabled:opacity-45 text-xs font-medium text-[var(--sv-ink)] cursor-pointer"
              >
                <Layers className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
                <span>Ghép video ({selectedEntries.length})</span>
              </button>
            )}
            {onBulkUploadToDrive && (
              <button
                type="button"
                disabled={selectedEntries.length === 0 || bulkBusy}
                onClick={() => {
                  onBulkUploadToDrive(selectedEntries);
                  exitSelectionMode();
                }}
                className="sv-btn sv-btn-active px-3 py-1.5 text-xs disabled:opacity-45"
              >
                <Cloud className="w-3.5 h-3.5" />
                <span>Đẩy Drive ({selectedEntries.length})</span>
              </button>
            )}
            <button
              type="button"
              disabled={selectedEntries.length === 0 || bulkBusy}
              onClick={() => setBulkConfirmOpen(true)}
              className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-[var(--sv-rec)] hover:opacity-90 disabled:opacity-45 text-xs font-semibold text-white cursor-pointer disabled:cursor-not-allowed"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>Xóa đã chọn ({selectedEntries.length})</span>
            </button>
          </div>
        </div>
      )}

      <ConfirmDialog
        open={bulkConfirmOpen}
        title="Xác nhận xóa hàng loạt video"
        description={`Bạn có chắc muốn xóa vĩnh viễn ${selectedEntries.length} video đã chọn (${formatBytes(selectedTotalBytes)}) khỏi Thư viện và xóa file trên ổ đĩa?\nThao tác này không thể hoàn tác.`}
        confirmLabel={`Xóa ${selectedEntries.length} video`}
        busy={bulkBusy}
        onConfirm={handleConfirmBulkDelete}
        onCancel={() => setBulkConfirmOpen(false)}
      />

      {/* Playback Modal (Full-app Cinema Overlay) */}
      {playingEntry && (
        <ModalPortal>
          <div
            onClick={() => setPlayingEntry(null)}
            role="dialog"
            aria-modal="true"
            aria-labelledby={playerTitleId}
            className="fixed inset-0 z-50 bg-black/92 flex flex-col sv-backdrop-in"
          >
            <header
              onClick={(e) => e.stopPropagation()}
              className="flex items-center justify-between gap-3 px-4 h-12 border-b border-white/10 bg-black/55 shrink-0"
            >
              <div className="flex items-center gap-2.5 min-w-0">
                <span
                  className={`text-[10px] font-medium px-1.5 py-0.5 rounded border whitespace-nowrap shrink-0 ${
                    playingEntry.isExternal
                      ? "sv-status-chip text-[var(--sv-pend)]"
                      : platformMeta(playingEntry.platform).badgeClass
                  }`}
                >
                  {playingEntry.isExternal
                    ? "NGOÀI"
                    : platformMeta(playingEntry.platform).label}
                </span>
                <h2
                  id={playerTitleId}
                  className="text-sm font-semibold text-zinc-100 truncate"
                >
                  {playingEntry.channelName} — {playingEntry.fileName}
                </h2>
              </div>
              <button
                type="button"
                onClick={() => setPlayingEntry(null)}
                aria-label="Đóng trình phát"
                className="p-1.5 rounded-lg text-zinc-300 hover:text-white hover:bg-white/10 transition-colors cursor-pointer shrink-0"
              >
                <X className="w-4 h-4" />
              </button>
            </header>

            <div
              onClick={() => setPlayingEntry(null)}
              className="sv-cinema-stage relative flex-1 min-h-0 w-full p-3 sm:p-4 flex items-center justify-center overflow-hidden"
            >
              {playbackError ? (
                <div
                  onClick={(e) => e.stopPropagation()}
                  className="p-6 text-center space-y-3 max-w-md max-h-full overflow-y-auto rounded-2xl sv-glass-float border border-white/15"
                >
                  <div className="text-sm font-medium text-zinc-100">
                    Trình phát mặc định không hỗ trợ định dạng hoặc codec của file này
                  </div>
                  <div className="text-xs text-zinc-300">
                    Bạn có thể mở video trong trang Chỉnh sửa (có chế độ Proxy mượt) hoặc mở trực tiếp bằng trình phát của Windows.
                  </div>
                  <div className="flex items-center justify-center gap-2 pt-1">
                    <button
                      type="button"
                      onClick={() => {
                        const target = playingEntry;
                        setPlayingEntry(null);
                        onEdit(target);
                      }}
                      className="px-3.5 py-1.5 rounded-lg sv-btn-primary text-xs font-semibold text-white cursor-pointer"
                    >
                      Mở trong Chỉnh sửa
                    </button>
                    <button
                      type="button"
                      onClick={() => onOpenFolder(playingEntry.id)}
                      className="px-3.5 py-1.5 rounded-lg bg-white/10 hover:bg-white/20 text-xs text-zinc-100 cursor-pointer"
                    >
                      Mở thư mục
                    </button>
                  </div>
                </div>
              ) : previewPort <= 0 ? (
                <div
                  onClick={(e) => e.stopPropagation()}
                  className="p-6 text-center text-xs text-zinc-300 rounded-2xl sv-glass-float border border-white/15"
                >
                  Trình phát xem trước chưa sẵn sàng trên trình duyệt này. Mở bằng ứng dụng StreamVault hoặc bấm &ldquo;Mở thư mục&rdquo;.
                </div>
              ) : (
                <div
                  onClick={(e) => e.stopPropagation()}
                  style={
                    {
                      aspectRatio: playbackAspect,
                      "--sv-media-ratio": String(
                        aspectRatioNumber(playbackAspect)
                      ),
                    } as React.CSSProperties
                  }
                  className="sv-cinema-media relative max-w-full max-h-full rounded-lg overflow-hidden bg-black"
                >
                  <video
                    src={`http://127.0.0.1:${previewPort}/recordings/${encodeURIComponent(playingEntry.id)}`}
                    controls
                    autoPlay
                    preload="auto"
                    playsInline
                    muted={discreetMode}
                    onLoadedMetadata={(e) => {
                      const v = e.currentTarget;
                      if (v.videoWidth > 0 && v.videoHeight > 0) {
                        setPlaybackAspect(
                          formatMediaAspect(v.videoWidth, v.videoHeight)
                        );
                      }
                    }}
                    onResize={(e) => {
                      const v = e.currentTarget;
                      if (v.videoWidth > 0 && v.videoHeight > 0) {
                        setPlaybackAspect(
                          formatMediaAspect(v.videoWidth, v.videoHeight)
                        );
                      }
                    }}
                    onError={() => setPlaybackError(true)}
                    className="absolute inset-0 w-full h-full object-contain"
                  />
                </div>
              )}
            </div>
          </div>
        </ModalPortal>
      )}
    </div>
  );
}
