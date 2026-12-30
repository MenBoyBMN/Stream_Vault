import type { TrimSegment, VideoAnalysisResult } from "../../types";

export interface EditorClipState {
  uid: string;
  recordingId: string | null;
  filePath: string;
  fileName: string;
  token: string;
  proxyToken: string | null;
  durationSecs: number;
  width: number;
  height: number;
  displayWidth?: number;
  displayHeight?: number;
  fps: number;
  hasAudio: boolean;
  vcodec: string | null;
  acodec: string | null;
  audioSampleRate: number | null;
  audioChannels: number | null;
  fileSizeBytes: number;
  channelName?: string | null;
  partNumber?: number | null;
  isExternal?: boolean;
  segments: TrimSegment[];
  historyPast: TrimSegment[][];
  historyFuture: TrimSegment[][];
  analysis?: VideoAnalysisResult | null;
  analysisStatus?: "idle" | "scanning" | "ready" | "error";
  analysisProgress?: number;
  analysisStatusText?: string;
  analysisError?: string | null;
}

export type ToolTab = "trim" | "smart" | "frame" | "audio" | "overlay" | "export";
export type CropPreset = "original" | "16:9" | "9:16" | "1:1" | "4:3" | "free";

export interface ContextMenuState {
  x: number;
  y: number;
  timeSecs: number;
  segIdx: number | null;
}

export const WAVEFORM_BARS = [
  32, 58, 44, 76, 62, 48, 86, 70, 42, 65, 92, 54, 38, 74, 84, 52, 46, 68, 88,
  60, 40, 78, 64, 48, 82, 56, 36, 72, 90, 50, 44, 66, 80, 58, 34, 70, 85, 49,
  62, 74, 45, 68, 82, 55, 38, 76, 60, 46,
];
