import type { ChannelStatus, EnginePreference, Platform, RecordMode } from "../types";

export function formatError(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error && err.message) return err.message;
  try {
    return String(err);
  } catch {
    return "Đã xảy ra lỗi không xác định.";
  }
}

export function formatDuration(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  const hrs = Math.floor(s / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const secs = s % 60;
  const pad = (n: number) => n.toString().padStart(2, "0");
  if (hrs > 0) {
    return `${pad(hrs)}:${pad(mins)}:${pad(secs)}`;
  }
  return `${pad(mins)}:${pad(secs)}`;
}

export function formatCompactCount(count: number): string {
  if (!Number.isFinite(count) || count < 0) return "0";
  if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
  if (count >= 1_000) return `${(count / 1_000).toFixed(1).replace(/\.0$/, "")}K`;
  return String(Math.floor(count));
}

export function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return `${val >= 100 || idx === 0 ? val.toFixed(0) : val.toFixed(2)} ${units[idx]}`;
}

export function formatDateTime(iso: string | null): string {
  if (!iso) return "—";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "—";
  return d.toLocaleString("vi-VN", {
    day: "2-digit",
    month: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export function engineLabel(eng: EnginePreference | null): string {
  switch (eng) {
    case "ytDlp":
      return "yt-dlp";
    case "streamlink":
      return "Streamlink";
    case "directFfmpeg":
      return "Direct FFmpeg";
    default:
      return "Tự động";
  }
}

export function recordModeLabel(
  mode: RecordMode | null,
  defaultMode: RecordMode
): string {
  const effective = mode ?? defaultMode;
  return effective === "askApproval" ? "Hỏi duyệt" : "Tự quay";
}

// Strict Studio Discipline: all 24+ platforms share a unified monochrome badge token.
const MONO_BADGE = "sv-plat-tag";

export function platformMeta(p: Platform): {
  tag: string;
  label: string;
  badgeClass: string;
} {
  switch (p) {
    case "chaturbate":
      return { tag: "CB", label: "Chaturbate", badgeClass: MONO_BADGE };
    case "stripchat":
      return { tag: "SC", label: "Stripchat", badgeClass: MONO_BADGE };
    case "bongaCams":
      return { tag: "BC", label: "BongaCams", badgeClass: MONO_BADGE };
    case "cam4":
      return { tag: "C4", label: "CAM4", badgeClass: MONO_BADGE };
    case "camSoda":
      return { tag: "CS", label: "CamSoda", badgeClass: MONO_BADGE };
    case "myFreeCams":
      return { tag: "MFC", label: "MyFreeCams", badgeClass: MONO_BADGE };
    case "sinParty":
      return { tag: "SP", label: "SinParty", badgeClass: MONO_BADGE };
    case "youtube":
      return { tag: "YT", label: "YouTube", badgeClass: MONO_BADGE };
    case "twitch":
      return { tag: "TW", label: "Twitch", badgeClass: MONO_BADGE };
    case "kick":
      return { tag: "KK", label: "Kick", badgeClass: MONO_BADGE };
    case "tiktok":
      return { tag: "TT", label: "TikTok Live", badgeClass: MONO_BADGE };
    case "facebook":
      return { tag: "FB", label: "Facebook Live", badgeClass: MONO_BADGE };
    case "bigo":
      return { tag: "BG", label: "Bigo Live", badgeClass: MONO_BADGE };
    case "bilibili":
      return { tag: "BL", label: "Bilibili Live", badgeClass: MONO_BADGE };
    case "twitCasting":
      return { tag: "TC", label: "TwitCasting", badgeClass: MONO_BADGE };
    case "directStream":
      return { tag: "RAW", label: "Luồng trực tiếp", badgeClass: MONO_BADGE };
    default:
      return { tag: "WEB", label: "Khác", badgeClass: MONO_BADGE };
  }
}

export function statusMeta(status: ChannelStatus): {
  label: string;
  dotClass: string;
  pillClass: string;
  railClass: string;
} {
  switch (status) {
    case "recording":
      return {
        label: "Đang quay",
        dotClass: "sv-rec-halo",
        pillClass:
          "bg-[var(--sv-rec-soft)] text-[var(--sv-rec)] border-[var(--sv-rec-line)]",
        railClass: "bg-[var(--sv-rec)]",
      };
    case "graceWait":
      return {
        label: "Chờ nối lại",
        dotClass: "bg-[var(--sv-pend)] animate-pulse",
        pillClass:
          "bg-[var(--sv-pend-soft)] text-[var(--sv-pend)] border-[var(--sv-pend-line)]",
        railClass: "bg-[var(--sv-pend)]",
      };
    case "checking":
      return {
        label: "Đang kiểm tra",
        dotClass: "bg-[var(--sv-accent)] animate-pulse",
        pillClass:
          "bg-[var(--sv-accent-soft)] text-[var(--sv-accent)] border-[var(--sv-accent-line)]",
        railClass: "bg-[var(--sv-accent)]",
      };
    case "pendingApproval":
      return {
        label: "Chờ duyệt",
        dotClass: "bg-[var(--sv-pend)] animate-pulse",
        pillClass:
          "bg-[var(--sv-pend-soft)] text-[var(--sv-pend)] border-[var(--sv-pend-line)]",
        railClass: "bg-[var(--sv-pend)]",
      };
    case "declinedLive":
      return {
        label: "Đã bỏ qua live",
        dotClass: "bg-[var(--sv-ink-3)]",
        pillClass: "sv-plat-tag",
        railClass: "bg-[var(--sv-border-strong)]",
      };
    case "filteredOut":
      return {
        label: "Lọc tiêu đề",
        dotClass: "bg-indigo-400",
        pillClass:
          "bg-indigo-500/15 text-indigo-300 border-indigo-500/30",
        railClass: "bg-indigo-400/70",
      };
    case "monitoring":
      return {
        label: "Đang theo dõi",
        dotClass: "bg-[var(--sv-ok)]",
        pillClass:
          "bg-[var(--sv-ok-soft)] text-[var(--sv-ok)] border-[var(--sv-ok-line)]",
        railClass: "bg-[var(--sv-ok)]",
      };
    case "private":
      return {
        label: "Đang Private",
        dotClass: "bg-[var(--sv-pend)] animate-pulse",
        pillClass:
          "bg-[var(--sv-pend-soft)] text-[var(--sv-pend)] border-[var(--sv-pend-line)]",
        railClass: "bg-[var(--sv-pend)]",
      };
    case "pausedByUser":
      return {
        label: "Đã ngừng",
        dotClass: "bg-[var(--sv-ink-3)] opacity-60",
        pillClass: "sv-plat-tag",
        railClass: "bg-[var(--sv-border-strong)]",
      };
    case "finalizing":
      return {
        label: "Đang xuất MP4",
        dotClass: "bg-[var(--sv-accent)] animate-pulse",
        pillClass:
          "bg-[var(--sv-accent-soft)] text-[var(--sv-accent)] border-[var(--sv-accent-line)]",
        railClass: "bg-[var(--sv-accent)]",
      };
    case "rateLimited":
      return {
        label: "Giới hạn tốc độ",
        dotClass: "bg-[var(--sv-pend)]",
        pillClass:
          "bg-[var(--sv-pend-soft)] text-[var(--sv-pend)] border-[var(--sv-pend-line)]",
        railClass: "bg-[var(--sv-pend)]",
      };
    case "loginRequired":
      return {
        label: "Cần đăng nhập",
        dotClass: "bg-[var(--sv-pend)]",
        pillClass:
          "bg-[var(--sv-pend-soft)] text-[var(--sv-pend)] border-[var(--sv-pend-line)]",
        railClass: "bg-[var(--sv-pend)]",
      };
    case "geoBlocked":
      return {
        label: "Chặn vùng",
        dotClass: "bg-[var(--sv-pend)]",
        pillClass:
          "bg-[var(--sv-pend-soft)] text-[var(--sv-pend)] border-[var(--sv-pend-line)]",
        railClass: "bg-[var(--sv-pend)]",
      };
    case "diskFull":
      return {
        label: "Đầy ổ cứng",
        dotClass: "bg-[var(--sv-rec)]",
        pillClass:
          "bg-[var(--sv-rec-soft)] text-[var(--sv-rec)] border-[var(--sv-rec-line)]",
        railClass: "bg-[var(--sv-rec)]",
      };
    case "storageFull":
      return {
        label: "Quá tải dung lượng",
        dotClass: "bg-[var(--sv-rec)]",
        pillClass:
          "bg-[var(--sv-rec-soft)] text-[var(--sv-rec)] border-[var(--sv-rec-line)]",
        railClass: "bg-[var(--sv-rec)]",
      };
    case "error":
      return {
        label: "Lỗi",
        dotClass: "bg-[var(--sv-rec)]",
        pillClass:
          "bg-[var(--sv-rec-soft)] text-[var(--sv-rec)] border-[var(--sv-rec-line)]",
        railClass: "bg-[var(--sv-rec)]",
      };
    default:
      return {
        label: "Đang tắt",
        dotClass: "bg-[var(--sv-ink-3)] opacity-50",
        pillClass: "sv-plat-tag",
        railClass: "bg-[var(--sv-border-strong)]",
      };
  }
}
