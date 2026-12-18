import type { ActivityLogEntry, IssueCluster, LogCategory, LogLevel } from "../types";

export interface CategoryMeta {
  id: LogCategory;
  label: string;
  shortLabel: string;
  badgeClass: string;
  dotClass: string;
}

export const LOG_CATEGORIES: CategoryMeta[] = [
  {
    id: "signal",
    label: "Nhận tín hiệu",
    shortLabel: "Tín hiệu",
    badgeClass: "bg-sky-500/12 text-sky-300 border-sky-500/30",
    dotClass: "bg-sky-400",
  },
  {
    id: "recording",
    label: "Ghi hình",
    shortLabel: "Ghi hình",
    badgeClass: "bg-rose-500/12 text-rose-300 border-rose-500/30",
    dotClass: "bg-rose-400",
  },
  {
    id: "finalize",
    label: "Tạo MP4 & Khôi phục",
    shortLabel: "Tạo MP4",
    badgeClass: "bg-amber-500/12 text-amber-300 border-amber-500/30",
    dotClass: "bg-amber-400",
  },
  {
    id: "editor",
    label: "Chỉnh sửa & Xuất",
    shortLabel: "Chỉnh sửa",
    badgeClass: "bg-violet-500/12 text-violet-300 border-violet-500/30",
    dotClass: "bg-violet-400",
  },
  {
    id: "library",
    label: "Thư viện & Bảo trì",
    shortLabel: "Thư viện",
    badgeClass: "bg-emerald-500/12 text-emerald-300 border-emerald-500/30",
    dotClass: "bg-emerald-400",
  },
  {
    id: "system",
    label: "Hệ thống & Công cụ",
    shortLabel: "Hệ thống",
    badgeClass: "bg-teal-500/12 text-teal-300 border-teal-500/30",
    dotClass: "bg-teal-400",
  },
];

export function logCategoryMeta(cat: LogCategory): CategoryMeta {
  return LOG_CATEGORIES.find((c) => c.id === cat) ?? LOG_CATEGORIES[5];
}

export function logLevelMeta(level: LogLevel): {
  label: string;
  short: string;
  badgeClass: string;
  rowBorderClass: string;
} {
  switch (level) {
    case "error":
      return {
        label: "Lỗi",
        short: "ERR",
        badgeClass: "bg-rose-500/15 text-rose-300 border-rose-500/35",
        rowBorderClass: "border-l-2 border-l-rose-500/80",
      };
    case "warn":
      return {
        label: "Cảnh báo",
        short: "WARN",
        badgeClass: "bg-amber-500/15 text-amber-300 border-amber-500/35",
        rowBorderClass: "border-l-2 border-l-amber-400/75",
      };
    case "debug":
      return {
        label: "Debug",
        short: "DBG",
        badgeClass: "bg-zinc-500/15 text-zinc-300 border-zinc-500/30",
        rowBorderClass: "border-l-2 border-l-zinc-600/70",
      };
    default:
      return {
        label: "Thông tin",
        short: "INFO",
        badgeClass: "bg-teal-500/12 text-teal-300 border-teal-500/25",
        rowBorderClass: "border-l-2 border-l-transparent",
      };
  }
}

export function formatLogTimePrecise(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  const ms = String(d.getMilliseconds()).padStart(3, "0");
  return `${hh}:${mm}:${ss}.${ms}`;
}

export function formatLogDurationMs(ms: number | null): string | null {
  if (ms === null || ms === undefined) return null;
  if (ms < 1000) return `${ms}ms`;
  return `${(ms / 1000).toFixed(2)}s`;
}

export function formatEntryMarkdown(entry: ActivityLogEntry): string {
  const cat = logCategoryMeta(entry.category);
  const lvl = logLevelMeta(entry.level);
  const lines: string[] = [
    `### [${lvl.short}] ${cat.label} — \`${entry.stage}\``,
    `- **Thời gian:** \`${entry.ts}\``,
    `- **Tóm tắt:** ${entry.summary}`,
  ];
  if (entry.channelName) {
    lines.push(
      `- **Kênh:** ${entry.channelName}${entry.platform ? ` (${entry.platform})` : ""}`
    );
  }
  if (entry.errorCode) lines.push(`- **Mã lỗi:** \`${entry.errorCode}\``);
  if (entry.exitCode !== null) lines.push(`- **Exit code:** \`${entry.exitCode}\``);
  if (entry.durationMs !== null) lines.push(`- **Thời lượng xử lý:** \`${entry.durationMs}ms\``);
  if (entry.sessionId) lines.push(`- **Session ID:** \`${entry.sessionId}\``);
  if (entry.jobId) lines.push(`- **Job ID:** \`${entry.jobId}\``);
  if (entry.command) lines.push(`- **Lệnh chạy:**\n\`\`\`text\n${entry.command}\n\`\`\``);
  if (entry.details) lines.push(`- **Chi tiết / stderr:**\n\`\`\`text\n${entry.details}\n\`\`\``);
  return lines.join("\n");
}

export function formatIssueClusterMarkdown(cluster: IssueCluster): string {
  const cat = logCategoryMeta(cluster.category);
  return [
    `### Cụm sự cố \`${cluster.errorCode}\` (${cat.label} / \`${cluster.stage}\`)`,
    `- **Số lần (24h):** ${cluster.count}`,
    `- **Gần nhất:** \`${cluster.latestTs}\``,
    `- **Kênh ảnh hưởng:** ${
      cluster.affectedChannels.length > 0
        ? cluster.affectedChannels.join(", ")
        : "Không gắn kênh cụ thể"
    }`,
    `- **Tóm tắt mẫu:** ${cluster.sampleSummary}`,
  ].join("\n");
}
