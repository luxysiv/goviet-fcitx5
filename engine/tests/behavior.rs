// SPDX-License-Identifier: AGPL-3.0-or-later
//! Behavioural tests ported from the GoViet Kotlin suites.  These complement
//! the generated golden corpus with stateful sequences (processKey/backspace)
//! and option-dependent behaviour.

use goviet_core::composer::CompositionResult;
use goviet_core::{Composer, Tone};

fn type_raw(engine: &mut Composer, raw: &str) -> String {
    let mut last = String::new();
    for c in raw.chars() {
        last = match engine.process_key(c) {
            CompositionResult::Update(text) => text,
            CompositionResult::CommitAndStartNew { commit_text, .. } => commit_text,
        };
    }
    last
}

#[test]
fn incremental_process_key() {
    let mut e = Composer::new();
    assert_eq!(e.process_key('t').text(), "t");
    assert_eq!(e.process_key('o').text(), "to");
    assert_eq!(e.process_key('a').text(), "toa");
    assert_eq!(e.process_key('s').text(), "toá");
    assert_eq!(e.process_key('n').text(), "toán");
}

#[test]
fn process_key_hoansa_hoanso() {
    let mut e = Composer::new();
    for (key, want) in [('h', "h"), ('o', "ho"), ('a', "hoa"), ('n', "hoan"), ('s', "hoán"), ('a', "hoána")] {
        assert_eq!(e.process_key(key).text(), want);
    }
    let mut e = Composer::new();
    for (key, want) in [('h', "h"), ('o', "ho"), ('a', "hoa"), ('n', "hoan"), ('s', "hoán"), ('o', "hoáno")] {
        assert_eq!(e.process_key(key).text(), want);
    }
}

#[test]
fn process_key_double_d_tone_untoggle() {
    let mut e = Composer::new();
    let seq = [
        ('d', "d"),
        ('d', "đ"),
        ('u', "đu"),
        ('n', "đun"),
        ('g', "đung"),
        ('w', "đưng"),
        ('f', "đừng"),
        ('f', "đưngf"),
        ('f', "đưngff"),
        ('f', "đưngfff"),
    ];
    for (key, want) in seq {
        assert_eq!(e.process_key(key).text(), want);
    }
}

#[test]
fn process_key_no_rollback_to_raw() {
    let mut e = Composer::new();
    for (key, want) in [('t', "t"), ('o', "to"), ('o', "tô"), ('i', "tôi"), ('s', "tối"), ('s', "tôis")] {
        assert_eq!(e.process_key(key).text(), want);
    }
    let mut e = Composer::new();
    for (key, want) in [('w', "ư"), ('s', "ứ"), ('s', "ưs")] {
        assert_eq!(e.process_key(key).text(), want);
    }
    let mut e = Composer::new();
    for (key, want) in [('t', "t"), ('w', "tư"), ('s', "tứ"), ('s', "tưs")] {
        assert_eq!(e.process_key(key).text(), want);
    }
}

#[test]
fn process_key_user_reported_cases() {
    let mut e = Composer::new();
    for (key, want) in [('t', "t"), ('h', "th"), ('u', "thu"), ('w', "thư"), ('a', "thưa"), ('e', "thưae")] {
        assert_eq!(e.process_key(key).text(), want);
    }
    let mut e = Composer::new();
    for (key, want) in [('y', "y"), ('r', "ỷ"), ('i', "ỷi")] {
        assert_eq!(e.process_key(key).text(), want);
    }
}

#[test]
fn boundary_key_commits_and_starts_new() {
    let mut e = Composer::new();
    type_raw(&mut e, "as");
    assert_eq!(e.to_display_string(), "á");
    match e.process_key(' ') {
        CompositionResult::CommitAndStartNew { commit_text, new_char } => {
            assert_eq!(commit_text, "á");
            assert_eq!(new_char, ' ');
        }
        other => panic!("expected commit, got {other:?}"),
    }
    assert!(!e.is_composing());
}

#[test]
fn backspace_chain_chuyen() {
    let mut e = Composer::new();
    type_raw(&mut e, "chuyeenr");
    assert_eq!(e.to_display_string(), "chuyển");
    for want in ["chuyể", "chuy", "chu", "ch", "c", ""] {
        assert_eq!(e.backspace(), want);
    }
}

#[test]
fn backspace_chain_thay() {
    let mut e = Composer::new();
    type_raw(&mut e, "thayas");
    assert_eq!(e.to_display_string(), "thấy");
    for want in ["thấ", "th", "t", ""] {
        assert_eq!(e.backspace(), want);
    }
}

#[test]
fn backspace_foreign_word_locks_literal() {
    let mut e = Composer::new();
    type_raw(&mut e, "deepseel");
    assert_eq!(e.to_display_string(), "dépeel");
    assert_eq!(e.backspace(), "dépee");
    assert!(!e.compose_as_vietnamese);
    assert_eq!(e.process_key('k').text(), "dépeek");
}

#[test]
fn backspace_foreign_word_full_chain() {
    let mut e = Composer::new();
    type_raw(&mut e, "deepseel");
    for want in ["dépee", "dépe", "dép", "dé", "d", ""] {
        assert_eq!(e.backspace(), want);
    }
}

#[test]
fn backspace_after_no_auto_revert() {
    let mut e = Composer::new();
    type_raw(&mut e, "tieeng");
    assert_eq!(e.process_key('k').text(), "tiêngk");
    assert_eq!(e.backspace(), "tiêng");
    assert_eq!(e.process_key('s').text(), "tiếng");
}

