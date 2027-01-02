import type {
  ActivityLogEntry,
  LogCategory,
  LogLevel,
  Platform,
} from "../types";
import { platformMeta } from "./format";

export type RemediationActionId =
  | "install_ytdlp"
  | "install_ffmpeg"
  | "refresh_engines"
  | "open_settings_engines"
  | "run_network_diagnostic"
  | "enable_force_ipv4"
  | "open_settings_network"
  | "open_platform_login"
  | "open_settings_accounts"
  | "recheck_channel"
  | "recheck_all_channels"
  | "switch_channel_engine"
  | "increase_poll_interval"
  | "clean_junk"
  | "run_auto_prune"
  | "recover_orphaned_sessions"
  | "open_save_folder"
  | "open_settings_recording"
  | "retry_export_job"
  | "test_notification"
  | "open_settings_notifications";

export interface RemediationAction {
  id: RemediationActionId;
  label: string;
  primary?: boolean;
  requiresConfirm?: boolean;
  confirmTitle?: string;
  confirmMessage?: string;
  targetPlatform?: Platform;
  targetChannelId?: string | null;
  targetJobId?: string | null;
  notificationTarget?: "telegram" | "discord" | "customWebhook";
}

export interface DiagnosisResult {
  matchedRule: boolean;
  title: string;
  cause: string;
  steps: string[];
  severity: "error" | "warn" | "info";
  isSelfHealed?: boolean;
  actions: RemediationAction[];
}

export interface DiagnosisInput {
  level: LogLevel;
  category: LogCategory;
  stage: string;
  errorCode: string | null;
  summary: string;
  details?: string | null;
  channelId?: string | null;
  platform?: string | null;
  jobId?: string | null;
}

export interface GroupedLogEntry {
  key: string;
  entry: ActivityLogEntry;
  repeatCount: number;
  firstTs: string;
  latestTs: string;
}

const PLATFORM_ALIAS_MAP: Record<string, Platform> = {
  twitch: "twitch",
  youtube: "youtube",
  kick: "kick",
  tiktok: "tiktok",
  facebook: "facebook",
  bigo: "bigo",
  bigolive: "bigo",
  bilibili: "bilibili",
  twitcasting: "twitCasting",
  chaturbate: "chaturbate",
  stripchat: "stripchat",
  bongacams: "bongaCams",
  cam4: "cam4",
  camsoda: "camSoda",
  myfreecams: "myFreeCams",
  mfc: "myFreeCams",
  sinparty: "sinParty",
  sp: "sinParty",
  directstream: "directStream",
  generic: "generic",
};

function asPlatform(raw?: string | null): Platform | undefined {
  if (!raw) return undefined;
  const low = raw.trim().toLowerCase();
  return PLATFORM_ALIAS_MAP[low];
}

