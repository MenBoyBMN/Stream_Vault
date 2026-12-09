import type { ChannelStatus, EnginePreference, Platform } from "../types";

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

export function platformMeta(p: Platform): {
  tag: string;
  label: string;
  badgeClass: string;
} {
  switch (p) {
    case "chaturbate":
      return { tag: "CB", label: "Chaturbate", badgeClass: "bg-amber-500/15 text-amber-300 border-amber-500/30" };
    case "stripchat":
      return { tag: "SC", label: "Stripchat", badgeClass: "bg-rose-500/15 text-rose-300 border-rose-500/30" };
    case "bongaCams":
      return { tag: "BC", label: "BongaCams", badgeClass: "bg-pink-500/15 text-pink-300 border-pink-500/30" };
    case "cam4":
      return { tag: "C4", label: "CAM4", badgeClass: "bg-orange-500/15 text-orange-300 border-orange-500/30" };
    case "camSoda":
      return { tag: "CS", label: "CamSoda", badgeClass: "bg-cyan-500/15 text-cyan-300 border-cyan-500/30" };
    case "youtube":
      return { tag: "YT", label: "YouTube", badgeClass: "bg-red-500/15 text-red-300 border-red-500/30" };
    case "twitch":
      return { tag: "TW", label: "Twitch", badgeClass: "bg-purple-500/15 text-purple-300 border-purple-500/30" };
    case "kick":
      return { tag: "KK", label: "Kick", badgeClass: "bg-lime-500/15 text-lime-300 border-lime-500/30" };
    case "rumble":
      return { tag: "RB", label: "Rumble", badgeClass: "bg-emerald-500/15 text-emerald-300 border-emerald-500/30" };
    case "trovo":
      return { tag: "TV", label: "Trovo", badgeClass: "bg-green-500/15 text-green-300 border-green-500/30" };
    case "vkPlay":
      return { tag: "VK", label: "VK Play", badgeClass: "bg-blue-500/15 text-blue-300 border-blue-500/30" };
    case "tiktok":
      return { tag: "TT", label: "TikTok Live", badgeClass: "bg-fuchsia-500/15 text-fuchsia-300 border-fuchsia-500/30" };
    case "facebook":
      return { tag: "FB", label: "Facebook Live", badgeClass: "bg-blue-500/15 text-blue-300 border-blue-500/30" };
    case "instagram":
      return { tag: "IG", label: "Instagram Live", badgeClass: "bg-pink-500/15 text-pink-300 border-pink-500/30" };
    case "twitter":
      return { tag: "X", label: "X / Twitter", badgeClass: "bg-slate-400/15 text-slate-200 border-slate-400/30" };
    case "bigo":
      return { tag: "BG", label: "Bigo Live", badgeClass: "bg-sky-500/15 text-sky-300 border-sky-500/30" };
    case "bilibili":
      return { tag: "BL", label: "Bilibili Live", badgeClass: "bg-sky-400/15 text-sky-200 border-sky-400/30" };
    case "douyin":
      return { tag: "DY", label: "Douyin Live", badgeClass: "bg-rose-400/15 text-rose-200 border-rose-400/30" };
    case "huya":
      return { tag: "HY", label: "Huya", badgeClass: "bg-amber-400/15 text-amber-200 border-amber-400/30" };
    case "douyu":
      return { tag: "DU", label: "Douyu", badgeClass: "bg-orange-400/15 text-orange-200 border-orange-400/30" };
    case "soop":
      return { tag: "SP", label: "SOOP", badgeClass: "bg-indigo-500/15 text-indigo-300 border-indigo-500/30" };
    case "twitCasting":
      return { tag: "TC", label: "TwitCasting", badgeClass: "bg-blue-400/15 text-blue-200 border-blue-400/30" };
    case "nicoNico":
      return { tag: "NN", label: "NicoNico", badgeClass: "bg-zinc-500/15 text-zinc-200 border-zinc-500/30" };
    case "directStream":
      return { tag: "RAW", label: "Luồng trực tiếp", badgeClass: "bg-teal-500/15 text-teal-300 border-teal-500/30" };
    default:
      return { tag: "WEB", label: "Khác", badgeClass: "bg-slate-500/15 text-slate-300 border-slate-500/30" };
  }
}

export function statusMeta(status: ChannelStatus): {
  label: string;
  dotClass: string;
  pillClass: string;
} {
  switch (status) {
    case "recording":
      return {
        label: "Đang quay",
        dotClass: "bg-red-500 animate-pulse",
        pillClass: "bg-red-500/15 text-red-300 border-red-500/30",
      };
    case "graceWait":
      return {
        label: "Chờ nối lại",
        dotClass: "bg-amber-400 animate-pulse",
        pillClass: "bg-amber-500/15 text-amber-300 border-amber-500/30",
      };
    case "checking":
      return {
        label: "Đang kiểm tra",
        dotClass: "bg-sky-400 animate-ping",
        pillClass: "bg-sky-500/15 text-sky-300 border-sky-500/30",
      };
    case "monitoring":
      return {
        label: "Đang theo dõi",
        dotClass: "bg-emerald-400",
        pillClass: "bg-emerald-500/15 text-emerald-300 border-emerald-500/30",
      };
    case "pausedByUser":
      return {
        label: "Đã ngừng",
        dotClass: "bg-slate-400",
        pillClass: "bg-slate-700/60 text-slate-300 border-slate-600",
      };
    case "finalizing":
      return {
        label: "Đang xuất MP4",
        dotClass: "bg-indigo-400 animate-pulse",
        pillClass: "bg-indigo-500/15 text-indigo-300 border-indigo-500/30",
      };
    case "rateLimited":
      return {
        label: "Giới hạn tốc độ",
        dotClass: "bg-orange-400",
        pillClass: "bg-orange-500/15 text-orange-300 border-orange-500/30",
      };
    case "loginRequired":
      return {
        label: "Cần đăng nhập",
        dotClass: "bg-yellow-400",
        pillClass: "bg-yellow-500/15 text-yellow-200 border-yellow-500/30",
      };
    case "geoBlocked":
      return {
        label: "Chặn vùng",
        dotClass: "bg-violet-400",
        pillClass: "bg-violet-500/15 text-violet-200 border-violet-500/30",
      };
    case "diskFull":
      return {
        label: "Đầy ổ cứng",
        dotClass: "bg-rose-500",
        pillClass: "bg-rose-500/15 text-rose-300 border-rose-500/30",
      };
    case "error":
      return {
        label: "Lỗi",
        dotClass: "bg-rose-400",
        pillClass: "bg-rose-500/15 text-rose-300 border-rose-500/30",
      };
    default:
      return {
        label: "Đang tắt",
        dotClass: "bg-slate-500",
        pillClass: "bg-slate-800 text-slate-400 border-slate-700",
      };
  }
}
