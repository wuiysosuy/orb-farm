# 🟣 Orb Farm — farm Discord Orbs bằng quest

Ứng dụng desktop chạy bằng **Rust**: đọc danh sách nhiệm vụ (quest) trên Discord, nhận nhiệm vụ, tự gửi tiến độ (heartbeat) cho đủ thời gian yêu cầu rồi nhận thưởng **Orbs** — đúng như các thẻ quest trong ảnh bạn gửi.

> ⚠️ **Đọc trước khi dùng.** Công cụ này gửi request bằng *token người dùng* (self-bot), tức là tự động hoá tài khoản — vi phạm [Điều khoản Discord](https://discord.com/terms). Discord có thể hạn chế hoặc khoá tài khoản của bạn. Đây là dự án học tập, bạn tự chịu trách nhiệm. Đừng dùng trên tài khoản chính nếu bạn không muốn mạo hiểm.

![Giao diện Orb Farm](docs/screenshot.png)

---

## ⚡ Tải nhanh (không cần cài gì)

1. Vào **[Releases](https://github.com/wuiysosuy/orb-farm/releases/latest)** → tải `OrbFarm.exe`.
2. Chạy file — trình duyệt tự mở giao diện tại `http://127.0.0.1:7734`.
3. Dán token Discord **một lần duy nhất**; app tự lưu vào `%APPDATA%\OrbFarm`, lần sau mở là tự đăng nhập.

> Chỉ chạy trên Windows 10/11 64-bit. Muốn tự build từ mã nguồn thì xem mục [Build](#build) bên dưới.

---

## Tính năng

- 🎯 Liệt kê toàn bộ quest đang mở: game, nhà phát hành, số Orbs, loại nhiệm vụ, thời gian còn lại.
- ✅ Nhận nhiệm vụ (enroll) bằng 1 nút.
- 🕒 **Tự farm**: gửi heartbeat mỗi ~45–55 giây, server Discord tự cộng dồn thời gian chơi; đủ 15 phút thì tự nhận thưởng.
- 🎬 Hỗ trợ quest **xem video** (video-progress) và **chơi trên PC** (PLAY_ON_DESKTOP, PLAY_ACTIVITY).
- 🧺 **Hàng đợi**: farm lần lượt nhiều nhiệm vụ, tự chuyển sang nhiệm vụ kế tiếp.
- 📜 Nhật ký hoạt động, lưu token cục bộ, giao diện tiếng Việt.

## Cách lấy token

1. Mở **Discord desktop** → nhấn `Ctrl + Shift + I`.
2. Vào tab **Console**, dán:

```js
(webpackChunkdiscord_app.push([[''],{},e=>{m=[];for(let c in e.c)if(e.c[c])m.push(e.c[c])}]),m).find(m=>m?.exports?.default?.getToken!==void 0).exports.default.getToken()
```

3. Copy chuỗi token in ra → dán vào app.

![Màn hình đăng nhập](docs/login.png)

Token được lưu tại `%APPDATA%\OrbFarm\config.json`. Xoá file này (hoặc bấm **Đăng xuất**) để xoá token.

## Build

Yêu cầu: Rust (stable) + một linker C.

```powershell
# Cài Rust (nếu chưa có)
winget install Rustlang.Rustup

# Build bản phát hành
cargo build --release

# Chạy
.\target\release\orb-farm.exe
```

App mở trình duyệt tại `http://127.0.0.1:7734` (tự đổi cổng nếu bận).

Tham số:

| Tham số | Ý nghĩa |
|---|---|
| `--port 8080` | Dùng cổng chỉ định |
| `--headless` | Không tự mở trình duyệt |
| `--demo` | Chạy giao diện với dữ liệu mẫu (không gọi Discord) |

### Build trên Windows không có Visual Studio

Nếu chưa có MSVC, dùng toolchain GNU:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
rustup default stable-x86_64-pc-windows-gnu
# tải MinGW-w64 (winlibs) và thêm thư mục bin vào PATH, ví dụ:
#   C:\tools\mingw64\bin
cargo build --release
```

### Ghi chú khi thư mục project có dấu tiếng Việt

Linker `ld.exe` của MinGW không mở được đường dẫn chứa ký tự Unicode, nên nếu project nằm trong thư mục kiểu `HOÀNG NGU` hãy build qua `build.ps1` (script tự đặt `CARGO_TARGET_DIR` sang thư mục ASCII rồi copy exe về `dist\OrbFarm.exe`):

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1
.\run.bat
```

## Giao diện

- Thẻ mỗi quest hiển thị màu gradient riêng lấy từ Discord, icon game, số Orbs, thanh tiến độ `đã farm / mục tiêu`.
- Nút **Farm ngay**: nhận nhiệm vụ (nếu chưa) → chạy heartbeat → tự nhận thưởng khi đủ.
- **Farm tất cả**: xếp mọi quest farm được vào hàng đợi, chạy lần lượt.
- **Nhật ký** ở cuối trang ghi lại từng bước (nhận quest, mỗi lần heartbeat, nhận thưởng, lỗi…).

## Cơ chế hoạt động (tóm tắt kỹ thuật)

| Bước | Endpoint |
|---|---|
| Kiểm tra token | `GET /api/v9/users/@me` |
| Danh sách quest | `GET /api/v9/quests/@me` |
| Nhận nhiệm vụ | `POST /api/v9/quests/{id}/enroll` |
| Báo tiến độ chơi | `POST /api/v9/quests/{id}/heartbeat` `{application_id, terminal}` |
| Báo tiến độ video | `POST /api/v9/quests/{id}/video-progress` `{timestamp}` |
| Nhận thưởng | `POST /api/v9/quests/{id}/claim-reward` |

Heartbeat được server cộng dồn theo thời gian thực giữa 2 lần gọi (tối đa 2 phút/lần), nên không cần cài game hay bật game thật. Header bắt buộc có `User-Agent` chứa `Electron/x` và `X-Super-Properties` — app đã gắn sẵn.

> **Vì sao phải có `client_build_number`?** Discord chỉ trả danh sách quest cho client có build number đủ mới. Build 350.000 trả về danh sách rỗng, 450.000 trả về đủ quest (đã kiểm chứng). Nếu một ngày app lại hiện 0 nhiệm vụ, hãy tăng `CLIENT_BUILD` trong `src/api.rs` — app cũng tự thử lại với build dự phòng `999_999` khi danh sách rỗng.

## Xử lý sự cố

| Hiện tượng | Cách xử lý |
|---|---|
| `HTTP 401: Token không hợp lệ` | Token hết hạn/đăng xuất — lấy token mới. |
| `HTTP 429` | Bị rate-limit, app tự chờ và thử lại. |
| Heartbeat không tăng tiến độ | Quest có thể đã hết hạn, hoặc Discord đổi API — xem Nhật ký để biết mã lỗi. |
| Không thấy quest | Bấm **Làm mới**; quest chỉ hiện khi tài khoản đủ điều kiện (khu vực, thời gian). |
| Danh sách vẫn 0 dù tài khoản có quest | Discord đã nâng ngưỡng build client → tăng `CLIENT_BUILD` trong `src/api.rs` rồi build lại. |
| Progress đứng ở 0 sau 3 nhịp | Xem Nhật ký: `403` = chưa nhận quest, `401` = token/UA sai. |
| Cổng bận | App tự nhảy cổng 7734→7760, xem dòng “Mở: …” ở console. |

## Cấu trúc mã nguồn

```
src/
  main.rs     khởi động server cục bộ + mở trình duyệt
  api.rs      client Discord (header, token, các endpoint quest)
  model.rs    parse JSON quest → QuestView (màu, Orbs, task, tiến độ)
  engine.rs   hàng đợi farm, heartbeat/video loop, lưu token
  server.rs   HTTP server + API cho UI (khoá phiên x-orb-key)
web/
  index.html  toàn bộ giao diện (HTML/CSS/JS, không cần build frontend)
```

## Giấy phép

MIT — chỉ dùng cho mục đích học tập.
