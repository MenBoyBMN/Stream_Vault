import type React from "react";
import type { CropConfig, OverlayPosition, TrimSegment } from "../../types";
import type { EditorClipState } from "./types";

export function clamp(val: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, val));
}

export function formatTimeSec(secs: number): string {
  const totalTenths = Math.round(Math.max(0, secs) * 10);
  const tenths = totalTenths % 10;
  const totalWhole = Math.floor(totalTenths / 10);
  const hrs = Math.floor(totalWhole / 3600);
  const mins = Math.floor((totalWhole % 3600) / 60);
  const whole = totalWhole % 60;
  if (hrs > 0) {
    return `${String(hrs).padStart(2, "0")}:${String(mins).padStart(
      2,
      "0"
    )}:${String(whole).padStart(2, "0")}.${tenths}`;
  }
  return `${String(mins).padStart(2, "0")}:${String(whole).padStart(
    2,
    "0"
  )}.${tenths}`;
}

export function formatRulerTick(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  const hrs = Math.floor(s / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  if (hrs > 0) {
    return `${hrs}:${String(mins).padStart(2, "0")}:${String(rem).padStart(
      2,
      "0"
    )}`;
  }
  return `${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

export function defaultOutputStem(clips: EditorClipState[]): string {
  if (clips.length === 0) return "video_chinh_sua";
  const base = clips[0].fileName.replace(/\.[^.]+$/, "");
  return `${base}_edited`;
}

export function defaultEditedDir(saveDir: string): string {
  if (!saveDir) return "";
  const sep = saveDir.includes("\\") ? "\\" : "/";
  const trimmed = saveDir.replace(/[\\/]+$/, "");
  return `${trimmed}${sep}Edited`;
}

export function computeAspectCrop(
  ratio: number,
  frameW: number,
  frameH: number
): CropConfig {
  const safeW = Math.max(1, frameW);
  const safeH = Math.max(1, frameH);
  const frameRatio = safeW / safeH;

  if (frameRatio > ratio) {
    const wNorm = clamp(ratio / frameRatio, 0.1, 1);
    return {
      x: (1 - wNorm) / 2,
      y: 0,
      width: wNorm,
      height: 1,
    };
  }
  const hNorm = clamp(frameRatio / ratio, 0.1, 1);
  return {
    x: 0,
    y: (1 - hNorm) / 2,
    width: 1,
    height: hNorm,
  };
}

export function overlayBoxPositionStyle(
  pos: OverlayPosition
): React.CSSProperties {
  switch (pos) {
    case "topLeft":
      return { top: "4%", left: "4%" };
    case "topRight":
      return { top: "4%", right: "4%" };
    case "bottomLeft":
      return { bottom: "4%", left: "4%" };
    case "center":
      return {
        top: "50%",
        left: "50%",
        transform: "translate(-50%, -50%)",
      };
    default:
      return { bottom: "4%", right: "4%" };
  }
}

export function sortSegments(segs: TrimSegment[]): TrimSegment[] {
  return [...segs].sort((a, b) => a.startSecs - b.startSecs);
}
