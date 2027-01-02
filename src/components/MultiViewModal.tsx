import { memo, useCallback, useEffect, useRef, useState } from "react";
import Hls from "hls.js";
import { useEscapeKey } from "../hooks/useEscapeKey";
import {
  Bookmark,
  Grid2x2,
  Grid3x3,
  Maximize2,
  Scissors,
  Square,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { formatError } from "../lib/format";
import type { Channel } from "../types";

type GridLayout = "2x2" | "3x3" | "1+3";

interface MultiViewModalProps {
  open: boolean;
  channels: Channel[];
  previewPort: number;
  onClose: () => void;
  onOpenSingle: (channelId: string) => void;
  onStopChannel: (channelId: string) => void;
}

export function MultiViewModal({
  open,
  channels,
  previewPort,
  onClose,
  onOpenSingle,
  onStopChannel,
}: MultiViewModalProps) {
  const [layout, setLayout] = useState<GridLayout>("2x2");
  const [page, setPage] = useState(0);
  const [unmutedId, setUnmutedId] = useState<string | null>(null);
  const [focusedId, setFocusedId] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const liveChannels = channels.filter(
    (c) => c.status === "recording" && c.activeSessionId
  );
  const pageSize = layout === "3x3" ? 9 : 4;
  const totalPages = Math.max(1, Math.ceil(liveChannels.length / pageSize));
  const safePage = Math.min(page, totalPages - 1);
  const visibleChannels = liveChannels.slice(
    safePage * pageSize,
    safePage * pageSize + pageSize
  );

  useEffect(() => {
    if (!open) return;
    let active = true;
    const unlistenPromise = api.onBossKeyTriggered(() => {
      if (active) setUnmutedId(null);
    });
    return () => {
      active = false;
      unlistenPromise.then((u) => u()).catch(() => {});
    };
  }, [open]);

  const toastTimerRef = useRef<number | null>(null);
  const replayBusyRef = useRef<Set<string>>(new Set());

  const showToast = (msg: string) => {
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    setToast(msg);
    toastTimerRef.current = window.setTimeout(() => {
      setToast((curr) => (curr === msg ? null : curr));
      toastTimerRef.current = null;
    }, 2400);
  };

  useEffect(() => {
    return () => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
    };
  }, []);

  useEscapeKey(open, onClose);

  useEffect(() => {
    if (!open) {
      setUnmutedId(null);
      setFocusedId(null);
      setPage(0);
    }
  }, [open]);

  const visibleIdsKey = visibleChannels.map((c) => c.id).join(",");
  useEffect(() => {
    if (!open) return;
    const visibleSet = new Set(visibleIdsKey ? visibleIdsKey.split(",") : []);
    setFocusedId((prev) => (prev && !visibleSet.has(prev) ? null : prev));
    setUnmutedId((prev) => (prev && !visibleSet.has(prev) ? null : prev));
  }, [open, visibleIdsKey]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (
        (e.key === "b" || e.key === "B") &&
        focusedId &&
        !(e.target instanceof HTMLInputElement) &&
        !(e.target instanceof HTMLTextAreaElement)
      ) {
        void api
          .addLiveBookmark(focusedId)
          .then((bm) => showToast(`Đã đánh dấu: ${bm.label}`))
          .catch((err) => showToast(formatError(err)));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, focusedId]);

  const handleTileFocus = useCallback((id: string) => setFocusedId(id), []);
  const handleTileToggleMute = useCallback(
    (id: string) => setUnmutedId((curr) => (curr === id ? null : id)),
    []
  );
  const handleTileBookmark = useCallback(async (id: string, name: string) => {
    try {
      const bm = await api.addLiveBookmark(id);
      showToast(`Đã đánh dấu ${name}: ${bm.label}`);
    } catch (err) {
      showToast(formatError(err));
    }
  }, []);
  const handleTileInstantReplay = useCallback(
    async (id: string, name: string, secs: number) => {
      if (replayBusyRef.current.has(id)) return;
      replayBusyRef.current.add(id);
      try {
        showToast(`Đang cắt nóng ${secs}s cho ${name}...`);
        const rec = await api.createInstantReplayClip(id, secs);
        showToast(`Đã lưu clip: ${rec.fileName}`);
      } catch (err) {
        showToast(formatError(err));
      } finally {
        replayBusyRef.current.delete(id);
      }
    },
    []
  );
  const handleTileExpand = useCallback(
    (id: string) => {
      onClose();
      onOpenSingle(id);
    },
    [onClose, onOpenSingle]
  );

  if (!open) return null;

  const gridClass =
    layout === "3x3"
      ? "grid-cols-1 md:grid-cols-3 md:auto-rows-[minmax(170px,calc((100%-1.5rem)/3))]"
      : layout === "1+3"
      ? "grid-cols-1 md:grid-cols-3 md:auto-rows-[minmax(170px,calc((100%-1.5rem)/3))]"
      : liveChannels.length <= 2
      ? "grid-cols-1 md:grid-cols-2 md:auto-rows-[minmax(240px,100%)]"
      : "grid-cols-1 md:grid-cols-2 md:auto-rows-[minmax(220px,calc((100%-0.75rem)/2))]";

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Live Multi-View"
      className="fixed inset-0 z-50 bg-black/92 flex flex-col p-4 gap-3 sv-backdrop-in"
    >
      <div className="flex items-center justify-between gap-3 flex-wrap shrink-0">
        <div className="flex items-center gap-3 flex-wrap">
          <h2 className="text-sm font-semibold text-white">
            Live Multi-View ({liveChannels.length} kênh đang ghi)
          </h2>
          {totalPages > 1 && (
            <div className="inline-flex items-center gap-1 rounded-lg bg-white/10 px-1.5 py-0.5 border border-white/15 text-[11px] text-white">
              <button
                type="button"
                disabled={safePage === 0}
                onClick={() => setPage((p) => Math.max(0, p - 1))}
                className="px-1.5 py-0.5 rounded hover:bg-white/15 disabled:opacity-35 cursor-pointer"
              >
                ‹
              </button>
              <span className="font-mono tabular-nums px-1">
                Trang {safePage + 1}/{totalPages}
              </span>
              <button
                type="button"
                disabled={safePage >= totalPages - 1}
                onClick={() => setPage((p) => Math.min(totalPages - 1, p + 1))}
                className="px-1.5 py-0.5 rounded hover:bg-white/15 disabled:opacity-35 cursor-pointer"
              >
                ›
              </button>
            </div>
          )}
          <div className="inline-flex rounded-lg bg-white/10 p-0.5 border border-white/15">
            {(
              [
                { id: "2x2", label: "2×2", icon: Grid2x2 },
                { id: "3x3", label: "3×3", icon: Grid3x3 },
                { id: "1+3", label: "1+3", icon: Grid2x2 },
              ] as const
            ).map((opt) => {
              const Icon = opt.icon;
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => setLayout(opt.id)}
                  className={`inline-flex items-center gap-1 px-2.5 py-1 rounded-md text-xs cursor-pointer ${
                    layout === opt.id
                      ? "bg-white/18 text-white font-semibold"
                      : "text-zinc-300 hover:text-white"
                  }`}
                >
                  <Icon className="w-3.5 h-3.5" />
                  <span>{opt.label}</span>
                </button>
              );
            })}
          </div>
          {toast && (
            <span className="px-2.5 py-1 rounded-full bg-white/10 border border-white/20 text-xs text-white/90">
              {toast}
            </span>
          )}
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Đóng Multi-View"
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/10 hover:bg-white/20 text-xs text-white cursor-pointer"
        >
          <X className="w-4 h-4" />
          <span>Đóng</span>
        </button>
      </div>

      {liveChannels.length === 0 ? (
        <div className="flex-1 flex items-center justify-center text-sm text-zinc-400">
          Hiện chưa có kênh nào đang ghi hình để hiển thị trên Multi-View.
        </div>
      ) : (
        <div className={`flex-1 min-h-0 grid gap-3 overflow-y-auto ${gridClass}`}>
          {visibleChannels.map((ch, idx) => (
            <MultiViewTile
              key={ch.id}
              channel={ch}
              previewPort={previewPort}
              muted={unmutedId !== ch.id}
              focused={focusedId === ch.id}
              spotlight={layout === "1+3" && idx === 0}
              onFocus={handleTileFocus}
              onToggleMute={handleTileToggleMute}
              onBookmark={handleTileBookmark}
              onInstantReplay={handleTileInstantReplay}
              onExpand={handleTileExpand}
              onStop={onStopChannel}
            />
          ))}
        </div>
      )}
    </div>
  );
}

