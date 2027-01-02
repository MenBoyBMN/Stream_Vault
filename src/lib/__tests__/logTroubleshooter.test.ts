import { describe, expect, it } from "vitest";
import {
  diagnoseLogItem,
  groupConsecutiveEntries,
} from "../logTroubleshooter";
import type { ActivityLogEntry } from "../../types";

describe("logTroubleshooter", () => {
  it("matches remediation playbooks across all 6 domains", () => {
    const toolDiag = diagnoseLogItem({
      level: "warn",
      category: "system",
      stage: "tools_check",
      errorCode: "TOOLS_CHECK_FAILED",
      summary: "Không kiểm tra được công cụ",
    });
    expect(toolDiag.matchedRule).toBe(true);
    expect(toolDiag.actions.some((a) => a.id === "install_ytdlp")).toBe(true);

    const netDiag = diagnoseLogItem({
      level: "warn",
      category: "system",
      stage: "network_diagnostic",
      errorCode: "NETWORK_DNS_BLOCKED",
      summary: "Phát hiện 1/5 nền tảng 18+ bị chặn DNS/SNI",
    });
    expect(netDiag.matchedRule).toBe(true);
    expect(netDiag.actions.some((a) => a.id === "run_network_diagnostic")).toBe(
      true
    );
    expect(netDiag.actions.some((a) => a.id === "enable_force_ipv4")).toBe(true);

    const loginDiag = diagnoseLogItem({
      level: "warn",
      category: "signal",
      stage: "probe",
      errorCode: "SIGNAL_LOGIN_REQUIRED",
      summary: "Cần đăng nhập",
      platform: "twitch",
      channelId: "ch-1",
    });
    expect(loginDiag.matchedRule).toBe(true);
    expect(
      loginDiag.actions.some(
        (a) => a.id === "open_platform_login" && a.targetPlatform === "twitch"
      )
    ).toBe(true);

    const recDiag = diagnoseLogItem({
      level: "error",
      category: "recording",
      stage: "fatal_zero_byte_exit",
      errorCode: "RECORD_CDN_403",
      summary: "403 Forbidden",
      channelId: "ch-2",
    });
    expect(recDiag.matchedRule).toBe(true);
    expect(
      recDiag.actions.some(
        (a) => a.id === "switch_channel_engine" && a.requiresConfirm
      )
    ).toBe(true);

    const diskDiag = diagnoseLogItem({
      level: "error",
      category: "system",
      stage: "disk_full_guard",
      errorCode: "DISK_FULL",
      summary: "Ổ đĩa đầy",
    });
    expect(diskDiag.matchedRule).toBe(true);
    expect(
      diskDiag.actions.some((a) => a.id === "clean_junk" && a.requiresConfirm)
    ).toBe(true);

    const finDiag = diagnoseLogItem({
      level: "error",
      category: "finalize",
      stage: "finalize_fail",
      errorCode: "FINALIZE_FAIL",
      summary: "moov atom not found",
    });
    expect(finDiag.matchedRule).toBe(true);
    expect(
      finDiag.actions.some((a) => a.id === "recover_orphaned_sessions")
    ).toBe(true);

    const edDiag = diagnoseLogItem({
      level: "error",
      category: "editor",
      stage: "export",
      errorCode: "EDITOR_EXPORT_FAIL",
      summary: "Export failed",
      jobId: "job-9",
    });
    expect(edDiag.matchedRule).toBe(true);
    expect(
      edDiag.actions.some(
        (a) => a.id === "retry_export_job" && a.targetJobId === "job-9"
      )
    ).toBe(true);

    const notifyDiag = diagnoseLogItem({
      level: "warn",
      category: "system",
      stage: "notify",
      errorCode: "NOTIFY_TG_FAIL",
      summary: "Telegram send failed",
    });
    expect(notifyDiag.matchedRule).toBe(true);
    expect(
      notifyDiag.actions.some(
        (a) => a.id === "test_notification" && a.notificationTarget === "telegram"
      )
    ).toBe(true);

    const healDiag = diagnoseLogItem({
      level: "info",
      category: "system",
      stage: "self_heal",
      errorCode: "SELF_HEAL_YTDLP_UPDATE",
      summary: "Tự cập nhật yt-dlp",
    });
    expect(healDiag.isSelfHealed).toBe(true);

    for (const errCode of [
      "SCRATCH_DISK_FULL",
      "PROBE_TIMEOUT",
      "PROBE_RETRY_FAIL",
      "STREAMLINK_FAIL",
      "STREAMLINK_EXEC_FAIL",
      "CLOUD_UPLOAD_FAIL",
    ]) {
      const d = diagnoseLogItem({
        level: "warn",
        category: "system",
        stage: "test",
        errorCode: errCode,
        summary: `Regression ${errCode}`,
      });
      expect(d.matchedRule, `Expected rule for ${errCode}`).toBe(true);
    }
  });

  it("collapses consecutive identical entries while keeping distinct rows", () => {
    const base: ActivityLogEntry = {
      id: 10,
      ts: "2026-12-28T10:00:05.000Z",
      level: "info",
      category: "system",
      stage: "general",
      summary: "Tool 'yt-dlp' ready",
      channelId: null,
      channelName: null,
      platform: null,
      sessionId: null,
      jobId: null,
      errorCode: null,
      exitCode: null,
      durationMs: null,
      command: null,
      details: null,
    };

    const grouped = groupConsecutiveEntries([
      base,
      { ...base, id: 9, ts: "2026-12-28T10:00:01.000Z" },
      { ...base, id: 8, summary: "Different message" },
      { ...base, id: 7, ts: "2026-12-28T09:59:00.000Z" },
    ]);

    expect(grouped).toHaveLength(3);
    expect(grouped[0].repeatCount).toBe(2);
    expect(grouped[0].entry.id).toBe(10);
    expect(grouped[0].firstTs).toBe("2026-12-28T10:00:01.000Z");
    expect(grouped[1].repeatCount).toBe(1);
    expect(grouped[2].repeatCount).toBe(1);
  });
});
