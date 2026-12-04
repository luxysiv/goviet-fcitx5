// SPDX-License-Identifier: AGPL-3.0-or-later
//! Integration tests for the C ABI used by the fcitx5 addon.

use goviet_core::*;
use std::ffi::CStr;

unsafe fn preedit(engine: *mut GoVietEngine) -> String {
    CStr::from_ptr(goviet_engine_preedit(engine))
        .to_string_lossy()
        .into_owned()
}

unsafe fn last_commit(engine: *mut GoVietEngine) -> String {
    CStr::from_ptr(goviet_engine_last_commit(engine))
        .to_string_lossy()
        .into_owned()
}

#[test]
fn ffi_telex_sequence_and_commit() {
    unsafe {
        let engine = goviet_engine_new();
        assert!(!engine.is_null());
        goviet_engine_set_options(engine, 0, 0, 0, 1);

        for ch in "vieejt".chars() {
            assert_eq!(
                goviet_engine_process_key(engine, ch as u32),
                GOVIET_RESULT_UPDATE
            );
        }
        assert_eq!(preedit(engine), "việt");

        assert_eq!(
            goviet_engine_process_key(engine, ' ' as u32),
            GOVIET_RESULT_COMMIT
        );
        assert_eq!(last_commit(engine), "việt");
        assert_eq!(preedit(engine), " ");
        assert_eq!(goviet_engine_is_composing(engine), 0);

        goviet_engine_free(engine);
    }
}

#[test]
fn ffi_adopt_word_round_trips() {
    unsafe {
        let raw = goviet_adopt_word(c"chuyển".as_ptr());
        assert!(!raw.is_null());
        let raw_str = CStr::from_ptr(raw).to_string_lossy().into_owned();
        assert!(!raw_str.is_empty());

        let display = goviet_process(raw.cast());
        assert!(!display.is_null());
        assert_eq!(
            CStr::from_ptr(display).to_string_lossy(),
            "chuyển"
        );

        goviet_string_free(display);
        goviet_string_free(raw);

        assert!(goviet_adopt_word(c"xyzzy".as_ptr()).is_null());
    }
}

#[test]
fn ffi_disabled_mode_passes_input_through() {
    unsafe {
        let engine = goviet_engine_new();
        goviet_engine_set_options(engine, 0, 0, 0, 0);
        assert_eq!(
            goviet_engine_process_key(engine, 'a' as u32),
            GOVIET_RESULT_UPDATE
        );
        assert_eq!(preedit(engine), "a");
        goviet_engine_free(engine);
    }
}

#[test]
fn ffi_backspace_removes_one_grapheme() {
    unsafe {
        let engine = goviet_engine_new();

        goviet_engine_set_composing(engine, c"vieejt".as_ptr());
        assert_eq!(preedit(engine), "việt");
        goviet_engine_backspace(engine);
        assert_eq!(preedit(engine), "việ");

        // A ZWJ emoji sequence is one grapheme.
        goviet_engine_set_composing(engine, "👨‍👩‍👧‍👦".as_ptr().cast());
        goviet_engine_backspace(engine);
        assert_eq!(preedit(engine), "");

        goviet_engine_free(engine);
    }
}

#[test]
fn ffi_null_engine_is_safe() {
    unsafe {
        assert_eq!(
            goviet_engine_process_key(std::ptr::null_mut(), 'a' as u32),
            GOVIET_RESULT_IGNORED
        );
        assert!(goviet_engine_preedit(std::ptr::null_mut()).is_null());
        assert!(goviet_engine_last_commit(std::ptr::null_mut()).is_null());
        assert!(goviet_engine_backspace(std::ptr::null_mut()).is_null());
        assert_eq!(goviet_engine_is_composing(std::ptr::null_mut()), 0);
        goviet_engine_reset(std::ptr::null_mut());
        goviet_engine_free(std::ptr::null_mut());
        goviet_string_free(std::ptr::null_mut());
    }
}
