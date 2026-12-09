import { useEffect, useRef, useState } from "react";
import Hls from "hls.js";
import {
  Play,
  Radio,
  Square,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { formatBytes, formatDuration, statusMeta } from "../lib/format";
import type { Channel } from "../types";

interface PreviewModalProps {
  channel: Channel | null;
  previewPort: number;
  discreetMode: boolean;
  onClose: () => void;
  onStop: (id: string) => void;
  onResume: (id: string) => void;
}

export function PreviewModal({
  channel,
  previewPort,
  discreetMode,
  onClose,
  onStop,
  onResume,
}: PreviewModalProps) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const hlsRef = useRef<Hls | null>(null);
  const [muted, setMuted] = useState(discreetMode);
  const [behindLiveSecs, setBehindLiveSecs] = useState(0);
  const [loadingMsg, setLoadingMsg] = useState<string | null>(
    "Đang khởi tạo bộ đệm phát (4–8 giây đầu)..."
  );

  useEffect(() => {
    setMuted(discreetMode);
    setBehindLiveSecs(0);
  }, [discreetMode, channel?.id]);

  useEffect(() => {
    if (!channel?.activeSessionId || !previewPort) return;
    const video = videoRef.current;
    if (!video) return;

    const src = `http://127.0.0.1:${previewPort}/live/${channel.activeSessionId}/index.m3u8`;
    setLoadingMsg("Đang nạp phân đoạn video vừa quay...");

    let cancelled = false;
    let retryTimer: number | null = null;

    const attachHls = () => {
      if (cancelled || !videoRef.current) return;

      if (hlsRef.current) {
        hlsRef.current.destroy();
        hlsRef.current = null;
      }

      if (Hls.isSupported()) {
        const hls = new Hls({
          enableWorker: true,
          lowLatencyMode: false,
          liveSyncDurationCount: 2,
          liveMaxLatencyDurationCount: 6,
          manifestLoadingMaxRetry: 10,
          manifestLoadingRetryDelay: 1200,
          levelLoadingMaxRetry: 10,
          fragLoadingMaxRetry: 8,
        });
        hlsRef.current = hls;

        hls.on(Hls.Events.MANIFEST_PARSED, () => {
          setLoadingMsg(null);
          if (videoRef.current) {
            videoRef.current.muted = muted;
            videoRef.current.play().catch(() => {});
          }
        });

        hls.on(Hls.Events.FRAG_BUFFERED, () => {
          setLoadingMsg(null);
        });

        hls.on(Hls.Events.ERROR, (_evt, data) => {
          if (data.fatal) {
            if (data.type === Hls.ErrorTypes.NETWORK_ERROR) {
              setLoadingMsg("Đang chờ phân đoạn đầu tiên được ghi xuống đĩa...");
              retryTimer = window.setTimeout(() => {
                if (!cancelled) {
                  hls.loadSource(src);
                }
              }, 1500);
            } else if (data.type === Hls.ErrorTypes.MEDIA_ERROR) {
              hls.recoverMediaError();
            }
          }
        });

        hls.loadSource(src);
        hls.attachMedia(video);
      } else if (video.canPlayType("application/vnd.apple.mpegurl")) {
        video.src = src;
        video.muted = muted;
        video.play().catch(() => {});
        setLoadingMsg(null);
      }
    };

    attachHls();

    return () => {
      cancelled = true;
      if (retryTimer !== null) window.clearTimeout(retryTimer);
      if (hlsRef.current) {
        hlsRef.current.destroy();
        hlsRef.current = null;
      }
    };
  }, [channel?.activeSessionId, previewPort]);

  useEffect(() => {
    if (videoRef.current) {
      videoRef.current.muted = muted;
      if (!muted && videoRef.current.volume === 0) {
        videoRef.current.volume = 1;
      }
    }
  }, [muted]);

  if (!channel) return null;

  const sMeta = statusMeta(channel.status);
  const isRecordingOrGrace =
    channel.status === "recording" || channel.status === "graceWait";

  const getLiveEdge = (): number => {
    const v = videoRef.current;
    const hls = hlsRef.current;
    if (!v) return 0;
    const seekEnd =
      v.seekable.length > 0 ? v.seekable.end(v.seekable.length - 1) : 0;
    const syncPos =
      hls && typeof hls.liveSyncPosition === "number" && Number.isFinite(hls.liveSyncPosition)
        ? hls.liveSyncPosition
        : 0;
    const fallbackEdge = seekEnd > 1.5 ? seekEnd - 1.5 : seekEnd;
    return Math.max(syncPos, fallbackEdge);
  };

  const handleTimeUpdate = () => {
    const v = videoRef.current;
    if (!v) return;
    const edge = getLiveEdge();
    if (edge > 0) {
      setBehindLiveSecs(Math.max(0, Math.floor(edge - v.currentTime)));
    }
  };

  const toggleMute = () => {
    const next = !muted;
    setMuted(next);
    const v = videoRef.current;
    if (v) {
      v.muted = next;
      if (!next && v.volume === 0) {
        v.volume = 1;
      }
    }
  };

  const jumpToLive = () => {
    const v = videoRef.current;
    const hls = hlsRef.current;
    if (!v) return;
    const target = getLiveEdge();
    if (target > 0) {
      v.currentTime = target;
      if (hls) {
        hls.startLoad(target);
      }
      setBehindLiveSecs(0);
    }
    v.play().catch(() => {});
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/80 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-4xl rounded-xl bg-slate-900 border border-slate-700/80 shadow-2xl overflow-hidden flex flex-col">
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-slate-800">
          <div className="flex items-center gap-3 min-w-0">
            <span
              className={`inline-flex items-center gap-1.5 text-xs px-2.5 py-0.5 rounded-full border ${sMeta.pillClass}`}
            >
              <span className={`w-1.5 h-1.5 rounded-full ${sMeta.dotClass}`} />
              <span>{sMeta.label}</span>
            </span>
            <h2 className="text-sm font-semibold text-slate-100 truncate">
              Xem tiến độ: {channel.displayName} (Part #{channel.currentPart})
            </h2>
          </div>

          <button
            onClick={onClose}
            className="p-1.5 rounded-lg text-slate-400 hover:text-slate-100 hover:bg-slate-800 cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="relative bg-black aspect-video w-full flex items-center justify-center">
          {channel.activeSessionId ? (
            <video
              ref={videoRef}
              controls
              playsInline
              muted={muted}
              onTimeUpdate={handleTimeUpdate}
              onVolumeChange={(e) => setMuted(e.currentTarget.muted)}
              className="w-full h-full object-contain"
            />
          ) : (
            <div className="text-sm text-slate-400">
              Phiên ghi hình đã kết thúc hoặc chưa bắt đầu.
            </div>
          )}

          {loadingMsg && channel.activeSessionId && (
            <div className="pointer-events-none absolute inset-0 flex items-center justify-center bg-black/50">
              <div className="px-4 py-2 rounded-lg bg-slate-900/90 border border-slate-700 text-xs text-slate-200">
                {loadingMsg}
              </div>
            </div>
          )}
        </div>

        <div className="px-5 py-3.5 bg-slate-950/70 border-t border-slate-800 flex items-center justify-between flex-wrap gap-3">
          <div className="flex items-center gap-4 text-xs font-mono text-slate-300">
            <span>
              Đã quay:{" "}
              <strong className="text-teal-300">
                {formatDuration(channel.recordedDurationSecs)}
              </strong>
            </span>
            <span>Dung lượng: {formatBytes(channel.recordedBytes)}</span>
            {channel.resolvedResolution && (
              <span>Chất lượng: {channel.resolvedResolution}</span>
            )}
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={toggleMute}
              title={
                muted
                  ? "Bật âm thanh nghe trong cửa sổ xem"
                  : "Tắt âm thanh cửa sổ xem (video vẫn ghi đủ tiếng)"
              }
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-slate-800 hover:bg-slate-700 text-xs text-slate-200 cursor-pointer"
            >
              {muted ? (
                <>
                  <VolumeX className="w-3.5 h-3.5 text-amber-400" />
                  <span>Bật tiếng</span>
                </>
              ) : (
                <>
                  <Volume2 className="w-3.5 h-3.5 text-teal-400" />
                  <span>Tắt tiếng</span>
                </>
              )}
            </button>

            {channel.activeSessionId && (
              <button
                type="button"
                onClick={jumpToLive}
                title="Nhảy trình phát về thời điểm đang quay mới nhất (khi bạn vừa tua lại)"
                className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs cursor-pointer transition-colors ${
                  behindLiveSecs > 8
                    ? "bg-teal-600/25 border border-teal-500/50 text-teal-200 hover:bg-teal-600/40"
                    : "bg-slate-800 hover:bg-slate-700 text-teal-300 border border-transparent"
                }`}
              >
                <Radio className="w-3.5 h-3.5" />
                <span>
                  {behindLiveSecs > 8
                    ? `Về Live (-${formatDuration(behindLiveSecs)})`
                    : "Đang ở Live"}
                </span>
              </button>
            )}

            {isRecordingOrGrace && (
              <button
                type="button"
                onClick={() => onStop(channel.id)}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 text-xs font-medium text-white cursor-pointer"
              >
                <Square className="w-3.5 h-3.5 fill-current" />
                <span>Ngừng quay</span>
              </button>
            )}

            {channel.status === "pausedByUser" && (
              <button
                type="button"
                onClick={() => onResume(channel.id)}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white cursor-pointer"
              >
                <Play className="w-3.5 h-3.5 fill-current" />
                <span>Quay tiếp</span>
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
