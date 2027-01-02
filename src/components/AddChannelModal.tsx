import { useCallback, useId, useMemo, useState } from "react";
import { Layers, Plus, Radio, X } from "lucide-react";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { formatError } from "../lib/format";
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
    if (submitting) return;
    setError(null);
    setBulkResult(null);
    setUrl("");
    setBulkUrls("");
    setDisplayName("");
    setResolution("");
    setEngine("");
    setRecordMode("");
    setMode("single");
    onClose();
  }, [onClose, submitting]);

  useEscapeKey(open && !submitting, handleClose);

  const visiblePlatforms = useMemo(
    () =>
      supportedPlatforms.filter(
        (p) =>
          p.category !== "Mở rộng (18+)" ||
          p.id === "chaturbate" ||
          p.id === "cam4" ||
          p.id === "camSoda"
      ),
    [supportedPlatforms]
  );

  const groupedPlatforms = useMemo(() => {
    const map = new Map<string, PlatformSpec[]>();
    for (const p of visiblePlatforms) {
      const list = map.get(p.category) ?? [];
      list.push(p);
      map.set(p.category, list);
    }
    return Array.from(map.entries());
  }, [visiblePlatforms]);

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
        setError(formatError(err));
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
        setError(null);
        setResolution("");
        setEngine("");
        setRecordMode("");
        onClose();
      } else {
        // Keep only failed/skipped URLs so re-submitting doesn't duplicate already-added channels.
        setBulkUrls(res.skipped.map((s) => s.split(" — ")[0].trim()).join("\n"));
      }
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      onClick={handleClose}
      className="fixed inset-0 z-50 bg-[var(--sv-overlay)] flex items-center justify-center p-4 sv-backdrop-in"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-labelledby="add-channel-title"
        className="w-full max-w-2xl rounded-[16px] sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl overflow-hidden max-h-[90vh] flex flex-col sv-modal-in"
      >
        {/* Header */}
        <div className="flex items-center justify-between px-5 py-4 border-b border-[var(--sv-border)] sv-glass-float shrink-0 gap-3 flex-wrap">
          <div className="flex items-center gap-3">
            <div className="w-8 h-8 rounded-lg sv-icon-box flex items-center justify-center">
              <Radio className="w-4 h-4 text-[var(--sv-accent)]" />
            </div>
            <div>
              <h2
                id="add-channel-title"
                className="text-[15px] font-semibold text-[var(--sv-ink)]"
              >
                Thêm kênh theo dõi
              </h2>
            </div>

            <div className="flex rounded-lg bg-[var(--sv-bg-well)] p-0.5 border border-[var(--sv-border)] text-xs ml-1">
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
                    : "text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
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
                    : "text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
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
            className="p-1.5 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card-hover)] transition-colors cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="p-5 space-y-4 max-h-[calc(100vh-140px)] overflow-y-auto">
          {mode === "single" ? (
            <>
              <div>
                <label
                  htmlFor={urlInputId}
                  className="block text-xs font-medium text-[var(--sv-ink-2)] mb-1.5"
                >
                  Đường dẫn livestream / kênh / luồng trực tiếp (.m3u8, .flv, rtmp://)
                </label>
                <input
                  id={urlInputId}
                  type="text"
                  autoFocus
                  value={url}
                  onChange={(e) => {
                    setUrl(e.target.value);
                    if (error) setError(null);
                  }}
                  placeholder="VD: youtube.com/@..., twitch.tv/..., kick.com/..., tiktok.com/@..."
                  className="w-full px-3.5 py-2.5 rounded-lg sv-input text-sm placeholder:text-[var(--sv-ink-3)]"
                />
              </div>

              <div>
                <label
                  htmlFor={displayNameId}
                  className="block text-xs font-medium text-[var(--sv-ink-2)] mb-1.5"
                >
                  Tên hiển thị <span className="text-[var(--sv-ink-3)]">(tùy chọn)</span>
                </label>
                <input
                  id={displayNameId}
                  type="text"
                  value={displayName}
                  onChange={(e) => setDisplayName(e.target.value)}
                  placeholder="Tự lấy theo URL nếu để trống"
                  className="w-full px-3.5 py-2.5 rounded-lg sv-input text-sm placeholder:text-[var(--sv-ink-3)]"
                />
              </div>
            </>
          ) : (
            <div>
              <label
                htmlFor={bulkUrlsId}
                className="block text-xs font-medium text-[var(--sv-ink-2)] mb-1.5"
              >
                Danh sách URL <span className="text-[var(--sv-ink-3)]">(mỗi dòng 1 đường dẫn)</span>
              </label>
              <textarea
                id={bulkUrlsId}
                rows={6}
                autoFocus
                value={bulkUrls}
                onChange={(e) => setBulkUrls(e.target.value)}
                placeholder={`https://www.youtube.com/@MixiGaming360\nhttps://twitch.tv/shroud\nhttps://kick.com/xqc\nhttps://www.tiktok.com/@username`}
                className="w-full px-3.5 py-2.5 rounded-lg sv-input text-xs font-mono placeholder:text-[var(--sv-ink-3)]"
              />
            </div>
          )}

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div>
              <label
                htmlFor={resolutionId}
                className="block text-xs font-medium text-[var(--sv-ink-2)] mb-1.5"
              >
                Độ phân giải tối đa
              </label>
              <select
                id={resolutionId}
                value={resolution}
                onChange={(e) =>
                  setResolution(e.target.value as ResolutionCap | "")
                }
                className="w-full rounded-lg sv-input text-xs"
              >
                <option value="">Theo mặc định</option>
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
                className="block text-xs font-medium text-[var(--sv-ink-2)] mb-1.5"
              >
                Engine bắt luồng
              </label>
              <select
                id={engineId}
                value={engine}
                onChange={(e) =>
                  setEngine(e.target.value as EnginePreference | "")
                }
                className="w-full rounded-lg sv-input text-xs"
              >
                <option value="">Tự động (yt-dlp)</option>
                <option value="ytDlp">Chỉ dùng yt-dlp</option>
                <option value="streamlink">Ưu tiên Streamlink</option>
                <option value="directFfmpeg">Luồng trực tiếp (FFmpeg)</option>
              </select>
            </div>

            <div>
              <label
                htmlFor={recordModeId}
                className="block text-xs font-medium text-[var(--sv-ink-2)] mb-1.5"
              >
                Chế độ khi phát hiện live
              </label>
              <select
                id={recordModeId}
                value={recordMode}
                onChange={(e) =>
                  setRecordMode(e.target.value as RecordMode | "")
                }
                className="w-full rounded-lg sv-input text-xs"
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
              <div className="text-[11px] font-semibold text-[var(--sv-ink-2)]">
                Hỗ trợ sẵn {visiblePlatforms.length} nền tảng livestream phổ biến
              </div>
              <div className="space-y-1.5 text-[11px] text-[var(--sv-ink-3)] leading-relaxed">
                {groupedPlatforms.map(([cat, list]) => (
                  <div key={cat} className="flex items-start gap-2 flex-wrap">
                    <span className="text-[var(--sv-ink-2)] font-medium shrink-0">
                      {cat}:
                    </span>
                    <span>{list.map((p) => p.label).join(", ")}</span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {error && (
            <div className="px-3.5 py-2.5 rounded-lg sv-banner sv-banner-rec text-xs">
              {error}
            </div>
          )}

          {bulkResult && (
            <div className="px-3.5 py-2.5 rounded-lg sv-well text-xs space-y-1">
              <div className="text-[var(--sv-ok)] font-medium">
                Đã thêm thành công {bulkResult.added.length} kênh.
              </div>
              {bulkResult.skipped.length > 0 && (
                <div className="text-[var(--sv-pend)] space-y-0.5">
                  <div>Bỏ qua {bulkResult.skipped.length} dòng:</div>
                  <ul className="list-disc pl-4 text-[11px] text-[var(--sv-ink-3)] max-h-24 overflow-y-auto">
                    {bulkResult.skipped.map((s, idx) => (
                      <li key={idx}>{s}</li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}

          <div className="flex items-center justify-end gap-2 pt-3 border-t border-[var(--sv-border)]">
            <button
              type="button"
              onClick={handleClose}
              className="px-4 py-2 rounded-lg text-xs font-medium text-[var(--sv-ink-2)] hover:bg-[var(--sv-glass-card)] transition-colors cursor-pointer"
            >
              Đóng
            </button>
            <button
              type="submit"
              disabled={submitting}
              className="flex items-center gap-1.5 px-4 py-2 rounded-lg sv-btn-primary disabled:opacity-50 text-xs font-semibold text-white shadow-[0_1px_12px_rgba(20,184,166,0.28)] transition-colors cursor-pointer"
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
