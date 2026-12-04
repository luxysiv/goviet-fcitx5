# GoViet cho Fcitx5

Plugin [Fcitx5 for Android](https://github.com/fcitx5-android/fcitx5-android)
mang bộ gõ tiếng Việt **GoViet** (Telex) sang Fcitx5.

Repo này là một **module plugin** cho cây nguồn `fcitx5-android`, không phải
một ứng dụng bàn phím độc lập:

- **Lõi Telex bằng Rust** (`engine/`) — bản chuyển trung thành từ engine
  Kotlin thuần của [GoViet](https://github.com/luxysiv/GoViet), không phụ
  thuộc Android, có thể test trên máy tính.
- **Addon C++ Fcitx5** (`src/main/cpp/`) — nhận phím từ Fcitx5, gọi lõi Rust
  qua C ABI, quản lý preedit và commit.
- **Vỏ APK plugin** (`build.gradle.kts`, `src/main/res/`) — theo đúng mô hình
  plugin của `fcitx5-android` (giống `plugin/unikey`).

## Tính năng

- Telex đầy đủ theo hành vi của GoViet: dấu thanh, `ă â ê ô ơ ư đ`, các tổ hợp
  `ươ`, `uyê`, `oă`, ...
- Preedit hiển thị đúng dạng tiếng Việt đã bỏ dấu, có thể dùng client preedit.
- Backspace theo **grapheme cluster** (emoji, cờ, ZWJ, dấu kết hợp, ...).
- Tự động nhận lại từ tiếng Việt đang có trong văn bản xung quanh (tuỳ chọn).
- Tuỳ chọn: tắt chế độ tiếng Việt, `w` là chữ thường, kiểu đặt dấu cũ, kiểu
  preedit.
- Không có quyền mạng, không thu thập dữ liệu.

## Kiến trúc

```
Bàn phím / ứng dụng
        │  KeyEvent
        ▼
GovietEngine (C++ addon fcitx5)
        │  goviet_engine_process_key()
        ▼
goviet-core (Rust staticlib)
        │  Composer / RimeMap / OnsetMap / VietnameseUnicode
        ▼
Preedit + commit string
```

Chi tiết xem [`docs/architecture.md`](docs/architecture.md).

## Cây thư mục

```
.
├── engine/                 # crate Rust goviet-core + C ABI
│   ├── include/goviet.h
│   ├── src/
│   └── tests/
├── src/main/
│   ├── AndroidManifest.xml
│   ├── cpp/                # addon C++ + CMake + file .conf
│   └── res/                # plugin.xml, strings
├── scripts/
│   └── bootstrap.sh        # chép module vào cây fcitx5-android
├── docs/
├── build.gradle.kts
└── LICENSE                 # AGPL-3.0-or-later
```

## Yêu cầu

- Cây nguồn [fcitx5-android](https://github.com/fcitx5-android/fcitx5-android)
  đã build được (JDK 17+, Android SDK 36, NDK 28.0.13004108, CMake 3.31.6,
  `extra-cmake-modules`, `gettext`).
- Rust stable + target Android:

```bash
rustup target add \
  aarch64-linux-android \
  armv7-linux-androideabi \
  i686-linux-android \
  x86_64-linux-android
```

## Tích hợp vào fcitx5-android

Cách nhanh nhất là dùng script:

```bash
git clone https://github.com/luxysiv/goviet-fcitx5.git
./goviet-fcitx5/scripts/bootstrap.sh /đường/dẫn/fcitx5-android
```

Script sẽ:

1. chép module vào `plugin/goviet` (bỏ `.git` và `engine/target`);
2. thêm `include(":plugin:goviet")` vào `settings.gradle.kts` nếu chưa có.

Sau đó build như bình thường:

```bash
cd /đường/dẫn/fcitx5-android
./gradlew :plugin:goviet:assembleDebug
```

APK nằm ở `plugin/goviet/build/outputs/apk/debug/`. Cài APK, mở
**Fcitx5 for Android → Bàn phím → GoViet** để bật.

> **Lưu ý:** package name của plugin phải là
> `org.fcitx.fcitx5.android.plugin.goviet` (bản release) và
> `...goviet.debug` (bản debug). Đây là quy ước bắt buộc của Fcitx5 for
> Android; đừng đổi.

### Tích hợp thủ công

1. Chép toàn bộ repo (trừ `.git/`) vào `fcitx5-android/plugin/goviet/`.
2. Thêm vào `settings.gradle.kts`:

```kotlin
include(":plugin:goviet")
```

3. Build như trên.

## Phát triển lõi Rust

```bash
cd engine
cargo test
```

Trên Termux/Android, nếu linker của Rust không tìm thấy thư viện hệ thống:

```bash
RUSTFLAGS="-L native=$PREFIX/lib -C link-arg=-B$PREFIX/lib" cargo test
```

Bộ test gồm:

- `tests/golden.rs` — 699 cặp `process()` trích từ test Kotlin của GoViet
  (bỏ 9 cặp chỉ đúng khi bật tuỳ chọn không mặc định; các cặp đó nằm trong
  `tests/behavior.rs`).
- `tests/behavior.rs` — chuỗi `processKey`, backspace, adopt, các tuỳ chọn,
  grapheme cluster.
- `tests/ffi.rs` — kiểm tra C ABI mà addon C++ sử dụng.
- `tests/corpus_data.rs` — dữ liệu sinh tự động.

Build thử staticlib:

```bash
cargo build --release --lib
ls target/release/libgoviet_core.a
```

## Tuỳ chọn

Mở **Fcitx5 for Android → GoViet → Cấu hình**:

| Tuỳ chọn | Mặc định | Mô tả |
| --- | --- | --- |
| Enable Vietnamese input | bật | Tắt để gõ nguyên văn |
| Type `w` as a normal letter | tắt | `w` → `w` thay vì `ư` |
| Old tone placement | tắt | `hóa` thay vì `hoá` |
| Continue an existing Vietnamese word | tắt | Nhận lại từ đang có trong văn bản xung quanh |
| Preedit style | Underline | None / Underline / Highlight |

## Giới hạn hiện tại

- Chưa có macro / gõ tắt.
- Chưa hỗ trợ bảng mã cũ (TCVN3, VNI, VIQR...). Plugin chỉ xuất Unicode.
- Tính năng nhận lại từ xung quanh mặc định tắt vì phụ thuộc khả năng
  `deleteSurroundingText` của từng ứng dụng.
- APK cần được build trong cây `fcitx5-android`; repo này không tự build APK
  độc lập.

## Giấy phép và ghi công

- Mã nguồn: **AGPL-3.0-or-later** (xem [`LICENSE`](LICENSE)), kế thừa giấy
  phép của GoViet.
- Engine Telex được chuyển từ
  [luxysiv/GoViet](https://github.com/luxysiv/GoViet) (AGPL-3.0).
- Mô hình plugin, CMake và cách đóng gói APK tham khảo
  [fcitx5-android](https://github.com/fcitx5-android/fcitx5-android)
  (LGPL-2.1-or-later) và addon
  [fcitx5-unikey](https://github.com/fcitx/fcitx5-unikey)
  (GPL-2.0-or-later).
- Fcitx5: [fcitx/fcitx5](https://github.com/fcitx/fcitx5) (LGPL-2.1-or-later).
