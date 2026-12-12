# StreamVault

<p align="center">
  <strong>Ứng dụng desktop chạy ngầm theo dõi & tự động ghi hình livestream đa nền tảng</strong>
</p>

<p align="center">
  <img alt="Tauri v2" src="https://img.shields.io/badge/Tauri-v2-24C8D8?logo=tauri&logoColor=white" />
  <img alt="React 19" src="https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2021-orange?logo=rust&logoColor=white" />
  <img alt="Platform" src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20(x64)-0078D6?logo=windows&logoColor=white" />
  <img alt="License: MIT" src="https://img.shields.io/badge/License-MIT-green.svg" />
</p>

---

**StreamVault** là ứng dụng desktop xây dựng trên **Tauri v2 (Rust + React/TypeScript)**, giúp bạn theo dõi nhiều kênh livestream cùng lúc ở chế độ chạy ngầm (System Tray) và tự động ghi hình từ đầu đến cuối ngay khi kênh phát sóng.

---

## Tính năng chính

- **Theo dõi tự động & Thêm kênh hàng loạt**:
  - Hỗ trợ thêm từng URL hoặc dán danh sách nhiều URL cùng lúc (`Thêm hàng loạt`), tự động chuẩn hóa đường dẫn và nhận diện nền tảng.
  - Tìm kiếm nhanh, lọc theo nền tảng hoặc trạng thái (đang quay, đang theo dõi, tạm dừng / cần chú ý).
- **Ghi hình thông minh & Tự nối luồng (Grace Period)**:
  - Sử dụng `FFmpeg` với chế độ stream copy (`-c copy`) ghi thành phân đoạn HLS tạm (`.ts`), tối ưu CPU và tránh hỏng file nếu mất điện/rớt mạng.
  - Khi luồng bị ngắt tạm thời hoặc streamer tạm vắng (`GraceWait`), ứng dụng giữ phiên trong khoảng thời gian chờ cấu hình (mặc định `240s`) và tự động nối tiếp vào cùng phiên.
  - Khi kết thúc, tự động đóng gói sang `.mp4` (với `+faststart`), tự động fallback sang `.mkv` nếu codec không tương thích MP4.
- **Xem trực tiếp tiến độ đang quay (Live Preview) & Thư viện**:
  - Tích hợp local HTTP server (`Axum` trên `127.0.0.1`) phát trực tiếp phân đoạn HLS vừa ghi qua `hls.js` ngay trong ứng dụng, kèm nút **Về Live** khi tua lùi.
  - Tab **Thư viện** quản lý toàn bộ video đã quay, hỗ trợ xem lại, mở nhanh trong Windows Explorer hoặc xóa file.
- **Chạy ngầm System Tray & Chế độ kín đáo (Discreet Mode)**:
  - Đóng cửa sổ (`X`) sẽ thu nhỏ xuống khay hệ thống Windows mà vẫn tiếp tục theo dõi & ghi hình.
  - Tùy chọn khởi động ngầm cùng Windows (`--minimized` qua Windows Registry).
  - Chế độ kín đáo tắt tiếng mặc định khi mở trình phát xem trước/thư viện và không hiển thị thông báo nổi.
- **Định tuyến Engine & Tùy biến theo nền tảng**:
  - Hỗ trợ chọn engine theo từng kênh (`Auto`, `yt-dlp`, `Streamlink`, `FFmpeg trực tiếp`) và giới hạn độ phân giải (`1080p`, `720p`, `480p`, `360p`), ưu tiên codec H.264 để phát mượt trên trình phát nhúng và MP4.
  - Cấu hình riêng cho từng nền tảng: đọc Cookie trực tiếp từ trình duyệt (`Chrome`, `Edge`, `Firefox`, `Brave`) hoặc file `cookies.txt`, Proxy (`HTTP`/`SOCKS5`), và giả lập TLS Chrome (`--impersonate chrome`).
- **Bảo vệ chống Rate-limit & Dung lượng ổ đĩa**:
  - Quét luân phiên có jitter ngẫu nhiên, giới hạn số luồng kiểm tra đồng thời theo từng nền tảng (`Semaphore`) và ngưỡng quét tối thiểu theo nền tảng.
  - Giới hạn số kênh ghi song song tối đa (`1–20`) và tự động dừng ghi an toàn khi dung lượng trống ổ đĩa xuống dưới ngưỡng cài đặt.
- **Video Studio (NLE) & Dọn rác thông minh**:
  - Cắt ghép, tua/kéo scrub thời gian thực, hỗ trợ tạo Proxy 720p mượt, nhích từng frame (`,` / `.`) và xuất MP4 trực tiếp trong app.
  - Bộ **Dọn rác & Cache hệ thống** trong Cài đặt giúp dọn Proxy cũ (> 7 ngày khi tự động), job xuất lỗi, phiên quay rỗng và thumbnail/ảnh kênh mồ côi.
