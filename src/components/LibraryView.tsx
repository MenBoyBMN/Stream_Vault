import { useEffect, useMemo, useState } from "react";
import {
  Clock,
  Film,
  FolderOpen,
  HardDrive,
  Play,
  Scissors,
  Search,
  Trash2,
  X,
} from "lucide-react";
import {
  formatBytes,
  formatDateTime,
  formatDuration,
  platformMeta,
} from "../lib/format";
import type { Platform, RecordingEntry } from "../types";

interface LibraryViewProps {
  recordings: RecordingEntry[];
  previewPort: number;
  discreetMode: boolean;
  onOpenFolder: (id: string) => void;
  onEdit: (entry: RecordingEntry) => void;
  onDelete: (entry: RecordingEntry, deleteFile: boolean) => void;
}

export function LibraryView({
  recordings,
  previewPort,
  discreetMode,
  onOpenFolder,
  onEdit,
  onDelete,
}: LibraryViewProps) {
  const [query, setQuery] = useState("");
  const [platformFilter, setPlatformFilter] = useState<Platform | "all">("all");
  const [playingEntry, setPlayingEntry] = useState<RecordingEntry | null>(null);

  useEffect(() => {
    if (!playingEntry) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setPlayingEntry(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [playingEntry]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return recordings.filter((r) => {
      if (platformFilter !== "all" && r.platform !== platformFilter) return false;
      if (!q) return true;
      return (
        r.channelName.toLowerCase().includes(q) ||
        r.fileName.toLowerCase().includes(q) ||
        r.streamerSlug.toLowerCase().includes(q)
      );
    });
  }, [recordings, query, platformFilter]);

  const totals = useMemo(() => {
    let duration = 0;
    let bytes = 0;
    for (const r of filtered) {
      duration += r.durationSecs || 0;
      bytes += r.fileSizeBytes || 0;
    }
    return { duration, bytes };
  }, [filtered]);

  return (
    <div className="space-y-5">
      {/* Header */}
      <div className="flex items-start justify-between gap-4 flex-wrap">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-zinc-50">
            Thư viện bản ghi
          </h1>
          <p className="text-xs text-zinc-400 mt-1">
            Quản lý toàn bộ video livestream đã đóng gói sang MP4/MKV và bản chỉnh sửa.
          </p>
        </div>

        {/* Summary pills */}
        {recordings.length > 0 && (
          <div className="flex items-center gap-2 flex-wrap">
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
          </div>
        )}
      </div>

      {/* Filter Toolbar */}
      {recordings.length > 0 && (
        <div className="flex items-center gap-2.5 flex-wrap">
          <div className="relative flex-1 min-w-[220px] max-w-sm">
            <Search className="w-3.5 h-3.5 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Tìm tên kênh hoặc tên file..."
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
              ? "Chưa có bản ghi nào"
              : "Không tìm thấy video khớp bộ lọc"}
          </div>
          <div className="text-xs text-zinc-500 mt-1.5 max-w-md mx-auto">
            {recordings.length === 0
              ? "Khi một buổi livestream kết thúc hoặc bạn bấm Ngừng quay, video MP4/MKV sẽ tự động xuất hiện tại đây."
              : "Thử thay đổi từ khóa tìm kiếm hoặc chọn nền tảng khác."}
          </div>
        </div>
      ) : (
        <div className="space-y-2.5">
          {filtered.map((entry) => {
            const pMeta = platformMeta(entry.platform);
            return (
              <article
                key={entry.id}
                className="group rounded-xl sv-card sv-card-interactive p-3.5 flex items-center justify-between gap-4 flex-wrap"
              >
                <div className="flex items-center gap-3.5 min-w-0 flex-1">
                  {/* 16:9 Video Poster Tile */}
                  <button
                    type="button"
                    onClick={() => setPlayingEntry(entry)}
                    title={`Phát lại ${entry.fileName}`}
                    className="relative w-32 aspect-video rounded-lg bg-gradient-to-br from-[#141926] via-[#0E121B] to-[#080A0F] border border-white/[0.08] overflow-hidden shrink-0 flex items-center justify-center cursor-pointer group/thumb"
                  >
                    <span
                      className={`absolute top-1.5 left-1.5 text-[9px] font-mono font-bold px-1.5 py-0.5 rounded border ${pMeta.badgeClass}`}
                    >
                      {pMeta.tag}
                    </span>
                    <div className="w-8 h-8 rounded-full bg-white/[0.08] group-hover/thumb:bg-teal-500 text-zinc-200 group-hover/thumb:text-white flex items-center justify-center transition-all duration-150 shadow-sm">
                      <Play className="w-3.5 h-3.5 fill-current ml-0.5" />
                    </div>
                    <span className="absolute bottom-1 right-1.5 px-1.5 py-0.5 rounded bg-black/75 text-[10px] font-mono tabular-nums text-zinc-200">
                      {formatDuration(entry.durationSecs)}
                    </span>
                  </button>

                  {/* Metadata */}
                  <div className="min-w-[220px] flex-1 space-y-1">
                    <div className="flex items-center gap-2 flex-wrap">
                      <span className="text-[15px] font-semibold text-zinc-100 truncate tracking-tight">
                        {entry.channelName}
                      </span>
                      {entry.isEdited ? (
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
                    </div>

                    <div className="flex items-center gap-3 text-xs text-zinc-400 flex-wrap font-mono tabular-nums">
                      <span>{formatBytes(entry.fileSizeBytes)}</span>
                      <span className="text-zinc-600">•</span>
                      <span>{formatDateTime(entry.startedAt)}</span>
                      <span className="text-zinc-600">•</span>
                      <span className="font-sans text-zinc-500">
                        {pMeta.label}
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
                    onClick={() => onDelete(entry, true)}
                    title="Xóa bản ghi và file trên đĩa"
                    aria-label="Xóa bản ghi và file trên đĩa"
                    className="p-1.5 rounded-lg bg-white/[0.04] border border-white/[0.07] hover:bg-rose-500/15 hover:border-rose-500/30 hover:text-rose-300 text-zinc-500 transition-colors cursor-pointer"
                  >
                    <Trash2 className="w-4 h-4" />
                  </button>
                </div>
              </article>
            );
          })}
        </div>
      )}

      {/* Playback Modal */}
      {playingEntry && (
        <div
          onClick={() => setPlayingEntry(null)}
          className="fixed inset-0 z-50 bg-black/80 backdrop-blur-md flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-4xl rounded-2xl bg-[#111520] border border-white/[0.1] shadow-2xl overflow-hidden"
          >
            <div className="flex items-center justify-between px-5 py-3.5 border-b border-white/[0.07] bg-[#0D1017]">
              <div className="flex items-center gap-2.5 min-w-0">
                <span
                  className={`text-[10px] font-mono font-bold px-1.5 py-0.5 rounded border shrink-0 ${
                    platformMeta(playingEntry.platform).badgeClass
                  }`}
                >
                  {platformMeta(playingEntry.platform).tag}
                </span>
                <div className="text-sm font-semibold text-zinc-100 truncate">
                  {playingEntry.channelName} — {playingEntry.fileName}
                </div>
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
            <div className="bg-black aspect-video w-full">
              <video
                src={`http://127.0.0.1:${previewPort}/recordings/${playingEntry.id}`}
                controls
                autoPlay
                muted={discreetMode}
                className="w-full h-full object-contain"
              />
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
