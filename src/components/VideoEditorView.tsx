import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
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
  Grid,
  Image as ImageIcon,
  Layers,
  Loader2,
  Pause,
  Play,
  Plus,
  Redo2,
  RotateCcw,
  RotateCw,
  Scissors,
  Sliders,
  Sparkles,
  Trash2,
  Type,
  Undo2,
  Upload,
  Volume2,
  VolumeX,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { api } from "../lib/api";
import { formatBytes, formatDuration } from "../lib/format";
import { ExportQueueDrawer } from "./editor/ExportQueueDrawer";
import { HotkeyModal } from "./editor/HotkeyModal";
import {
  formatHotkeyBadge,
  isLayoutHotkeyAction,
  loadEditorHotkeys,
  normalizeKeyFromEvent,
  resetEditorHotkeys,
  saveEditorHotkeys,
  type EditorHotkeyAction,
  type EditorHotkeyMap,
} from "./editor/hotkeys";
import {
  SvExpandStageIcon,
  SvKeyboardIcon,
  SvPanelLeftIcon,
  SvPanelRightIcon,
} from "./icons/StreamVaultIcons";
import { LibraryPickerModal } from "./editor/LibraryPickerModal";
import { SmartCutPanel } from "./editor/SmartCutPanel";
import { StoryboardModal } from "./editor/StoryboardModal";
import { TimelineHoverPreview } from "./editor/TimelineHoverPreview";
import {
  SMART_CUT_PRESETS,
  computeSmartCut,
  formatDeadReasonLabel,
  getSpriteFrameMetrics,
} from "./editor/smartCut";
import {
  WAVEFORM_BARS,
  type ContextMenuState,
  type CropPreset,
  type EditorClipState,
  type ToolTab,
} from "./editor/types";
import {
  clamp,
  computeAspectCrop,
  defaultEditedDir,
  defaultOutputStem,
  formatRulerTick,
  formatTimeSec,
  overlayBoxPositionStyle,
  sortSegments,
} from "./editor/utils";
import type {
  AvailableVideoEncoder,
  CropConfig,
  DeadRegion,
  EditorExportQueueJob,
  EditorImageInfo,
  EditorProxyProgress,
  ExportEncoder,
  ExportQuality,
  OverlayPosition,
  RecordingEntry,
  SessionBookmark,
  SmartCutOptions,
  SmartCutPresetId,
  TrimSegment,
} from "../types";

const EDITOR_OUTPUT_DIR_STORAGE_KEY = "streamvault.editor.outputDir";
const EDITOR_ENCODER_STORAGE_KEY = "streamvault.editor.encoder";

function isValidExportEncoder(value: string): value is ExportEncoder {
  return (
    value === "auto" ||
    value === "amf" ||
    value === "nvenc" ||
    value === "qsv" ||
    value === "cpu"
  );
}

function readSavedEditorEncoder(): ExportEncoder {
  try {
    const raw = (window.localStorage.getItem(EDITOR_ENCODER_STORAGE_KEY) ?? "").trim();
    return isValidExportEncoder(raw) ? raw : "auto";
  } catch {
    return "auto";
  }
}

function writeSavedEditorEncoder(encoder: ExportEncoder): void {
  try {
    window.localStorage.setItem(EDITOR_ENCODER_STORAGE_KEY, encoder);
  } catch {
    // Ignore storage quota / privacy mode errors
  }
}

function formatEncoderUsedLabel(encoderUsed?: string): string | null {
  switch (encoderUsed) {
    case "copy":
      return "Copy gốc";
    case "amf":
      return "GPU AMD (AMF)";
    case "nvenc":
      return "GPU NVIDIA (NVENC)";
    case "qsv":
      return "GPU Intel (QSV)";
    case "cpu":
      return "CPU (libx264)";
    default:
      return null;
  }
}

function readSavedEditorOutputDir(): string {
  try {
    return (window.localStorage.getItem(EDITOR_OUTPUT_DIR_STORAGE_KEY) ?? "").trim();
  } catch {
    return "";
  }
}

function writeSavedEditorOutputDir(dir: string): void {
  try {
    const trimmed = dir.trim();
    if (trimmed) {
      window.localStorage.setItem(EDITOR_OUTPUT_DIR_STORAGE_KEY, trimmed);
    } else {
      window.localStorage.removeItem(EDITOR_OUTPUT_DIR_STORAGE_KEY);
    }
  } catch {
    // Ignore storage quota / privacy mode errors
  }
}

interface VideoEditorViewProps {
  isActive: boolean;
  recordings: RecordingEntry[];
  previewPort: number;
  saveDir: string;
  discreetMode: boolean;
  appLocked?: boolean;
  ffmpegAvailable: boolean;
  cloudSyncEnabled?: boolean;
  cloudSyncAutoUpload?: boolean;
  pendingHandoff: { recording: RecordingEntry; seq: number } | null;
  onConsumeHandoff: () => void;
  onGoToLibrary: () => void;
  exportQueue: EditorExportQueueJob[];
  onQueueUpdated: (jobs: EditorExportQueueJob[]) => void;
  onViewJobLogs?: (jobId: string) => void;
  onUploadExportJobToDrive?: (job: EditorExportQueueJob) => void;
}

const MP4_SAFE_VCODECS = new Set(["h264", "hevc", "h265", "av1"]);
const MP4_SAFE_ACODECS = new Set(["aac", "mp3"]);

function isMp4SafeVcodec(codec: string | null | undefined): boolean {
  return !!codec && MP4_SAFE_VCODECS.has(codec.toLowerCase());
}

function isMp4SafeAcodec(codec: string | null | undefined): boolean {
  return !!codec && MP4_SAFE_ACODECS.has(codec.toLowerCase());
}