export function diagnoseLogItem(input: DiagnosisInput): DiagnosisResult {
  const code = (input.errorCode ?? "").trim().toUpperCase();
  const stage = input.stage.trim().toLowerCase();
  const lowerSummary = input.summary.toLowerCase();
  const lowerDetails = (input.details ?? "").toLowerCase();
  const combined = `${lowerSummary}\n${lowerDetails}`;
  const plat = asPlatform(input.platform);
  const channelId = input.channelId ?? null;
  const jobId = input.jobId ?? null;

  // Self-healing audit entries
  if (code === "SELF_HEAL_YTDLP_UPDATE" || code === "SELF_HEAL_ENGINE_FALLBACK") {
    return {
      matchedRule: true,
      title:
        code === "SELF_HEAL_YTDLP_UPDATE"
          ? "Hệ thống đã tự cập nhật yt-dlp"
          : "Hệ thống đã tự chuyển sang Engine dự phòng",
      cause:
        "Cơ chế Tự sửa ngầm an toàn (Self-Healing) đã phát hiện lỗi lặp lại và áp dụng biện pháp khắc phục tự động.",
      steps: [
        "Không cần thao tác thêm nếu luồng đã ổn định.",
        "Bạn có thể tắt công tắc 'Tự sửa ngầm' trên đầu tab nếu muốn tự kiểm soát hoàn toàn.",
      ],
      severity: "info",
      isSelfHealed: true,
      actions: [
        {
          id: code === "SELF_HEAL_YTDLP_UPDATE" ? "refresh_engines" : "recheck_channel",
          label:
            code === "SELF_HEAL_YTDLP_UPDATE"
              ? "Kiểm tra lại công cụ"
              : "Quét lại kênh ngay",
          targetChannelId: channelId,
        },
      ],
    };
  }

  // Domain 1: Tools (FFmpeg / yt-dlp / Streamlink)
  if (
    code === "TOOL_UPDATE_YTDLP_FAIL" ||
    code === "YTDLP_PIPE_SPAWN_FAIL"
  ) {
    return {
      matchedRule: true,
      title: "Lỗi công cụ yt-dlp",
      cause:
        "yt-dlp chưa được tải về, bị hỏng file thực thi, bị phần mềm diệt virus chặn hoặc mạng không tải được bản cập nhật từ GitHub.",
      steps: [
        "Bấm 'Tải / Cập nhật yt-dlp' để cài lại bản ổn định mới nhất.",
        "Nếu vẫn lỗi tải, kiểm tra kết nối mạng / Proxy và thư mục cài đặt công cụ.",
      ],
      severity: input.level === "error" ? "error" : "warn",
      actions: [
        { id: "install_ytdlp", label: "Tải / Cập nhật yt-dlp", primary: true },
        { id: "refresh_engines", label: "Kiểm tra lại công cụ" },
        { id: "open_settings_engines", label: "Mở Cài đặt Công cụ" },
      ],
    };
  }

  if (
    code === "TOOL_UPDATE_FFMPEG_FAIL" ||
    code === "FFMPEG_SPAWN_FAIL" ||
    code === "FFMPEG_PIPE_SPAWN_FAIL"
  ) {
    return {
      matchedRule: true,
      title: "Lỗi công cụ FFmpeg",
      cause:
        "FFmpeg không khởi chạy được do thiếu file, đường dẫn ghi đè sai, hoặc file đang bị Windows Defender / tiến trình khác khóa.",
      steps: [
        "Bấm 'Tải / Cập nhật FFmpeg' để tải lại bản chuẩn.",
        "Vào Cài đặt → Công cụ để kiểm tra đường dẫn FFmpeg nếu bạn dùng bản tự cài.",
      ],
      severity: input.level === "error" ? "error" : "warn",
      actions: [
        { id: "install_ffmpeg", label: "Tải / Cập nhật FFmpeg", primary: true },
        { id: "refresh_engines", label: "Kiểm tra lại công cụ" },
        { id: "open_settings_engines", label: "Mở Cài đặt Công cụ" },
      ],
    };
  }

  if (code === "TOOLS_CHECK_FAILED") {
    return {
      matchedRule: true,
      title: "Không kiểm tra được trạng thái công cụ",
      cause:
        "Một trong các engine (FFmpeg / yt-dlp / Streamlink) không phản hồi phiên bản hoặc lỗi mạng khi kiểm tra bản cập nhật.",
      steps: [
        "Bấm 'Kiểm tra lại công cụ' sau vài giây.",
        "Nếu thiếu FFmpeg hoặc yt-dlp, tải lại bằng nút 1-click bên dưới.",
      ],
      severity: "warn",
      actions: [
        { id: "refresh_engines", label: "Kiểm tra lại công cụ", primary: true },
        { id: "install_ytdlp", label: "Cập nhật yt-dlp" },
        { id: "install_ffmpeg", label: "Cập nhật FFmpeg" },
      ],
    };
  }

  // Domain 2: Network, DNS/SNI Blocking & Geo-Block
  if (
    code === "NETWORK_DNS_BLOCKED" ||
    code === "NETWORK_DIAGNOSTIC_WARN" ||
    code === "SIGNAL_GEO_BLOCKED" ||
    (stage === "network_diagnostic" &&
      (combined.includes("chặn") ||
        combined.includes("dns") ||
        combined.includes("sni") ||
        combined.includes("timeout") ||
        input.level !== "info"))
  ) {
    return {
      matchedRule: true,
      title:
        code === "SIGNAL_GEO_BLOCKED"
          ? "Nền tảng chặn truy cập theo vùng địa lý"
          : "Kết nối mạng / DNS bị nhà mạng chặn",
      cause:
        "Nhà mạng đang chặn DNS/SNI tới một số nền tảng hoặc kết nối bị timeout / bị giới hạn theo khu vực.",
      steps: [
        "Bật Cloudflare WARP (1.1.1.1) / VPN hoặc nhập Proxy riêng trong Cài đặt → Mạng & Proxy.",
        "Thử bật Force IPv4 nếu mạng IPv6 không ổn định.",
        "Sau khi đổi mạng/proxy, bấm 'Chạy lại chẩn đoán mạng' để kiểm chứng.",
      ],
      severity: input.level === "error" ? "error" : "warn",
      actions: [
        { id: "run_network_diagnostic", label: "Chạy lại chẩn đoán mạng", primary: true },
        {
          id: "enable_force_ipv4",
          label: "Bật Force IPv4",
          requiresConfirm: true,
          confirmTitle: "Bật chế độ ưu tiên IPv4?",
          confirmMessage:
            "Hệ thống sẽ bật Force IPv4 để tránh lỗi kết nối IPv6 và chập chờn DNS trên một số nhà mạng.",
        },
        { id: "open_settings_network", label: "Mở Cài đặt Mạng & Proxy" },
      ],
    };
  }

  // Domain 3: Login / Cookie expired
  if (code === "SIGNAL_LOGIN_REQUIRED") {
    return {
      matchedRule: true,
      title: "Cần đăng nhập lại tài khoản / Cookie hết hạn",
      cause:
        "Nền tảng yêu cầu phiên đăng nhập hợp lệ để xem hoặc bắt link chất lượng cao. Cookie hiện tại đã hết hạn hoặc bị đăng xuất.",
      steps: [
        "Bấm 'Đăng nhập lại nền tảng' để mở cửa sổ đăng nhập tích hợp.",
        "Hoặc vào Cài đặt → Tài khoản để chọn lại nguồn Cookie trình duyệt.",
      ],
      severity: "warn",
      actions: [
        ...(plat
          ? [
              {
                id: "open_platform_login" as const,
                label: `Đăng nhập lại (${platformMeta(plat).label})`,
                primary: true,
                targetPlatform: plat,
                targetChannelId: channelId,
              },
            ]
          : []),
        {
          id: "open_settings_accounts",
          label: "Mở Cài đặt Tài khoản",
          primary: !plat,
        },
      ],
    };
  }

  // Domain 4: Signal & Recording
  if (code === "SIGNAL_RATE_LIMIT") {
    return {
      matchedRule: true,
      title: "Bị nền tảng giới hạn tần suất quét (Rate-Limit)",
      cause:
        "Ứng dụng gửi yêu cầu kiểm tra quá dày trong thời gian ngắn nên nền tảng tạm chặn IP hoặc trả về HTTP 429.",
      steps: [
        "Tạm tăng khoảng cách quét giữa các lần (vd: +15 giây).",
        "Nếu có nhiều kênh cùng nền tảng, cân nhắc dùng Proxy hoặc chờ vài phút rồi quét lại.",
      ],
      severity: "warn",
      actions: [
        {
          id: "increase_poll_interval",
          label: "Tăng khoảng quét (+15s)",
          primary: true,
          requiresConfirm: true,
          confirmTitle: "Tăng khoảng cách quét kênh?",
          confirmMessage:
            "Khoảng quét toàn cục sẽ tăng thêm 15 giây (tối đa 300s) để giảm tải và tránh bị nền tảng chặn HTTP 429.",
        },
        { id: "open_settings_network", label: "Mở Cài đặt Mạng & Proxy" },
        ...(channelId
          ? [
              {
                id: "recheck_channel" as const,
                label: "Thử quét lại kênh",
                targetChannelId: channelId,
              },
            ]
          : []),
      ],
    };
  }

  if (
    code === "RECORD_CDN_403" ||
    code === "RECORD_ZERO_BYTE_FATAL" ||
    code === "RELAY_PLAYLIST_DENIED" ||
    code === "PROBE_TIMEOUT" ||
    code === "PROBE_RETRY_FAIL" ||
    code === "STREAMLINK_EXEC_FAIL" ||
    code === "STREAMLINK_FAIL"
  ) {
    return {
      matchedRule: true,
      title:
        code === "RECORD_CDN_403"
          ? "Máy chủ phát từ chối quyền tải (CDN 403)"
          : code === "PROBE_TIMEOUT"
          ? "Quá thời gian kiểm tra trạng thái luồng"
          : code === "STREAMLINK_EXEC_FAIL" || code === "STREAMLINK_FAIL"
          ? "Engine Streamlink gặp lỗi khi đọc luồng"
          : code === "PROBE_RETRY_FAIL"
          ? "Kiểm tra lại luồng thất bại sau khi thử lại"
          : "Không nhận được dữ liệu video (0 byte)",
      cause:
        "Token đường truyền hết hạn giữa chừng, mạng phản hồi chậm, CDN chặn chữ ký của yt-dlp/FFmpeg/Streamlink, hoặc luồng phát yêu cầu chuyển sang Engine dự phòng.",
      steps: [
        "Thử chuyển kênh này sang Engine dự phòng (Streamlink ↔ yt-dlp).",
        "Bấm 'Quét lại kênh ngay' để lấy token luồng mới.",
        "Nếu nền tảng yêu cầu tài khoản, đăng nhập lại trong Cài đặt → Tài khoản.",
      ],
      severity: input.level === "error" ? "error" : "warn",
      actions: [
        ...(channelId
          ? [
              {
                id: "switch_channel_engine" as const,
                label: "Đổi Engine dự phòng cho kênh",
                primary: true,
                targetChannelId: channelId,
                requiresConfirm: true,
                confirmTitle: "Đổi Engine dự phòng cho kênh này?",
                confirmMessage:
                  "Kênh sẽ chuyển đổi giữa yt-dlp và Streamlink để vượt lỗi CDN 403 / 0 byte ở lần ghi hình kế tiếp.",
              },
              {
                id: "recheck_channel" as const,
                label: "Quét lại kênh ngay",
                targetChannelId: channelId,
              },
            ]
          : [
              {
                id: "recheck_all_channels" as const,
                label: "Quét lại tất cả kênh",
                primary: true,
              },
            ]),
        { id: "install_ytdlp", label: "Cập nhật yt-dlp" },
      ],
    };
  }

  if (
    code === "PROBE_PARSE_FAIL" ||
    code === "SIGNAL_PROBE_ERROR" ||
    code === "RECORD_STALL" ||
    code === "RECORD_UNEXPECTED_EXIT" ||
    code === "RECORD_SPAWN_FAIL"
  ) {
    return {
      matchedRule: true,
      title:
        code === "RECORD_STALL"
          ? "Luồng ghi hình bị đứng / gián đoạn mạng"
          : code === "PROBE_PARSE_FAIL"
          ? "Lỗi đọc thông tin luồng từ nền tảng"
          : "Lỗi kiểm tra tín hiệu / ghi hình",
      cause:
        "Thường do nền tảng đổi giao diện/API khiến yt-dlp cũ không đọc được, hoặc mạng chập chờn làm FFmpeg mất kết nối tạm thời.",
      steps: [
        "Cập nhật yt-dlp lên bản mới nhất để nhận bộ trích xuất mới.",
        "Quét lại kênh hoặc đổi Engine dự phòng nếu lỗi lặp lại.",
      ],
      severity: input.level === "error" ? "error" : "warn",
      actions: [
        { id: "install_ytdlp", label: "Cập nhật yt-dlp", primary: true },
        ...(channelId
          ? [
              {
                id: "recheck_channel" as const,
                label: "Quét lại kênh ngay",
                targetChannelId: channelId,
              },
              {
                id: "switch_channel_engine" as const,
                label: "Đổi Engine dự phòng",
                targetChannelId: channelId,
                requiresConfirm: true,
                confirmTitle: "Đổi Engine dự phòng cho kênh này?",
                confirmMessage:
                  "Chuyển đổi giữa yt-dlp và Streamlink cho kênh này ở phiên tiếp theo.",
              },
            ]
          : []),
      ],
    };
  }

  // Domain 5: Storage, Disk Full & Finalize / Orphan MP4
  if (code === "DISK_FULL" || code === "SCRATCH_DISK_FULL") {
    return {
      matchedRule: true,
      title:
        code === "SCRATCH_DISK_FULL"
          ? "Ổ đĩa tạm SSD (Scratch) sắp đầy / hết dung lượng"
          : "Ổ đĩa lưu trữ sắp đầy / đã hết dung lượng",
      cause:
        code === "SCRATCH_DISK_FULL"
          ? "Thư mục tạm SSD rơi xuống dưới ngưỡng an toàn nên các phiên ghi mới sẽ tạm chuyển về thư mục lưu chính."
          : "Dung lượng trống rơi xuống dưới ngưỡng an toàn nên hệ thống tạm dừng ghi hình mới để tránh hỏng file MP4.",
      steps: [
        "Chạy Dọn rác hệ thống (chỉ xóa cache tạm, file preview cũ và dữ liệu an toàn).",
        "Chạy Auto-Prune để giải phóng video cũ chưa ghim nếu bạn đã cấu hình giới hạn thư mục.",
        "Hoặc mở thư mục lưu trữ để dọn/di chuyển bớt file lớn.",
      ],
      severity: "error",
      actions: [
        {
          id: "clean_junk",
          label: "Dọn rác hệ thống",
          primary: true,
          requiresConfirm: true,
          confirmTitle: "Dọn rác hệ thống ngay?",
          confirmMessage:
            "Hệ thống sẽ dọn cache phân tích cũ, thumbnail/asset mồ côi và file tạm hết hạn. Không xóa video đã ghi trong thư viện.",
        },
        {
          id: "run_auto_prune",
          label: "Chạy Auto-Prune",
          requiresConfirm: true,
          confirmTitle: "Chạy Auto-Prune giải phóng dung lượng?",
          confirmMessage:
            "Hệ thống chỉ xóa video thô cũ chưa ghim (bỏ qua video đã ghim, đã chỉnh sửa, hoặc đang xuất). Bạn có muốn tiếp tục?",
        },
        { id: "open_save_folder", label: "Mở thư mục lưu" },
      ],
    };
  }

  if (
    code === "FINALIZE_FAIL" ||
    code === "FINALIZE_EMPTY_SEGMENTS" ||
    code === "FINALIZE_PARTIAL_FAILURE" ||
    code === "FINALIZE_SKIPPED_KEEP_TMP" ||
    code === "ORPHAN_RECOVERY_FAIL" ||
    code === "REMUX_ATTEMPT_FAIL" ||
    code === "MP4_REMUX_FALLBACK_MKV" ||
    code === "AUTO_SPLIT_FAIL"
  ) {
    return {
      matchedRule: true,
      title: "Lỗi đóng gói MP4 / còn phiên tạm (.ts)",
      cause:
        "Một phiên ghi hình kết thúc đột ngột (mất mạng, tắt app, hoặc đoạn .ts lỗi header) khiến FFmpeg chưa ghép xong thành MP4.",
      steps: [
        "Bấm 'Khôi phục phiên .ts mồ côi' để hệ thống quét lại và đóng gói các đoạn video còn nguyên.",
        "Đảm bảo ổ đĩa còn đủ dung lượng trống và FFmpeg hoạt động bình thường.",
      ],
      severity: input.level === "error" ? "error" : "warn",
      actions: [
        {
          id: "recover_orphaned_sessions",
          label: "Khôi phục phiên .ts mồ côi",
          primary: true,
        },
        { id: "open_save_folder", label: "Mở thư mục lưu" },
        { id: "install_ffmpeg", label: "Cập nhật FFmpeg" },
      ],
    };
  }

  // Domain 6: Video Editor & Remote Notifications
  if (
    code === "EDITOR_EXPORT_FAIL" ||
    code === "EDITOR_FFMPEG_FAIL" ||
    code === "EDITOR_PROBE_FAIL" ||
    code === "EDITOR_PROXY_FAIL"
  ) {
    return {
      matchedRule: true,
      title: "Lỗi xử lý / xuất video trong Trình chỉnh sửa",
      cause:
        "FFmpeg gặp lỗi khi mã hóa video, thiếu dung lượng tạm, hoặc encoder phần cứng không tương thích với file nguồn.",
      steps: [
        "Bấm 'Thử xuất lại tác vụ' nếu có tác vụ nằm trong hàng đợi.",
        "Nếu vẫn lỗi, thử cập nhật FFmpeg hoặc kiểm tra lại dung lượng ổ đĩa.",
      ],
      severity: input.level === "error" ? "error" : "warn",
      actions: [
        ...(jobId
          ? [
              {
                id: "retry_export_job" as const,
                label: "Thử xuất lại tác vụ",
                primary: true,
                targetJobId: jobId,
              },
            ]
          : []),
        {
          id: "install_ffmpeg",
          label: "Cập nhật FFmpeg",
          primary: !jobId,
        },
        { id: "open_save_folder", label: "Mở thư mục lưu" },
      ],
    };
  }

  if (code === "CLOUD_UPLOAD_FAIL") {
    return {
      matchedRule: true,
      title: "Tải video lên Google Drive thất bại",
      cause:
        "Kết nối mạng bị gián đoạn, phiên rclone hết hạn, Drive hết dung lượng hoặc thư mục đích chưa được kết nối.",
      steps: [
        "Kiểm tra lại kết nối mạng / Proxy và dung lượng trống trên Google Drive.",
        "Vào Cài đặt → Đồng bộ Cloud để kiểm tra lại trạng thái rclone / thư mục Google Drive Desktop.",
        "Sau khi ổn định, mở hàng đợi tải lên để bấm thử lại tác vụ.",
      ],
      severity: input.level === "error" ? "error" : "warn",
      actions: [
        { id: "open_settings_network", label: "Mở Cài đặt Mạng & Proxy" },
        { id: "open_save_folder", label: "Mở thư mục lưu" },
      ],
    };
  }

  if (
    code === "NOTIFY_TG_FAIL" ||
    code === "NOTIFY_DISCORD_FAIL" ||
    code === "NOTIFY_WEBHOOK_FAIL"
  ) {
    const target =
      code === "NOTIFY_TG_FAIL"
        ? "telegram"
        : code === "NOTIFY_DISCORD_FAIL"
        ? "discord"
        : "customWebhook";
    const name =
      target === "telegram"
        ? "Telegram"
        : target === "discord"
        ? "Discord"
        : "Webhook";
    return {
      matchedRule: true,
      title: `Gửi thông báo ${name} thất bại`,
      cause:
        "Token Bot, Chat ID hoặc Webhook URL không đúng, đã bị thu hồi, hoặc mạng không kết nối được tới máy chủ thông báo.",
      steps: [
        `Bấm 'Gửi thử lại ${name}' để kiểm tra kết nối hiện tại.`,
        "Mở Cài đặt → Thông báo để kiểm tra lại Token / URL và quyền gửi tin nhắn.",
      ],
      severity: "warn",
      actions: [
        {
          id: "test_notification",
          label: `Gửi thử lại ${name}`,
          primary: true,
          notificationTarget: target,
        },
        { id: "open_settings_notifications", label: "Mở Cài đặt Thông báo" },
      ],
    };
  }

  // Fallback for unmatched warn/error
  if (input.level === "error" || input.level === "warn") {
    return {
      matchedRule: false,
      title: input.level === "error" ? "Sự cố cần kiểm tra" : "Cảnh báo hệ thống",
      cause:
        "Chưa có quy tắc tự sửa chuyên biệt cho mã sự kiện này. Bạn có thể mở phần 'Chi tiết kỹ thuật' bên dưới hoặc chạy Quét sức khỏe hệ thống.",
      steps: [
        "Kiểm tra nhanh công cụ, dung lượng ổ đĩa và mạng bằng nút 'Quét sức khỏe hệ thống'.",
        "Nếu lỗi lặp lại, hãy sao chép báo cáo .md hoặc mở Chi tiết kỹ thuật để xem stderr gốc.",
      ],
      severity: input.level,
      actions: [
        { id: "refresh_engines", label: "Kiểm tra công cụ" },
        { id: "recheck_all_channels", label: "Quét lại tất cả kênh" },
      ],
    };
  }

  return {
    matchedRule: false,
    title: "Sự kiện hoạt động bình thường",
    cause: "Đây là nhật ký thông tin vận hành của hệ thống.",
    steps: [],
    severity: "info",
    actions: [],
  };
}

export function groupConsecutiveEntries(
  entries: ActivityLogEntry[]
): GroupedLogEntry[] {
  const result: GroupedLogEntry[] = [];
  for (const entry of entries) {
    const key = [
      entry.level,
      entry.category,
      entry.stage,
      entry.errorCode ?? "",
      entry.channelId ?? "",
      entry.summary,
    ].join("|");
    const last = result[result.length - 1];
    if (last && last.key === key) {
      last.repeatCount += 1;
      last.firstTs = entry.ts;
    } else {
      result.push({
        key,
        entry,
        repeatCount: 1,
        firstTs: entry.ts,
        latestTs: entry.ts,
      });
    }
  }
  return result;
}
