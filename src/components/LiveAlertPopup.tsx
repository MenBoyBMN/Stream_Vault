import { useEffect, useState } from "react";
import { ExternalLink, Radio, Video, X } from "lucide-react";
import { api } from "../lib/api";
import { formatDateTime, platformMeta } from "../lib/format";
import { playAlertChime } from "../lib/sound";
import type { AppStateSnapshot } from "../types";

export function LiveAlertPopup() {
  const [state, setState] = useState<AppStateSnapshot | null>(null);
  const [busyIds, setBusyIds] = useState<Record<string, boolean>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [batchBusy, setBatchBusy] = useState(false);

  useEffect(() => {
    let mounted = true;
    api.getAppState().then((snap) => {
      if (mounted) setState(snap);
    });

    const unlistenState = api.onStateUpdated((snap) => {
      if (mounted) setState(snap);
    });
    const unlistenTrigger = api.onLiveAlertTriggered((payload) => {
      if (mounted && payload.playSound) {
        playAlertChime();
      }
    });

    return () => {
      mounted = false;
      unlistenState.then((u) => u());
      unlistenTrigger.then((u) => u());
    };
  }, []);

  const pendingChannels =
    state?.channels.filter((c) => c.status === "pendingApproval") ?? [];
  const maskDetails = state?.settings.alertMaskDetails ?? false;

  const handleApprove = async (id: string) => {
    setBusyIds((prev) => ({ ...prev, [id]: true }));
    setErrors((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    try {
      await api.approveChannelRecording(id);
    } catch (err) {
      setErrors((prev) => ({
        ...prev,
        [id]: typeof err === "string" ? err : String(err),
      }));
    } finally {
      setBusyIds((prev) => ({ ...prev, [id]: false }));
    }
  };

  const handleDecline = async (id: string) => {
    setBusyIds((prev) => ({ ...prev, [id]: true }));
    setErrors((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    try {
      await api.declineChannelRecording(id);
    } finally {
      setBusyIds((prev) => ({ ...prev, [id]: false }));
    }
  };

  const handleApproveAll = async () => {
    setBatchBusy(true);
    for (const ch of pendingChannels) {
      await handleApprove(ch.id);
    }
    setBatchBusy(false);
  };

  const handleDeclineAll = async () => {
    setBatchBusy(true);
    for (const ch of pendingChannels) {
      await handleDecline(ch.id);
    }
    setBatchBusy(false);
  };

  return (
    <div className="h-full w-full flex flex-col bg-[#090B10] text-zinc-100 border border-teal-500/35 rounded-xl overflow-hidden shadow-2xl select-none">
      {/* Header */}
      <div className="flex items-center justify-between px-3.5 py-2.5 bg-[#0D1017] border-b border-white/[0.07] shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <span className="relative flex h-2.5 w-2.5 shrink-0">
            <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-amber-400 opacity-75" />
            <span className="relative inline-flex rounded-full h-2.5 w-2.5 bg-amber-400" />
          </span>
          <span className="text-xs font-semibold text-zinc-100 truncate tabular-nums">
            Phát hiện livestream ({pendingChannels.length})
          </span>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={() => api.showMainWindow()}
            title="Mở cửa sổ chính StreamVault"
            className="flex items-center gap-1 px-2 py-1 rounded-md bg-white/[0.06] hover:bg-white/[0.11] text-[11px] text-zinc-200 transition-colors cursor-pointer"
          >
            <ExternalLink className="w-3 h-3" />
            <span>Mở app</span>
          </button>
          <button
            type="button"
            onClick={() => api.dismissAlertPopup()}
            title="Thu gọn thông báo (vẫn giữ chờ duyệt trong app)"
            aria-label="Thu gọn thông báo"
            className="p-1 rounded-md bg-white/[0.06] hover:bg-white/[0.11] text-zinc-400 hover:text-zinc-100 transition-colors cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Pending list */}
      <div className="flex-1 overflow-y-auto p-2.5 space-y-2">
        {pendingChannels.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center text-center text-xs text-zinc-400 py-6">
            <Radio className="w-5 h-5 text-zinc-600 mb-1.5" />
            <span>Không còn kênh nào đang chờ duyệt.</span>
          </div>
        ) : (
          pendingChannels.map((ch, idx) => {
            const pMeta = platformMeta(ch.platform);
            const busy = batchBusy || Boolean(busyIds[ch.id]);
            const errMsg = errors[ch.id];

            return (
              <div
                key={ch.id}
                className="rounded-xl sv-card p-3 space-y-2.5"
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    {maskDetails ? (
                      <>
                        <div className="text-xs font-semibold text-zinc-100 truncate">
                          Kênh đang hoạt động #{idx + 1}
                        </div>
                        <div className="text-[11px] text-zinc-400 mt-0.5">
                          Bấm Mở app để xem chi tiết
                        </div>
                      </>
                    ) : (
                      <>
                        <div className="flex items-center gap-1.5 min-w-0">
                          <span
                            className={`text-[10px] font-mono font-bold px-1.5 py-0.5 rounded border shrink-0 ${pMeta.badgeClass}`}
                          >
                            {pMeta.tag}
                          </span>
                          <span className="text-xs font-semibold text-zinc-100 truncate">
                            {ch.displayName}
                          </span>
                        </div>
                        <div className="text-[11px] text-zinc-400 mt-1 flex items-center gap-2 font-mono tabular-nums">
                          <span className="font-sans">{pMeta.label}</span>
                          {ch.resolvedResolution && (
                            <span>• {ch.resolvedResolution}</span>
                          )}
                          {ch.liveDetectedAt && (
                            <span>• {formatDateTime(ch.liveDetectedAt)}</span>
                          )}
                        </div>
                      </>
                    )}
                  </div>
                </div>

                {errMsg && (
                  <div className="text-[11px] text-rose-300 bg-rose-500/12 border border-rose-500/30 rounded-md px-2 py-1">
                    {errMsg}
                  </div>
                )}

                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => handleApprove(ch.id)}
                    className="flex-1 flex items-center justify-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-semibold text-white transition-colors cursor-pointer"
                  >
                    <Video className="w-3.5 h-3.5" />
                    <span>{busy ? "Đang bắt luồng..." : "Ghi hình"}</span>
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => handleDecline(ch.id)}
                    className="px-3 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] disabled:opacity-50 text-xs font-medium text-zinc-300 transition-colors cursor-pointer"
                  >
                    Bỏ qua
                  </button>
                </div>
              </div>
            );
          })
        )}
      </div>

      {/* Footer when multiple pending */}
      {pendingChannels.length > 1 && (
        <div className="px-3 py-2 bg-[#0D1017] border-t border-white/[0.07] flex items-center gap-2 shrink-0">
          <button
            type="button"
            disabled={batchBusy}
            onClick={handleApproveAll}
            className="flex-1 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-semibold text-white transition-colors cursor-pointer"
          >
            Ghi tất cả ({pendingChannels.length})
          </button>
          <button
            type="button"
            disabled={batchBusy}
            onClick={handleDeclineAll}
            className="px-3 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] disabled:opacity-50 text-xs font-medium text-zinc-300 transition-colors cursor-pointer"
          >
            Bỏ qua tất cả
          </button>
        </div>
      )}
    </div>
  );
}
