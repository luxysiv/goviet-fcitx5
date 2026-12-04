// SPDX-License-Identifier: AGPL-3.0-or-later
//! GoViet Vietnamese Telex engine core.
//!
//! This crate is a faithful Rust port of the pure-Kotlin engine in
//! [`GoViet`](https://github.com/luxysiv/GoViet).  It is intentionally free of
//! Android dependencies so that it can be unit-tested on the host and linked
//! into the fcitx5 addon as a static library.
//!
//! Two APIs are exposed:
//!
//! * the ergonomic Rust API ([`Composer`], [`process`], [`adopt_word`], ...);
//! * a small `extern "C"` ABI ([`goviet_engine_new`], ...) used by the C++
//!   fcitx5 addon.  See `engine/include/goviet.h`.

pub mod composer;
pub mod onset;
pub mod rime;
pub mod unicode;

pub use composer::{Composer, CompositionResult, EngineOptions, SyllableState};
pub use unicode::Tone;

use std::ffi::{c_char, c_int, CStr, CString};
use std::ptr;

/// One-shot: compile a whole raw sequence into its Vietnamese display form.
pub fn process(raw: &str) -> String {
    Composer::new().process(raw)
}

/// One-shot: try to re-derive a raw Telex buffer that produces `display`.
pub fn adopt_word(display: &str) -> Option<String> {
    Composer::new().adopt_round_trip(display)
}

// ---------------------------------------------------------------------------
// C ABI
// ---------------------------------------------------------------------------

/// Result codes returned by [`goviet_engine_process_key`].
pub const GOVIET_RESULT_UPDATE: c_int = 0;
/// The key committed the current composition and starts a new one.
pub const GOVIET_RESULT_COMMIT: c_int = 1;
/// The engine ignored the key.
pub const GOVIET_RESULT_IGNORED: c_int = 2;

/// Opaque engine handle shared with C++.
pub struct GoVietEngine {
    composer: Composer,
    last_commit: CString,
    last_preedit: CString,
}

impl GoVietEngine {
    fn refresh(&mut self) {
        let display = self.composer.to_display_string();
        self.last_preedit = CString::new(display).unwrap_or_default();
    }
}

fn cstr_arg(s: *const c_char) -> String {
    if s.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(s) }
        .to_string_lossy()
        .into_owned()
}

/// Allocate a new engine.  The caller owns the pointer and must free it with
/// [`goviet_engine_free`].
#[no_mangle]
pub extern "C" fn goviet_engine_new() -> *mut GoVietEngine {
    let engine = GoVietEngine {
        composer: Composer::new(),
        last_commit: CString::default(),
        last_preedit: CString::default(),
    };
    Box::into_raw(Box::new(engine))
}

/// Free an engine created by [`goviet_engine_new`].
#[no_mangle]
pub unsafe extern "C" fn goviet_engine_free(engine: *mut GoVietEngine) {
    if !engine.is_null() {
        drop(Box::from_raw(engine));
    }
}

/// Reset the composition state (e.g. on deactivate / focus change).
#[no_mangle]
pub unsafe extern "C" fn goviet_engine_reset(engine: *mut GoVietEngine) {
    if let Some(engine) = engine.as_mut() {
        engine.composer.reset();
        engine.last_commit = CString::default();
        engine.last_preedit = CString::default();
    }
}

/// Configure the engine.
///
/// * `macro_enabled` – enable/disable macro expansion (reserved);
/// * `direct_w` – treat `w` as a plain onset instead of the `ư` shortcut;
/// * `old_tone_placement` – use the "old" (first-vowel) tone placement;
/// * `vietnamese_mode` – enable/disable Vietnamese processing entirely.
#[no_mangle]
pub unsafe extern "C" fn goviet_engine_set_options(
    engine: *mut GoVietEngine,
    macro_enabled: c_int,
    direct_w: c_int,
    old_tone_placement: c_int,
    vietnamese_mode: c_int,
) {
    if let Some(engine) = engine.as_mut() {
        engine.composer.options.macro_enabled = macro_enabled != 0;
        engine.composer.options.direct_w = direct_w != 0;
        engine.composer.options.old_tone_placement = old_tone_placement != 0;
        engine.composer.vietnamese_mode_enabled = vietnamese_mode != 0;
        engine.refresh();
    }
}

