export type Platform =
  | "chaturbate"
  | "stripchat"
  | "bongaCams"
  | "cam4"
  | "camSoda"
  | "youtube"
  | "twitch"
  | "kick"
  | "rumble"
  | "trovo"
  | "vkPlay"
  | "tiktok"
  | "facebook"
  | "instagram"
  | "twitter"
  | "bigo"
  | "bilibili"
  | "douyin"
  | "huya"
  | "douyu"
  | "soop"
  | "twitCasting"
  | "nicoNico"
  | "directStream"
  | "generic";

export type EnginePreference = "auto" | "ytDlp" | "streamlink" | "directFfmpeg";

export type RecordMode = "auto" | "askApproval";

export type ResolutionCap = "best" | "1080p" | "720p" | "480p" | "360p";

export type ChannelStatus =
  | "idle"
  | "monitoring"
  | "private"
  | "checking"
  | "pendingApproval"
  | "declinedLive"
  | "recording"
  | "graceWait"
  | "pausedByUser"
  | "finalizing"
  | "rateLimited"
  | "loginRequired"
  | "geoBlocked"
  | "diskFull"
  | "storageFull"
  | "error";

export interface PlatformSpec {
  id: Platform;
  label: string;
  shortTag: string;
  category: string;
  defaultImpersonate: boolean;
  minPollSecs: number;
  supportsStreamlink: boolean;
  urlExample: string;
}

export interface Channel {
  id: string;
  url: string;
  platform: Platform;
  streamerSlug: string;
  displayName: string;
  enabled: boolean;
  resolutionOverride: ResolutionCap | null;
  engineOverride: EnginePreference | null;
  recordModeOverride: RecordMode | null;
  status: ChannelStatus;
  statusDetail: string | null;
  activeSessionId: string | null;
  currentPart: number;
  recordingStartedAt: string | null;
  liveDetectedAt: string | null;
  recordedBytes: number;
  recordedDurationSecs: number;
  resolvedResolution: string | null;
  graceUntil: string | null;
  lastCheckedAt: string | null;
  createdAt: string;
  avatarImages: string[];
  screenshotEnabledOverride: boolean | null;
  screenshotIntervalOverride: number | null;
  lastScreenshotAt: string | null;
  isStarred: boolean;
  lastLiveAt: string | null;
}

export interface RecordingEntry {
  id: string;
  channelId: string;
  channelName: string;
  platform: Platform;
  streamerSlug: string;
  filePath: string;
  fileName: string;
  partNumber: number;
  durationSecs: number;
  fileSizeBytes: number;
  resolution: string | null;
  startedAt: string;
  endedAt: string;
  isEdited: boolean;
  isExternal: boolean;
}

export interface EditorMediaInfo {
  token: string;
  filePath: string;
  fileName: string;
  durationSecs: number;
  width: number;
  height: number;
  fps: number;
  hasAudio: boolean;
  vcodec: string | null;
  acodec: string | null;
  audioSampleRate: number | null;
  audioChannels: number | null;
  fileSizeBytes: number;
}

export interface EditorImageInfo {
  token: string;
  filePath: string;
  fileName: string;
}

export interface EditorProxyInfo {
  token: string;
  filePath: string;
}

export interface SpriteSheetInfo {
  fileName: string;
  cols: number;
  rows: number;
  thumbWidth: number;
  thumbHeight: number;
  frameCount: number;
}

export interface VideoAnalysisResult {
  schemaVersion: number;
  cacheKey: string;
  filePath: string;
  durationSecs: number;
  sampleIntervalSecs: number;
  sampleCount: number;
  motionScores: number[];
  sceneChangeScores: number[];
  freezeFlags: boolean[];
  audioDb: number[];
  waveformPeaks: number[];
  personScores: number[] | null;
  sprites: SpriteSheetInfo[];
  hasAudio: boolean;
  fromCache: boolean;
  analyzedAt: string;
}

export interface EditorAnalysisProgress {
  filePath: string;
  cacheKey: string;
  percent: number;
  stage: string;
  statusText: string;
}

export type SmartCutPresetId = "safe" | "balanced" | "aggressive";

export type DeadReason = "freeze" | "lowMotion" | "silence" | "noPerson";

