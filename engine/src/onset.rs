// SPDX-License-Identifier: AGPL-3.0-or-later
//! Vietnamese onset validation — port of GoViet's `OnsetMap.kt`.
//!
//! The Kotlin implementation uses a 5-bit packed key + an open-addressing flat
//! table.  The packed key layout is preserved exactly so that the byte-level
//! semantics (and therefore the composer's behaviour) stay identical; the
//! storage is a `HashMap` because the table only needs membership + flags.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::unicode::{to_lower, to_upper};

const ONSET_ALPHA: &str = "aăâeêioôơuqwycmntpghbdkđlrsvx";
/// `'w'` is deliberately remapped past the end of the alphabet so that it can
/// never collide with an ordinary onset character in a packed key.
const W_INDEX: usize = 29; // ONSET_ALPHA.chars().count()

pub const ALL_ONSETS: &[&str] = &[
    "ngh", "ng", "nh", "th", "tr", "ch", "ph", "kh", "gh", "gi", "qu", "b", "c", "d", "đ",
    "g", "h", "k", "l", "m", "n", "p", "r", "s", "t", "v", "w", "x",
];

struct OnsetTables {
    alpha: Vec<char>,
    data: HashMap<u32, u8>,
    fold: HashMap<u32, u8>,
    fold_key: HashMap<u32, char>,
    fold_key_set: [bool; 512],
    consonant: [bool; 512],
}

fn tables() -> &'static OnsetTables {
    static TABLES: OnceLock<OnsetTables> = OnceLock::new();
    TABLES.get_or_init(build)
}

/// Index lookup that does not recursively call [`tables()`] during build.
fn char_index_in(alpha: &[char], c: char) -> usize {
    let lc = to_lower(c);
    if lc == 'w' {
        return W_INDEX;
    }
    alpha.iter().position(|&a| a == lc).unwrap_or(0)
}

fn onset_key_chars(alpha: &[char], cs: &[char], start: usize, length: usize) -> u32 {
    let mut chars: u32 = 0;
    for &c in &cs[start..start + length] {
        chars = (chars << 5) | char_index_in(alpha, c) as u32;
    }
    ((length as u32) << 25) | chars
}

fn onset_key_str(alpha: &[char], s: &str) -> u32 {
    let chars: Vec<char> = s.chars().collect();
    onset_key_chars(alpha, &chars, 0, chars.len())
}

fn fold_code(alpha: &[char], pos: usize, to: char) -> u8 {
    ((pos & 7) | (char_index_in(alpha, to) << 3)) as u8
}

fn build() -> OnsetTables {
    let alpha: Vec<char> = ONSET_ALPHA.chars().collect();
    let mut data: HashMap<u32, u8> = HashMap::new();

    for onset in ALL_ONSETS {
        let key = onset_key_str(&alpha, onset);
        *data.entry(key).or_insert(0) |= 0x01;
    }
    for onset in ["h", "th", "kh", "qu", "l"] {
        let key = onset_key_str(&alpha, onset);
        *data.entry(key).or_insert(0) |= 0x04;
    }
    for onset in ["gi"] {
        let key = onset_key_str(&alpha, onset);
        *data.entry(key).or_insert(0) |= 0x08 | 0x10;
    }

    let mut fold: HashMap<u32, u8> = HashMap::new();
    let mut fold_key: HashMap<u32, char> = HashMap::new();
    let mut fold_key_set = [false; 512];

    let d_key = onset_key_str(&alpha, "d");
    if data.contains_key(&d_key) {
        fold.insert(d_key, fold_code(&alpha, 0, 'đ'));
        let d_stroke_key = onset_key_str(&alpha, "đ");
        if data.contains_key(&d_stroke_key) {
            fold_key.insert(d_stroke_key, 'd');
        }
        fold_key_set['d' as usize] = true;
    }

    let mut consonant = [false; 512];
    for onset in ALL_ONSETS {
        let first = onset.chars().next().unwrap();
        consonant[to_lower(first) as usize] = true;
    }

    OnsetTables {
        alpha,
        data,
        fold,
        fold_key,
        fold_key_set,
        consonant,
    }
}

pub fn is_complete_onset_chars(cs: &[char], start: usize, length: usize) -> bool {
    if length == 0 {
        return false;
    }
    let t = tables();
    let key = onset_key_chars(&t.alpha, cs, start, length);
    t.data.get(&key).map_or(false, |v| v & 1 != 0)
}

pub fn is_complete_onset(s: &str) -> bool {
    let cs: Vec<char> = s.chars().collect();
    is_complete_onset_chars(&cs, 0, cs.len())
}

fn has_flag_chars(cs: &[char], start: usize, length: usize, flag: u8) -> bool {
    if length == 0 {
        return false;
    }
    let t = tables();
    let key = onset_key_chars(&t.alpha, cs, start, length);
    t.data.get(&key).map_or(false, |v| v & flag != 0)
}

