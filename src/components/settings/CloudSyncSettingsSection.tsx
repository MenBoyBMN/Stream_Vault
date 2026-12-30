import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  CheckCircle2,
  Cloud,
  Download,
  FolderOpen,
  Link2,
  Loader2,
  RefreshCw,
  Terminal,
  Trash2,
  Unlink,
} from "lucide-react";
import { api } from "../../lib/api";
import { formatError } from "../../lib/format";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import type {
  CloudFolderLayout,
  CloudSyncMode,
  CloudSyncSettings,
  CloudSyncTrigger,
  RcloneAuthStatus,
} from "../../types";

const DEFAULT_CLOUD_SETTINGS: CloudSyncSettings = {
  mode: "disabled",
  trigger: "editedOnly",
  remoteName: "gdrive",
  remoteBaseFolder: "StreamVault",
  localDriveDir: null,
  folderLayout: "platformChannel",
  maxConcurrentUploads: 1,
  bandwidthLimitMbps: 0,
  deleteLocalAfterUpload: false,
  postProcessCommand: null,
};

interface CloudSyncSettingsSectionProps {
  value: CloudSyncSettings | undefined;
  onChange: (next: CloudSyncSettings) => void;
}

export function CloudSyncSettingsSection({
  value,
  onChange,
}: CloudSyncSettingsSectionProps) {
  const cfg = value ?? DEFAULT_CLOUD_SETTINGS;
  const [authStatus, setAuthStatus] = useState<RcloneAuthStatus | null>(null);
  const [checking, setChecking] = useState(false);
  const [downloading, setDownloading] = useState(false);
  const [connecting, setConnecting] = useState(false);
  const [disconnecting, setDisconnecting] = useState(false);
  const [feedback, setFeedback] = useState<{
    type: "ok" | "err";
    text: string;
  } | null>(null);

  const update = (patch: Partial<CloudSyncSettings>) => {
    onChange({ ...cfg, ...patch });
  };

  const refreshRcloneStatus = async () => {
    setChecking(true);
    try {
      const st = await api.getRcloneStatus(cfg.remoteName);
      setAuthStatus(st);
    } catch (err) {
      setFeedback({ type: "err", text: formatError(err) });
    } finally {
      setChecking(false);
    }
  };

  useEffect(() => {
    if (cfg.mode === "rcloneDrive") {
      void refreshRcloneStatus();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [cfg.mode]);

  const handleDownloadRclone = async () => {
    setDownloading(true);
    setFeedback(null);
    try {
      const ver = await api.downloadRclone();
      await refreshRcloneStatus();
      setFeedback({ type: "ok", text: `Đã cài đặt rclone: ${ver}` });
    } catch (err) {
      setFeedback({ type: "err", text: formatError(err) });
    } finally {
      setDownloading(false);
    }
  };

  const handleConnectDrive = async () => {
    setConnecting(true);
    setFeedback({
      type: "ok",
      text: "Đang mở trình duyệt để bạn đăng nhập Google Drive...",
    });
    try {
      const st = await api.connectGdriveRclone(cfg.remoteName);
      setAuthStatus(st);
      setFeedback({
        type: "ok",
        text: `Đã kết nối Google Drive thành công (remote: ${st.remoteName}).`,
      });
    } catch (err) {
      setFeedback({ type: "err", text: formatError(err) });
    } finally {
      setConnecting(false);
    }
  };

  const handleDisconnectDrive = async () => {
    setDisconnecting(true);
    setFeedback(null);
    try {
      const st = await api.disconnectGdriveRclone(cfg.remoteName);
      setAuthStatus(st);
      setFeedback({ type: "ok", text: "Đã ngắt kết nối Google Drive." });
    } catch (err) {
      setFeedback({ type: "err", text: formatError(err) });
    } finally {
      setDisconnecting(false);
    }
  };

  const handlePickLocalDriveDir = async () => {
    try {
      const picked = await openDialog({
        directory: true,
        multiple: false,
        title: "Chọn thư mục Google Drive Desktop (vd: G:\\My Drive\\StreamVault)",
      });
      if (typeof picked === "string" && picked.trim()) {
        update({ localDriveDir: picked.trim() });
      }
    } catch (err) {
      setFeedback({ type: "err", text: formatError(err) });
    }
  };

  const modes: { id: CloudSyncMode; title: string; desc: string }[] = [
    {
      id: "disabled",
      title: "Tắt",
      desc: "Chỉ lưu video trên ổ đĩa máy.",
    },
    {
      id: "rcloneDrive",
      title: "Rclone Google Drive",
      desc: "Tự tải rclone & đăng nhập Google qua trình duyệt. Có tiến trình %, tự nối lại, giới hạn băng thông.",
    },
    {
      id: "localDriveFolder",
      title: "Thư mục Google Drive Desktop",
      desc: "Copy/đồng bộ an toàn sang thư mục ổ G:\\My Drive trên máy đã cài Drive for Desktop.",
    },
  ];

  const triggers: { id: CloudSyncTrigger; label: string; desc: string }[] = [
    {
      id: "editedOnly",
      label: "Chỉ video đã chỉnh sửa (Khuyên dùng)",
      desc: "Phù hợp quy trình ghi hình → cắt ghép trong Editor → tự đẩy lên Drive.",
    },
    {
      id: "both",
      label: "Cả bản ghi thô & bản chỉnh sửa",
      desc: "Tự đẩy mọi video mới từ cả ghi hình trực tiếp lẫn xuất Editor.",
    },
    {
      id: "rawOnly",
      label: "Chỉ bản ghi thô",
      desc: "Chỉ tự đẩy các video ghi trực tiếp khi đóng gói MP4 xong.",
    },
    {
      id: "manualOnly",
      label: "Chỉ đẩy thủ công",
      desc: "Không tự đẩy; bạn tự bấm nút 'Đẩy lên Drive' trong Thư viện.",
    },
  ];

  return (
    <div className="space-y-4">
      <div className="rounded-2xl sv-glass-float border border-[var(--sv-border)] p-4 space-y-3">
        <div className="flex items-center gap-2">
          <Cloud className="w-4 h-4 text-[var(--sv-accent)]" />
          <h3 className="text-sm font-semibold text-[var(--sv-ink)]">
            Chế độ đồng bộ Google Drive
          </h3>
        </div>
        <div className="grid grid-cols-1 md:grid-cols-3 gap-2">
          {modes.map((m) => {
            const active = cfg.mode === m.id;
            return (
              <button
                key={m.id}
                type="button"
                onClick={() => update({ mode: m.id })}
                className={`text-left p-3 rounded-xl border transition-colors cursor-pointer ${
                  active
                    ? "bg-[var(--sv-accent-soft)] border-[var(--sv-accent-line)]"
                    : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] hover:border-[var(--sv-border-strong)]"
                }`}
              >
                <div className="text-xs font-semibold text-[var(--sv-ink)]">
                  {m.title}
                </div>
                <div className="text-[11px] text-[var(--sv-ink-3)] mt-1 leading-relaxed">
                  {m.desc}
                </div>
              </button>
            );
          })}
        </div>
      </div>

      {cfg.mode === "rcloneDrive" && (
        <div className="rounded-2xl sv-glass-float border border-[var(--sv-border)] p-4 space-y-3">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div>
              <div className="text-xs font-semibold text-[var(--sv-ink)]">
                Kết nối Rclone Google Drive
              </div>
              <div className="text-[11px] text-[var(--sv-ink-3)] mt-0.5">
                Cấu hình lưu riêng tại AppData (`rclone.conf`), tự động ẩn token trong nhật ký.
              </div>
            </div>
            <button
              type="button"
              onClick={refreshRcloneStatus}
              disabled={checking}
              className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-[var(--sv-glass-card)] border border-[var(--sv-border)] text-xs text-[var(--sv-ink-2)] cursor-pointer"
            >
              <RefreshCw
                className={`w-3.5 h-3.5 ${checking ? "animate-spin" : ""}`}
              />
              <span>Kiểm tra</span>
            </button>
          </div>

          <div className="flex items-center gap-2 flex-wrap">
            {!authStatus?.rcloneAvailable ? (
              <button
                type="button"
                disabled={downloading}
                onClick={handleDownloadRclone}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-btn-primary text-xs font-semibold text-white cursor-pointer disabled:opacity-50"
              >
                {downloading ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <Download className="w-3.5 h-3.5" />
                )}
                <span>Tải rclone tự động</span>
              </button>
            ) : !authStatus.gdriveConnected ? (
              <button
                type="button"
                disabled={connecting}
                onClick={handleConnectDrive}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-btn-primary text-xs font-semibold text-white cursor-pointer disabled:opacity-50"
              >
                {connecting ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <Link2 className="w-3.5 h-3.5" />
                )}
                <span>Kết nối Google Drive (mở trình duyệt)</span>
              </button>
            ) : (
              <>
                <span className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full bg-emerald-500/15 border border-emerald-500/35 text-xs text-[var(--sv-ok)]">
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  <span>
                    Đã kết nối ({authStatus.remoteName})
                  </span>
                </span>
                <button
                  type="button"
                  disabled={disconnecting}
                  onClick={handleDisconnectDrive}
                  className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-rose-500/12 border border-rose-500/30 text-xs text-[var(--sv-rec)] cursor-pointer"
                >
                  <Unlink className="w-3.5 h-3.5" />
                  <span>Ngắt kết nối</span>
                </button>
              </>
            )}

            {authStatus?.rcloneVersion && (
              <span className="text-[11px] font-mono text-[var(--sv-ink-3)]">
                {authStatus.rcloneVersion}
              </span>
            )}
          </div>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-3 pt-1">
            <label className="space-y-1">
              <span className="text-[11px] text-[var(--sv-ink-3)]">
                Thư mục gốc trên Drive
              </span>
              <input
                type="text"
                value={cfg.remoteBaseFolder}
                onChange={(e) => update({ remoteBaseFolder: e.target.value })}
                placeholder="StreamVault"
                className="w-full rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2.5 py-1.5 text-xs text-[var(--sv-ink)]"
              />
            </label>
            <label className="space-y-1">
              <span className="text-[11px] text-[var(--sv-ink-3)]">
                Giới hạn tốc độ upload (MB/s, 0 = không giới hạn)
              </span>
              <input
                type="number"
                min={0}
                max={500}
                value={cfg.bandwidthLimitMbps}
                onChange={(e) =>
                  update({
                    bandwidthLimitMbps: Math.max(0, Number(e.target.value) || 0),
                  })
                }
                className="w-full rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2.5 py-1.5 text-xs text-[var(--sv-ink)]"
              />
            </label>
            <label className="space-y-1">
              <span className="text-[11px] text-[var(--sv-ink-3)]">
                Upload song song
              </span>
              <select
                value={cfg.maxConcurrentUploads}
                onChange={(e) =>
                  update({ maxConcurrentUploads: Number(e.target.value) || 1 })
                }
                className="w-full rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2.5 py-1.5 text-xs text-[var(--sv-ink)]"
              >
                <option value={1}>1 file cùng lúc (ổn định nhất)</option>
                <option value={2}>2 file cùng lúc</option>
              </select>
            </label>
          </div>
        </div>
      )}

      {cfg.mode === "localDriveFolder" && (
        <div className="rounded-2xl sv-glass-float border border-[var(--sv-border)] p-4 space-y-2.5">
          <div className="text-xs font-semibold text-[var(--sv-ink)]">
            Thư mục Google Drive Desktop trên máy
          </div>
          <div className="flex items-center gap-2">
            <input
              type="text"
              value={cfg.localDriveDir ?? ""}
              onChange={(e) => update({ localDriveDir: e.target.value || null })}
              placeholder="Ví dụ: G:\My Drive\StreamVault"
              className="flex-1 rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2.5 py-1.5 text-xs font-mono text-[var(--sv-ink)]"
            />
            <button
              type="button"
              onClick={handlePickLocalDriveDir}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs text-[var(--sv-ink)] cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5" />
              <span>Chọn thư mục</span>
            </button>
          </div>
        </div>
      )}

      {cfg.mode !== "disabled" && (
        <div className="rounded-2xl sv-glass-float border border-[var(--sv-border)] p-4 space-y-4">
          <div className="space-y-2">
            <div className="text-xs font-semibold text-[var(--sv-ink)]">
              Khi nào tự động đẩy lên Drive?
            </div>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
              {triggers.map((t) => {
                const active = cfg.trigger === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => update({ trigger: t.id })}
                    className={`text-left p-2.5 rounded-xl border transition-colors cursor-pointer ${
                      active
                        ? "bg-[var(--sv-accent-soft)] border-[var(--sv-accent-line)]"
                        : "bg-[var(--sv-bg-well)] border-[var(--sv-border)]"
                    }`}
                  >
                    <div className="text-xs font-medium text-[var(--sv-ink)]">
                      {t.label}
                    </div>
                    <div className="text-[11px] text-[var(--sv-ink-3)] mt-0.5">
                      {t.desc}
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          <label className="block space-y-1">
            <span className="text-xs font-semibold text-[var(--sv-ink)]">
              Cấu trúc thư mục đích trên Drive
            </span>
            <select
              value={cfg.folderLayout}
              onChange={(e) =>
                update({ folderLayout: e.target.value as CloudFolderLayout })
              }
              className="w-full max-w-sm rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2.5 py-1.5 text-xs text-[var(--sv-ink)]"
            >
              <option value="platformChannel">
                StreamVault / Nền tảng / Tên kênh
              </option>
              <option value="channelOnly">StreamVault / Tên kênh</option>
              <option value="flat">Thư mục phẳng (không chia thư mục con)</option>
            </select>
          </label>

          <div className="flex items-start justify-between gap-3 p-3 rounded-xl bg-amber-500/[0.06] border border-amber-500/25">
            <div className="space-y-0.5">
              <div className="text-xs font-medium text-[var(--sv-ink)] flex items-center gap-1.5">
                <Trash2 className="w-3.5 h-3.5 text-[var(--sv-pend)]" />
                <span>Tự xóa file trên máy sau khi xác minh lên Drive 100%</span>
              </div>
              <div className="text-[11px] text-[var(--sv-ink-3)]">
                Mặc định TẮT để an toàn. Khi bật, app chỉ xóa sau khi đã xác minh file tồn tại nguyên vẹn trên Drive và luôn bỏ qua video đang ghim.
              </div>
            </div>
            <ToggleSwitch
              checked={cfg.deleteLocalAfterUpload}
              onChange={(checked) => update({ deleteLocalAfterUpload: checked })}
              ariaLabel="Tự xóa file trên máy sau khi lên Drive"
            />
          </div>
        </div>
      )}

      {/* Optional Post-Processing Script Hook */}
      <div className="rounded-2xl sv-glass-float border border-[var(--sv-border)] p-4 space-y-2">
        <div className="flex items-center gap-2 text-xs font-semibold text-[var(--sv-ink)]">
          <Terminal className="w-4 h-4 text-[var(--sv-accent)]" />
          <span>Lệnh / Script hậu kỳ tùy chọn (Post-Processing Hook)</span>
        </div>
        <p className="text-[11px] text-[var(--sv-ink-3)]">
          Chạy tự động sau khi đóng gói MP4 hoặc xuất video từ Editor. Biến hỗ trợ:{" "}
          <code className="text-[var(--sv-accent)]">{"{file}"}</code>,{" "}
          <code className="text-[var(--sv-accent)]">{"{channel}"}</code>,{" "}
          <code className="text-[var(--sv-accent)]">{"{platform}"}</code>,{" "}
          <code className="text-[var(--sv-accent)]">{"{title}"}</code>.
        </p>
        <input
          type="text"
          value={cfg.postProcessCommand ?? ""}
          onChange={(e) => update({ postProcessCommand: e.target.value || null })}
          placeholder='Để trống nếu không dùng. Vd: powershell -File D:\hooks\after.ps1 -Path {file}'
          className="w-full rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2.5 py-1.5 text-xs font-mono text-[var(--sv-ink)]"
        />
      </div>

      {feedback && (
        <div
          className={`rounded-xl border px-3 py-2 text-xs ${
            feedback.type === "ok"
              ? "bg-emerald-500/12 border-emerald-500/30 text-[var(--sv-ok)]"
              : "bg-rose-500/12 border-rose-500/30 text-[var(--sv-rec)]"
          }`}
        >
          {feedback.text}
        </div>
      )}
    </div>
  );
}
