import { useMemo, useState } from "react";
import { Film, FolderOpen, Play, Search, Trash2, X } from "lucide-react";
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
  onDelete: (entry: RecordingEntry, deleteFile: boolean) => void;
}

export function LibraryView({
  recordings,
  previewPort,
  discreetMode,
  onOpenFolder,
  onDelete,
}: LibraryViewProps) {
  const [query, setQuery] = useState("");
  const [platformFilter, setPlatformFilter] = useState<Platform | "all">("all");
  const [playingEntry, setPlayingEntry] = useState<RecordingEntry | null>(null);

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

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-3 flex-wrap">
        <div>
          <h1 className="text-xl font-semibold text-slate-100">
            Thư viện video đã quay
          </h1>
          <p className="text-xs text-slate-400 mt-0.5">
            Tất cả bản ghi đã được đóng gói hoàn chỉnh sang MP4/MKV.
          </p>
        </div>

        <div className="flex items-center gap-2">
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Tìm tên kênh hoặc file..."
              className="pl-8 pr-3 py-1.5 rounded-lg bg-slate-900 border border-slate-700 text-xs text-slate-100 placeholder:text-slate-500 focus:outline-none focus:border-teal-500"
            />
          </div>

          <select
            value={platformFilter}
            onChange={(e) =>
              setPlatformFilter(e.target.value as Platform | "all")
            }
            className="px-3 py-1.5 rounded-lg bg-slate-900 border border-slate-700 text-xs text-slate-200 focus:outline-none focus:border-teal-500"
          >
            <option value="all">Tất cả nền tảng</option>
            {Array.from(new Set(recordings.map((r) => r.platform))).map((p) => (
              <option key={p} value={p}>
                {platformMeta(p).label}
              </option>
            ))}
          </select>
        </div>
      </div>

      {filtered.length === 0 ? (
        <div className="rounded-xl border border-dashed border-slate-800 bg-slate-900/40 p-12 text-center">
          <Film className="w-8 h-8 text-slate-600 mx-auto mb-2" />
          <div className="text-sm text-slate-300 font-medium">
            Chưa có bản ghi nào
          </div>
          <div className="text-xs text-slate-500 mt-1">
            Khi một buổi livestream kết thúc hoặc bạn bấm Ngừng, video sẽ xuất hiện tại đây.
          </div>
        </div>
      ) : (
        <div className="space-y-2.5">
          {filtered.map((entry) => {
            const pMeta = platformMeta(entry.platform);
            return (
              <div
                key={entry.id}
                className="rounded-xl bg-slate-900/90 border border-slate-800 p-4 flex items-center justify-between gap-4 flex-wrap"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2 flex-wrap">
                    <span
                      className={`text-[11px] font-semibold px-2 py-0.5 rounded border ${pMeta.badgeClass}`}
                    >
                      {pMeta.tag}
                    </span>
                    <span className="text-sm font-semibold text-slate-100">
                      {entry.channelName}
                    </span>
                    <span className="text-xs px-2 py-0.5 rounded bg-slate-800 text-slate-300 font-mono">
                      Part #{entry.partNumber}
                    </span>
                    {entry.resolution && (
                      <span className="text-xs px-2 py-0.5 rounded bg-teal-500/10 text-teal-300 border border-teal-500/20 font-mono">
                        {entry.resolution}
                      </span>
                    )}
                  </div>
                  <div className="mt-1.5 flex items-center gap-4 text-xs text-slate-400 flex-wrap font-mono">
                    <span>{formatDuration(entry.durationSecs)}</span>
                    <span>{formatBytes(entry.fileSizeBytes)}</span>
                    <span>{formatDateTime(entry.startedAt)}</span>
                  </div>
                  <div className="mt-1 text-[11px] text-slate-500 truncate max-w-2xl">
                    {entry.filePath}
                  </div>
                </div>

                <div className="flex items-center gap-2 shrink-0">
                  <button
                    onClick={() => setPlayingEntry(entry)}
                    className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-medium text-white cursor-pointer"
                  >
                    <Play className="w-3.5 h-3.5 fill-current" />
                    <span>Phát lại</span>
                  </button>
                  <button
                    onClick={() => onOpenFolder(entry.id)}
                    title="Mở thư mục chứa file"
                    className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-slate-800 hover:bg-slate-700 text-xs text-slate-200 cursor-pointer"
                  >
                    <FolderOpen className="w-3.5 h-3.5" />
                    <span>Thư mục</span>
                  </button>
                  <button
                    onClick={() => onDelete(entry, true)}
                    title="Xóa bản ghi và file trên đĩa"
                    className="p-1.5 rounded-lg bg-slate-800 hover:bg-rose-500/20 hover:text-rose-300 text-slate-400 cursor-pointer"
                  >
                    <Trash2 className="w-4 h-4" />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {playingEntry && (
        <div className="fixed inset-0 z-50 bg-black/80 backdrop-blur-sm flex items-center justify-center p-4">
          <div className="w-full max-w-4xl rounded-xl bg-slate-900 border border-slate-700 shadow-2xl overflow-hidden">
            <div className="flex items-center justify-between px-5 py-3.5 border-b border-slate-800">
              <div className="text-sm font-semibold text-slate-100 truncate">
                {playingEntry.channelName} — {playingEntry.fileName}
              </div>
              <button
                onClick={() => setPlayingEntry(null)}
                className="p-1.5 rounded-lg text-slate-400 hover:text-slate-100 hover:bg-slate-800 cursor-pointer"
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