pub fn is_onset_needing_vowel_chars(cs: &[char], start: usize, length: usize) -> bool {
    has_flag_chars(cs, start, length, 0x08)
}

pub fn is_onset_needing_vowel(onset: &str) -> bool {
    let cs: Vec<char> = onset.chars().collect();
    is_onset_needing_vowel_chars(&cs, 0, cs.len())
}

pub fn is_onset_parking_early_tone_chars(cs: &[char], start: usize, length: usize) -> bool {
    has_flag_chars(cs, start, length, 0x10)
}

pub fn is_onset_parking_early_tone(onset: &str) -> bool {
    let cs: Vec<char> = onset.chars().collect();
    is_onset_parking_early_tone_chars(&cs, 0, cs.len())
}

pub fn is_registered_fold_key(c: char) -> bool {
    let code = to_lower(c) as usize;
    code < 512 && tables().fold_key_set[code]
}

pub fn raw_key_for_onset(onset: &str) -> String {
    if to_lower(onset.chars().next().unwrap_or('\0')) == 'đ' {
        if onset == "Đ" {
            "DD".to_string()
        } else if onset.chars().next().map(|c| c.is_uppercase()).unwrap_or(false) {
            "Dd".to_string()
        } else {
            "dd".to_string()
        }
    } else {
        onset.to_string()
    }
}

/// Longest complete onset prefix of `cs` starting at `start`; 0 when none.
pub fn longest_onset_prefix_chars(cs: &[char], start: usize, length: usize) -> usize {
    let max = length.min(3);
    for len in (1..=max).rev() {
        if is_complete_onset_chars(cs, start, len) {
            return len;
        }
    }
    0
}

pub fn longest_onset_prefix(s: &str) -> usize {
    let cs: Vec<char> = s.chars().collect();
    longest_onset_prefix_chars(&cs, 0, cs.len())
}

pub fn is_consonant(c: char) -> bool {
    let code = to_lower(c) as usize;
    code < 512 && tables().consonant[code]
}

pub fn onset_key_of(cs: &[char]) -> u32 {
    let t = tables();
    onset_key_chars(&t.alpha, cs, 0, cs.len())
}

pub fn onset_key_of_str(s: &str) -> u32 {
    let t = tables();
    onset_key_str(&t.alpha, s)
}

/// Fold target for `fold_key` on the onset with packed key `onset_key`; 0 = none.
pub fn fold_target(onset_key: u32, fold_key: char) -> u8 {
    if to_lower(fold_key) != 'd' {
        return 0;
    }
    tables().fold.get(&onset_key).copied().unwrap_or(0)
}

pub fn apply_fold(onset: &str, code: u8) -> String {
    if code == 0 {
        return onset.to_string();
    }
    let t = tables();
    let p = (code & 7) as usize;
    let idx = ((code >> 3) & 0x1F) as usize;
    let mut buf: Vec<char> = onset.chars().collect();
    if p >= buf.len() || idx >= t.alpha.len() {
        return onset.to_string();
    }
    let ch = t.alpha[idx];
    buf[p] = if buf[p].is_uppercase() {
        to_upper(ch)
    } else {
        ch
    };
    buf.into_iter().collect()
}

/// Given an onset that IS a fold result, return the fold key that produced it.
pub fn fold_key_for_target(onset_key: u32) -> char {
    tables().fold_key.get(&onset_key).copied().unwrap_or('\0')
}

pub fn unfold_onset(onset: &str, fold_key: char) -> String {
    if onset.is_empty() {
        return onset.to_string();
    }
    let mut buf: Vec<char> = onset.chars().collect();
    let ch = to_lower(fold_key);
    buf[0] = if buf[0].is_uppercase() {
        to_upper(ch)
    } else {
        ch
    };
    buf.into_iter().collect()
}

pub fn is_gi_onset_chars(cs: &[char], start: usize, length: usize) -> bool {
    if length < 2 {
        return false;
    }
    let last = cs[start + length - 1];
    last == 'i' || last == 'I'
}

pub fn is_gi_onset(onset: &str) -> bool {
    let cs: Vec<char> = onset.chars().collect();
    is_gi_onset_chars(&cs, 0, cs.len())
}

pub fn is_qu_onset_chars(cs: &[char], start: usize) -> bool {
    if cs.is_empty() {
        return false;
    }
    let first = cs[start];
    first == 'q' || first == 'Q'
}

pub fn is_qu_onset(onset: &str) -> bool {
    let cs: Vec<char> = onset.chars().collect();
    is_qu_onset_chars(&cs, 0)
}

pub fn allows_open_uo(onset: &[char]) -> bool {
    if onset.is_empty() {
        return true;
    }
    let t = tables();
    let key = onset_key_chars(&t.alpha, onset, 0, onset.len());
    t.data.get(&key).map_or(false, |v| v & 4 != 0)
}