export const VideoEditorView = memo(function VideoEditorView({
  isActive,
  recordings,
  previewPort,
  saveDir,
  discreetMode,
  appLocked = false,
  ffmpegAvailable,
  cloudSyncEnabled = false,
  cloudSyncAutoUpload = false,
  pendingHandoff,
  onConsumeHandoff,
  onGoToLibrary,
  exportQueue,
  onQueueUpdated,
  onViewJobLogs,
  onUploadExportJobToDrive,
}: VideoEditorViewProps) {
  const [clips, setClips] = useState<EditorClipState[]>([]);
  const [activeClipUid, setActiveClipUid] = useState<string | null>(null);
  const [activeSegmentIdx, setActiveSegmentIdx] = useState<number>(0);

  // Loading, proxy & library modal
  const [loadingMedia, setLoadingMedia] = useState(false);
  const [generatingProxyUid, setGeneratingProxyUid] = useState<string | null>(
    null
  );
  const [proxyProgress, setProxyProgress] =
    useState<EditorProxyProgress | null>(null);
  const [scrubSpriteTime, setScrubSpriteTime] = useState<number | null>(null);
  const [videoPlaybackError, setVideoPlaybackError] = useState(false);
  const [libraryPickerOpen, setLibraryPickerOpen] = useState(false);
  const [librarySearch, setLibrarySearch] = useState("");
  const [editorError, setEditorError] = useState<string | null>(null);

  // Smooth zero-rerender playback & timeline DOM refs
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const timelineScrollRef = useRef<HTMLDivElement | null>(null);
  const timelineTrackRef = useRef<HTMLDivElement | null>(null);
  const playheadRef = useRef<HTMLDivElement | null>(null);
  const timecodeRef = useRef<HTMLSpanElement | null>(null);
  const hoverLineRef = useRef<HTMLDivElement | null>(null);
  const hoverLabelRef = useRef<HTMLSpanElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const hoverPreviewRef = useRef<HTMLDivElement | null>(null);
  const hoverThumbRef = useRef<HTMLDivElement | null>(null);
  const hoverTimeRef = useRef<HTMLSpanElement | null>(null);
  const hoverBadgeRef = useRef<HTMLSpanElement | null>(null);
  const waveformCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const heatmapCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const batchCancelRef = useRef(false);
  const scanningFilePathRef = useRef<string | null>(null);
  const activeClipUidRef = useRef<string | null>(null);
  const pendingResumeRef = useRef<{ uid: string; time: number; play: boolean } | null>(null);

  const currentTimeRef = useRef<number>(0);
  const pendingSeekRef = useRef<number | null>(null);
  const lastSeekDispatchAtRef = useRef<number>(0);
  const seekThrottleTimerRef = useRef<number | null>(null);
  const scrubbingRef = useRef(false);
  const lastTimecodeRef = useRef("");
  const autoProxyTriedRef = useRef(new Set<string>());
  const activeDragCleanupRef = useRef<(() => void) | null>(null);
  const timersRef = useRef<Set<number>>(new Set());

  const scheduleTimeout = useCallback((fn: () => void, ms: number) => {
    const id = window.setTimeout(() => {
      timersRef.current.delete(id);
      fn();
    }, ms);
    timersRef.current.add(id);
    return id;
  }, []);

  useEffect(() => {
    const timers = timersRef.current;
    return () => {
      activeDragCleanupRef.current?.();
      if (seekThrottleTimerRef.current !== null) {
        window.clearTimeout(seekThrottleTimerRef.current);
        seekThrottleTimerRef.current = null;
      }
      for (const id of timers) {
        window.clearTimeout(id);
      }
      timers.clear();
    };
  }, []);

  useEffect(() => {
    if (!isActive && videoRef.current && !videoRef.current.paused) {
      videoRef.current.pause();
    }
  }, [isActive]);
  const [inspectorTime, setInspectorTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [previewMuted, setPreviewMuted] = useState(discreetMode);
  const [previewSpeed, setPreviewSpeed] = useState<number>(1);
  const [skipDeletedGaps, setSkipDeletedGaps] = useState(true);
  const [timelineZoom, setTimelineZoom] = useState(1);
  const [markInSecs, setMarkInSecs] = useState<number | null>(null);
  const [markOutSecs, setMarkOutSecs] = useState<number | null>(null);

  // Smart Cut & Storyboard state
  const [smartCutPreset, setSmartCutPreset] = useState<SmartCutPresetId | "custom">("safe");
  const [clipBookmarks, setClipBookmarks] = useState<SessionBookmark[]>([]);
  const [segStartDraft, setSegStartDraft] = useState<string>("");
  const [segEndDraft, setSegEndDraft] = useState<string>("");
  const [editingSegField, setEditingSegField] = useState<"start" | "end" | null>(null);
  const [smartCutOptions, setSmartCutOptions] = useState<SmartCutOptions>(
    () => ({ ...SMART_CUT_PRESETS.safe.options })
  );
  const [storyboardOpen, setStoryboardOpen] = useState(false);
  const [batchScanning, setBatchScanning] = useState(false);

  // Collapsible side panels & editor-scoped customizable hotkeys
  const [leftPanelOpen, setLeftPanelOpen] = useState(true);
  const [rightPanelOpen, setRightPanelOpen] = useState(true);
  const prevPanelsBeforeFocusRef = useRef<{ left: boolean; right: boolean } | null>(null);
  const [hotkeys, setHotkeys] = useState<EditorHotkeyMap>(() => loadEditorHotkeys());
  const [hotkeyModalOpen, setHotkeyModalOpen] = useState(false);
  const [hotkeyHud, setHotkeyHud] = useState<string | null>(null);
  const hudTimerRef = useRef<number | null>(null);

  const flashHotkeyHud = useCallback((text: string) => {
    setHotkeyHud(text);
    if (hudTimerRef.current !== null) {
      window.clearTimeout(hudTimerRef.current);
    }
    hudTimerRef.current = window.setTimeout(() => {
      setHotkeyHud(null);
      hudTimerRef.current = null;
    }, 900);
  }, []);

  useEffect(() => {
    return () => {
      if (hudTimerRef.current !== null) {
        window.clearTimeout(hudTimerRef.current);
      }
    };
  }, []);

  const toggleLeftPanel = useCallback(() => {
    setLeftPanelOpen((curr) => {
      prevPanelsBeforeFocusRef.current = null;
      flashHotkeyHud(
        `${formatHotkeyBadge(hotkeys.toggleLeftPanel)} · ${!curr ? "Hiện Kho Clip" : "Ẩn Kho Clip"}`
      );
      return !curr;
    });
  }, [flashHotkeyHud, hotkeys.toggleLeftPanel]);

  const toggleRightPanel = useCallback(() => {
    setRightPanelOpen((curr) => {
      prevPanelsBeforeFocusRef.current = null;
      flashHotkeyHud(
        `${formatHotkeyBadge(hotkeys.toggleRightPanel)} · ${!curr ? "Hiện Công cụ" : "Ẩn Công cụ"}`
      );
      return !curr;
    });
  }, [flashHotkeyHud, hotkeys.toggleRightPanel]);

  const toggleFocusVideo = useCallback(() => {
    const bothClosed = !leftPanelOpen && !rightPanelOpen;
    if (!bothClosed) {
      prevPanelsBeforeFocusRef.current = { left: leftPanelOpen, right: rightPanelOpen };
      setLeftPanelOpen(false);
      setRightPanelOpen(false);
      flashHotkeyHud(`${formatHotkeyBadge(hotkeys.toggleFocusVideo)} · Mở rộng video chính`);
    } else {
      const prev = prevPanelsBeforeFocusRef.current ?? { left: true, right: true };
      setLeftPanelOpen(prev.left);
      setRightPanelOpen(prev.right);
      flashHotkeyHud(`${formatHotkeyBadge(hotkeys.toggleFocusVideo)} · Hiện lại 2 khung bên`);
    }
  }, [leftPanelOpen, rightPanelOpen, flashHotkeyHud, hotkeys.toggleFocusVideo]);

  const handleUpdateHotkey = useCallback(
    (action: EditorHotkeyAction, key: string) => {
      setHotkeys((prev) => {
        const next = { ...prev, [action]: key };
        saveEditorHotkeys(next);
        return next;
      });
    },
    []
  );

  const handleResetHotkeys = useCallback(() => {
    setHotkeys(resetEditorHotkeys());
  }, []);

  // Right-click context menu
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);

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
  const [frameAccurate, setFrameAccurate] = useState(true);
  const [quality, setQuality] = useState<ExportQuality>("balanced");
  const [encoder, setEncoder] = useState<ExportEncoder>(() =>
    readSavedEditorEncoder()
  );
  const [availableEncoders, setAvailableEncoders] = useState<
    AvailableVideoEncoder[]
  >([]);
  const [loadingEncoders, setLoadingEncoders] = useState<boolean>(true);
  const [outputDirCustom, setOutputDirCustom] = useState<boolean>(
    () => readSavedEditorOutputDir().length > 0
  );
  const [outputDir, setOutputDir] = useState(() => {
    const saved = readSavedEditorOutputDir();
    return saved || defaultEditedDir(saveDir);
  });
  const [outputFileName, setOutputFileName] = useState("video_chinh_sua");
  const [outputNameTouched, setOutputNameTouched] = useState(false);
  const [addToLibrary, setAddToLibrary] = useState(true);
  const [deleteSourcesAfter, setDeleteSourcesAfter] = useState(false);
  const [enqueuing, setEnqueuing] = useState(false);
  const [queueDrawerOpen, setQueueDrawerOpen] = useState(false);
  const [queueToast, setQueueToast] = useState<string | null>(null);
  const [dismissedBannerJobId, setDismissedBannerJobId] = useState<string | null>(
    null
  );
  const handledDeletedJobIdsRef = useRef<Set<string>>(new Set());

  useEffect(() => {
    if (!outputDirCustom) {
      setOutputDir(defaultEditedDir(saveDir));
    }
  }, [saveDir, outputDirCustom]);

  useEffect(() => {
    if (!ffmpegAvailable) return;
    let cancelled = false;
    api
      .getEditorVideoEncoders()
      .then((list) => {
        if (cancelled || !Array.isArray(list)) return;
        setAvailableEncoders(list);
        setEncoder((prev) => {
          if (
            prev !== "auto" &&
            prev !== "cpu" &&
            !list.some((item) => item.id === prev)
          ) {
            writeSavedEditorEncoder("auto");
            return "auto";
          }
          return prev;
        });
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) setLoadingEncoders(false);
      });
    return () => {
      cancelled = true;
    };
  }, [ffmpegAvailable]);

  useEffect(() => {
    let mounted = true;
    const unlistenProxies = api.onEditorProxiesCleared((removedPaths) => {
      if (!mounted || removedPaths.length === 0) return;
      const savedTime = currentTimeRef.current;
      setClips((prev) => {
        if (!prev.some((c) => c.proxyToken !== null)) return prev;
        return prev.map((c) => (c.proxyToken ? { ...c, proxyToken: null } : c));
      });
      setVideoPlaybackError(false);
      scheduleTimeout(() => {
        if (videoRef.current) {
          videoRef.current.currentTime = savedTime;
        }
      }, 80);
    });
    return () => {
      mounted = false;
      unlistenProxies.then((u) => u()).catch(() => {});
    };
  }, [scheduleTimeout]);

  useEffect(() => {
    const newlyDeleted = exportQueue.filter(
      (j) =>
        j.status === "completed" &&
        (j.result?.deletedSources ?? 0) > 0 &&
        !handledDeletedJobIdsRef.current.has(j.id)
    );
    if (newlyDeleted.length === 0) return;
    const pathsToDrop = new Set<string>();
    for (const job of newlyDeleted) {
      handledDeletedJobIdsRef.current.add(job.id);
      for (const p of job.sourcePaths) {
        const norm = p.trim().toLowerCase();
        if (norm) pathsToDrop.add(norm);
      }
    }
    if (pathsToDrop.size === 0) return;
    queueMicrotask(() => {
      setClips((prev) => {
        const filtered = prev.filter(
          (c) => !pathsToDrop.has(c.filePath.trim().toLowerCase())
        );
        if (filtered.length === prev.length) return prev;
        setActiveClipUid((curr) =>
          curr && filtered.some((c) => c.uid === curr)
            ? curr
            : filtered[0]?.uid ?? null
        );
        return filtered;
      });
    });
  }, [exportQueue]);

  const activeClip = useMemo(
    () => clips.find((c) => c.uid === activeClipUid) ?? clips[0] ?? null,
    [clips, activeClipUid]
  );
  activeClipUidRef.current = activeClip?.uid ?? null;

  // Pause & mute editor preview immediately when PIN lock activates.
  useEffect(() => {
    if (!appLocked) return;
    const el = videoRef.current;
    if (el) {
      el.pause();
      el.muted = true;
    }
    setPlaying(false);
  }, [appLocked]);

  // Report currently loaded editor clip paths to backend so Auto-Prune protects only active clips.
  const loadedClipPathsKey = clips.map((c) => c.filePath).join("\0");
  useEffect(() => {
    const paths = loadedClipPathsKey ? loadedClipPathsKey.split("\0") : [];
    api.setActiveEditorMediaPaths(paths).catch(() => {});
  }, [loadedClipPathsKey]);
  useEffect(() => {
    return () => {
      api.setActiveEditorMediaPaths([]).catch(() => {});
    };
  }, []);

  useEffect(() => {
    let active = true;
    const recId = activeClip?.recordingId ?? null;
    if (!recId) {
      setClipBookmarks([]);
      return;
    }
    api
      .listSessionBookmarks(null, recId)
      .then((items) => {
        if (active) setClipBookmarks(items);
      })
      .catch(() => {
        if (active) setClipBookmarks([]);
      });
    return () => {
      active = false;
    };
  }, [activeClip?.recordingId]);

  useEffect(() => {
    let active = true;
    const unlistenPromise = api.onBossKeyTriggered(({ hidden }) => {
      if (!active || !hidden) return;
      setPlaying(false);
      setPreviewMuted(true);
      if (videoRef.current) {
        videoRef.current.pause();
        videoRef.current.muted = true;
      }
    });
    return () => {
      active = false;
      unlistenPromise.then((u) => u()).catch(() => {});
    };
  }, []);

  const activeSegments = useMemo(
    () => activeClip?.segments ?? [],
    [activeClip]
  );
  const safeSegIdx = clamp(
    activeSegmentIdx,
    0,
    Math.max(0, activeSegments.length - 1)
  );
  const activeSegment = activeSegments[safeSegIdx] ?? null;

  const sortedActiveSegments = useMemo(
    () => sortSegments(activeSegments),
    [activeSegments]
  );
  const sortedSegmentsRef = useRef<TrimSegment[]>(sortedActiveSegments);
  sortedSegmentsRef.current = sortedActiveSegments;
  const durationRef = useRef<number>(activeClip?.durationSecs ?? 1);
  durationRef.current = activeClip?.durationSecs ?? 1;
  const skipGapsRef = useRef<boolean>(skipDeletedGaps);
  skipGapsRef.current = skipDeletedGaps;

  const hasProxyRef = useRef<boolean>(Boolean(activeClip?.proxyToken));
  hasProxyRef.current = Boolean(activeClip?.proxyToken);

  const postRotateSize = useMemo(() => {
    const w = activeClip?.displayWidth || activeClip?.width || 1280;
    const h = activeClip?.displayHeight || activeClip?.height || 720;
    return rotateDeg % 180 === 90 ? { w: h, h: w } : { w, h };
  }, [activeClip, rotateDeg]);

  const activeMediaToken = activeClip?.proxyToken ?? activeClip?.token ?? null;

  const smartCutResult = useMemo(() => {
    if (!activeClip?.analysis) return null;
    return computeSmartCut(activeClip.analysis, smartCutOptions);
  }, [activeClip?.analysis, smartCutOptions]);

  const smartCutDeadRef = useRef<DeadRegion[]>([]);
  smartCutDeadRef.current = smartCutResult?.deadRegions ?? [];

  // Subscribe to backend video analysis progress events
  useEffect(() => {
    let mounted = true;
    const unlisten = api.onEditorAnalysisProgress((prog) => {
      if (!mounted) return;
      const targetKey = prog.filePath.trim().toLowerCase();
      setClips((prev) => {
        if (!prev.some((c) => c.filePath.trim().toLowerCase() === targetKey)) {
          return prev;
        }
        return prev.map((c) => {
          if (c.filePath.trim().toLowerCase() !== targetKey) return c;
          return {
            ...c,
            analysisStatus: prog.stage === "done" ? c.analysisStatus : "scanning",
            analysisProgress: prog.percent,
            analysisStatusText: prog.statusText,
          };
        });
      });
    });
    return () => {
      mounted = false;
      unlisten.then((u) => u()).catch(() => {});
    };
  }, []);

  // Draw real audio waveform & visual activity heatmap on canvases
  useEffect(() => {
    const analysis = activeClip?.analysis;
    const waveCanvas = waveformCanvasRef.current;
    if (waveCanvas) {
      const ctx = waveCanvas.getContext("2d");
      if (ctx) {
        const peaks = analysis?.waveformPeaks ?? [];
        const width = Math.min(4096, Math.max(300, Math.round(600 * Math.min(timelineZoom, 6))));
        const height = 36;
        if (waveCanvas.width !== width || waveCanvas.height !== height) {
          waveCanvas.width = width;
          waveCanvas.height = height;
        }
        ctx.clearRect(0, 0, width, height);
        if (peaks.length > 0 && activeClip) {
          const midY = height / 2;
          const isAudioOff = muted || !activeClip.hasAudio;
          const barW = width / peaks.length;
          for (let i = 0; i < peaks.length; i += 1) {
            const amp = clamp((peaks[i] / 100) * clamp(volume, 0.3, 1.4), 0.04, 1);
            const t = (i / peaks.length) * activeClip.durationSecs;
            const inKept = activeClip.segments.some(
              (s) => t >= s.startSecs && t <= s.endSecs
            );
            ctx.fillStyle = isAudioOff
              ? "rgba(113,113,122,0.35)"
              : inKept
              ? "rgba(52,211,153,0.72)"
              : "rgba(244,63,94,0.28)";
            const barH = Math.max(2, amp * (height - 4));
            const x = i * barW;
            ctx.fillRect(x, midY - barH / 2, Math.max(1, barW - 0.5), barH);
          }
        }
      }
    }

    const heatCanvas = heatmapCanvasRef.current;
    if (heatCanvas) {
      const ctx = heatCanvas.getContext("2d");
      if (ctx) {
        const width = Math.min(4096, Math.max(300, Math.round(600 * Math.min(timelineZoom, 6))));
        const height = 6;
        if (heatCanvas.width !== width || heatCanvas.height !== height) {
          heatCanvas.width = width;
          heatCanvas.height = height;
        }
        ctx.clearRect(0, 0, width, height);
        if (analysis && analysis.sampleCount > 0) {
          const count = analysis.sampleCount;
          const cellW = width / count;
          for (let i = 0; i < count; i += 1) {
            const freeze = analysis.freezeFlags[i];
            const personScore = analysis.personScores?.[i];
            const noPerson = typeof personScore === "number" && personScore < 0.35;
            const motion = analysis.motionScores[i] ?? 0;
            if (noPerson) {
              ctx.fillStyle = "rgba(244,63,94,0.85)";
            } else if (freeze) {
              ctx.fillStyle = "rgba(245,158,11,0.85)";
            } else {
              const alpha = clamp(0.15 + motion * 0.85, 0.15, 0.95);
              ctx.fillStyle = `rgba(45,212,191,${alpha.toFixed(2)})`;
            }
            ctx.fillRect(i * cellW, 0, Math.max(1, Math.ceil(cellW)), height);
          }
        }
      }
    }
  }, [activeClip, timelineZoom, muted, volume]);

  // Sync visual playhead & timecode DOM directly without React re-renders
  const paintPlayheadDom = useCallback(
    (t: number, durationSecs: number) => {
      currentTimeRef.current = t;
      if (timecodeRef.current) {
        const formatted = formatTimeSec(t);
        if (formatted !== lastTimecodeRef.current) {
          lastTimecodeRef.current = formatted;
          timecodeRef.current.textContent = formatted;
        }
      }
      if (playheadRef.current && durationSecs > 0) {
        const pct = clamp((t / durationSecs) * 100, 0, 100);
        playheadRef.current.style.left = `${pct}%`;
      }
    },
    []
  );

  // Isolate playback error reset to media source changes so volume/speed tweaks don't clear errors.
  useEffect(() => {
    pendingSeekRef.current = null;
    setVideoPlaybackError(false);
  }, [activeMediaToken]);

  useEffect(() => {
    const el = videoRef.current;
    if (!el) return;
    el.playbackRate = clamp(previewSpeed, 0.25, 16);
    el.volume = clamp(volume, 0, 1);
    el.muted = previewMuted || muted || previewSpeed > 4;
  }, [previewSpeed, volume, muted, previewMuted, activeMediaToken]);

  // Keep Inspector segment time drafts synced when not actively typing.
  useEffect(() => {
    if (!activeSegment) return;
    if (editingSegField !== "start") {
      setSegStartDraft(activeSegment.startSecs.toFixed(1));
    }
    if (editingSegField !== "end") {
      setSegEndDraft(activeSegment.endSecs.toFixed(1));
    }
  }, [activeSegment, editingSegField]);

  // Reset playhead visual when switching clips
  const activeClipId = activeClip?.uid ?? null;
  const activeClipDuration = activeClip?.durationSecs ?? 0;
  useEffect(() => {
    if (!activeClipId) {
      paintPlayheadDom(0, 1);
      setInspectorTime(0);
      return;
    }
    paintPlayheadDom(currentTimeRef.current, activeClipDuration);
  }, [activeClipId, activeClipDuration, paintPlayheadDom]);

  // High-FPS playhead animation loop & smooth gap-skipping during playback
  useEffect(() => {
    if (!playing || !isActive || !activeClip?.uid) return;
    let rafId = 0;
    let lastGapJumpAt = 0;

    const tick = () => {
      const el = videoRef.current;
      if (el && !el.paused && !el.seeking) {
        const t = el.currentTime;
        const dur = durationRef.current;
        paintPlayheadDom(t, dur);

        if (skipGapsRef.current && sortedSegmentsRef.current.length > 0) {
          const sorted = sortedSegmentsRef.current;
          const inside = sorted.find(
            (s) => t >= s.startSecs - 0.05 && t < s.endSecs - 0.03
          );
          if (!inside) {
            const nowMs = performance.now();
            if (nowMs - lastGapJumpAt > 120) {
              const nextSeg = sorted.find((s) => s.startSecs > t - 0.02);
              if (nextSeg) {
                lastGapJumpAt = nowMs;
                el.currentTime = nextSeg.startSecs;
                paintPlayheadDom(nextSeg.startSecs, dur);
              } else {
                const lastEnd = sorted[sorted.length - 1].endSecs;
                if (t >= lastEnd - 0.04) {
                  el.pause();
                  el.currentTime = lastEnd;
                  paintPlayheadDom(lastEnd, dur);
                  setInspectorTime(lastEnd);
                }
              }
            }
          }
        }
      }
      rafId = requestAnimationFrame(tick);
    };

    rafId = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafId);
  }, [playing, isActive, activeClip?.uid, activeClip?.durationSecs, paintPlayheadDom]);

  // Close context menu on outside click / Escape / scroll
  useEffect(() => {
    if (!contextMenu) return;
    const close = () => setContextMenu(null);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setContextMenu(null);
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", onKey);
    window.addEventListener("blur", close);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", close);
    };
  }, [contextMenu]);

  useEffect(() => {
    let mounted = true;
    const unlistenProxy = api.onEditorProxyProgress((prog) => {
      if (!mounted) return;
      if (prog.percent >= 100) {
        setProxyProgress(null);
      } else {
        setProxyProgress(prog);
      }
    });
    return () => {
      mounted = false;
      unlistenProxy.then((u) => u()).catch(() => {});
    };
  }, []);

  const requestSmoothSeek = useCallback((t: number, preferFast = false) => {
    const el = videoRef.current;
    if (!el) return;
    const useFast = preferFast || scrubbingRef.current;
    const dispatchSeek = (target: number) => {
      lastSeekDispatchAtRef.current = performance.now();
      const fastEl = el as HTMLVideoElement & {
        fastSeek?: (time: number) => void;
      };
      if (useFast && typeof fastEl.fastSeek === "function") {
        try {
          fastEl.fastSeek(target);
          return;
        } catch {
          // Fallback to currentTime below
        }
      }
      el.currentTime = target;
    };

    if (useFast) {
      const throttleMs = hasProxyRef.current ? 40 : 75;
      const elapsed = performance.now() - lastSeekDispatchAtRef.current;
      if (el.seeking || elapsed < throttleMs) {
        pendingSeekRef.current = t;
        if (!el.seeking && seekThrottleTimerRef.current === null) {
          seekThrottleTimerRef.current = window.setTimeout(() => {
            seekThrottleTimerRef.current = null;
            const queued = pendingSeekRef.current;
            if (queued !== null && videoRef.current && !videoRef.current.seeking) {
              pendingSeekRef.current = null;
              dispatchSeek(queued);
            }
          }, Math.max(10, throttleMs - elapsed));
        }
        return;
      }
      pendingSeekRef.current = null;
      dispatchSeek(t);
      return;
    }

    if (seekThrottleTimerRef.current !== null) {
      window.clearTimeout(seekThrottleTimerRef.current);
      seekThrottleTimerRef.current = null;
    }
    if (el.seeking) {
      pendingSeekRef.current = t;
      return;
    }
    pendingSeekRef.current = null;
    el.currentTime = t;
  }, []);

  const seekTo = useCallback(
    (t: number, syncInspector = true) => {
      if (!activeClip) return;
      const clamped = clamp(t, 0, activeClip.durationSecs);
      paintPlayheadDom(clamped, activeClip.durationSecs);
      requestSmoothSeek(clamped);
      if (syncInspector) {
        setInspectorTime(clamped);
      }
    },
    [activeClip, paintPlayheadDom, requestSmoothSeek]
  );

  const togglePlay = useCallback(() => {
    const el = videoRef.current;
    if (!el || !activeClip) return;
    if (el.paused) {
      if (skipGapsRef.current && sortedSegmentsRef.current.length > 0) {
        const sorted = sortedSegmentsRef.current;
        const t = el.currentTime;
        const inSeg = sorted.some(
          (s) => t >= s.startSecs - 0.05 && t < s.endSecs - 0.05
        );
        if (!inSeg) {
          const nextSeg = sorted.find((s) => s.startSecs > t) ?? sorted[0];
          el.currentTime = nextSeg.startSecs;
          paintPlayheadDom(nextSeg.startSecs, activeClip.durationSecs);
        }
      }
      el.play().catch(() => {});
    } else {
      el.pause();
      setInspectorTime(el.currentTime);
    }
  }, [activeClip, paintPlayheadDom]);

  const updateActiveSegments = useCallback(
    (updater: (segs: TrimSegment[]) => TrimSegment[], recordHistory = true) => {
      if (!activeClip) return;
      setClips((prev) =>
        prev.map((c) => {
          if (c.uid !== activeClip.uid) return c;
          const nextSegs = sortSegments(updater(c.segments));
          return {
            ...c,
            segments: nextSegs,
            historyPast: recordHistory
              ? [...c.historyPast.slice(-29), c.segments]
              : c.historyPast,
            historyFuture: recordHistory ? [] : c.historyFuture,
          };
        })
      );
    },
    [activeClip]
  );

  const handleUndo = useCallback(() => {
    if (!activeClip || activeClip.historyPast.length === 0) return;
    setClips((prev) =>
      prev.map((c) => {
        if (c.uid !== activeClip.uid || c.historyPast.length === 0) return c;
        const previous = c.historyPast[c.historyPast.length - 1];
        return {
          ...c,
          segments: previous,
          historyPast: c.historyPast.slice(0, -1),
          historyFuture: [c.segments, ...c.historyFuture.slice(0, 29)],
        };
      })
    );
    setActiveSegmentIdx(0);
    setEditorError(null);
  }, [activeClip]);

  const handleRedo = useCallback(() => {
    if (!activeClip || activeClip.historyFuture.length === 0) return;
    setClips((prev) =>
      prev.map((c) => {
        if (c.uid !== activeClip.uid || c.historyFuture.length === 0) return c;
        const next = c.historyFuture[0];
        return {
          ...c,
          segments: next,
          historyPast: [...c.historyPast.slice(-29), c.segments],
          historyFuture: c.historyFuture.slice(1),
        };
      })
    );
    setActiveSegmentIdx(0);
    setEditorError(null);
  }, [activeClip]);

  const splitAtTime = useCallback(
    (t: number, targetSegIdx?: number) => {
      if (!activeClip) return;
      const segs = activeClip.segments;
      let idx =
        typeof targetSegIdx === "number"
          ? targetSegIdx
          : segs.findIndex((s) => t > s.startSecs + 0.15 && t < s.endSecs - 0.15);

      if (idx < 0 || idx >= segs.length) {
        const fallback = segs[safeSegIdx];
        if (
          fallback &&
          t > fallback.startSecs + 0.15 &&
          t < fallback.endSecs - 0.15
        ) {
          idx = safeSegIdx;
        }
      }

      if (idx < 0 || idx >= segs.length) {
        setEditorError(
          "Hãy đặt vị trí cắt vào bên trong một đoạn video (cách 2 mép ít nhất 0.15 giây)."
        );
        return;
      }

      const seg = segs[idx];
      if (t <= seg.startSecs + 0.15 || t >= seg.endSecs - 0.15) {
        setEditorError(
          "Vị trí cắt quá gần mép đoạn (cần cách ít nhất 0.15 giây)."
        );
        return;
      }

      setEditorError(null);
      updateActiveSegments((curr) => {
        const next = [...curr];
        next.splice(
          idx,
          1,
          { startSecs: seg.startSecs, endSecs: t },
          { startSecs: t, endSecs: seg.endSecs }
        );
        return next;
      });
      setActiveSegmentIdx(idx + 1);
    },
    [activeClip, safeSegIdx, updateActiveSegments]
  );

  const deleteSegmentAtIndex = useCallback(
    (idx: number) => {
      if (!activeClip) return;
      if (activeClip.segments.length <= 1) {
        setEditorError(
          "Mỗi clip phải giữ lại ít nhất 1 đoạn. Nếu muốn bỏ hẳn clip này, hãy bấm biểu tượng Thùng rác ở Kho Clip."
        );
        return;
      }
      setEditorError(null);
      updateActiveSegments((segs) => segs.filter((_, i) => i !== idx));
      setActiveSegmentIdx((prev) =>
        clamp(prev >= idx ? Math.max(0, prev - 1) : prev, 0, activeClip.segments.length - 2)
      );
    },
    [activeClip, updateActiveSegments]
  );

  const trimSegmentStartAtTime = useCallback(
    (idx: number, t: number) => {
      if (!activeClip) return;
      const seg = activeClip.segments[idx];
      if (!seg) return;
      const prevSeg = activeClip.segments[idx - 1];
      const minBound = prevSeg ? prevSeg.endSecs : 0;
      const nextStart = clamp(t, minBound, seg.endSecs - 0.1);
      setEditorError(null);
      updateActiveSegments((segs) =>
        segs.map((s, i) => (i === idx ? { ...s, startSecs: nextStart } : s))
      );
      setActiveSegmentIdx(idx);
    },
    [activeClip, updateActiveSegments]
  );

  const trimSegmentEndAtTime = useCallback(
    (idx: number, t: number) => {
      if (!activeClip) return;
      const seg = activeClip.segments[idx];
      if (!seg) return;
      const nextSeg = activeClip.segments[idx + 1];
      const maxBound = nextSeg ? nextSeg.startSecs : activeClip.durationSecs;
      const nextEnd = clamp(t, seg.startSecs + 0.1, maxBound);
      setEditorError(null);
      updateActiveSegments((segs) =>
        segs.map((s, i) => (i === idx ? { ...s, endSecs: nextEnd } : s))
      );
      setActiveSegmentIdx(idx);
    },
    [activeClip, updateActiveSegments]
  );

  const keepOnlySegmentAtIndex = useCallback(
    (idx: number) => {
      if (!activeClip) return;
      const seg = activeClip.segments[idx];
      if (!seg) return;
      setEditorError(null);
      updateActiveSegments(() => [seg]);
      setActiveSegmentIdx(0);
      seekTo(seg.startSecs);
    },
    [activeClip, updateActiveSegments, seekTo]
  );

  const handleCutOutMarkRange = useCallback(() => {
    if (!activeClip || markInSecs === null || markOutSecs === null) return;
    const start = Math.min(markInSecs, markOutSecs);
    const end = Math.max(markInSecs, markOutSecs);
    if (end - start < 0.2) return;
    setEditorError(null);
    updateActiveSegments((segs) => {
      const next: TrimSegment[] = [];
      for (const s of segs) {
        if (s.endSecs <= start || s.startSecs >= end) {
          next.push(s);
          continue;
        }
        if (s.startSecs < start - 0.1) {
          next.push({ startSecs: s.startSecs, endSecs: start });
        }
        if (s.endSecs > end + 0.1) {
          next.push({ startSecs: end, endSecs: s.endSecs });
        }
      }
      return next.length > 0 ? next : segs;
    });
    setMarkInSecs(null);
    setMarkOutSecs(null);
  }, [activeClip, markInSecs, markOutSecs, updateActiveSegments]);

  const handleKeepOnlyMarkRange = useCallback(() => {
    if (!activeClip || markInSecs === null || markOutSecs === null) return;
    const start = clamp(Math.min(markInSecs, markOutSecs), 0, activeClip.durationSecs);
    const end = clamp(Math.max(markInSecs, markOutSecs), start + 0.2, activeClip.durationSecs);
    if (end - start < 0.2) return;
    setEditorError(null);
    updateActiveSegments(() => [{ startSecs: start, endSecs: end }]);
    setActiveSegmentIdx(0);
    seekTo(start);
    setMarkInSecs(null);
    setMarkOutSecs(null);
  }, [activeClip, markInSecs, markOutSecs, updateActiveSegments, seekTo]);

  const handleJumpBoundary = useCallback(
    (dir: -1 | 1) => {
      if (!activeClip) return;
      const points = new Set<number>([0, activeClip.durationSecs]);
      for (const s of activeClip.segments) {
        points.add(s.startSecs);
        points.add(s.endSecs);
      }
      for (const d of smartCutDeadRef.current) {
        points.add(d.startSecs);
        points.add(d.endSecs);
      }
      const sorted = Array.from(points).sort((a, b) => a - b);
      const curr = currentTimeRef.current;
      if (dir > 0) {
        const next = sorted.find((p) => p > curr + 0.15);
        if (next !== undefined) seekTo(next);
      } else {
        for (let i = sorted.length - 1; i >= 0; i -= 1) {
          if (sorted[i] < curr - 0.15) {
            seekTo(sorted[i]);
            break;
          }
        }
      }
    },
    [activeClip, seekTo]
  );

  // Customizable editor-scoped keyboard shortcuts (ONLY active when isActive === true)
  useEffect(() => {
    const PREVIEW_SHUTTLE = [1, 2, 4, 8, 16];
    const onKeyDown = (e: KeyboardEvent) => {
      if (!isActive || hotkeyModalOpen || queueDrawerOpen) return;
      if (libraryPickerOpen || storyboardOpen) {
        if (e.key === "Escape") {
          setLibraryPickerOpen(false);
          setStoryboardOpen(false);
        }
        return;
      }
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") {
        if (!activeClip) return;
        e.preventDefault();
        if (e.shiftKey) handleRedo();
        else handleUndo();
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "y") {
        if (!activeClip) return;
        e.preventDefault();
        handleRedo();
        return;
      }

      if (e.key === "Escape") {
        if (markInSecs !== null || markOutSecs !== null) {
          setMarkInSecs(null);
          setMarkOutSecs(null);
        }
        return;
      }

      if (e.ctrlKey || e.metaKey || e.altKey) return;

      const pressed = normalizeKeyFromEvent(e);
      const matched = (Object.entries(hotkeys) as [EditorHotkeyAction, string][]).find(
        ([, binding]) => binding === pressed
      );
      if (!matched) {
        return;
      }

      const action = matched[0];
      if (!activeClip && !isLayoutHotkeyAction(action)) return;

      e.preventDefault();
      const badge = formatHotkeyBadge(pressed);

      switch (action) {
        case "toggleLeftPanel":
          toggleLeftPanel();
          break;
        case "toggleRightPanel":
          toggleRightPanel();
          break;
        case "toggleFocusVideo":
          toggleFocusVideo();
          break;
        case "playPause":
          togglePlay();
          break;
        case "shuttleForward": {
          const el = videoRef.current;
          if (!el) return;
          if (el.paused) {
            setPreviewSpeed(1);
            togglePlay();
          } else {
            setPreviewSpeed((curr) => {
              const idx = PREVIEW_SHUTTLE.findIndex((s) => s >= curr);
              return idx < 0
                ? 1
                : PREVIEW_SHUTTLE[Math.min(PREVIEW_SHUTTLE.length - 1, idx + 1)];
            });
          }
          break;
        }
        case "shuttlePause": {
          const el = videoRef.current;
          if (el && !el.paused && !el.seeking) {
            el.pause();
          } else {
            setPreviewSpeed(1);
          }
          break;
        }
        case "shuttleBack": {
          const el = videoRef.current;
          if (el && !el.paused && previewSpeed > 1) {
            setPreviewSpeed((curr) => {
              const idx = PREVIEW_SHUTTLE.findIndex((s) => s >= curr);
              return idx > 0 ? PREVIEW_SHUTTLE[idx - 1] : 1;
            });
          } else {
            seekTo(currentTimeRef.current - 3);
          }
          break;
        }
        case "trimStart":
          trimSegmentStartAtTime(safeSegIdx, currentTimeRef.current);
          flashHotkeyHud(`${badge} · Cắt đầu đoạn`);
          break;
        case "trimEnd":
          trimSegmentEndAtTime(safeSegIdx, currentTimeRef.current);
          flashHotkeyHud(`${badge} · Cắt cuối đoạn`);
          break;
        case "markIn":
          setMarkInSecs(currentTimeRef.current);
          flashHotkeyHud(`${badge} · Điểm vào`);
          break;
        case "markOut":
          setMarkOutSecs(currentTimeRef.current);
          flashHotkeyHud(`${badge} · Điểm ra`);
          break;
        case "prevBoundary":
          handleJumpBoundary(-1);
          break;
        case "nextBoundary":
          handleJumpBoundary(1);
          break;
        case "split":
          splitAtTime(currentTimeRef.current);
          flashHotkeyHud(`${badge} · Tách đoạn`);
          break;
        case "deleteSegment":
          deleteSegmentAtIndex(safeSegIdx);
          flashHotkeyHud(`${badge} · Xóa đoạn`);
          break;
        case "stepBack":
          seekTo(currentTimeRef.current - (e.shiftKey ? 5 : 1));
          break;
        case "stepForward":
          seekTo(currentTimeRef.current + (e.shiftKey ? 5 : 1));
          break;
        case "frameBack":
          if (videoRef.current && !videoRef.current.paused) {
            videoRef.current.pause();
          }
          seekTo(currentTimeRef.current - 1 / (activeClip?.fps || 30));
          break;
        case "frameForward":
          if (videoRef.current && !videoRef.current.paused) {
            videoRef.current.pause();
          }
          seekTo(currentTimeRef.current + 1 / (activeClip?.fps || 30));
          break;
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    isActive,
    hotkeyModalOpen,
    queueDrawerOpen,
    hotkeys,
    activeClip,
    libraryPickerOpen,
    storyboardOpen,
    safeSegIdx,
    previewSpeed,
    markInSecs,
    markOutSecs,
    togglePlay,
    toggleLeftPanel,
    toggleRightPanel,
    toggleFocusVideo,
    flashHotkeyHud,
    splitAtTime,
    trimSegmentStartAtTime,
    trimSegmentEndAtTime,
    deleteSegmentAtIndex,
    seekTo,
    handleJumpBoundary,
    handleUndo,
    handleRedo,
  ]);

  const addMediaPath = async (
    filePath: string,
    recordingId: string | null,
    replaceCurrent = false
  ) => {
    setLoadingMedia(true);
    setEditorError(null);
    try {
      const info = await api.probeAndRegisterEditorMedia(filePath);
      const matchedRec =
        (recordingId ? recordings.find((r) => r.id === recordingId) : undefined) ??
        recordings.find(
          (r) => r.filePath.toLowerCase() === info.filePath.toLowerCase()
        );
      const newClip: EditorClipState = {
        uid: `${Date.now()}_${Math.random().toString(36).slice(2, 8)}`,
        recordingId: recordingId ?? matchedRec?.id ?? null,
        filePath: info.filePath,
        fileName: info.fileName,
        token: info.token,
        proxyToken: null,
        durationSecs: info.durationSecs,
        width: info.width,
        height: info.height,
        displayWidth: info.displayWidth || info.width,
        displayHeight: info.displayHeight || info.height,
        fps: info.fps,
        hasAudio: info.hasAudio,
        vcodec: info.vcodec,
        acodec: info.acodec,
        audioSampleRate: info.audioSampleRate,
        audioChannels: info.audioChannels,
        fileSizeBytes: info.fileSizeBytes,
        channelName: matchedRec && !matchedRec.isExternal ? matchedRec.channelName : null,
        partNumber: matchedRec && !matchedRec.isExternal ? matchedRec.partNumber : null,
        isExternal: matchedRec ? matchedRec.isExternal : true,
        segments: [{ startSecs: 0, endSecs: info.durationSecs }],
        historyPast: [],
        historyFuture: [],
        analysis: null,
        analysisStatus: "idle",
        analysisProgress: 0,
        analysisStatusText: "",
        analysisError: null,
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
      setTimelineZoom(1);
      setMarkInSecs(null);
      setMarkOutSecs(null);
      setPlaying(false);
      paintPlayheadDom(0, newClip.durationSecs);
      setInspectorTime(0);

      // Non-blocking cache check so previously analyzed videos load instantly
      void api
        .getCachedEditorAnalysis(info.filePath)
        .then((cached) => {
          if (!cached) return;
          setClips((prev) =>
            prev.map((c) =>
              c.uid === newClip.uid
                ? {
                    ...c,
                    analysis: cached,
                    analysisStatus: "ready",
                    analysisProgress: 100,
                    analysisStatusText: "Đã tải từ bộ nhớ đệm",
                    analysisError: null,
                  }
                : c
            )
          );
        })
        .catch(() => {});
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
    setDeleteSourcesAfter(false);
    setCropPreset("original");
    setCrop({ x: 0, y: 0, width: 1, height: 1 });
    setRotateDeg(0);
    setFlipH(false);
    setFlipV(false);
    setSpeed(1.0);
    setVolume(1.0);
    setMuted(false);
    setTextEnabled(false);
    setTextContent("");
    setLogoEnabled(false);
    setMarkInSecs(null);
    setMarkOutSecs(null);
    setOutputNameTouched(false);
    videoRef.current?.pause();
    setPlaying(false);
    addMediaPath(rec.filePath, rec.id, true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pendingHandoff?.seq]);

  const enableProxyForClip = useCallback(
    async (clip: EditorClipState, silent = false) => {
      const wasPlaying =
        activeClipUidRef.current === clip.uid &&
        !!(videoRef.current && !videoRef.current.paused);
      setGeneratingProxyUid(clip.uid);
      if (!silent) {
        setEditorError(null);
      }
      try {
        const proxy = await api.createEditorPreviewProxy(clip.filePath);
        const savedTime =
          activeClipUidRef.current === clip.uid ? currentTimeRef.current : 0;
        if (activeClipUidRef.current === clip.uid) {
          pendingResumeRef.current = {
            uid: clip.uid,
            time: savedTime,
            play: wasPlaying,
          };
        }
        setClips((prev) =>
          prev.map((c) =>
            c.uid === clip.uid ? { ...c, proxyToken: proxy.token } : c
          )
        );
        if (activeClipUidRef.current === clip.uid) {
          setVideoPlaybackError(false);
          scheduleTimeout(() => {
            if (pendingResumeRef.current?.uid !== clip.uid) return;
            const pending = pendingResumeRef.current;
            pendingResumeRef.current = null;
            if (activeClipUidRef.current !== clip.uid) return;
            seekTo(pending.time);
            if (pending.play) {
              videoRef.current?.play().catch(() => {});
            }
          }, 160);
        }
      } catch (err) {
        if (silent) {
          console.warn("Auto proxy failed:", err);
        } else {
          setEditorError(typeof err === "string" ? err : String(err));
        }
      } finally {
        setGeneratingProxyUid((curr) => (curr === clip.uid ? null : curr));
        setProxyProgress((curr) => (curr?.filePath === clip.filePath ? null : curr));
      }
    },
    [seekTo, scheduleTimeout]
  );

  const handleCancelProxy = useCallback(async () => {
    if (!activeClip) return;
    try {
      await api.cancelEditorPreviewProxy(activeClip.filePath);
    } catch {
      // Ignore cancel errors
    }
  }, [activeClip]);

  useEffect(() => {
    if (!activeClip || !ffmpegAvailable) return;
    if (activeClip.proxyToken || generatingProxyUid !== null) return;
    if (autoProxyTriedRef.current.has(activeClip.uid)) return;

    const codec = (activeClip.vcodec ?? "").toLowerCase();
    const isH264 = codec === "h264" || codec === "avc1";
    const isHeavy = !isH264 || activeClip.width > 1920 || activeClip.height > 1080;
    const isTooLongForAutoProxy =
      activeClip.durationSecs > 1800 ||
      activeClip.fileSizeBytes > 4 * 1024 * 1024 * 1024;
    if (!isHeavy || isTooLongForAutoProxy) return;

    autoProxyTriedRef.current.add(activeClip.uid);
    void enableProxyForClip(activeClip, true);
  }, [
    activeClip?.uid,
    ffmpegAvailable,
    activeClip,
    generatingProxyUid,
    enableProxyForClip,
  ]);

  const handleToggleProxyPreview = async () => {
    if (!activeClip) return;
    if (activeClip.proxyToken) {
      // Switch back to original stream
      const wasPlaying = !!(videoRef.current && !videoRef.current.paused);
      const savedTime = currentTimeRef.current;
      setClips((prev) =>
        prev.map((c) =>
          c.uid === activeClip.uid ? { ...c, proxyToken: null } : c
        )
      );
      scheduleTimeout(() => {
        seekTo(savedTime);
        if (wasPlaying) {
          videoRef.current?.play().catch(() => {});
        }
      }, 60);
      return;
    }

    await enableProxyForClip(activeClip, false);
  };

  const handlePickLocalFiles = async () => {
    try {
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
    } catch (err) {
      setEditorError(typeof err === "string" ? err : String(err));
    }
  };

  const handlePickLogoImage = async () => {
    try {
      const selected = await openDialog({
        directory: false,
        multiple: false,
        filters: [
          { name: "Hình ảnh", extensions: ["png", "jpg", "jpeg", "webp"] },
        ],
        title: "Chọn ảnh Logo / Watermark",
      });
      if (typeof selected === "string") {
        const img = await api.registerEditorImage(selected);
        setLogoInfo(img);
        setLogoEnabled(true);
      }
    } catch (err) {
      setEditorError(typeof err === "string" ? err : String(err));
    }
  };

  const applyCustomOutputDir = useCallback(
    (rawPath: string) => {
      const cleaned = rawPath.trim().replace(/^["']+|["']+$/g, "").trim();
      if (!cleaned) {
        setOutputDirCustom(false);
        setOutputDir(defaultEditedDir(saveDir));
        writeSavedEditorOutputDir("");
        return;
      }
      setOutputDirCustom(true);
      setOutputDir(cleaned);
      writeSavedEditorOutputDir(cleaned);
    },
    [saveDir]
  );

  const handlePickOutputDir = async () => {
    try {
      const selected = await openDialog({
        directory: true,
        multiple: false,
        defaultPath: outputDir || saveDir,
        title: "Chọn thư mục lưu video sau chỉnh sửa",
      });
      const picked =
        typeof selected === "string"
          ? selected
          : Array.isArray(selected) && typeof selected[0] === "string"
            ? selected[0]
            : null;
      if (picked) {
        applyCustomOutputDir(picked);
      }
    } catch (err) {
      setEditorError(typeof err === "string" ? err : String(err));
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
    const removed = clips.find((c) => c.uid === uid);
    if (removed) {
      if (generatingProxyUid === uid) {
        void api.cancelEditorPreviewProxy(removed.filePath).catch(() => {});
      }
      if (removed.analysisStatus === "scanning") {
        void api.cancelEditorAnalysis(removed.filePath).catch(() => {});
      }
    }
    const next = clips.filter((c) => c.uid !== uid);
    setClips(next);
    if (activeClip?.uid === uid) {
      setActiveClipUid(next[0]?.uid ?? null);
      setActiveSegmentIdx(0);
      paintPlayheadDom(0, next[0]?.durationSecs ?? 1);
      setInspectorTime(0);
      setPlaying(false);
    }
  };

  const handleAddSegment = () => {
    if (!activeClip) return;
    const dur = activeClip.durationSecs;
    const sorted = sortSegments(activeSegments);
    // Find the first actual unused gap >= 0.5s so we never create overlapping segments.
    let cursor = 0;
    let gapStart: number | null = null;
    let gapEnd: number | null = null;
    for (const seg of sorted) {
      if (seg.startSecs - cursor >= 0.5) {
        gapStart = cursor;
        gapEnd = seg.startSecs;
        break;
      }
      cursor = Math.max(cursor, seg.endSecs);
    }
    if (gapStart === null && dur - cursor >= 0.5) {
      gapStart = cursor;
      gapEnd = dur;
    }
    if (gapStart === null || gapEnd === null || gapEnd - gapStart < 0.1) {
      setEditorError("Toàn bộ thời lượng clip đã được phủ kín — hãy cắt ngắn một đoạn hoặc bấm Chia (S) tại vị trí đầu phát.");
      return;
    }
    const added = { startSecs: gapStart, endSecs: gapEnd };
    const nextSorted = sortSegments([...activeSegments, added]);
    const insertedIdx = nextSorted.findIndex(
      (s) => Math.abs(s.startSecs - added.startSecs) < 0.001 && Math.abs(s.endSecs - added.endSecs) < 0.001
    );
    updateActiveSegments(() => nextSorted);
    setActiveSegmentIdx(insertedIdx >= 0 ? insertedIdx : nextSorted.length - 1);
  };

  const handleResetSegments = () => {
    if (!activeClip) return;
    updateActiveSegments(() => [
      { startSecs: 0, endSecs: activeClip.durationSecs },
    ]);
    setActiveSegmentIdx(0);
  };

  // rAF-coalesced timeline scrubbing with instant frame-accurate seek
  const startTimelineDrag = (
    kind: "playhead" | "start" | "end",
    segIdx: number
  ) => {
    if (!activeClip || !timelineTrackRef.current) return;
    activeDragCleanupRef.current?.();

    const dur = activeClip.durationSecs;
    scrubbingRef.current = true;
    const el = videoRef.current;
    const wasPlaying = !!el && !el.paused;
    if (wasPlaying) {
      el.pause();
    }

    // Only push drag undo history when the segment actually moved on mouseup.
    const initialSnapshot =
      kind === "start" || kind === "end"
        ? activeClip.segments.map((s) => ({ ...s }))
        : null;
    const initSeg =
      kind === "start" || kind === "end" ? activeClip.segments[segIdx] : null;
    const prevBound = segIdx > 0 ? activeClip.segments[segIdx - 1].endSecs : 0;
    const nextBound =
      segIdx < activeClip.segments.length - 1
        ? activeClip.segments[segIdx + 1].startSecs
        : dur;
    let movedDuringDrag = false;
    let latestT: number | null = null;
    let raf = 0;

    const getTimeFromClientX = (clientX: number) => {
      if (!timelineTrackRef.current) return 0;
      const rect = timelineTrackRef.current.getBoundingClientRect();
      const ratio = clamp((clientX - rect.left) / Math.max(1, rect.width), 0, 1);
      return ratio * dur;
    };

    const apply = () => {
      raf = 0;
      if (latestT === null) return;
      const t = latestT;
      if (kind === "playhead") {
        paintPlayheadDom(t, dur);
        requestSmoothSeek(t, true);
        if (activeClip.analysis?.sprites.length) {
          setScrubSpriteTime(t);
        }
      } else if (kind === "start") {
        const clampedStart = clamp(t, prevBound, (initSeg?.endSecs ?? dur) - 0.1);
        if (initSeg && Math.abs(clampedStart - initSeg.startSecs) > 0.01) {
          movedDuringDrag = true;
        }
        setClips((prev) =>
          prev.map((c) => {
            if (c.uid !== activeClip.uid) return c;
            return {
              ...c,
              segments: c.segments.map((s, i) =>
                i === segIdx
                  ? { ...s, startSecs: clamp(t, prevBound, s.endSecs - 0.1) }
                  : s
              ),
            };
          })
        );
        paintPlayheadDom(clampedStart, dur);
        requestSmoothSeek(clampedStart, true);
        if (activeClip.analysis?.sprites.length) {
          setScrubSpriteTime(clampedStart);
        }
      } else if (kind === "end") {
        const clampedEnd = clamp(t, (initSeg?.startSecs ?? 0) + 0.1, nextBound);
        if (initSeg && Math.abs(clampedEnd - initSeg.endSecs) > 0.01) {
          movedDuringDrag = true;
        }
        setClips((prev) =>
          prev.map((c) => {
            if (c.uid !== activeClip.uid) return c;
            return {
              ...c,
              segments: c.segments.map((s, i) =>
                i === segIdx
                  ? { ...s, endSecs: clamp(t, s.startSecs + 0.1, nextBound) }
                  : s
              ),
            };
          })
        );
        paintPlayheadDom(clampedEnd, dur);
        requestSmoothSeek(clampedEnd, true);
        if (activeClip.analysis?.sprites.length) {
          setScrubSpriteTime(clampedEnd);
        }
      }
    };

    const onMove = (ev: MouseEvent) => {
      latestT = getTimeFromClientX(ev.clientX);
      if (!raf) {
        raf = requestAnimationFrame(apply);
      }
    };

    const cleanup = () => {
      cancelAnimationFrame(raf);
      if (seekThrottleTimerRef.current !== null) {
        window.clearTimeout(seekThrottleTimerRef.current);
        seekThrottleTimerRef.current = null;
      }
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onFinish);
      window.removeEventListener("blur", onAbort);
      activeDragCleanupRef.current = null;
      scrubbingRef.current = false;
      pendingSeekRef.current = null;
      setScrubSpriteTime(null);
    };

    const onAbort = () => {
      cleanup();
      if (kind !== "playhead") {
        if (movedDuringDrag && initialSnapshot) {
          const targetUid = activeClip.uid;
          setClips((prev) =>
            prev.map((c) =>
              c.uid === targetUid
                ? {
                    ...c,
                    historyPast: [...c.historyPast.slice(-24), initialSnapshot],
                    historyFuture: [],
                  }
                : c
            )
          );
        }
        setInspectorTime(currentTimeRef.current);
      }
    };

    const onFinish = (ev: MouseEvent) => {
      if (kind === "playhead") {
        cleanup();
        const finalT = getTimeFromClientX(ev.clientX);
        seekTo(finalT, true);
      } else {
        if (latestT !== null) {
          apply();
        }
        // Clear scrubSpriteTime AFTER final apply() so the dark sprite overlay never sticks.
        cleanup();
        if (movedDuringDrag && initialSnapshot) {
          const targetUid = activeClip.uid;
          setClips((prev) =>
            prev.map((c) =>
              c.uid === targetUid
                ? {
                    ...c,
                    historyPast: [...c.historyPast.slice(-24), initialSnapshot],
                    historyFuture: [],
                  }
                : c
            )
          );
        }
        setInspectorTime(currentTimeRef.current);
      }
      if (wasPlaying) {
        videoRef.current?.play().catch(() => {});
      }
    };

    activeDragCleanupRef.current = cleanup;
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onFinish);
    window.addEventListener("blur", onAbort);
  };

  const handleTimelineContextMenu = (
    e: React.MouseEvent,
    explicitSegIdx: number | null = null
  ) => {
    e.preventDefault();
    e.stopPropagation();
    if (!activeClip || !timelineTrackRef.current) return;

    const rect = timelineTrackRef.current.getBoundingClientRect();
    const ratio = clamp((e.clientX - rect.left) / Math.max(1, rect.width), 0, 1);
    const timeSecs = ratio * activeClip.durationSecs;

    let segIdx = explicitSegIdx;
    if (segIdx === null) {
      const found = activeSegments.findIndex(
        (s) => timeSecs >= s.startSecs && timeSecs <= s.endSecs
      );
      segIdx = found >= 0 ? found : null;
    }

    const menuW = 248;
    const menuH = 265;
    const x = Math.min(e.clientX, window.innerWidth - menuW - 12);
    const y = Math.min(e.clientY, window.innerHeight - menuH - 12);
    setContextMenu({
      x: Math.max(8, x),
      y: Math.max(8, y),
      timeSecs,
      segIdx,
    });
  };

  const scanSingleClip = useCallback(
    async (clip: EditorClipState, forceRescan = false) => {
      if (!ffmpegAvailable) return;
      setClips((prev) =>
        prev.map((c) =>
          c.uid === clip.uid
            ? {
                ...c,
                analysisStatus: "scanning",
                analysisProgress: 1,
                analysisStatusText: "Đang khởi tạo phân tích...",
                analysisError: null,
              }
            : c
        )
      );
      try {
        const result = await api.analyzeEditorMedia(clip.filePath, forceRescan);
        setClips((prev) =>
          prev.map((c) =>
            c.uid === clip.uid
              ? {
                  ...c,
                  analysis: result,
                  analysisStatus: "ready",
                  analysisProgress: 100,
                  analysisStatusText: "Hoàn tất",
                  analysisError: null,
                }
              : c
          )
        );
      } catch (err) {
        const msg = typeof err === "string" ? err : String(err);
        const wasCancelled = msg.includes("Đã hủy");
        setClips((prev) =>
          prev.map((c) =>
            c.uid === clip.uid
              ? {
                  ...c,
                  analysisStatus: c.analysis ? "ready" : wasCancelled ? "idle" : "error",
                  analysisProgress: c.analysis ? 100 : 0,
                  analysisStatusText: "",
                  analysisError: wasCancelled ? null : msg,
                }
              : c
          )
        );
      }
    },
    [ffmpegAvailable]
  );

  const handleScanAllClips = useCallback(async () => {
    if (!ffmpegAvailable || batchScanning) return;
    const targets = clips.filter((c) => !c.analysis && c.analysisStatus !== "scanning");
    if (targets.length === 0) return;
    batchCancelRef.current = false;
    setBatchScanning(true);
    try {
      for (const target of targets) {
        if (batchCancelRef.current) break;
        scanningFilePathRef.current = target.filePath;
        await scanSingleClip(target, false);
      }
    } finally {
      scanningFilePathRef.current = null;
      setBatchScanning(false);
    }
  }, [ffmpegAvailable, batchScanning, clips, scanSingleClip]);

  const handleCancelScan = useCallback(() => {
    batchCancelRef.current = true;
    void api.cancelEditorAnalysis(
      scanningFilePathRef.current ?? (batchScanning ? undefined : activeClip?.filePath)
    );
  }, [batchScanning, activeClip?.filePath]);

  const handleRestoreDeadRegion = useCallback(
    (region: DeadRegion) => {
      if (!activeClip) return;
      updateActiveSegments((segs) => {
        const next = sortSegments([
          ...segs,
          { startSecs: region.startSecs, endSecs: region.endSecs },
        ]);
        const merged: TrimSegment[] = [];
        for (const s of next) {
          const prev = merged[merged.length - 1];
          if (prev && s.startSecs <= prev.endSecs + 0.15) {
            prev.endSecs = Math.max(prev.endSecs, s.endSecs);
          } else {
            merged.push({ ...s });
          }
        }
        return merged;
      });
    },
    [activeClip, updateActiveSegments]
  );

  const handleTimelineHover = (e: React.MouseEvent) => {
    if (!activeClip || !timelineTrackRef.current) return;
    const rect = timelineTrackRef.current.getBoundingClientRect();
    const ratio = clamp((e.clientX - rect.left) / Math.max(1, rect.width), 0, 1);
    const t = ratio * activeClip.durationSecs;
    if (hoverLineRef.current) {
      hoverLineRef.current.style.opacity = "1";
      hoverLineRef.current.style.left = `${ratio * 100}%`;
    }
    if (hoverLabelRef.current) {
      hoverLabelRef.current.textContent = formatTimeSec(t);
    }

    // Update floating YouTube-style thumbnail preview via direct DOM refs
    const box = hoverPreviewRef.current;
    const thumb = hoverThumbRef.current;
    const timeEl = hoverTimeRef.current;
    const badgeEl = hoverBadgeRef.current;
    const analysis = activeClip.analysis;
    if (box && thumb && timeEl && analysis && analysis.sprites.length > 0 && previewPort > 0) {
      const sampleIdx = Math.floor(t / Math.max(0.1, analysis.sampleIntervalSecs));
      const sprite = getSpriteFrameMetrics(analysis, sampleIdx, previewPort);
      if (sprite) {
        const leftPx = clamp(e.clientX - 82, 8, window.innerWidth - 172);
        const scrollRect = timelineScrollRef.current?.getBoundingClientRect();
        const topPx = Math.max(8, (scrollRect?.top ?? e.clientY) - 122);
        box.style.opacity = "1";
        box.style.left = `${leftPx}px`;
        box.style.top = `${topPx}px`;
        thumb.style.backgroundImage = `url("${sprite.sheetUrl}")`;
        thumb.style.backgroundSize = `${sprite.cols * 100}% ${sprite.rows * 100}%`;
        const posX = sprite.cols > 1 ? (sprite.col / (sprite.cols - 1)) * 100 : 0;
        const posY = sprite.rows > 1 ? (sprite.row / (sprite.rows - 1)) * 100 : 0;
        thumb.style.backgroundPosition = `${posX}% ${posY}%`;
        timeEl.textContent = formatTimeSec(t);
        if (badgeEl) {
          const hitDead = smartCutDeadRef.current.find(
            (d) => t >= d.startSecs && t <= d.endSecs
          );
          if (hitDead && hitDead.reasons.length > 0) {
            badgeEl.textContent = formatDeadReasonLabel(hitDead.reasons[0]);
            badgeEl.classList.remove("hidden");
          } else {
            badgeEl.classList.add("hidden");
          }
        }
      }
    } else if (box) {
      box.style.opacity = "0";
    }
  };

  const handleTimelineHoverLeave = () => {
    if (hoverLineRef.current) {
      hoverLineRef.current.style.opacity = "0";
    }
    if (hoverPreviewRef.current) {
      hoverPreviewRef.current.style.opacity = "0";
    }
  };

  const startCropDrag = (mode: "move" | "se", e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (!stageRef.current) return;
    activeDragCleanupRef.current?.();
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

    const cleanup = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", cleanup);
      window.removeEventListener("blur", cleanup);
      activeDragCleanupRef.current = null;
    };
    activeDragCleanupRef.current = cleanup;
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", cleanup);
    window.addEventListener("blur", cleanup);
  };

  useEffect(() => {
    const el = timelineScrollRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (!activeClip?.uid) return;
      if (e.ctrlKey) {
        e.preventDefault();
        setTimelineZoom((z) => {
          const next = e.deltaY < 0 ? z * 1.25 : z / 1.25;
          return clamp(Number(next.toFixed(1)), 1, 120);
        });
        return;
      }
      if (el.scrollWidth <= el.clientWidth) return;
      const scale =
        e.deltaMode === WheelEvent.DOM_DELTA_LINE
          ? 24
          : e.deltaMode === WheelEvent.DOM_DELTA_PAGE
          ? el.clientWidth
          : 1;
      const delta =
        (Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY) * scale;
      if (delta !== 0) {
        e.preventDefault();
        el.scrollLeft += delta;
      }
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [activeClip?.uid]);

  const startTimelinePanDrag = useCallback((e: React.MouseEvent<HTMLDivElement>) => {
    if (e.button !== 1) return;
    const el = timelineScrollRef.current;
    if (!el) return;
    e.preventDefault();
    e.stopPropagation();
    activeDragCleanupRef.current?.();

    const startX = e.clientX;
    const startScrollLeft = el.scrollLeft;
    const prevBodyCursor = document.body.style.cursor;
    const prevElCursor = el.style.cursor;
    document.body.style.cursor = "grabbing";
    el.style.cursor = "grabbing";

    const onMove = (ev: MouseEvent) => {
      el.scrollLeft = startScrollLeft - (ev.clientX - startX);
    };
    const cleanup = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", cleanup);
      window.removeEventListener("blur", cleanup);
      document.body.style.cursor = prevBodyCursor;
      el.style.cursor = prevElCursor;
      activeDragCleanupRef.current = null;
    };
    activeDragCleanupRef.current = cleanup;
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", cleanup);
    window.addEventListener("blur", cleanup);
  }, []);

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
    if (clips.length === 0) return false;
    const f = clips[0];
    const allSafeCodecs = clips.every(
      (c) =>
        isMp4SafeVcodec(c.vcodec) &&
        (!c.hasAudio || isMp4SafeAcodec(c.acodec))
    );
    if (!allSafeCodecs) return false;
    if (clips.length === 1) return true;
    return clips.every(
      (c) =>
        c.width === f.width &&
        c.height === f.height &&
        c.vcodec === f.vcodec &&
        c.hasAudio === f.hasAudio &&
        c.acodec === f.acodec &&
        c.audioSampleRate === f.audioSampleRate &&
        c.audioChannels === f.audioChannels &&
        Math.abs(c.fps - f.fps) <= 0.5
    );
  }, [clips]);

  const textActive = textEnabled && textContent.trim().length > 0;
  const logoActive = logoEnabled && logoInfo !== null;
  const cropActive = cropPreset !== "original";

  const totalSegments = clips.reduce((sum, c) => sum + Math.max(1, c.segments.length), 0);
  const hasMultiSegmentTrim =
    totalSegments > 1 &&
    clips.some((c) =>
      c.segments.some(
        (s) => s.startSecs > 0.05 || s.endSecs < c.durationSecs - 0.1
      )
    );

  const willUseFastCopy =
    clips.length > 0 &&
    !frameAccurate &&
    !hasMultiSegmentTrim &&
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

  const handleResetWorkspace = useCallback(() => {
    videoRef.current?.pause();
    setClips([]);
    setActiveClipUid(null);
    setActiveSegmentIdx(0);
    setCropPreset("original");
    setCrop({ x: 0, y: 0, width: 1, height: 1 });
    setRotateDeg(0);
    setFlipH(false);
    setFlipV(false);
    setSpeed(1.0);
    setVolume(1.0);
    setMuted(false);
    setTextEnabled(false);
    setTextContent("");
    setLogoEnabled(false);
    setDeleteSourcesAfter(false);
    setMarkInSecs(null);
    setMarkOutSecs(null);
    setPlaying(false);
    setPreviewSpeed(1);
    setTimelineZoom(1);
    setClipBookmarks([]);
    setStoryboardOpen(false);
    setOutputNameTouched(false);
    setOutputFileName("video_chinh_sua");
    setEditorError(null);
  }, []);

  const runningJob = useMemo(
    () => exportQueue.find((j) => j.status === "running") ?? null,
    [exportQueue]
  );
  const queuedJobsCount = useMemo(
    () => exportQueue.filter((j) => j.status === "queued").length,
    [exportQueue]
  );
  const activeJobsCount = (runningJob ? 1 : 0) + queuedJobsCount;
  const latestCompletedJob = useMemo(() => {
    for (let i = exportQueue.length - 1; i >= 0; i -= 1) {
      if (exportQueue[i].status === "completed" && exportQueue[i].result) {
        return exportQueue[i];
      }
    }
    return null;
  }, [exportQueue]);

  const handleExport = async () => {
    if (clips.length === 0 || enqueuing) return;
    setEnqueuing(true);
    setEditorError(null);

    try {
      const queuedJob = await api.enqueueEditorExport({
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
        encoder,
        outputDir: outputDir.trim() || null,
        outputFileName: outputFileName.trim() || defaultOutputStem(clips),
        addToLibrary,
        deleteSourcesAfter,
      });

      const latest = await api.listEditorExportQueue().catch(() => null);
      if (latest) {
        onQueueUpdated(latest);
      }
      setQueueToast(`Đã thêm "${queuedJob.outputFileName}" vào hàng đợi xuất nền.`);
      scheduleTimeout(() => setQueueToast(null), 3500);
    } catch (err) {
      setEditorError(typeof err === "string" ? err : String(err));
    } finally {
      setEnqueuing(false);
    }
  };

  const handleCancelOrRemoveJob = useCallback(
    async (jobId: string) => {
      try {
        const updated = await api.cancelEditorExportJob(jobId);
        onQueueUpdated(updated);
      } catch (err) {
        setEditorError(typeof err === "string" ? err : String(err));
      }
    },
    [onQueueUpdated]
  );

  const handleRetryJob = useCallback(
    async (jobId: string) => {
      try {
        const updated = await api.retryEditorExportJob(jobId);
        onQueueUpdated(updated);
      } catch (err) {
        setEditorError(typeof err === "string" ? err : String(err));
      }
    },
    [onQueueUpdated]
  );

  const handleClearFinishedJobs = useCallback(async () => {
    try {
      const updated = await api.clearFinishedEditorExportJobs();
      onQueueUpdated(updated);
    } catch (err) {
      setEditorError(typeof err === "string" ? err : String(err));
    }
  }, [onQueueUpdated]);

  const filteredLibraryRecordings = useMemo(() => {
    const q = librarySearch.trim().toLowerCase();
    return recordings.filter((r) => {
      if (!q) return true;
      return (
        r.channelName.toLowerCase().includes(q) ||
        r.fileName.toLowerCase().includes(q) ||
        (r.isExternal && "bên ngoài ben ngoai".includes(q))
      );
    });
  }, [recordings, librarySearch]);

  const previewTransformStyle = useMemo<React.CSSProperties | undefined>(() => {
    if (rotateDeg === 0 && !flipH && !flipV) {
      return undefined;
    }
    // CSS applies transforms right-to-left: rotate FIRST, then flip in post-rotation space
    // to match FFmpeg's filter order (transpose -> hflip/vflip).
    return {
      transform: `scaleX(${flipH ? -1 : 1}) scaleY(${flipV ? -1 : 1}) rotate(${rotateDeg}deg)`,
    };
  }, [rotateDeg, flipH, flipV]);

  const rulerTicks = useMemo(() => {
    const dur = activeClip?.durationSecs ?? 0;
    const count = Math.min(120, Math.max(6, Math.round(6 * timelineZoom)));
    return Array.from({ length: count + 1 }, (_, i) => {
      const pct = (i / count) * 100;
      const secs = (i / count) * dur;
      return { pct, label: dur > 0 ? formatRulerTick(secs) : "00:00" };
    });
  }, [activeClip?.durationSecs, timelineZoom]);

  // Context menu target segment evaluation
  const ctxSeg =
    contextMenu && contextMenu.segIdx !== null
      ? activeSegments[contextMenu.segIdx] ?? null
      : null;
  const ctxCanSplit =
    contextMenu !== null &&
    ctxSeg !== null &&
    contextMenu.timeSecs > ctxSeg.startSecs + 0.15 &&
    contextMenu.timeSecs < ctxSeg.endSecs - 0.15;

  const canUndo = (activeClip?.historyPast.length ?? 0) > 0;
  const canRedo = (activeClip?.historyFuture.length ?? 0) > 0;

  return (
    <div className="flex-1 min-h-0 flex flex-col gap-2.5 select-none">
      {/* 1. TOP NLE WORKSTATION HEADER BAR */}
      <div className="shrink-0 rounded-[13px] sv-card px-3 py-1.5 flex items-center justify-between gap-2 overflow-x-auto">
        <div className="flex items-center gap-2 min-w-0 shrink-0">
          <h1 className="text-[13.5px] font-semibold text-[var(--sv-ink)] tracking-tight whitespace-nowrap">
            Chỉnh sửa
          </h1>
          {clips.length > 0 && (
            <span className="text-[11px] font-num tabular-nums px-2 py-0.5 rounded-full sv-plat-tag whitespace-nowrap">
              {clips.length} clip · ~{formatDuration(estimatedOutSecs)}
            </span>
          )}
          <span className="hidden xl:inline-flex sv-status-chip text-[10.5px]">
            <span
              className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                clips.length === 0
                  ? "bg-[var(--sv-ink-3)]"
                  : willUseFastCopy
                  ? "bg-[var(--sv-ok)]"
                  : "bg-[var(--sv-accent)]"
              }`}
            />
            {clips.length === 0
              ? "Sẵn sàng"
              : willUseFastCopy
              ? "Stream Copy"
              : "Re-encode H.264"}
          </span>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={() => setHotkeyModalOpen(true)}
            title="Tùy chỉnh phím tắt (chỉ hoạt động ở trang Chỉnh sửa)"
            aria-label="Phím tắt"
            className="sv-btn h-[30px] w-[30px] p-0"
          >
            <SvKeyboardIcon className="w-3.5 h-3.5" />
          </button>

          <button
            type="button"
            onClick={toggleFocusVideo}
            title="Tắt / hiện lại cả 2 khung bên để mở rộng video chính"
            aria-pressed={!leftPanelOpen && !rightPanelOpen}
            className={`sv-btn h-[30px] px-2.5 text-xs ${
              !leftPanelOpen && !rightPanelOpen ? "sv-btn-active" : ""
            }`}
          >
            <SvExpandStageIcon className="w-3.5 h-3.5" />
            <span className="hidden lg:inline">
              {!leftPanelOpen && !rightPanelOpen ? "Hiện 2 bên" : "Mở rộng"}
            </span>
            <span className="sv-kbd">
              {formatHotkeyBadge(hotkeys.toggleFocusVideo)}
            </span>
          </button>

          <span className="w-px h-5 bg-[var(--sv-border)] mx-0.5" />

          {clips.length > 0 && (
            <button
              type="button"
              onClick={handleResetWorkspace}
              title="Dọn timeline hiện tại"
              className="sv-btn h-[30px] px-2.5 text-xs"
            >
              <RotateCcw className="w-3.5 h-3.5" />
              <span>Mới</span>
            </button>
          )}
          <button
            type="button"
            onClick={() => setQueueDrawerOpen(true)}
            className={`sv-btn h-[30px] px-2.5 text-xs ${
              activeJobsCount > 0 ? "sv-btn-active" : ""
            }`}
          >
            <Layers className="w-3.5 h-3.5" />
            <span>
              {runningJob
                ? `Hàng đợi ${Math.round(runningJob.percent)}%`
                : activeJobsCount > 0
                ? `Hàng đợi (${activeJobsCount})`
                : exportQueue.length > 0
                ? `Hàng đợi (${exportQueue.length})`
                : "Hàng đợi"}
            </span>
          </button>

          <span className="w-px h-5 bg-[var(--sv-border)] mx-0.5" />

          <button
            type="button"
            disabled={loadingMedia}
            onClick={() => setLibraryPickerOpen(true)}
            className="sv-btn h-[30px] px-2.5 text-xs"
          >
            <Film className="w-3.5 h-3.5" />
            <span>Thư viện</span>
          </button>
          <button
            type="button"
            disabled={loadingMedia}
            onClick={handlePickLocalFiles}
            className="sv-btn h-[30px] px-2.5 text-xs"
          >
            <Upload className="w-3.5 h-3.5" />
            <span>{loadingMedia ? "Nạp..." : "Mở file"}</span>
          </button>
          <button
            type="button"
            disabled={clips.length === 0 || !ffmpegAvailable}
            onClick={() => {
              if (!rightPanelOpen) setRightPanelOpen(true);
              setToolTab("export");
            }}
            className="sv-btn sv-btn-primary h-[30px] px-3 text-xs"
          >
            <Download className="w-3.5 h-3.5" />
            <span>Xuất MP4</span>
          </button>
        </div>
      </div>

      {/* Inline Notifications */}
      {!ffmpegAvailable && (
        <div className="shrink-0 rounded-xl px-4 py-2 text-xs font-medium sv-banner sv-banner-pend">
          Chưa tìm thấy FFmpeg trên hệ thống. Vui lòng cài FFmpeg (hoặc cấu hình trong Cài đặt) để dùng chức năng cắt ghép & xuất video.
        </div>
      )}

      {editorError && (
        <div className="shrink-0 rounded-xl px-4 py-2 flex items-center justify-between gap-3 text-xs font-medium sv-banner sv-banner-rec">
          <span>{editorError}</span>
          <button
            type="button"
            onClick={() => setEditorError(null)}
            className="p-1 rounded hover:bg-[var(--sv-glass-card-hover)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {queueToast && (
        <div className="shrink-0 rounded-xl sv-banner sv-banner-accent px-4 py-2 flex items-center justify-between gap-3 text-xs">
          <span>{queueToast}</span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setQueueDrawerOpen(true)}
              className="sv-btn px-2 py-0.5 text-[11px]"
            >
              Xem hàng đợi
            </button>
            <button
              type="button"
              onClick={() => setQueueToast(null)}
              className="p-1 rounded hover:bg-[var(--sv-glass-card-hover)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      )}

      {latestCompletedJob &&
        latestCompletedJob.result &&
        dismissedBannerJobId !== latestCompletedJob.id && (
          <div className="shrink-0 rounded-xl sv-banner sv-banner-ok px-4 py-2.5 flex items-center justify-between gap-3 flex-wrap">
            <div className="flex items-center gap-2.5 text-xs">
              <CheckCircle2 className="w-4 h-4 text-[var(--sv-ok)] shrink-0" />
              <div className="min-w-0">
                <div>
                  <span className="font-semibold text-[var(--sv-ink)]">
                    Xuất thành công:{" "}
                  </span>
                  <span className="text-[var(--sv-ok)] font-mono">
                    {latestCompletedJob.result.fileName} •{" "}
                    {formatDuration(latestCompletedJob.result.durationSecs)} •{" "}
                    {formatBytes(latestCompletedJob.result.fileSizeBytes)}
                    {latestCompletedJob.result.resolution
                      ? ` • ${latestCompletedJob.result.resolution}`
                      : ""}
                    {formatEncoderUsedLabel(
                      latestCompletedJob.result.encoderUsed
                    )
                      ? ` • ${formatEncoderUsedLabel(
                          latestCompletedJob.result.encoderUsed
                        )}`
                      : ""}
                  </span>
                </div>
                <div
                  className="text-[11px] text-[var(--sv-ink-2)] font-mono truncate max-w-[680px]"
                  title={latestCompletedJob.result.outputPath}
                >
                  {latestCompletedJob.result.outputPath}
                </div>
              </div>
            </div>

            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() =>
                  api
                    .openPathInFolder(latestCompletedJob.result!.outputPath)
                    .catch((err) => {
                      setEditorError(
                        typeof err === "string" ? err : String(err)
                      );
                    })
                }
                className="flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-white/[0.08] hover:bg-white/[0.14] text-xs text-[var(--sv-ink)] cursor-pointer"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                <span>Mở thư mục</span>
              </button>
              {latestCompletedJob.result.recording && (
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
                onClick={() => setDismissedBannerJobId(latestCompletedJob.id)}
                aria-label="Ẩn thông báo"
                className="p-1 rounded hover:bg-[var(--sv-glass-card-hover)] text-[var(--sv-ink-3)] cursor-pointer"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        )}

      {/* 2. MIDDLE NLE 3-PANE WORKSPACE (Independently collapsible Left/Right panes) */}
      <div className="flex-1 min-h-[320px] md:min-h-0 flex flex-col md:flex-row gap-0 overflow-hidden">
        {/* LEFT PANE: Media Pool */}
        {!leftPanelOpen ? (
          <button
            type="button"
            onClick={toggleLeftPanel}
            title={`Hiện Kho Clip (${formatHotkeyBadge(hotkeys.toggleLeftPanel)})`}
            aria-label="Hiện Kho Clip"
            aria-expanded={false}
            className="group shrink-0 mb-2 md:mb-0 md:mr-2.5 h-[34px] w-full md:h-auto md:w-[34px] rounded-[12px] sv-card hover:bg-[var(--sv-glass-card-hover)] hover:border-[var(--sv-accent-line)] flex flex-row md:flex-col items-center justify-between px-3 md:px-0 md:py-3 gap-2 transition-colors cursor-pointer"
          >
            <SvPanelLeftIcon className="w-3.5 h-3.5 text-[var(--sv-accent)] shrink-0" />
            <span className="text-[11px] font-semibold uppercase tracking-[0.08em] text-[var(--sv-ink-2)] group-hover:text-[var(--sv-ink)] whitespace-nowrap md:[writing-mode:vertical-rl] md:rotate-180">
              Kho Clip{clips.length > 0 ? ` (${clips.length})` : ""}
            </span>
            <span className="sv-kbd !text-[9.5px] !px-1 !py-0.5 shrink-0">
              {formatHotkeyBadge(hotkeys.toggleLeftPanel)}
            </span>
          </button>
        ) : (
        <section
          aria-label="Kho Clip"
          className="rounded-[14px] sv-card flex flex-col min-h-0 overflow-hidden shrink-0 w-full md:w-[210px] xl:w-[252px] mb-2 md:mb-0 md:mr-2.5"
        >
          <div className="px-2.5 py-2 border-b border-[var(--sv-border)] space-y-2 shrink-0 bg-[var(--sv-bg-well)]">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 min-w-0">
                <Layers className="w-3.5 h-3.5 text-[var(--sv-accent)] shrink-0" />
                <h2 className="text-[11px] font-semibold tracking-[0.04em] text-[var(--sv-ink-2)] whitespace-nowrap">
                  Kho Clip ({clips.length})
                </h2>
              </div>
              <button
                type="button"
                onClick={toggleLeftPanel}
                title={`Ẩn Kho Clip (${formatHotkeyBadge(hotkeys.toggleLeftPanel)})`}
                aria-label="Ẩn Kho Clip"
                aria-expanded={true}
                className="flex items-center gap-1 h-[24px] px-1.5 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] hover:border-[var(--sv-border-strong)] text-[var(--sv-ink-2)] hover:text-[var(--sv-ink)] transition-colors cursor-pointer shrink-0"
              >
                <span className="sv-kbd hidden xl:inline-flex !text-[9.5px] !px-1 !py-0">
                  {formatHotkeyBadge(hotkeys.toggleLeftPanel)}
                </span>
                <SvPanelLeftIcon className="w-3.5 h-3.5 text-[var(--sv-ink-2)]" />
              </button>
            </div>
            <div className="flex items-center gap-1.5">
              {clips.some((c) => !c.analysis) && ffmpegAvailable && (
                <button
                  type="button"
                  disabled={batchScanning}
                  onClick={handleScanAllClips}
                  title="Quét thông minh hàng loạt các clip chưa phân tích"
                  className="sv-btn flex-1 h-[26px] px-2 text-[11px] disabled:opacity-50"
                >
                  {batchScanning ? (
                    <Loader2 className="w-3 h-3 animate-spin text-[var(--sv-accent)]" />
                  ) : (
                    <Sparkles className="w-3 h-3 text-[var(--sv-accent)]" />
                  )}
                  <span>Quét hết</span>
                </button>
              )}
              <button
                type="button"
                disabled={loadingMedia}
                onClick={() => setLibraryPickerOpen(true)}
                title="Thêm clip từ Thư viện"
                className="sv-btn flex-1 h-[26px] px-2 text-[11px]"
              >
                <Plus className="w-3 h-3 text-[var(--sv-accent)]" />
                <span>Thêm clip</span>
              </button>
            </div>
          </div>

          <div className="flex-1 overflow-y-auto p-2.5 space-y-2">
            {clips.length === 0 ? (
              <div className="h-full min-h-[160px] rounded-xl border border-dashed border-[var(--sv-border)] bg-[var(--sv-bg-well)]/70 p-5 flex flex-col items-center justify-center text-center gap-2">
                <Film className="w-6 h-6 text-zinc-600" />
                <div className="text-xs text-[var(--sv-ink-3)] leading-relaxed">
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
                      setMarkInSecs(null);
                      setMarkOutSecs(null);
                      const startT = clip.segments[0]?.startSecs ?? 0;
                      paintPlayheadDom(startT, clip.durationSecs);
                      setInspectorTime(startT);
                      setPlaying(false);
                    }}
                    className={`rounded-xl border p-2.5 cursor-pointer transition-[background-color,border-color] duration-150 space-y-2 ${
                      isActive
                        ? "sv-card-selected"
                        : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] hover:border-[var(--sv-border-strong)]"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-1.5 min-w-0 flex-1">
                        <span
                          className={`text-[10px] font-num font-bold px-1.5 py-0.5 rounded shrink-0 ${
                            isActive
                              ? "bg-[var(--sv-accent)] text-[var(--sv-ink-inv)]"
                              : "bg-white/[0.08] text-[var(--sv-ink-2)]"
                          }`}
                        >
                          #{idx + 1}
                        </span>
                        <span
                          title={clip.fileName}
                          className="text-xs font-medium text-[var(--sv-ink)] truncate"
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
                          className="p-1 rounded hover:bg-[var(--sv-glass-card-hover)] disabled:opacity-25 text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
                        >
                          <ArrowUp className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          disabled={idx === clips.length - 1}
                          onClick={() => moveClip(idx, 1)}
                          title="Đưa xuống sau"
                          aria-label="Đưa clip xuống sau"
                          className="p-1 rounded hover:bg-[var(--sv-glass-card-hover)] disabled:opacity-25 text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
                        >
                          <ArrowDown className="w-3 h-3" />
                        </button>
                        <button
                          type="button"
                          onClick={() => removeClip(clip.uid)}
                          title="Bỏ clip khỏi danh sách"
                          aria-label="Bỏ clip khỏi danh sách"
                          className="p-1 rounded hover:bg-[var(--sv-rec-soft)] text-[var(--sv-ink-3)] hover:text-[var(--sv-rec)] cursor-pointer"
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      </div>
                    </div>

                    <div className="flex items-center justify-between gap-1.5 text-[10px] font-num tabular-nums text-[var(--sv-ink-3)]">
                      <span className="text-[var(--sv-accent)]/90 whitespace-nowrap flex items-center gap-1">
                        {clip.analysisStatus === "scanning" ? (
                          <span className="text-[var(--sv-pend)] inline-flex items-center gap-0.5">
                            <Loader2 className="w-2.5 h-2.5 animate-spin" />
                            {Math.round(clip.analysisProgress ?? 0)}%
                          </span>
                        ) : clip.analysis ? (
                          <span title="Đã phân tích thông minh & sẵn sàng Lưới cảnh">
                            <Sparkles className="w-2.5 h-2.5 text-[var(--sv-accent)]" />
                          </span>
                        ) : null}
                        {formatDuration(keptSec)}/{formatDuration(clip.durationSecs)}
                      </span>
                      <span className="text-[var(--sv-ink-3)] whitespace-nowrap truncate">
                        {clip.width}×{clip.height} • {clip.segments.length}đ
                      </span>
                    </div>
                  </div>
                );
              })
            )}
          </div>

          {clips.length > 0 && (
            <div className="px-3.5 py-2 border-t border-[var(--sv-border)] bg-[var(--sv-bg-well)] text-[11px] text-[var(--sv-ink-3)] flex items-center justify-between shrink-0">
              <span>Tổng {totalSegmentsCount} đoạn</span>
              {!allSameFormat ? (
                <span className="text-[var(--sv-pend)]">Khác size → tự chuẩn hóa</span>
              ) : (
                <span className="font-mono text-[var(--sv-ink-3)]">
                  {activeClip?.vcodec ?? "MP4"}
                </span>
              )}
            </div>
          )}
        </section>
        )}

        {/* CENTER PANE: Program Monitor & Transport */}
        <section className="relative flex-1 min-w-0 rounded-[14px] sv-card flex flex-col min-h-0 overflow-hidden">
          <AnimatePresence>
            {hotkeyHud && (
              <motion.div
                key={hotkeyHud}
                initial={{ opacity: 0, scale: 0.86, y: 8 }}
                animate={{ opacity: 1, scale: 1, y: 0 }}
                exit={{ opacity: 0, scale: 0.92, y: -4 }}
                transition={{ type: "spring", stiffness: 460, damping: 28 }}
                className="pointer-events-none absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2 z-30 px-4 py-2 rounded-full sv-glass-float border border-[var(--sv-border-strong)] text-xs font-semibold text-[var(--sv-ink)] shadow-xl whitespace-nowrap"
              >
                {hotkeyHud}
              </motion.div>
            )}
          </AnimatePresence>
          <div className="px-3.5 py-2 border-b border-[var(--sv-border)] flex items-center justify-between gap-2 shrink-0 bg-[var(--sv-bg-well)]">
            <div className="flex items-center gap-2 min-w-0">
              <span className="w-1.5 h-1.5 rounded-full bg-teal-400 shrink-0" />
              <span className="text-[11px] font-semibold uppercase tracking-[0.08em] text-[var(--sv-ink-2)]">
                Màn hình xem trước
              </span>
              {activeClip && (
                <span className="text-[11px] text-[var(--sv-ink-3)] truncate font-mono">
                  — {activeClip.fileName}
                </span>
              )}
            </div>
            {activeClip && (
              <div className="flex items-center gap-1.5 shrink-0 font-mono text-[10.5px] text-[var(--sv-ink-3)]">
                {ffmpegAvailable && (
                  <div className="inline-flex items-center gap-1">
                    <button
                      type="button"
                      disabled={generatingProxyUid === activeClip.uid}
                      onClick={handleToggleProxyPreview}
                      title={
                        generatingProxyUid === activeClip.uid &&
                        proxyProgress?.statusText
                          ? proxyProgress.statusText
                          : "Tạo bản xem trước 480p tăng tốc GPU (RX580/AMF, NVENC, QSV) tối ưu keyframe để tua mượt video dài nhiều giờ (không ảnh hưởng chất lượng xuất)"
                      }
                      className={`sv-btn px-2 py-0.5 font-sans text-[10.5px] disabled:opacity-75 ${
                        activeClip.proxyToken ? "sv-btn-active" : ""
                      }`}
                    >
                      {generatingProxyUid === activeClip.uid ? (
                        <Loader2 className="w-3 h-3 text-[var(--sv-accent)] animate-spin" />
                      ) : (
                        <Sparkles className="w-3 h-3 text-[var(--sv-accent)]" />
                      )}
                      <span>
                        {generatingProxyUid === activeClip.uid
                          ? proxyProgress
                            ? `Proxy ${
                                proxyProgress.encoderUsed !== "cpu"
                                  ? `${proxyProgress.encoderUsed.toUpperCase()} `
                                  : "CPU "
                              }${Math.round(proxyProgress.percent)}%`
                            : "Đang tạo Proxy..."
                          : activeClip.proxyToken
                          ? "Đang bật Proxy mượt"
                          : "Xem mượt (Proxy)"}
                      </span>
                    </button>
                    {generatingProxyUid === activeClip.uid && (
                      <button
                        type="button"
                        onClick={() => void handleCancelProxy()}
                        title="Hủy tạo bản xem trước Proxy"
                        aria-label="Hủy tạo Proxy"
                        className="sv-btn sv-btn-danger p-0.5"
                      >
                        <X className="w-3 h-3" />
                      </button>
                    )}
                  </div>
                )}
                <span className="px-1.5 py-0.5 rounded bg-[var(--sv-glass-card)] border border-[var(--sv-border)]">
                  {postRotateSize.w}×{postRotateSize.h}
                </span>
                {cropActive && (
                  <span className="sv-status-chip text-[10px]">
                    <span className="w-1.5 h-1.5 rounded-full bg-[var(--sv-accent)]" />
                    Crop {cropPreset}
                  </span>
                )}
              </div>
            )}
          </div>

          {/* Video Canvas */}
          <div className="flex-1 min-h-0 bg-[var(--sv-bg-well)] flex flex-col p-2.5 overflow-y-auto">
            {!activeClip ? (
              <div className="w-full my-auto flex flex-col items-center text-center p-2 gap-1.5">
                <div className="w-9 h-9 rounded-xl bg-[var(--sv-glass-card)] border border-[var(--sv-border)] flex items-center justify-center shrink-0">
                  <Film className="w-4 h-4 text-[var(--sv-ink-3)]" />
                </div>
                <div className="text-xs xl:text-sm font-semibold text-[var(--sv-ink-2)]">
                  Chọn video để bắt đầu dựng & cắt ghép
                </div>
                <div className="hidden xl:block text-xs text-[var(--sv-ink-3)] max-w-md leading-relaxed">
                  Phím <kbd className="sv-kbd">Space</kbd> để Phát/Dừng,{" "}
                  <kbd className="sv-kbd">S</kbd> để cắt tại con trỏ,{" "}
                  <strong className="text-[var(--sv-accent)]">chuột phải trên timeline</strong> để cắt và xóa đoạn nhanh.
                </div>
                <div className="flex items-center justify-center flex-wrap gap-2 pt-0.5">
                  <button
                    type="button"
                    onClick={() => setLibraryPickerOpen(true)}
                    className="px-3 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs text-[var(--sv-ink-2)] transition-colors cursor-pointer"
                  >
                    Chọn từ Thư viện
                  </button>
                  <button
                    type="button"
                    onClick={handlePickLocalFiles}
                    className="px-3 py-1.5 rounded-lg sv-btn-primary text-xs font-semibold text-white transition-colors cursor-pointer"
                  >
                    Mở file từ máy
                  </button>
                </div>
              </div>
            ) : (
              <div
                ref={stageRef}
                style={{ aspectRatio: `${postRotateSize.w} / ${postRotateSize.h}` }}
                className={`relative max-h-full max-w-full flex items-center justify-center overflow-hidden rounded-lg ${
                  videoPlaybackError
                    ? "bg-[var(--sv-bg-well)] border border-[var(--sv-border)] w-full"
                    : "bg-black ring-1 ring-[var(--sv-border-strong)]"
                }`}
              >
                {videoPlaybackError ? (
                  <div className="p-6 text-center space-y-3 max-w-md">
                    <div className="text-xs font-medium text-[var(--sv-ink-2)]">
                      Trình phát trực tiếp gặp khó khăn với định dạng/codec của file này ({activeClip.vcodec ?? "unknown"}).
                    </div>
                    <div className="text-[11px] text-[var(--sv-ink-3)]">
                      Bấm nút bên dưới để tạo bản Proxy 720p xem mượt (file gốc vẫn được giữ nguyên để xuất chất lượng cao).
                    </div>
                    <button
                      type="button"
                      disabled={generatingProxyUid === activeClip.uid || !ffmpegAvailable}
                      onClick={handleToggleProxyPreview}
                      className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg sv-btn-primary disabled:opacity-50 text-xs font-semibold text-white cursor-pointer"
                    >
                      <Sparkles className="w-3.5 h-3.5" />
                      <span>
                        {generatingProxyUid === activeClip.uid
                          ? "Đang tạo bản xem mượt..."
                          : "Tạo bản xem trước mượt"}
                      </span>
                    </button>
                  </div>
                ) : previewPort <= 0 ? (
                  <div className="p-6 text-center text-xs text-[var(--sv-ink-3)] max-w-sm">
                    Trình phát xem trước chưa sẵn sàng trên trình duyệt này. Mở bằng ứng dụng StreamVault để phát và cắt video mượt.
                  </div>
                ) : (
                  <video
                    ref={videoRef}
                    key={activeMediaToken ?? activeClip.token}
                    src={`http://127.0.0.1:${previewPort}/editor-media/${encodeURIComponent(activeMediaToken ?? "")}`}
                    preload="metadata"
                    playsInline
                    onLoadedMetadata={(e) => {
                      const el = e.currentTarget;
                      el.playbackRate = clamp(previewSpeed, 0.25, 16);
                      el.volume = clamp(volume, 0, 1);
                      el.muted = previewMuted || muted || previewSpeed > 4;
                      const target = currentTimeRef.current;
                      if (
                        target > 0.05 &&
                        Math.abs(el.currentTime - target) > 0.1
                      ) {
                        el.currentTime = target;
                      }
                    }}
                    onTimeUpdate={(e) => {
                      if (!scrubbingRef.current && e.currentTarget.paused) {
                        paintPlayheadDom(
                          e.currentTarget.currentTime,
                          activeClip.durationSecs
                        );
                      }
                    }}
                    onSeeked={(e) => {
                      const el = e.currentTarget;
                      if (pendingSeekRef.current !== null) {
                        const n = pendingSeekRef.current;
                        pendingSeekRef.current = null;
                        lastSeekDispatchAtRef.current = performance.now();
                        const fastEl = el as HTMLVideoElement & {
                          fastSeek?: (time: number) => void;
                        };
                        if (
                          scrubbingRef.current &&
                          typeof fastEl.fastSeek === "function"
                        ) {
                          try {
                            fastEl.fastSeek(n);
                            return;
                          } catch {
                            // Fallback below
                          }
                        }
                        el.currentTime = n;
                        return;
                      }
                      if (scrubbingRef.current) return;
                      paintPlayheadDom(el.currentTime, activeClip.durationSecs);
                      setInspectorTime(el.currentTime);
                    }}
                    onPlay={() => setPlaying(true)}
                    onPause={(e) => {
                      setPlaying(false);
                      setInspectorTime(e.currentTarget.currentTime);
                    }}
                    onEnded={() => setPlaying(false)}
                    onError={() => setVideoPlaybackError(true)}
                    onClick={togglePlay}
                    style={previewTransformStyle}
                    className="max-w-full max-h-full object-contain cursor-pointer"
                  />
                )}

                {/* Instant Sprite Frame Preview while scrubbing multi-hour videos */}
                {scrubSpriteTime !== null &&
                  activeClip?.analysis?.sprites.length &&
                  previewPort > 0 &&
                  (() => {
                    const analysis = activeClip.analysis;
                    const sampleIdx =
                      analysis.sampleIntervalSecs > 0
                        ? Math.floor(scrubSpriteTime / analysis.sampleIntervalSecs)
                        : 0;
                    const metrics = getSpriteFrameMetrics(
                      analysis,
                      sampleIdx,
                      previewPort
                    );
                    if (!metrics) return null;
                    const scale = 1.6;
                    return (
                      <div className="absolute inset-0 pointer-events-none flex items-center justify-center bg-black/70">
                        <div className="rounded-lg border border-white/25 shadow-2xl overflow-hidden bg-black flex flex-col items-center">
                          <div
                            style={{
                              width: `${metrics.thumbWidth * scale}px`,
                              height: `${metrics.thumbHeight * scale}px`,
                              backgroundImage: `url("${metrics.sheetUrl}")`,
                              backgroundPosition: `-${metrics.col * metrics.thumbWidth * scale}px -${metrics.row * metrics.thumbHeight * scale}px`,
                              backgroundSize: `${metrics.cols * metrics.thumbWidth * scale}px ${metrics.rows * metrics.thumbHeight * scale}px`,
                              backgroundRepeat: "no-repeat",
                            }}
                          />
                          <div className="px-2.5 py-1 text-[11px] font-num tabular-nums text-white/90 bg-black/80 w-full text-center">
                            {formatTimeSec(scrubSpriteTime)}
                          </div>
                        </div>
                      </div>
                    );
                  })()}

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
                      src={`http://127.0.0.1:${previewPort}/editor-media/${encodeURIComponent(logoInfo.token)}`}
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
                        fontSize: `${Math.max(
                          10,
                          Math.round(textFontSize * 0.45)
                        )}px`,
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
          <div className="shrink-0 px-3 py-1.5 border-t border-[var(--sv-border)] bg-[var(--sv-bg-well)] flex items-center justify-between gap-2 flex-wrap">
            <div className="text-xs font-num tabular-nums flex items-center gap-1.5 min-w-[116px]">
              <span ref={timecodeRef} className="text-[var(--sv-accent)] font-semibold">
                {formatTimeSec(inspectorTime)}
              </span>
              <span className="text-zinc-600">/</span>
              <span className="text-[var(--sv-ink-3)]">
                {formatTimeSec(activeClip?.durationSecs ?? 0)}
              </span>
            </div>

            <div className="flex items-center gap-1.5">
              <button
                type="button"
                disabled={!activeClip}
                onClick={() => seekTo(currentTimeRef.current - 5)}
                title="Lùi 5 giây (Shift + ←)"
                className="px-2 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] disabled:opacity-35 text-[11px] font-num text-[var(--sv-ink-2)] cursor-pointer disabled:cursor-not-allowed"
              >
                -5s
              </button>
              <button
                type="button"
                disabled={!activeClip}
                onClick={() => seekTo(currentTimeRef.current - 1)}
                title="Lùi 1 giây (←)"
                className="px-1.5 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] disabled:opacity-35 text-[11px] font-num text-[var(--sv-ink-2)] cursor-pointer disabled:cursor-not-allowed"
              >
                -1s
              </button>
              <button
                type="button"
                disabled={!activeClip}
                onClick={togglePlay}
                title={playing ? "Tạm dừng (Space)" : "Phát (Space)"}
                aria-label={playing ? "Tạm dừng" : "Phát"}
                className="w-8 h-8 rounded-full bg-teal-500 hover:bg-teal-400 disabled:bg-white/[0.07] disabled:text-[var(--sv-ink-3)] text-zinc-950 flex items-center justify-center shadow-sm transition-colors cursor-pointer disabled:cursor-not-allowed"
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
                onClick={() => seekTo(currentTimeRef.current + 1)}
                title="Tua tới 1 giây (→)"
                className="px-1.5 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] disabled:opacity-35 text-[11px] font-num text-[var(--sv-ink-2)] cursor-pointer disabled:cursor-not-allowed"
              >
                +1s
              </button>
              <button
                type="button"
                disabled={!activeClip}
                onClick={() => seekTo(currentTimeRef.current + 5)}
                title="Tua tới 5 giây (Shift + →)"
                className="px-2 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] disabled:opacity-35 text-[11px] font-num text-[var(--sv-ink-2)] cursor-pointer disabled:cursor-not-allowed"
              >
                +5s
              </button>
            </div>

            <div className="flex items-center justify-end gap-1 shrink-0">
              <div
                className="flex items-center gap-0.5 bg-[var(--sv-bg-well)] border border-[var(--sv-border)] rounded-md p-0.5"
                title="Tốc độ xem trước độc lập (phím J/K/L) — KHÔNG đổi tốc độ xuất MP4"
              >
                {[1, 2, 4, 8, 16].map((ps) => (
                  <button
                    key={ps}
                    type="button"
                    disabled={!activeClip}
                    onClick={() => setPreviewSpeed(ps)}
                    className={`px-1 py-0.5 rounded text-[10px] font-num tabular-nums cursor-pointer disabled:opacity-35 ${
                      previewSpeed === ps
                        ? "bg-[var(--sv-accent)] text-[var(--sv-ink-inv)] font-semibold"
                        : "text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)]"
                    }`}
                  >
                    {ps}x
                  </button>
                ))}
              </div>
              <button
                type="button"
                disabled={!activeClip}
                onClick={() => setPreviewMuted((v) => !v)}
                title={
                  previewSpeed > 4
                    ? "Tự động tắt tiếng khi tua nhanh >4x"
                    : previewMuted
                    ? "Bật tiếng xem trước"
                    : "Tắt tiếng xem trước"
                }
                aria-label={
                  previewMuted ? "Bật tiếng xem trước" : "Tắt tiếng xem trước"
                }
                className="p-1.5 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] disabled:opacity-35 text-[var(--sv-ink-2)] cursor-pointer"
              >
                {previewMuted || muted || previewSpeed > 4 ? (
                  <VolumeX className="w-3.5 h-3.5 text-[var(--sv-pend)]" />
                ) : (
                  <Volume2 className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
                )}
              </button>
            </div>
          </div>
        </section>

        {/* RIGHT PANE: Inspector */}
        {!rightPanelOpen ? (
          <button
            type="button"
            onClick={toggleRightPanel}
            title={`Hiện Công cụ (${formatHotkeyBadge(hotkeys.toggleRightPanel)})`}
            aria-label="Hiện Công cụ"
            aria-expanded={false}
            className="group shrink-0 mt-2 md:mt-0 md:ml-2.5 h-[34px] w-full md:h-auto md:w-[34px] rounded-[12px] sv-card hover:bg-[var(--sv-glass-card-hover)] hover:border-[var(--sv-accent-line)] flex flex-row md:flex-col items-center justify-between px-3 md:px-0 md:py-3 gap-2 transition-colors cursor-pointer"
          >
            <SvPanelRightIcon className="w-3.5 h-3.5 text-[var(--sv-accent)] shrink-0" />
            <span className="text-[11px] font-semibold uppercase tracking-[0.08em] text-[var(--sv-ink-2)] group-hover:text-[var(--sv-ink)] whitespace-nowrap md:[writing-mode:vertical-rl]">
              Công cụ
            </span>
            <span className="sv-kbd !text-[9.5px] !px-1 !py-0.5 shrink-0">
              {formatHotkeyBadge(hotkeys.toggleRightPanel)}
            </span>
          </button>
        ) : (
        <section
          aria-label="Công cụ"
          className="rounded-[14px] sv-card flex flex-col min-h-0 overflow-hidden shrink-0 w-full md:w-[236px] xl:w-[292px] mt-2 md:mt-0 md:ml-2.5"
        >
          <div className="px-2.5 py-2 border-b border-[var(--sv-border)] flex items-center justify-between gap-2 shrink-0 bg-[var(--sv-bg-well)]">
            <div className="flex items-center gap-2 min-w-0">
              <button
                type="button"
                onClick={toggleRightPanel}
                title={`Ẩn Công cụ (${formatHotkeyBadge(hotkeys.toggleRightPanel)})`}
                aria-label="Ẩn Công cụ"
                aria-expanded={true}
                className="flex items-center gap-1 h-[24px] px-1.5 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] hover:border-[var(--sv-accent-line)] text-[var(--sv-ink-2)] hover:text-[var(--sv-ink)] transition-colors cursor-pointer shrink-0"
              >
                <SvPanelRightIcon className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
                <span className="sv-kbd !text-[9.5px] !px-1 !py-0">
                  {formatHotkeyBadge(hotkeys.toggleRightPanel)}
                </span>
              </button>
              <h2 className="text-[11px] font-semibold uppercase tracking-[0.08em] text-[var(--sv-ink-2)] whitespace-nowrap">
                Công cụ
              </h2>
            </div>
          </div>

          <div className="p-2 border-b border-[var(--sv-border)] bg-[var(--sv-bg-well)] shrink-0">
            <div className="relative grid grid-cols-6 gap-0.5 bg-[var(--sv-bg-well)] p-1 rounded-lg border border-[var(--sv-border)] text-[10px]">
              {(
                [
                  { id: "trim", label: "Cắt", icon: Scissors },
                  { id: "smart", label: "Lọc", icon: Sparkles },
                  { id: "frame", label: "Khung", icon: Crop },
                  { id: "audio", label: "Âm", icon: Sliders },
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
                    className={`relative flex flex-col items-center justify-center gap-0.5 py-1.5 rounded-md font-medium cursor-pointer transition-[background-color,color,transform] duration-150 active:scale-[0.96] ${
                      active
                        ? "bg-[var(--sv-accent)] text-[var(--sv-ink-inv)] shadow-sm"
                        : "text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] hover:bg-[var(--sv-glass-card)]"
                    }`}
                  >
                    <Icon className="relative z-10 w-3.5 h-3.5" />
                    <span className="relative z-10">{t.label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          <div className="flex-1 overflow-y-auto p-3.5 space-y-3 text-xs">
            {toolTab === "trim" && (
              <>
                {activeClip && activeSegment ? (
                  <div className="space-y-3">
                    <div className="flex items-center justify-between text-[11px] text-[var(--sv-ink-3)]">
                      <span>
                        Đang chỉnh{" "}
                        <strong className="text-[var(--sv-ink)]">
                          Đoạn #{safeSegIdx + 1}
                        </strong>
                      </span>
                      <span className="font-num text-[var(--sv-accent)] tabular-nums">
                        {formatDuration(
                          Math.max(
                            0,
                            activeSegment.endSecs - activeSegment.startSecs
                          )
                        )}
                      </span>
                    </div>

                    <div className="grid grid-cols-2 gap-2.5">
                      <div>
                        <label className="block text-[11px] text-[var(--sv-ink-3)] mb-1">
                          Bắt đầu (giây)
                        </label>
                        <input
                          type="number"
                          step="0.1"
                          min={0}
                          max={Math.max(0, activeSegment.endSecs - 0.1)}
                          value={
                            editingSegField === "start"
                              ? segStartDraft
                              : activeSegment.startSecs.toFixed(1)
                          }
                          onFocus={() => {
                            setEditingSegField("start");
                            setSegStartDraft(activeSegment.startSecs.toFixed(1));
                          }}
                          onChange={(e) => setSegStartDraft(e.target.value)}
                          onBlur={() => {
                            setEditingSegField(null);
                            const parsed = Number(segStartDraft);
                            if (Number.isFinite(parsed)) {
                              trimSegmentStartAtTime(safeSegIdx, parsed);
                            }
                          }}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") {
                              (e.currentTarget as HTMLInputElement).blur();
                            }
                          }}
                          className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-num tabular-nums"
                        />
                      </div>

                      <div>
                        <label className="block text-[11px] text-[var(--sv-ink-3)] mb-1">
                          Kết thúc (giây)
                        </label>
                        <input
                          type="number"
                          step="0.1"
                          min={activeSegment.startSecs + 0.1}
                          max={activeClip.durationSecs}
                          value={
                            editingSegField === "end"
                              ? segEndDraft
                              : activeSegment.endSecs.toFixed(1)
                          }
                          onFocus={() => {
                            setEditingSegField("end");
                            setSegEndDraft(activeSegment.endSecs.toFixed(1));
                          }}
                          onChange={(e) => setSegEndDraft(e.target.value)}
                          onBlur={() => {
                            setEditingSegField(null);
                            const parsed = Number(segEndDraft);
                            if (Number.isFinite(parsed)) {
                              trimSegmentEndAtTime(safeSegIdx, parsed);
                            }
                          }}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") {
                              (e.currentTarget as HTMLInputElement).blur();
                            }
                          }}
                          className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-num tabular-nums"
                        />
                      </div>
                    </div>

                    <div className="rounded-lg sv-well p-2.5 text-[11px] text-[var(--sv-ink-3)] leading-relaxed space-y-1.5">
                      <div>
                        <strong className="text-[var(--sv-accent)]">Chuột phải trên timeline</strong> để cắt đôi tại vị trí chuột, cắt bỏ phần trước/sau, hoặc xóa đoạn đã chọn.
                      </div>
                      <div className="text-[var(--sv-ink-3)]">
                        Phím nhanh:{" "}
                        <span className="text-[var(--sv-ink-2)] font-mono">J/K/L</span> tua tốc độ •{" "}
                        <span className="text-[var(--sv-ink-2)] font-mono">S</span> tách •{" "}
                        <span className="text-[var(--sv-ink-2)] font-mono">Q/W</span> cắt đầu/đuôi •{" "}
                        <span className="text-[var(--sv-ink-2)] font-mono">I/O</span> đánh dấu •{" "}
                        <span className="text-[var(--sv-ink-2)] font-mono">[ / ]</span> nhảy mốc •{" "}
                        <span className="text-[var(--sv-ink-2)] font-mono">Del</span> xóa •{" "}
                        <span className="text-[var(--sv-ink-2)] font-mono">Ctrl+Z</span> hoàn tác
                      </div>
                    </div>
                  </div>
                ) : (
                  <div className="text-[var(--sv-ink-3)] text-[11px]">
                    Chọn một clip ở Kho Clip để chỉnh điểm đầu/cuối từng đoạn.
                  </div>
                )}
              </>
            )}

            {toolTab === "smart" && (
              <SmartCutPanel
                clip={activeClip}
                allClipsCount={clips.filter((c) => !c.analysis).length}
                ffmpegAvailable={ffmpegAvailable}
                batchScanning={batchScanning}
                presetId={smartCutPreset}
                options={smartCutOptions}
                smartCutResult={smartCutResult}
                onSelectPreset={(id) => {
                  setSmartCutPreset(id);
                  setSmartCutOptions({ ...SMART_CUT_PRESETS[id].options });
                }}
                onChangeOptions={(next) => {
                  setSmartCutPreset("custom");
                  setSmartCutOptions(next);
                }}
                onScanClip={(force) => {
                  if (activeClip) void scanSingleClip(activeClip, force);
                }}
                onScanAllClips={() => void handleScanAllClips()}
                onCancelScan={handleCancelScan}
                onApplySmartCut={(keptSegs) => {
                  updateActiveSegments(() => keptSegs);
                  setActiveSegmentIdx(0);
                  if (keptSegs[0]) seekTo(keptSegs[0].startSecs);
                }}
                onRestoreDeadRegion={handleRestoreDeadRegion}
                onSeekTo={(secs) => seekTo(secs)}
                onOpenStoryboard={() => setStoryboardOpen(true)}
              />
            )}

            {toolTab === "frame" && (
              <div className="space-y-3.5">
                <div>
                  <label className="block text-[11px] text-[var(--sv-ink-2)] font-medium mb-1.5">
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
                            ? "sv-chip-selected"
                            : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-2)] hover:border-[var(--sv-border-strong)]"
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
                      <span className="text-[var(--sv-ink-3)] font-num">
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
                      <span className="text-[var(--sv-ink-3)] font-num">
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

                <div className="pt-3 border-t border-[var(--sv-border)] space-y-2">
                  <div className="flex items-center justify-between">
                    <span className="text-[11px] text-[var(--sv-ink-2)] font-medium">
                      Xoay & Lật ({rotateDeg}°)
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        setRotateDeg(0);
                        setFlipH(false);
                        setFlipV(false);
                      }}
                      className="flex items-center gap-1 text-[11px] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] cursor-pointer"
                    >
                      <RotateCcw className="w-3 h-3" />
                      <span>Đặt lại</span>
                    </button>
                  </div>

                  <div className="grid grid-cols-3 gap-1.5">
                    <button
                      type="button"
                      onClick={() => setRotateDeg((d) => (d + 90) % 360)}
                      className="flex items-center justify-center gap-1 py-1.5 rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] hover:border-white/[0.16] text-[11px] text-[var(--sv-ink-2)] cursor-pointer"
                    >
                      <RotateCw className="w-3.5 h-3.5" />
                      <span>90°</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => setFlipH((v) => !v)}
                      className={`flex items-center justify-center gap-1 py-1.5 rounded-lg border text-[11px] cursor-pointer ${
                        flipH
                          ? "sv-chip-selected"
                          : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-2)]"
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
                          ? "sv-chip-selected"
                          : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-2)]"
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
                    <span className="text-[11px] font-medium text-[var(--sv-ink-2)]">
                      Tốc độ xuất MP4: {speed.toFixed(2)}x
                    </span>
                    <button
                      type="button"
                      onClick={() => setSpeed(1.0)}
                      className="text-[11px] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] cursor-pointer"
                    >
                      1.0x
                    </button>
                  </div>
                  <p className="text-[10px] text-[var(--sv-ink-3)] mb-2 leading-snug">
                    Chỉ áp dụng khi xuất file MP4. Muốn tua xem nhanh (2x–16x), dùng nút tốc độ dưới màn hình xem trước hoặc phím J/K/L.
                  </p>
                  <div className="grid grid-cols-6 gap-1 mb-2">
                    {[0.5, 0.75, 1, 1.25, 1.5, 2].map((sp) => (
                      <button
                        key={sp}
                        type="button"
                        onClick={() => setSpeed(sp)}
                        className={`py-1 rounded-md border text-[10.5px] font-num cursor-pointer ${
                          Math.abs(speed - sp) < 0.01
                            ? "sv-chip-selected"
                            : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-2)]"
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

                <div className="pt-3 border-t border-[var(--sv-border)] space-y-2">
                  <div className="flex items-center justify-between">
                    <span className="text-[11px] font-medium text-[var(--sv-ink-2)]">
                      Âm lượng: {muted ? "Tắt tiếng" : `${Math.round(volume * 100)}%`}
                    </span>
                    <label className="flex items-center gap-1.5 text-[11px] text-[var(--sv-ink-2)] cursor-pointer">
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
                    <span className="text-[11px] font-medium text-[var(--sv-ink-2)]">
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
                    <div className="space-y-2 pl-2.5 border-l border-[var(--sv-border)]">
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
                          className="rounded-md sv-input sv-select-sm text-[11px]"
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
                            setTextFontSize(
                              Math.max(14, Math.min(120, Math.floor(Number(e.target.value) || 28)))
                            )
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
                      <div className="flex items-center gap-2 text-[11px] text-[var(--sv-ink-3)]">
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

                <div className="pt-3 border-t border-[var(--sv-border)] space-y-2">
                  <label className="flex items-center justify-between cursor-pointer">
                    <span className="text-[11px] font-medium text-[var(--sv-ink-2)]">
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
                    <div className="space-y-2 pl-2.5 border-l border-[var(--sv-border)]">
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          onClick={handlePickLogoImage}
                          className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer shrink-0"
                        >
                          <ImageIcon className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
                          <span>Chọn ảnh</span>
                        </button>
                        <span className="text-[11px] text-[var(--sv-ink-3)] truncate">
                          {logoInfo ? logoInfo.fileName : "Chưa chọn ảnh"}
                        </span>
                      </div>

                      <div className="grid grid-cols-2 gap-2">
                        <select
                          value={logoPos}
                          onChange={(e) =>
                            setLogoPos(e.target.value as OverlayPosition)
                          }
                          className="rounded-md sv-input sv-select-sm text-[11px]"
                        >
                          <option value="topLeft">Trên-Trái</option>
                          <option value="topRight">Trên-Phải</option>
                          <option value="bottomLeft">Dưới-Trái</option>
                          <option value="bottomRight">Dưới-Phải</option>
                          <option value="center">Giữa</option>
                        </select>
                        <div className="text-[11px] text-[var(--sv-ink-3)] flex items-center gap-1.5">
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

                      <div className="flex items-center gap-2 text-[11px] text-[var(--sv-ink-3)]">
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
                  <label className="block text-[11px] text-[var(--sv-ink-3)] mb-1">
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
                  <div className="flex items-center justify-between mb-1">
                    <label className="block text-[11px] text-[var(--sv-ink-3)]">
                      Thư mục lưu
                    </label>
                    {outputDirCustom && (
                      <button
                        type="button"
                        onClick={() => applyCustomOutputDir("")}
                        className="text-[10px] text-[var(--sv-accent)] hover:text-[var(--sv-accent)] cursor-pointer"
                        title="Quay lại thư mục mặc định theo Cài đặt"
                      >
                        Về mặc định
                      </button>
                    )}
                  </div>
                  <div className="flex gap-1.5">
                    <input
                      type="text"
                      value={outputDir}
                      onChange={(e) => {
                        const val = e.target.value;
                        setOutputDir(val);
                        const cleaned = val.trim().replace(/^["']+|["']+$/g, "").trim();
                        if (cleaned) {
                          setOutputDirCustom(true);
                          writeSavedEditorOutputDir(cleaned);
                        } else {
                          setOutputDirCustom(false);
                          writeSavedEditorOutputDir("");
                        }
                      }}
                      className="flex-1 min-w-0 px-2.5 py-1.5 rounded-lg sv-input text-[11px] font-mono"
                    />
                    <button
                      type="button"
                      onClick={handlePickOutputDir}
                      className="px-2.5 py-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer shrink-0"
                    >
                      Chọn
                    </button>
                  </div>
                </div>

                {!willUseFastCopy && (
                  <>
                    <div>
                      <label className="block text-[11px] text-[var(--sv-ink-3)] mb-1">
                        Chất lượng mã hóa
                      </label>
                      <select
                        value={quality}
                        onChange={(e) =>
                          setQuality(e.target.value as ExportQuality)
                        }
                        className="w-full rounded-lg sv-input text-xs"
                      >
                        <option value="high">Cao (Gần như gốc)</option>
                        <option value="balanced">Cân bằng (Khuyên dùng)</option>
                        <option value="light">Nhẹ (Xuất nhanh, file nhỏ)</option>
                      </select>
                    </div>

                    <div>
                      <label className="block text-[11px] text-[var(--sv-ink-3)] mb-1">
                        Bộ mã hóa (GPU / CPU)
                      </label>
                      <select
                        value={encoder}
                        title={(() => {
                          if (encoder === "cpu") {
                            return "CPU (libx264 — file gọn, tương thích tối đa)";
                          }
                          if (encoder !== "auto") {
                            return (
                              availableEncoders.find((e) => e.id === encoder)?.label ??
                              encoder
                            );
                          }
                          const firstHw = availableEncoders.find((e) => e.hardware);
                          return firstHw
                            ? `Tự động — Ưu tiên ${firstHw.label}`
                            : "Tự động — CPU (libx264)";
                        })()}
                        onChange={(e) => {
                          const next = e.target.value as ExportEncoder;
                          setEncoder(next);
                          writeSavedEditorEncoder(next);
                        }}
                        className="w-full rounded-lg sv-input text-xs"
                      >
                        <option value="auto">
                          {(() => {
                            if (
                              ffmpegAvailable &&
                              loadingEncoders &&
                              availableEncoders.length === 0
                            ) {
                              return "Tự động · Đang kiểm tra GPU...";
                            }
                            const firstHw = availableEncoders.find((e) => e.hardware);
                            return firstHw
                              ? `Tự động · ${firstHw.label}`
                              : "Tự động · CPU (libx264)";
                          })()}
                        </option>
                        {availableEncoders
                          .filter((e) => e.hardware)
                          .map((e) => (
                            <option key={e.id} value={e.id}>
                              {e.label}
                            </option>
                          ))}
                        <option value="cpu">
                          CPU (libx264 — file gọn, tương thích tối đa)
                        </option>
                      </select>
                      <p className="text-[10px] text-[var(--sv-ink-3)] mt-1 leading-snug">
                        {(() => {
                          if (
                            ffmpegAvailable &&
                            loadingEncoders &&
                            availableEncoders.length === 0 &&
                            encoder === "auto"
                          ) {
                            return "Đang kiểm tra bộ mã hóa phần cứng VGA trên máy...";
                          }
                          const hasHw = availableEncoders.some((e) => e.hardware);
                          const effectiveIsGpu =
                            encoder === "amf" ||
                            encoder === "nvenc" ||
                            encoder === "qsv" ||
                            (encoder === "auto" && hasHw);
                          return effectiveIsGpu
                            ? "Dùng phần cứng VGA để xuất nhanh hơn; tự động chuyển về CPU nếu lỗi."
                            : "Chạy nén bằng CPU (file gọn hơn nhưng chậm hơn GPU).";
                        })()}
                      </p>
                    </div>
                  </>
                )}

                <div className="space-y-1.5 pt-1 text-[11px] text-[var(--sv-ink-2)]">
                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={frameAccurate}
                      onChange={(e) => setFrameAccurate(e.target.checked)}
                      className="accent-teal-500"
                    />
                    <span>Cắt chính xác &amp; đồng bộ âm thanh (khuyên dùng)</span>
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
                  {addToLibrary &&
                    outputDirCustom &&
                    saveDir &&
                    !outputDir
                      .trim()
                      .replace(/[\\/]+$/, "")
                      .toLowerCase()
                      .startsWith(
                        saveDir
                          .trim()
                          .replace(/[\\/]+$/, "")
                          .toLowerCase()
                      ) && (
                      <p className="text-[10px] pl-5 leading-snug" style={{ color: "var(--sv-pend)" }}>
                        Thư viện chỉ tự động đồng bộ các video nằm trong thư mục lưu chính ({saveDir}). Thư mục xuất hiện tại nằm ngoài thư mục đó.
                      </p>
                    )}

                  <label className="flex items-center gap-2 cursor-pointer" style={{ color: "var(--sv-pend)" }}>
                    <input
                      type="checkbox"
                      checked={deleteSourcesAfter}
                      onChange={(e) => setDeleteSourcesAfter(e.target.checked)}
                      className="accent-amber-500"
                    />
                    <span>Xóa file gốc sau khi xuất thành công</span>
                  </label>

                  <div className="mt-2 rounded-lg border border-[var(--sv-border)] bg-[var(--sv-bg-well)] px-2.5 py-2 text-[10.5px] leading-snug text-[var(--sv-ink-3)]">
                    {cloudSyncEnabled
                      ? cloudSyncAutoUpload
                        ? "Google Drive đang bật tự động đẩy sau khi xuất xong (vào Cài đặt → Đồng bộ Drive để điều chỉnh)."
                        : "Google Drive đã kết nối ở chế độ thủ công — bạn có thể bấm \"Đẩy lên Drive\" trong Hàng đợi xuất hoặc Thư viện."
                      : "Chưa bật Google Drive Sync — bật trong Cài đặt nếu muốn đẩy video xuất lên Drive."}
                  </div>
                </div>
              </div>
            )}
          </div>

          {/* Pinned Bottom Export Action Bar */}
          <div className="shrink-0 p-3 border-t border-[var(--sv-border)] bg-[var(--sv-bg-well)] space-y-2.5">
            {activeJobsCount > 0 && (
              <button
                type="button"
                onClick={() => setQueueDrawerOpen(true)}
                className="w-full text-left space-y-1.5 rounded-lg bg-[var(--sv-bg-well)] hover:bg-[var(--sv-glass-card)] border border-[var(--sv-border)] p-2 transition-colors cursor-pointer"
              >
                <div className="flex items-center justify-between text-[11px] gap-2">
                  <span className="text-[var(--sv-ink-2)] font-mono truncate">
                    {runningJob
                      ? runningJob.outputFileName
                      : `${queuedJobsCount} video đang chờ`}
                  </span>
                  <span className="font-num tabular-nums text-[var(--sv-accent)] shrink-0">
                    {runningJob
                      ? `${Math.round(runningJob.percent)}%${
                          queuedJobsCount > 0 ? ` (+${queuedJobsCount} chờ)` : ""
                        }`
                      : `${queuedJobsCount} chờ`}
                  </span>
                </div>
                <div className="w-full h-1.5 bg-white/[0.08] rounded-full overflow-hidden">
                  <div
                    className="h-full bg-teal-500 transition-[width] duration-150 sv-progress-shimmer"
                    style={{
                      width: `${
                        runningJob
                          ? Math.min(100, Math.max(2, Math.round(runningJob.percent)))
                          : 10
                      }%`,
                    }}
                  />
                </div>
              </button>
            )}

            <div className="flex items-center justify-between text-[11px] text-[var(--sv-ink-3)]">
              <span className="truncate font-mono">{outputFileName}.mp4</span>
              <button
                type="button"
                onClick={() => setToolTab("export")}
                className="text-[var(--sv-accent)] hover:text-[var(--sv-accent)] shrink-0 ml-2 cursor-pointer"
              >
                Cấu hình xuất
              </button>
            </div>

            <button
              type="button"
              disabled={clips.length === 0 || !ffmpegAvailable || enqueuing}
              onClick={handleExport}
              className="w-full py-2 rounded-lg sv-btn-primary disabled:opacity-50 disabled:shadow-none disabled:bg-[var(--sv-glass-card)] disabled:text-[var(--sv-ink-3)] text-xs font-semibold text-white shadow-[0_1px_10px_rgba(20,184,166,0.22)] transition-colors cursor-pointer disabled:cursor-not-allowed"
            >
              {enqueuing
                ? "Đang thêm vào hàng đợi..."
                : activeJobsCount > 0
                ? "Thêm vào hàng đợi xuất"
                : "Xuất video MP4"}
            </button>
          </div>
        </section>
        )}
      </div>

      {/* 3. BOTTOM FULL-WIDTH NLE TIMELINE DOCK */}
      <section className="h-[192px] xl:h-[240px] shrink-0 rounded-xl sv-card flex flex-col overflow-hidden">
        {/* Timeline Action Toolbar */}
        <div className="min-h-10 shrink-0 px-2.5 py-1.5 border-b border-[var(--sv-border)] bg-[var(--sv-bg-well)] flex items-center justify-between gap-1.5 flex-wrap">
          <div className="flex items-center gap-1.5 flex-wrap">
            <button
              type="button"
              disabled={!activeClip}
              onClick={() => splitAtTime(currentTimeRef.current)}
              title="Tách đôi đoạn tại vị trí con trỏ (S)"
              className="sv-btn h-[28px] px-2.5 text-[11px]"
            >
              <Scissors className="w-3 h-3 text-[var(--sv-pend)]" />
              <span>Cắt tại con trỏ</span>
            </button>

            <button
              type="button"
              disabled={!activeClip || activeSegments.length <= 1}
              onClick={() => deleteSegmentAtIndex(safeSegIdx)}
              title="Xóa đoạn đang chọn (Delete)"
              className="sv-btn sv-btn-danger h-[28px] px-2 text-[11px]"
            >
              <Trash2 className="w-3 h-3" />
              <span>Xóa đoạn</span>
            </button>

            <button
              type="button"
              disabled={!activeClip}
              onClick={() => trimSegmentStartAtTime(safeSegIdx, currentTimeRef.current)}
              title="Đặt điểm bắt đầu đoạn tại con trỏ (bỏ phần trước)"
              className="sv-btn h-[28px] px-2 text-[11px]"
            >
              <ChevronFirst className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
              <span>Đặt Đầu</span>
            </button>

            <button
              type="button"
              disabled={!activeClip}
              onClick={() => trimSegmentEndAtTime(safeSegIdx, currentTimeRef.current)}
              title="Đặt điểm kết thúc đoạn tại con trỏ (bỏ phần sau)"
              className="sv-btn h-[28px] px-2 text-[11px]"
            >
              <span>Đặt Cuối</span>
              <ChevronLast className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
            </button>

            <div className="h-4 w-px bg-white/[0.08] mx-0.5" />

            <button
              type="button"
              disabled={!canUndo}
              onClick={handleUndo}
              title="Hoàn tác (Ctrl+Z)"
              aria-label="Hoàn tác"
              className="p-1.5 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] disabled:opacity-30 text-[var(--sv-ink-2)] cursor-pointer disabled:cursor-not-allowed"
            >
              <Undo2 className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              disabled={!canRedo}
              onClick={handleRedo}
              title="Làm lại (Ctrl+Y)"
              aria-label="Làm lại"
              className="p-1.5 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] disabled:opacity-30 text-[var(--sv-ink-2)] cursor-pointer disabled:cursor-not-allowed"
            >
              <Redo2 className="w-3.5 h-3.5" />
            </button>

            <button
              type="button"
              disabled={!activeClip}
              onClick={handleAddSegment}
              title="Thêm một đoạn mới"
              className="flex items-center gap-1 px-2 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] disabled:opacity-35 text-[11px] text-[var(--sv-ink-2)] cursor-pointer disabled:cursor-not-allowed"
            >
              <Plus className="w-3 h-3" />
              <span>Thêm</span>
            </button>

            <button
              type="button"
              disabled={!activeClip}
              onClick={handleResetSegments}
              title="Đặt lại toàn bộ clip thành 1 đoạn"
              className="p-1.5 rounded-md hover:bg-white/[0.07] disabled:opacity-35 text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] cursor-pointer disabled:cursor-not-allowed"
            >
              <RotateCcw className="w-3.5 h-3.5" />
            </button>

            <div className="h-4 w-px bg-white/[0.08] mx-0.5" />

            <button
              type="button"
              disabled={!activeClip || !ffmpegAvailable}
              onClick={() => setToolTab("smart")}
              title="Mở bảng Lọc cảnh thừa tự động"
              className={`sv-btn h-[28px] px-2.5 text-[11px] ${
                toolTab === "smart" ? "sv-btn-active" : ""
              }`}
            >
              <Sparkles className="w-3 h-3 text-[var(--sv-accent)]" />
              <span>Lọc cảnh thừa</span>
            </button>

            <button
              type="button"
              disabled={!activeClip || !ffmpegAvailable}
              onClick={() => {
                if (activeClip?.analysis) {
                  setStoryboardOpen(true);
                } else {
                  setToolTab("smart");
                }
              }}
              title={
                activeClip?.analysis
                  ? "Mở Lưới cảnh (Storyboard)"
                  : "Quét thông minh trước để mở Lưới cảnh"
              }
              className="sv-btn h-[28px] px-2.5 text-[11px]"
            >
              <Grid className="w-3 h-3 text-[var(--sv-ink-3)]" />
              <span>Lưới cảnh</span>
            </button>

            {markInSecs !== null && markOutSecs !== null && (
              <div className="flex items-center gap-1 px-1.5 py-0.5 rounded-md sv-well text-[10.5px] text-[var(--sv-ink)]">
                <span className="font-num tabular-nums">
                  I-O: {formatTimeSec(Math.min(markInSecs, markOutSecs))}→
                  {formatTimeSec(Math.max(markInSecs, markOutSecs))}
                </span>
                <button
                  type="button"
                  onClick={handleCutOutMarkRange}
                  className="sv-btn sv-btn-danger h-[22px] px-1.5 text-[10.5px]"
                >
                  Cắt bỏ
                </button>
                <button
                  type="button"
                  onClick={handleKeepOnlyMarkRange}
                  className="sv-btn h-[22px] px-1.5 text-[10.5px]"
                >
                  Chỉ giữ
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setMarkInSecs(null);
                    setMarkOutSecs(null);
                  }}
                  title="Xóa đánh dấu (Esc)"
                  className="p-0.5 text-sky-200/80 hover:text-white cursor-pointer"
                >
                  <X className="w-3 h-3" />
                </button>
              </div>
            )}
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <label
              title="Khi phát xem trước, tự động nhảy qua các phần đã bị cắt bỏ"
              className="flex items-center gap-1.5 text-[11px] text-[var(--sv-ink-2)] cursor-pointer px-2 py-1 rounded-md bg-white/[0.03] border border-[var(--sv-border)]"
            >
              <input
                type="checkbox"
                checked={skipDeletedGaps}
                onChange={(e) => setSkipDeletedGaps(e.target.checked)}
                className="accent-teal-500"
              />
              <span>Chỉ phát phần giữ</span>
            </label>

            {/* Timeline Zoom Controls */}
            <div className="flex items-center gap-1 bg-[var(--sv-bg-well)] border border-[var(--sv-border)] rounded-md px-1.5 py-0.5">
              <button
                type="button"
                disabled={!activeClip || timelineZoom <= 1}
                onClick={() =>
                  setTimelineZoom((z) => Math.max(1, Number((z / 1.5).toFixed(1))))
                }
                title="Thu nhỏ timeline"
                aria-label="Thu nhỏ timeline"
                className="p-0.5 text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] disabled:opacity-30 cursor-pointer"
              >
                <ZoomOut className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                disabled={!activeClip}
                onClick={() => setTimelineZoom(1)}
                title="Đặt lại zoom 1x"
                className="text-[10.5px] font-num tabular-nums text-[var(--sv-ink-2)] px-1 cursor-pointer"
              >
                {timelineZoom}x
              </button>
              <button
                type="button"
                disabled={!activeClip || timelineZoom >= 120}
                onClick={() =>
                  setTimelineZoom((z) =>
                    Math.min(120, Number((z * 1.5).toFixed(1)))
                  )
                }
                title="Phóng to timeline (hoặc Ctrl + Cuộn chuột)"
                aria-label="Phóng to timeline"
                className="p-0.5 text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] disabled:opacity-30 cursor-pointer"
              >
                <ZoomIn className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        </div>

        {/* Segment Selector Pills */}
        {activeClip && (
          <div className="h-8 shrink-0 px-3.5 border-b border-white/[0.05] bg-[var(--sv-bg-well)] flex items-center gap-1.5 overflow-x-auto">
            <span className="text-[10.5px] text-[var(--sv-ink-3)] shrink-0 mr-1">
              Chuột phải trên timeline để cắt / xóa đoạn:
            </span>
            {activeSegments.map((seg, i) => (
              <div
                key={i}
                onClick={() => {
                  setActiveSegmentIdx(i);
                  seekTo(seg.startSecs);
                }}
                onContextMenu={(e) => handleTimelineContextMenu(e, i)}
                className={`flex items-center gap-1.5 px-2 py-0.5 rounded text-[10.5px] font-num tabular-nums border cursor-pointer shrink-0 transition-colors ${
                  i === safeSegIdx
                    ? "sv-chip-selected"
                    : "bg-[var(--sv-glass-card)] border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                }`}
              >
                {i === safeSegIdx && (
                  <span className="w-1.5 h-1.5 rounded-full bg-[var(--sv-accent)] shrink-0" />
                )}
                <span>
                  #{i + 1}: {formatTimeSec(seg.startSecs)}→{formatTimeSec(seg.endSecs)}
                </span>
                {activeSegments.length > 1 && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      deleteSegmentAtIndex(i);
                    }}
                    title="Xóa đoạn này"
                    className="text-[var(--sv-ink-3)] hover:text-[var(--sv-rec)] cursor-pointer"
                  >
                    <X className="w-3 h-3" />
                  </button>
                )}
              </div>
            ))}
          </div>
        )}

        {/* Multi-Track Canvas with Scroll & Zoom */}
        <div className="flex-1 min-h-0 flex bg-[var(--sv-bg-well)]">
          {/* Fixed Left Track Labels Column */}
          <div className="w-16 shrink-0 border-r border-[var(--sv-border)] bg-[var(--sv-bg-well)] flex flex-col">
            <div className="h-6 shrink-0 border-b border-[var(--sv-border)] flex items-center justify-center text-[10px] font-mono text-[var(--sv-ink-3)]">
              TC
            </div>
            <div className="flex-1 flex items-center justify-center gap-1 text-[10.5px] font-mono font-semibold text-[var(--sv-accent)] border-b border-[var(--sv-border)]">
              <Film className="w-3 h-3 text-[var(--sv-accent)]" />
              <span>V1</span>
            </div>
            <div className="h-9 flex items-center justify-center gap-1 text-[10.5px] font-mono font-semibold text-[var(--sv-ok)] border-b border-[var(--sv-border)]">
              <Volume2 className="w-3 h-3 text-[var(--sv-ok)]" />
              <span>A1</span>
            </div>
            <div className="h-6 flex items-center justify-center gap-1 text-[10px] font-mono font-semibold text-[var(--sv-ink-3)]">
              <Type className="w-3 h-3 text-[var(--sv-ink-3)]" />
              <span>T1</span>
            </div>
          </div>

          {/* Scrollable Zoomed Track Viewport */}
          <div
            ref={timelineScrollRef}
            onMouseDownCapture={startTimelinePanDrag}
            onAuxClick={(e) => {
              if (e.button === 1) e.preventDefault();
            }}
            className="flex-1 min-w-0 overflow-x-auto overflow-y-hidden relative"
          >
            <div
              ref={timelineTrackRef}
              style={{ width: `${timelineZoom * 100}%`, minWidth: "100%" }}
              onMouseMove={handleTimelineHover}
              onMouseLeave={handleTimelineHoverLeave}
              onContextMenu={(e) => handleTimelineContextMenu(e, null)}
              onMouseDown={(e) => {
                if (e.button !== 0 || !activeClip || !timelineTrackRef.current)
                  return;
                const rect = timelineTrackRef.current.getBoundingClientRect();
                const r = clamp((e.clientX - rect.left) / rect.width, 0, 1);
                seekTo(r * activeClip.durationSecs);
                startTimelineDrag("playhead", safeSegIdx);
              }}
              className="h-full flex flex-col relative sv-timeline-grid cursor-pointer"
            >
              {/* Time Ruler */}
              <div className="h-6 shrink-0 relative border-b border-[var(--sv-border)] bg-[var(--sv-bg-well)] overflow-hidden">
                {activeClip && markInSecs !== null && markOutSecs !== null && (
                  <div
                    style={{
                      left: `${(Math.min(markInSecs, markOutSecs) / Math.max(0.1, activeClip.durationSecs)) * 100}%`,
                      width: `${(Math.abs(markOutSecs - markInSecs) / Math.max(0.1, activeClip.durationSecs)) * 100}%`,
                    }}
                    className="absolute top-0 bottom-0 bg-sky-500/30 border-x border-sky-400 pointer-events-none"
                  />
                )}
                {activeClip && markInSecs !== null && markOutSecs === null && (
                  <div
                    style={{
                      left: `${(markInSecs / Math.max(0.1, activeClip.durationSecs)) * 100}%`,
                    }}
                    className="absolute top-0 bottom-0 w-0.5 bg-sky-400 pointer-events-none"
                  />
                )}
                {rulerTicks.map((tick, idx) => (
                  <div
                    key={idx}
                    style={{ left: `${tick.pct}%` }}
                    className={`absolute top-0 bottom-0 flex items-center text-[9.5px] font-num tabular-nums text-[var(--sv-ink-3)] pointer-events-none ${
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

              {/* Track V1: Video Segments */}
              <div className="relative flex-1 bg-[var(--sv-bg-well)] border-b border-white/[0.05]">
                {/* Smart Cut Dead Region Overlays */}
                {activeClip &&
                  smartCutResult &&
                  smartCutResult.deadRegions.map((reg) => {
                    const safeDur = Math.max(0.1, activeClip.durationSecs);
                    const leftPct = (reg.startSecs / safeDur) * 100;
                    const widthPct = ((reg.endSecs - reg.startSecs) / safeDur) * 100;
                    return (
                      <div
                        key={reg.id}
                        style={{
                          left: `${leftPct}%`,
                          width: `${Math.max(0.35, widthPct)}%`,
                          backgroundImage:
                            "repeating-linear-gradient(45deg, rgba(244,63,94,0.22), rgba(244,63,94,0.22) 4px, rgba(244,63,94,0.06) 4px, rgba(244,63,94,0.06) 8px)",
                        }}
                        title={`Cảnh thừa gợi ý (${reg.reasons
                          .map(formatDeadReasonLabel)
                          .join(", ")}) • ${formatTimeSec(reg.startSecs)}→${formatTimeSec(
                          reg.endSecs
                        )}`}
                        className="absolute top-0 bottom-1.5 pointer-events-none z-[1] border-x border-rose-500/40"
                      />
                    );
                  })}

                {!activeClip ? (
                  <div className="h-full flex items-center justify-center text-[11px] text-zinc-600">
                    Chưa có clip trên track V1
                  </div>
                ) : (
                  activeSegments.map((seg, i) => {
                    const safeDur = Math.max(0.1, activeClip.durationSecs);
                    const leftPct = (seg.startSecs / safeDur) * 100;
                    const widthPct = ((seg.endSecs - seg.startSecs) / safeDur) * 100;
                    const selected = i === safeSegIdx;
                    return (
                      <div
                        key={i}
                        onMouseDown={(e) => {
                          if (e.button !== 0) return;
                          setActiveSegmentIdx(i);
                        }}
                        onContextMenu={(e) => handleTimelineContextMenu(e, i)}
                        style={{
                          left: `${leftPct}%`,
                          width: `${Math.max(0.5, widthPct)}%`,
                          minWidth: "4px",
                        }}
                        className={`absolute top-1.5 bottom-1.5 rounded-md overflow-hidden transition-colors ${
                          selected
                            ? "bg-teal-500/30 border border-teal-400 shadow-[0_0_12px_rgba(20,184,166,0.18)]"
                            : "bg-emerald-500/18 border border-emerald-500/40 hover:bg-emerald-500/25"
                        }`}
                      >
                        <div className="px-3 h-full flex items-center justify-between gap-2 pointer-events-none">
                          <span className="text-[11px] font-medium text-[var(--sv-ink)] truncate">
                            Đoạn {i + 1} • {activeClip.fileName}
                          </span>
                          <span className="text-[10px] font-num tabular-nums text-[var(--sv-accent)]/90 shrink-0">
                            {formatDuration(seg.endSecs - seg.startSecs)}
                          </span>
                        </div>

                        {/* Left Trim Handle */}
                        <div
                          onMouseDown={(e) => {
                            if (e.button !== 0) return;
                            e.stopPropagation();
                            setActiveSegmentIdx(i);
                            startTimelineDrag("start", i);
                          }}
                          title="Kéo chỉnh điểm đầu"
                          className={`absolute left-0 top-0 bottom-0 w-2.5 cursor-ew-resize flex items-center justify-center transition-colors ${
                            selected
                              ? "bg-teal-400 hover:bg-teal-300"
                              : "bg-emerald-400/50 hover:bg-teal-400"
                          }`}
                        >
                          <span className="w-0.5 h-3 bg-zinc-950/70 rounded-full" />
                        </div>

                        {/* Right Trim Handle */}
                        <div
                          onMouseDown={(e) => {
                            if (e.button !== 0) return;
                            e.stopPropagation();
                            setActiveSegmentIdx(i);
                            startTimelineDrag("end", i);
                          }}
                          title="Kéo chỉnh điểm cuối"
                          className={`absolute right-0 top-0 bottom-0 w-2.5 cursor-ew-resize flex items-center justify-center transition-colors ${
                            selected
                              ? "bg-teal-400 hover:bg-teal-300"
                              : "bg-emerald-400/50 hover:bg-teal-400"
                          }`}
                        >
                          <span className="w-0.5 h-3 bg-zinc-950/70 rounded-full" />
                        </div>
                      </div>
                    );
                  })
                )}

                {/* Visual Activity Heatmap Strip */}
                {activeClip?.analysis && (
                  <canvas
                    ref={heatmapCanvasRef}
                    className="absolute left-0 right-0 bottom-0 h-[5px] w-full pointer-events-none z-[15] opacity-90"
                  />
                )}
              </div>

              {/* Track A1: Audio Waveform Lane */}
              <div className="relative h-9 shrink-0 bg-[var(--sv-bg-well)] border-b border-[var(--sv-border)]">
                {activeClip?.analysis?.waveformPeaks?.length ? (
                  <canvas
                    ref={waveformCanvasRef}
                    className="absolute inset-0 w-full h-full pointer-events-none"
                  />
                ) : (
                  activeClip &&
                  activeSegments.map((seg, i) => {
                    const safeDur = Math.max(0.1, activeClip.durationSecs);
                    const leftPct = (seg.startSecs / safeDur) * 100;
                    const widthPct = ((seg.endSecs - seg.startSecs) / safeDur) * 100;
                    const isAudioOff = muted || !activeClip.hasAudio;
                    return (
                      <div
                        key={i}
                        onContextMenu={(e) => handleTimelineContextMenu(e, i)}
                        style={{
                          left: `${leftPct}%`,
                          width: `${Math.max(1.2, widthPct)}%`,
                          background: isAudioOff
                            ? "var(--sv-tag-bg)"
                            : "var(--sv-ok-soft)",
                          borderColor: isAudioOff
                            ? "var(--sv-tag-line)"
                            : "var(--sv-ok-line)",
                        }}
                        className="absolute top-1 bottom-1 rounded px-1 flex items-center gap-[2px] overflow-hidden border"
                      >
                        {isAudioOff ? (
                          <div className="w-full h-px bg-[var(--sv-ink-3)]/50" />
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
                                background: "var(--sv-ok)",
                                opacity: 0.65,
                              }}
                              className="flex-1 min-w-[2px] rounded-full"
                            />
                          ))
                        )}
                      </div>
                    );
                  })
                )}
              </div>

              {/* Track T1: Overlay Lane */}
              <div
                onMouseDown={(e) => e.stopPropagation()}
                onClick={(e) => {
                  e.stopPropagation();
                  setToolTab("overlay");
                }}
                className="relative h-6 shrink-0 bg-[var(--sv-bg-surface)] flex items-center px-2.5 gap-2 cursor-pointer"
              >
                {textActive || logoActive ? (
                  <>
                    {textActive && (
                      <span className="sv-status-chip text-[10px] truncate max-w-[220px]">
                        <Type className="w-2.5 h-2.5 text-[var(--sv-accent)] shrink-0" />
                        <span className="truncate">{textContent}</span>
                      </span>
                    )}
                    {logoActive && logoInfo && (
                      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded sv-plat-tag text-[10px] truncate max-w-[180px]">
                        <ImageIcon className="w-2.5 h-2.5 shrink-0" />
                        <span className="truncate">{logoInfo.fileName}</span>
                      </span>
                    )}
                  </>
                ) : (
                  <span className="text-[10px] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] transition-colors">
                    Track Chữ / Logo — nhấn để thêm watermark
                  </span>
                )}
              </div>

              {/* Hover Cursor Line + Timecode Tooltip */}
              {activeClip && (
                <div
                  ref={hoverLineRef}
                  style={{ opacity: 0 }}
                  className="absolute top-0 bottom-0 w-px bg-[var(--sv-accent)]/60 pointer-events-none z-10 transition-opacity duration-75"
                >
                  <span
                    ref={hoverLabelRef}
                    className="absolute top-0.5 left-1 px-1.5 py-0.5 rounded sv-glass-float text-[9px] font-num tabular-nums text-[var(--sv-ink)] whitespace-nowrap"
                  />
                </div>
              )}

              {/* Live Bookmark Pin Markers (synced from Live Preview / Multi-View) */}
              {activeClip &&
                activeClip.durationSecs > 0 &&
                clipBookmarks.map((bm) => {
                  const pct = Math.max(
                    0,
                    Math.min(100, (bm.offsetSecs / activeClip.durationSecs) * 100)
                  );
                  return (
                    <button
                      key={bm.id}
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        seekTo(bm.offsetSecs, true);
                      }}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        const targetId = bm.id;
                        setClipBookmarks((prev) => prev.filter((x) => x.id !== targetId));
                        api.deleteSessionBookmark(targetId).catch(() => {
                          setClipBookmarks((prev) => [...prev, bm]);
                        });
                      }}
                      title={`${bm.label} (${formatTimeSec(bm.offsetSecs)}) — bấm để nhảy tới • chuột phải để xóa`}
                      aria-label={`Bookmark ${bm.label}`}
                      style={{ left: `${pct}%` }}
                      className="absolute top-0 bottom-0 -translate-x-1/2 w-2 flex flex-col items-center z-20 group cursor-pointer"
                    >
                      <span className="w-2.5 h-2.5 rounded-full bg-amber-400 border border-amber-900 shadow group-hover:scale-125 transition-transform" />
                      <span className="flex-1 w-[1.5px] bg-amber-400/75" />
                    </button>
                  );
                })}

              {/* Smooth DOM-Driven Playhead Line */}
              {activeClip && (
                <div
                  ref={playheadRef}
                  style={{ left: "0%" }}
                  className="absolute top-0 bottom-0 w-[2px] bg-rose-500 shadow-[0_0_8px_rgba(244,63,94,0.8)] pointer-events-none z-20"
                >
                  <div className="-translate-x-[5px] -translate-y-0.5 w-3 h-2.5 bg-rose-500 rounded-b-sm" />
                </div>
              )}
            </div>
          </div>
        </div>
      </section>

      {/* RIGHT-CLICK TIMELINE CONTEXT MENU */}
      {contextMenu && activeClip && (
        <div
          onMouseDown={(e) => e.stopPropagation()}
          style={{ left: contextMenu.x, top: contextMenu.y }}
          className="fixed z-50 w-64 rounded-xl bg-[var(--sv-glass-card)] border border-[var(--sv-border-strong)] shadow-2xl py-1.5 text-xs text-[var(--sv-ink-2)]"
        >
          <div className="px-3 py-1.5 border-b border-[var(--sv-border)] flex items-center justify-between text-[11px] font-num text-[var(--sv-ink-3)]">
            <span>Vị trí: {formatTimeSec(contextMenu.timeSecs)}</span>
            {contextMenu.segIdx !== null && (
              <span className="text-[var(--sv-accent)]">Đoạn #{contextMenu.segIdx + 1}</span>
            )}
          </div>

          <button
            type="button"
            disabled={!ctxCanSplit}
            onClick={() => {
              const t = contextMenu.timeSecs;
              const sIdx = contextMenu.segIdx ?? undefined;
              setContextMenu(null);
              splitAtTime(t, sIdx);
              seekTo(t);
            }}
            className="w-full px-3 py-2 text-left flex items-center gap-2 hover:bg-white/[0.07] disabled:opacity-35 disabled:hover:bg-transparent cursor-pointer disabled:cursor-not-allowed"
          >
            <Scissors className="w-3.5 h-3.5 text-amber-400 shrink-0" />
            <span>Cắt (Tách đoạn) tại đây</span>
          </button>

          {contextMenu.segIdx !== null && (
            <>
              <button
                type="button"
                onClick={() => {
                  const idx = contextMenu.segIdx!;
                  const t = contextMenu.timeSecs;
                  setContextMenu(null);
                  trimSegmentStartAtTime(idx, t);
                  seekTo(t);
                }}
                className="w-full px-3 py-2 text-left flex items-center gap-2 hover:bg-white/[0.07] cursor-pointer"
              >
                <ChevronFirst className="w-3.5 h-3.5 text-[var(--sv-accent)] shrink-0" />
                <span>Cắt bỏ phần trước vị trí này</span>
              </button>

              <button
                type="button"
                onClick={() => {
                  const idx = contextMenu.segIdx!;
                  const t = contextMenu.timeSecs;
                  setContextMenu(null);
                  trimSegmentEndAtTime(idx, t);
                  seekTo(t);
                }}
                className="w-full px-3 py-2 text-left flex items-center gap-2 hover:bg-white/[0.07] cursor-pointer"
              >
                <ChevronLast className="w-3.5 h-3.5 text-[var(--sv-accent)] shrink-0" />
                <span>Cắt bỏ phần sau vị trí này</span>
              </button>
            </>
          )}

          <button
            type="button"
            onClick={() => {
              const t = contextMenu.timeSecs;
              setContextMenu(null);
              seekTo(t);
            }}
            className="w-full px-3 py-2 text-left flex items-center gap-2 hover:bg-white/[0.07] cursor-pointer"
          >
            <Play className="w-3.5 h-3.5 text-[var(--sv-ink-3)] shrink-0" />
            <span>Đưa con trỏ tới vị trí này</span>
          </button>

          {contextMenu.segIdx !== null && (
            <>
              <div className="my-1 border-t border-[var(--sv-border)]" />
              {activeSegments.length > 1 && (
                <button
                  type="button"
                  onClick={() => {
                    const idx = contextMenu.segIdx!;
                    setContextMenu(null);
                    keepOnlySegmentAtIndex(idx);
                  }}
                  className="w-full px-3 py-2 text-left flex items-center gap-2 hover:bg-white/[0.07] cursor-pointer"
                >
                  <CheckCircle2 className="w-3.5 h-3.5 text-[var(--sv-ok)] shrink-0" />
                  <span>Chỉ giữ lại Đoạn #{contextMenu.segIdx + 1}</span>
                </button>
              )}
              <button
                type="button"
                disabled={activeSegments.length <= 1}
                onClick={() => {
                  const idx = contextMenu.segIdx!;
                  setContextMenu(null);
                  deleteSegmentAtIndex(idx);
                }}
                className="w-full px-3 py-2 text-left flex items-center gap-2 text-[var(--sv-rec)] hover:bg-[var(--sv-rec-soft)] disabled:opacity-40 disabled:hover:bg-transparent cursor-pointer disabled:cursor-not-allowed"
              >
                <Trash2 className="w-3.5 h-3.5 shrink-0" />
                <span>
                  {activeSegments.length <= 1
                    ? "Không thể xóa đoạn duy nhất"
                    : `Xóa Đoạn #${contextMenu.segIdx + 1}`}
                </span>
              </button>
            </>
          )}
        </div>
      )}

      <TimelineHoverPreview
        containerRef={hoverPreviewRef}
        thumbRef={hoverThumbRef}
        timeRef={hoverTimeRef}
        badgeRef={hoverBadgeRef}
      />

      {activeClip?.analysis && (
        <StoryboardModal
          open={storyboardOpen}
          clipName={activeClip.fileName}
          analysis={activeClip.analysis}
          deadRegions={smartCutResult?.deadRegions ?? []}
          currentSegments={activeClip.segments}
          previewPort={previewPort}
          onApply={(nextSegs) => {
            updateActiveSegments(() => nextSegs);
            setActiveSegmentIdx(0);
            if (nextSegs[0]) seekTo(nextSegs[0].startSecs);
          }}
          onJumpTo={(secs) => seekTo(secs)}
          onClose={() => setStoryboardOpen(false)}
        />
      )}

      <LibraryPickerModal
        open={libraryPickerOpen}
        recordings={filteredLibraryRecordings}
        previewPort={previewPort}
        search={librarySearch}
        onSearchChange={setLibrarySearch}
        onSelect={async (rec) => {
          setLibraryPickerOpen(false);
          await addMediaPath(rec.filePath, rec.id, false);
        }}
        onClose={() => setLibraryPickerOpen(false)}
      />

      <HotkeyModal
        open={hotkeyModalOpen}
        hotkeys={hotkeys}
        onUpdate={handleUpdateHotkey}
        onReset={handleResetHotkeys}
        onClose={() => setHotkeyModalOpen(false)}
      />

      <ExportQueueDrawer
        open={queueDrawerOpen}
        jobs={exportQueue}
        onClose={() => setQueueDrawerOpen(false)}
        onCancelOrRemove={handleCancelOrRemoveJob}
        onRetry={handleRetryJob}
        onClearFinished={handleClearFinishedJobs}
        onOpenFolder={(filePath) => {
          api.openPathInFolder(filePath).catch((err) => {
            setEditorError(typeof err === "string" ? err : String(err));
          });
        }}
        onGoToLibrary={onGoToLibrary}
        onUploadToDrive={onUploadExportJobToDrive}
        onViewJobLogs={
          onViewJobLogs
            ? (jobId) => {
                setQueueDrawerOpen(false);
                onViewJobLogs(jobId);
              }
            : undefined
        }
      />
    </div>
  );
});