- **Chia sẻ danh sách kênh (Nạp / Xuất)**:
  - Hỗ trợ **Xuất** danh sách kênh (kèm cấu hình riêng và tùy chọn ảnh đại diện) thành file `.json` hoặc mã chia sẻ, và **Nạp** lại trên máy khác với xem trước & kiểm tra trùng URL.

---

## Nền tảng hỗ trợ

StreamVault nhận diện sẵn **25 loại nền tảng / nguồn phát**:

| Nhóm | Nền tảng |
| :--- | :--- |
| **Phổ biến & Gaming** | YouTube, Twitch, Kick, Rumble, Trovo, VK Play Live |
| **Mạng xã hội** | TikTok Live, Facebook Live, Instagram Live, X / Twitter |
| **Châu Á** | Bigo Live, Bilibili Live, Douyin Live, Huya, Douyu, SOOP (AfreecaTV), TwitCasting, NicoNico Live |
| **Cam / 18+** | Chaturbate, Stripchat, BongaCams, CAM4, CamSoda |
| **Trực tiếp & Khác** | Luồng trực tiếp (`.m3u8`, `.flv`, `rtmp://`, `rtmps://`, `rtsp://`), Trang khác (`yt-dlp` Generic) |

---

## Yêu cầu hệ thống & Công cụ cần thiết

### Hệ điều hành
- **Windows 10 / 11 (x64)** (tính năng System Tray, mở thư mục Explorer `/select`, chạy nền không hiện cửa sổ console và Auto-start Registry được thiết kế cho Windows).

### Công cụ runtime khi sử dụng app
1. **FFmpeg (`ffmpeg.exe`)** — **Bắt buộc**:
   - Cài đặt và thêm `ffmpeg.exe` vào biến môi trường `PATH` (hoặc đặt tại `%APPDATA%\com.streamvault.desktop\tools\ffmpeg.exe`).
   - Có thể cài nhanh trên Windows qua `winget`:
     ```powershell
     winget install Gyan.FFmpeg
     ```
2. **yt-dlp (`yt-dlp.exe`)** — **Khuyến nghị / Bắt buộc cho đa số nền tảng**:
   - Có thể bấm nút **"Tải yt-dlp.exe tự động"** ngay trong giao diện **Cài đặt** của StreamVault (ứng dụng sẽ tải bản phát hành chính thức mới nhất từ GitHub Releases về thư mục dữ liệu ứng dụng), hoặc tự thêm vào `PATH`.
3. **Streamlink (`streamlink.exe`)** — **Tùy chọn**:
   - Dùng làm engine ưu tiên cho một số nền tảng (như Trovo) hoặc làm công cụ dự phòng khi `yt-dlp` gặp lỗi.

---

## Cài đặt & Build từ mã nguồn

