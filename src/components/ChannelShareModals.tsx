import { useEffect, useId, useMemo, useRef, useState } from "react";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  AlertCircle,
  Check,
  CheckCircle2,
  Copy,
  Download,
  FileJson,
  FolderOpen,
  Search,
  Upload,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { useEscapeKey } from "../hooks/useEscapeKey";
import { engineLabel, formatError, platformMeta } from "../lib/format";
import type {
  Channel,
  ChannelGroup,
  ChannelImportPreview,
  ChannelImportResult,
  Platform,
} from "../types";

interface ExportChannelsModalProps {
  open: boolean;
  channels: Channel[];
  groups: ChannelGroup[];
  onClose: () => void;
}

export function ExportChannelsModal({
  open,
  channels,
  groups,
  onClose,
}: ExportChannelsModalProps) {
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [search, setSearch] = useState("");
  const [platformFilter, setPlatformFilter] = useState<Platform | "all">("all");
  const [includeAvatars, setIncludeAvatars] = useState(false);
  const [includeGroups, setIncludeGroups] = useState(true);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [feedback, setFeedback] = useState<{
    type: "ok" | "err";
    text: string;
  } | null>(null);
  const wasOpenRef = useRef(false);
  const copyTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    if (!open) {
      wasOpenRef.current = false;
      return;
    }
    if (!wasOpenRef.current) {
      wasOpenRef.current = true;
      setSelectedIds(new Set(channels.map((c) => c.id)));
      setSearch("");
      setPlatformFilter("all");
      setIncludeAvatars(false);
      setIncludeGroups(true);
      setCopied(false);
      setFeedback(null);
      return;
    }
    const validIds = new Set(channels.map((c) => c.id));
    setSelectedIds((prev) => {
      let changed = false;
      const next = new Set<string>();
      for (const id of prev) {
        if (validIds.has(id)) {
          next.add(id);
        } else {
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, [open, channels]);

  const exportTitleId = useId();
  useEscapeKey(open, onClose);

  const presentPlatforms = useMemo(
    () => Array.from(new Set(channels.map((c) => c.platform))),
    [channels]
  );

  const channelGroupNameMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const g of groups) {
      for (const cid of g.channelIds) {
        if (!map.has(cid)) {
          map.set(cid, g.name);
        }
      }
    }
    return map;
  }, [groups]);

  const visibleChannels = useMemo(() => {
    const q = search.trim().toLowerCase();
    return channels.filter((c) => {
      if (platformFilter !== "all" && c.platform !== platformFilter) {
        return false;
      }
      if (!q) return true;
      return (
        c.displayName.toLowerCase().includes(q) ||
        c.url.toLowerCase().includes(q) ||
        c.streamerSlug.toLowerCase().includes(q)
      );
    });
  }, [channels, search, platformFilter]);

  if (!open) return null;

  const toggleOne = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const selectVisible = () => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      for (const c of visibleChannels) next.add(c.id);
      return next;
    });
  };

  const deselectVisible = () => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      for (const c of visibleChannels) next.delete(c.id);
      return next;
    });
  };

  const handleSaveFile = async () => {
    const ids = Array.from(selectedIds);
    if (ids.length === 0) {
      setFeedback({ type: "err", text: "Vui lòng chọn ít nhất 1 kênh để xuất." });
      return;
    }
    const today = new Date().toISOString().slice(0, 10);
    let chosenPath: string | string[] | null;
    try {
      chosenPath = await saveDialog({
        defaultPath: `streamvault-channels-${today}.json`,
        filters: [{ name: "StreamVault Channels JSON", extensions: ["json"] }],
        title: "Lưu file chia sẻ danh sách kênh",
      });
    } catch (err) {
      setFeedback({ type: "err", text: formatError(err) });
      return;
    }
    if (typeof chosenPath !== "string" || !chosenPath.trim()) return;

    setBusy(true);
    setFeedback(null);
    try {
      const count = await api.exportChannelsToFile(
        chosenPath,
        ids,
        includeAvatars,
        includeGroups
      );
      setFeedback({
        type: "ok",
        text: `Đã xuất ${count} kênh ra file thành công. Bạn có thể gửi file này cho máy khác để Nạp.`,
      });
    } catch (err) {
      setFeedback({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setBusy(false);
    }
  };

  const handleCopyJson = async () => {
    const ids = Array.from(selectedIds);
    if (ids.length === 0) {
      setFeedback({ type: "err", text: "Vui lòng chọn ít nhất 1 kênh để xuất." });
      return;
    }
    setBusy(true);
    setFeedback(null);
    try {
      const json = await api.exportChannelsBundle(
        ids,
        includeAvatars,
        includeGroups
      );
      await navigator.clipboard.writeText(json);
      setCopied(true);
      setFeedback({
        type: "ok",
        text: `Đã copy mã chia sẻ gồm ${ids.length} kênh vào clipboard.`,
      });
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        copyTimerRef.current = null;
        setCopied(false);
      }, 2500);
    } catch (err) {
      setFeedback({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-[var(--sv-overlay)] backdrop-blur-sm flex items-center justify-center p-4 sv-backdrop-in"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={exportTitleId}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-2xl max-h-[88vh] rounded-[16px] sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl flex flex-col overflow-hidden sv-modal-in"
      >
        <div className="px-5 py-4 border-b border-[var(--sv-border)] flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-[var(--sv-accent-soft)] border border-[var(--sv-accent-line)] flex items-center justify-center text-[var(--sv-accent)]">
              <Download className="w-4 h-4" />
            </div>
            <div>
              <h2 id={exportTitleId} className="text-sm font-semibold text-[var(--sv-ink)]">
                Xuất danh sách kênh để chia sẻ
              </h2>
              <p className="text-[11px] text-[var(--sv-ink-3)]">
                Xuất URL, tên hiển thị, nhóm kênh và cấu hình riêng từng kênh (không bao gồm cookies hay video).
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng cửa sổ xuất danh sách kênh"
            className="p-1.5 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card-hover)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 border-b border-[var(--sv-border)] bg-[var(--sv-bg-well)]">
          <div className="flex items-center gap-2 flex-wrap">
            <div className="relative flex-1 min-w-[200px]">
              <Search className="w-3.5 h-3.5 text-[var(--sv-ink-3)] absolute left-3 top-1/2 -translate-y-1/2" />
              <input
                type="text"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder="Tìm tên kênh hoặc URL..."
                className="w-full pl-8 pr-3 py-1.5 rounded-lg sv-input text-xs"
              />
            </div>
            <select
              value={platformFilter}
              onChange={(e) =>
                setPlatformFilter(e.target.value as Platform | "all")
              }
              className="rounded-lg sv-input text-xs"
            >
              <option value="all">Tất cả nền tảng ({channels.length})</option>
              {presentPlatforms.map((p) => (
                <option key={p} value={p}>
                  {platformMeta(p).label}
                </option>
              ))}
            </select>
            <button
              type="button"
              onClick={selectVisible}
              className="px-2.5 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer"
            >
              Chọn tất cả
            </button>
            <button
              type="button"
              onClick={deselectVisible}
              className="px-2.5 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[11px] text-[var(--sv-ink-3)] cursor-pointer"
            >
              Bỏ chọn
            </button>
          </div>

          <div className="space-y-1.5">
            <label className="flex items-center gap-2 text-xs text-[var(--sv-ink-2)] cursor-pointer select-none">
              <input
                type="checkbox"
                checked={includeGroups}
                onChange={(e) => setIncludeGroups(e.target.checked)}
                className="accent-teal-500 cursor-pointer"
              />
              <span>Kèm cấu trúc nhóm kênh</span>
              <span className="text-[11px] text-[var(--sv-ink-3)]">
                ({groups.length > 0 ? `${groups.length} nhóm hiện có` : "Hiện chưa có nhóm nào"})
              </span>
            </label>
            <label className="flex items-center gap-2 text-xs text-[var(--sv-ink-2)] cursor-pointer select-none">
              <input
                type="checkbox"
                checked={includeAvatars}
                onChange={(e) => setIncludeAvatars(e.target.checked)}
                className="accent-teal-500 cursor-pointer"
              />
              <span>Kèm ảnh đại diện kênh</span>
              <span className="text-[11px] text-[var(--sv-ink-3)]">
                (Mặc định tắt để file/mã chia sẻ siêu nhẹ chỉ vài KB)
              </span>
            </label>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-4 space-y-1.5 min-h-[180px]">
          {visibleChannels.length === 0 ? (
            <div className="text-center py-8 text-xs text-[var(--sv-ink-3)]">
              Không có kênh nào khớp bộ lọc.
            </div>
          ) : (
            visibleChannels.map((ch) => {
              const checked = selectedIds.has(ch.id);
              const meta = platformMeta(ch.platform);
              const groupName = channelGroupNameMap.get(ch.id);
              return (
                <label
                  key={ch.id}
                  className={`flex items-center gap-3 px-3 py-2 rounded-lg border cursor-pointer transition-colors ${
                    checked
                      ? "bg-[var(--sv-glass-card)] border-[var(--sv-accent-line)]"
                      : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] opacity-65"
                  }`}
                >
                  <input
                    type="checkbox"
                    checked={checked}
                    onChange={() => toggleOne(ch.id)}
                    className="accent-teal-500 cursor-pointer shrink-0"
                  />
                  <span
                    className={`text-[10px] font-medium px-1.5 py-0.5 rounded border whitespace-nowrap shrink-0 ${meta.badgeClass}`}
                  >
                    {meta.label}
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2 flex-wrap">
                      <span className="text-xs font-medium text-[var(--sv-ink)] truncate">
                        {ch.displayName}
                      </span>
                      {groupName && includeGroups && (
                        <span className="text-[10px] px-1.5 py-0.2 rounded bg-[var(--sv-accent-soft)] text-[var(--sv-accent)] border border-teal-500/25 truncate max-w-[160px]">
                          {groupName}
                        </span>
                      )}
                      {!ch.enabled && (
                        <span className="text-[10px] px-1.5 py-0.2 rounded bg-[var(--sv-bg-well)] text-[var(--sv-ink-3)] border border-zinc-700">
                          Tạm dừng
                        </span>
                      )}
                      {ch.avatarImages.length > 0 && includeAvatars && (
                        <span className="text-[10px] text-[var(--sv-accent)]/80">
                          +{ch.avatarImages.length} ảnh
                        </span>
                      )}
                    </div>
                    <div className="text-[11px] font-mono text-[var(--sv-ink-3)] truncate">
                      {ch.url}
                    </div>
                  </div>
                  <div className="text-[10.5px] font-mono text-[var(--sv-ink-3)] shrink-0 hidden sm:block">
                    {ch.resolutionOverride ?? "Mặc định"} •{" "}
                    {engineLabel(ch.engineOverride)}
                  </div>
                </label>
              );
            })
          )}
        </div>

        <div className="px-5 py-3.5 border-t border-[var(--sv-border)] bg-[var(--sv-bg-well)] space-y-2.5">
          {feedback && (
            <div
              className={`rounded-lg px-3 py-2 text-xs flex items-center gap-2 border ${
                feedback.type === "ok"
                  ? "bg-emerald-500/10 border-emerald-500/30 text-[var(--sv-ok)]"
                  : "bg-rose-500/10 border-rose-500/30 text-[var(--sv-rec)]"
              }`}
            >
              {feedback.type === "ok" ? (
                <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
              ) : (
                <AlertCircle className="w-3.5 h-3.5 shrink-0" />
              )}
              <span>{feedback.text}</span>
            </div>
          )}

          <div className="flex items-center justify-between gap-3 flex-wrap">
            <span className="text-xs text-[var(--sv-ink-3)]">
              Đã chọn{" "}
              <strong className="text-[var(--sv-accent)] font-num">
                {selectedIds.size}
              </strong>{" "}
              / {channels.length} kênh
            </span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={handleCopyJson}
                disabled={busy || selectedIds.size === 0}
                className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] disabled:opacity-45 text-xs font-medium text-[var(--sv-ink-2)] transition-colors cursor-pointer"
              >
                {copied ? (
                  <Check className="w-3.5 h-3.5 text-[var(--sv-ok)]" />
                ) : (
                  <Copy className="w-3.5 h-3.5" />
                )}
                <span>{copied ? "Đã copy mã" : "Copy mã chia sẻ"}</span>
              </button>
              <button
                type="button"
                onClick={handleSaveFile}
                disabled={busy || selectedIds.size === 0}
                className="flex items-center gap-1.5 px-4 py-2 rounded-lg sv-btn-primary disabled:opacity-45 text-xs font-semibold text-white transition-colors cursor-pointer"
              >
                <FileJson className="w-3.5 h-3.5" />
                <span>Lưu thành file .json</span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

interface ImportChannelsModalProps {
  open: boolean;
  onClose: () => void;
}

export function ImportChannelsModal({
  open,
  onClose,
}: ImportChannelsModalProps) {
  const [rawText, setRawText] = useState("");
  const [sourceLabel, setSourceLabel] = useState<string | null>(null);
  const [preview, setPreview] = useState<ChannelImportPreview | null>(null);
  const [selectedIndices, setSelectedIndices] = useState<Set<number>>(new Set());
  const [overwriteDuplicates, setOverwriteDuplicates] = useState(false);
  const [applyGroups, setApplyGroups] = useState(true);
  const [loadingPreview, setLoadingPreview] = useState(false);
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<ChannelImportResult | null>(null);

  useEffect(() => {
    if (!open) return;
    setRawText("");
    setSourceLabel(null);
    setPreview(null);
    setSelectedIndices(new Set());
    setOverwriteDuplicates(false);
    setApplyGroups(true);
    setError(null);
    setResult(null);
  }, [open]);

  const importTitleId = useId();
  useEscapeKey(open, onClose);

  if (!open) return null;

  const applyPreview = (p: ChannelImportPreview) => {
    setPreview(p);
    setSelectedIndices(
      new Set(p.items.filter((i) => i.valid).map((i) => i.index))
    );
  };

  const handlePickFile = async () => {
    let selected: string | string[] | null;
    try {
      selected = await openDialog({
        directory: false,
        multiple: false,
        filters: [
          { name: "StreamVault Channels / Text", extensions: ["json", "txt"] },
        ],
        title: "Chọn file chia sẻ danh sách kênh",
      });
    } catch (err) {
      setError(formatError(err));
      return;
    }
    if (typeof selected !== "string" || !selected.trim()) return;

    setLoadingPreview(true);
    setError(null);
    setResult(null);
    try {
      const p = await api.previewChannelsImport(selected, true);
      setSourceLabel(selected);
      applyPreview(p);
    } catch (err) {
      setPreview(null);
      setError(typeof err === "string" ? err : String(err));
    } finally {
      setLoadingPreview(false);
    }
  };

  const handleParseText = async (textOverride?: string) => {
    const content = textOverride ?? rawText;
    if (!content.trim()) {
      setError("Hãy chọn file .json hoặc dán mã chia sẻ / danh sách URL vào ô bên trên.");
      return;
    }
    setLoadingPreview(true);
    setError(null);
    setResult(null);
    try {
      const p = await api.previewChannelsImport(content, false);
      setSourceLabel("Mã dán trực tiếp");
      applyPreview(p);
    } catch (err) {
      setPreview(null);
      setError(typeof err === "string" ? err : String(err));
    } finally {
      setLoadingPreview(false);
    }
  };

  const handleConfirmImport = async () => {
    if (!preview) return;
    const chosen = preview.items.filter(
      (i) => i.valid && selectedIndices.has(i.index)
    );
    if (chosen.length === 0) {
      setError("Chưa có kênh hợp lệ nào được chọn để nạp.");
      return;
    }
    setImporting(true);
    setError(null);
    try {
      const res = await api.importChannelsBundle(
        chosen,
        overwriteDuplicates,
        applyGroups ? preview.groups : []
      );
      setResult(res);
    } catch (err) {
      setError(typeof err === "string" ? err : String(err));
    } finally {
      setImporting(false);
    }
  };

  const toggleIndex = (idx: number) => {
    setSelectedIndices((prev) => {
      const next = new Set(prev);
      if (next.has(idx)) next.delete(idx);
      else next.add(idx);
      return next;
    });
  };

  const actionableCount = preview
    ? preview.items.filter(
        (i) =>
          i.valid &&
          selectedIndices.has(i.index) &&
          (!i.isDuplicate || overwriteDuplicates)
      ).length
    : 0;

  return (
    <div
      className="fixed inset-0 z-50 bg-[var(--sv-overlay)] backdrop-blur-sm flex items-center justify-center p-4 sv-backdrop-in"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={importTitleId}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-2xl max-h-[88vh] rounded-[16px] sv-glass-float border border-[var(--sv-border-strong)] shadow-2xl flex flex-col overflow-hidden sv-modal-in"
      >
        <div className="px-5 py-4 border-b border-[var(--sv-border)] flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-[var(--sv-accent-soft)] border border-[var(--sv-accent-line)] flex items-center justify-center text-[var(--sv-accent)]">
              <Upload className="w-4 h-4" />
            </div>
            <div>
              <h2 id={importTitleId} className="text-sm font-semibold text-[var(--sv-ink)]">
                Nạp danh sách kênh được chia sẻ
              </h2>
              <p className="text-[11px] text-[var(--sv-ink-3)]">
                Chọn file `.json` được xuất từ máy khác hoặc dán trực tiếp mã JSON / danh sách link.
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng cửa sổ nạp danh sách kênh"
            className="p-1.5 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card-hover)] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 border-b border-[var(--sv-border)] bg-[var(--sv-bg-well)]">
          <div className="flex items-center gap-2.5 flex-wrap">
            <button
              type="button"
              onClick={handlePickFile}
              disabled={loadingPreview || importing}
              className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-teal-600/20 hover:bg-teal-600/30 border border-[var(--sv-accent-line)] text-xs font-medium text-[var(--sv-accent)] transition-colors cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5" />
              <span>Chọn file .json từ máy</span>
            </button>
            {sourceLabel && (
              <span className="text-[11px] font-mono text-[var(--sv-ink-3)] truncate max-w-[360px]">
                Nguồn: {sourceLabel}
              </span>
            )}
          </div>

          <div className="space-y-1.5">
            <textarea
              rows={3}
              value={rawText}
              onChange={(e) => setRawText(e.target.value)}
              onPaste={(e) => {
                const pasted = e.clipboardData.getData("text");
                if (pasted.trim().startsWith("{") || pasted.trim().startsWith("[")) {
                  setTimeout(() => void handleParseText(pasted), 30);
                }
              }}
              placeholder='Hoặc dán mã JSON chia sẻ ({"format":"streamvault-channels",...}) hoặc mỗi dòng 1 URL vào đây...'
              className="w-full px-3 py-2 rounded-lg sv-input text-xs font-mono resize-y"
            />
            <div className="flex items-center justify-between gap-2">
              <label className="flex items-center gap-2 text-xs text-[var(--sv-ink-2)] cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={overwriteDuplicates}
                  onChange={(e) => setOverwriteDuplicates(e.target.checked)}
                  className="accent-teal-500 cursor-pointer"
                />
                <span>Cập nhật tên & cấu hình nếu kênh đã tồn tại</span>
              </label>
              <button
                type="button"
                onClick={() => void handleParseText()}
                disabled={loadingPreview || importing || !rawText.trim()}
                className="px-3 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] disabled:opacity-45 text-xs font-medium text-[var(--sv-ink-2)] cursor-pointer"
              >
                {loadingPreview ? "Đang đọc..." : "Kiểm tra mã dán"}
              </button>
            </div>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-4 space-y-2 min-h-[170px]">
          {!preview ? (
            <div className="text-center py-8 text-xs text-[var(--sv-ink-3)]">
              Chọn file `.json` hoặc dán mã chia sẻ ở trên để xem trước danh sách kênh trước khi nạp.
            </div>
          ) : (
            <>
              <div className="flex items-center justify-between gap-2 text-[11px] pb-1 flex-wrap">
                <div className="flex items-center gap-2 flex-wrap">
                  <span className="px-2 py-0.5 rounded bg-emerald-500/15 text-[var(--sv-ok)] border border-emerald-500/30 font-num">
                    {preview.newCount} mới
                  </span>
                  <span className="px-2 py-0.5 rounded bg-amber-500/15 text-[var(--sv-pend)] border border-amber-500/30 font-num">
                    {preview.duplicateCount} trùng URL
                  </span>
                  {preview.groups.length > 0 && (
                    <span className="px-2 py-0.5 rounded bg-[var(--sv-accent-soft)] text-[var(--sv-accent)] border border-[var(--sv-accent-line)] font-num">
                      {preview.groups.length} nhóm
                    </span>
                  )}
                  {preview.invalidCount > 0 && (
                    <span className="px-2 py-0.5 rounded bg-rose-500/15 text-[var(--sv-rec)] border border-rose-500/30 font-num">
                      {preview.invalidCount} lỗi
                    </span>
                  )}
                </div>
                <span className="text-[var(--sv-ink-3)] font-num">
                  Tổng: {preview.totalCount} kênh
                </span>
              </div>

              {preview.groups.length > 0 && (
                <label className="flex items-center gap-2 text-xs text-[var(--sv-ink-2)] cursor-pointer select-none px-1 pb-1">
                  <input
                    type="checkbox"
                    checked={applyGroups}
                    onChange={(e) => setApplyGroups(e.target.checked)}
                    className="accent-teal-500 cursor-pointer"
                  />
                  <span>
                    Khôi phục cấu trúc nhóm kênh ({preview.groups.length} nhóm)
                  </span>
                </label>
              )}

              {preview.items.map((item) => {
                const checked = item.valid && selectedIndices.has(item.index);
                const meta = item.platform ? platformMeta(item.platform) : null;
                return (
                  <label
                    key={item.index}
                    className={`flex items-center gap-3 px-3 py-2 rounded-lg border transition-colors ${
                      !item.valid
                        ? "bg-rose-500/5 border-rose-500/25 opacity-75"
                        : checked
                        ? "bg-[var(--sv-glass-card)] border-[var(--sv-accent-line)] cursor-pointer"
                        : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] opacity-65 cursor-pointer"
                    }`}
                  >
                    <input
                      type="checkbox"
                      disabled={!item.valid}
                      checked={checked}
                      onChange={() => toggleIndex(item.index)}
                      className="accent-teal-500 cursor-pointer shrink-0 disabled:cursor-not-allowed"
                    />
                    {meta ? (
                      <span
                        className={`text-[10px] font-medium px-1.5 py-0.5 rounded border whitespace-nowrap shrink-0 ${meta.badgeClass}`}
                      >
                        {meta.label}
                      </span>
                    ) : (
                      <span className="text-[10px] font-mono font-bold px-1.5 py-0.5 rounded border shrink-0 bg-rose-500/15 text-[var(--sv-rec)] border-rose-500/30">
                        ERR
                      </span>
                    )}
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2 flex-wrap">
                        <span className="text-xs font-medium text-[var(--sv-ink)] truncate">
                          {item.displayName}
                        </span>
                        {!item.valid ? (
                          <span className="text-[10px] text-[var(--sv-rec)]">
                            {item.error ?? "Không hợp lệ"}
                          </span>
                        ) : item.isDuplicate ? (
                          <span className="text-[10px] px-1.5 py-0.2 rounded bg-amber-500/15 text-[var(--sv-pend)] border border-amber-500/30">
                            {overwriteDuplicates ? "Sẽ cập nhật đè" : "Đã có (bỏ qua)"}
                          </span>
                        ) : (
                          <span className="text-[10px] px-1.5 py-0.2 rounded bg-emerald-500/15 text-[var(--sv-ok)] border border-emerald-500/30">
                            Mới
                          </span>
                        )}
                        {item.groupName && applyGroups && (
                          <span className="text-[10px] px-1.5 py-0.2 rounded bg-[var(--sv-accent-soft)] text-[var(--sv-accent)] border border-teal-500/25 truncate max-w-[160px]">
                            {item.groupName}
                          </span>
                        )}
                        {item.avatarsCount > 0 && (
                          <span className="text-[10px] text-[var(--sv-accent)]/80">
                            +{item.avatarsCount} ảnh
                          </span>
                        )}
                      </div>
                      <div className="text-[11px] font-mono text-[var(--sv-ink-3)] truncate">
                        {item.normalizedUrl ?? item.rawUrl}
                      </div>
                    </div>
                  </label>
                );
              })}
            </>
          )}
        </div>

        <div className="px-5 py-3.5 border-t border-[var(--sv-border)] bg-[var(--sv-bg-well)] space-y-2.5">
          {error && (
            <div className="rounded-lg px-3 py-2 text-xs flex items-center gap-2 border bg-rose-500/10 border-rose-500/30 text-[var(--sv-rec)]">
              <AlertCircle className="w-3.5 h-3.5 shrink-0" />
              <span>{error}</span>
            </div>
          )}

          {result && (
            <div className="rounded-lg px-3 py-2 text-xs flex items-center gap-2 border bg-emerald-500/10 border-emerald-500/30 text-[var(--sv-ok)]">
              <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
              <span>
                Hoàn tất: đã thêm mới <strong>{result.addedCount}</strong> kênh
                {result.updatedCount > 0
                  ? `, cập nhật ${result.updatedCount} kênh`
                  : ""}
                {result.skippedCount > 0
                  ? `, bỏ qua ${result.skippedCount} kênh`
                  : ""}
                {result.groupsAddedCount > 0
                  ? `, tạo ${result.groupsAddedCount} nhóm`
                  : ""}
                {result.groupsUpdatedCount > 0
                  ? `, cập nhật ${result.groupsUpdatedCount} nhóm`
                  : ""}
                .
              </span>
            </div>
          )}

          <div className="flex items-center justify-end gap-2">
            <button
              type="button"
              onClick={onClose}
              className="px-3.5 py-2 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs font-medium text-[var(--sv-ink-2)] cursor-pointer"
            >
              {result ? "Đóng" : "Hủy"}
            </button>
            <button
              type="button"
              onClick={handleConfirmImport}
              disabled={importing || loadingPreview || actionableCount === 0}
              className="flex items-center gap-1.5 px-4 py-2 rounded-lg sv-btn-primary disabled:opacity-45 text-xs font-semibold text-white transition-colors cursor-pointer disabled:cursor-not-allowed"
            >
              <Upload className="w-3.5 h-3.5" />
              <span>
                {importing
                  ? "Đang nạp..."
                  : `Nạp ${actionableCount} kênh`}
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
