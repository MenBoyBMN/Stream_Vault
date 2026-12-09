import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  CheckCircle2,
  Download,
  Folder,
  RefreshCw,
  Save,
  XCircle,
} from "lucide-react";
import type {
  AppSettings,
  EngineStatus,
  Platform,
  PlatformConfig,
  PlatformSpec,
  ResolutionCap,
} from "../types";

interface SettingsViewProps {
  settings: AppSettings;
  engineStatus: EngineStatus;
  supportedPlatforms: PlatformSpec[];
  onSaveSettings: (s: AppSettings) => Promise<void>;
  onRefreshEngine: () => Promise<void>;
  onDownloadYtdlp: () => Promise<string>;
}

const DEFAULT_PLAT_CFG: PlatformConfig = {
  cookiesPath: null,
  cookiesFromBrowser: null,
  proxyUrl: null,
  impersonateBrowser: false,
};

export function SettingsView({
  settings,
  engineStatus,
  supportedPlatforms,
  onSaveSettings,
  onRefreshEngine,
  onDownloadYtdlp,
}: SettingsViewProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [selectedPlatform, setSelectedPlatform] =
    useState<Platform>("chaturbate");
  const [saving, setSaving] = useState(false);
  const [downloadingYtdlp, setDownloadingYtdlp] = useState(false);
  const [notice, setNotice] = useState<{
    type: "ok" | "err";
    text: string;
  } | null>(null);

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  const currentPlatCfg: PlatformConfig =
    draft.platforms[selectedPlatform] ?? DEFAULT_PLAT_CFG;

  const updatePlatCfg = (patch: Partial<PlatformConfig>) => {
    setDraft((prev) => ({
      ...prev,
      platforms: {
        ...prev.platforms,
        [selectedPlatform]: {
          ...(prev.platforms[selectedPlatform] ?? DEFAULT_PLAT_CFG),
          ...patch,
        },
      },
    }));
  };

  const pickSaveDir = async () => {
    const selected = await openDialog({
      directory: true,
      multiple: false,
      defaultPath: draft.saveDir,
      title: "Chọn thư mục lưu video livestream",
    });
    if (typeof selected === "string") {
      setDraft((prev) => ({ ...prev, saveDir: selected }));
    }
  };

  const pickCookiesFile = async () => {
    const selected = await openDialog({
      directory: false,
      multiple: false,
      filters: [{ name: "Cookies TXT", extensions: ["txt"] }],
      title: `Chọn file cookies.txt cho ${selectedPlatform}`,
    });
    if (typeof selected === "string") {
      updatePlatCfg({ cookiesPath: selected });
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setNotice(null);
    try {
      await onSaveSettings(draft);
      setNotice({ type: "ok", text: "Đã lưu cấu hình thành công." });
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setSaving(false);
    }
  };

  const handleDownloadYtdlp = async () => {
    setDownloadingYtdlp(true);
    setNotice(null);
    try {
      const ver = await onDownloadYtdlp();
      setNotice({
        type: "ok",
        text: `Đã cài đặt / cập nhật yt-dlp thành công (phiên bản ${ver}).`,
      });
    } catch (err) {
      setNotice({
        type: "err",
        text: typeof err === "string" ? err : String(err),
      });
    } finally {
      setDownloadingYtdlp(false);
    }
  };

  const selectedSpec = supportedPlatforms.find((p) => p.id === selectedPlatform);

  return (
    <form onSubmit={handleSave} className="space-y-6 max-w-4xl">
      <div className="flex items-center justify-between gap-4">
        <div>
          <h1 className="text-xl font-semibold text-slate-100">
            Cài đặt hệ thống
          </h1>
          <p className="text-xs text-slate-400 mt-0.5">
            Tùy chỉnh thư mục lưu, cơ chế theo dõi đa nền tảng, Cookie trình duyệt, Proxy và công cụ ghi luồng.
          </p>
        </div>

        <button
          type="submit"
          disabled={saving}
          className="flex items-center gap-1.5 px-4 py-2 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:opacity-50 text-sm font-medium text-white cursor-pointer"
        >
          <Save className="w-4 h-4" />
          <span>{saving ? "Đang lưu..." : "Lưu cài đặt"}</span>
        </button>
      </div>

      {notice && (
        <div
          className={`px-4 py-2.5 rounded-lg border text-xs ${
            notice.type === "ok"
              ? "bg-emerald-500/15 border-emerald-500/30 text-emerald-300"
              : "bg-rose-500/15 border-rose-500/30 text-rose-300"
          }`}
        >
          {notice.text}
        </div>
      )}

      {/* Engine Status Panel */}
      <section className="rounded-xl bg-slate-900/90 border border-slate-800 p-5 space-y-4">
        <div className="flex items-center justify-between flex-wrap gap-2">
          <h2 className="text-sm font-semibold text-slate-100">
            Công cụ bắt luồng & Ghi hình (yt-dlp / Streamlink / FFmpeg)
          </h2>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onRefreshEngine}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-slate-800 hover:bg-slate-700 text-xs text-slate-200 cursor-pointer"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              <span>Kiểm tra lại</span>
            </button>
            <button
              type="button"
              disabled={downloadingYtdlp}
              onClick={handleDownloadYtdlp}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
              <span>
                {downloadingYtdlp
                  ? "Đang tải yt-dlp..."
                  : engineStatus.ytdlpAvailable
                  ? "Cập nhật yt-dlp"
                  : "Tải yt-dlp.exe tự động"}
              </span>
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-3 text-xs">
          <div className="rounded-lg bg-slate-950/70 border border-slate-800 p-3 flex items-start gap-2.5">
            {engineStatus.ytdlpAvailable ? (
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
            ) : (
              <XCircle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
            )}
            <div className="min-w-0">
              <div className="font-medium text-slate-200">
                yt-dlp{" "}
                {engineStatus.ytdlpVersion
                  ? `(${engineStatus.ytdlpVersion})`
                  : "(Chưa cài)"}
              </div>
              <div className="text-[11px] text-slate-500 truncate mt-0.5">
                {engineStatus.ytdlpPath ?? "Bấm 'Tải yt-dlp.exe tự động'"}
              </div>
            </div>
          </div>

          <div className="rounded-lg bg-slate-950/70 border border-slate-800 p-3 flex items-start gap-2.5">
            {engineStatus.ffmpegAvailable ? (
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
            ) : (
              <XCircle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
            )}
            <div className="min-w-0">
              <div className="font-medium text-slate-200">
                FFmpeg {engineStatus.ffmpegAvailable ? "(Sẵn sàng)" : "(Thiếu)"}
              </div>
              <div className="text-[11px] text-slate-500 truncate mt-0.5">
                {engineStatus.ffmpegPath ?? "Chưa tìm thấy ffmpeg.exe"}
              </div>
            </div>
          </div>

          <div className="rounded-lg bg-slate-950/70 border border-slate-800 p-3 flex items-start gap-2.5">
            {engineStatus.streamlinkAvailable ? (
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
            ) : (
              <XCircle className="w-4 h-4 text-slate-500 shrink-0 mt-0.5" />
            )}
            <div className="min-w-0">
              <div className="font-medium text-slate-200">
                Streamlink{" "}
                {engineStatus.streamlinkVersion
                  ? `(${engineStatus.streamlinkVersion})`
                  : "(Tùy chọn)"}
              </div>
              <div className="text-[11px] text-slate-500 truncate mt-0.5">
                {engineStatus.streamlinkPath ??
                  "Chưa cài trên máy (dự phòng cho Trovo/Twitch)"}
              </div>
            </div>
          </div>
        </div>
      </section>

      {/* General Recording Settings */}
      <section className="rounded-xl bg-slate-900/90 border border-slate-800 p-5 space-y-4">
        <h2 className="text-sm font-semibold text-slate-100">
          Lưu trữ & Chất lượng quay
        </h2>

        <div>
          <label className="block text-xs font-medium text-slate-300 mb-1.5">
            Thư mục lưu video
          </label>
          <div className="flex gap-2">
            <input
              type="text"
              value={draft.saveDir}
              onChange={(e) =>
                setDraft((p) => ({ ...p, saveDir: e.target.value }))
              }
              className="flex-1 px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-xs text-slate-100 font-mono"
            />
            <button
              type="button"
              onClick={pickSaveDir}
              className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-slate-800 hover:bg-slate-700 text-xs text-slate-200 cursor-pointer"
            >
              <Folder className="w-3.5 h-3.5" />
              <span>Chọn thư mục</span>
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
          <div>
            <label className="block text-xs font-medium text-slate-300 mb-1.5">
              Độ phân giải mặc định
            </label>
            <select
              value={draft.defaultResolution}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  defaultResolution: e.target.value as ResolutionCap,
                }))
              }
              className="w-full px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-xs text-slate-100"
            >
              <option value="1080p">Tối đa 1080p (Full HD)</option>
              <option value="720p">Tối đa 720p (HD)</option>
              <option value="480p">Tối đa 480p</option>
              <option value="360p">Tối đa 360p</option>
            </select>
          </div>

          <div>
            <label className="block text-xs font-medium text-slate-300 mb-1.5">
              Chu kỳ kiểm tra live (giây)
            </label>
            <input
              type="number"
              min={15}
              max={3600}
              value={draft.pollIntervalSecs}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  pollIntervalSecs: Number(e.target.value) || 45,
                }))
              }
              className="w-full px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-xs text-slate-100"
            />
          </div>

          <div>
            <label className="block text-xs font-medium text-slate-300 mb-1.5">
              Chờ nối lại khi rớt/away ngắn (giây)
            </label>
            <input
              type="number"
              min={30}
              max={1800}
              value={draft.gracePeriodSecs}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  gracePeriodSecs: Number(e.target.value) || 240,
                }))
              }
              className="w-full px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-xs text-slate-100"
            />
          </div>

          <div>
            <label className="block text-xs font-medium text-slate-300 mb-1.5">
              Số kênh quay song song tối đa (1–20)
            </label>
            <input
              type="number"
              min={1}
              max={20}
              value={draft.maxConcurrentRecordings}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  maxConcurrentRecordings: Number(e.target.value) || 5,
                }))
              }
              className="w-full px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-xs text-slate-100"
            />
          </div>

          <div>
            <label className="block text-xs font-medium text-slate-300 mb-1.5">
              Dừng an toàn khi ổ đĩa dưới (GB)
            </label>
            <input
              type="number"
              min={1}
              max={500}
              value={draft.minFreeDiskGb}
              onChange={(e) =>
                setDraft((p) => ({
                  ...p,
                  minFreeDiskGb: Number(e.target.value) || 5,
                }))
              }
              className="w-full px-3 py-2 rounded-lg bg-slate-950 border border-slate-700 text-xs text-slate-100"
            />
          </div>
        </div>
      </section>

      {/* Discreet & Tray Behavior */}
      <section className="rounded-xl bg-slate-900/90 border border-slate-800 p-5 space-y-3">
        <h2 className="text-sm font-semibold text-slate-100">
          Chạy ngầm & Quyền riêng tư
        </h2>

        <label className="flex items-center justify-between py-1.5 cursor-pointer">
          <div>
            <div className="text-xs font-medium text-slate-200">
              Thu nhỏ xuống khay hệ thống (System Tray) khi bấm X đóng cửa sổ
            </div>
            <div className="text-[11px] text-slate-400">
              App vẫn tiếp tục theo dõi và quay ngầm ở khay đồng hồ Windows.
            </div>
          </div>
          <input
            type="checkbox"
            checked={draft.minimizeToTray}
            onChange={(e) =>
              setDraft((p) => ({ ...p, minimizeToTray: e.target.checked }))
            }
            className="w-4 h-4 accent-teal-500"
          />
        </label>

        <label className="flex items-center justify-between py-1.5 border-t border-slate-800/70 pt-3 cursor-pointer">
          <div>
            <div className="text-xs font-medium text-slate-200">
              Chế độ kín đáo mặc định (tắt tiếng khi mở cửa sổ Xem)
            </div>
            <div className="text-[11px] text-slate-400">
              Cửa sổ Xem và trình phát thư viện luôn tắt âm thanh ban đầu, không hiện thông báo nổi.
            </div>
          </div>
          <input
            type="checkbox"
            checked={draft.discreetMode}
            onChange={(e) =>
              setDraft((p) => ({ ...p, discreetMode: e.target.checked }))
            }
            className="w-4 h-4 accent-teal-500"
          />
        </label>

        <label className="flex items-center justify-between py-1.5 border-t border-slate-800/70 pt-3 cursor-pointer">
          <div>
            <div className="text-xs font-medium text-slate-200">
              Tự khởi động ngầm cùng Windows
            </div>
            <div className="text-[11px] text-slate-400">
              Mở sẵn ở System Tray ngay khi bật máy để không bỏ lỡ đầu buổi live.
            </div>
          </div>
          <input
            type="checkbox"
            checked={draft.autoStart}
            onChange={(e) =>
              setDraft((p) => ({ ...p, autoStart: e.target.checked }))
            }
            className="w-4 h-4 accent-teal-500"
          />
        </label>
      </section>

      {/* Platform Cookies, Browser Cookies, Impersonation & Proxy */}
      <section className="rounded-xl bg-slate-900/90 border border-slate-800 p-5 space-y-4">
        <div className="flex items-center justify-between flex-wrap gap-3">
          <div>
            <h2 className="text-sm font-semibold text-slate-100">
              Cấu hình riêng theo từng nền tảng (Cookie, Proxy, TLS)
            </h2>
            <p className="text-[11px] text-slate-400 mt-0.5">
              Hữu ích cho TikTok, Facebook, Instagram, Douyin, YouTube hội viên hoặc nền tảng chặn vùng.
            </p>
          </div>

          <select
            value={selectedPlatform}
            onChange={(e) => setSelectedPlatform(e.target.value as Platform)}
            className="px-3 py-1.5 rounded-lg bg-slate-950 border border-teal-500/40 text-xs font-medium text-teal-200 focus:outline-none focus:border-teal-400"
          >
            {supportedPlatforms.map((p) => (
              <option key={p.id} value={p.id}>
                [{p.shortTag}] {p.label} ({p.category})
              </option>
            ))}
          </select>
        </div>

        <div className="rounded-lg bg-slate-950/60 border border-slate-800 p-4 space-y-3.5">
          {selectedSpec && (
            <div className="text-[11px] text-slate-400 flex items-center justify-between flex-wrap gap-2">
              <span>
                Ví dụ URL:{" "}
                <code className="text-slate-300">{selectedSpec.urlExample}</code>
              </span>
              <span>Chu kỳ quét tối thiểu: {selectedSpec.minPollSecs}s</span>
            </div>
          )}

          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <div>
              <label className="block text-xs font-medium text-slate-300 mb-1">
                Đọc Cookie tự động từ trình duyệt
              </label>
              <select
                value={currentPlatCfg.cookiesFromBrowser ?? ""}
                onChange={(e) =>
                  updatePlatCfg({
                    cookiesFromBrowser: e.target.value || null,
                  })
                }
                className="w-full px-2.5 py-2 rounded-lg bg-slate-900 border border-slate-700 text-xs text-slate-200"
              >
                <option value="">Không dùng (chỉ dùng cookies.txt nếu có)</option>
                <option value="chrome">Google Chrome</option>
                <option value="edge">Microsoft Edge</option>
                <option value="firefox">Mozilla Firefox</option>
                <option value="brave">Brave Browser</option>
              </select>
            </div>

            <div>
              <label className="block text-xs font-medium text-slate-300 mb-1">
                Hoặc file cookies.txt (ưu tiên nếu đã chọn)
              </label>
              <div className="flex gap-1.5">
                <input
                  type="text"
                  value={currentPlatCfg.cookiesPath ?? ""}
                  onChange={(e) =>
                    updatePlatCfg({ cookiesPath: e.target.value || null })
                  }
                  placeholder="Đường dẫn cookies.txt"
                  className="flex-1 min-w-0 px-2.5 py-2 rounded-lg bg-slate-900 border border-slate-700 text-xs text-slate-200 placeholder:text-slate-600"
                />
                <button
                  type="button"
                  onClick={pickCookiesFile}
                  className="px-3 py-2 rounded-lg bg-slate-800 hover:bg-slate-700 text-xs text-slate-300 cursor-pointer shrink-0"
                >
                  Chọn
                </button>
              </div>
            </div>
          </div>

          <div>
            <label className="block text-xs font-medium text-slate-300 mb-1">
              Proxy URL (tùy chọn)
            </label>
            <input
              type="text"
              value={currentPlatCfg.proxyUrl ?? ""}
              onChange={(e) =>
                updatePlatCfg({ proxyUrl: e.target.value || null })
              }
              placeholder="VD: http://127.0.0.1:8080 hoặc socks5://127.0.0.1:1080"
              className="w-full px-2.5 py-2 rounded-lg bg-slate-900 border border-slate-700 text-xs text-slate-200 placeholder:text-slate-600"
            />
          </div>

          <label className="flex items-center justify-between pt-2 border-t border-slate-800/80 cursor-pointer">
            <div>
              <div className="text-xs font-medium text-slate-200">
                Giả lập TLS trình duyệt Chrome (--impersonate chrome)
              </div>
              <div className="text-[11px] text-slate-400">
                Khuyên bật cho Kick, TikTok, Chaturbate, Stripchat, Douyin, Facebook để giảm bị chặn.
              </div>
            </div>
            <input
              type="checkbox"
              checked={currentPlatCfg.impersonateBrowser}
              onChange={(e) =>
                updatePlatCfg({ impersonateBrowser: e.target.checked })
              }
              className="w-4 h-4 accent-teal-500"
            />
          </label>
        </div>
      </section>
    </form>
  );
}
