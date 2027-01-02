import type { ActivityLogEntry, IssueCluster, LogCategory, LogLevel } from "../types";

export interface CategoryMeta {
  id: LogCategory;
  label: string;
  shortLabel: string;
  badgeClass: string;
  dotClass: string;
}

const CALM_BADGE = "sv-status-chip";

export const LOG_CATEGORIES: CategoryMeta[] = [
  {
    id: "signal",
    label: "Nhận tín hiệu",
    shortLabel: "Tín hiệu",
    badgeClass: CALM_BADGE,
    dotClass: "bg-[var(--sv-accent)]",
  },
  {
    id: "recording",
    label: "Ghi hình",
    shortLabel: "Ghi hình",
    badgeClass: CALM_BADGE,
    dotClass: "bg-[var(--sv-rec)]",
  },
  {
    id: "finalize",
    label: "Tạo MP4 & Khôi phục",
    shortLabel: "Tạo MP4",
    badgeClass: CALM_BADGE,
    dotClass: "bg-[var(--sv-pend)]",
  },
  {
    id: "editor",
    label: "Chỉnh sửa & Xuất",
    shortLabel: "Chỉnh sửa",
    badgeClass: CALM_BADGE,
    dotClass: "bg-[var(--sv-ink-2)]",
  },
  {
    id: "library",
    label: "Thư viện & Bảo trì",
    shortLabel: "Thư viện",
    badgeClass: CALM_BADGE,
    dotClass: "bg-[var(--sv-ok)]",
  },
  {
    id: "system",
    label: "Hệ thống & Công cụ",
    shortLabel: "Hệ thống",
    badgeClass: CALM_BADGE,
    dotClass: "bg-[var(--sv-ink-3)]",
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
        badgeClass: "sv-status-chip sv-status-chip-rec",
        rowBorderClass: "border-l-2 border-l-[var(--sv-rec)]",
      };
    case "warn":
      return {
        label: "Cảnh báo",
        short: "WARN",
        badgeClass: "sv-status-chip sv-status-chip-warn",
        rowBorderClass: "border-l-2 border-l-[var(--sv-pend)]",
      };
    case "debug":
      return {
        label: "Debug",
        short: "DBG",
        badgeClass: "sv-status-chip text-[var(--sv-ink-3)]",
        rowBorderClass: "border-l-2 border-l-[var(--sv-border-strong)]",
      };
    default:
      return {
        label: "Thông tin",
        short: "INFO",
        badgeClass: "sv-status-chip",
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