/// Feed one Unicode character (UTF-32 code point) to the engine.
///
/// Returns one of the `GOVIET_RESULT_*` codes.  After the call:
///
/// * [`goviet_engine_preedit`] returns the current display string;
/// * when the result is [`GOVIET_RESULT_COMMIT`], [`goviet_engine_last_commit`]
///   returns the text that was committed before the new character.
#[no_mangle]
pub unsafe extern "C" fn goviet_engine_process_key(
    engine: *mut GoVietEngine,
    code_point: u32,
) -> c_int {
    let engine = match engine.as_mut() {
        Some(e) => e,
        None => return GOVIET_RESULT_IGNORED,
    };
    let key = match char::from_u32(code_point) {
        Some(c) => c,
        None => return GOVIET_RESULT_IGNORED,
    };
    match engine.composer.process_key(key) {
        CompositionResult::Update(display) => {
            engine.last_commit = CString::default();
            engine.last_preedit = CString::new(display).unwrap_or_default();
            GOVIET_RESULT_UPDATE
        }
        CompositionResult::CommitAndStartNew {
            commit_text,
            new_char,
        } => {
            engine.last_commit = CString::new(commit_text).unwrap_or_default();
            engine.last_preedit = CString::new(new_char.to_string()).unwrap_or_default();
            GOVIET_RESULT_COMMIT
        }
    }
}

/// Delete one grapheme from the composition.  Returns the new display string
/// (valid until the next call, do not free).
#[no_mangle]
pub unsafe extern "C" fn goviet_engine_backspace(engine: *mut GoVietEngine) -> *const c_char {
    let engine = match engine.as_mut() {
        Some(e) => e,
        None => return ptr::null(),
    };
    let display = engine.composer.backspace();
    engine.last_commit = CString::default();
    engine.last_preedit = CString::new(display).unwrap_or_default();
    engine.last_preedit.as_ptr()
}

/// Borrow the current preedit string.  Valid until the next engine call.
#[no_mangle]
pub unsafe extern "C" fn goviet_engine_preedit(engine: *mut GoVietEngine) -> *const c_char {
    match engine.as_ref() {
        Some(e) => e.last_preedit.as_ptr(),
        None => ptr::null(),
    }
}

/// Borrow the last committed text (see [`GOVIET_RESULT_COMMIT`]).  Valid until
/// the next engine call.
#[no_mangle]
pub unsafe extern "C" fn goviet_engine_last_commit(engine: *mut GoVietEngine) -> *const c_char {
    match engine.as_ref() {
        Some(e) => e.last_commit.as_ptr(),
        None => ptr::null(),
    }
}

/// Whether the engine currently has an active composition.
#[no_mangle]
pub unsafe extern "C" fn goviet_engine_is_composing(engine: *mut GoVietEngine) -> c_int {
    match engine.as_ref() {
        Some(e) if e.composer.is_composing() => 1,
        _ => 0,
    }
}

/// Replace the composition with `text` and re-derive its display form.  Used
/// when the client cursor moved or the host restored a preedit.
#[no_mangle]
pub unsafe extern "C" fn goviet_engine_set_composing(
    engine: *mut GoVietEngine,
    text: *const c_char,
) -> *const c_char {
    let engine = match engine.as_mut() {
        Some(e) => e,
        None => return ptr::null(),
    };
    let text = cstr_arg(text);
    engine.composer.set_composing_raw(&text);
    engine.refresh();
    engine.last_preedit.as_ptr()
}

/// One-shot helper: compile `raw` to Vietnamese.  The returned pointer must be
/// released with [`goviet_string_free`].
#[no_mangle]
pub unsafe extern "C" fn goviet_process(raw: *const c_char) -> *mut c_char {
    let raw = cstr_arg(raw);
    CString::new(process(&raw)).map_or(ptr::null_mut(), |s| s.into_raw())
}

/// One-shot helper: find a raw Telex buffer that renders `display`.
///
/// Returns `NULL` when `display` is not a Vietnamese word that can be produced
/// by the engine.  The returned pointer must be released with
/// [`goviet_string_free`].
#[no_mangle]
pub unsafe extern "C" fn goviet_adopt_word(display: *const c_char) -> *mut c_char {
    let display = cstr_arg(display);
    adopt_word(&display).map_or(ptr::null_mut(), |s| {
        CString::new(s).map_or(ptr::null_mut(), |s| s.into_raw())
    })
}

/// Free a string returned by [`goviet_process`].
#[no_mangle]
pub unsafe extern "C" fn goviet_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}