interface MultiViewTileProps {
  channel: Channel;
  previewPort: number;
  muted: boolean;
  focused: boolean;
  spotlight: boolean;
  onFocus: (id: string) => void;
  onToggleMute: (id: string) => void;
  onBookmark: (id: string, name: string) => void;
  onInstantReplay: (id: string, name: string, secs: number) => void;
  onExpand: (id: string) => void;
  onStop: (id: string) => void;
}

const MultiViewTile = memo(function MultiViewTile({
  channel,
  previewPort,
  muted,
  focused,
  spotlight,
  onFocus,
  onToggleMute,
  onBookmark,
  onInstantReplay,
  onExpand,
  onStop,
}: MultiViewTileProps) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const [tileError, setTileError] = useState(false);
  const [reloadSeq, setReloadSeq] = useState(0);

  useEffect(() => {
    const video = videoRef.current;
    if (!video || !channel.activeSessionId || !previewPort) return;
    setTileError(false);
    const src = `http://127.0.0.1:${previewPort}/live/${encodeURIComponent(
      channel.activeSessionId
    )}/index.m3u8`;

    let hls: Hls | null = null;
    let retryTimer: number | null = null;
    if (Hls.isSupported()) {
      hls = new Hls({
        enableWorker: true,
        liveSyncDurationCount: 2,
        liveMaxLatencyDurationCount: 6,
      });
      hls.loadSource(src);
      hls.attachMedia(video);
      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        video.play().catch(() => {});
      });
      let mediaRecoveries = 0;
      let networkRetries = 0;
      hls.on(Hls.Events.ERROR, (_ev, data) => {
        if (!data.fatal || !hls) return;
        if (data.type === Hls.ErrorTypes.NETWORK_ERROR && networkRetries < 5) {
          networkRetries += 1;
          const delayMs = Math.min(8000, 1000 * 2 ** (networkRetries - 1));
          if (retryTimer !== null) window.clearTimeout(retryTimer);
          retryTimer = window.setTimeout(() => {
            retryTimer = null;
            hls?.startLoad();
          }, delayMs);
        } else if (data.type === Hls.ErrorTypes.MEDIA_ERROR && mediaRecoveries < 2) {
          mediaRecoveries += 1;
          hls.recoverMediaError();
        } else {
          hls.destroy();
          hls = null;
          setTileError(true);
        }
      });
    } else if (video.canPlayType("application/vnd.apple.mpegurl")) {
      video.src = src;
      video.play().catch(() => {});
    }
    return () => {
      if (retryTimer !== null) {
        window.clearTimeout(retryTimer);
        retryTimer = null;
      }
      hls?.destroy();
      video.pause();
      video.removeAttribute("src");
      video.load();
    };
  }, [channel.activeSessionId, previewPort, reloadSeq]);

  useEffect(() => {
    if (videoRef.current) videoRef.current.muted = muted;
  }, [muted]);

  return (
    <div
      onClick={() => onFocus(channel.id)}
      className={`relative rounded-xl overflow-hidden bg-black border transition-colors min-h-0 aspect-video md:aspect-auto md:h-full ${
        spotlight ? "md:col-span-2 md:row-span-3" : ""
      } ${focused ? "border-teal-400" : "border-white/15"}`}
    >
      <video
        ref={videoRef}
        muted={muted}
        playsInline
        autoPlay
        className="absolute inset-0 w-full h-full object-contain bg-black"
      />
      {tileError && (
        <div className="z-[5] absolute inset-0 bg-black/75 flex flex-col items-center justify-center gap-2 p-2 text-center">
          <span className="text-[11px] text-rose-300">Mất tín hiệu xem trước</span>
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              setReloadSeq((n) => n + 1);
            }}
            className="sv-btn h-[26px] px-2.5 text-[11px]"
          >
            Thử lại
          </button>
        </div>
      )}
      <div className="z-10 absolute inset-x-0 top-0 px-2.5 py-1.5 bg-gradient-to-b from-black/80 to-transparent flex items-center justify-between gap-2">
        <span className="text-xs font-medium text-white truncate">
          {channel.displayName}
        </span>
        <span className="px-1.5 py-0.5 rounded bg-[var(--sv-rec)] text-[10px] font-semibold text-white">
          REC
        </span>
      </div>
      <div className="z-10 absolute inset-x-0 bottom-0 px-2.5 py-2 bg-gradient-to-t from-black/85 to-transparent flex items-center justify-between gap-1.5">
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onToggleMute(channel.id);
            }}
            aria-label={muted ? "Bật tiếng" : "Tắt tiếng"}
            className="p-1.5 rounded-lg bg-black/60 hover:bg-white/20 text-white cursor-pointer"
          >
            {muted ? (
              <VolumeX className="w-3.5 h-3.5 text-zinc-300" />
            ) : (
              <Volume2 className="w-3.5 h-3.5 text-teal-300" />
            )}
          </button>
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onBookmark(channel.id, channel.displayName);
            }}
            title="Đánh dấu highlight (B)"
            className="p-1.5 rounded-lg bg-black/65 hover:bg-black/85 text-amber-300 cursor-pointer"
          >
            <Bookmark className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onInstantReplay(channel.id, channel.displayName, 30);
            }}
            title="Cắt nóng 30 giây vừa qua"
            className="inline-flex items-center gap-1 px-2 py-1 rounded-lg bg-black/65 hover:bg-black/85 text-[10px] font-medium text-white cursor-pointer"
          >
            <Scissors className="w-3 h-3" />
            <span>30s</span>
          </button>
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onInstantReplay(channel.id, channel.displayName, 60);
            }}
            title="Cắt nóng 60 giây vừa qua"
            className="px-1.5 py-1 rounded-lg bg-black/65 hover:bg-black/85 text-[10px] font-medium text-white cursor-pointer"
          >
            60s
          </button>
        </div>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onExpand(channel.id);
            }}
            title="Phóng to"
            className="p-1.5 rounded-lg bg-black/60 hover:bg-white/20 text-white cursor-pointer"
          >
            <Maximize2 className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onStop(channel.id);
            }}
            title="Dừng ghi"
            className="p-1.5 rounded-lg bg-[var(--sv-rec)] hover:opacity-90 text-white cursor-pointer"
          >
            <Square className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>
    </div>
  );
});
