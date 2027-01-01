import { useState } from "react";
import { Bell, Eye, EyeOff, Send, Shield, Webhook } from "lucide-react";
import { api } from "../../lib/api";
import { formatError } from "../../lib/format";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import type {
  AppSettings,
  NotificationEventsConfig,
  NotificationSettings,
} from "../../types";

export const DEFAULT_NOTIFICATION_SETTINGS: NotificationSettings = {
  enabled: false,
  telegram: {
    enabled: false,
    botToken: "",
    chatId: "",
    interactiveBotEnabled: true,
  },
  discord: {
    enabled: false,
    webhookUrl: "",
  },
  customWebhook: {
    enabled: false,
    url: "",
    secretHeaderName: null,
    secretHeaderValue: null,
  },
  events: {
    liveDetected: true,
    recordingStarted: true,
    recordingFinished: true,
    autoSplitPart: false,
    autoPruned: true,
    authExpired: true,
    storageOrDiskFull: true,
    errors: true,
  },
  privacy: {
    maskDetails: null,
    attachSnapshotNormal: true,
    attachSnapshotAdult: false,
  },
};

const EVENT_ITEMS: {
  key: keyof NotificationEventsConfig;
  label: string;
  desc: string;
}[] = [
  {
    key: "liveDetected",
    label: "Phát hiện live chờ duyệt",
    desc: "Gửi nút Ghi / Bỏ qua trên Telegram",
  },
  {
    key: "recordingStarted",
    label: "Bắt đầu ghi hình",
    desc: "Gửi nút Dừng ghi từ xa",
  },
  {
    key: "recordingFinished",
    label: "Hoàn tất đóng gói MP4",
    desc: "Kèm thời lượng & dung lượng",
  },
  {
    key: "autoSplitPart",
    label: "Tự động chia file (Auto-Split)",
    desc: "Báo khi cắt xong mỗi Part",
  },
  {
    key: "autoPruned",
    label: "Xoay vòng đĩa (Auto-Prune)",
    desc: "Báo số file & GB đã giải phóng",
  },
  {
    key: "authExpired",
    label: "Hết hạn phiên đăng nhập",
    desc: "Nhắc đăng nhập lại cookie",
  },
  {
    key: "storageOrDiskFull",
    label: "Đầy ổ đĩa / chạm hạn mức",
    desc: "Cảnh báo khẩn khi hết chỗ lưu",
  },
  {
    key: "errors",
    label: "Lỗi ghi hình nghiêm trọng",
    desc: "Báo lỗi FFmpeg / CDN",
  },
];

interface NotificationSettingsSectionProps {
  draft: AppSettings;
  onUpdateDraft: (updater: (prev: AppSettings) => AppSettings) => void;
}