### Yêu cầu môi trường phát triển
- [Node.js](https://nodejs.org/) (khuyến nghị v18+ hoặc v20+)
- [Rust & Cargo](https://rustup.rs/) (stable toolchain)
- [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) (Desktop development with C++)
- WebView2 Runtime (thường đã cài sẵn trên Windows 10/11)

### Các bước chạy & build

1. **Clone repository:**
   ```bash
   git clone https://github.com/MenBoyBMN/Stream_Vault.git
   cd Stream_Vault
   ```

2. **Cài đặt dependencies frontend:**
   ```bash
   npm install
   ```

3. **Chạy chế độ phát triển (Dev mode):**
   ```bash
   npm run tauri dev
   ```

4. **Build bản phát hành (Production installer `.msi` & `.exe`):**
   ```bash
   npm run tauri build
   ```
   File thực thi và bộ cài đặt sau khi build sẽ nằm trong:
   - `src-tauri/target/release/streamvault.exe`
   - `src-tauri/target/release/bundle/msi/`
   - `src-tauri/target/release/bundle/nsis/`

5. **Chạy unit test (Rust):**
   ```bash
   cd src-tauri
   cargo test
   ```
   > Lưu ý: Một bài test E2E trong `preview_server.rs` yêu cầu có sẵn `ffmpeg.exe` trong `PATH`.

---

## Hướng dẫn sử dụng nhanh

1. **Kiểm tra công cụ**: Vào tab **Cài đặt** → kiểm tra trạng thái `yt-dlp`, `FFmpeg`, `Streamlink`. Nếu chưa có `yt-dlp.exe`, nhấn **Tải yt-dlp.exe tự động**.
2. **Chọn thư mục lưu**: Thiết lập thư mục lưu video (mặc định là `Videos\StreamVault` của người dùng).
3. **Thêm kênh theo dõi**: Tại tab **Theo dõi**, nhấn **Thêm kênh** để dán 1 URL hoặc chuyển sang chế độ **Thêm hàng loạt** (mỗi dòng 1 URL).
4. **Cấu hình nâng cao (nếu cần)**:
   - Với các nền tảng yêu cầu đăng nhập hoặc giới hạn độ tuổi/vùng (như TikTok, Facebook, Instagram, Douyin, YouTube hội viên...), vào **Cài đặt → Cấu hình riêng theo từng nền tảng** để chọn trình duyệt đọc Cookie, chọn file `cookies.txt`, hoặc điền Proxy.
   - Bật **Giả lập TLS trình duyệt Chrome** để giảm lỗi chặn bot ở một số nền tảng.
5. **Xem lại & Quản lý**: Video sau khi hoàn tất được tổ chức theo cấu trúc `<save_dir>/<platform>/<channel>/<YYYY-MM-DD_HH-MM-SS>_p<part>.mp4` và hiển thị trong tab **Thư viện**.

---

## Kiến trúc & Cấu trúc thư mục

```text
├── src/                        # Frontend React + TypeScript + Tailwind CSS v4
│   ├── components/             # UI Components (Sidebar, ChannelCard, AddChannelModal, PreviewModal, LibraryView, SettingsView)
│   ├── lib/                    # IPC wrapper gọi Tauri commands & hàm định dạng
│   └── types/                  # TypeScript types đồng bộ với Rust models
├── src-tauri/                  # Backend Rust & cấu hình Tauri v2
│   ├── capabilities/           # Quyền Tauri window / dialog / tray
│   ├── icons/                  # Biểu tượng ứng dụng
│   ├── src/
│   │   ├── lib.rs              # Khởi tạo Tauri app, System Tray, SQLite & monitor loop
│   │   ├── commands.rs         # Tauri IPC commands cho Frontend
│   │   ├── monitor.rs          # Vòng lặp theo dõi, Semaphore, GraceWait & disk guard
│   │   ├── resolver.rs         # Kiểm tra trạng thái live & phân giải luồng (yt-dlp / Streamlink)
│   │   ├── recorder.rs         # Điều phối FFmpeg ghi HLS tạm & remux MP4/MKV
│   │   ├── editor.rs           # Video Studio NLE export, probe & proxy cache
│   │   ├── cleaner.rs          # Quét & dọn rác/cache hệ thống thông minh
│   │   ├── channel_share.rs    # Xuất & nạp gói chia sẻ kênh (.json)
│   │   ├── library_sync.rs     # Đồng bộ Thư viện với thư mục lưu & thumbnail
│   │   ├── preview_server.rs   # Axum local HTTP server phục vụ live preview & phát lại
│   │   ├── platform.rs         # Nhận diện, chuẩn hóa URL & cấu hình 25 nền tảng
│   │   ├── db.rs               # Lưu trữ SQLite (kênh, lịch sử bản ghi, cài đặt)
│   │   ├── tools.rs            # Tìm binary, tải yt-dlp, kiểm tra ổ đĩa & Windows autostart
│   │   └── models.rs           # Structs & Enums dùng chung
│   ├── Cargo.toml
│   └── tauri.conf.json
├── package.json
└── vite.config.ts
```

---

## Dữ liệu & Quyền riêng tư

- Tất cả dữ liệu (danh sách kênh, cấu hình, lịch sử bản ghi, cookie path) được lưu **hoàn toàn cục bộ** trên máy người dùng trong SQLite tại thư mục dữ liệu ứng dụng (`%APPDATA%\com.streamvault.desktop\streamvault.db`).
- Ứng dụng **không thu thập telemetry**, không gửi dữ liệu ra máy chủ trung gian ngoài các yêu cầu trực tiếp tới nền tảng phát sóng và tải `yt-dlp.exe` chính thức từ GitHub Releases khi người dùng yêu cầu.
- Nếu đóng góp mã nguồn, tuyệt đối **không commit** các file `cookies*.txt`, `.db`, `.env`, video ghi hình hoặc signing keys (đã được cấu hình loại trừ sẵn trong `.gitignore`).

---

## Đóng góp (Contributing)

Mọi đóng góp (Pull Request, báo lỗi, đề xuất hỗ trợ nền tảng mới) đều được hoan nghênh:

1. Fork repository này.
2. Tạo nhánh mới (`git checkout -b feature/ten-tinh-nang`).
3. Commit thay đổi rõ ràng và đảm bảo build/test không lỗi (`npm run build`, `cargo test`).
4. Tạo Pull Request mô tả chi tiết thay đổi của bạn.

---

## Lưu ý trách nhiệm sử dụng

Dự án được phát triển phục vụ mục đích học tập, nghiên cứu kỹ thuật và lưu trữ cá nhân hợp pháp. Người dùng tự chịu trách nhiệm tuân thủ điều khoản dịch vụ (Terms of Service), quyền riêng tư và bản quyền nội dung của các nền tảng livestream khi sử dụng phần mềm.

---

## Giấy phép (License)

Phát hành theo giấy phép [MIT License](LICENSE).
