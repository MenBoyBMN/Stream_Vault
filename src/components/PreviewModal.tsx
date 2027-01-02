import { useEffect, useRef, useState } from "react";
import Hls from "hls.js";
import {
  Bookmark,
  Play,
  Radio,
  Scissors,
  Square,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { formatError } from "../lib/format";
import {
  DEFAULT_MEDIA_ASPECT,
  aspectRatioNumber,
  formatMediaAspect,
  parseResolutionAspect,
} from "../lib/mediaAspect";
import { ModalPortal } from "./ui/ModalPortal";
import { useEscapeKey } from "../hooks/useEscapeKey";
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
  const mutedRef = useRef(muted);
  const [behindLiveSecs, setBehindLiveSecs] = useState(0);
  const [loadingMsg, setLoadingMsg] = useState<string | null>(
    "Đang khởi tạo bộ đệm phát (4–8 giây đầu)..."
  );
  const [playbackError, setPlaybackError] = useState<string | null>(null);
  const [reloadSeq, setReloadSeq] = useState(0);
  const [clipToast, setClipToast] = useState<string | null>(null);
  const [replayBusy, setReplayBusy] = useState(false);
  const [mediaAspect, setMediaAspect] = useState<string>(
    () => parseResolutionAspect(channel?.resolvedResolution) ?? DEFAULT_MEDIA_ASPECT
  );
  const toastTimerRef = useRef<number | null>(null);

  const syncVideoAspect = (video: HTMLVideoElement | null) => {
    if (!video) return;
    if (video.videoWidth > 0 && video.videoHeight > 0) {
      setMediaAspect(formatMediaAspect(video.videoWidth, video.videoHeight));
    }
  };

  const showClipToast = (msg: string) => {
    setClipToast(msg);
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => {
      toastTimerRef.current = null;
      setClipToast((curr) => (curr === msg ? null : curr));
    }, 2400);
  };

  useEffect(() => {
    return () => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
    };
  }, []);

  const channelId = channel?.id ?? null;
  useEffect(() => {
    if (!channelId) return;
    let active = true;
    const unlistenPromise = api.onBossKeyTriggered(() => {
      if (!active) return;
      setMuted(true);
      if (videoRef.current) videoRef.current.muted = true;
    });
    return () => {
      active = false;
      unlistenPromise.then((u) => u()).catch(() => {});
    };
  }, [channelId]);

  const channelStatus = channel?.status ?? null;
  useEffect(() => {
    if (!channelId || channelStatus !== "recording") return;
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.altKey || e.metaKey) return;
      if (
        (e.key === "b" || e.key === "B") &&
        !(e.target instanceof HTMLInputElement) &&
        !(e.target instanceof HTMLTextAreaElement)
      ) {
        void api
          .addLiveBookmark(channelId)
          .then((bm) => showClipToast(`Đã đánh dấu: ${bm.label}`))
          .catch((err) => showClipToast(formatError(err)));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [channelId, channelStatus]);

  useEffect(() => {
    mutedRef.current = muted;
  }, [muted]);

  useEscapeKey(channel !== null, onClose);

  useEffect(() => {
    setMuted(discreetMode);
    setBehindLiveSecs(0);
  }, [discreetMode, channel?.id]);

  useEffect(() => {
    setMediaAspect(
      parseResolutionAspect(channel?.resolvedResolution) ?? DEFAULT_MEDIA_ASPECT
    );
    // Reset only when switching channels or live sessions
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [channel?.id, channel?.activeSessionId]);

  useEffect(() => {
    if (!channel?.activeSessionId || !previewPort) return;
    const video = videoRef.current;
    if (!video) return;

    const src = `http://127.0.0.1:${previewPort}/live/${encodeURIComponent(channel.activeSessionId)}/index.m3u8`;
    setLoadingMsg("Đang nạp phân đoạn video vừa quay...");

    let cancelled = false;
    let retryTimer: number | null = null;
    let networkRetries = 0;
    let mediaRecoveries = 0;
    let lastFragOkAt = 0;
    let lastRecoveryAt = 0;
    let swappedCodecOnce = false;
    const MAX_NETWORK_RETRIES = 15;
    const MAX_MEDIA_RECOVERIES = 5;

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
          networkRetries = 0;
          mediaRecoveries = 0;
          setLoadingMsg(null);
          if (videoRef.current) {
            videoRef.current.muted = mutedRef.current;
            videoRef.current.play().catch(() => {});
          }
        });

        hls.on(Hls.Events.FRAG_BUFFERED, () => {
          networkRetries = 0;
          const now = Date.now();
          if (lastFragOkAt === 0) {
            lastFragOkAt = now;
          } else if (now - lastFragOkAt > 10_000) {
            mediaRecoveries = 0;
            swappedCodecOnce = false;
          }
          setLoadingMsg(null);
        });

        hls.on(Hls.Events.ERROR, (_evt, data) => {
          if (data.fatal) {
            if (data.type === Hls.ErrorTypes.NETWORK_ERROR) {
              if (networkRetries >= MAX_NETWORK_RETRIES) {
                setLoadingMsg(null);
                setPlaybackError(
                  "Không thể tải luồng xem trước sau nhiều lần thử."
                );
                hls.destroy();
                if (hlsRef.current === hls) hlsRef.current = null;
                return;
              }
              networkRetries += 1;
              setLoadingMsg(
                `Đang chờ phân đoạn video (${networkRetries}/${MAX_NETWORK_RETRIES})...`
              );
              if (retryTimer !== null) {
                window.clearTimeout(retryTimer);
              }
              retryTimer = window.setTimeout(() => {
                retryTimer = null;
                if (!cancelled) {
                  hls.loadSource(src);
                }
              }, 1500);
            } else if (data.type === Hls.ErrorTypes.MEDIA_ERROR) {
              const now = Date.now();
              if (now - lastRecoveryAt < 1500) return;
              lastRecoveryAt = now;
              lastFragOkAt = 0;
              if (mediaRecoveries >= MAX_MEDIA_RECOVERIES) {
                setLoadingMsg(null);
                setPlaybackError("Luồng video gặp lỗi giải mã không thể phục hồi.");
                hls.destroy();
                if (hlsRef.current === hls) hlsRef.current = null;
                return;
              }
              mediaRecoveries += 1;
              if (mediaRecoveries >= 2 && !swappedCodecOnce) {
                swappedCodecOnce = true;
                hls.swapAudioCodec();
              }
              hls.recoverMediaError();
            } else {
              setLoadingMsg(null);
              setPlaybackError("Không thể phát luồng xem trước.");
              hls.destroy();
              if (hlsRef.current === hls) hlsRef.current = null;
            }
          }
        });

        hls.loadSource(src);
        hls.attachMedia(video);
      } else if (video.canPlayType("application/vnd.apple.mpegurl")) {
        video.src = src;
        video.muted = mutedRef.current;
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
      video.pause();
      video.removeAttribute("src");
      video.load();
    };
  }, [channel?.activeSessionId, previewPort, reloadSeq]);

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
      hls &&
      typeof hls.liveSyncPosition === "number" &&
      Number.isFinite(hls.liveSyncPosition)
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
      const raw = Math.max(0, Math.floor(edge - v.currentTime));
      const next = raw > 8 ? raw : 0;
      setBehindLiveSecs((prev) => (prev === next ? prev : next));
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
    <ModalPortal>
      <div
        onClick={onClose}
        role="dialog"
        aria-modal="true"
        aria-label={`Xem trực tiếp ${channel.displayName}`}
        className="fixed inset-0 z-50 bg-black/92 flex flex-col sv-backdrop-in"
      >
        {/* Header */}
        <header
          onClick={(e) => e.stopPropagation()}
          className="flex items-center justify-between gap-3 px-4 h-12 border-b border-white/10 bg-black/55 shrink-0"
        >
          <div className="flex items-center gap-3 min-w-0">
            <span
              className={`inline-flex items-center gap-1.5 text-[11px] font-medium px-2.5 py-0.5 rounded-full border shrink-0 ${sMeta.pillClass}`}
            >
              <span className={`w-1.5 h-1.5 rounded-full ${sMeta.dotClass}`} />
              <span>{sMeta.label}</span>
            </span>
            <h2 className="text-sm font-semibold text-zinc-100 truncate">
              {channel.displayName}
              <span className="text-zinc-400 font-num text-xs ml-2">
                Part #{channel.currentPart}
              </span>
            </h2>
          </div>

          <button
            type="button"
            onClick={onClose}
            aria-label="Đóng cửa sổ xem trực tiếp"
            className="p-1.5 rounded-lg text-zinc-300 hover:text-white hover:bg-white/10 transition-colors cursor-pointer shrink-0"
          >
            <X className="w-4 h-4" />
          </button>
        </header>

        {/* Cinema Video Monitor */}
        <div
          onClick={onClose}
          className="sv-cinema-stage relative flex-1 min-h-0 w-full p-3 sm:p-4 flex items-center justify-center overflow-hidden"
        >
          {channel.activeSessionId ? (
            <div
              onClick={(e) => e.stopPropagation()}
              style={
                {
                  aspectRatio: mediaAspect,
                  "--sv-media-ratio": String(aspectRatioNumber(mediaAspect)),
                } as React.CSSProperties
              }
              className="sv-cinema-media relative max-w-full max-h-full rounded-lg overflow-hidden bg-black"
            >
              <video
                ref={videoRef}
                controls
                playsInline
                muted={muted}
                onLoadedMetadata={(e) => syncVideoAspect(e.currentTarget)}
                onResize={(e) => syncVideoAspect(e.currentTarget)}
                onTimeUpdate={handleTimeUpdate}
                onVolumeChange={(e) => setMuted(e.currentTarget.muted)}
                className="absolute inset-0 w-full h-full object-contain"
              />

              {loadingMsg && !playbackError && (
                <div className="pointer-events-none absolute inset-0 flex items-center justify-center bg-black/55">
                  <div className="flex items-center gap-2.5 px-4 py-2.5 rounded-xl sv-glass-float border border-white/15 text-xs text-zinc-100 shadow-lg">
                    <span className="w-3.5 h-3.5 rounded-full border-2 border-white/25 border-t-[var(--sv-accent)] animate-spin" />
                    <span>{loadingMsg}</span>
                  </div>
                </div>
              )}

              {playbackError && (
                <div className="absolute inset-0 flex items-center justify-center bg-black/70 p-4">
                  <div className="flex flex-col items-center gap-3 px-5 py-4 rounded-xl sv-glass-float border border-[var(--sv-rec-line)] text-xs text-zinc-100 shadow-lg max-w-sm text-center">
                    <span className="text-[var(--sv-rec)] font-medium">{playbackError}</span>
                    <button
                      type="button"
                      onClick={() => {
                        setPlaybackError(null);
                        setLoadingMsg("Đang kết nối lại luồng xem trước...");
                        setReloadSeq((n) => n + 1);
                      }}
                      className="sv-btn h-[30px] px-3 text-xs"
                    >
                      Thử tải lại
                    </button>
                  </div>
                </div>
              )}
            </div>
          ) : (
            <div
              onClick={(e) => e.stopPropagation()}
              className="px-5 py-4 rounded-xl sv-glass-float border border-white/15 text-sm text-zinc-300"
            >
              Phiên ghi hình đã kết thúc hoặc chưa bắt đầu.
            </div>
          )}
        </div>

        {/* Broadcast Control Footer */}
        <footer
          onClick={(e) => e.stopPropagation()}
          className="px-4 py-2.5 bg-black/55 border-t border-white/10 flex items-center justify-between flex-wrap gap-3 shrink-0"
        >
          <div className="flex items-center gap-4 text-xs font-num tabular-nums text-zinc-300">
            <span>
              Đã quay:{" "}
              <strong className="text-[var(--sv-accent)]">
                {formatDuration(channel.recordedDurationSecs)}
              </strong>
            </span>
            <span className="text-zinc-600">•</span>
            <span>{formatBytes(channel.recordedBytes)}</span>
            {channel.resolvedResolution && (
              <>
                <span className="text-zinc-600">•</span>
                <span className="text-zinc-200">
                  {channel.resolvedResolution}
                </span>
              </>
            )}
          </div>

          <div className="flex items-center gap-2 flex-wrap">
            {clipToast && (
              <span className="px-2.5 py-1 rounded-full bg-white/10 border border-white/20 text-[11px] text-white/90">
                {clipToast}
              </span>
            )}
            {isRecordingOrGrace && (
              <>
                <button
                  type="button"
                  onClick={() => {
                    void api
                      .addLiveBookmark(channel.id)
                      .then((bm) => showClipToast(`Đã đánh dấu: ${bm.label}`))
                      .catch((err) => showClipToast(formatError(err)));
                  }}
                  title="Đánh dấu mốc highlight để hiện trên timeline Editor (Phím B)"
                  className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/10 hover:bg-white/18 border border-white/20 text-xs text-white transition-colors cursor-pointer"
                >
                  <Bookmark className="w-3.5 h-3.5" />
                  <span>Đánh dấu (B)</span>
                </button>
                <button
                  type="button"
                  disabled={replayBusy}
                  onClick={() => {
                    setReplayBusy(true);
                    showClipToast("Đang cắt nóng 60s...");
                    void api
                      .createInstantReplayClip(channel.id, 60)
                      .then((rec) => showClipToast(`Đã lưu clip: ${rec.fileName}`))
                      .catch((err) => showClipToast(formatError(err)))
                      .finally(() => setReplayBusy(false));
                  }}
                  title="Cắt nóng 60 giây vừa qua thành clip riêng trong Thư viện"
                  className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/10 hover:bg-white/18 border border-white/20 text-xs text-white transition-colors cursor-pointer disabled:opacity-50"
                >
                  <Scissors className="w-3.5 h-3.5" />
                  <span>Cắt 60s</span>
                </button>
              </>
            )}
            <button
              type="button"
              onClick={toggleMute}
              title={
                muted
                  ? "Bật âm thanh nghe trong cửa sổ xem"
                  : "Tắt âm thanh cửa sổ xem (video vẫn ghi đủ tiếng)"
              }
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/10 hover:bg-white/15 border border-white/10 text-xs text-zinc-100 transition-colors cursor-pointer"
            >
              {muted ? (
                <>
                  <VolumeX className="w-3.5 h-3.5 text-[var(--sv-pend)]" />
                  <span>Bật tiếng</span>
                </>
              ) : (
                <>
                  <Volume2 className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
                  <span>Tắt tiếng</span>
                </>
              )}
            </button>

            {channel.activeSessionId && (
              <button
                type="button"
                onClick={jumpToLive}
                title="Nhảy trình phát về thời điểm đang quay mới nhất"
                className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer transition-colors ${
                  behindLiveSecs > 8
                    ? "bg-white/20 border border-white/35 text-white hover:bg-white/25"
                    : "bg-white/10 hover:bg-white/15 text-[var(--sv-accent)] border border-white/10"
                }`}
              >
                <Radio className="w-3.5 h-3.5" />
                <span className="font-num tabular-nums">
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
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 text-xs font-semibold text-white transition-colors cursor-pointer"
              >
                <Square className="w-3 h-3 fill-current" />
                <span>Ngừng quay</span>
              </button>
            )}

            {channel.status === "pausedByUser" && (
              <button
                type="button"
                onClick={() => onResume(channel.id)}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-xs font-semibold text-white transition-colors cursor-pointer"
              >
                <Play className="w-3 h-3 fill-current" />
                <span>Quay tiếp</span>
              </button>
            )}
          </div>
        </footer>
      </div>
    </ModalPortal>
  );
}