export function NotificationSettingsSection({
  draft,
  onUpdateDraft,
}: NotificationSettingsSectionProps) {
  const notif: NotificationSettings =
    draft.notifications ?? DEFAULT_NOTIFICATION_SETTINGS;

  const [showTgToken, setShowTgToken] = useState(false);
  const [showDiscordUrl, setShowDiscordUrl] = useState(false);
  const [showWebhookSecret, setShowWebhookSecret] = useState(false);
  const [testingTarget, setTestingTarget] = useState<
    "telegram" | "discord" | "customWebhook" | null
  >(null);
  const [feedback, setFeedback] = useState<{
    type: "ok" | "err";
    target: string;
    text: string;
  } | null>(null);

  const patchNotif = (
    updater: (cur: NotificationSettings) => NotificationSettings
  ) => {
    onUpdateDraft((prev) => ({
      ...prev,
      notifications: updater(
        prev.notifications ?? DEFAULT_NOTIFICATION_SETTINGS
      ),
    }));
  };

  const handleTest = async (
    target: "telegram" | "discord" | "customWebhook"
  ) => {
    setTestingTarget(target);
    setFeedback(null);
    try {
      const msg = await api.testNotificationChannel(target, notif);
      const targetEnabled = notif[target].enabled;
      const reminder =
        !notif.enabled || !targetEnabled
          ? " (Lưu ý: nhớ bật công tắc 'Bật thông báo từ xa' và công tắc kênh tương ứng để nhận thông báo tự động.)"
          : "";
      setFeedback({ type: "ok", target, text: `${msg}${reminder}` });
    } catch (err) {
      setFeedback({ type: "err", target, text: formatError(err) });
    } finally {
      setTestingTarget(null);
    }
  };

  const maskSelectValue =
    notif.privacy.maskDetails === null
      ? "sync"
      : notif.privacy.maskDetails
      ? "always"
      : "never";
  const effectiveMasked = notif.privacy.maskDetails ?? draft.alertMaskDetails;

  return (
    <div className="space-y-4">
      <div className="pb-3 border-b border-[var(--sv-border)]">
        <h1 className="text-[19px] font-bold tracking-tight text-[var(--sv-ink)]">
          Thông báo từ xa & Bot 2 chiều
        </h1>
        <p className="text-xs text-[var(--sv-ink-3)] mt-1">
          Nhận cảnh báo tức thời qua Telegram, Discord hoặc Webhook riêng. Vẫn hoạt động khi bật Ghost Mode nếu bạn chủ động bật mục này.
        </p>
      </div>

      {/* Master toggle + Privacy */}
      <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
        <div className="p-4 flex items-center justify-between gap-4">
          <div className="flex items-start gap-3 min-w-0 flex-1">
            <div className="w-8 h-8 rounded-[10px] sv-well flex items-center justify-center shrink-0 text-[var(--sv-accent)]">
              <Bell className="w-4 h-4" />
            </div>
            <div className="min-w-0 flex-1">
              <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                Bật thông báo từ xa
              </div>
              <div className="text-xs text-[var(--sv-ink-3)] mt-0.5 leading-relaxed">
                Mọi token/URL webhook được tự động che (redacted) trong nhật ký hoạt động.
              </div>
            </div>
          </div>
          <ToggleSwitch
            checked={notif.enabled}
            onChange={(checked) =>
              patchNotif((c) => ({ ...c, enabled: checked }))
            }
            ariaLabel="Bật thông báo từ xa"
          />
        </div>

        <div className="p-4 space-y-3">
          <div className="flex items-center gap-2 text-[12px] font-semibold text-[var(--sv-ink)]">
            <Shield className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
            <span>Quy tắc riêng tư khi gửi ra ngoài</span>
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
            <label className="space-y-1 sm:col-span-2 block">
              <span className="text-[11px] font-medium text-[var(--sv-ink-2)] block">
                Che tên kênh & nền tảng
              </span>
              <select
                aria-label="Che tên kênh khi gửi thông báo"
                title={`Theo ẩn chi tiết (${draft.alertMaskDetails ? "Đang bật" : "Đang tắt"})`}
                value={maskSelectValue}
                onChange={(e) => {
                  const v = e.target.value;
                  patchNotif((c) => ({
                    ...c,
                    privacy: {
                      ...c.privacy,
                      maskDetails: v === "sync" ? null : v === "always",
                    },
                  }));
                }}
                className="w-full rounded-lg sv-input text-xs"
              >
                <option value="sync">
                  Theo ẩn chi tiết (
                  {draft.alertMaskDetails ? "Đang bật" : "Đang tắt"})
                </option>
                <option value="always">Luôn che tên</option>
                <option value="never">Không che tên</option>
              </select>
            </label>

            <div className="rounded-[10px] sv-well px-3 py-2 flex items-center justify-between gap-2">
              <div className="min-w-0">
                <div className="text-[11.5px] font-medium text-[var(--sv-ink)]">
                  Ảnh xem trước (kênh phổ thông)
                </div>
                <div className="text-[10.5px] text-[var(--sv-ink-3)]">
                  Mặc định bật · Ảnh live / thumbnail MP4 / avatar
                </div>
              </div>
              <ToggleSwitch
                checked={notif.privacy.attachSnapshotNormal}
                onChange={(checked) =>
                  patchNotif((c) => ({
                    ...c,
                    privacy: { ...c.privacy, attachSnapshotNormal: checked },
                  }))
                }
                ariaLabel="Đính kèm ảnh snapshot kênh phổ thông"
              />
            </div>

            <div className="rounded-[10px] sv-well px-3 py-2 flex items-center justify-between gap-2">
              <div className="min-w-0">
                <div className="text-[11.5px] font-medium text-[var(--sv-ink)]">
                  Ảnh xem trước (kênh nhạy cảm)
                </div>
                <div className="text-[10.5px] text-[var(--sv-ink-3)]">
                  Mặc định tắt · Chỉ gửi kèm hình khi tắt Che tên
                </div>
              </div>
              <ToggleSwitch
                checked={notif.privacy.attachSnapshotAdult}
                onChange={(checked) =>
                  patchNotif((c) => ({
                    ...c,
                    privacy: { ...c.privacy, attachSnapshotAdult: checked },
                  }))
                }
                ariaLabel="Đính kèm ảnh snapshot kênh nhạy cảm"
              />
            </div>

            {effectiveMasked && (
              <div
                role="note"
                className="sm:col-span-2 rounded-[10px] bg-amber-500/10 border border-amber-500/30 px-3 py-2 text-[11px] text-[var(--sv-pend)] leading-relaxed"
              >
                Đang bật chế độ <strong>Che tên kênh</strong> — ứng dụng sẽ tự động ẩn ảnh xem trước cho tất cả kênh. Đổi mục trên thành <strong>&ldquo;Không che tên&rdquo;</strong> nếu muốn gửi kèm hình.
              </div>
            )}
          </div>
        </div>
      </div>

      {/* Events matrix */}
      <div className="rounded-[14px] sv-card p-4 space-y-2.5">
        <div className="text-[12.5px] font-semibold text-[var(--sv-ink)]">
          Sự kiện gửi thông báo
        </div>
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
          {EVENT_ITEMS.map((item) => (
            <label
              key={item.key}
              className="rounded-[10px] sv-well p-2.5 flex items-start gap-2.5 cursor-pointer text-xs"
            >
              <input
                type="checkbox"
                checked={notif.events[item.key]}
                onChange={(e) =>
                  patchNotif((c) => ({
                    ...c,
                    events: { ...c.events, [item.key]: e.target.checked },
                  }))
                }
                className="mt-0.5 accent-[var(--sv-accent)]"
              />
              <div className="min-w-0">
                <div className="font-medium text-[var(--sv-ink)]">
                  {item.label}
                </div>
                <div className="text-[10.5px] text-[var(--sv-ink-3)]">
                  {item.desc}
                </div>
              </div>
            </label>
          ))}
        </div>
      </div>

      {/* Telegram Bot 2-way */}
      <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
        <div className="p-4 flex items-center justify-between gap-4">
          <div>
            <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
              Telegram Bot (hỗ trợ điều khiển 2 chiều)
            </div>
            <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
              Tạo bot qua <span className="font-mono">@BotFather</span> và lấy Chat ID qua <span className="font-mono">@userinfobot</span>. Lệnh hỗ trợ: <span className="font-mono">/status</span>, <span className="font-mono">/pause</span>, <span className="font-mono">/resume</span>.
            </div>
          </div>
          <ToggleSwitch
            checked={notif.telegram.enabled}
            onChange={(checked) =>
              patchNotif((c) => ({
                ...c,
                telegram: { ...c.telegram, enabled: checked },
              }))
            }
            ariaLabel="Bật Telegram Bot"
          />
        </div>

        <div className="p-4 space-y-3">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <label className="space-y-1">
              <span className="text-[11px] font-medium text-[var(--sv-ink-2)]">
                Bot Token
              </span>
              <div className="relative">
                <input
                  type={showTgToken ? "text" : "password"}
                  aria-label="Telegram Bot Token"
                  value={notif.telegram.botToken}
                  onChange={(e) =>
                    patchNotif((c) => ({
                      ...c,
                      telegram: { ...c.telegram, botToken: e.target.value },
                    }))
                  }
                  placeholder="123456789:ABCdef..."
                  className="w-full pl-2.5 pr-8 py-1.5 rounded-lg sv-input text-xs font-mono"
                />
                <button
                  type="button"
                  onClick={() => setShowTgToken((v) => !v)}
                  aria-label="Hiện/ẩn Bot Token"
                  className="absolute right-2 top-1/2 -translate-y-1/2 text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
                >
                  {showTgToken ? (
                    <EyeOff className="w-3.5 h-3.5" />
                  ) : (
                    <Eye className="w-3.5 h-3.5" />
                  )}
                </button>
              </div>
            </label>

            <label className="space-y-1">
              <span className="text-[11px] font-medium text-[var(--sv-ink-2)]">
                Chat ID (chỉ chấp nhận lệnh từ ID này)
              </span>
              <input
                type="text"
                aria-label="Telegram Chat ID"
                value={notif.telegram.chatId}
                onChange={(e) =>
                  patchNotif((c) => ({
                    ...c,
                    telegram: { ...c.telegram, chatId: e.target.value },
                  }))
                }
                placeholder="VD: 123456789"
                className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-mono"
              />
            </label>
          </div>

          <div className="flex items-center justify-between gap-3 flex-wrap">
            <label className="inline-flex items-center gap-2 text-xs text-[var(--sv-ink-2)] cursor-pointer">
              <input
                type="checkbox"
                checked={notif.telegram.interactiveBotEnabled}
                onChange={(e) =>
                  patchNotif((c) => ({
                    ...c,
                    telegram: {
                      ...c.telegram,
                      interactiveBotEnabled: e.target.checked,
                    },
                  }))
                }
                className="accent-[var(--sv-accent)]"
              />
              <span>Bật nút bấm Ghi / Bỏ qua / Dừng & lệnh từ xa (Long Polling)</span>
            </label>
            <button
              type="button"
              disabled={testingTarget !== null}
              onClick={() => void handleTest("telegram")}
              className="sv-btn h-[28px] px-3 text-[11.5px]"
            >
              <Send className="w-3 h-3" />
              <span>
                {testingTarget === "telegram" ? "Đang gửi..." : "Gửi thử Telegram"}
              </span>
            </button>
          </div>

          {feedback?.target === "telegram" && (
            <div
              className={`rounded-lg px-3 py-2 text-[11px] border ${
                feedback.type === "ok"
                  ? "bg-emerald-500/10 border-emerald-500/25 text-[var(--sv-ok)]"
                  : "bg-rose-500/10 border-rose-500/25 text-[var(--sv-rec)]"
              }`}
            >
              {feedback.text}
            </div>
          )}
        </div>
      </div>

      {/* Discord Webhook */}
      <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
        <div className="p-4 flex items-center justify-between gap-4">
          <div>
            <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
              Discord Webhook
            </div>
            <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
              Gửi embed đẹp có màu theo sự kiện vào kênh Discord riêng của bạn.
            </div>
          </div>
          <ToggleSwitch
            checked={notif.discord.enabled}
            onChange={(checked) =>
              patchNotif((c) => ({
                ...c,
                discord: { ...c.discord, enabled: checked },
              }))
            }
            ariaLabel="Bật Discord Webhook"
          />
        </div>
        <div className="p-4 space-y-2.5">
          <div className="flex items-center gap-2 flex-wrap">
            <div className="relative flex-1 min-w-[220px]">
              <input
                type={showDiscordUrl ? "text" : "password"}
                aria-label="Discord Webhook URL"
                value={notif.discord.webhookUrl}
                onChange={(e) =>
                  patchNotif((c) => ({
                    ...c,
                    discord: { ...c.discord, webhookUrl: e.target.value },
                  }))
                }
                placeholder="https://discord.com/api/webhooks/..."
                className="w-full pl-2.5 pr-8 py-1.5 rounded-lg sv-input text-xs font-mono"
              />
              <button
                type="button"
                onClick={() => setShowDiscordUrl((v) => !v)}
                aria-label="Hiện/ẩn Discord Webhook URL"
                className="absolute right-2 top-1/2 -translate-y-1/2 text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
              >
                {showDiscordUrl ? (
                  <EyeOff className="w-3.5 h-3.5" />
                ) : (
                  <Eye className="w-3.5 h-3.5" />
                )}
              </button>
            </div>
            <button
              type="button"
              disabled={testingTarget !== null}
              onClick={() => void handleTest("discord")}
              className="sv-btn h-[30px] px-3 text-[11.5px]"
            >
              <Send className="w-3 h-3" />
              <span>
                {testingTarget === "discord" ? "Đang gửi..." : "Gửi thử Discord"}
              </span>
            </button>
          </div>
          {feedback?.target === "discord" && (
            <div
              className={`rounded-lg px-3 py-2 text-[11px] border ${
                feedback.type === "ok"
                  ? "bg-emerald-500/10 border-emerald-500/25 text-[var(--sv-ok)]"
                  : "bg-rose-500/10 border-rose-500/25 text-[var(--sv-rec)]"
              }`}
            >
              {feedback.text}
            </div>
          )}
        </div>
      </div>

      {/* Custom JSON Webhook */}
      <div className="rounded-[14px] sv-card overflow-hidden divide-y divide-[var(--sv-border)]">
        <div className="p-4 flex items-center justify-between gap-4">
          <div className="flex items-start gap-2.5">
            <Webhook className="w-4 h-4 text-[var(--sv-accent)] mt-0.5 shrink-0" />
            <div>
              <div className="text-[13px] font-semibold text-[var(--sv-ink)]">
                Custom JSON Webhook (n8n / script)
              </div>
              <div className="text-xs text-[var(--sv-ink-3)] mt-0.5">
                Gửi HTTP POST JSON chuẩn hóa cho hệ thống tự động hóa bên ngoài.
              </div>
            </div>
          </div>
          <ToggleSwitch
            checked={notif.customWebhook.enabled}
            onChange={(checked) =>
              patchNotif((c) => ({
                ...c,
                customWebhook: { ...c.customWebhook, enabled: checked },
              }))
            }
            ariaLabel="Bật Custom JSON Webhook"
          />
        </div>
        <div className="p-4 space-y-2.5">
          <input
            type="text"
            aria-label="Custom Webhook URL"
            value={notif.customWebhook.url}
            onChange={(e) =>
              patchNotif((c) => ({
                ...c,
                customWebhook: { ...c.customWebhook, url: e.target.value },
              }))
            }
            placeholder="https://n8n.yourdomain.com/webhook/streamvault"
            className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-mono"
          />
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <input
              type="text"
              aria-label="Tên Secret Header"
              value={notif.customWebhook.secretHeaderName ?? ""}
              onChange={(e) =>
                patchNotif((c) => ({
                  ...c,
                  customWebhook: {
                    ...c.customWebhook,
                    secretHeaderName: e.target.value || null,
                  },
                }))
              }
              placeholder="Header tùy chọn (vd: X-StreamVault-Secret)"
              className="w-full px-2.5 py-1.5 rounded-lg sv-input text-xs font-mono"
            />
            <div className="relative">
              <input
                type={showWebhookSecret ? "text" : "password"}
                aria-label="Giá trị Secret Header"
                value={notif.customWebhook.secretHeaderValue ?? ""}
                onChange={(e) =>
                  patchNotif((c) => ({
                    ...c,
                    customWebhook: {
                      ...c.customWebhook,
                      secretHeaderValue: e.target.value || null,
                    },
                  }))
                }
                placeholder="Giá trị bí mật"
                className="w-full pl-2.5 pr-8 py-1.5 rounded-lg sv-input text-xs font-mono"
              />
              <button
                type="button"
                onClick={() => setShowWebhookSecret((v) => !v)}
                aria-label="Hiện/ẩn Giá trị Secret Header"
                className="absolute right-2 top-1/2 -translate-y-1/2 text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
              >
                {showWebhookSecret ? (
                  <EyeOff className="w-3.5 h-3.5" />
                ) : (
                  <Eye className="w-3.5 h-3.5" />
                )}
              </button>
            </div>
          </div>
          <div className="flex justify-end">
            <button
              type="button"
              disabled={testingTarget !== null}
              onClick={() => void handleTest("customWebhook")}
              className="sv-btn h-[28px] px-3 text-[11.5px]"
            >
              <Send className="w-3 h-3" />
              <span>
                {testingTarget === "customWebhook"
                  ? "Đang gửi..."
                  : "Gửi thử Webhook"}
              </span>
            </button>
          </div>
          {feedback?.target === "customWebhook" && (
            <div
              className={`rounded-lg px-3 py-2 text-[11px] border ${
                feedback.type === "ok"
                  ? "bg-emerald-500/10 border-emerald-500/25 text-[var(--sv-ok)]"
                  : "bg-rose-500/10 border-rose-500/25 text-[var(--sv-rec)]"
              }`}
            >
              {feedback.text}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
