import { useCallback, useId, useMemo, useState } from "react";
import { Layers, Plus, Radio, X } from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import type {
  BulkAddResult,
  EnginePreference,
  PlatformSpec,
  RecordMode,
  ResolutionCap,
} from "../types";

interface AddChannelModalProps {
  open: boolean;
  supportedPlatforms: PlatformSpec[];
  defaultRecordMode: RecordMode;
  onClose: () => void;
  onAdd: (
    url: string,
    displayName: string | null,
    resolution: ResolutionCap | null,
    engine: EnginePreference | null,
    recordMode: RecordMode | null
  ) => Promise<void>;
  onAddBulk: (
    urls: string[],
    resolution: ResolutionCap | null,
    engine: EnginePreference | null,
    recordMode: RecordMode | null
  ) => Promise<BulkAddResult>;
}

export function AddChannelModal({
  open,
  supportedPlatforms,
  defaultRecordMode,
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
  const [recordMode, setRecordMode] = useState<RecordMode | "">("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [bulkResult, setBulkResult] = useState<BulkAddResult | null>(null);

  const urlInputId = useId();
  const displayNameId = useId();
  const bulkUrlsId = useId();
  const resolutionId = useId();
  const engineId = useId();
  const recordModeId = useId();

  const handleClose = useCallback(() => {
    setError(null);
    setBulkResult(null);
    onClose();
  }, [onClose]);

  useEscapeKey(open, handleClose);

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
          engine ? (engine as EnginePreference) : null,
          recordMode ? (recordMode as RecordMode) : null
        );
        setUrl("");
        setDisplayName("");
        setResolution("");
        setEngine("");
        setRecordMode("");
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
        engine ? (engine as EnginePreference) : null,
        recordMode ? (recordMode as RecordMode) : null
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
    <div
      onClick={handleClose}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-md flex items-center justify-center p-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-labelledby="add-channel-title"
        className="w-full max-w-2xl rounded-2xl bg-[#111520] border border-white/[0.1] shadow-2xl overflow-hidden max-h-[90vh] flex flex-col"
      >
        {/* Header */}
        <div className="flex items-center justify-between px-5 py-4 border-b border-white/[0.07] bg-[#0D1017] shrink-0 gap-3 flex-wrap">
          <div className="flex items-center gap-3">
            <div className="w-8 h-8 rounded-lg bg-teal-500/15 border border-teal-500/30 flex items-center justify-center">
              <Radio className="w-4 h-4 text-teal-400" />
            </div>
            <div>
              <h2
                id="add-channel-title"
                className="text-[15px] font-semibold text-zinc-100"
              >
                Thêm kênh theo dõi
              </h2>
            </div>

            <div className="flex rounded-lg bg-[#090B10] p-0.5 border border-white/[0.08] text-xs ml-1">
              <button
                type="button"
                onClick={() => {
                  setMode("single");
                  setError(null);
                  setBulkResult(null);
                }}
                className={`px-2.5 py-1 rounded-md cursor-pointer transition-colors ${
                  mode === "single"
                    ? "bg-teal-600 text-white font-medium shadow-sm"
                    : "text-zinc-400 hover:text-zinc-200"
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
                    ? "bg-teal-600 text-white font-medium shadow-sm"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                <Layers className="w-3 h-3" />
                <span>Hàng loạt</span>
              </button>
            </div>
          </div>

          <button
            type="button"
            onClick={handleClose}
            aria-label="Đóng hộp thoại"
            className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.07] transition-colors cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="p-5 space-y-4 overflow-y-auto">
          {mode === "single" ? (
            <>
              <div>
                <label
                  htmlFor={urlInputId}
                  className="block text-xs font-medium text-zinc-300 mb-1.5"
                >
                  Đường dẫn livestream / kênh / luồng trực tiếp (.m3u8, .flv, rtmp://)
                </label>
                <input
                  id={urlInputId}
                  type="text"
                  autoFocus
                  value={url}
                  onChange={(e) => setUrl(e.target.value)}
                  placeholder="VD: youtube.com/@..., twitch.tv/..., kick.com/..., tiktok.com/@..."
                  className="w-full px-3.5 py-2.5 rounded-lg sv-input text-sm placeholder:text-zinc-500"
                />
              </div>

              <div>
                <label
                  htmlFor={displayNameId}
                  className="block text-xs font-medium text-zinc-300 mb-1.5"
                >
                  Tên hiển thị <span className="text-zinc-500">(tùy chọn)</span>
                </label>
                <input
                  id={displayNameId}
                  type="text"
                  value={displayName}
                  onChange={(e) => setDisplayName(e.target.value)}
                  placeholder="Tự lấy theo URL nếu để trống"
                  className="w-full px-3.5 py-2.5 rounded-lg sv-input text-sm placeholder:text-zinc-500"
                />
              </div>
            </>
          ) : (
            <div>
              <label
                htmlFor={bulkUrlsId}
                className="block text-xs font-medium text-zinc-300 mb-1.5"
              >
                Danh sách URL <span className="text-zinc-500">(mỗi dòng 1 đường dẫn)</span>
              </label>
              <textarea
                id={bulkUrlsId}
                rows={6}
                autoFocus
                value={bulkUrls}
                onChange={(e) => setBulkUrls(e.target.value)}
                placeholder={`https://www.youtube.com/@MixiGaming360\nhttps://twitch.tv/shroud\nhttps://kick.com/xqc\nhttps://www.tiktok.com/@username`}
                className="w-full px-3.5 py-2.5 rounded-lg sv-input text-xs font-mono placeholder:text-zinc-600"
              />
            </div>
          )}

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div>
              <label
                htmlFor={resolutionId}
                className="block text-xs font-medium text-zinc-300 mb-1.5"
              >
                Độ phân giải tối đa
              </label>
              <select
                id={resolutionId}
                value={resolution}
                onChange={(e) =>
                  setResolution(e.target.value as ResolutionCap | "")
                }
                className="w-full px-3 py-2 rounded-lg sv-input text-xs cursor-pointer"
              >
                <option value="">Theo cài đặt mặc định</option>
                <option value="best">Cao nhất (Gốc)</option>
                <option value="1080p">Tối đa 1080p (Full HD)</option>
                <option value="720p">Tối đa 720p (HD)</option>
                <option value="480p">Tối đa 480p</option>
                <option value="360p">Tối đa 360p</option>
              </select>
            </div>

            <div>
              <label
                htmlFor={engineId}
                className="block text-xs font-medium text-zinc-300 mb-1.5"
              >
                Engine bắt luồng
              </label>
              <select
                id={engineId}
                value={engine}
                onChange={(e) =>
                  setEngine(e.target.value as EnginePreference | "")
                }
                className="w-full px-3 py-2 rounded-lg sv-input text-xs cursor-pointer"
              >
                <option value="">Tự động (yt-dlp + fallback)</option>
                <option value="ytDlp">Chỉ dùng yt-dlp</option>
                <option value="streamlink">Ưu tiên Streamlink</option>
                <option value="directFfmpeg">Luồng trực tiếp (FFmpeg)</option>
              </select>
            </div>

            <div>
              <label
                htmlFor={recordModeId}
                className="block text-xs font-medium text-zinc-300 mb-1.5"
              >
                Chế độ khi phát hiện live
              </label>
              <select
                id={recordModeId}
                value={recordMode}
                onChange={(e) =>
                  setRecordMode(e.target.value as RecordMode | "")
                }
                className="w-full px-3 py-2 rounded-lg sv-input text-xs cursor-pointer"
              >
                <option value="">
                  Mặc định (
                  {defaultRecordMode === "askApproval" ? "Hỏi duyệt" : "Tự quay"}
                  )
                </option>
                <option value="askApproval">Hỏi duyệt trước khi ghi</option>
                <option value="auto">Tự động ghi hình ngay</option>
              </select>
            </div>
          </div>

          {groupedPlatforms.length > 0 && (
            <div className="rounded-xl sv-well p-3.5 space-y-2">
              <div className="text-[11px] font-semibold text-zinc-300">
                Hỗ trợ sẵn {supportedPlatforms.length} nền tảng livestream phổ biến
              </div>
              <div className="space-y-1.5 text-[11px] text-zinc-400 leading-relaxed">
                {groupedPlatforms.map(([cat, list]) => (
                  <div key={cat} className="flex items-start gap-2 flex-wrap">
                    <span className="text-zinc-300 font-medium shrink-0">
                      {cat}:
                    </span>
                    <span>{list.map((p) => p.label).join(", ")}</span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {error && (
            <div className="px-3.5 py-2.5 rounded-lg bg-rose-500/12 border border-rose-500/30 text-xs text-rose-300">
              {error}
            </div>
          )}

          {bulkResult && (
            <div className="px-3.5 py-2.5 rounded-lg sv-well text-xs space-y-1">
              <div className="text-emerald-300 font-medium">
                Đã thêm thành công {bulkResult.added.length} kênh.
              </div>
              {bulkResult.skipped.length > 0 && (
                <div className="text-amber-300 space-y-0.5">
                  <div>Bỏ qua {bulkResult.skipped.length} dòng:</div>
                  <ul className="list-disc pl-4 text-[11px] text-zinc-400 max-h-24 overflow-y-auto">
                    {bulkResult.skipped.map((s, idx) => (
                      <li key={idx}>{s}</li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}

          <div className="flex items-center justify-end gap-2 pt-3 border-t border-white/[0.06]">
            <button
              type="button"
              onClick={handleClose}
              className="px-4 py-2 rounded-lg text-xs font-medium text-zinc-300 hover:bg-white/[0.06] transition-colors cursor-pointer"
            >
              Đóng
            </button>
            <button
              type="submit"
              disabled={submitting}
              className="flex items-center gap-1.5 px-4 py-2 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:opacity-50 text-xs font-semibold text-white shadow-[0_1px_12px_rgba(20,184,166,0.28)] transition-colors cursor-pointer"
            >
              <Plus className="w-4 h-4" />
              <span>
                {submitting
                  ? "Đang thêm..."
                  : mode === "bulk"
                  ? "Thêm danh sách kênh"
                  : "Thêm kênh theo dõi"}
              </span>
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
