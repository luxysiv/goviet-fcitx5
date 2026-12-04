// SPDX-License-Identifier: AGPL-3.0-or-later
//! Vietnamese Unicode tables and diacritic handling.
//!
//! This is a direct port of GoViet's `VietnameseUnicode.kt`. The tone table is
//! precomputed exactly like the Kotlin implementation so that case handling and
//! tone placement stay bit-for-bit compatible.

use std::sync::OnceLock;

/// Vietnamese tone marks. `None` is the unmarked (ngang) tone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    None = 0,
    Acute = 1,
    Grave = 2,
    Hook = 3,
    Tilde = 4,
    Dot = 5,
}

impl Tone {
    pub fn index(self) -> i32 {
        self as i32
    }

    pub fn from_int(index: i32) -> Tone {
        match index {
            1 => Tone::Acute,
            2 => Tone::Grave,
            3 => Tone::Hook,
            4 => Tone::Tilde,
            5 => Tone::Dot,
            _ => Tone::None,
        }
    }

    /// Telex key that produces this tone. `None` has no key (`z` clears).
    pub fn from_key(c: char) -> Option<Tone> {
        match to_lower(c) {
            's' => Some(Tone::Acute),
            'f' => Some(Tone::Grave),
            'r' => Some(Tone::Hook),
            'x' => Some(Tone::Tilde),
            'j' => Some(Tone::Dot),
            'z' => Some(Tone::None),
            _ => None,
        }
    }

    pub fn key(self) -> Option<char> {
        match self {
            Tone::None => None,
            Tone::Acute => Some('s'),
            Tone::Grave => Some('f'),
            Tone::Hook => Some('r'),
            Tone::Tilde => Some('x'),
            Tone::Dot => Some('j'),
        }
    }
}

pub fn to_lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

pub fn to_upper(c: char) -> char {
    c.to_uppercase().next().unwrap_or(c)
}

/// 12 Vietnamese base-vowel rows. Column 0 is the unmarked base, columns 1..5
/// are acute / grave / hook / tilde / dot.
const TONE_ROWS: [&str; 12] = [
    "aáàảãạ",
    "ăắằẳẵặ",
    "âấầẩẫậ",
    "eéèẻẽẹ",
    "êếềểễệ",
    "iíìỉĩị",
    "oóòỏõọ",
    "ôốồổỗộ",
    "ơớờởỡợ",
    "uúùủũụ",
    "ưứừửữự",
    "yýỳỷỹỵ",
];

const TONE_COUNT: usize = 6;
const TABLE_LIMIT: usize = 0x2000;

struct Tables {
    strip_tone: Vec<char>,
    base_index: Vec<i8>,
    tone_index: Vec<u8>,
    toned_lower: Vec<char>,
    toned_upper: Vec<char>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut strip_tone: Vec<char> = (0..TABLE_LIMIT)
            .map(|i| char::from_u32(i as u32).unwrap_or('\0'))
            .collect();
        let mut base_index: Vec<i8> = vec![-1; TABLE_LIMIT];
        let mut tone_index: Vec<u8> = vec![0; TABLE_LIMIT];
        let mut toned_lower = Vec::with_capacity(TONE_ROWS.len() * TONE_COUNT);
        let mut toned_upper = Vec::with_capacity(TONE_ROWS.len() * TONE_COUNT);

        for (row_idx, row) in TONE_ROWS.iter().enumerate() {
            let chars: Vec<char> = row.chars().collect();
            let base = chars[0];
            let base_upper = to_upper(base);
            base_index[base as usize] = row_idx as i8;
            base_index[base_upper as usize] = row_idx as i8;
            for (t, &toned) in chars.iter().enumerate() {
                toned_lower.push(toned);
                toned_upper.push(to_upper(toned));
                if t > 0 {
                    strip_tone[toned as usize] = base;
                    strip_tone[to_upper(toned) as usize] = base_upper;
                    tone_index[toned as usize] = t as u8;
                    tone_index[to_upper(toned) as usize] = t as u8;
                }
            }
        }

        Tables { strip_tone, base_index, tone_index, toned_lower, toned_upper }
    })
}

/// Apply a tone mark to a base vowel, preserving case.
pub fn apply_tone(c: char, tone: Tone) -> char {
    let t = tables();
    let code = c as usize;
    if code < TABLE_LIMIT {
        let base = t.base_index[code];
        if base >= 0 {
            let idx = base as usize * TONE_COUNT + tone.index() as usize;
            return if c.is_uppercase() { t.toned_upper[idx] } else { t.toned_lower[idx] };
        }
    }
    if tone == Tone::None {
        strip_tone(c)
    } else {
        c
    }
}

/// Toned vowel -> base vowel, case preserved.
pub fn strip_tone(c: char) -> char {
    let t = tables();
    let code = c as usize;
    if code < TABLE_LIMIT {
        t.strip_tone[code]
    } else {
        c
    }
}

/// Strip breve / circumflex / horn / stroke, keeping case. Tone is untouched.
pub fn strip_shape(c: char) -> char {
    match c {
        'ă' | 'â' => 'a',
        'Ă' | 'Â' => 'A',
        'ê' => 'e',
        'Ê' => 'E',
        'ô' | 'ơ' => 'o',
        'Ô' | 'Ơ' => 'O',
        'ư' => 'u',
        'Ư' => 'U',
        'đ' => 'd',
        'Đ' => 'D',
        _ => c,
    }
}

pub fn strip_diacritics(c: char) -> char {
    strip_shape(strip_tone(c))
}

/// Inverse of [`apply_tone`].
pub fn tone_of(c: char) -> Tone {
    let t = tables();
    let code = c as usize;
    if code < TABLE_LIMIT {
        Tone::from_int(t.tone_index[code] as i32)
    } else {
        Tone::None
    }
}

