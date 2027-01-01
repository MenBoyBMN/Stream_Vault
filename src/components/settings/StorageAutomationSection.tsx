import { useEffect, useRef, useState } from "react";
import { FolderTree, Scissors, ShieldCheck, Trash2 } from "lucide-react";
import { ConfirmDialog } from "../ConfirmDialog";
import { api } from "../../lib/api";
import { formatBytes, formatError } from "../../lib/format";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { SvRefreshIcon } from "../icons/StreamVaultIcons";
import type {
  AppSettings,
  AutoPrunePreviewReport,
  FolderLayoutPreset,
} from "../../types";

const TEMPLATE_TOKENS = [
  { token: "{date}", label: "Ngày" },
  { token: "{time}", label: "Giờ" },
  { token: "{channel}", label: "Kênh" },
  { token: "{platform}", label: "Nền tảng" },
  { token: "{title}", label: "Tiêu đề" },
  { token: "{part}", label: "Part" },
  { token: "{res}", label: "Độ phân giải" },
] as const;

const SPLIT_MIN_PRESETS = [
  { value: 0, label: "Tắt" },
  { value: 30, label: "30 phút" },
  { value: 60, label: "60 phút" },
  { value: 120, label: "2 giờ" },
  { value: 180, label: "3 giờ" },
] as const;

const SPLIT_MB_PRESETS = [
  { value: 0, label: "Tắt" },
  { value: 1024, label: "1 GB" },
  { value: 2048, label: "2 GB" },
  { value: 4096, label: "4 GB" },
  { value: 8192, label: "8 GB" },
] as const;

interface StorageAutomationSectionProps {
  draft: AppSettings;
  onUpdateDraft: (updater: (prev: AppSettings) => AppSettings) => void;
}

