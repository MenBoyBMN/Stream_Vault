import { useCallback, useEffect, useId, useMemo, useState } from "react";
import {
  Check,
  CheckSquare,
  Clock,
  Film,
  FolderOpen,
  HardDrive,
  Loader2,
  Play,
  RefreshCw,
  Scissors,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { useDateGroupCollapse } from "../hooks/useDateGroupCollapse";
import { groupByRecordingDate } from "../lib/dateGroups";
import {
  formatBytes,
  formatDateTime,
  formatDuration,
  platformMeta,
} from "../lib/format";
import { ConfirmDialog } from "./ConfirmDialog";
import { DateGroupSection, DateGroupToggleAllButton } from "./DateGroupSection";
import { VideoThumbnail } from "./VideoThumbnail";
import type { EditorExportQueueJob, Platform, RecordingEntry } from "../types";

type SourceFilter = "all" | "recorded" | "edited" | "external";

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

interface LibraryViewProps {
  recordings: RecordingEntry[];
  previewPort: number;
  saveDir: string;
  discreetMode: boolean;
  exportQueue?: EditorExportQueueJob[];
  onRefresh: () => Promise<void> | void;
  onOpenFolder: (id: string) => void;
  onEdit: (entry: RecordingEntry) => void;
  onDelete: (entry: RecordingEntry, deleteFile: boolean) => void;
  onBulkDelete?: (entries: RecordingEntry[], deleteFile: boolean) => Promise<void> | void;
}

export function LibraryView({
  recordings,
  previewPort,
  saveDir,
  discreetMode,
  exportQueue = [],
  onRefresh,
  onOpenFolder,
  onEdit,
  onDelete,
  onBulkDelete,
}: LibraryViewProps) {
  const [query, setQuery] = useState("");
  const [platformFilter, setPlatformFilter] = useState<Platform | "all">("all");
  const [sourceFilter, setSourceFilter] = useState<SourceFilter>("all");
  const [refreshing, setRefreshing] = useState(false);
  const [playingEntry, setPlayingEntry] = useState<RecordingEntry | null>(null);
  const [playbackError, setPlaybackError] = useState(false);
  const [selectionMode, setSelectionMode] = useState(false);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [bulkConfirmOpen, setBulkConfirmOpen] = useState(false);
  const [bulkBusy, setBulkBusy] = useState(false);
  const playerTitleId = useId();

  useEffect(() => {
    setPlaybackError(false);
  }, [playingEntry]);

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

  useEffect(() => {
    const valid = new Set(
      recordings.filter((r) => !getExportLock(r)).map((r) => r.id)
    );
    setSelectedIds((prev) => {
      if (prev.size === 0) return prev;
      const next = new Set(Array.from(prev).filter((id) => valid.has(id)));
      return next.size === prev.size ? prev : next;
    });
  }, [recordings, getExportLock]);

  const closePlayer = useCallback(() => setPlayingEntry(null), []);
  useEscapeKey(playingEntry !== null, closePlayer);

  const sourceCounts = useMemo(() => {
    let recorded = 0;
    let edited = 0;
    let external = 0;
    for (const r of recordings) {
      if (r.isExternal) external++;
      else if (r.isEdited) edited++;
      else recorded++;
    }
    return { all: recordings.length, recorded, edited, external };
  }, [recordings]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return recordings.filter((r) => {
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
    if (target && getExportLock(target)) return;
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const selectableFiltered = useMemo(
    () => filtered.filter((r) => !getExportLock(r)),
    [filtered, getExportLock]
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

  const selectedEntries = useMemo(
    () => recordings.filter((r) => selectedIds.has(r.id) && !getExportLock(r)),
    [recordings, selectedIds, getExportLock]
  );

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
    } finally {
      setBulkBusy(false);
    }
  };

  return (
    <div className="space-y-5">
      {/* Header */}
      <div className="flex items-start justify-between gap-4 flex-wrap">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-zinc-50">
            Thư viện video
          </h1>
          <p className="text-xs text-zinc-400 mt-1">
            Đồng bộ trực tiếp với thư mục lưu video{" "}
            {saveDir && (
              <span className="font-mono text-zinc-300">{saveDir}</span>
            )}
            {" "}— gồm video đã quay, đã chỉnh sửa và video bên ngoài.
          </p>
        </div>

        {/* Summary pills + Refresh */}
        <div className="flex items-center gap-2 flex-wrap">
          {recordings.length > 0 && (
            <>
              <div className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-card text-xs font-mono tabular-nums text-zinc-200">
                <Film className="w-3.5 h-3.5 text-teal-400" />
                <span>{filtered.length} video</span>
              </div>
              <div className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-card text-xs font-mono tabular-nums text-zinc-200">
                <Clock className="w-3.5 h-3.5 text-zinc-400" />
                <span>{formatDuration(totals.duration)}</span>
              </div>
              <div className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-card text-xs font-mono tabular-nums text-zinc-200">
                <HardDrive className="w-3.5 h-3.5 text-zinc-400" />
                <span>{formatBytes(totals.bytes)}</span>
              </div>
            </>
          )}
          <button
            type="button"
            disabled={refreshing}
            onClick={handleRefresh}
            title="Quét lại thư mục lưu video"
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] disabled:opacity-50 text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
          >
            <RefreshCw
              className={`w-3.5 h-3.5 text-teal-400 ${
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
                  ? "bg-teal-500/15 border-teal-500/40 text-teal-200"
                  : "bg-white/[0.05] hover:bg-white/[0.1] border-white/[0.08] text-zinc-200"
              }`}
            >
              <CheckSquare className="w-3.5 h-3.5 text-teal-400" />
              <span>{selectionMode ? "Xong" : "Chọn nhiều"}</span>
            </button>
          )}
        </div>
      </div>

      {/* Filter Toolbar */}
      {recordings.length > 0 && (
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div className="inline-flex items-center gap-1 p-1 rounded-xl bg-[#0D1017] border border-white/[0.07] flex-wrap">
            {(
              [
                { id: "all", label: "Tất cả", count: sourceCounts.all },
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
                  className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-xs font-medium transition-colors cursor-pointer ${
                    active
                      ? "bg-white/[0.1] text-zinc-50 shadow-sm"
                      : "text-zinc-400 hover:text-zinc-200 hover:bg-white/[0.04]"
                  }`}
                >
                  <span>{tab.label}</span>
                  <span
                    className={`text-[10px] font-mono tabular-nums px-1.5 rounded ${
                      active
                        ? "bg-teal-500/20 text-teal-300"
                        : tab.id === "external" && tab.count > 0
                        ? "bg-amber-500/15 text-amber-300"
                        : "bg-white/[0.05] text-zinc-500"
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
              <Search className="w-3.5 h-3.5 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Tìm tên kênh, tên file..."
                className="w-full pl-8 pr-7 py-1.5 rounded-lg sv-input text-xs placeholder:text-zinc-500"
              />
              {query && (
                <button
                  type="button"
                  onClick={() => setQuery("")}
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
              {Array.from(new Set(recordings.map((r) => r.platform))).map((p) => (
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
                className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.1] text-xs font-medium text-zinc-200 cursor-pointer"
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
        <div className="rounded-2xl border border-dashed border-white/[0.1] bg-[#0D1017]/70 p-14 text-center">
          <div className="w-12 h-12 rounded-2xl bg-white/[0.04] border border-white/[0.08] flex items-center justify-center mx-auto mb-3.5">
            <Film className="w-6 h-6 text-zinc-500" />
          </div>
          <div className="text-base font-semibold text-zinc-200">
            {recordings.length === 0
              ? "Chưa có video nào trong thư mục lưu"
              : "Không tìm thấy video khớp bộ lọc"}
          </div>
          <div className="text-xs text-zinc-500 mt-1.5 max-w-md mx-auto">
            {recordings.length === 0
              ? "Video quay bởi app, video đã chỉnh sửa hoặc video bạn chép vào thư mục lưu video sẽ tự động xuất hiện tại đây."
              : "Thử thay đổi từ khóa tìm kiếm hoặc chọn bộ lọc khác."}
          </div>
        </div>
      ) : (
        <div className="space-y-3">
          {dateGroups.map((group) => {
            const selectableGroupItems = group.items.filter(
              (item) => !getExportLock(item)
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
            >
              {group.items.map((entry) => {
                const pMeta = platformMeta(entry.platform);
                const cornerTag = entry.isExternal ? "NGOÀI" : pMeta.tag;
                const cornerClass = entry.isExternal
                  ? "bg-amber-500/20 text-amber-300 border-amber-500/35"
                  : pMeta.badgeClass;
                const exportLock = getExportLock(entry);
                const isSelected = !exportLock && selectedIds.has(entry.id);
                return (
                  <article
                    key={entry.id}
                    onClick={(e) => {
                      if (!selectionMode || exportLock) return;
                      const target = e.target as HTMLElement | null;
                      if (target?.closest("button, a, input")) return;
                      toggleSelectId(entry.id);
                    }}
                    className={`group rounded-xl sv-card sv-card-interactive p-3.5 flex items-center justify-between gap-4 flex-wrap transition-all ${
                      selectionMode && !exportLock ? "cursor-pointer" : ""
                    } ${
                      selectionMode && isSelected
                        ? "border-teal-400/70 ring-1 ring-teal-400/40 bg-teal-500/[0.06]"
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
                              ? "bg-white/[0.02] border-white/[0.12] opacity-40 cursor-not-allowed"
                              : isSelected
                              ? "bg-teal-500 border-teal-400 text-zinc-950 cursor-pointer"
                              : "bg-white/[0.04] border-white/[0.25] hover:border-teal-400/70 cursor-pointer"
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
                        className="relative w-36 aspect-video rounded-lg border border-white/[0.08] overflow-hidden shrink-0 cursor-pointer group/thumb"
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
                                className={`relative z-10 inline-flex items-center justify-center w-8 h-8 rounded-full transition-all duration-150 shadow-sm ${
                                  hasImage
                                    ? "bg-black/50 backdrop-blur-[2px] text-white/90 opacity-80 group-hover/thumb:opacity-100 group-hover/thumb:bg-teal-500"
                                    : "bg-white/[0.08] group-hover/thumb:bg-teal-500 text-zinc-200 group-hover/thumb:text-white"
                                }`}
                              >
                                <Play className="w-3.5 h-3.5 fill-current ml-0.5" />
                              </span>
                              <span
                                className={`absolute top-1.5 left-1.5 z-10 text-[9px] font-mono font-bold px-1.5 py-0.5 rounded border ${
                                  hasImage ? "backdrop-blur-sm bg-black/55 " : ""
                                }${cornerClass}`}
                              >
                                {cornerTag}
                              </span>
                              <span className="absolute bottom-1 right-1.5 z-10 px-1.5 py-0.5 rounded bg-black/75 text-[10px] font-mono tabular-nums text-zinc-200">
                                {formatDuration(entry.durationSecs)}
                              </span>
                            </>
                          )}
                        </VideoThumbnail>
                      </button>

                      {/* Metadata */}
                      <div className="min-w-[220px] flex-1 space-y-1">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="text-[15px] font-semibold text-zinc-100 truncate tracking-tight">
                            {entry.channelName}
                          </span>
                          {entry.isExternal ? (
                            <span className="text-[11px] px-2 py-0.5 rounded-md bg-amber-500/15 text-amber-300 border border-amber-500/30 font-medium">
                              Bên Ngoài
                            </span>
                          ) : entry.isEdited ? (
                            <span className="text-[11px] px-2 py-0.5 rounded-md bg-violet-500/15 text-violet-300 border border-violet-500/25 font-medium">
                              Đã chỉnh sửa
                            </span>
                          ) : (
                            <span className="text-[11px] px-2 py-0.5 rounded-md bg-white/[0.05] text-zinc-300 border border-white/[0.07] font-mono">
                              Part #{entry.partNumber}
                            </span>
                          )}
                          {entry.resolution && (
                            <span className="text-[11px] px-2 py-0.5 rounded-md bg-teal-500/10 text-teal-300 border border-teal-500/20 font-mono">
                              {entry.resolution}
                            </span>
                          )}
                          {exportLock && (
                            <span
                              title={exportLock.tooltip}
                              className={`inline-flex items-center gap-1 text-[11px] px-2 py-0.5 rounded-md border font-medium tabular-nums ${
                                exportLock.status === "running"
                                  ? "bg-sky-500/15 text-sky-300 border-sky-500/30"
                                  : "bg-amber-500/15 text-amber-300 border-amber-500/30"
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

                        <div className="flex items-center gap-3 text-xs text-zinc-400 flex-wrap font-mono tabular-nums">
                          <span>{formatBytes(entry.fileSizeBytes)}</span>
                          <span className="text-zinc-600">•</span>
                          <span>{formatDateTime(entry.startedAt)}</span>
                          <span className="text-zinc-600">•</span>
                          <span className="font-sans text-zinc-500">
                            {entry.isExternal ? "Video bên ngoài" : pMeta.label}
                          </span>
                        </div>

                        <div className="text-[11px] font-mono text-zinc-500 truncate max-w-2xl">
                          {entry.filePath}
                        </div>
                      </div>
                    </div>

                    {/* Actions */}
                    <div className="flex items-center gap-2 shrink-0">
                      <button
                        type="button"
                        onClick={() => setPlayingEntry(entry)}
                        className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-medium text-white transition-colors cursor-pointer"
                      >
                        <Play className="w-3.5 h-3.5 fill-current" />
                        <span>Phát lại</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => onEdit(entry)}
                        title="Đưa vào trình chỉnh sửa để cắt, ghép, xoay, chèn chữ"
                        className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
                      >
                        <Scissors className="w-3.5 h-3.5 text-teal-400" />
                        <span>Chỉnh sửa</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => onOpenFolder(entry.id)}
                        title="Mở thư mục chứa file"
                        aria-label="Mở thư mục chứa file"
                        className="p-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-zinc-300 transition-colors cursor-pointer"
                      >
                        <FolderOpen className="w-4 h-4" />
                      </button>
                      <button
                        type="button"
                        disabled={Boolean(exportLock)}
                        onClick={() => {
                          if (exportLock) return;
                          onDelete(entry, true);
                        }}
                        title={
                          exportLock
                            ? exportLock.tooltip
                            : "Xóa thẻ và xóa file video trên đĩa"
                        }
                        aria-label={
                          exportLock
                            ? `Không thể xóa video ${entry.fileName} khi đang xuất`
                            : "Xóa thẻ và xóa file video trên đĩa"
                        }
                        className={`p-1.5 rounded-lg border transition-colors ${
                          exportLock
                            ? "bg-white/[0.02] border-white/[0.06] text-zinc-600 opacity-45 cursor-not-allowed"
                            : "bg-white/[0.04] border-white/[0.07] hover:bg-rose-500/15 hover:border-rose-500/30 hover:text-rose-300 text-zinc-500 cursor-pointer"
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
        <div className="sticky bottom-4 z-30 rounded-2xl bg-[#111520]/95 backdrop-blur-md border border-white/[0.12] shadow-2xl px-4 py-3 flex items-center justify-between gap-3 flex-wrap">
          <div className="text-xs text-zinc-200 flex items-center gap-2 flex-wrap">
            <span>
              Đã chọn{" "}
              <strong className="font-mono text-teal-300">
                {selectedEntries.length}
              </strong>{" "}
              video
            </span>
            {selectedEntries.length > 0 && (
              <span className="text-zinc-400 font-mono">
                ({formatBytes(selectedTotalBytes)})
              </span>
            )}
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={exitSelectionMode}
              className="px-3 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs font-medium text-zinc-300 cursor-pointer"
            >
              Hủy chọn
            </button>
            <button
              type="button"
              disabled={selectedEntries.length === 0 || bulkBusy}
              onClick={() => setBulkConfirmOpen(true)}
              className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 disabled:opacity-45 text-xs font-semibold text-white cursor-pointer disabled:cursor-not-allowed"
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

      {/* Playback Modal */}
      {playingEntry && (
        <div
          onClick={() => setPlayingEntry(null)}
          className="fixed inset-0 z-50 bg-black/80 backdrop-blur-md flex items-center justify-center p-4"
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby={playerTitleId}
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-4xl rounded-2xl bg-[#111520] border border-white/[0.1] shadow-2xl overflow-hidden"
          >
            <div className="flex items-center justify-between px-5 py-3.5 border-b border-white/[0.07] bg-[#0D1017]">
              <div className="flex items-center gap-2.5 min-w-0">
                <span
                  className={`text-[10px] font-mono font-bold px-1.5 py-0.5 rounded border shrink-0 ${
                    playingEntry.isExternal
                      ? "bg-amber-500/20 text-amber-300 border-amber-500/35"
                      : platformMeta(playingEntry.platform).badgeClass
                  }`}
                >
                  {playingEntry.isExternal
                    ? "NGOÀI"
                    : platformMeta(playingEntry.platform).tag}
                </span>
                <h2 id={playerTitleId} className="text-sm font-semibold text-zinc-100 truncate">
                  {playingEntry.channelName} — {playingEntry.fileName}
                </h2>
              </div>
              <button
                type="button"
                onClick={() => setPlayingEntry(null)}
                aria-label="Đóng trình phát"
                className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.07] transition-colors cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="relative bg-black aspect-video w-full flex items-center justify-center">
              {playbackError ? (
                <div className="p-6 text-center space-y-3 max-w-md">
                  <div className="text-sm font-medium text-zinc-200">
                    Trình phát mặc định không hỗ trợ định dạng hoặc codec của file này
                  </div>
                  <div className="text-xs text-zinc-400">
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
                      className="px-3.5 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-semibold text-white cursor-pointer"
                    >
                      Mở trong Chỉnh sửa
                    </button>
                    <button
                      type="button"
                      onClick={() => onOpenFolder(playingEntry.id)}
                      className="px-3.5 py-1.5 rounded-lg bg-white/[0.08] hover:bg-white/[0.14] text-xs text-zinc-200 cursor-pointer"
                    >
                      Mở thư mục
                    </button>
                  </div>
                </div>
              ) : (
                <video
                  src={`http://127.0.0.1:${previewPort}/recordings/${encodeURIComponent(playingEntry.id)}`}
                  controls
                  autoPlay
                  preload="auto"
                  playsInline
                  muted={discreetMode}
                  onError={() => setPlaybackError(true)}
                  className="w-full h-full object-contain"
                />
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
