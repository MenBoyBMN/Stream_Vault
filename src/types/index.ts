export type Platform =
  | "chaturbate"
  | "stripchat"
  | "bongaCams"
  | "cam4"
  | "camSoda"
  | "myFreeCams"
  | "sinParty"
  | "youtube"
  | "twitch"
  | "kick"
  | "tiktok"
  | "facebook"
  | "bigo"
  | "bilibili"
  | "twitCasting"
  | "directStream"
  | "generic";

export type EnginePreference = "auto" | "ytDlp" | "streamlink" | "directFfmpeg";

export type RecordMode = "auto" | "askApproval";

export type ResolutionCap = "best" | "1080p" | "720p" | "480p" | "360p";

export type FolderLayoutPreset =
  | "platformChannel"
  | "channelOnly"
  | "platformChannelYearMonth";

export type ChannelStatus =
  | "idle"
  | "monitoring"
  | "private"
  | "checking"
  | "pendingApproval"
  | "declinedLive"
  | "filteredOut"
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
  supportsInAppLogin?: boolean;
  webviewLoginCaveat?: string | null;
}

export type AuthSessionStatus = "active" | "expired";

export interface PlatformAuthSession {
  status: AuthSessionStatus;
  cookieCount: number;
  updatedAt: string;
  consecutiveAuthFailures: number;
  lastError: string | null;
}

export interface OpenLoginWindowResult {
  platform: Platform;
  loginUrl: string;
  proxyApplied: boolean;
  caveat: string | null;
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
  finalizeProgress?: number | null;
  liveTitle?: string | null;
  liveViewerCount?: number | null;
  liveCategory?: string | null;
  titleIncludeKeywords?: string[];
  titleExcludeKeywords?: string[];
  autoSplitMaxMinutesOverride?: number | null;
  autoSplitMaxMbOverride?: number | null;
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
  isPinned?: boolean;
  streamTitle?: string | null;
  peakViewers?: number | null;
  cloudSyncedAt?: string | null;
  cloudRemotePath?: string | null;
}

export type CloudSyncMode = "disabled" | "rcloneDrive" | "localDriveFolder";
export type CloudSyncTrigger = "editedOnly" | "both" | "rawOnly" | "manualOnly";
export type CloudFolderLayout = "platformChannel" | "channelOnly" | "flat";

export interface CloudSyncSettings {
  mode: CloudSyncMode;
  trigger: CloudSyncTrigger;
  remoteName: string;
  remoteBaseFolder: string;
  localDriveDir: string | null;
  folderLayout: CloudFolderLayout;
  maxConcurrentUploads: number;
  bandwidthLimitMbps: number;
  deleteLocalAfterUpload: boolean;
  localDriveDeleteDelayMins?: number;
  postProcessCommand: string | null;
}

export type CloudUploadJobStatus =
  | "queued"
  | "uploading"
  | "verifying"
  | "done"
  | "failed"
  | "cancelled";

export interface CloudUploadJob {
  jobId: string;
  recordingId: string;
  filePath: string;
  fileName: string;
  channelName: string;
  platform: Platform;
  destinationLabel: string;
  fileSizeBytes: number;
  uploadedBytes: number;
  percent: number;
  speedBps: number;
  status: CloudUploadJobStatus;
  error: string | null;
  createdAt: string;
  finishedAt: string | null;
  deletedLocal: boolean;
}

export interface RcloneAuthStatus {
  rcloneAvailable: boolean;
  rclonePath: string | null;
  rcloneVersion: string | null;
  gdriveConnected: boolean;
  remoteName: string;
  configPath: string;
}

export interface SessionBookmark {
  id: string;
  sessionId: string;
  recordingId: string | null;
  channelId: string;
  offsetSecs: number;
  label: string;
  createdAt: string;
}

export type VodDownloadStatus =
  | "queued"
  | "downloading"
  | "processing"
  | "done"
  | "failed"
  | "cancelled";

export interface VodDownloadJob {
  jobId: string;
  url: string;
  title: string;
  resolutionCap: ResolutionCap;
  status: VodDownloadStatus;
  percent: number;
  speedText: string | null;
  outputPath: string | null;
  recordingId: string | null;
  error: string | null;
  createdAt: string;
}

