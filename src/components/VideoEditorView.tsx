import { useEffect, useMemo, useRef, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  ChevronFirst,
  ChevronLast,
  Crop,
  Download,
  Film,
  FlipHorizontal,
  FlipVertical,
  FolderOpen,
  Image as ImageIcon,
  Layers,
  Pause,
  Play,
  Plus,
  RotateCcw,
  RotateCw,
  Scissors,
  Sliders,
  Trash2,
  Type,
  Upload,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import {
  formatBytes,
  formatDateTime,
  formatDuration,
  platformMeta,
} from "../lib/format";
import type {
  CropConfig,
  EditorExportProgress,
  EditorExportResult,
  EditorImageInfo,
  ExportQuality,
  OverlayPosition,
  RecordingEntry,
  TrimSegment,
} from "../types";

interface EditorClipState {
  uid: string;
  recordingId: string | null;
  filePath: string;
  fileName: string;
  token: string;
  durationSecs: number;
  width: number;
  height: number;
  hasAudio: boolean;
  vcodec: string | null;
  fileSizeBytes: number;
  segments: TrimSegment[];
}

type ToolTab = "trim" | "frame" | "audio" | "overlay" | "export";
type CropPreset = "original" | "16:9" | "9:16" | "1:1" | "4:3" | "free";

interface VideoEditorViewProps {
  recordings: RecordingEntry[];
  previewPort: number;
  saveDir: string;
  discreetMode: boolean;
  ffmpegAvailable: boolean;
  pendingHandoff: { recording: RecordingEntry; seq: number } | null;
  onConsumeHandoff: () => void;
  onGoToLibrary: () => void;
}

const WAVEFORM_BARS = [
  32, 58, 44, 76, 62, 48, 86, 70, 42, 65, 92, 54, 38, 74, 84, 52, 46, 68, 88,
  60, 40, 78, 64, 48, 82, 56, 36, 72, 90, 50, 44, 66, 80, 58, 34, 70, 85, 49,
  62, 74, 45, 68, 82, 55, 38, 76, 60, 46,
];

function formatTimeSec(secs: number): string {
  const s = Math.max(0, secs);
  const hrs = Math.floor(s / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  const whole = Math.floor(rem);
  const tenths = Math.floor((rem - whole) * 10);
  if (hrs > 0) {
    return `${String(hrs).padStart(2, "0")}:${String(mins).padStart(2, "0")}:${String(whole).padStart(2, "0")}.${tenths}`;
  }
  return `${String(mins).padStart(2, "0")}:${String(whole).padStart(2, "0")}.${tenths}`;
}

function formatRulerTick(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  const hrs = Math.floor(s / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  if (hrs > 0) {
    return `${hrs}:${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
  }
  return `${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

function clamp(val: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, val));
}

function defaultOutputStem(clips: EditorClipState[]): string {
  if (clips.length === 0) return "video_chinh_sua";
  const base = clips[0].fileName.replace(/\.[^.]+$/, "");
  return `${base}_edited`;
}

function defaultEditedDir(saveDir: string): string {
  if (!saveDir) return "";
  const sep = saveDir.includes("\\") ? "\\" : "/";
  const trimmed = saveDir.replace(/[\\/]+$/, "");
  return `${trimmed}${sep}Edited`;
}

function computeAspectCrop(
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

function overlayBoxPositionStyle(pos: OverlayPosition): React.CSSProperties {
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

export function VideoEditorView({
  recordings,
  previewPort,
  saveDir,
  discreetMode,
  ffmpegAvailable,
  pendingHandoff,
  onConsumeHandoff,
  onGoToLibrary,
}: VideoEditorViewProps) {
  const [clips, setClips] = useState<EditorClipState[]>([]);
  const [activeClipUid, setActiveClipUid] = useState<string | null>(null);
  const [activeSegmentIdx, setActiveSegmentIdx] = useState<number>(0);

  // Loading & library modal
  const [loadingMedia, setLoadingMedia] = useState(false);
  const [libraryPickerOpen, setLibraryPickerOpen] = useState(false);
  const [librarySearch, setLibrarySearch] = useState("");
  const [editorError, setEditorError] = useState<string | null>(null);

  // Preview playback
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const timelineRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const [playing, setPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [previewMuted, setPreviewMuted] = useState(discreetMode);

  // Tool tab & parameters
  const [toolTab, setToolTab] = useState<ToolTab>("trim");
  const [cropPreset, setCropPreset] = useState<CropPreset>("original");
  const [crop, setCrop] = useState<CropConfig>({
    x: 0,
    y: 0,
    width: 1,
    height: 1,
  });
  const [rotateDeg, setRotateDeg] = useState<number>(0);
  const [flipH, setFlipH] = useState(false);
  const [flipV, setFlipV] = useState(false);
  const [speed, setSpeed] = useState<number>(1.0);
  const [volume, setVolume] = useState<number>(1.0);
  const [muted, setMuted] = useState(false);

  // Text overlay
  const [textEnabled, setTextEnabled] = useState(false);
  const [textContent, setTextContent] = useState("");
  const [textPos, setTextPos] = useState<OverlayPosition>("bottomRight");
  const [textFontSize, setTextFontSize] = useState(28);
  const [textColor, setTextColor] = useState("#ffffff");
  const [textOpacity, setTextOpacity] = useState(0.9);

  // Logo overlay
  const [logoEnabled, setLogoEnabled] = useState(false);
  const [logoInfo, setLogoInfo] = useState<EditorImageInfo | null>(null);
  const [logoPos, setLogoPos] = useState<OverlayPosition>("topRight");
  const [logoWidthPct, setLogoWidthPct] = useState(14);
  const [logoOpacity, setLogoOpacity] = useState(0.85);

  // Export options & progress
  const [frameAccurate, setFrameAccurate] = useState(false);
  const [quality, setQuality] = useState<ExportQuality>("balanced");
  const [outputDir, setOutputDir] = useState(() => defaultEditedDir(saveDir));
  const [outputFileName, setOutputFileName] = useState("video_chinh_sua");
  const [outputNameTouched, setOutputNameTouched] = useState(false);
  const [addToLibrary, setAddToLibrary] = useState(true);
  const [deleteSourcesAfter, setDeleteSourcesAfter] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [exportProgress, setExportProgress] =
    useState<EditorExportProgress | null>(null);
  const [exportResult, setExportResult] = useState<EditorExportResult | null>(
    null
  );

  useEffect(() => {
    setOutputDir((prev) => (prev ? prev : defaultEditedDir(saveDir)));
  }, [saveDir]);

  useEffect(() => {
    let mounted = true;
    const unlisten = api.onEditorExportProgress((prog) => {
      if (mounted) setExportProgress(prog);
    });
    return () => {
      mounted = false;
      unlisten.then((u) => u());
    };
  }, []);

  const activeClip = useMemo(
    () => clips.find((c) => c.uid === activeClipUid) ?? clips[0] ?? null,
    [clips, activeClipUid]
  );

  const activeSegments = activeClip?.segments ?? [];
  const safeSegIdx = clamp(
    activeSegmentIdx,
    0,
    Math.max(0, activeSegments.length - 1)
  );
  const activeSegment = activeSegments[safeSegIdx] ?? null;

  const postRotateSize = useMemo(() => {
    const w = activeClip?.width ?? 1280;
    const h = activeClip?.height ?? 720;
    return rotateDeg % 180 === 90 ? { w: h, h: w } : { w, h };
  }, [activeClip, rotateDeg]);

  useEffect(() => {
    const el = videoRef.current;
    if (!el) return;
    el.playbackRate = speed;
    el.volume = clamp(volume, 0, 1);
    el.muted = previewMuted || muted;
  }, [speed, volume, muted, previewMuted, activeClip?.token]);

  // NLE Spacebar play/pause shortcut when editor has an active clip
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!activeClip) return;
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      if (libraryPickerOpen) {
        if (e.key === "Escape") setLibraryPickerOpen(false);
        return;
      }
      if (e.code === "Space") {
        // Only intercept if editor is visible in DOM
        if (timelineRef.current && timelineRef.current.offsetParent !== null) {
          e.preventDefault();
          const el = videoRef.current;
          if (!el) return;
          if (el.paused) el.play().catch(() => {});
          else el.pause();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [activeClip, libraryPickerOpen]);

  const addMediaPath = async (
    filePath: string,
    recordingId: string | null,
    replaceCurrent = false
  ) => {
    setLoadingMedia(true);
    setEditorError(null);
    setExportResult(null);
    try {
      const info = await api.probeAndRegisterEditorMedia(filePath);
      const newClip: EditorClipState = {
        uid: `${Date.now()}_${Math.random().toString(36).slice(2, 8)}`,
        recordingId,
        filePath: info.filePath,
        fileName: info.fileName,
        token: info.token,
        durationSecs: info.durationSecs,
        width: info.width,
        height: info.height,
        hasAudio: info.hasAudio,
        vcodec: info.vcodec,
        fileSizeBytes: info.fileSizeBytes,
        segments: [{ startSecs: 0, endSecs: info.durationSecs }],
      };

      setClips((prev) => {
        const next = replaceCurrent ? [newClip] : [...prev, newClip];
        if (!outputNameTouched || replaceCurrent) {
          setOutputFileName(defaultOutputStem(next));
        }
        return next;
      });
      setActiveClipUid(newClip.uid);
      setActiveSegmentIdx(0);
      setCurrentTime(0);
      setPlaying(false);
    } catch (err) {
      setEditorError(typeof err === "string" ? err : String(err));
    } finally {
      setLoadingMedia(false);
    }
  };

  useEffect(() => {
    if (!pendingHandoff) return;
    const rec = pendingHandoff.recording;
    onConsumeHandoff();
    setOutputNameTouched(false);
    addMediaPath(rec.filePath, rec.id, true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pendingHandoff?.seq]);

  const handlePickLocalFiles = async () => {
    const selected = await openDialog({
      directory: false,
      multiple: true,
      filters: [
        {
          name: "Video",
          extensions: ["mp4", "mkv", "mov", "webm", "flv", "ts", "avi"],
        },
      ],
      title: "Chọn video từ máy tính",
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    for (const p of paths) {
      if (typeof p === "string") {
        await addMediaPath(p, null, false);
      }
    }
  };

  const handlePickLogoImage = async () => {
    const selected = await openDialog({
      directory: false,
      multiple: false,
      filters: [
        { name: "Hình ảnh", extensions: ["png", "jpg", "jpeg", "webp"] },
      ],
      title: "Chọn ảnh Logo / Watermark",
    });
    if (typeof selected === "string") {
      try {
        const img = await api.registerEditorImage(selected);
        setLogoInfo(img);
        setLogoEnabled(true);
      } catch (err) {
        setEditorError(typeof err === "string" ? err : String(err));
      }
    }
  };

  const handlePickOutputDir = async () => {
    const selected = await openDialog({
      directory: true,
      multiple: false,
      defaultPath: outputDir || saveDir,
      title: "Chọn thư mục lưu video sau chỉnh sửa",
    });
    if (typeof selected === "string") {
      setOutputDir(selected);
    }
  };

  const moveClip = (idx: number, dir: -1 | 1) => {
    setClips((prev) => {
      const target = idx + dir;
      if (target < 0 || target >= prev.length) return prev;
      const copy = [...prev];
      const [item] = copy.splice(idx, 1);
      copy.splice(target, 0, item);
      return copy;
    });
  };

  const removeClip = (uid: string) => {
    setClips((prev) => {
      const next = prev.filter((c) => c.uid !== uid);
      if (activeClipUid === uid) {
        setActiveClipUid(next[0]?.uid ?? null);
        setActiveSegmentIdx(0);
        setCurrentTime(0);
        setPlaying(false);
      }
      return next;
    });
  };

  const updateActiveSegments = (
    updater: (segs: TrimSegment[]) => TrimSegment[]
  ) => {
    if (!activeClip) return;
    setClips((prev) =>
      prev.map((c) =>
        c.uid === activeClip.uid ? { ...c, segments: updater(c.segments) } : c
      )
    );
  };

  const seekTo = (t: number) => {
    if (!activeClip || !videoRef.current) return;
    const clamped = clamp(t, 0, activeClip.durationSecs);
    videoRef.current.currentTime = clamped;
    setCurrentTime(clamped);
  };

  const togglePlay = () => {
    const el = videoRef.current;
    if (!el) return;
    if (el.paused) {
      el.play().catch(() => {});
    } else {
      el.pause();
    }
  };

  const handleSetSegmentStartAtPlayhead = () => {
    if (!activeClip || !activeSegment) return;
    const t = clamp(currentTime, 0, activeSegment.endSecs - 0.1);
    updateActiveSegments((segs) =>
      segs.map((s, i) => (i === safeSegIdx ? { ...s, startSecs: t } : s))
    );
  };

  const handleSetSegmentEndAtPlayhead = () => {
    if (!activeClip || !activeSegment) return;
    const t = clamp(
      currentTime,
      activeSegment.startSecs + 0.1,
      activeClip.durationSecs
    );
    updateActiveSegments((segs) =>
      segs.map((s, i) => (i === safeSegIdx ? { ...s, endSecs: t } : s))
    );
  };

  const handleSplitAtPlayhead = () => {
    if (!activeClip || !activeSegment) return;
    const t = currentTime;
    if (
      t <= activeSegment.startSecs + 0.15 ||
      t >= activeSegment.endSecs - 0.15
    ) {
      setEditorError(
        "Hãy đặt con trỏ vào bên trong đoạn đang chọn (cách 2 đầu ít nhất 0.15s) để tách."
      );
      return;
    }
    setEditorError(null);
    updateActiveSegments((segs) => {
      const next = [...segs];
      const left: TrimSegment = {
        startSecs: activeSegment.startSecs,
        endSecs: t,
      };
      const right: TrimSegment = {
        startSecs: t,
        endSecs: activeSegment.endSecs,
      };
      next.splice(safeSegIdx, 1, left, right);
      return next;
    });
    setActiveSegmentIdx(safeSegIdx + 1);
  };

  const handleAddSegment = () => {
    if (!activeClip) return;
    const lastEnd = activeSegments[activeSegments.length - 1]?.endSecs ?? 0;
    const start =
      lastEnd + 0.5 < activeClip.durationSecs
        ? lastEnd
        : Math.max(0, activeClip.durationSecs * 0.5);
    const end = activeClip.durationSecs;
    if (end - start < 0.1) return;
    updateActiveSegments((segs) => [...segs, { startSecs: start, endSecs: end }]);
    setActiveSegmentIdx(activeSegments.length);
  };

  const handleResetSegments = () => {
    if (!activeClip) return;
    updateActiveSegments(() => [
      { startSecs: 0, endSecs: activeClip.durationSecs },
    ]);
    setActiveSegmentIdx(0);
  };

  const startTimelineDrag = (
    kind: "playhead" | "start" | "end",
    segIdx: number
  ) => {
    if (!activeClip || !timelineRef.current) return;
    const rect = timelineRef.current.getBoundingClientRect();
    const dur = activeClip.durationSecs;

    const onMove = (ev: MouseEvent) => {
      const ratio = clamp((ev.clientX - rect.left) / rect.width, 0, 1);
      const t = ratio * dur;
      if (kind === "playhead") {
        seekTo(t);
      } else if (kind === "start") {
        updateActiveSegments((segs) =>
          segs.map((s, i) =>
            i === segIdx
              ? { ...s, startSecs: clamp(t, 0, s.endSecs - 0.1) }
              : s
          )
        );
      } else if (kind === "end") {
        updateActiveSegments((segs) =>
          segs.map((s, i) =>
            i === segIdx
              ? { ...s, endSecs: clamp(t, s.startSecs + 0.1, dur) }
              : s
          )
        );
      }
    };

    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const startCropDrag = (mode: "move" | "se", e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (!stageRef.current) return;
    const rect = stageRef.current.getBoundingClientRect();
    const startX = e.clientX;
    const startY = e.clientY;
    const init = { ...crop };

    const onMove = (ev: MouseEvent) => {
      const dx = (ev.clientX - startX) / rect.width;
      const dy = (ev.clientY - startY) / rect.height;

      if (mode === "move") {
        setCrop({
          ...init,
          x: clamp(init.x + dx, 0, 1 - init.width),
          y: clamp(init.y + dy, 0, 1 - init.height),
        });
      } else {
        let nextW = clamp(init.width + dx, 0.1, 1 - init.x);
        let nextH = clamp(init.height + dy, 0.1, 1 - init.y);
        if (cropPreset !== "free" && cropPreset !== "original") {
          const targetRatio =
            cropPreset === "16:9"
              ? 16 / 9
              : cropPreset === "9:16"
              ? 9 / 16
              : cropPreset === "1:1"
              ? 1
              : 4 / 3;
          const frameRatio = postRotateSize.w / Math.max(1, postRotateSize.h);
          nextH = clamp((nextW * frameRatio) / targetRatio, 0.1, 1 - init.y);
          if (init.y + nextH > 1) {
            nextH = 1 - init.y;
            nextW = clamp((nextH * targetRatio) / frameRatio, 0.1, 1 - init.x);
          }
        }
        setCrop({ ...init, width: nextW, height: nextH });
      }
    };

    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const applyCropPreset = (preset: CropPreset) => {
    setCropPreset(preset);
    if (preset === "original") {
      setCrop({ x: 0, y: 0, width: 1, height: 1 });
      return;
    }
    if (preset === "free") {
      setCrop({ x: 0.1, y: 0.1, width: 0.8, height: 0.8 });
      return;
    }
    const ratio =
      preset === "16:9"
        ? 16 / 9
        : preset === "9:16"
        ? 9 / 16
        : preset === "1:1"
        ? 1
        : 4 / 3;
    setCrop(computeAspectCrop(ratio, postRotateSize.w, postRotateSize.h));
  };

  const totalKeptSecs = useMemo(
    () =>
      clips.reduce(
        (acc, clip) =>
          acc +
          clip.segments.reduce(
            (sAcc, seg) => sAcc + Math.max(0, seg.endSecs - seg.startSecs),
            0
          ),
        0
      ),
    [clips]
  );

  const estimatedOutSecs = totalKeptSecs / Math.max(0.5, speed);
  const totalSegmentsCount = clips.reduce((a, c) => a + c.segments.length, 0);

  const allSameFormat = useMemo(() => {
    if (clips.length <= 1) return true;
    const f = clips[0];
    return clips.every(
      (c) =>
        c.width === f.width &&
        c.height === f.height &&
        c.vcodec === f.vcodec &&
        c.hasAudio === f.hasAudio
    );
  }, [clips]);

  const textActive = textEnabled && textContent.trim().length > 0;
  const logoActive = logoEnabled && logoInfo !== null;
  const cropActive = cropPreset !== "original";

  const willUseFastCopy =
    clips.length > 0 &&
    !frameAccurate &&
    !cropActive &&
    rotateDeg % 360 === 0 &&
    !flipH &&
    !flipV &&
    Math.abs(speed - 1.0) < 0.001 &&
    !muted &&
    Math.abs(volume - 1.0) < 0.001 &&
    !textActive &&
    !logoActive &&
    allSameFormat;

  const handleExport = async () => {
    if (clips.length === 0) return;
    setExporting(true);
    setEditorError(null);
    setExportResult(null);
    setExportProgress({
      jobId: "",
      percent: 1,
      statusText: "Đang chuẩn bị xuất video...",
      mode: willUseFastCopy ? "fastCopy" : "reencode",
    });

    try {
      const res = await api.exportEditedVideo({
        clips: clips.map((c) => ({
          filePath: c.filePath,
          recordingId: c.recordingId,
          segments: c.segments,
        })),
        crop: cropActive ? crop : null,
        rotateDeg,
        flipH,
        flipV,
        speed,
        volume,
        muted,
        textOverlay: textActive
          ? {
              enabled: true,
              text: textContent.trim(),
              position: textPos,
              fontSize: textFontSize,
              color: textColor,
              opacity: textOpacity,
            }
          : null,
        logoOverlay:
          logoActive && logoInfo
            ? {
                enabled: true,
                imagePath: logoInfo.filePath,
                position: logoPos,
                widthPercent: logoWidthPct,
                opacity: logoOpacity,
              }
            : null,
        frameAccurate,
        quality,
        outputDir: outputDir.trim() || null,
        outputFileName: outputFileName.trim() || defaultOutputStem(clips),
        addToLibrary,
        deleteSourcesAfter,
      });

      setExportResult(res);
      if (deleteSourcesAfter && res.deletedSources > 0) {
        setClips([]);
        setActiveClipUid(null);
      }
    } catch (err) {
      setEditorError(typeof err === "string" ? err : String(err));
    } finally {
      setExporting(false);
    }
  };

  const handleCancelExport = async () => {
    await api.cancelEditorExport();
  };

  const filteredLibraryRecordings = useMemo(() => {
    const q = librarySearch.trim().toLowerCase();
    return recordings.filter((r) => {
      if (!q) return true;
      return (
        r.channelName.toLowerCase().includes(q) ||
        r.fileName.toLowerCase().includes(q)
      );
    });
  }, [recordings, librarySearch]);

  const previewTransformStyle: React.CSSProperties = {
    transform: `rotate(${rotateDeg}deg) scaleX(${flipH ? -1 : 1}) scaleY(${
      flipV ? -1 : 1
    })`,
  };

  const rulerTicks = useMemo(() => {
    const dur = activeClip?.durationSecs ?? 0;
    const count = 6;
    return Array.from({ length: count + 1 }, (_, i) => {
      const pct = (i / count) * 100;
      const secs = (i / count) * dur;
      return { pct, label: dur > 0 ? formatRulerTick(secs) : "00:00" };
    });
  }, [activeClip?.durationSecs]);

  const playheadPct =
    activeClip && activeClip.durationSecs > 0
      ? clamp((currentTime / activeClip.durationSecs) * 100, 0, 100)
      : 0;

  return (
    <div className="flex-1 min-h-0 flex flex-col gap-2.5 select-none">
      {/* 1. TOP NLE WORKSTATION HEADER BAR */}
      <div className="shrink-0 rounded-xl sv-card px-4 py-2.5 flex items-center justify-between gap-3 flex-wrap">
        <div className="flex items-center gap-3 min-w-0">
          <div className="w-8 h-8 rounded-lg bg-teal-500/15 border border-teal-500/30 flex items-center justify-center shrink-0">
            <Scissors className="w-4 h-4 text-teal-400" />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-2 flex-wrap">
              <h1 className="text-sm font-semibold text-zinc-100 tracking-tight">
                Video Studio
              </h1>
              {clips.length > 0 && (
                <span className="text-[11px] font-mono tabular-nums px-2 py-0.5 rounded-md bg-white/[0.05] border border-white/[0.08] text-zinc-300">
                  {clips.length} clip • ~{formatDuration(estimatedOutSecs)}
                </span>
              )}
              <span
                className={`text-[10px] px-2 py-0.5 rounded-full border font-medium ${
                  willUseFastCopy
                    ? "bg-emerald-500/12 border-emerald-500/25 text-emerald-300"
                    : "bg-sky-500/12 border-sky-500/25 text-sky-300"
                }`}
              >
                {clips.length === 0
                  ? "Sẵn sàng"
                  : willUseFastCopy
                  ? "Stream Copy (Siêu nhanh)"
                  : "Re-encode H.264"}
              </span>
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            disabled={loadingMedia || exporting}
            onClick={() => setLibraryPickerOpen(true)}
            className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] disabled:opacity-50 text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
          >
            <Film className="w-3.5 h-3.5 text-teal-400" />
            <span>Thư viện</span>
          </button>
          <button
            type="button"
            disabled={loadingMedia || exporting}
            onClick={handlePickLocalFiles}
            className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] disabled:opacity-50 text-xs font-medium text-zinc-200 transition-colors cursor-pointer"
          >
            <Upload className="w-3.5 h-3.5 text-zinc-300" />
            <span>{loadingMedia ? "Đang nạp..." : "Mở file"}</span>
          </button>
          <button
            type="button"
            disabled={clips.length === 0 || !ffmpegAvailable || exporting}
            onClick={() => setToolTab("export")}
            className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:bg-white/[0.06] disabled:text-zinc-500 text-xs font-semibold text-white shadow-[0_1px_12px_rgba(20,184,166,0.28)] transition-colors cursor-pointer disabled:cursor-not-allowed"
          >
            <Download className="w-3.5 h-3.5" />
            <span>Xuất MP4</span>
          </button>
        </div>
      </div>

      {/* Inline Notifications (FFmpeg missing / Error / Export Success) */}
      {!ffmpegAvailable && (
        <div className="shrink-0 rounded-xl bg-amber-500/10 border border-amber-500/30 px-4 py-2 text-xs text-amber-200">
          Chưa tìm thấy FFmpeg trên hệ thống. Vui lòng cài FFmpeg (hoặc cấu hình trong Cài đặt) để dùng chức năng cắt ghép & xuất video.
        </div>
      )}

      {editorError && (
        <div className="shrink-0 rounded-xl bg-rose-500/15 border border-rose-500/30 px-4 py-2 flex items-center justify-between gap-3 text-xs text-rose-200">
          <span>{editorError}</span>
          <button
            type="button"
            onClick={() => setEditorError(null)}
            className="p-1 rounded hover:bg-rose-500/20 cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {exportResult && (
        <div className="shrink-0 rounded-xl bg-emerald-500/12 border border-emerald-500/30 px-4 py-2.5 flex items-center justify-between gap-3 flex-wrap">
          <div className="flex items-center gap-2.5 text-xs">
            <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
            <div>
              <span className="font-semibold text-emerald-200">
                Xuất thành công:{" "}
              </span>
              <span className="text-emerald-300/90 font-mono">
                {exportResult.fileName} • {formatDuration(exportResult.durationSecs)} •{" "}
                {formatBytes(exportResult.fileSizeBytes)}
                {exportResult.resolution ? ` • ${exportResult.resolution}` : ""}
              </span>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => api.openPathInFolder(exportResult.outputPath)}
              className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white/[0.08] hover:bg-white/[0.14] text-xs text-zinc-100 cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5" />
              <span>Mở thư mục</span>
            </button>
            {exportResult.recording && (
              <button
                type="button"
                onClick={onGoToLibrary}
                className="px-2.5 py-1 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white cursor-pointer"
              >
                Xem Thư viện
              </button>
            )}
            <button
              type="button"
              onClick={() => setExportResult(null)}
              aria-label="Ẩn thông báo"
              className="p-1 rounded hover:bg-white/[0.08] text-zinc-400 cursor-pointer"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      )}

      {/* 2. MIDDLE NLE 3-PANE WORKSPACE: Media Pool | Program Monitor | Inspector */}
      <div className="flex-1 min-h-[340px] md:min-h-0 grid grid-cols-1 md:grid-cols-12 gap-2.5">
        {/* LEFT PANE: Media Pool (Kho Clip) */}
        <section className="md:col-span-3 rounded-xl sv-card flex flex-col min-h-0 overflow-hidden">
          <div className="px-3.5 py-2.5 border-b border-white/[0.06] flex items-center justify-between gap-2 shrink-0 bg-black/20">
            <div className="flex items-center gap-1.5">
              <Layers className="w-3.5 h-3.5 text-teal-400" />
              <h2 className="text-[11px] font-semibold uppercase tracking-[0.08em] text-zinc-300">
                Kho Clip ({clips.length})
              </h2>
            </div>
            <button
              type="button"
              disabled={loadingMedia || exporting}
              onClick={() => setLibraryPickerOpen(true)}
              title="Thêm clip từ Thư viện"
              className="flex items-center gap-1 px-2 py-1 rounded-md bg-white/[0.06] hover:bg-white/[0.11] text-[11px] text-zinc-200 transition-colors cursor-pointer"
            >
              <Plus className="w-3 h-3 text-teal-400" />
              <span>Thêm</span>
            </button>
          </div>

          <div className="flex-1 overflow-y-auto p-2.5 space-y-2">
            {clips.length === 0 ? (
              <div className="h-full min-h-[160px] rounded-xl border border-dashed border-white/[0.08] bg-[#0A0D13]/70 p-5 flex flex-col items-center justify-center text-center gap-2">
                <Film className="w-6 h-6 text-zinc-600" />
                <div className="text-xs text-zinc-400 leading-relaxed">
                  Chưa có clip nào. Chọn từ Thư viện hoặc mở file từ máy để đưa vào timeline.
                </div>
              </div>
            ) : (
              clips.map((clip, idx) => {
                const isActive = clip.uid === activeClip?.uid;
                const keptSec = clip.segments.reduce(
                  (a, s) => a + Math.max(0, s.endSecs - s.startSecs),
                  0
                );
                return (
                  <div
                    key={clip.uid}
                    onClick={() => {
                      setActiveClipUid(clip.uid);
                      setActiveSegmentIdx(0);
                      setCurrentTime(clip.segments[0]?.startSecs ?? 0);
                      setPlaying(false);
                    }}
                    className={`rounded-xl border p-2.5 cursor-pointer transition-all space-y-2 ${
                      isActive
                        ? "bg-teal-500/12 border-teal-400/50 shadow-[inset_0_1px_0_rgba(45,212,191,0.12)]"
                        : "bg-[#0B0E15] border-white/[0.07] hover:border-white/[0.14]"
                    }`}
                  >
                    {/* Card top row: #idx + Filename + Action icons (clean, no overlap) */}
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-1.5 min-w-0 flex-1">
                        <span
                          className={`text-[10px] font-mono font-bold px-1.5 py-0.5 rounded shrink-0 ${
                            isActive
                              ? "bg-teal-500 text-zinc-950"
                              : "bg-white/[0.08] text-zinc-300"
                          }`}
                        >
                          #{idx + 1}
                        </span>
                        <span
                          title={clip.fileName}
                          className="text-xs font-medium text-zinc-100 truncate"
                        >
                          {clip.fileName}
                        </span>
                      </div>

                      <div
                        className="flex items-center gap-0.5 shrink-0"
                        onClick={(e) => e.stopPropagation()}
                      >
                        <button
                          type="button"
                          disabled={idx === 0}
                          onClick={() => moveClip(idx, -1)}
                          title="Đưa lên trước"
                          aria-label="Đưa clip lên trước"
                          className="p-1 rounded hover:bg-white/[0.1] disabled:opacity-25 text-zinc-400 hover:text-zinc-100 cursor-pointer"
                        >
                          <ArrowUp className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          disabled={idx === clips.length - 1}
                          onClick={() => moveClip(idx, 1)}
                          title="Đưa xuống sau"
                          aria-label="Đưa clip xuống sau"
                          className="p-1 rounded hover:bg-white/[0.1] disabled:opacity-25 text-zinc-400 hover:text-zinc-100 cursor-pointer"
                        >
                          <ArrowDown className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          onClick={() => removeClip(clip.uid)}
                          title="Bỏ clip khỏi danh sách"
                          aria-label="Bỏ clip khỏi danh sách"
                          className="p-1 rounded hover:bg-rose-500/20 text-zinc-400 hover:text-rose-300 cursor-pointer"
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      </div>
                    </div>

                    {/* Card meta row */}
                    <div className="flex items-center justify-between gap-1.5 text-[10px] font-mono tabular-nums text-zinc-400">
                      <span className="text-teal-300/90 whitespace-nowrap">
                        {formatDuration(keptSec)}/{formatDuration(clip.durationSecs)}
                      </span>
                      <span className="text-zinc-500 whitespace-nowrap truncate">
                        {clip.width}×{clip.height} • {clip.segments.length}đ
                      </span>
                    </div>
                  </div>
                );
              })
            )}
          </div>

          {clips.length > 0 && (
            <div className="px-3.5 py-2 border-t border-white/[0.06] bg-black/20 text-[11px] text-zinc-400 flex items-center justify-between shrink-0">
              <span>Tổng {totalSegmentsCount} đoạn</span>
              {!allSameFormat ? (
                <span className="text-amber-300">Khác size → tự chuẩn hóa</span>
              ) : (
                <span className="font-mono text-zinc-500">
                  {activeClip?.vcodec ?? "MP4"}
                </span>
              )}
            </div>
          )}
        </section>

        {/* CENTER PANE: Program Monitor & Transport */}
        <section className="md:col-span-5 xl:col-span-6 rounded-xl sv-card flex flex-col min-h-0 overflow-hidden">
          {/* Monitor Top Micro-header */}
          <div className="px-3.5 py-2 border-b border-white/[0.06] flex items-center justify-between gap-2 shrink-0 bg-black/20">
            <div className="flex items-center gap-2 min-w-0">
              <span className="w-1.5 h-1.5 rounded-full bg-teal-400 shrink-0" />
              <span className="text-[11px] font-semibold uppercase tracking-[0.08em] text-zinc-300">
                Màn hình xem trước
              </span>
              {activeClip && (
                <span className="text-[11px] text-zinc-400 truncate font-mono">
                  — {activeClip.fileName}
                </span>
              )}
            </div>
            {activeClip && (
              <div className="flex items-center gap-1.5 shrink-0 font-mono text-[10.5px] text-zinc-400">
                <span className="px-1.5 py-0.5 rounded bg-white/[0.05] border border-white/[0.07]">
                  {postRotateSize.w}×{postRotateSize.h}
                </span>
                {cropActive && (
                  <span className="px-1.5 py-0.5 rounded bg-teal-500/15 border border-teal-500/30 text-teal-300">
                    Crop {cropPreset}
                  </span>
                )}
              </div>
            )}
          </div>

          {/* Video Canvas */}
          <div className="flex-1 min-h-0 bg-[#050609] flex items-center justify-center p-2.5 overflow-hidden">
            {!activeClip ? (
              <div className="w-full h-full flex flex-col items-center justify-center text-center p-6 space-y-3">
                <div className="w-12 h-12 rounded-2xl bg-white/[0.04] border border-white/[0.08] flex items-center justify-center">
                  <Film className="w-6 h-6 text-zinc-500" />
                </div>
                <div className="text-sm font-semibold text-zinc-200">
                  Chọn video để bắt đầu dựng & cắt ghép
                </div>
                <div className="text-xs text-zinc-500 max-w-sm">
                  Hỗ trợ phím Space để Phát/Tạm dừng, kéo thanh timeline bên dưới để chọn đoạn cắt chính xác.
                </div>
                <div className="flex items-center gap-2 pt-1">
                  <button
                    type="button"
                    onClick={() => setLibraryPickerOpen(true)}
                    className="px-3.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-xs text-zinc-200 transition-colors cursor-pointer"
                  >
                    Chọn từ Thư viện
                  </button>
                  <button
                    type="button"
                    onClick={handlePickLocalFiles}
                    className="px-3.5 py-1.5 rounded-lg bg-teal-600 hover:bg-teal-500 text-xs font-semibold text-white transition-colors cursor-pointer"
                  >
                    Mở file từ máy
                  </button>
                </div>
              </div>
            ) : (
              <div
                ref={stageRef}
                className="relative aspect-video max-h-full max-w-full w-full flex items-center justify-center overflow-hidden rounded-lg bg-black ring-1 ring-white/[0.06]"
              >
                <video
                  ref={videoRef}
                  key={activeClip.token}
                  src={`http://127.0.0.1:${previewPort}/editor-media/${activeClip.token}`}
                  onTimeUpdate={(e) =>
                    setCurrentTime(e.currentTarget.currentTime)
                  }
                  onPlay={() => setPlaying(true)}
                  onPause={() => setPlaying(false)}
                  onEnded={() => setPlaying(false)}
                  onClick={togglePlay}
                  style={previewTransformStyle}
                  className="max-w-full max-h-full object-contain cursor-pointer transition-transform duration-150"
                />

                {/* Crop Box Overlay */}
                {cropActive && (
                  <div className="absolute inset-0 pointer-events-none">
                    <div
                      onMouseDown={(e) => startCropDrag("move", e)}
                      style={{
                        left: `${crop.x * 100}%`,
                        top: `${crop.y * 100}%`,
                        width: `${crop.width * 100}%`,
                        height: `${crop.height * 100}%`,
                        boxShadow: "0 0 0 9999px rgba(0, 0, 0, 0.58)",
                      }}
                      className="absolute border-2 border-teal-400 pointer-events-auto cursor-move"
                    >
                      <div className="absolute -top-5 left-0 px-1.5 py-0.5 rounded bg-teal-500 text-[10px] font-semibold text-zinc-950">
                        {cropPreset}
                      </div>
                      <div
                        onMouseDown={(e) => startCropDrag("se", e)}
                        title="Kéo để đổi kích thước vùng cắt"
                        className="absolute -bottom-1.5 -right-1.5 w-3.5 h-3.5 rounded-sm bg-teal-400 border border-zinc-950 cursor-nwse-resize"
                      />
                    </div>
                  </div>
                )}

                {/* Watermark Preview Region */}
                <div
                  style={
                    cropActive
                      ? {
                          left: `${crop.x * 100}%`,
                          top: `${crop.y * 100}%`,
                          width: `${crop.width * 100}%`,
                          height: `${crop.height * 100}%`,
                        }
                      : { inset: 0 }
                  }
                  className="absolute pointer-events-none overflow-hidden"
                >
                  {logoActive && logoInfo && (
                    <img
                      src={`http://127.0.0.1:${previewPort}/editor-media/${logoInfo.token}`}
                      alt="Logo preview"
                      style={{
                        ...overlayBoxPositionStyle(logoPos),
                        width: `${logoWidthPct}%`,
                        opacity: logoOpacity,
                      }}
                      className="absolute object-contain"
                    />
                  )}

                  {textActive && (
                    <div
                      style={{
                        ...overlayBoxPositionStyle(textPos),
                        color: textColor,
                        opacity: textOpacity,
                        fontSize: `${Math.max(10, Math.round(textFontSize * 0.45))}px`,
                        textShadow: "1px 1px 3px rgba(0,0,0,0.8)",
                      }}
                      className="absolute font-semibold whitespace-pre-wrap leading-tight max-w-[85%]"
                    >
                      {textContent}
                    </div>
                  )}
                </div>
              </div>
            )}
          </div>

          {/* Transport Bar */}
          <div className="shrink-0 px-4 py-2 border-t border-white/[0.06] bg-[#0B0E15] flex items-center justify-between gap-3">
            {/* Timecode Left */}
            <div className="text-xs font-mono tabular-nums flex items-center gap-1.5 min-w-[130px]">
              <span className="text-teal-300 font-semibold">
                {formatTimeSec(currentTime)}
              </span>
              <span className="text-zinc-600">/</span>
              <span className="text-zinc-400">
                {formatTimeSec(activeClip?.durationSecs ?? 0)}
              </span>
            </div>

            {/* Playback Controls Center */}
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                disabled={!activeClip}
                onClick={() => seekTo(currentTime - 5)}
                title="Lùi 5 giây"
                className="px-2 py-1 rounded-md bg-white/[0.05] hover:bg-white/[0.1] disabled:opacity-35 text-[11px] font-mono text-zinc-200 cursor-pointer disabled:cursor-not-allowed"
              >
                -5s
              </button>
              <button
                type="button"
                disabled={!activeClip}
                onClick={togglePlay}
                title={playing ? "Tạm dừng (Space)" : "Phát (Space)"}
                aria-label={playing ? "Tạm dừng" : "Phát"}
                className="w-8 h-8 rounded-full bg-teal-500 hover:bg-teal-400 disabled:bg-white/[0.07] disabled:text-zinc-500 text-zinc-950 flex items-center justify-center shadow-sm transition-colors cursor-pointer disabled:cursor-not-allowed"
              >
                {playing ? (
                  <Pause className="w-4 h-4 fill-current" />
                ) : (
                  <Play className="w-4 h-4 fill-current ml-0.5" />
                )}
              </button>
              <button
                type="button"
                disabled={!activeClip}
                onClick={() => seekTo(currentTime + 5)}
                title="Tua tới 5 giây"
                className="px-2 py-1 rounded-md bg-white/[0.05] hover:bg-white/[0.1] disabled:opacity-35 text-[11px] font-mono text-zinc-200 cursor-pointer disabled:cursor-not-allowed"
              >
                +5s
              </button>
            </div>

            {/* Volume & Speed Badge Right */}
            <div className="flex items-center justify-end gap-2 min-w-[130px]">
              <span className="text-[11px] font-mono tabular-nums text-zinc-400">
                {speed.toFixed(2).replace(/\.00$/, "")}x
              </span>
              <button
                type="button"
                disabled={!activeClip}
                onClick={() => setPreviewMuted((v) => !v)}
                title={
                  previewMuted ? "Bật tiếng xem trước" : "Tắt tiếng xem trước"
                }
                aria-label={
                  previewMuted ? "Bật tiếng xem trước" : "Tắt tiếng xem trước"
                }
                className="p-1.5 rounded-md bg-white/[0.05] hover:bg-white/[0.1] disabled:opacity-35 text-zinc-300 cursor-pointer"
              >
                {previewMuted || muted ? (
                  <VolumeX className="w-3.5 h-3.5 text-amber-300" />
                ) : (
                  <Volume2 className="w-3.5 h-3.5 text-teal-400" />
                )}
              </button>
            </div>
          </div>
        </section>

        {/* RIGHT PANE: Inspector (Thuộc tính & Xuất file) */}
        <section className="md:col-span-4 xl:col-span-3 rounded-xl sv-card flex flex-col min-h-0 overflow-hidden">
          {/* 5 Segmented Inspector Tabs */}
          <div className="p-2 border-b border-white/[0.06] bg-black/20 shrink-0">
            <div className="grid grid-cols-5 gap-1 bg-[#090B10] p-1 rounded-lg border border-white/[0.06] text-[10.5px]">
              {(
                [
                  { id: "trim", label: "Cắt", icon: Scissors },
                  { id: "frame", label: "Khung", icon: Crop },
                  { id: "audio", label: "Âm/Tốc", icon: Sliders },
                  { id: "overlay", label: "Chữ", icon: Type },
                  { id: "export", label: "Xuất", icon: Download },
                ] as const
              ).map((t) => {
                const Icon = t.icon;
                const active = toolTab === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => setToolTab(t.id)}
                    className={`flex flex-col items-center justify-center gap-0.5 py-1.5 rounded-md font-medium cursor-pointer transition-colors ${
                      active
                        ? "bg-teal-600 text-white shadow-sm"
                        : "text-zinc-400 hover:text-zinc-200 hover:bg-white/[0.04]"
                    }`}
                  >
                    <Icon className="w-3.5 h-3.5" />
                    <span>{t.label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Scrollable Inspector Body */}
          <div className="flex-1 overflow-y-auto p-3.5 space-y-3 text-xs">
            {toolTab === "trim" && (
              <>
                {activeClip && activeSegment ? (
                  <div className="space-y-3">
                    <div className="flex items-center justify-between text-[11px] text-zinc-400">
                      <span>
                        Đang chỉnh{" "}
                        <strong className="text-zinc-100">
                          Đoạn #{safeSegIdx + 1}
                        </strong>
                      </span>
                      <span className="font-mono text-teal-300 tabular-nums">
                        {formatDuration(
                          Math.max(0, activeSegment.endSecs - activeSegment.startSecs)
                        )}
                      </span>
                    </div>

                    <div className="grid grid-cols-2 gap-2.5">
                      <div>
                        <label className="block text-[11px] text-zinc-400 mb-1">
                          Bắt đầu (giây)
                        </label>
                        <input
                          type="number"
                          step="0.1"
                          min={0}
                          max={Math.max(0, activeSegment.endSecs - 0.1)}
                          value={Number(activeSegment.startSecs.toFixed(1))}
                          onChange={(e) => {
                            const v = clamp(
                              Number(e.target.value) || 0,
                              0,
                              activeSegment.endSecs - 0.1
                            );
                            updateActiveSegments((segs) =>
                              segs.map((s, i) =>
                                i === safeSegIdx ? { ...s, startSecs: v } : s
                              )
                            );
                          }}
                          className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-mono tabular-nums"
                        />
                      </div>

                      <div>
                        <label className="block text-[11px] text-zinc-400 mb-1">
                          Kết thúc (giây)
                        </label>
                        <input
                          type="number"
                          step="0.1"
                          min={activeSegment.startSecs + 0.1}
                          max={activeClip.durationSecs}
                          value={Number(activeSegment.endSecs.toFixed(1))}
                          onChange={(e) => {
                            const v = clamp(
                              Number(e.target.value) || activeClip.durationSecs,
                              activeSegment.startSecs + 0.1,
                              activeClip.durationSecs
                            );
                            updateActiveSegments((segs) =>
                              segs.map((s, i) =>
                                i === safeSegIdx ? { ...s, endSecs: v } : s
                              )
                            );
                          }}
                          className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-mono tabular-nums"
                        />
                      </div>
                    </div>

                    <div className="rounded-lg sv-well p-2.5 text-[11px] text-zinc-400 leading-relaxed">
                      Mẹo: Đặt con trỏ trên timeline rồi nhấn{" "}
                      <strong className="text-amber-300">Tách đoạn</strong> để chia đôi clip, sau đó xóa đoạn thừa hoặc kéo trực tiếp 2 mép xanh trên track V1.
                    </div>
                  </div>
                ) : (
                  <div className="text-zinc-400 text-[11px]">
                    Chọn một clip ở Kho Clip để chỉnh điểm đầu/cuối từng đoạn.
                  </div>
                )}
              </>
            )}

            {toolTab === "frame" && (
              <div className="space-y-3.5">
                <div>
                  <label className="block text-[11px] text-zinc-300 font-medium mb-1.5">
                    Cắt khung hình (Crop)
                  </label>
                  <div className="grid grid-cols-3 gap-1.5">
                    {(
                      [
                        { id: "original", label: "Gốc" },
                        { id: "16:9", label: "16:9" },
                        { id: "9:16", label: "9:16" },
                        { id: "1:1", label: "1:1" },
                        { id: "4:3", label: "4:3" },
                        { id: "free", label: "Tự do" },
                      ] as const
                    ).map((p) => (
                      <button
                        key={p.id}
                        type="button"
                        onClick={() => applyCropPreset(p.id)}
                        className={`py-1.5 rounded-lg border text-[11px] font-medium cursor-pointer transition-colors ${
                          cropPreset === p.id
                            ? "bg-teal-500/20 border-teal-400 text-teal-200"
                            : "bg-[#0B0E15] border-white/[0.08] text-zinc-300 hover:border-white/[0.16]"
                        }`}
                      >
                        {p.label}
                      </button>
                    ))}
                  </div>
                </div>

                {cropActive && (
                  <div className="grid grid-cols-2 gap-2.5 pt-1 text-[11px]">
                    <div>
                      <span className="text-zinc-400 font-mono">
                        Rộng: {Math.round(crop.width * 100)}%
                      </span>
                      <input
                        type="range"
                        min={15}
                        max={100}
                        value={Math.round(crop.width * 100)}
                        onChange={(e) => {
                          const w = clamp(Number(e.target.value) / 100, 0.15, 1);
                          setCrop((c) => ({
                            ...c,
                            width: w,
                            x: Math.min(c.x, 1 - w),
                          }));
                        }}
                        className="w-full accent-teal-500"
                      />
                    </div>
                    <div>
                      <span className="text-zinc-400 font-mono">
                        Cao: {Math.round(crop.height * 100)}%
                      </span>
                      <input
                        type="range"
                        min={15}
                        max={100}
                        value={Math.round(crop.height * 100)}
                        onChange={(e) => {
                          const h = clamp(Number(e.target.value) / 100, 0.15, 1);
                          setCrop((c) => ({
                            ...c,
                            height: h,
                            y: Math.min(c.y, 1 - h),
                          }));
                        }}
                        className="w-full accent-teal-500"
                      />
                    </div>
                  </div>
                )}

                <div className="pt-3 border-t border-white/[0.06] space-y-2">
                  <div className="flex items-center justify-between">
                    <span className="text-[11px] text-zinc-300 font-medium">
                      Xoay & Lật ({rotateDeg}°)
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        setRotateDeg(0);
                        setFlipH(false);
                        setFlipV(false);
                      }}
                      className="flex items-center gap-1 text-[11px] text-zinc-400 hover:text-zinc-200 cursor-pointer"
                    >
                      <RotateCcw className="w-3 h-3" />
                      <span>Đặt lại</span>
                    </button>
                  </div>

                  <div className="grid grid-cols-3 gap-1.5">
                    <button
                      type="button"
                      onClick={() => setRotateDeg((d) => (d + 90) % 360)}
                      className="flex items-center justify-center gap-1 py-1.5 rounded-lg bg-[#0B0E15] border border-white/[0.08] hover:border-white/[0.16] text-[11px] text-zinc-200 cursor-pointer"
                    >
                      <RotateCw className="w-3.5 h-3.5" />
                      <span>90°</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => setFlipH((v) => !v)}
                      className={`flex items-center justify-center gap-1 py-1.5 rounded-lg border text-[11px] cursor-pointer ${
                        flipH
                          ? "bg-teal-500/20 border-teal-400 text-teal-200"
                          : "bg-[#0B0E15] border-white/[0.08] text-zinc-300"
                      }`}
                    >
                      <FlipHorizontal className="w-3.5 h-3.5" />
                      <span>Ngang</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => setFlipV((v) => !v)}
                      className={`flex items-center justify-center gap-1 py-1.5 rounded-lg border text-[11px] cursor-pointer ${
                        flipV
                          ? "bg-teal-500/20 border-teal-400 text-teal-200"
                          : "bg-[#0B0E15] border-white/[0.08] text-zinc-300"
                      }`}
                    >
                      <FlipVertical className="w-3.5 h-3.5" />
                      <span>Dọc</span>
                    </button>
                  </div>
                </div>
              </div>
            )}

            {toolTab === "audio" && (
              <div className="space-y-3.5">
                <div>
                  <div className="flex items-center justify-between mb-1.5">
                    <span className="text-[11px] font-medium text-zinc-300">
                      Tốc độ phát: {speed.toFixed(2)}x
                    </span>
                    <button
                      type="button"
                      onClick={() => setSpeed(1.0)}
                      className="text-[11px] text-zinc-400 hover:text-zinc-200 cursor-pointer"
                    >
                      1.0x
                    </button>
                  </div>
                  <div className="grid grid-cols-6 gap-1 mb-2">
                    {[0.5, 0.75, 1, 1.25, 1.5, 2].map((sp) => (
                      <button
                        key={sp}
                        type="button"
                        onClick={() => setSpeed(sp)}
                        className={`py-1 rounded-md border text-[10.5px] font-mono cursor-pointer ${
                          Math.abs(speed - sp) < 0.01
                            ? "bg-teal-500/20 border-teal-400 text-teal-200"
                            : "bg-[#0B0E15] border-white/[0.08] text-zinc-300"
                        }`}
                      >
                        {sp}x
                      </button>
                    ))}
                  </div>
                  <input
                    type="range"
                    min={0.5}
                    max={2.0}
                    step={0.05}
                    value={speed}
                    onChange={(e) => setSpeed(Number(e.target.value))}
                    className="w-full accent-teal-500"
                  />
                </div>

                <div className="pt-3 border-t border-white/[0.06] space-y-2">
                  <div className="flex items-center justify-between">
                    <span className="text-[11px] font-medium text-zinc-300">
                      Âm lượng: {muted ? "Tắt tiếng" : `${Math.round(volume * 100)}%`}
                    </span>
                    <label className="flex items-center gap-1.5 text-[11px] text-zinc-300 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={muted}
                        onChange={(e) => setMuted(e.target.checked)}
                        className="accent-teal-500"
                      />
                      <span>Tắt tiếng</span>
                    </label>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={2}
                    step={0.05}
                    disabled={muted}
                    value={volume}
                    onChange={(e) => setVolume(Number(e.target.value))}
                    className="w-full accent-teal-500 disabled:opacity-40"
                  />
                </div>
              </div>
            )}

            {toolTab === "overlay" && (
              <div className="space-y-3.5">
                <div className="space-y-2">
                  <label className="flex items-center justify-between cursor-pointer">
                    <span className="text-[11px] font-medium text-zinc-200">
                      Chèn chữ (Text Watermark)
                    </span>
                    <input
                      type="checkbox"
                      checked={textEnabled}
                      onChange={(e) => setTextEnabled(e.target.checked)}
                      className="accent-teal-500"
                    />
                  </label>

                  {textEnabled && (
                    <div className="space-y-2 pl-2.5 border-l border-white/[0.08]">
                      <input
                        type="text"
                        value={textContent}
                        onChange={(e) => setTextContent(e.target.value)}
                        placeholder="Nhập nội dung chữ..."
                        className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs"
                      />
                      <div className="grid grid-cols-3 gap-1.5">
                        <select
                          value={textPos}
                          onChange={(e) =>
                            setTextPos(e.target.value as OverlayPosition)
                          }
                          className="px-2 py-1 rounded-md sv-input text-[11px]"
                        >
                          <option value="topLeft">Trên-Trái</option>
                          <option value="topRight">Trên-Phải</option>
                          <option value="bottomLeft">Dưới-Trái</option>
                          <option value="bottomRight">Dưới-Phải</option>
                          <option value="center">Giữa</option>
                        </select>
                        <input
                          type="number"
                          min={14}
                          max={120}
                          value={textFontSize}
                          onChange={(e) =>
                            setTextFontSize(Number(e.target.value) || 28)
                          }
                          title="Cỡ chữ"
                          className="px-2 py-1 rounded-md sv-input text-[11px] font-mono"
                        />
                        <input
                          type="color"
                          value={textColor}
                          onChange={(e) => setTextColor(e.target.value)}
                          title="Màu chữ"
                          className="w-full h-7 rounded-md sv-input cursor-pointer"
                        />
                      </div>
                      <div className="flex items-center gap-2 text-[11px] text-zinc-400">
                        <span>Độ mờ: {Math.round(textOpacity * 100)}%</span>
                        <input
                          type="range"
                          min={0.15}
                          max={1}
                          step={0.05}
                          value={textOpacity}
                          onChange={(e) =>
                            setTextOpacity(Number(e.target.value))
                          }
                          className="flex-1 accent-teal-500"
                        />
                      </div>
                    </div>
                  )}
                </div>

                <div className="pt-3 border-t border-white/[0.06] space-y-2">
                  <label className="flex items-center justify-between cursor-pointer">
                    <span className="text-[11px] font-medium text-zinc-200">
                      Chèn ảnh Logo / Watermark
                    </span>
                    <input
                      type="checkbox"
                      checked={logoEnabled}
                      onChange={(e) => setLogoEnabled(e.target.checked)}
                      className="accent-teal-500"
                    />
                  </label>

                  {logoEnabled && (
                    <div className="space-y-2 pl-2.5 border-l border-white/[0.08]">
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          onClick={handlePickLogoImage}
                          className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] text-[11px] text-zinc-200 cursor-pointer shrink-0"
                        >
                          <ImageIcon className="w-3.5 h-3.5 text-teal-400" />
                          <span>Chọn ảnh</span>
                        </button>
                        <span className="text-[11px] text-zinc-400 truncate">
                          {logoInfo ? logoInfo.fileName : "Chưa chọn ảnh"}
                        </span>
                      </div>

                      <div className="grid grid-cols-2 gap-2">
                        <select
                          value={logoPos}
                          onChange={(e) =>
                            setLogoPos(e.target.value as OverlayPosition)
                          }
                          className="px-2 py-1 rounded-md sv-input text-[11px]"
                        >
                          <option value="topLeft">Trên-Trái</option>
                          <option value="topRight">Trên-Phải</option>
                          <option value="bottomLeft">Dưới-Trái</option>
                          <option value="bottomRight">Dưới-Phải</option>
                          <option value="center">Giữa</option>
                        </select>
                        <div className="text-[11px] text-zinc-400 flex items-center gap-1.5">
                          <span>Cỡ {logoWidthPct}%</span>
                          <input
                            type="range"
                            min={5}
                            max={45}
                            value={logoWidthPct}
                            onChange={(e) =>
                              setLogoWidthPct(Number(e.target.value))
                            }
                            className="flex-1 accent-teal-500"
                          />
                        </div>
                      </div>

                      <div className="flex items-center gap-2 text-[11px] text-zinc-400">
                        <span>Độ mờ: {Math.round(logoOpacity * 100)}%</span>
                        <input
                          type="range"
                          min={0.15}
                          max={1}
                          step={0.05}
                          value={logoOpacity}
                          onChange={(e) =>
                            setLogoOpacity(Number(e.target.value))
                          }
                          className="flex-1 accent-teal-500"
                        />
                      </div>
                    </div>
                  )}
                </div>
              </div>
            )}

            {toolTab === "export" && (
              <div className="space-y-3">
                <div>
                  <label className="block text-[11px] text-zinc-400 mb-1">
                    Tên file đầu ra (.mp4)
                  </label>
                  <input
                    type="text"
                    value={outputFileName}
                    onChange={(e) => {
                      setOutputNameTouched(true);
                      setOutputFileName(e.target.value);
                    }}
                    className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-mono"
                  />
                </div>

                <div>
                  <label className="block text-[11px] text-zinc-400 mb-1">
                    Thư mục lưu
                  </label>
                  <div className="flex gap-1.5">
                    <input
                      type="text"
                      value={outputDir}
                      onChange={(e) => setOutputDir(e.target.value)}
                      className="flex-1 min-w-0 px-2.5 py-1.5 rounded-lg sv-input text-[11px] font-mono"
                    />
                    <button
                      type="button"
                      onClick={handlePickOutputDir}
                      className="px-2.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-[11px] text-zinc-200 cursor-pointer shrink-0"
                    >
                      Chọn
                    </button>
                  </div>
                </div>

                {!willUseFastCopy && (
                  <div>
                    <label className="block text-[11px] text-zinc-400 mb-1">
                      Chất lượng mã hóa
                    </label>
                    <select
                      value={quality}
                      onChange={(e) =>
                        setQuality(e.target.value as ExportQuality)
                      }
                      className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs"
                    >
                      <option value="high">Cao (CRF 18 — gần như gốc)</option>
                      <option value="balanced">Cân bằng (CRF 23 — khuyên dùng)</option>
                      <option value="light">Nhẹ (CRF 28 — xuất nhanh, file nhỏ)</option>
                    </select>
                  </div>
                )}

                <div className="space-y-1.5 pt-1 text-[11px] text-zinc-300">
                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={frameAccurate}
                      onChange={(e) => setFrameAccurate(e.target.checked)}
                      className="accent-teal-500"
                    />
                    <span>Cắt chính xác từng khung hình (tắt Stream Copy)</span>
                  </label>

                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={addToLibrary}
                      onChange={(e) => setAddToLibrary(e.target.checked)}
                      className="accent-teal-500"
                    />
                    <span>Thêm vào Thư viện (gắn nhãn Đã chỉnh sửa)</span>
                  </label>

                  <label className="flex items-center gap-2 cursor-pointer text-amber-200/90">
                    <input
                      type="checkbox"
                      checked={deleteSourcesAfter}
                      onChange={(e) => setDeleteSourcesAfter(e.target.checked)}
                      className="accent-amber-500"
                    />
                    <span>Xóa file gốc sau khi xuất thành công</span>
                  </label>
                </div>
              </div>
            )}
          </div>

          {/* Pinned Bottom Export Action Bar (always visible in Inspector) */}
          <div className="shrink-0 p-3 border-t border-white/[0.06] bg-black/25 space-y-2.5">
            {exporting && exportProgress && (
              <div className="space-y-1.5 rounded-lg bg-[#090B10] border border-white/[0.08] p-2">
                <div className="flex items-center justify-between text-[11px]">
                  <span className="text-zinc-300 truncate">
                    {exportProgress.statusText}
                  </span>
                  <span className="font-mono tabular-nums text-teal-300">
                    {Math.round(exportProgress.percent)}%
                  </span>
                </div>
                <div className="w-full h-1.5 bg-white/[0.08] rounded-full overflow-hidden">
                  <div
                    className="h-full bg-teal-500 transition-all duration-150"
                    style={{ width: `${Math.round(exportProgress.percent)}%` }}
                  />
                </div>
              </div>
            )}

            <div className="flex items-center justify-between text-[11px] text-zinc-400">
              <span className="truncate font-mono">{outputFileName}.mp4</span>
              <button
                type="button"
                onClick={() => setToolTab("export")}
                className="text-teal-300 hover:text-teal-200 shrink-0 ml-2 cursor-pointer"
              >
                Cấu hình xuất
              </button>
            </div>

            {exporting ? (
              <button
                type="button"
                onClick={handleCancelExport}
                className="w-full py-2 rounded-lg bg-rose-600 hover:bg-rose-500 text-xs font-semibold text-white cursor-pointer"
              >
                Hủy xuất video
              </button>
            ) : (
              <button
                type="button"
                disabled={clips.length === 0 || !ffmpegAvailable}
                onClick={handleExport}
                className="w-full py-2 rounded-lg bg-teal-600 hover:bg-teal-500 disabled:bg-white/[0.06] disabled:text-zinc-500 text-xs font-semibold text-white shadow-[0_1px_10px_rgba(20,184,166,0.22)] transition-colors cursor-pointer disabled:cursor-not-allowed"
              >
                Xuất video MP4
              </button>
            )}
          </div>
        </section>
      </div>

      {/* 3. BOTTOM FULL-WIDTH NLE TIMELINE DOCK */}
      <section className="h-[200px] xl:h-[224px] shrink-0 rounded-xl sv-card flex flex-col overflow-hidden">
        {/* Timeline Action Toolbar (CapCut / DaVinci style) */}
        <div className="h-10 shrink-0 px-3.5 border-b border-white/[0.06] bg-black/25 flex items-center justify-between gap-3 overflow-x-auto">
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              disabled={!activeClip}
              onClick={handleSplitAtPlayhead}
              title="Tách đôi đoạn tại vị trí con trỏ"
              className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-amber-500/15 hover:bg-amber-500/25 border border-amber-500/30 disabled:opacity-35 text-[11px] font-medium text-amber-200 cursor-pointer disabled:cursor-not-allowed"
            >
              <Scissors className="w-3 h-3" />
              <span>Tách đoạn</span>
            </button>

            <button
              type="button"
              disabled={!activeClip}
              onClick={handleSetSegmentStartAtPlayhead}
              title="Đặt điểm bắt đầu đoạn tại con trỏ"
              className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.07] disabled:opacity-35 text-[11px] text-teal-300 cursor-pointer disabled:cursor-not-allowed"
            >
              <ChevronFirst className="w-3.5 h-3.5" />
              <span>Đặt Đầu</span>
            </button>

            <button
              type="button"
              disabled={!activeClip}
              onClick={handleSetSegmentEndAtPlayhead}
              title="Đặt điểm kết thúc đoạn tại con trỏ"
              className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.07] disabled:opacity-35 text-[11px] text-teal-300 cursor-pointer disabled:cursor-not-allowed"
            >
              <span>Đặt Cuối</span>
              <ChevronLast className="w-3.5 h-3.5" />
            </button>

            <div className="h-4 w-px bg-white/[0.08] mx-0.5" />

            <button
              type="button"
              disabled={!activeClip}
              onClick={handleAddSegment}
              className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-white/[0.05] hover:bg-white/[0.1] disabled:opacity-35 text-[11px] text-zinc-200 cursor-pointer disabled:cursor-not-allowed"
            >
              <Plus className="w-3 h-3" />
              <span>Thêm đoạn</span>
            </button>

            <button
              type="button"
              disabled={!activeClip}
              onClick={handleResetSegments}
              className="flex items-center gap-1 px-2 py-1 rounded-md hover:bg-white/[0.07] disabled:opacity-35 text-[11px] text-zinc-400 hover:text-zinc-200 cursor-pointer disabled:cursor-not-allowed"
            >
              <RotateCcw className="w-3 h-3" />
              <span>Đặt lại</span>
            </button>
          </div>

          {/* Segment Selector Pills */}
          <div className="flex items-center gap-1.5 overflow-x-auto">
            {activeSegments.map((seg, i) => (
              <div
                key={i}
                onClick={() => {
                  setActiveSegmentIdx(i);
                  seekTo(seg.startSecs);
                }}
                className={`flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[11px] font-mono tabular-nums border cursor-pointer shrink-0 transition-colors ${
                  i === safeSegIdx
                    ? "bg-teal-500/18 border-teal-400/50 text-teal-200"
                    : "bg-white/[0.03] border-white/[0.07] text-zinc-400 hover:text-zinc-200"
                }`}
              >
                <span>
                  Đoạn {i + 1}: {formatTimeSec(seg.startSecs)} → {formatTimeSec(seg.endSecs)}
                </span>
                {activeSegments.length > 1 && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      updateActiveSegments((segs) =>
                        segs.filter((_, idx) => idx !== i)
                      );
                      setActiveSegmentIdx(0);
                    }}
                    title="Bỏ đoạn này"
                    className="text-zinc-400 hover:text-rose-300 cursor-pointer"
                  >
                    <X className="w-3 h-3" />
                  </button>
                )}
              </div>
            ))}
          </div>
        </div>

        {/* Multi-Track Canvas */}
        <div className="flex-1 min-h-0 flex flex-col bg-[#080A0F]">
          {/* Time Ruler Row */}
          <div className="h-6 shrink-0 flex border-b border-white/[0.06] bg-[#0B0E15]">
            <div className="w-16 shrink-0 border-r border-white/[0.06] flex items-center justify-center text-[10px] font-mono text-zinc-500">
              TC
            </div>
            <div
              onMouseDown={(e) => {
                if (!activeClip || !timelineRef.current) return;
                const rect = timelineRef.current.getBoundingClientRect();
                const r = clamp((e.clientX - rect.left) / rect.width, 0, 1);
                seekTo(r * activeClip.durationSecs);
                startTimelineDrag("playhead", safeSegIdx);
              }}
              className="relative flex-1 cursor-pointer sv-timeline-grid overflow-hidden"
            >
              {rulerTicks.map((tick, idx) => (
                <div
                  key={idx}
                  style={{ left: `${tick.pct}%` }}
                  className={`absolute top-0 bottom-0 flex items-center text-[9.5px] font-mono tabular-nums text-zinc-500 pointer-events-none ${
                    idx === rulerTicks.length - 1
                      ? "-translate-x-full pr-1.5"
                      : idx > 0
                      ? "-translate-x-1/2"
                      : "pl-1.5"
                  }`}
                >
                  {tick.label}
                </div>
              ))}
            </div>
          </div>

          {/* Synchronized Tracks Body (V1, A1, T1) */}
          <div className="flex-1 min-h-0 flex relative">
            {/* Left Track Headers Column */}
            <div className="w-16 shrink-0 border-r border-white/[0.06] bg-[#0B0E15] flex flex-col divide-y divide-white/[0.05]">
              <div className="flex-1 flex items-center justify-center gap-1 text-[10.5px] font-mono font-semibold text-teal-300">
                <Film className="w-3 h-3 text-teal-400" />
                <span>V1</span>
              </div>
              <div className="h-10 flex items-center justify-center gap-1 text-[10.5px] font-mono font-semibold text-emerald-300/90">
                <Volume2 className="w-3 h-3 text-emerald-400/80" />
                <span>A1</span>
              </div>
              <div className="h-7 flex items-center justify-center gap-1 text-[10px] font-mono font-semibold text-zinc-400">
                <Type className="w-3 h-3 text-zinc-500" />
                <span>T1</span>
              </div>
            </div>

            {/* Right Multi-Track Timeline Canvas */}
            <div
              ref={timelineRef}
              onMouseDown={(e) => {
                if (!activeClip || !timelineRef.current) return;
                const rect = timelineRef.current.getBoundingClientRect();
                const r = clamp((e.clientX - rect.left) / rect.width, 0, 1);
                seekTo(r * activeClip.durationSecs);
                startTimelineDrag("playhead", safeSegIdx);
              }}
              className="relative flex-1 flex flex-col divide-y divide-white/[0.05] sv-timeline-grid cursor-pointer overflow-hidden"
            >
              {/* Track V1: Video Segments */}
              <div className="relative flex-1 bg-black/25">
                {!activeClip ? (
                  <div className="h-full flex items-center justify-center text-[11px] text-zinc-600">
                    Chưa có clip trên track V1
                  </div>
                ) : (
                  activeSegments.map((seg, i) => {
                    const leftPct =
                      (seg.startSecs / activeClip.durationSecs) * 100;
                    const widthPct =
                      ((seg.endSecs - seg.startSecs) /
                        activeClip.durationSecs) *
                      100;
                    const selected = i === safeSegIdx;
                    return (
                      <div
                        key={i}
                        onMouseDown={(e) => {
                          e.stopPropagation();
                          setActiveSegmentIdx(i);
                        }}
                        style={{
                          left: `${leftPct}%`,
                          width: `${Math.max(1.5, widthPct)}%`,
                        }}
                        className={`absolute top-1.5 bottom-1.5 rounded-md overflow-hidden transition-colors ${
                          selected
                            ? "bg-teal-500/30 border border-teal-400 shadow-[0_0_12px_rgba(20,184,166,0.18)]"
                            : "bg-emerald-500/18 border border-emerald-500/40 hover:bg-emerald-500/25"
                        }`}
                      >
                        <div className="px-3 h-full flex items-center justify-between gap-2 pointer-events-none">
                          <span className="text-[11px] font-medium text-zinc-100 truncate">
                            Đoạn {i + 1} • {activeClip.fileName}
                          </span>
                          <span className="text-[10px] font-mono tabular-nums text-teal-200/90 shrink-0">
                            {formatDuration(seg.endSecs - seg.startSecs)}
                          </span>
                        </div>

                        {selected && (
                          <>
                            <div
                              onMouseDown={(e) => {
                                e.stopPropagation();
                                startTimelineDrag("start", i);
                              }}
                              title="Kéo chỉnh điểm đầu"
                              className="absolute left-0 top-0 bottom-0 w-2.5 bg-teal-400 hover:bg-teal-300 cursor-ew-resize flex items-center justify-center"
                            >
                              <span className="w-0.5 h-3 bg-zinc-950/70 rounded-full" />
                            </div>
                            <div
                              onMouseDown={(e) => {
                                e.stopPropagation();
                                startTimelineDrag("end", i);
                              }}
                              title="Kéo chỉnh điểm cuối"
                              className="absolute right-0 top-0 bottom-0 w-2.5 bg-teal-400 hover:bg-teal-300 cursor-ew-resize flex items-center justify-center"
                            >
                              <span className="w-0.5 h-3 bg-zinc-950/70 rounded-full" />
                            </div>
                          </>
                        )}
                      </div>
                    );
                  })
                )}
              </div>

              {/* Track A1: Audio Waveform Lane */}
              <div className="relative h-10 bg-black/15">
                {activeClip &&
                  activeSegments.map((seg, i) => {
                    const leftPct =
                      (seg.startSecs / activeClip.durationSecs) * 100;
                    const widthPct =
                      ((seg.endSecs - seg.startSecs) /
                        activeClip.durationSecs) *
                      100;
                    const isAudioOff = muted || !activeClip.hasAudio;
                    return (
                      <div
                        key={i}
                        style={{
                          left: `${leftPct}%`,
                          width: `${Math.max(1.5, widthPct)}%`,
                        }}
                        className={`absolute top-1 bottom-1 rounded px-1 flex items-center gap-[2px] overflow-hidden border ${
                          isAudioOff
                            ? "bg-zinc-800/30 border-zinc-700/40"
                            : "bg-emerald-500/12 border-emerald-500/30"
                        }`}
                      >
                        {isAudioOff ? (
                          <div className="w-full h-px bg-zinc-600/60" />
                        ) : (
                          WAVEFORM_BARS.map((h, barIdx) => (
                            <span
                              key={barIdx}
                              style={{
                                height: `${clamp(
                                  Math.round(h * clamp(volume, 0.3, 1.3)),
                                  15,
                                  92
                                )}%`,
                              }}
                              className="flex-1 min-w-[2px] rounded-full bg-emerald-400/55"
                            />
                          ))
                        )}
                      </div>
                    );
                  })}
              </div>

              {/* Track T1: Text / Logo Overlay Lane */}
              <div
                onClick={(e) => {
                  e.stopPropagation();
                  setToolTab("overlay");
                }}
                className="relative h-7 bg-black/10 flex items-center px-2.5 gap-2"
              >
                {textActive || logoActive ? (
                  <>
                    {textActive && (
                      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-violet-500/20 border border-violet-400/40 text-[10px] text-violet-200 truncate max-w-[220px]">
                        <Type className="w-2.5 h-2.5 shrink-0" />
                        <span className="truncate">{textContent}</span>
                      </span>
                    )}
                    {logoActive && logoInfo && (
                      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-sky-500/20 border border-sky-400/40 text-[10px] text-sky-200 truncate max-w-[180px]">
                        <ImageIcon className="w-2.5 h-2.5 shrink-0" />
                        <span className="truncate">{logoInfo.fileName}</span>
                      </span>
                    )}
                  </>
                ) : (
                  <span className="text-[10px] text-zinc-600 hover:text-zinc-400 transition-colors">
                    Track Chữ / Logo — nhấn để thêm watermark
                  </span>
                )}
              </div>

              {/* Full-Height Playhead Line */}
              {activeClip && (
                <div
                  style={{ left: `${playheadPct}%` }}
                  className="absolute top-0 bottom-0 w-[2px] bg-rose-500 shadow-[0_0_8px_rgba(244,63,94,0.8)] pointer-events-none z-10"
                >
                  <div className=" -translate-x-[5px] -translate-y-0.5 w-3 h-2.5 bg-rose-500 rounded-b-sm" />
                </div>
              )}
            </div>
          </div>
        </div>
      </section>

      {/* Library Picker Modal */}
      {libraryPickerOpen && (
        <div
          onClick={() => setLibraryPickerOpen(false)}
          className="fixed inset-0 z-50 bg-black/80 backdrop-blur-md flex items-center justify-center p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-2xl rounded-2xl bg-[#111520] border border-white/[0.1] shadow-2xl overflow-hidden max-h-[85vh] flex flex-col"
          >
            <div className="flex items-center justify-between px-4 py-3.5 border-b border-white/[0.07] bg-[#0D1017]">
              <span className="text-sm font-semibold text-zinc-100">
                Chọn video từ Thư viện đã quay
              </span>
              <button
                type="button"
                onClick={() => setLibraryPickerOpen(false)}
                className="p-1 rounded-lg hover:bg-white/[0.07] text-zinc-400 cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="p-3 border-b border-white/[0.07]">
              <input
                type="text"
                autoFocus
                value={librarySearch}
                onChange={(e) => setLibrarySearch(e.target.value)}
                placeholder="Tìm theo tên kênh hoặc tên file..."
                className="w-full px-3 py-1.5 rounded-lg sv-input text-xs"
              />
            </div>

            <div className="flex-1 overflow-y-auto p-3 space-y-2">
              {filteredLibraryRecordings.length === 0 ? (
                <div className="text-center text-xs text-zinc-400 py-8">
                  Không có video nào trong Thư viện.
                </div>
              ) : (
                filteredLibraryRecordings.map((rec) => {
                  const pMeta = platformMeta(rec.platform);
                  return (
                    <div
                      key={rec.id}
                      onClick={async () => {
                        setLibraryPickerOpen(false);
                        await addMediaPath(rec.filePath, rec.id, false);
                      }}
                      className="rounded-lg bg-[#0A0D13] border border-white/[0.08] hover:border-teal-500/50 p-3 flex items-center justify-between gap-3 cursor-pointer"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span
                            className={`text-[10px] font-mono font-bold px-1.5 py-0.5 rounded border ${pMeta.badgeClass}`}
                          >
                            {pMeta.tag}
                          </span>
                          <span className="text-xs font-semibold text-zinc-100 truncate">
                            {rec.channelName}
                          </span>
                          {rec.isEdited && (
                            <span className="text-[10px] px-1.5 py-0.5 rounded bg-violet-500/15 text-violet-300 border border-violet-500/30">
                              Đã chỉnh sửa
                            </span>
                          )}
                        </div>
                        <div className="text-[11px] text-zinc-400 mt-1 font-mono truncate">
                          {rec.fileName} • {formatDuration(rec.durationSecs)} •{" "}
                          {formatBytes(rec.fileSizeBytes)} •{" "}
                          {formatDateTime(rec.startedAt)}
                        </div>
                      </div>
                      <span className="px-2.5 py-1 rounded-md bg-teal-500/15 text-teal-300 text-xs font-medium shrink-0">
                        + Thêm
                      </span>
                    </div>
                  );
                })
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