export function StorageAutomationSection({
  draft,
  onUpdateDraft,
}: StorageAutomationSectionProps) {
  const preset: FolderLayoutPreset =
    draft.folderLayoutPreset ?? "platformChannel";
  const template = draft.filenameTemplate ?? "{date}_{time}_p{part}";
  const splitMins = draft.autoSplitMaxMinutes ?? 0;
  const splitMb = draft.autoSplitMaxMb ?? 0;
  const pruneEnabled = draft.autoPruneEnabled ?? false;
  const pruneTargetPct = draft.autoPruneTargetPercent ?? 90;
  const pruneAgeDays = draft.autoPruneMaxAgeDays ?? 0;

  const [previewPath, setPreviewPath] = useState("");
  const [prunePreview, setPrunePreview] =
    useState<AutoPrunePreviewReport | null>(null);
  const [loadingPrune, setLoadingPrune] = useState(false);
  const [confirmPruneOpen, setConfirmPruneOpen] = useState(false);
  const [runningPrune, setRunningPrune] = useState(false);
  const [pruneNotice, setPruneNotice] = useState<{
    type: "ok" | "err";
    text: string;
  } | null>(null);

  useEffect(() => {
    let active = true;
    const timer = window.setTimeout(() => {
      api
        .previewFilenameTemplate(draft.saveDir || null, preset, template)
        .then((res) => {
          if (active) setPreviewPath(res);
        })
        .catch(() => {});
    }, 150);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [draft.saveDir, preset, template]);

  const refreshPrunePreview = async () => {
    setLoadingPrune(true);
    try {
      const report = await api.previewAutoPrune();
      setPrunePreview(report);
    } catch (err) {
      setPruneNotice({ type: "err", text: formatError(err) });
    } finally {
      setLoadingPrune(false);
    }
  };

  const pruneMountRef = useRef(true);
  useEffect(() => {
    if (pruneMountRef.current) {
      pruneMountRef.current = false;
      void refreshPrunePreview();
      return;
    }
    const timer = window.setTimeout(() => {
      void refreshPrunePreview();
    }, 250);
    return () => window.clearTimeout(timer);
  }, [
    draft.maxFolderSizeGb,
    pruneEnabled,
    pruneTargetPct,
    pruneAgeDays,
  ]);

  const handleRunPruneNow = async () => {
    setRunningPrune(true);
    setPruneNotice(null);
    try {
      const res = await api.runAutoPruneNow();
      if (res.deletedCount > 0) {
        setPruneNotice({
          type: "ok",
          text: `Đã dọn ${res.deletedCount} video cũ, giải phóng ${formatBytes(res.freedBytes)}.`,
        });
      } else {
        setPruneNotice({
          type: "ok",
          text: "Không có video nào cần dọn theo quy tắc hiện tại.",
        });
      }
      await refreshPrunePreview();
    } catch (err) {
      setPruneNotice({ type: "err", text: formatError(err) });
    } finally {
      setRunningPrune(false);
    }
  };

  const appendToken = (token: string) => {
    onUpdateDraft((prev) => {
      const cur = (prev.filenameTemplate ?? "{date}_{time}_p{part}").trim();
      const next = cur ? `${cur}_${token}` : token;
      return { ...prev, filenameTemplate: next };
    });
  };

  return (
    <div className="space-y-4">
      {/* 1. Folder layout & Filename template */}
      <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
        <div className="p-4 flex items-start gap-3">
          <div className="w-8 h-8 rounded-[10px] sv-well flex items-center justify-center shrink-0 text-[var(--sv-accent)]">
            <FolderTree className="w-4 h-4" />
          </div>
          <div className="min-w-0 flex-1 space-y-3">
            <div>
              <h2 className="text-[13px] font-semibold text-[var(--sv-ink)]">
                Tên file & Cấu trúc thư mục
              </h2>
              <p className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                Tự động lọc ký tự cấm Windows và giới hạn độ dài để không lỗi đường dẫn.
              </p>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <label className="space-y-1">
                <span className="text-[11px] font-medium text-[var(--sv-ink-2)]">
                  Cấu trúc thư mục lưu
                </span>
                <select
                  aria-label="Cấu trúc thư mục lưu"
                  value={preset}
                  onChange={(e) =>
                    onUpdateDraft((prev) => ({
                      ...prev,
                      folderLayoutPreset: e.target.value as FolderLayoutPreset,
                    }))
                  }
                  className="w-full rounded-lg sv-input text-xs"
                >
                  <option value="platformChannel">
                    &lt;nền tảng&gt; / &lt;kênh&gt; (Mặc định)
                  </option>
                  <option value="channelOnly">&lt;kênh&gt;</option>
                  <option value="platformChannelYearMonth">
                    &lt;nền tảng&gt; / &lt;kênh&gt; / &lt;YYYY-MM&gt;
                  </option>
                </select>
              </label>

              <label className="space-y-1">
                <span className="text-[11px] font-medium text-[var(--sv-ink-2)]">
                  Mẫu tên file (không kèm .mp4)
                </span>
                <input
                  type="text"
                  aria-label="Mẫu tên file"
                  value={template}
                  onChange={(e) =>
                    onUpdateDraft((prev) => ({
                      ...prev,
                      filenameTemplate: e.target.value,
                    }))
                  }
                  placeholder="{date}_{time}_p{part}"
                  className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-mono"
                />
              </label>
            </div>

            <div className="flex items-center gap-1.5 flex-wrap">
              <span className="text-[10.5px] text-[var(--sv-ink-3)] mr-0.5">
                Chèn nhanh:
              </span>
              {TEMPLATE_TOKENS.map((t) => (
                <button
                  key={t.token}
                  type="button"
                  onClick={() => appendToken(t.token)}
                  title={`Chèn ${t.label}`}
                  className="px-2 py-0.5 rounded-md sv-well hover:border-[var(--sv-accent-line)] text-[10.5px] font-mono text-[var(--sv-ink-2)] hover:text-[var(--sv-accent)] transition-colors cursor-pointer"
                >
                  {t.token}
                </button>
              ))}
            </div>

            {previewPath && (
              <div className="rounded-[9px] sv-well px-3 py-2 text-[11px]">
                <div className="text-[10px] text-[var(--sv-ink-3)] mb-0.5">
                  Xem trước đường dẫn đầu ra:
                </div>
                <div className="font-mono text-[var(--sv-ink-2)] break-all">
                  {previewPath}
                </div>
              </div>
            )}
          </div>
        </div>
      </div>

      {/* 2. Auto-Split Zero-Drop */}
      <div className="rounded-[14px] sv-card overflow-hidden">
        <div className="p-4 flex items-start gap-3">
          <div className="w-8 h-8 rounded-[10px] sv-well flex items-center justify-center shrink-0 text-[var(--sv-accent)]">
            <Scissors className="w-4 h-4" />
          </div>
          <div className="min-w-0 flex-1 space-y-3">
            <div>
              <h2 className="text-[13px] font-semibold text-[var(--sv-ink)]">
                Tự động chia file liền mạch (Auto-Split Zero-Drop)
              </h2>
              <p className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                Cắt Part mới trên ranh giới phân đoạn .ts mà không ngắt FFmpeg (0 = Tắt). Chạm ngưỡng nào trước sẽ cắt trước.
              </p>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
              <div className="space-y-1.5">
                <label className="text-[11px] font-medium text-[var(--sv-ink-2)] flex items-center justify-between">
                  <span>Thời lượng tối đa mỗi Part (phút)</span>
                  <span className="font-num text-[var(--sv-ink-3)]">
                    {splitMins === 0 ? "Tắt" : `${splitMins}p`}
                  </span>
                </label>
                <input
                  type="number"
                  min={0}
                  max={1440}
                  aria-label="Thời lượng tối đa mỗi Part (phút)"
                  value={splitMins}
                  onChange={(e) =>
                    onUpdateDraft((prev) => ({
                      ...prev,
                      autoSplitMaxMinutes: Math.max(
                        0,
                        Math.min(1440, Math.floor(Number(e.target.value) || 0))
                      ),
                    }))
                  }
                  className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-num"
                />
                <div className="flex items-center gap-1 flex-wrap">
                  {SPLIT_MIN_PRESETS.map((p) => (
                    <button
                      key={p.value}
                      type="button"
                      onClick={() =>
                        onUpdateDraft((prev) => ({
                          ...prev,
                          autoSplitMaxMinutes: p.value,
                        }))
                      }
                      className={`px-2 py-0.5 rounded-md text-[10.5px] border transition-colors cursor-pointer ${
                        splitMins === p.value
                          ? "bg-[var(--sv-accent-soft)] border-[var(--sv-accent-line)] text-[var(--sv-accent)]"
                          : "sv-well border-transparent text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                      }`}
                    >
                      {p.label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="space-y-1.5">
                <label className="text-[11px] font-medium text-[var(--sv-ink-2)] flex items-center justify-between">
                  <span>Dung lượng tối đa mỗi Part (MB)</span>
                  <span className="font-num text-[var(--sv-ink-3)]">
                    {splitMb === 0 ? "Tắt" : `${splitMb} MB`}
                  </span>
                </label>
                <input
                  type="number"
                  min={0}
                  max={102400}
                  step={256}
                  aria-label="Dung lượng tối đa mỗi Part (MB)"
                  value={splitMb}
                  onChange={(e) =>
                    onUpdateDraft((prev) => ({
                      ...prev,
                      autoSplitMaxMb: Math.max(
                        0,
                        Math.min(102400, Math.floor(Number(e.target.value) || 0))
                      ),
                    }))
                  }
                  className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-num"
                />
                <div className="flex items-center gap-1 flex-wrap">
                  {SPLIT_MB_PRESETS.map((p) => (
                    <button
                      key={p.value}
                      type="button"
                      onClick={() =>
                        onUpdateDraft((prev) => ({
                          ...prev,
                          autoSplitMaxMb: p.value,
                        }))
                      }
                      className={`px-2 py-0.5 rounded-md text-[10.5px] border transition-colors cursor-pointer ${
                        splitMb === p.value
                          ? "bg-[var(--sv-accent-soft)] border-[var(--sv-accent-line)] text-[var(--sv-accent)]"
                          : "sv-well border-transparent text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                      }`}
                    >
                      {p.label}
                    </button>
                  ))}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      {/* 3. Auto-Prune Smart Disk Rotation */}
      <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
        <div className="p-4 flex items-center justify-between gap-4">
          <div className="flex items-start gap-3 min-w-0">
            <div className="w-8 h-8 rounded-[10px] sv-well flex items-center justify-center shrink-0 text-[var(--sv-accent)]">
              <ShieldCheck className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-[13px] font-semibold text-[var(--sv-ink)]">
                Xoay vòng đĩa thông minh (Auto-Prune)
              </h2>
              <p className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                Tự động xóa video ghi gốc cũ chưa Ghim khi vượt hạn mức thư mục (hoặc quá N ngày). Luôn bảo vệ video đã Ghim, Đã chỉnh sửa, Bên ngoài và Đang xuất.
              </p>
            </div>
          </div>
          <ToggleSwitch
            checked={pruneEnabled}
            onChange={(checked) =>
              onUpdateDraft((prev) => ({
                ...prev,
                autoPruneEnabled: checked,
              }))
            }
            ariaLabel="Bật xoay vòng đĩa thông minh (Auto-Prune)"
          />
        </div>

        <div className="p-4 space-y-3">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
            <label className="space-y-1">
              <span className="text-[11px] font-medium text-[var(--sv-ink-2)] flex items-center justify-between">
                <span>Mức dọn về khi đầy hạn mức (%)</span>
                <span className="font-num text-[var(--sv-ink-3)]">
                  {pruneTargetPct}%
                </span>
              </span>
              <input
                type="range"
                min={50}
                max={98}
                value={pruneTargetPct}
                onChange={(e) =>
                  onUpdateDraft((prev) => ({
                    ...prev,
                    autoPruneTargetPercent: Number(e.target.value),
                  }))
                }
                className="w-full accent-[var(--sv-accent)]"
              />
            </label>

            <label className="space-y-1">
              <span className="text-[11px] font-medium text-[var(--sv-ink-2)]">
                Tự xóa video quá số ngày (0 = Không giới hạn)
              </span>
              <input
                type="number"
                min={0}
                max={3650}
                aria-label="Tự xóa video quá số ngày"
                value={pruneAgeDays}
                onChange={(e) =>
                  onUpdateDraft((prev) => ({
                    ...prev,
                    autoPruneMaxAgeDays: Math.max(
                      0,
                      Math.min(3650, Math.floor(Number(e.target.value) || 0))
                    ),
                  }))
                }
                className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-num"
              />
            </label>
          </div>

          <div className="rounded-[10px] sv-well p-3 flex items-center justify-between gap-3 flex-wrap text-xs">
            <div className="space-y-0.5">
              {prunePreview ? (
                <>
                  <div className="text-[var(--sv-ink-2)]">
                    Có thể xoay vòng:{" "}
                    <strong className="font-num">
                      {prunePreview.eligibleCount} video (
                      {formatBytes(prunePreview.eligibleBytes)})
                    </strong>
                    {prunePreview.starredEligibleCount > 0 && (
                      <span className="text-[var(--sv-ink-3)] ml-1.5">
                        · {prunePreview.starredEligibleCount} từ kênh gắn sao
                        (xóa sau cùng)
                      </span>
                    )}
                  </div>
                  <div className="text-[11px] text-[var(--sv-ink-3)]">
                    Đang được bảo vệ: {prunePreview.protectedCount} video (
                    {formatBytes(prunePreview.protectedBytes)})
                  </div>
                </>
              ) : (
                <div className="text-[var(--sv-ink-3)]">
                  Đang tính toán thống kê bảo vệ...
                </div>
              )}
            </div>
            <div className="flex items-center gap-2 shrink-0">
              <button
                type="button"
                disabled={loadingPrune}
                onClick={() => void refreshPrunePreview()}
                className="sv-btn h-[28px] px-2.5 text-[11px]"
              >
                <SvRefreshIcon
                  className={`w-3 h-3 ${loadingPrune ? "animate-spin" : ""}`}
                />
                <span>Kiểm tra</span>
              </button>
              <button
                type="button"
                disabled={runningPrune}
                onClick={() => setConfirmPruneOpen(true)}
                className="sv-btn h-[28px] px-2.5 text-[11px]"
              >
                <Trash2 className="w-3 h-3" />
                <span>{runningPrune ? "Đang dọn..." : "Chạy dọn ngay"}</span>
              </button>
            </div>
          </div>

          <ConfirmDialog
            open={confirmPruneOpen}
            title="Xác nhận dọn xoay vòng ngay"
            description="Các video cũ không ghim, chưa chỉnh sửa và không bị khóa sẽ bị xóa vĩnh viễn theo ngưỡng đang lưu trong hệ thống. Bạn có chắc muốn tiếp tục?"
            confirmLabel="Dọn ngay"
            danger
            busy={runningPrune}
            onCancel={() => {
              if (!runningPrune) setConfirmPruneOpen(false);
            }}
            onConfirm={() => {
              setConfirmPruneOpen(false);
              void handleRunPruneNow();
            }}
          />

          {pruneNotice && (
            <div
              className={`rounded-lg px-3 py-2 text-[11px] border ${
                pruneNotice.type === "ok"
                  ? "bg-emerald-500/10 border-emerald-500/25 text-[var(--sv-ok)]"
                  : "bg-rose-500/10 border-rose-500/25 text-[var(--sv-rec)]"
              }`}
            >
              {pruneNotice.text}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
