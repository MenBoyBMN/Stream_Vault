import { useEffect, useRef, useState, type ReactNode } from "react";
import { api } from "../lib/api";

interface VideoThumbnailProps {
  recordingId: string;
  previewPort: number;
  alt: string;
  className?: string;
  children?: (hasImage: boolean) => ReactNode;
}

// Lightweight concurrency queue so scrolling a large Library grid doesn't saturate
// Chromium's 6-connection-per-origin limit on 127.0.0.1:previewPort.
const MAX_CONCURRENT_THUMBS = 3;
let activeThumbLoads = 0;
const thumbQueue: Array<() => void> = [];

function enqueueThumbSlot(start: () => void): () => void {
  let cancelled = false;
  let started = false;
  const run = () => {
    if (cancelled) return;
    started = true;
    activeThumbLoads += 1;
    start();
  };
  if (activeThumbLoads < MAX_CONCURRENT_THUMBS) {
    run();
  } else {
    thumbQueue.push(run);
  }
  return () => {
    cancelled = true;
    if (!started) {
      const idx = thumbQueue.indexOf(run);
      if (idx >= 0) thumbQueue.splice(idx, 1);
    }
  };
}

function releaseThumbSlot() {
  activeThumbLoads = Math.max(0, activeThumbLoads - 1);
  while (activeThumbLoads < MAX_CONCURRENT_THUMBS && thumbQueue.length > 0) {
    const next = thumbQueue.shift();
    next?.();
  }
}

export function VideoThumbnail({
  recordingId,
  previewPort,
  alt,
  className = "",
  children,
}: VideoThumbnailProps) {
  const baseSrc = api.recordingThumbnailUrl(previewPort, recordingId);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const imgRef = useRef<HTMLImageElement | null>(null);
  const slotHeldRef = useRef(false);
  const retryTimerRef = useRef<number | null>(null);

  const [inView, setInView] = useState(
    () => typeof IntersectionObserver === "undefined"
  );
  const [slotReady, setSlotReady] = useState(
    () => typeof IntersectionObserver === "undefined"
  );
  const [retryAttempt, setRetryAttempt] = useState(0);
  const [loaded, setLoaded] = useState(false);
  const [failed, setFailed] = useState(false);

  const src =
    baseSrc && retryAttempt > 0
      ? `${baseSrc}${baseSrc.includes("?") ? "&" : "?"}r=${retryAttempt}`
      : baseSrc;

  useEffect(() => {
    setLoaded(false);
    setFailed(false);
    setRetryAttempt(0);
  }, [baseSrc]);

  useEffect(() => {
    if (typeof IntersectionObserver === "undefined") {
      setInView(true);
      return;
    }
    const el = containerRef.current;
    if (!el) return;
    const obs = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          setInView(true);
          obs.disconnect();
        }
      },
      { rootMargin: "200px" }
    );
    obs.observe(el);
    return () => obs.disconnect();
  }, []);

  useEffect(() => {
    if (!inView || !src || failed || loaded) return;
    if (typeof IntersectionObserver === "undefined") {
      setSlotReady(true);
      return;
    }
    const cancel = enqueueThumbSlot(() => {
      slotHeldRef.current = true;
      setSlotReady(true);
    });
    return () => {
      cancel();
      if (slotHeldRef.current) {
        slotHeldRef.current = false;
        releaseThumbSlot();
      }
    };
  }, [inView, src, failed, loaded]);

  useEffect(() => {
    const img = imgRef.current;
    if (slotReady && img && img.complete && img.naturalWidth > 0) {
      setLoaded(true);
      if (slotHeldRef.current) {
        slotHeldRef.current = false;
        releaseThumbSlot();
      }
    }
  }, [slotReady, src]);

  useEffect(() => {
    return () => {
      if (retryTimerRef.current !== null) {
        window.clearTimeout(retryTimerRef.current);
      }
    };
  }, []);

  const showImg = Boolean(src) && !failed && slotReady;
  const hasImage = showImg && loaded;

  return (
    <div
      ref={containerRef}
      className={`relative bg-gradient-to-br from-[#141926] via-[#0E121B] to-[#080A0F] overflow-hidden ${className}`}
    >
      {showImg && src && (
        <img
          ref={imgRef}
          src={src}
          alt={alt}
          decoding="async"
          onLoad={() => {
            setLoaded(true);
            if (slotHeldRef.current) {
              slotHeldRef.current = false;
              releaseThumbSlot();
            }
          }}
          onError={() => {
            if (slotHeldRef.current) {
              slotHeldRef.current = false;
              releaseThumbSlot();
            }
            if (retryAttempt < 2) {
              if (retryTimerRef.current !== null) {
                window.clearTimeout(retryTimerRef.current);
              }
              const nextAttempt = retryAttempt + 1;
              retryTimerRef.current = window.setTimeout(() => {
                retryTimerRef.current = null;
                setRetryAttempt(nextAttempt);
              }, 800 * nextAttempt);
            } else {
              setFailed(true);
            }
          }}
          className={`absolute inset-0 w-full h-full object-cover transition-[opacity,transform] duration-200 ease-[cubic-bezier(0.23,1,0.32,1)] group-hover/thumb:scale-105 ${
            loaded ? "opacity-100" : "opacity-0"
          }`}
        />
      )}
      {hasImage && (
        <div
          aria-hidden="true"
          className="absolute inset-0 bg-gradient-to-t from-black/70 via-black/10 to-black/30 pointer-events-none"
        />
      )}
      {children?.(hasImage)}
    </div>
  );
}
