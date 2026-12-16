---
name: release-streamvault
description: >-
  Quy trình chuẩn để kiểm tra, tăng version, commit, gắn tag và đẩy bản cập nhật
  StreamVault lên GitHub Actions để tạo Draft Release tự động (NSIS + .sig +
  latest.json). Kích hoạt khi người dùng yêu cầu "release bản mới", "tạo bản
  update", "phát hành phiên bản mới", hoặc "push code và tạo release".
---

# Quy trình phát hành bản cập nhật StreamVault

Sử dụng quy trình này mỗi khi người dùng đã hoàn thành tính năng/sửa lỗi mới và muốn đóng gói, đẩy code lên GitHub và phát hành bản cập nhật cho `MenBoyBMN/Stream_Vault`.

## Các bước thực hiện

1. **Kiểm tra trạng thái Git & thay đổi hiện tại**
   - Chạy `git status`, `git branch --show-current`, và xem các tag gần nhất (`git tag --sort=-v:refname | Select-Object -First 5`) cùng thay đổi kể từ tag cuối (`git log <last-tag>..HEAD --oneline` và `git diff --stat`).
   - Đảm bảo **không** có file nhạy cảm (khóa ký `.key`, cookies, `.env`, v.v.) nằm trong danh sách sẽ commit.

2. **Chạy kiểm tra chất lượng trước khi phát hành**
   - Chạy lần lượt bằng PowerShell:
     - `npm run build` (`tsc --noEmit && vite build`)
     - `npm test` (`vitest run`)
     - `npm run lint` (`eslint src`)
     - `Push-Location src-tauri; cargo check; Pop-Location`
   - Nếu có lỗi ở bất kỳ bước nào, dừng lại sửa và kiểm tra lại trước khi nâng version.

3. **Xác định và đồng bộ số version (`X.Y.Z`)**
   - Nếu người dùng không chỉ định số version cụ thể, mặc định tăng bản **patch** (ví dụ `0.1.8` → `0.1.9`).
   - Cập nhật đồng bộ `X.Y.Z` tại cả 3 file:
     - `package.json` (`"version": "X.Y.Z"`)
     - `src-tauri/tauri.conf.json` (`"version": "X.Y.Z"`)
     - `src-tauri/Cargo.toml` (`version = "X.Y.Z"`)
   - Chạy nhanh `Push-Location src-tauri; cargo check; Pop-Location` để `src-tauri/Cargo.lock` tự cập nhật đúng version mới của package `streamvault`.

4. **Commit, tạo tag và Push lên GitHub**
   - Đảm bảo tag đúng định dạng `vX.Y.Z` khớp tuyệt đối với `"version"` trong `src-tauri/tauri.conf.json` (vì `.github/workflows/release.yml` dùng `tagName: v__VERSION__`).
   - Thực hiện trong PowerShell:
     ```powershell
     git add -A
     git commit -m "chore(release): vX.Y.Z"
     git tag vX.Y.Z
     git push origin HEAD --tags
     ```

5. **Tổng hợp Changelog & Hướng dẫn bước cuối**
   - Dựa trên lịch sử commit và diff thực tế từ phiên bản trước, viết sẵn một bản **Changelog tiếng Việt ngắn gọn, rõ ràng** để người dùng dán vào Release Notes.
   - Thông báo cho người dùng biết GitHub Actions (`.github/workflows/release.yml`) đã được kích hoạt để build bộ cài NSIS (`.exe`), ký bằng `TAURI_SIGNING_PRIVATE_KEY` và tạo `latest.json` trong **Draft Release** trên `https://github.com/MenBoyBMN/Stream_Vault/releases`.
   - Nhắc người dùng vào GitHub Releases → mở bản Draft `StreamVault vX.Y.Z` → dán Changelog → bấm **Publish release** (trừ khi workflow đã đổi sang `releaseDraft: false`).

## Lưu ý khi người dùng yêu cầu build local có chữ ký
- Nếu người dùng muốn build file cài đặt local trên máy Windows (`npm run tauri build`), dùng khóa ký ngoài repo:
  ```powershell
  $env:TAURI_SIGNING_PRIVATE_KEY = "$env:USERPROFILE\.tauri\streamvault.key"
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
  npm run tauri build
  ```
- **Tuyệt đối không** in, đọc ra màn hình, hoặc commit nội dung file private key `streamvault.key`.