export interface PendingLocalDelete {
  id: string;
  recordingId: string;
  fileName: string;
  srcPath: string;
  dstPath: string;
  expectedBytes: number;
  createdAt: string;
  deleteAfterUtc: string;
}

export type QuickMergeFaststartMode = "auto" | "always" | "never";

export interface MergeRecordingsRequest {
  recordingIds: string[];
  outputTitle?: string | null;
  deleteSourcesAfterMerge: boolean;
  faststartMode?: QuickMergeFaststartMode;
}

export interface MergeRecordingsResult {
  recording: RecordingEntry;
  deletedSourceCount: number;
}

export type QuickMergeStatus =
  | "idle"
  | "queued"
  | "paused"
  | "running"
  | "verifying"
  | "done"
  | "failed"
  | "cancelled";

export interface QuickMergeJob {
  jobId: string;
  status: QuickMergeStatus;
  percent: number;
  statusText: string;
  outputFileName: string;
  itemCount: number;
  totalDurationSecs: number;
  totalSizeBytes: number;
  faststartMode?: QuickMergeFaststartMode;
  result?: MergeRecordingsResult | null;
  error?: string | null;
  createdAt: string;
  finishedAt?: string | null;
}

export interface QuickMergeQueueSnapshot {
  activeJob: QuickMergeJob | null;
  jobs: QuickMergeJob[];
  queuedCount: number;
  pausedCount: number;
}

export interface EditorProxyProgress {
  filePath: string;
  percent: number;
  encoderUsed: string;
  statusText: string;
}

export interface SystemPerfMetrics {
  cpuPercent: number;
  gpuPercent: number | null;
  diskPercent: number | null;
  saveDiskPercent?: number | null;
  scratchDiskPercent?: number | null;
  saveDriveLabel?: string | null;
  scratchDriveLabel?: string | null;
  netPercent: number;
  netCapMbps?: number | null;
  netRxBps: number;
  netTxBps: number;
  netLinkBps: number;
  ramPercent: number;
  ramUsedBytes: number;
  ramTotalBytes: number;
}