pub fn get_base_char(c: char) -> char {
    to_lower(strip_diacritics(c))
}

pub fn strip_tone_from_word(word: &str) -> String {
    word.chars().map(strip_tone).collect()
}

fn is_combining(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x20D0..=0x20FF)
}

/// Public grapheme helper for the composer's display-level backspace.
pub fn is_combining_mark(c: char) -> bool {
    is_combining(c)
}

fn apply_shape_marks(base: char, breve: bool, circum: bool, horn: bool, stroke: bool) -> char {
    let lower = to_lower(base);
    let shaped = match lower {
        'a' if circum => 'â',
        'a' if breve => 'ă',
        'e' if circum => 'ê',
        'o' if circum => 'ô',
        'o' if horn => 'ơ',
        'u' if horn => 'ư',
        'd' if stroke => 'đ',
        _ => return base,
    };
    if base.is_uppercase() {
        to_upper(shaped)
    } else {
        shaped
    }
}

/// Minimal Vietnamese-aware NFC normaliser.
///
/// GoViet calls `java.text.Normalizer.normalize(NFC)`. We only need to compose
/// the marks that Vietnamese text can carry, which keeps the Rust core free of
/// a Unicode normalisation dependency.
pub fn normalize_nfc(text: &str) -> String {
    if !text.chars().any(is_combining) {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let base = chars[i];
        i += 1;
        let (mut breve, mut circum, mut horn, mut stroke) = (false, false, false, false);
        let mut tone: Option<Tone> = None;
        while i < chars.len() {
            let mark = chars[i];
            match mark {
                '\u{0302}' => circum = true,
                '\u{0306}' => breve = true,
                '\u{031B}' => horn = true,
                '\u{0335}' | '\u{0336}' => stroke = true,
                '\u{0300}' => tone = Some(Tone::Grave),
                '\u{0301}' => tone = Some(Tone::Acute),
                '\u{0303}' => tone = Some(Tone::Tilde),
                '\u{0309}' => tone = Some(Tone::Hook),
                '\u{0323}' => tone = Some(Tone::Dot),
                _ => break,
            }
            i += 1;
        }
        let shaped = apply_shape_marks(base, breve, circum, horn, stroke);
        match tone {
            Some(t) => out.push(apply_tone(shaped, t)),
            None => out.push(shaped),
        }
    }
    out
}

fn normalize_if_needed(text: &str) -> String {
    if text.chars().any(is_combining) {
        normalize_nfc(text)
    } else {
        text.to_string()
    }
}

/// Re-apply casing from the raw keystrokes onto the compiled display string.
/// Direct port of `VietnameseUnicode.applyCasingFromRaw`.
pub fn apply_casing_from_raw(compiled: &str, raw: &str) -> String {
    let compiled_chars: Vec<char> = compiled.chars().collect();
    let raw_chars: Vec<char> = raw.chars().collect();
    if raw_chars.is_empty() {
        return compiled.to_string();
    }
    if compiled_chars.is_empty() {
        return String::new();
    }

    let mut has_upper = false;
    let mut is_all_upper = true;
    for &c in &raw_chars {
        let is_ltr = c.is_ascii_alphabetic() || to_lower(c) != to_upper(c);
        if is_ltr {
            if c.is_uppercase() {
                has_upper = true;
            } else {
                is_all_upper = false;
            }
        }
    }

    let mut out = String::with_capacity(compiled.len());
    if !has_upper {
        for &c in &compiled_chars {
            out.push(to_lower(c));
        }
        return normalize_if_needed(&out);
    }
    if is_all_upper {
        for &c in &compiled_chars {
            out.push(to_upper(c));
        }
        return normalize_if_needed(&out);
    }

    let is_first_upper = raw_chars[0].is_uppercase();
    let mut raw_idx = 0usize;
    for (i, &ch) in compiled_chars.iter().enumerate() {
        let base_compiled = get_base_char(ch);
        let mut matched: Option<char> = None;
        let mut temp = raw_idx;
        while temp < raw_chars.len() {
            let raw_char = raw_chars[temp];
            if get_base_char(raw_char) == base_compiled {
                matched = Some(raw_char);
                raw_idx = temp + 1;
                break;
            }
            temp += 1;
        }
        if let Some(matched_char) = matched {
            if matched_char.is_uppercase() {
                out.push(to_upper(ch));
            } else if ch.is_uppercase() {
                out.push(ch);
            } else {
                out.push(to_lower(ch));
            }
        } else if ch.is_uppercase() {
            out.push(ch);
        } else if is_first_upper && i == 0 {
            out.push(to_upper(ch));
        } else {
            out.push(to_lower(ch));
        }
    }
    normalize_if_needed(&out)
}

/// ASCII fold for the handful of Latin-1 letters that can show up in pasted
/// text. Vietnamese letters are already handled by [`strip_diacritics`].
pub fn first_ascii_of(c: char) -> Option<char> {
    let folded = match c as u32 {
        0x00C0..=0x00C5 | 0x00E0..=0x00E5 => 'a',
        0x00C7 | 0x00E7 => 'c',
        0x00C8..=0x00CB | 0x00E8..=0x00EB => 'e',
        0x00CC..=0x00CF | 0x00EC..=0x00EF => 'i',
        0x00D1 | 0x00F1 => 'n',
        0x00D2..=0x00D6 | 0x00D8 | 0x00F2..=0x00F6 | 0x00F8 => 'o',
        0x00D9..=0x00DC | 0x00F9..=0x00FC => 'u',
        0x00DD | 0x00FD | 0x00FF => 'y',
        0x00C6 | 0x00E6 => 'a',
        0x0152 | 0x0153 => 'o',
        _ => return None,
    };
    Some(folded)
}