export interface SmartCutOptions {
  cutFreeze: boolean;
  cutLowMotion: boolean;
  cutSilence: boolean;
  silenceRequiresLowMotion: boolean;
  lowMotionThreshold: number;
  silenceDbThreshold: number;
  minDeadSecs: number;
  paddingSecs: number;
  minKeepGapSecs: number;
}

export interface DeadRegion {
  id: string;
  startSecs: number;
  endSecs: number;
  reasons: DeadReason[];
  avgMotion: number;
  avgAudioDb: number;
}

export interface StoryboardBlock {
  id: string;
  startSecs: number;
  endSecs: number;
  durationSecs: number;
  selectedToKeep: boolean;
  autoDeadReasons: DeadReason[];
  sampleIndices: number[];
  repSampleIdx: number;
  avgMotion: number;
  avgAudioDb: number;
}

export interface TrimSegment {
  startSecs: number;
  endSecs: number;
}

export interface EditorClipInput {
  filePath: string;
  recordingId: string | null;
  segments: TrimSegment[];
}

export interface CropConfig {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type OverlayPosition =
  | "topLeft"
  | "topRight"
  | "bottomLeft"
  | "bottomRight"
  | "center";

export interface TextOverlayConfig {
  enabled: boolean;
  text: string;
  position: OverlayPosition;
  fontSize: number;
  color: string;
  opacity: number;
}

export interface LogoOverlayConfig {
  enabled: boolean;
  imagePath: string;
  position: OverlayPosition;
  widthPercent: number;
  opacity: number;
}

export type ExportQuality = "high" | "balanced" | "light";

export type ExportEncoder = "auto" | "amf" | "nvenc" | "qsv" | "cpu";

export interface AvailableVideoEncoder {
  id: ExportEncoder;
  label: string;
  codec: string;
  hardware: boolean;
}

export interface EditorExportRequest {
  clips: EditorClipInput[];
  crop: CropConfig | null;
  rotateDeg: number;
  flipH: boolean;
  flipV: boolean;
  speed: number;
  volume: number;
  muted: boolean;
  textOverlay: TextOverlayConfig | null;
  logoOverlay: LogoOverlayConfig | null;
  frameAccurate: boolean;
  quality: ExportQuality;
  encoder?: ExportEncoder;
  outputDir: string | null;
  outputFileName: string;
  addToLibrary: boolean;
  deleteSourcesAfter: boolean;
}

export interface EditorExportProgress {
  jobId: string;
  percent: number;
  statusText: string;
  mode: "fastCopy" | "reencode" | string;
}

export interface EditorExportResult {
  outputPath: string;
  fileName: string;
  durationSecs: number;
  fileSizeBytes: number;
  resolution: string | null;
  usedFastCopy: boolean;
  encoderUsed?: string;
  recording: RecordingEntry | null;
  deletedSources: number;
}

export type EditorExportJobStatus =
  | "queued"
  | "running"
  | "completed"
  | "failed"
  | "cancelled";

export interface EditorExportQueueJob {
  id: string;
  outputFileName: string;
  outputDir: string;
  clipCount: number;
  segmentCount: number;
  frameAccurate: boolean;
  quality: ExportQuality;
  encoder: ExportEncoder;
  deleteSourcesAfter: boolean;
  status: EditorExportJobStatus;
  percent: number;
  statusText: string;
  mode: "fastCopy" | "reencode" | string;
  createdAt: string;
  startedAt: string | null;
  finishedAt: string | null;
  result: EditorExportResult | null;
  error: string | null;
  sourcePaths: string[];
}

export interface PlatformConfig {
  cookiesPath: string | null;
  cookiesFromBrowser: string | null;
  proxyUrl: string | null;
  impersonateBrowser: boolean;
}

export interface AppSettings {
  saveDir: string;
  defaultResolution: ResolutionCap;
  pollIntervalSecs: number;
  gracePeriodSecs: number;
  maxConcurrentRecordings: number;
  minFreeDiskGb: number;
  maxFolderSizeGb: number;
  minimizeToTray: boolean;
  discreetMode: boolean;
  ghostMode: boolean;
  autoStart: boolean;
  globalMonitoringPaused: boolean;
  defaultRecordMode: RecordMode;
  alertMaskDetails: boolean;
  alertSoundEnabled: boolean;
  liveScreenshotEnabled: boolean;
  liveScreenshotIntervalSecs: number;
  autoCleanupJunk: boolean;
  autoCheckUpdates: boolean;
  skippedUpdateVersion: string | null;
  ffmpegPathOverride: string | null;
  ytdlpPathOverride: string | null;
  streamlinkPathOverride: string | null;
  globalProxyUrl: string | null;
  adultProxyUrl: string | null;
  forceIpv4: boolean;
  useSystemProxy: boolean;
  platforms: Record<Platform, PlatformConfig>;
}

export interface EngineStatus {
  ffmpegAvailable: boolean;
  ffmpegPath: string | null;
  ffmpegVersion: string | null;
  ffprobeAvailable?: boolean;
  ytdlpAvailable: boolean;
  ytdlpPath: string | null;
  ytdlpVersion: string | null;
  streamlinkAvailable: boolean;
  streamlinkPath: string | null;
  streamlinkVersion: string | null;
  diskFreeBytes: number;
  diskTotalBytes: number;
  saveDirUsedBytes: number;
}

export type SiteDiagnosticStatus =
  | "ok"
  | "dnsBlocked"
  | "sniOrTimeout"
  | "proxyError"
  | "httpError";

export interface SiteDiagnosticResult {
  platform: Platform;
  label: string;
  url: string;
  status: SiteDiagnosticStatus;
  httpStatus: number | null;
  latencyMs: number;
  detail: string;
}

export interface NetworkDiagnosticReport {
  checkedAt: string;
  effectiveProxy: string | null;
  systemProxy: string | null;
  forceIpv4: boolean;
  summary: string;
  results: SiteDiagnosticResult[];
}

export interface BulkAddResult {
  added: Channel[];
  skipped: string[];
}

export interface RefreshAllResult {
  queued: number;
  skipped: number;
}

export interface AppStateSnapshot {
  channels: Channel[];
  settings: AppSettings;
  previewPort: number;
  engineStatus: EngineStatus;
}

export interface ActiveWorkStatus {
  activeRecordings: number;
  activeEditorExport: boolean;
}

export type JunkCategoryId =
  | "proxies"
  | "editorJobs"
  | "brokenSessions"
  | "orphanedAssets";

export interface JunkCategoryReport {
  id: JunkCategoryId;
  label: string;
  description: string;
  fileCount: number;
  totalBytes: number;
}

export interface JunkScanReport {
  scannedAt: string;
  categories: JunkCategoryReport[];
  totalBytes: number;
  totalFiles: number;
  activeRecordingsSkipped: number;
  activeExportSkipped: boolean;
}

export interface CleanJunkRequest {
  proxies: boolean;
  editorJobs: boolean;
  brokenSessions: boolean;
  orphanedAssets: boolean;
}

export interface CleanJunkResult {
  cleanedAt: string;
  removedFiles: number;
  removedDirs: number;
  freedBytes: number;
  removedProxyPaths: string[];
  remaining: JunkScanReport;
}

export interface SharedChannelAvatar {
  ext: string;
  dataBase64: string;
}

export interface SharedChannelGroup {
  name: string;
  collapsed: boolean;
  channelUrls: string[];
}

export interface ImportPreviewItem {
  index: number;
  rawUrl: string;
  normalizedUrl: string | null;
  platform: Platform | null;
  streamerSlug: string | null;
  displayName: string;
  enabled: boolean;
  resolutionOverride: ResolutionCap | null;
  engineOverride: EnginePreference | null;
  recordModeOverride: RecordMode | null;
  screenshotEnabledOverride: boolean | null;
  screenshotIntervalOverride: number | null;
  avatarsCount: number;
  avatars: SharedChannelAvatar[];
  groupName: string | null;
  isDuplicate: boolean;
  existingChannelName: string | null;
  valid: boolean;
  error: string | null;
}

export interface ChannelImportPreview {
  totalCount: number;
  newCount: number;
  duplicateCount: number;
  invalidCount: number;
  items: ImportPreviewItem[];
  groups: SharedChannelGroup[];
}

export interface ChannelGroup {
  id: string;
  name: string;
  collapsed: boolean;
  channelIds: string[];
}

export interface ChannelImportResult {
  addedCount: number;
  updatedCount: number;
  skippedCount: number;
  groupsAddedCount: number;
  groupsUpdatedCount: number;
  errors: string[];
}

export type LogLevel = "debug" | "info" | "warn" | "error";

export type LogCategory =
  | "signal"
  | "recording"
  | "finalize"
  | "editor"
  | "library"
  | "system";

export interface ActivityLogEntry {
  id: number;
  ts: string;
  level: LogLevel;
  category: LogCategory;
  stage: string;
  summary: string;
  channelId: string | null;
  channelName: string | null;
  platform: string | null;
  sessionId: string | null;
  jobId: string | null;
  errorCode: string | null;
  exitCode: number | null;
  durationMs: number | null;
  command: string | null;
  details: string | null;
}

export interface ActivityLogQuery {
  category?: LogCategory;
  levels?: LogLevel[];
  channelId?: string;
  sessionId?: string;
  jobId?: string;
  errorCode?: string;
  search?: string;
  limit?: number;
  beforeId?: number;
  sinceTs?: string;
}

export interface ActivityLogPage {
  entries: ActivityLogEntry[];
  totalMatched: number;
  hasMore: boolean;
  debugMode: boolean;
}

export interface CategoryCounts {
  category: LogCategory;
  total: number;
  errors: number;
  warns: number;
}

export interface IssueCluster {
  category: LogCategory;
  stage: string;
  errorCode: string;
  count: number;
  latestTs: string;
  latestEntryId: number;
  sampleSummary: string;
  affectedChannels: string[];
  sampleSessionId: string | null;
  sampleJobId: string | null;
}

export interface ActivityLogSummary {
  totalEntries: number;
  errorCount24h: number;
  warnCount24h: number;
  latestErrorId: number;
  debugMode: boolean;
  categoryCounts: CategoryCounts[];
  issueClusters: IssueCluster[];
  activeRecordings: number;
  finalizingSessions: number;
  pendingApprovals: number;
  activeExportJobs: number;
  globalMonitoringPaused: boolean;
}

export type ExportLogFormat = "markdown" | "json" | "text";

export type ExportLogScope = "filtered" | "all";

export interface ExportActivityLogsRequest {
  filePath: string;
  format: ExportLogFormat;
  scope: ExportLogScope;
  filter?: ActivityLogQuery;
  maskIdentity: boolean;
}

export interface ExportActivityLogsResult {
  filePath: string;
  exportedCount: number;
  fileSizeBytes: number;
}

export interface ActivityLogNavigationTarget {
  category?: LogCategory | "all";
  channelId?: string | null;
  sessionId?: string | null;
  jobId?: string | null;
  level?: LogLevel | "all";
  seq: number;
}

export type NoteTag = "idea" | "bugfix" | "channel" | "general";

export interface QuickNote {
  id: string;
  title: string;
  content: string;
  tag: NoteTag;
  pinned: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface SaveQuickNoteRequest {
  id?: string | null;
  title: string;
  content: string;
  tag: NoteTag;
  pinned: boolean;
}

export interface BulkDeleteChannelsResult {
  deletedCount: number;
  errors: string[];
}

export interface BulkDeleteRecordingsResult {
  deletedCount: number;
  freedBytes: number;
  errors: string[];
}

export type InstallKind = "nsis" | "portable" | "devBuild";

export interface UninstallItem {
  id: string;
  label: string;
  path: string;
  totalBytes: number;
  exists: boolean;
  kind: string;
}

export interface UninstallActiveBlocker {
  activeRecordings: number;
  finalizingSessions: number;
  startingRecordings: number;
  activeEditorExport: boolean;
  activeAnalysis: boolean;
}

export interface UninstallPreviewReport {
  installKind: InstallKind;
  currentExePath: string;
  uninstallerPath: string | null;
  removeItems: UninstallItem[];
  keepItems: UninstallItem[];
  totalRemoveBytes: number;
  blockers: UninstallActiveBlocker;
  canProceed: boolean;
  blockerMessage: string | null;
  channelCount: number;
  videoDirsChecked: string[];
}

export interface UninstallLaunchResult {
  installKind: InstallKind;
  scheduled: boolean;
  message: string;
}