export interface EditorMediaInfo {
  token: string;
  filePath: string;
  fileName: string;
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

export interface TelegramConfig {
  enabled: boolean;
  botToken: string;
  chatId: string;
  interactiveBotEnabled: boolean;
}

export interface DiscordWebhookConfig {
  enabled: boolean;
  webhookUrl: string;
}

export interface CustomWebhookConfig {
  enabled: boolean;
  url: string;
  secretHeaderName: string | null;
  secretHeaderValue: string | null;
}

export interface NotificationEventsConfig {
  liveDetected: boolean;
  recordingStarted: boolean;
  recordingFinished: boolean;
  autoSplitPart: boolean;
  autoPruned: boolean;
  authExpired: boolean;
  storageOrDiskFull: boolean;
  errors: boolean;
}

export interface NotificationPrivacyConfig {
  maskDetails: boolean | null;
  attachSnapshotNormal: boolean;
  attachSnapshotAdult: boolean;
}

export interface NotificationSettings {
  enabled: boolean;
  telegram: TelegramConfig;
  discord: DiscordWebhookConfig;
  customWebhook: CustomWebhookConfig;
  events: NotificationEventsConfig;
  privacy: NotificationPrivacyConfig;
}

export interface AutoPrunePreviewReport {
  eligibleCount: number;
  eligibleBytes: number;
  protectedCount: number;
  protectedBytes: number;
  starredEligibleCount: number;
  currentUsedBytes: number;
  maxBytes: number;
  targetBytes: number;
}

export interface AutoPruneResult {
  deletedCount: number;
  freedBytes: number;
  deletedFiles: string[];
  eligibleRemainingCount: number;
  protectedBytes: number;
}

export interface AppSettings {
  saveDir: string;
  scratchDir?: string | null;
  scratchMinFreeGb?: number;
  proxyMaxCacheGb?: number;
  maxConcurrentFinalizes?: number;
  internetSpeedMbps?: number;
  minDurationSkipSplitAndRecovery?: boolean;
  defaultResolution: ResolutionCap;
  pollIntervalSecs: number;
  gracePeriodSecs: number;
  minRecordingDurationSecs?: number;
  maxConcurrentRecordings: number;
  minFreeDiskGb: number;
  maxFolderSizeGb: number;
  folderLayoutPreset?: FolderLayoutPreset;
  filenameTemplate?: string;
  autoSplitMaxMinutes?: number;
  autoSplitMaxMb?: number;
  autoPruneEnabled?: boolean;
  autoPruneTargetPercent?: number;
  autoPruneMaxAgeDays?: number;
  notifications?: NotificationSettings;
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
  autoUpdateTools: boolean;
  autoSelfHealEnabled?: boolean;
  lastToolsUpdateCheckAt: string | null;
  cloudSync?: CloudSyncSettings;
  bossKeyEnabled?: boolean;
  bossKeyShortcut?: string;
  appPinEnabled?: boolean;
  pinIdleLockMinutes?: number;
  pinLockOnBossKey?: boolean;
  ffmpegPathOverride: string | null;
  ytdlpPathOverride: string | null;
  streamlinkPathOverride: string | null;
  globalProxyUrl: string | null;
  adultProxyUrl: string | null;
  forceIpv4: boolean;
  useSystemProxy: boolean;
  autoCookieOnDemand: boolean;
  globalCookiesPath: string | null;
  globalCookiesFromBrowser: string | null;
  platformAuthSessions: Partial<Record<Platform, PlatformAuthSession>>;
  platforms: Record<Platform, PlatformConfig>;
}

export type ToolAutoUpdatePhase =
  | "idle"
  | "checking"
  | "updatingYtdlp"
  | "updatingFfmpeg"
  | "deferredBusy"
  | "error";

export interface ToolAutoUpdateStatus {
  phase: ToolAutoUpdatePhase;
  message: string | null;
  lastCheckedAt: string | null;
  lastUpdatedAt: string | null;
  ytdlpLatestVersion: string | null;
  ffmpegLatestVersion: string | null;
}

export interface EngineStatus {
  ffmpegAvailable: boolean;
  ffmpegPath: string | null;
  ffmpegVersion: string | null;
  ffmpegShortVersion?: string | null;
  ffmpegManaged?: boolean;
  ffprobeAvailable?: boolean;
  ytdlpAvailable: boolean;
  ytdlpPath: string | null;
  ytdlpVersion: string | null;
  ytdlpManaged?: boolean;
  streamlinkAvailable: boolean;
  streamlinkPath: string | null;
  streamlinkVersion: string | null;
  diskFreeBytes: number;
  diskTotalBytes: number;
  scratchDiskFreeBytes?: number;
  scratchDiskTotalBytes?: number;
  scratchDirActive?: boolean;
  saveDirUsedBytes: number;
  toolAutoUpdate?: ToolAutoUpdateStatus;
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
  activeCloudUploads?: boolean;
  activeVodDownloads?: boolean;
}

export type JunkCategoryId =
  | "proxies"
  | "editorJobs"
  | "brokenSessions"
  | "orphanedAssets"
  | "analysisCache";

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
  analysisCache?: boolean;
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
  isStarred?: boolean | null;
  titleIncludeKeywords?: string[];
  titleExcludeKeywords?: string[];
  autoSplitMaxMinutesOverride?: number | null;
  autoSplitMaxMbOverride?: number | null;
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
  latestLevel?: LogLevel;
  count: number;
  latestTs: string;
  latestEntryId: number;
  sampleSummary: string;
  affectedChannels: string[];
  sampleChannelId?: string | null;
  samplePlatform?: string | null;
  sampleDetails?: string | null;
  sampleSessionId: string | null;
  sampleJobId: string | null;
}

export type HealthCheckStatus = "ok" | "warn" | "error";

export interface HealthCheckItem {
  id: string;
  title: string;
  status: HealthCheckStatus;
  summary: string;
  detail: string | null;
  fixActionId: string | null;
  fixLabel: string | null;
  settingsCategory: string | null;
  affectedPlatform: string | null;
  affectedChannelId: string | null;
}

export interface SystemHealthReport {
  checkedAt: string;
  overallStatus: HealthCheckStatus;
  items: HealthCheckItem[];
  orphanedSessionCount: number;
  issueChannelCount: number;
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
  activeCloudUploads?: boolean;
  activeVodDownloads?: boolean;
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
