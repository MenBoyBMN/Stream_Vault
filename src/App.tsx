import { useEffect, useMemo, useState } from "react";
import { AlertTriangle, Download, Plus, Radio, Search } from "lucide-react";
import { api } from "./lib/api";
import { platformMeta } from "./lib/format";
import { Sidebar, type NavTab } from "./components/Sidebar";
import { ChannelCard } from "./components/ChannelCard";
import { AddChannelModal } from "./components/AddChannelModal";
import { PreviewModal } from "./components/PreviewModal";
import { LibraryView } from "./components/LibraryView";
import { SettingsView } from "./components/SettingsView";
import type {
  AppSettings,
  AppStateSnapshot,
  Channel,
  EnginePreference,
  Platform,
  PlatformSpec,
  RecordingEntry,
  ResolutionCap,
} from "./types";

type StatusFilter = "all" | "recording" | "monitoring" | "issues";

export function App() {
  const [state, setState] = useState<AppStateSnapshot | null>(null);
  const [supportedPlatforms, setSupportedPlatforms] = useState<PlatformSpec[]>(
    []
  );
  const [recordings, setRecordings] = useState<RecordingEntry[]>([]);
  const [activeTab, setActiveTab] = useState<NavTab>("channels");
  const [addModalOpen, setAddModalOpen] = useState(false);
  const [previewChannelId, setPreviewChannelId] = useState<string | null>(null);
  const [installingYtdlp, setInstallingYtdlp] = useState(false);
  const [bannerError, setBannerError] = useState<string | null>(null);

  // Multi-channel filters
  const [searchQuery, setSearchQuery] = useState("");
  const [platformFilter, setPlatformFilter] = useState<Platform | "all">("all");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");

  useEffect(() => {
    let mounted = true;
    api.getAppState().then((snap) => {
      if (mounted) setState(snap);
    });
    api.getSupportedPlatforms().then((list) => {
      if (mounted) setSupportedPlatforms(list);
    });
    api.listRecordings().then((list) => {
      if (mounted) setRecordings(list);
    });

    const unlistenStatePromise = api.onStateUpdated((snap) => {
      if (mounted) setState(snap);
    });
    const unlistenRecsPromise = api.onRecordingsUpdated((list) => {
      if (mounted) setRecordings(list);
    });

    return () => {
      mounted = false;
      unlistenStatePromise.then((u) => u());
      unlistenRecsPromise.then((u) => u());
    };
  }, []);

  const presentPlatforms = useMemo(() => {
    if (!state) return [];
    return Array.from(new Set(state.channels.map((c) => c.platform)));
  }, [state]);

  const filteredChannels = useMemo(() => {
    if (!state) return [];
    const q = searchQuery.trim().toLowerCase();
    return state.channels.filter((ch) => {
      if (platformFilter !== "all" && ch.platform !== platformFilter) {
        return false;
      }
      if (statusFilter === "recording") {
        if (ch.status !== "recording" && ch.status !== "graceWait") return false;
      } else if (statusFilter === "monitoring") {
        if (ch.status !== "monitoring" && ch.status !== "checking") return false;
      } else if (statusFilter === "issues") {
        if (
          ![
            "error",
            "rateLimited",
            "loginRequired",
            "geoBlocked",
            "diskFull",
            "pausedByUser",
            "idle",
          ].includes(ch.status)
        ) {
          return false;
        }
      }
      if (!q) return true;
      return (
        ch.displayName.toLowerCase().includes(q) ||
        ch.url.toLowerCase().includes(q) ||
        ch.streamerSlug.toLowerCase().includes(q) ||
        platformMeta(ch.platform).label.toLowerCase().includes(q)
      );
    });
  }, [state, searchQuery, platformFilter, statusFilter]);

  if (!state) {
    return (
      <div className="h-full flex items-center justify-center bg-slate-950 text-slate-400 text-sm">
        Đang khởi động StreamVault...
      </div>
    );
  }

  const recordingCount = state.channels.filter(
    (c) => c.status === "recording" || c.status === "graceWait"
  ).length;

  const previewChannel =
    previewChannelId !== null
      ? state.channels.find((c) => c.id === previewChannelId) ?? null
      : null;

  const handleQuickDownloadYtdlp = async () => {
    setInstallingYtdlp(true);
    setBannerError(null);
    try {
      await api.downloadOrUpdateYtdlp();
    } catch (err) {
      setBannerError(typeof err === "string" ? err : String(err));
    } finally {
      setInstallingYtdlp(false);
    }
  };

  const handleToggleGlobalPause = async () => {
    await api.toggleGlobalMonitoring(!state.settings.globalMonitoringPaused);
  };

  const handleAddChannel = async (
    url: string,
    displayName: string | null,
    res: ResolutionCap | null,
    engine: EnginePreference | null
  ) => {
    await api.addChannel(url, displayName, res, engine);
  };

  const handleAddChannelsBulk = async (
    urls: string[],
    res: ResolutionCap | null,
    engine: EnginePreference | null
  ) => {
    return api.addChannelsBulk(urls, res, engine);
  };

  const handleToggleEnabled = async (ch: Channel) => {
    await api.updateChannel(
      ch.id,
      ch.displayName,
      ch.resolutionOverride,
      ch.engineOverride,
      !ch.enabled
    );
  };

  const handleChangeResolution = async (
    ch: Channel,
    res: ResolutionCap | null
  ) => {
    await api.updateChannel(
      ch.id,
      ch.displayName,
      res,
      ch.engineOverride,
      ch.enabled
    );
  };

  const handleChangeEngine = async (
    ch: Channel,
    engine: EnginePreference | null
  ) => {
    await api.updateChannel(
      ch.id,
      ch.displayName,
      ch.resolutionOverride,
      engine,
      ch.enabled
    );
  };

  const handleRenameChannel = async (ch: Channel, newName: string) => {
    await api.updateChannel(
      ch.id,
      newName,
      ch.resolutionOverride,
      ch.engineOverride,
      ch.enabled
    );
  };

  const handleDeleteChannel = async (ch: Channel) => {
    await api.deleteChannel(ch.id);
    if (previewChannelId === ch.id) {
      setPreviewChannelId(null);
    }
  };

  const handleSaveSettings = async (next: AppSettings) => {
    await api.updateSettings(next);
  };

  const handleDeleteRecording = async (
    entry: RecordingEntry,
    deleteFile: boolean
  ) => {
    await api.deleteRecording(entry.id, deleteFile);
  };

  return (
    <div className="h-full flex bg-slate-950 text-slate-100 overflow-hidden">
      <Sidebar
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        recordingCount={recordingCount}
        channelCount={state.channels.length}
        recordingLibraryCount={recordings.length}
        globalPaused={state.settings.globalMonitoringPaused}
        onToggleGlobalPause={handleToggleGlobalPause}
        engineStatus={state.engineStatus}
        discreetMode={state.settings.discreetMode}
      />

      <main className="flex-1 overflow-y-auto p-6 space-y-5">
        {(!state.engineStatus.ytdlpAvailable ||
          !state.engineStatus.ffmpegAvailable) && (
          <div className="rounded-xl bg-amber-500/10 border border-amber-500/30 p-4 flex items-center justify-between gap-4 flex-wrap">
            <div className="flex items-start gap-3">
              <AlertTriangle className="w-5 h-5 text-amber-400 shrink-0 mt-0.5" />
              <div className="text-xs space-y-1">
                <div className="font-semibold text-amber-200">
                  Thiếu công cụ ghi luồng
                </div>
                <div className="text-amber-300/90">
                  {!state.engineStatus.ytdlpAvailable &&
                    "Chưa có yt-dlp.exe để bắt link luồng. "}
                  {!state.engineStatus.ffmpegAvailable &&
                    "Chưa tìm thấy FFmpeg trên PATH."}
                </div>
                {bannerError && (
                  <div className="text-rose-300">{bannerError}</div>
                )}
              </div>
            </div>

            {!state.engineStatus.ytdlpAvailable && (
              <button
                onClick={handleQuickDownloadYtdlp}
                disabled={installingYtdlp}
                className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-amber-500 hover:bg-amber-400 disabled:opacity-50 text-xs font-semibold text-slate-950 cursor-pointer shrink-0"
              >
                <Download className="w-3.5 h-3.5" />
                <span>
                  {installingYtdlp
                    ? "Đang tải yt-dlp.exe..."
                    : "Tải yt-dlp.exe ngay"}
                </span>
              </button>
            )}
          </div>
        )}

        {state.settings.globalMonitoringPaused && (
          <div className="rounded-xl bg-slate-900 border border-amber-500/30 px-4 py-2.5 flex items-center justify-between text-xs text-amber-300">
            <span>
              Đang tạm dừng quét tự động toàn bộ kênh (các phiên đang quay vẫn tiếp tục cho tới khi ngừng).
            </span>
            <button
              onClick={handleToggleGlobalPause}
              className="px-3 py-1 rounded bg-amber-500/20 hover:bg-amber-500/30 font-medium cursor-pointer"
            >
              Tiếp tục quét
            </button>
          </div>
        )}

        {activeTab === "channels" && (
          <div className="space-y-4">
            <div className="flex items-center justify-between gap-4 flex-wrap">
              <div>
                <h1 className="text-xl font-semibold text-slate-100">
                  Kênh theo dõi & Tự động ghi hình
                </h1>
                <p className="text-xs text-slate-400 mt-0.5">
                  Hỗ trợ 20+ nền tảng livestream phổ biến & luồng trực tiếp. Chạy ngầm, tự quay từ đầu tới cuối.
                </p>
              </div>

              <button
                onClick={() => setAddModalOpen(true)}
                className="flex items-center gap-1.5 px-4 py-2 rounded-lg bg-teal-600 hover:bg-teal-500 text-sm font-medium text-white shadow-sm cursor-pointer shrink-0"
              >
                <Plus className="w-4 h-4" />
                <span>Thêm kênh</span>
              </button>
            </div>

            {state.channels.length > 0 && (
              <div className="flex items-center gap-2.5 flex-wrap">
                <div className="relative flex-1 min-w-[200px] max-w-sm">
                  <Search className="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2" />
                  <input
                    type="text"
                    value={searchQuery}
                    onChange={(e) => setSearchQuery(e.target.value)}
                    placeholder="Tìm tên kênh, URL hoặc nền tảng..."
                    className="w-full pl-8 pr-3 py-1.5 rounded-lg bg-slate-900 border border-slate-700 text-xs text-slate-100 placeholder:text-slate-500 focus:outline-none focus:border-teal-500"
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
                  {presentPlatforms.map((p) => (
                    <option key={p} value={p}>
                      {platformMeta(p).label}
                    </option>
                  ))}
                </select>

                <select
                  value={statusFilter}
                  onChange={(e) =>
                    setStatusFilter(e.target.value as StatusFilter)
                  }
                  className="px-3 py-1.5 rounded-lg bg-slate-900 border border-slate-700 text-xs text-slate-200 focus:outline-none focus:border-teal-500"
                >
                  <option value="all">Mọi trạng thái</option>
                  <option value="recording">Đang quay / Chờ nối lại</option>
                  <option value="monitoring">Đang theo dõi</option>
                  <option value="issues">Tạm dừng / Cần chú ý</option>
                </select>
              </div>
            )}

            {state.channels.length === 0 ? (
              <div className="rounded-xl border border-dashed border-slate-800 bg-slate-900/40 p-12 text-center">
                <Radio className="w-8 h-8 text-slate-600 mx-auto mb-2" />
                <div className="text-sm font-medium text-slate-200">
                  Chưa có kênh nào đang được theo dõi
                </div>
                <div className="text-xs text-slate-500 mt-1 mb-4">
                  Nhấn "Thêm kênh" để dán 1 link hoặc danh sách hàng loạt URL livestream cần tự quay.
                </div>
                <button
                  onClick={() => setAddModalOpen(true)}
                  className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-medium text-white cursor-pointer"
                >
                  <Plus className="w-4 h-4" />
                  <span>Thêm kênh đầu tiên</span>
                </button>
              </div>
            ) : filteredChannels.length === 0 ? (
              <div className="rounded-xl border border-slate-800 bg-slate-900/40 p-8 text-center text-xs text-slate-400">
                Không có kênh nào khớp với bộ lọc hiện tại.
              </div>
            ) : (
              <div className="space-y-3">
                {filteredChannels.map((ch) => (
                  <ChannelCard
                    key={ch.id}
                    channel={ch}
                    defaultResolution={state.settings.defaultResolution}
                    onWatch={(c) => setPreviewChannelId(c.id)}
                    onStop={(id) => api.stopChannelRecording(id)}
                    onResume={(id) => api.resumeChannelRecording(id)}
                    onCheckNow={(id) => api.checkChannelNow(id)}
                    onToggleEnabled={handleToggleEnabled}
                    onChangeResolution={handleChangeResolution}
                    onChangeEngine={handleChangeEngine}
                    onRename={handleRenameChannel}
                    onDelete={handleDeleteChannel}
                  />
                ))}
              </div>
            )}
          </div>
        )}

        {activeTab === "library" && (
          <LibraryView
            recordings={recordings}
            previewPort={state.previewPort}
            discreetMode={state.settings.discreetMode}
            onOpenFolder={(id) => api.openRecordingInFolder(id)}
            onDelete={handleDeleteRecording}
          />
        )}

        {activeTab === "settings" && (
          <SettingsView
            settings={state.settings}
            engineStatus={state.engineStatus}
            supportedPlatforms={supportedPlatforms}
            onSaveSettings={handleSaveSettings}
            onRefreshEngine={async () => {
              await api.refreshEngineStatus();
            }}
            onDownloadYtdlp={() => api.downloadOrUpdateYtdlp()}
          />
        )}
      </main>

      <AddChannelModal
        open={addModalOpen}
        supportedPlatforms={supportedPlatforms}
        onClose={() => setAddModalOpen(false)}
        onAdd={handleAddChannel}
        onAddBulk={handleAddChannelsBulk}
      />

      <PreviewModal
        channel={previewChannel}
        previewPort={state.previewPort}
        discreetMode={state.settings.discreetMode}
        onClose={() => setPreviewChannelId(null)}
        onStop={(id) => api.stopChannelRecording(id)}
        onResume={(id) => api.resumeChannelRecording(id)}
      />
    </div>
  );
}

export default App;
