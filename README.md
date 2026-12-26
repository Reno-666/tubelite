<p align="center">
  <img src="assets/icons/hicolor/128x128/apps/tubelite.png" alt="TubeLite Icon" width="112" height="112"/>
</p>

<h1 align="center">TubeLite</h1>

<p align="center">
  <strong>Ứng dụng xem YouTube giao diện native riêng siêu nhẹ cho Linux viết bằng Rust, tích hợp chặn quảng cáo chuẩn uBlock Origin &amp; AdGuard.</strong>
</p>

---

## Tính năng chính

- **Giao diện Native Rust riêng biệt (không phải trình duyệt bọc web)**:
  - Sidebar điều hướng riêng: **Trang chủ**, **Âm nhạc**, **Trò chơi**, **Công nghệ**, **Kênh đăng ký**, **Video đã xem**, **Xem sau**.
  - Thanh tìm kiếm native dạng pill (`Ctrl+L`), dãy chip lọc danh mục, lưới thẻ video 16:9 tải ảnh bất đồng bộ có cache đĩa, và trang xem video 2 cột kèm danh sách **Tiếp theo**.
  - Thư viện cá nhân (Kênh đăng ký qua YouTube RSS chính thức, Lịch sử xem, Xem sau) lưu cục bộ không cần đăng nhập tài khoản Google.
- **Chặn quảng cáo 2 tầng chuẩn uBlock Origin & AdGuard**:
  1. **Tầng dữ liệu Native Rust**: Tự động lọc sạch thẻ tài trợ (`adSlotRenderer`, `promotedSparklesWebRenderer`, `inFeedAdLayoutRenderer`...) khi tải dữ liệu YouTube InnerTube.
  2. **Tầng trình phát video không viền (Player-Only 16:9)**: Biên dịch bộ lọc **uBlock Origin (`uAssets`)** hoặc **AdGuard (`AdGuard Base + Tracking`)** sang `WebKitUserContentFilterStore` (C++) kết hợp Cosmetic CSS và Scriptlets `json-prune` / `set-constant`, phát mượt mọi video 1080p/4K sạch quảng cáo.
- **Chuyển đổi & cập nhật bộ lọc tức thì**: Đổi qua lại **uBlock Origin**, **AdGuard**, hoặc **Tắt** ngay trên thanh tiêu đề; bấm **Cập nhật bộ lọc mới nhất** để đồng bộ danh sách chính thức.
- **Đầy đủ icon Linux (`hicolor`)**: Icon SVG gốc + 8 cỡ PNG (`16px`–`512px`), 20 icon SVG đồng nhất cho toàn bộ giao diện, file `.desktop` cài đặt sẵn sàng cho KDE Plasma / GNOME / Hyprland.

## Phím tắt

| Phím tắt | Chức năng |
|---|---|
| `Ctrl + L` | Tập trung con trỏ vào thanh tìm kiếm |
| `Alt + Left` | Quay lại danh sách video từ trang xem |
| `Ctrl + H` | Về Trang chủ |
| `Ctrl + R` hoặc `F5` | Làm mới danh sách / tải lại video |
| `F11` | Bật / tắt toàn màn hình |
| `Ctrl + Q` | Thoát ứng dụng |

## Yêu cầu hệ thống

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
