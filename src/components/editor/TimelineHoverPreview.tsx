import type React from "react";

interface TimelineHoverPreviewProps {
  containerRef: React.RefObject<HTMLDivElement | null>;
  thumbRef: React.RefObject<HTMLDivElement | null>;
  timeRef: React.RefObject<HTMLSpanElement | null>;
  badgeRef: React.RefObject<HTMLSpanElement | null>;
}

export function TimelineHoverPreview({
  containerRef,
  thumbRef,
  timeRef,
  badgeRef,
}: TimelineHoverPreviewProps) {
  return (
    <div
      ref={containerRef}
      style={{ opacity: 0, left: "0px" }}
      className="fixed z-40 pointer-events-none w-[164px] rounded-lg overflow-hidden bg-[#0B0E15] border border-white/[0.18] shadow-2xl transition-opacity duration-75"
    >
      <div
        ref={thumbRef}
        className="w-[160px] h-[90px] mx-auto bg-black bg-no-repeat"
      />
      <div className="px-2 py-1 flex items-center justify-between gap-1 text-[10px] font-mono tabular-nums text-zinc-100 bg-[#0B0E15]">
        <span ref={timeRef}>00:00.0</span>
        <span
          ref={badgeRef}
          className="hidden px-1 rounded bg-rose-500/25 text-rose-200 text-[9px] font-sans font-medium"
        />
      </div>
    </div>
  );
}
