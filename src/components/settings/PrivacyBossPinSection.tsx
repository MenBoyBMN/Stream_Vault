import { useEffect, useState } from "react";
import { KeyRound, Loader2, Lock, ShieldCheck, Unlock } from "lucide-react";
import { api } from "../../lib/api";
import { formatError } from "../../lib/format";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import type { AppSettings } from "../../types";

interface PrivacyBossPinSectionProps {
  settings: AppSettings;
  onSettingsUpdated: (updated: AppSettings) => void;
  onLockNow?: () => void;
}

const SHORTCUT_PRESETS = [
  "Ctrl+Shift+H",
  "Ctrl+Alt+H",
  "Ctrl+Shift+B",
  "Alt+Shift+S",
];

export function PrivacyBossPinSection({
  settings,
  onSettingsUpdated,
  onLockNow,
}: PrivacyBossPinSectionProps) {
  const [bossEnabled, setBossEnabled] = useState(
    settings.bossKeyEnabled ?? true
  );
  const [bossShortcut, setBossShortcut] = useState(
    settings.bossKeyShortcut ?? "Ctrl+Shift+H"
  );
  const [savingBoss, setSavingBoss] = useState(false);

  const [currentPin, setCurrentPin] = useState("");
  const [newPin, setNewPin] = useState("");
  const [idleMinutes, setIdleMinutes] = useState(
    settings.pinIdleLockMinutes ?? 0
  );
  const [lockOnBoss, setLockOnBoss] = useState(
    settings.pinLockOnBossKey ?? true
  );
  const [savingPin, setSavingPin] = useState(false);
  const [feedback, setFeedback] = useState<{
    type: "ok" | "err";
    text: string;
  } | null>(null);

  // Keep local controls synced whenever parent settings update externally.
  useEffect(() => {
    setBossEnabled(settings.bossKeyEnabled ?? true);
    setBossShortcut(settings.bossKeyShortcut ?? "Ctrl+Shift+H");
    setIdleMinutes(settings.pinIdleLockMinutes ?? 0);
    setLockOnBoss(settings.pinLockOnBossKey ?? true);
  }, [
    settings.bossKeyEnabled,
    settings.bossKeyShortcut,
    settings.pinIdleLockMinutes,
    settings.pinLockOnBossKey,
  ]);

  const handleSaveBossKey = async (
    nextEnabled = bossEnabled,
    nextShortcut = bossShortcut
  ) => {
    const prevEnabled = settings.bossKeyEnabled ?? true;
    setSavingBoss(true);
    setFeedback(null);
    try {
      const updated = await api.updateBossKey(nextEnabled, nextShortcut);
      onSettingsUpdated(updated);
      setFeedback({
        type: "ok",
        text: nextEnabled
          ? `Đã cập nhật Global Boss Key: ${updated.bossKeyShortcut}`
          : "Đã tắt Global Boss Key.",
      });
    } catch (err) {
      setBossEnabled(prevEnabled);
      setFeedback({ type: "err", text: formatError(err) });
    } finally {
      setSavingBoss(false);
    }
  };

  const handleSetPin = async () => {
    setSavingPin(true);
    setFeedback(null);
    try {
      if (settings.appPinEnabled && newPin.trim().length === 0) {
        // Allow updating idle-lock timeout & boss-key lock policy without re-entering a new PIN.
        const updated = await api.updateSettings({
          ...settings,
          pinIdleLockMinutes: idleMinutes,
          pinLockOnBossKey: lockOnBoss,
        });
        onSettingsUpdated(updated);
        setFeedback({ type: "ok", text: "Đã cập nhật chính sách khóa PIN." });
        return;
      }
      const updated = await api.setAppPin(
        settings.appPinEnabled ? currentPin : null,
        newPin,
        idleMinutes,
        lockOnBoss
      );
      setCurrentPin("");
      setNewPin("");
      onSettingsUpdated(updated);
      setFeedback({ type: "ok", text: "Đã lưu khóa PIN ứng dụng." });
    } catch (err) {
      setFeedback({ type: "err", text: formatError(err) });
    } finally {
      setSavingPin(false);
    }
  };

  const handleDisablePin = async () => {
    setSavingPin(true);
    setFeedback(null);
    try {
      const updated = await api.disableAppPin(currentPin);
      setCurrentPin("");
      onSettingsUpdated(updated);
      setFeedback({ type: "ok", text: "Đã tắt khóa PIN ứng dụng." });
    } catch (err) {
      setFeedback({ type: "err", text: formatError(err) });
    } finally {
      setSavingPin(false);
    }
  };

  return (
    <div className="space-y-4">
      {/* Global Boss Key */}
      <div className="rounded-2xl sv-glass-float border border-[var(--sv-border)] p-4 space-y-3">
        <div className="flex items-start justify-between gap-3">
          <div>
            <div className="flex items-center gap-2 text-xs font-semibold text-[var(--sv-ink)]">
              <KeyRound className="w-4 h-4 text-[var(--sv-accent)]" />
              <span>Global Boss Key (ẩn khẩn cấp toàn hệ thống)</span>
            </div>
            <p className="text-[11px] text-[var(--sv-ink-3)] mt-1">
              Hoạt động kể cả khi bạn đang ở ứng dụng khác: bấm tổ hợp phím để ẩn ngay cửa sổ, tắt tiếng mọi preview (ghi hình vẫn chạy ngầm).
            </p>
          </div>
          <ToggleSwitch
            checked={bossEnabled}
            disabled={savingBoss}
            onChange={(checked) => {
              setBossEnabled(checked);
              void handleSaveBossKey(checked, bossShortcut);
            }}
            ariaLabel="Bật Global Boss Key"
          />
        </div>

        {bossEnabled && (
          <div className="space-y-2">
            <div className="flex items-center gap-2 flex-wrap">
              <input
                type="text"
                value={bossShortcut}
                onChange={(e) => setBossShortcut(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void handleSaveBossKey();
                  }
                }}
                placeholder="Ctrl+Shift+H"
                className="w-44 rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2.5 py-1.5 text-xs font-mono text-[var(--sv-ink)]"
              />
              <button
                type="button"
                disabled={savingBoss}
                onClick={() => void handleSaveBossKey()}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-btn-primary text-xs font-semibold text-white cursor-pointer disabled:opacity-50"
              >
                {savingBoss && <Loader2 className="w-3 h-3 animate-spin" />}
                <span>Lưu phím tắt</span>
              </button>
              <button
                type="button"
                onClick={() => void api.triggerBossKey()}
                className="px-2.5 py-1.5 rounded-lg bg-[var(--sv-glass-card)] border border-[var(--sv-border)] text-xs text-[var(--sv-ink-2)] cursor-pointer"
              >
                Thử ẩn ngay
              </button>
            </div>
            <div className="flex items-center gap-1.5 flex-wrap">
              {SHORTCUT_PRESETS.map((preset) => (
                <button
                  key={preset}
                  type="button"
                  onClick={() => setBossShortcut(preset)}
                  className="px-2 py-0.5 rounded bg-[var(--sv-bg-well)] border border-[var(--sv-border)] text-[10px] font-mono text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] cursor-pointer"
                >
                  {preset}
                </button>
              ))}
            </div>
          </div>
        )}
      </div>

      {/* App PIN Lock */}
      <div className="rounded-2xl sv-glass-float border border-[var(--sv-border)] p-4 space-y-3">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 text-xs font-semibold text-[var(--sv-ink)]">
            {settings.appPinEnabled ? (
              <ShieldCheck className="w-4 h-4 text-[var(--sv-ok)]" />
            ) : (
              <Lock className="w-4 h-4 text-[var(--sv-ink-3)]" />
            )}
            <span>Khóa ứng dụng bằng mã PIN (4–6 số)</span>
          </div>
          {settings.appPinEnabled && onLockNow && (
            <button
              type="button"
              onClick={onLockNow}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-[var(--sv-glass-card)] border border-[var(--sv-border)] text-[11px] text-[var(--sv-ink)] cursor-pointer"
            >
              <Lock className="w-3 h-3" />
              <span>Khóa ngay</span>
            </button>
          )}
        </div>
        <p className="text-[11px] text-[var(--sv-ink-3)]">
          Mã PIN được băm an toàn bằng PBKDF2-HMAC-SHA256 + salt (không lưu PIN gốc).
        </p>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5">
          {settings.appPinEnabled && (
            <label className="space-y-1">
              <span className="text-[11px] text-[var(--sv-ink-3)]">
                PIN hiện tại
              </span>
              <input
                type="password"
                inputMode="numeric"
                maxLength={6}
                value={currentPin}
                onChange={(e) =>
                  setCurrentPin(e.target.value.replace(/\D/g, ""))
                }
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void handleSetPin();
                  }
                }}
                placeholder="••••"
                className="w-full rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2.5 py-1.5 text-xs font-mono text-[var(--sv-ink)]"
              />
            </label>
          )}
          <label className="space-y-1">
            <span className="text-[11px] text-[var(--sv-ink-3)]">
              {settings.appPinEnabled ? "PIN mới (nếu muốn đổi)" : "Tạo PIN (4–6 số)"}
            </span>
            <input
              type="password"
              inputMode="numeric"
              maxLength={6}
              value={newPin}
              onChange={(e) => setNewPin(e.target.value.replace(/\D/g, ""))}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void handleSetPin();
                }
              }}
              placeholder="••••"
              className="w-full rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2.5 py-1.5 text-xs font-mono text-[var(--sv-ink)]"
            />
          </label>
        </div>

        <div className="flex items-center justify-between gap-3 flex-wrap">
          <label className="flex items-center gap-2 text-xs text-[var(--sv-ink-2)]">
            <span>Tự khóa khi không thao tác:</span>
            <select
              value={idleMinutes}
              onChange={(e) => setIdleMinutes(Number(e.target.value) || 0)}
              className="rounded-lg bg-[var(--sv-bg-well)] border border-[var(--sv-border)] px-2 py-1 text-xs text-[var(--sv-ink)]"
            >
              <option value={0}>Chỉ khi ẩn Boss Key / khởi động</option>
              <option value={1}>Sau 1 phút</option>
              <option value={5}>Sau 5 phút</option>
              <option value={15}>Sau 15 phút</option>
              <option value={30}>Sau 30 phút</option>
            </select>
          </label>

          <label className="flex items-center gap-2 text-xs text-[var(--sv-ink-2)] cursor-pointer">
            <input
              type="checkbox"
              checked={lockOnBoss}
              onChange={(e) => setLockOnBoss(e.target.checked)}
              className="accent-teal-500"
            />
            <span>Khóa PIN ngay khi bấm Boss Key</span>
          </label>
        </div>

        <div className="flex items-center gap-2 flex-wrap">
          <button
            type="button"
            disabled={
              savingPin ||
              (!settings.appPinEnabled && newPin.length < 4) ||
              (settings.appPinEnabled && newPin.length > 0 && newPin.length < 4)
            }
            onClick={() => void handleSetPin()}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg sv-btn-primary text-xs font-semibold text-white cursor-pointer disabled:opacity-50"
          >
            {savingPin ? (
              <Loader2 className="w-3 h-3 animate-spin" />
            ) : (
              <Lock className="w-3 h-3" />
            )}
            <span>
              {settings.appPinEnabled
                ? newPin.length === 0
                  ? "Lưu chính sách PIN"
                  : "Cập nhật PIN"
                : "Bật khóa PIN"}
            </span>
          </button>

          {settings.appPinEnabled && (
            <button
              type="button"
              disabled={savingPin || currentPin.length < 4}
              onClick={() => void handleDisablePin()}
              className="sv-btn sv-btn-danger px-3 py-1.5 text-xs disabled:opacity-50"
            >
              <Unlock className="w-3 h-3" />
              <span>Tắt khóa PIN</span>
            </button>
          )}
        </div>
      </div>

      {feedback && (
        <div
          className={`rounded-xl border px-3 py-2 text-xs ${
            feedback.type === "ok"
              ? "sv-banner sv-banner-ok"
              : "sv-banner sv-banner-rec"
          }`}
        >
          {feedback.text}
        </div>
      )}
    </div>
  );
}
