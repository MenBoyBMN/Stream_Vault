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

export function platformMeta(p: Platform): {
  tag: string;
  label: string;
  badgeClass: string;
} {
  switch (p) {
    case "chaturbate":
      return { tag: "CB", label: "Chaturbate", badgeClass: "bg-amber-500/12 text-amber-300 border-amber-500/25" };
    case "stripchat":
      return { tag: "SC", label: "Stripchat", badgeClass: "bg-rose-500/12 text-rose-300 border-rose-500/25" };
    case "bongaCams":
      return { tag: "BC", label: "BongaCams", badgeClass: "bg-pink-500/12 text-pink-300 border-pink-500/25" };
    case "cam4":
      return { tag: "C4", label: "CAM4", badgeClass: "bg-orange-500/12 text-orange-300 border-orange-500/25" };
    case "camSoda":
      return { tag: "CS", label: "CamSoda", badgeClass: "bg-cyan-500/12 text-cyan-300 border-cyan-500/25" };
    case "youtube":
      return { tag: "YT", label: "YouTube", badgeClass: "bg-red-500/12 text-red-300 border-red-500/25" };
    case "twitch":
      return { tag: "TW", label: "Twitch", badgeClass: "bg-purple-500/12 text-purple-300 border-purple-500/25" };
    case "kick":
      return { tag: "KK", label: "Kick", badgeClass: "bg-lime-500/12 text-lime-300 border-lime-500/25" };
    case "rumble":
      return { tag: "RB", label: "Rumble", badgeClass: "bg-emerald-500/12 text-emerald-300 border-emerald-500/25" };
    case "trovo":
      return { tag: "TV", label: "Trovo", badgeClass: "bg-green-500/12 text-green-300 border-green-500/25" };
    case "vkPlay":
      return { tag: "VK", label: "VK Play", badgeClass: "bg-blue-500/12 text-blue-300 border-blue-500/25" };
    case "tiktok":
      return { tag: "TT", label: "TikTok Live", badgeClass: "bg-fuchsia-500/12 text-fuchsia-300 border-fuchsia-500/25" };
    case "facebook":
      return { tag: "FB", label: "Facebook Live", badgeClass: "bg-blue-500/12 text-blue-300 border-blue-500/25" };
    case "instagram":
      return { tag: "IG", label: "Instagram Live", badgeClass: "bg-pink-500/12 text-pink-300 border-pink-500/25" };
    case "twitter":
      return { tag: "X", label: "X / Twitter", badgeClass: "bg-zinc-400/12 text-zinc-200 border-zinc-400/25" };
    case "bigo":
      return { tag: "BG", label: "Bigo Live", badgeClass: "bg-sky-500/12 text-sky-300 border-sky-500/25" };
    case "bilibili":
      return { tag: "BL", label: "Bilibili Live", badgeClass: "bg-sky-400/12 text-sky-200 border-sky-400/25" };
    case "douyin":
      return { tag: "DY", label: "Douyin Live", badgeClass: "bg-rose-400/12 text-rose-200 border-rose-400/25" };
    case "huya":
      return { tag: "HY", label: "Huya", badgeClass: "bg-amber-400/12 text-amber-200 border-amber-400/25" };
    case "douyu":
      return { tag: "DU", label: "Douyu", badgeClass: "bg-orange-400/12 text-orange-200 border-orange-400/25" };
    case "soop":
      return { tag: "SP", label: "SOOP", badgeClass: "bg-indigo-500/12 text-indigo-300 border-indigo-500/25" };
    case "twitCasting":
      return { tag: "TC", label: "TwitCasting", badgeClass: "bg-blue-400/12 text-blue-200 border-blue-400/25" };
    case "nicoNico":
      return { tag: "NN", label: "NicoNico", badgeClass: "bg-zinc-500/15 text-zinc-200 border-zinc-500/25" };
    case "directStream":
      return { tag: "RAW", label: "Luồng trực tiếp", badgeClass: "bg-teal-500/12 text-teal-300 border-teal-500/25" };
    default:
      return { tag: "WEB", label: "Khác", badgeClass: "bg-zinc-500/15 text-zinc-300 border-zinc-500/25" };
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
        dotClass: "bg-rose-500 animate-pulse shadow-[0_0_8px_rgba(244,63,94,0.8)]",
        pillClass: "bg-rose-500/15 text-rose-300 border-rose-500/35",
        railClass: "bg-rose-500 shadow-[0_0_12px_rgba(244,63,94,0.45)]",
      };
    case "graceWait":
      return {
        label: "Chờ nối lại",
        dotClass: "bg-amber-400 animate-pulse",
        pillClass: "bg-amber-500/15 text-amber-300 border-amber-500/35",
        railClass: "bg-amber-400",
      };
    case "checking":
      return {
        label: "Đang kiểm tra",
        dotClass: "bg-sky-400 animate-ping",
        pillClass: "bg-sky-500/15 text-sky-300 border-sky-500/30",
        railClass: "bg-sky-400",
      };
    case "pendingApproval":
      return {
        label: "Chờ duyệt",
        dotClass: "bg-amber-400 animate-pulse shadow-[0_0_8px_rgba(251,191,36,0.7)]",
        pillClass: "bg-amber-500/20 text-amber-200 border-amber-400/45",
        railClass: "bg-amber-400 shadow-[0_0_12px_rgba(251,191,36,0.4)]",
      };
    case "declinedLive":
      return {
        label: "Đã bỏ qua live",
        dotClass: "bg-zinc-400",
        pillClass: "bg-zinc-800/80 text-zinc-300 border-zinc-700",
        railClass: "bg-zinc-600",
      };
    case "monitoring":
      return {
        label: "Đang theo dõi",
        dotClass: "bg-emerald-400",
        pillClass: "bg-emerald-500/12 text-emerald-300 border-emerald-500/25",
        railClass: "bg-emerald-500/80",
      };
    case "private":
      return {
        label: "Đang Private",
        dotClass: "bg-violet-400 animate-pulse shadow-[0_0_8px_rgba(167,139,250,0.75)]",
        pillClass: "bg-violet-500/15 text-violet-300 border-violet-500/35",
        railClass: "bg-violet-500",
      };
    case "pausedByUser":
      return {
        label: "Đã ngừng",
        dotClass: "bg-zinc-400",
        pillClass: "bg-zinc-800/80 text-zinc-300 border-zinc-700",
        railClass: "bg-zinc-600",
      };
    case "finalizing":
      return {
        label: "Đang xuất MP4",
        dotClass: "bg-indigo-400 animate-pulse",
        pillClass: "bg-indigo-500/15 text-indigo-300 border-indigo-500/30",
        railClass: "bg-indigo-400",
      };
    case "rateLimited":
      return {
        label: "Giới hạn tốc độ",
        dotClass: "bg-orange-400",
        pillClass: "bg-orange-500/15 text-orange-300 border-orange-500/30",
        railClass: "bg-orange-400",
      };
    case "loginRequired":
      return {
        label: "Cần đăng nhập",
        dotClass: "bg-yellow-400",
        pillClass: "bg-yellow-500/15 text-yellow-200 border-yellow-500/30",
        railClass: "bg-yellow-400",
      };
    case "geoBlocked":
      return {
        label: "Chặn vùng",
        dotClass: "bg-violet-400",
        pillClass: "bg-violet-500/15 text-violet-300 border-violet-500/30",
        railClass: "bg-violet-400",
      };
    case "diskFull":
      return {
        label: "Đầy ổ cứng",
        dotClass: "bg-rose-500",
        pillClass: "bg-rose-500/15 text-rose-300 border-rose-500/30",
        railClass: "bg-rose-500",
      };
    case "storageFull":
      return {
        label: "Quá tải dung lượng",
        dotClass: "bg-rose-500",
        pillClass: "bg-rose-500/15 text-rose-300 border-rose-500/30",
        railClass: "bg-rose-500",
      };
    case "error":
      return {
        label: "Lỗi",
        dotClass: "bg-rose-400",
        pillClass: "bg-rose-500/15 text-rose-300 border-rose-500/30",
        railClass: "bg-rose-500",
      };
    default:
      return {
        label: "Đang tắt",
        dotClass: "bg-zinc-500",
        pillClass: "bg-zinc-800/70 text-zinc-400 border-zinc-700/80",
        railClass: "bg-zinc-700",
      };
  }
}
