<p align="center">
  <img src="assets/icons/hicolor/128x128/apps/tubelite.png" alt="TubeLite Icon" width="112" height="112"/>
</p>

<h1 align="center">TubeLite</h1>

<p align="center">
  <strong>Ứng dụng xem YouTube siêu nhẹ cho Linux viết bằng Rust, tích hợp chặn quảng cáo chuẩn uBlock Origin &amp; AdGuard.</strong>
</p>

---

## Tính năng chính

- **Siêu nhẹ, khởi động tức thì**: Viết hoàn toàn bằng Rust sử dụng trực tiếp GTK3 + WebKit2GTK 4.1 của hệ thống — không Electron, không Chromium nhúng nặng nề.
- **Chặn quảng cáo 3 lớp theo chuẩn uBlock Origin & AdGuard**:
  1. **Tầng mạng (WebKit Content Blocker)**: Phân tích cú pháp filter uBlock Origin (`uAssets`) và AdGuard (`AdGuard Base + Tracking`) sang bộ lọc bytecode C++ của WebKit2GTK.
  2. **Tầng giao diện (Cosmetic CSS)**: Ẩn hoàn toàn thẻ quảng cáo tài trợ, banner masthead, quảng cáo trong feed và hộp thoại nhắc tắt adblock.
  3. **Tầng luồng video (Scriptlets `json-prune` / `set-constant`)**: Tiêm ở `document_start` để gọt `adPlacements`, `playerAds`, `adSlots`, kết hợp tự bỏ qua dự phòng nếu có quảng cáo lọt qua.
- **Chuyển đổi & đồng bộ bộ lọc tức thì**: Chọn **uBlock Origin**, **AdGuard**, hoặc **Tắt** ngay trên thanh tiêu đề; bấm **Cập nhật bộ lọc mới nhất** để tải danh sách chính thức từ GitHub uBlock Origin / AdGuard.
- **Giao diện Dark Mode đồng bộ YouTube (`#0F0F0F`)**: Thanh tiêu đề tối giản không nháy trắng lúc mở, bộ icon SVG sắc nét đầy đủ mọi cỡ `hicolor` (`16px`–`512px` + vector SVG), lưu phiên đăng nhập YouTube & kênh đăng ký bền vững.
- **Toàn màn hình tự nhiên & phím tắt đầy đủ**: Tự ẩn thanh tiêu đề khi bật fullscreen trong trình phát YouTube.

## Phím tắt

| Phím tắt | Chức năng |
|---|---|
| `Alt + Left` / `Alt + Right` | Quay lại / Tiến tới |
| `Ctrl + R` hoặc `F5` | Tải lại trang |
| `Ctrl + H` hoặc `Alt + Home` | Về trang chủ YouTube |
| `Ctrl + L` | Tập trung con trỏ vào thanh tìm kiếm YouTube |
| `F11` | Bật / tắt toàn màn hình |
| `Ctrl + Q` | Thoát ứng dụng |

## Yêu cầu hệ thống

Cài đặt thư viện phát triển GTK3 + WebKit2GTK 4.1 và Rust toolchain:

- **Arch Linux / Manjaro / CachyOS**:
  ```bash
  sudo pacman -S rust gtk3 webkit2gtk-4.1 curl
  ```
- **Ubuntu / Debian / Mint**:
  ```bash
  sudo apt install build-essential curl libgtk-3-dev libwebkit2gtk-4.1-dev pkg-config
  ```
- **Fedora**:
  ```bash
  sudo dnf install rust cargo gtk3-devel webkit2gtk4.1-devel curl
  ```

## Cài đặt & Chạy

```bash
git clone https://github.com/Reno-666/tubelite.git
cd tubelite
chmod +x install.sh
./install.sh
```

Script `install.sh` sẽ biên dịch bản `--release` tối ưu dung lượng và cài đặt:
- Binary vào `~/.local/bin/tubelite`
- File khởi chạy desktop vào `~/.local/share/applications/tubelite.desktop`
- Đầy đủ bộ icon SVG & PNG (`16x16` đến `512x512`) vào `~/.local/share/icons/hicolor/`

Gỡ cài đặt:
```bash
./uninstall.sh
```

## Kiểm thử

```bash
cargo test
```

## Giấy phép

MIT License — xem [LICENSE](LICENSE).
