import { useEffect, useState, type ReactNode } from "react";
import { api } from "../lib/api";

interface VideoThumbnailProps {
  recordingId: string;
  previewPort: number;
  alt: string;
  className?: string;
  children?: (hasImage: boolean) => ReactNode;
}

export function VideoThumbnail({
  recordingId,
  previewPort,
  alt,
  className = "",
  children,
}: VideoThumbnailProps) {
  const src = api.recordingThumbnailUrl(previewPort, recordingId);
  const [loaded, setLoaded] = useState(false);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setLoaded(false);
    setFailed(false);
  }, [src]);

  const showImg = Boolean(src) && !failed;
  const hasImage = showImg && loaded;

  return (
    <div
      className={`relative bg-gradient-to-br from-[#141926] via-[#0E121B] to-[#080A0F] overflow-hidden ${className}`}
    >
      {showImg && src && (
        <img
          src={src}
          alt={alt}
          loading="lazy"
          decoding="async"
          onLoad={() => setLoaded(true)}
          onError={() => setFailed(true)}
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