#[test]
fn emoji_backspace_locks_literal() {
    let mut e = Composer::new();
    e.set_composing_raw("😀😃");
    assert_eq!(e.to_display_string(), "😀😃");
    assert_eq!(e.backspace(), "😀");
    assert!(!e.compose_as_vietnamese);
    assert_eq!(e.process_key('x').text(), "😀x");
}

#[test]
fn grapheme_backspace_keeps_clusters_whole() {
    let mut e = Composer::new();
    let family = "👨‍👩‍👧‍👦";
    e.set_composing_raw(family);
    assert_eq!(e.backspace(), "");

    let mut e = Composer::new();
    e.set_composing_raw("a😀");
    assert_eq!(e.backspace(), "a");

    let mut e = Composer::new();
    e.set_composing_raw("🇻🇳🇺🇸");
    assert_eq!(e.backspace(), "🇻🇳");

    let mut e = Composer::new();
    e.set_composing_raw("👍🏽!");
    assert_eq!(e.backspace(), "👍🏽");

    let mut e = Composer::new();
    e.set_composing_raw("1️⃣2");
    assert_eq!(e.backspace(), "1️⃣");
}

#[test]
fn adopt_canonical_raw_expectations() {
    let e = Composer::new();
    let cases = [
        ("thấy", "thaays"),
        ("thấ", "thaas"),
        ("thâ", "thaa"),
        ("tha", "tha"),
        ("th", "th"),
        ("t", "t"),
        ("thươn", "thuwown"),
        ("toá", "toas"),
    ];
    for (display, want) in cases {
        let adopt = e.adopt_word(display).unwrap_or_else(|| panic!("{display} must adopt"));
        assert!(adopt.is_valid, "{display} must be valid");
        assert_eq!(adopt.canonical_raw, want, "canonical raw for {display}");
        assert_eq!(e.process(&adopt.canonical_raw), display, "round-trip {display}");
    }
}

#[test]
fn chuyen_replays_from_both_raw_orders() {
    let e = Composer::new();
    assert_eq!(e.process("chuyeenr"), "chuyển");
    assert_eq!(e.process("chuyener"), "chuyển");
}

#[test]
fn adopt_rejects_non_vietnamese() {
    let e = Composer::new();
    for word in ["warm", "confirm", "😀", "👨‍👩‍👧‍👦", "🇻🇳", "keep", "book", "deepseek", "test"] {
        assert!(e.adopt_round_trip(word).is_none(), "{word} must not adopt");
    }
    assert_eq!(e.adopt_round_trip("toan").as_deref(), Some("toan"));
    assert_eq!(e.adopt_round_trip("toá").as_deref(), Some("toas"));
}

#[test]
fn direct_w_option() {
    let mut e = Composer::new();
    e.options.direct_w = false;
    assert_eq!(e.process("w"), "ư");
    assert_eq!(e.process("wa"), "ưa");
    assert_eq!(e.process("wng"), "ưng");
    e.options.direct_w = true;
    assert_eq!(e.process("w"), "w");
    assert_eq!(e.process("wa"), "wa");
    assert_eq!(e.process("win"), "win");
    assert_eq!(e.process("www"), "www");
    assert_eq!(e.process("aw"), "ă");
    assert_eq!(e.process("ow"), "ơ");
    assert_eq!(e.process("uw"), "ư");
    assert_eq!(e.process("awn"), "ăn");
    assert_eq!(e.process("own"), "ơn");
    assert_eq!(e.process("uwng"), "ưng");
}

#[test]
fn old_tone_placement_option() {
    let mut e = Composer::new();
    e.options.old_tone_placement = false;
    assert_eq!(e.process("hoas"), "hoá");
    assert_eq!(e.process("hoef"), "hoè");
    assert_eq!(e.process("thuyr"), "thuỷ");
    assert_eq!(e.process("thuys"), "thuý");
    e.options.old_tone_placement = true;
    assert_eq!(e.process("hoas"), "hóa");
    assert_eq!(e.process("hoef"), "hòe");
    assert_eq!(e.process("thuyr"), "thủy");
    assert_eq!(e.process("thuys"), "thúy");
}

#[test]
fn disabled_vietnamese_mode_passes_through() {
    let mut e = Composer::new();
    e.vietnamese_mode_enabled = false;
    assert_eq!(e.process("test"), "test");
    assert_eq!(e.process("tieengs"), "tieengs");
}

#[test]
fn stateless_process_does_not_touch_interactive_state() {
    let mut e = Composer::new();
    type_raw(&mut e, "ddang");
    assert_eq!(e.to_display_string(), "đang");
    assert_eq!(e.process("tiếng việt"), "tiếng việt");
    assert_eq!(e.to_display_string(), "đang");
    assert_eq!(e.backspace(), "đan");
}

#[test]
fn tone_enum_roundtrip() {
    for (key, tone) in [('s', Tone::Acute), ('f', Tone::Grave), ('r', Tone::Hook), ('x', Tone::Tilde), ('j', Tone::Dot)] {
        assert_eq!(Tone::from_key(key), Some(tone));
        assert_eq!(tone.key(), Some(key));
    }
    assert_eq!(Tone::from_key('z'), Some(Tone::None));
    assert_eq!(Tone::None.key(), None);
}
