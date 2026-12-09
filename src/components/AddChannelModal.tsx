import { useMemo, useState } from "react";
import { Layers, Plus, X } from "lucide-react";
import type {
  BulkAddResult,
  EnginePreference,
  PlatformSpec,
  ResolutionCap,
} from "../types";

interface AddChannelModalProps {
  open: boolean;
  supportedPlatforms: PlatformSpec[];
  onClose: () => void;
  onAdd: (
    url: string,
    displayName: string | null,
    resolution: ResolutionCap | null,
    engine: EnginePreference | null
  ) => Promise<void>;
  onAddBulk: (
    urls: string[],
    resolution: ResolutionCap | null,
    engine: EnginePreference | null
  ) => Promise<BulkAddResult>;
}

export function AddChannelModal({
  open,
  supportedPlatforms,
  onClose,
  onAdd,
  onAddBulk,
}: AddChannelModalProps) {
  const [mode, setMode] = useState<"single" | "bulk">("single");
  const [url, setUrl] = useState("");
  const [bulkUrls, setBulkUrls] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [resolution, setResolution] = useState<ResolutionCap | "">("");
  const [engine, setEngine] = useState<EnginePreference | "">("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [bulkResult, setBulkResult] = useState<BulkAddResult | null>(null);

  const groupedPlatforms = useMemo(() => {
    const map = new Map<string, PlatformSpec[]>();
    for (const p of supportedPlatforms) {
      const list = map.get(p.category) ?? [];
      list.push(p);
      map.set(p.category, list);
    }
    return Array.from(map.entries());
  }, [supportedPlatforms]);

  if (!open) return null;

  const handleClose = () => {
    setError(null);
    setBulkResult(null);
    onClose();
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setBulkResult(null);

    if (mode === "single") {
      if (!url.trim()) {
        setError("Vui lòng dán đường dẫn livestream.");
        return;
      }
      setSubmitting(true);
      try {
        await onAdd(
          url.trim(),
          displayName.trim() || null,
          resolution ? (resolution as ResolutionCap) : null,
          engine ? (engine as EnginePreference) : null
        );
        setUrl("");
        setDisplayName("");
        setResolution("");
        setEngine("");
        handleClose();
      } catch (err) {
        setError(typeof err === "string" ? err : String(err));
      } finally {
        setSubmitting(false);
      }
      return;
    }

    const lines = bulkUrls
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter(Boolean);
    if (lines.length === 0) {
      setError("Vui lòng dán ít nhất 1 đường dẫn (mỗi dòng 1 link).");
      return;
    }
    setSubmitting(true);
    try {
      const res = await onAddBulk(
        lines,
        resolution ? (resolution as ResolutionCap) : null,
        engine ? (engine as EnginePreference) : null
      );
      setBulkResult(res);
      if (res.skipped.length === 0) {
        setBulkUrls("");
        handleClose();
      }
    } catch (err) {
      setError(typeof err === "string" ? err : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-2xl rounded-xl bg-slate-900 border border-slate-700/80 shadow-2xl overflow-hidden max-h-[90vh] flex flex-col">
        <div className="flex items-center justify-between px-5 py-4 border-b border-slate-800 shrink-0">
          <div className="flex items-center gap-3">
            <h2 className="text-base font-semibold text-slate-100">
              Thêm kênh theo dõi tự động
            </h2>
            <div className="flex rounded-lg bg-slate-950 p-0.5 border border-slate-800 text-xs">
              <button
                type="button"
                onClick={() => {
                  setMode("single");
                  setError(null);
                  setBulkResult(null);
                }}
                className={`px-2.5 py-1 rounded-md cursor-pointer transition-colors ${
                  mode === "single"
                    ? "bg-teal-600 text-white font-medium"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                1 kênh
              </button>
              <button
                type="button"
                onClick={() => {
                  setMode("bulk");
                  setError(null);
                  setBulkResult(null);
                }}
                className={`flex items-center gap-1 px-2.5 py-1 rounded-md cursor-pointer transition-colors ${
                  mode === "bulk"
                    ? "bg-teal-600 text-white font-medium"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <Layers className="w-3 h-3" />
                <span>Hàng loạt</span>
              </button>
            </div>
          </div>

          <button
            onClick={handleClose}
            className="p-1 rounded-md text-slate-400 hover:text-slate-200 hover:bg-slate-800 cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="p-5 space-y-4 overflow-y-auto">
          {mode === "single" ? (
            <>
              <div>
                <label className="block text-xs font-medium text-slate-300 mb-1.5">
                  Link URL phòng live / kênh streamer / luồng trực tiếp (.m3u8, .flv, rtmp://)
                </label>
                <input
                  type="text"
                  autoFocus
                  value={url}
                  onChange={(e) => setUrl(e.target.value)}
                  placeholder="VD: chaturbate.com/..., youtube.com/@..., twitch.tv/..., kick.com/..., tiktok.com/@..."
                  className="w-full px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-sm text-slate-100 placeholder:text-slate-500 focus:outline-none focus:border-teal-500"
                />
              </div>

              <div>
                <label className="block text-xs font-medium text-slate-300 mb-1.5">
                  Tên hiển thị (tùy chọn)
                </label>
                <input
                  type="text"
                  value={displayName}
                  onChange={(e) => setDisplayName(e.target.value)}
                  placeholder="Tự lấy theo URL nếu để trống"
                  className="w-full px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-sm text-slate-100 placeholder:text-slate-500 focus:outline-none focus:border-teal-500"
                />
              </div>
            </>
          ) : (
            <div>
              <label className="block text-xs font-medium text-slate-300 mb-1.5">
                Danh sách URL (mỗi dòng 1 đường dẫn)
              </label>
              <textarea
                rows={6}
                autoFocus
                value={bulkUrls}
                onChange={(e) => setBulkUrls(e.target.value)}
                placeholder={`https://chaturbate.com/streamer1/\nhttps://stripchat.com/streamer2\nhttps://www.youtube.com/@MixiGaming360\nhttps://kick.com/xqc\nhttps://www.tiktok.com/@username`}
                className="w-full px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-xs font-mono text-slate-100 placeholder:text-slate-600 focus:outline-none focus:border-teal-500"
              />
            </div>
          )}

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label className="block text-xs font-medium text-slate-300 mb-1.5">
                Độ phân giải tối đa
              </label>
              <select
                value={resolution}
                onChange={(e) =>
                  setResolution(e.target.value as ResolutionCap | "")
                }
                className="w-full px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-sm text-slate-100 focus:outline-none focus:border-teal-500"
              >
                <option value="">Theo cài đặt mặc định</option>
                <option value="1080p">Tối đa 1080p (Full HD)</option>
                <option value="720p">Tối đa 720p (HD)</option>
                <option value="480p">Tối đa 480p</option>
                <option value="360p">Tối đa 360p</option>
              </select>
            </div>

            <div>
              <label className="block text-xs font-medium text-slate-300 mb-1.5">
                Engine bắt luồng
              </label>
              <select
                value={engine}
                onChange={(e) =>
                  setEngine(e.target.value as EnginePreference | "")
                }
                className="w-full px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-sm text-slate-100 focus:outline-none focus:border-teal-500"
              >
                <option value="">Tự động (yt-dlp + fallback Streamlink)</option>
                <option value="ytDlp">Chỉ dùng yt-dlp</option>
                <option value="streamlink">Ưu tiên Streamlink</option>
                <option value="directFfmpeg">Luồng trực tiếp (FFmpeg)</option>
              </select>
            </div>
          </div>

          {groupedPlatforms.length > 0 && (
            <div className="rounded-lg bg-slate-950/70 border border-slate-800 p-3 space-y-2">
              <div className="text-[11px] font-medium text-slate-300">
                Hỗ trợ sẵn {supportedPlatforms.length} nhóm nền tảng livestream phổ biến:
              </div>
              <div className="space-y-1.5 text-[11px] text-slate-400">
                {groupedPlatforms.map(([cat, list]) => (
                  <div key={cat} className="flex items-start gap-2 flex-wrap">
                    <span className="text-slate-300 font-medium shrink-0">
                      {cat}:
                    </span>
                    <span>{list.map((p) => p.label).join(", ")}</span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {error && (
            <div className="px-3 py-2 rounded-lg bg-rose-500/15 border border-rose-500/30 text-xs text-rose-300">
              {error}
            </div>
          )}

          {bulkResult && (
            <div className="px-3 py-2.5 rounded-lg bg-slate-950 border border-slate-700 text-xs space-y-1">
              <div className="text-emerald-300 font-medium">
                Đã thêm thành công {bulkResult.added.length} kênh.
              </div>
              {bulkResult.skipped.length > 0 && (
                <div className="text-amber-300 space-y-0.5">
                  <div>Bỏ qua {bulkResult.skipped.length} dòng:</div>
                  <ul className="list-disc pl-4 text-[11px] text-slate-400 max-h-24 overflow-y-auto">
                    {bulkResult.skipped.map((s, idx) => (
                      <li key={idx}>{s}</li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}

          <div className="flex items-center justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={handleClose}
              className="px-4 py-2 rounded-lg text-sm text-slate-300 hover:bg-slate-800 cursor-pointer"
            >
              Đóng
            </button>
            <button
              type="submit"
              disabled={submitting}
              className="flex items-center gap-1.5 px-4 py-2 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:opacity-50 text-sm font-medium text-white cursor-pointer"
            >
              <Plus className="w-4 h-4" />
              <span>
                {submitting
                  ? "Đang thêm..."
                  : mode === "bulk"
                  ? "Thêm danh sách kênh"
                  : "Theo dõi & tự quay"}
              </span>
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
