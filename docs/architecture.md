# Kiến trúc

## 1. Vì sao Rust + C++?

`fcitx5-android` chạy addon như một thư viện native (`lib<addon>.so`) bên
trong tiến trình Fcitx5. Lớp Kotlin của APK plugin **không** nằm trên
classpath của tiến trình đó, nên không thể gọi thẳng engine Kotlin của GoViet
bằng JNI.

Vì vậy engine được chuyển sang Rust:

- không phụ thuộc Android, test được trên máy tính;
- biên dịch thành `staticlib` cho cả 4 ABI;
- có C ABI ổn định, nhỏ, dễ gọi từ C++.

Addon C++ chỉ làm nhiệm vụ giao tiếp với Fcitx5 (key event, preedit, commit,
cấu hình) và uỷ thác toàn bộ việc xử lý Telex cho Rust.

## 2. Lõi Rust

Các module:

| File | Nội dung |
| --- | --- |
| `engine/src/unicode.rs` | chuẩn hoá NFC, bỏ/đặt dấu thanh, hoa/thường |
| `engine/src/onset.rs` | phụ âm đầu, âm tiết `gi` |
| `engine/src/rime.rs` | bảng vần, fold `w`, tính hợp lệ của vần |
| `engine/src/composer.rs` | state machine: `process_key`, `backspace`, `adopt`, grapheme cluster |
| `engine/src/lib.rs` | API Rust + C ABI |

`Composer` giữ một buffer `process_raw` (những gì người dùng gõ) và một
`SyllableState` (onset / nucleus / coda / tone / raw suffix). Mỗi phím được
chèn vào buffer rồi phân tích lại; kết quả hiển thị được tính từ trạng thái
đã phân tích.

### C ABI

Header: `engine/include/goviet.h`.

```c
GoVietEngine *goviet_engine_new(void);
void goviet_engine_free(GoVietEngine *);
void goviet_engine_reset(GoVietEngine *);
void goviet_engine_set_options(GoVietEngine *, int macro_enabled,
                               int direct_w, int old_tone_placement,
                               int vietnamese_mode);
int  goviet_engine_process_key(GoVietEngine *, uint32_t code_point);
const char *goviet_engine_backspace(GoVietEngine *);
const char *goviet_engine_preedit(GoVietEngine *);
const char *goviet_engine_last_commit(GoVietEngine *);
int  goviet_engine_is_composing(GoVietEngine *);
const char *goviet_engine_set_composing(GoVietEngine *, const char *text);
char *goviet_process(const char *raw);
char *goviet_adopt_word(const char *display);
void  goviet_string_free(char *);
```

Quy ước:

- Chuỗi là UTF-8, kết thúc bằng NUL.
- Các pointer trả về bởi `goviet_engine_*` thuộc về engine và chỉ hợp lệ cho
  tới lần gọi kế tiếp trên cùng engine.
- Hai hàm one-shot (`goviet_process`, `goviet_adopt_word`) trả về chuỗi cấp
  phát; người gọi phải `goviet_string_free`.
- `goviet_engine_process_key` trả về:
  - `GOVIET_RESULT_UPDATE` — preedit đổi;
  - `GOVIET_RESULT_COMMIT` — composition trước đã kết thúc, `code_point` là
    ký tự literal (dấu câu, khoảng trắng, chữ số...). `last_commit` là phần
    cần commit, `preedit` là ký tự literal.

## 3. Addon C++

`GovietEngine` kế thừa `InputMethodEngine`, đăng ký property
`goviet-state` và factory. Mỗi `InputContext` có một `GovietState`, tức là
mỗi ô nhập có một `GoVietEngine` Rust riêng.

### Xử lý phím

```
KeyEvent
  ├─ release?                         → bỏ qua
  ├─ Ctrl / Alt / Super / Hyper / Meta → commit composition, nhường phím
  ├─ BackSpace
  │    ├─ đang compose → pop grapheme, cập nhật preedit, accept
  │    └─ không compose → nhường phím
  ├─ Enter / Tab / Esc / Delete / phím điều hướng
  │    → commit composition, nhường phím
  ├─ modifier / function / control khác → bỏ qua
  ├─ không compose + không phải chữ cái → nhường phím
  ├─ không compose + chữ cái
  │    └─ (tuỳ chọn) nhận lại từ xung quanh → set_composing
  └─ chữ cái
       → process_key, cập nhật preedit
     ký tự literal khi đang compose
       → commit composition + commit ký tự literal
```

Chữ cái ở đây là ASCII `a-z`, `A-Z` — đúng với những gì bàn phím vật lý và
bàn phím ảo gửi vào. Chữ số, dấu câu và khoảng trắng không bao giờ đi vào
composition; chúng kết thúc từ hiện tại.

### Preedit

`GovietState::updatePreedit()` lấy chuỗi hiển thị từ Rust rồi:

- dùng `inputPanel.setClientPreedit()` nếu ứng dụng hỗ trợ client preedit;
- ngược lại dùng `inputPanel.setPreedit()`;
- áp dụng `None` / `Underline` / `Highlight` theo cấu hình;
- gọi `updatePreedit()` + `updateUserInterface(InputPanel)`.

### Nhận lại từ xung quanh

Khi bắt đầu một từ mới (engine chưa compose) và gặp chữ cái, addon có thể:

1. đọc tối đa 64 ký tự trước con trỏ từ `surroundingText()`;
2. lấy cụm chữ cái cuối cùng; bỏ qua nếu cụm đó toàn ASCII (chưa phải tiếng
   Việt có dấu);
3. gọi `goviet_adopt_word()` để tìm buffer Telex chuẩn;
4. `goviet_engine_set_composing(buffer)`, xoá cụm từ cũ bằng
   `deleteSurroundingText()`, hiển thị preedit;
5. nạp phím vừa bấm vào engine.

Tính năng này mặc định **tắt** vì `deleteSurroundingText` không được hỗ trợ
nhất quán ở mọi ứng dụng.

### Cấu hình

`GovietConfig` dùng `FCITX_CONFIGURATION`:

- `VietnameseMode` (bool)
- `DirectW` (bool)
- `OldTonePlacement` (bool)
- `SurroundingText` (bool)
- `PreeditStyle` (enum)

Khi cấu hình đổi, `GovietEngine::populateConfig()` duyệt mọi input context
và gọi `GovietState::syncOptions()` → `goviet_engine_set_options()`.

## 4. Luồng build APK

```
Gradle :plugin:goviet
  ├─ externalNativeBuild (CMake)
  │    ├─ add_custom_command → cargo build --target <abi>
  │    │       → engine/target/<triple>/release/libgoviet_core.a
  │    ├─ add_fcitx5_addon(goviet goviet-im.cpp)
  │    │       → libgoviet.so (link với libgoviet_core.a)
  │    └─ install(FILES ... COMPONENT config)
  │            → src/main/assets/usr/share/fcitx5/{addon,inputmethod}/goviet.conf
  ├─ generateDataDescriptor
  │       → src/main/assets/descriptor.json
  └─ APK
       ├─ lib/<abi>/libgoviet.so
       ├─ assets/usr/share/fcitx5/...
       ├─ assets/descriptor.json
       └─ res/xml/plugin.xml
```

Android Gradle Plugin đóng gói `libgoviet.so` vào `jniLibs`; Fcitx5 for
Android thêm `nativeLibraryDir` của plugin vào `FCITX_ADDON_DIRS` và đọc
`assets/usr/share/fcitx5/addon/goviet.conf` để biết cần nạp
`libgoviet.so`.

## 5. Kiểm thử

- **Golden**: 699 cặp `(raw, expected)` lấy từ test Kotlin của GoViet.
  690 cặp khớp với cấu hình mặc định; 9 cặp còn lại chỉ đúng khi bật
  `directW`, `oldTonePlacement` hoặc tắt `vietnameseMode`, nên được kiểm tra
  riêng trong `tests/behavior.rs`.
- **Behavior**: chuỗi `processKey`, backspace nhiều bước, adopt canonical,
  các tuỳ chọn, grapheme cluster (emoji, cờ, ZWJ, skin tone, keycap).
- **C ABI**: được giữ mỏng để addon C++ không phải biết gì về nội bộ Rust.

## 6. CI và phát hành

- `.github/workflows/rust.yml` chạy `cargo test` cho mọi push/PR.
- `.github/workflows/release.yml`:
  - checkout `fcitx5-android` ở tag `FCITX5_REF` (mặc định `0.1.3`);
  - chép module bằng `scripts/bootstrap.sh`;
  - cài Rust Android targets, Java 17, Android SDK + CMake 3.31.6;
  - chạy test Rust, build `:plugin:goviet:assembleRelease`;
  - ký APK bằng secret `SIGN_KEY_*` (nếu có) rồi tạo GitHub Release khi
    push tag `v*`.
- Bản build thủ công (`workflow_dispatch`) chỉ upload artifact, không tạo
  Release.

## 7. Giấy phép

Toàn bộ repo theo AGPL-3.0-or-later, kế thừa GoViet. Các phần tham khảo từ
`fcitx5-android` (LGPL-2.1-or-later) và `fcitx5-unikey`
(GPL-2.0-or-later) chỉ là mô hình tích hợp, không chứa mã nguồn của họ.
