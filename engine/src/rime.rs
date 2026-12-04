// SPDX-License-Identifier: AGPL-3.0-or-later
//! Vietnamese rime validation — port of GoViet's `RimeMap.kt`.
//!
//! Keys are packed exactly like the Kotlin implementation: five bits per rime
//! character, with the length in the top bits.  Storage is a `HashMap` (plus a
//! `HashSet` for the generated syllable-prefix corpus), which keeps the data
//! driven behaviour while removing the hand-rolled open-addressing table.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::onset::{self, ALL_ONSETS};
use crate::unicode::{strip_diacritics, strip_shape, to_lower};

pub const RIME_ALPHA: &str = "aăâeêioôơuưycmntpghlrsjxqbdkvz";
/// `'w'` gets an index past the end of the alphabet so it never aliases `'a'`.
pub const W_INDEX: usize = 30;
pub const NO_FOLD_CHAR: usize = 31;

pub const TONE_KEYS: &str = "sfrxjz";
pub const VOWEL_MOD_KEYS: &str = "eoaw";
pub const BASE_VOWELS: &str = "aăâeêioôơuưy";
pub const CODAS: &[&str] = &["ng", "nh", "ch", "m", "p", "n", "t", "c"];

const C_ALL: &[&str] = &["c", "ch", "p", "t", "m", "n", "ng", "nh"];
const C_SHORT: &[&str] = &["c", "p", "t", "m", "n", "ng"];
const C_I: &[&str] = &["ch", "p", "t", "m", "n", "nh"];
const C_O5: &[&str] = &["p", "t", "m", "n"];
const C_U8: &[&str] = &["c", "m", "n", "ng", "t"];
const C_Y: &[&str] = &["p", "t", "ch", "n", "nh"];
const C_OE: &[&str] = &["m", "n", "p", "t"];
const C_OA5: &[&str] = &["c", "m", "n", "ng", "p", "t"];
const C_UE: &[&str] = &["ch", "n", "nh", "t"];
const C_UA4: &[&str] = &["c", "n", "ng", "t"];
const C_UA: &[&str] = &["n", "ng", "t"];
const C_UY2: &[&str] = &["p", "t", "ch", "n", "nh"];
const C_OO: &[&str] = &["c", "ng"];
const C_UYE: &[&str] = &["n", "t"];
const C_TMNG: &[&str] = &["t", "m", "n", "ng"];
const C_NONE: &[&str] = &[];

#[derive(Clone, Copy)]
pub struct NucSpec {
    pub nucleus: &'static str,
    pub codas: &'static [&'static str],
    pub tn_new: u8,
    pub tn_old: u8,
    /// Tone position for a closed rime.  Defaults to `tn_new`.
    pub tn_new_coda: u8,
    /// Parked display alias: the buffer holds `alias_of`'s rime.
    pub alias_of: Option<&'static str>,
}

const fn nuc(nucleus: &'static str, codas: &'static [&'static str], tn_new: u8) -> NucSpec {
    NucSpec {
        nucleus,
        codas,
        tn_new,
        tn_old: tn_new,
        tn_new_coda: tn_new,
        alias_of: None,
    }
}

const fn nuc_old(
    nucleus: &'static str,
    codas: &'static [&'static str],
    tn_new: u8,
    tn_old: u8,
) -> NucSpec {
    NucSpec {
        nucleus,
        codas,
        tn_new,
        tn_old,
        tn_new_coda: tn_new,
        alias_of: None,
    }
}

const fn nuc_coda(
    nucleus: &'static str,
    codas: &'static [&'static str],
    tn_new: u8,
    tn_old: u8,
    tn_new_coda: u8,
) -> NucSpec {
    NucSpec {
        nucleus,
        codas,
        tn_new,
        tn_old,
        tn_new_coda,
        alias_of: None,
    }
}

const fn nuc_alias(
    nucleus: &'static str,
    codas: &'static [&'static str],
    tn_new: u8,
    tn_old: u8,
    alias_of: &'static str,
) -> NucSpec {
    NucSpec {
        nucleus,
        codas,
        tn_new,
        tn_old,
        tn_new_coda: tn_new,
        alias_of: Some(alias_of),
    }
}

static NUCLEI: &[NucSpec] = &[
    nuc("a", C_ALL, 0),
    nuc("ă", C_SHORT, 0),
    nuc("â", C_SHORT, 0),
    nuc("e", C_ALL, 0),
    nuc("ê", C_ALL, 0),
    nuc("i", C_I, 0),
    nuc("o", C_SHORT, 0),
    nuc("ô", C_SHORT, 0),
    nuc("ơ", C_O5, 0),
    nuc("u", C_SHORT, 0),
    nuc("ư", C_U8, 0),
    nuc("y", C_Y, 0),
    nuc_old("oa", C_ALL, 1, 0),
    nuc_old("oă", C_OA5, 1, 0),
    nuc_old("oe", C_OE, 1, 0),
    nuc_old("ue", C_UE, 1, 0),
    nuc_old("uy", C_UY2, 1, 0),
    nuc_old("uâ", C_UA4, 1, 1),
    nuc_old("uê", C_UE, 1, 1),
    nuc_old("uô", C_SHORT, 1, 1),
    nuc_old("uo", C_SHORT, 1, 1),
    nuc_coda("ua", C_UA, 0, 0, 1),
    nuc("ưa", C_NONE, 0),
    nuc("uơ", C_NONE, 1),
    nuc_old("ươ", C_SHORT, 1, 1),
    nuc_alias("ưo", C_NONE, 1, 1, "ươ"),
    nuc("ia", C_NONE, 0),
    nuc_old("ie", C_SHORT, 1, 1),
    nuc_old("iê", C_SHORT, 1, 1),
    nuc_old("ye", C_TMNG, 1, 1),
    nuc_old("yê", C_TMNG, 1, 1),
    nuc_old("oo", C_OO, 1, 1),
    nuc("uye", C_UYE, 2),
    nuc("uyê", C_UYE, 2),
    nuc("ai", C_NONE, 0),
    nuc("ao", C_NONE, 0),
    nuc("au", C_NONE, 0),
    nuc("ay", C_NONE, 0),
    nuc("âu", C_NONE, 0),
    nuc("ây", C_NONE, 0),
    nuc("eo", C_NONE, 0),
    nuc("eu", C_NONE, 0),
    nuc("êu", C_NONE, 0),
    nuc("iu", C_NONE, 0),
    nuc("oi", C_NONE, 0),
    nuc("ôi", C_NONE, 0),
    nuc("ơi", C_NONE, 0),
    nuc("ui", C_NONE, 0),
    nuc("uu", C_NONE, 0),
    nuc("ưu", C_NONE, 0),
    nuc("ưi", C_NONE, 0),
    nuc("ieu", C_NONE, 1),
    nuc("iêu", C_NONE, 1),
    nuc("yeu", C_NONE, 1),
    nuc("yêu", C_NONE, 1),
    nuc("uoi", C_NONE, 1),
    nuc("uôi", C_NONE, 1),
    nuc("uou", C_NONE, 1),
    nuc("uya", C_NONE, 1),
    nuc("uyu", C_NONE, 1),
    nuc("ươi", C_NONE, 1),
    nuc("ươu", C_NONE, 1),
    nuc("oai", C_NONE, 1),
    nuc("oao", C_NONE, 1),
    nuc("oay", C_NONE, 1),
    nuc("oeo", C_NONE, 1),
    nuc("uau", C_NONE, 1),
    nuc("uay", C_NONE, 1),
    nuc("uâu", C_NONE, 1),
    nuc("uây", C_NONE, 1),
    nuc("ueu", C_NONE, 1),
    nuc("uêu", C_NONE, 1),
];

#[derive(Clone, Copy)]
struct FoldW {
    primary: u16,
    alt: u16,
    primary_lookahead: bool,
    alt_lookahead: bool,
}

impl FoldW {
    const ZERO: FoldW = FoldW {
        primary: 0,
        alt: 0,
        primary_lookahead: false,
        alt_lookahead: false,
    };
}

pub struct RimeMap {
    data: HashMap<u32, u8>,
    fold_e: HashMap<u32, u16>,
    fold_o: HashMap<u32, u16>,
    fold_a: HashMap<u32, u16>,
    fold_w: HashMap<u32, FoldW>,
    combine: HashMap<u32, String>,
    syllables: HashSet<i64>,
    alias_resolved: HashMap<u32, Vec<char>>,
    alias_parked_key: HashMap<u32, u32>,
    alias_parked_chars: HashMap<u32, Vec<char>>,
}

fn tables() -> &'static RimeMap {
    static TABLES: OnceLock<RimeMap> = OnceLock::new();
    TABLES.get_or_init(build)
}

fn char_index(c: char) -> usize {
    let lc = to_lower(c);
    if lc == 'w' {
        return W_INDEX;
    }
    RIME_ALPHA
        .chars()
        .position(|a| a == lc)
        .unwrap_or(0)
}

fn rime_key_chars(cs: &[char]) -> u32 {
    let mut chars: u32 = 0;
    for &c in cs {
        chars = (chars << 5) | char_index(c) as u32;
    }
    ((cs.len() as u32) << 25) | chars
}

fn rime_key_str(s: &str) -> u32 {
    let cs: Vec<char> = s.chars().collect();
    rime_key_chars(&cs)
}

fn rime_key_slice(cs: &[char], start: usize, length: usize) -> u32 {
    rime_key_chars(&cs[start..start + length])
}

fn pack_data(is_prefix: u8, is_complete: u8, is_stop: u8, tn_new: u8, tn_old: u8) -> u8 {
    is_prefix | (is_complete << 1) | (is_stop << 2) | (tn_new << 3) | (tn_old << 5)
}

fn fold_code1(pos1: usize, c1: char) -> u16 {
    ((pos1 & 7) | (char_index(c1) << 3) | (NO_FOLD_CHAR << 11)) as u16
}

fn fold_code2(pos1: usize, c1: char, pos2: usize, c2: char) -> u16 {
    ((pos1 & 7) | (char_index(c1) << 3) | ((pos2 & 7) << 8) | (char_index(c2) << 11)) as u16
}

fn find_sub(haystack: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack
        .windows(needle.len())
        .position(|w| w == needle)
}

fn compute_fold_e(nuc: &str) -> u16 {
    let n: Vec<char> = nuc.chars().flat_map(|c| c.to_lowercase()).collect();
    for (i, &c) in n.iter().enumerate() {
        if c == 'e' {
            return fold_code1(i, 'ê');
        }
    }
    0
}

fn compute_fold_o(nuc: &str) -> u16 {
    let n: Vec<char> = nuc.chars().flat_map(|c| c.to_lowercase()).collect();
    for (i, &c) in n.iter().enumerate() {
        if c == 'o' {
            return fold_code1(i, 'ô');
        }
        if c == 'ơ' && !(i > 0 && n[i - 1] == 'u') {
            return fold_code1(i, 'ô');
        }
    }
    0
}

fn compute_fold_a(nuc: &str) -> u16 {
    let n: Vec<char> = nuc.chars().flat_map(|c| c.to_lowercase()).collect();
    for (i, &c) in n.iter().enumerate() {
        if c == 'a' {
            return fold_code1(i, 'â');
        }
        if c == 'ă' {
            return fold_code1(i, 'â');
        }
    }
    0
}

fn compute_fold_w(nuc: &str) -> FoldW {
    let n: Vec<char> = nuc.chars().flat_map(|c| c.to_lowercase()).collect();
    let uo_pat: Vec<char> = "uo".chars().collect();
    if let Some(uo) = find_sub(&n, &uo_pat) {
        return FoldW {
            primary: fold_code2(uo, 'ư', uo + 1, 'ơ'),
            alt: fold_code2(uo, 'u', uo + 1, 'ơ'),
            primary_lookahead: true,
            alt_lookahead: true,
        };
    }
    let uo_horn_pat: Vec<char> = "uô".chars().collect();
    if let Some(uo) = find_sub(&n, &uo_horn_pat) {
        return FoldW {
            primary: fold_code2(uo, 'ư', uo + 1, 'ơ'),
            alt: fold_code2(uo, 'u', uo + 1, 'ơ'),
            primary_lookahead: true,
            alt_lookahead: true,
        };
    }
    let uo_resolved: Vec<char> = "ươ".chars().collect();
    if find_sub(&n, &uo_resolved).is_some() {
        return FoldW::ZERO;
    }
    let ua_pat: Vec<char> = "ua".chars().collect();
    if let Some(ua) = find_sub(&n, &ua_pat) {
        return FoldW {
            primary: fold_code1(ua, 'ư'),
            alt: 0,
            primary_lookahead: true,
            alt_lookahead: false,
        };
    }
    let oa_pat: Vec<char> = "oa".chars().collect();
    if let Some(oa) = find_sub(&n, &oa_pat) {
        return FoldW {
            primary: fold_code1(oa + 1, 'ă'),
            alt: 0,
            primary_lookahead: true,
            alt_lookahead: false,
        };
    }
    for i in 0..n.len() {
        if n[i] == 'u' {
            let next = i + 1;
            let next_is_oa = next < n.len() && (n[next] == 'o' || n[next] == 'a');
            if !next_is_oa {
                return FoldW {
                    primary: fold_code1(i, 'ư'),
                    ..FoldW::ZERO
                };
            }
            break;
        }
    }
    for i in 0..n.len() {
        if n[i] == 'o' && !(i > 0 && n[i - 1] == 'u') {
            return FoldW {
                primary: fold_code1(i, 'ơ'),
                ..FoldW::ZERO
            };
        }
    }
    if let Some(hat_a) = n.iter().position(|&c| c == 'â') {
        return FoldW {
            primary: fold_code1(hat_a, 'ă'),
            ..FoldW::ZERO
        };
    }
    if let Some(hat_o) = n.iter().position(|&c| c == 'ô') {
        return FoldW {
            primary: fold_code1(hat_o, 'ơ'),
            ..FoldW::ZERO
        };
    }
    if let Some(a) = n.iter().position(|&c| c == 'a') {
        return FoldW {
            primary: fold_code1(a, 'ă'),
            ..FoldW::ZERO
        };
    }
    FoldW::ZERO
}

pub fn raw_key_for_nucleus(nuc: &str) -> String {
    let mut out = String::new();
    for c in nuc.chars().flat_map(|c| c.to_lowercase()) {
        match c {
            'ă' => out.push_str("aw"),
            'â' => out.push_str("aa"),
            'ê' => out.push_str("ee"),
            'ô' => out.push_str("oo"),
            'ơ' => out.push_str("ow"),
            'ư' => out.push_str("uw"),
            _ => out.push(c),
        }
    }
    out
}

fn combine_key(nuc: &str, ch: char) -> u32 {
    let cs: Vec<char> = nuc.chars().collect();
    key_cat(&cs, cs.len(), ch)
}

fn build() -> RimeMap {
    let mut data: HashMap<u32, u8> = HashMap::new();
    let mut fold_e: HashMap<u32, u16> = HashMap::new();
    let mut fold_o: HashMap<u32, u16> = HashMap::new();
    let mut fold_a: HashMap<u32, u16> = HashMap::new();
    let mut fold_w: HashMap<u32, FoldW> = HashMap::new();
    let mut combine: HashMap<u32, String> = HashMap::new();
    let mut alias_resolved: HashMap<u32, Vec<char>> = HashMap::new();
    let mut alias_parked_key: HashMap<u32, u32> = HashMap::new();
    let mut alias_parked_chars: HashMap<u32, Vec<char>> = HashMap::new();

    for spec in NUCLEI {
        if let Some(target) = spec.alias_of {
            let parked_key = rime_key_str(spec.nucleus);
            let resolved_key = rime_key_str(target);
            alias_resolved.insert(parked_key, target.chars().collect());
            alias_parked_key.insert(resolved_key, parked_key);
            alias_parked_chars.insert(resolved_key, spec.nucleus.chars().collect());
        }
    }

    let mut all_rimes: Vec<String> = Vec::new();

    for spec in NUCLEI {
        all_rimes.push(spec.nucleus.to_string());
        let nuc_key = rime_key_str(spec.nucleus);
        data.entry(nuc_key)
            .or_insert(pack_data(1, 1, 0, spec.tn_new, spec.tn_old));
        let fw = compute_fold_w(spec.nucleus);
        fold_e.insert(nuc_key, compute_fold_e(spec.nucleus));
        fold_o.insert(nuc_key, compute_fold_o(spec.nucleus));
        fold_a.insert(nuc_key, compute_fold_a(spec.nucleus));
        fold_w.insert(nuc_key, fw);

        for coda in spec.codas {
            let rime = format!("{}{}", spec.nucleus, coda);
            all_rimes.push(rime.clone());
            let rk = rime_key_str(&rime);
            let is_stop = matches!(*coda, "c" | "ch" | "p" | "t");
            data.entry(rk).or_insert(pack_data(
                1,
                1,
                if is_stop { 1 } else { 0 },
                spec.tn_new_coda,
                spec.tn_new_coda,
            ));
        }
    }

    for r in &all_rimes {
        let cs: Vec<char> = r.chars().collect();
        for len in 1..cs.len() {
            let pk = rime_key_slice(&cs, 0, len);
            data.entry(pk).or_insert(pack_data(1, 0, 0, 0, 0));
        }
    }

    let mut raw_to_display: HashMap<String, String> = HashMap::new();
    for spec in NUCLEI {
        raw_to_display.insert(raw_key_for_nucleus(spec.nucleus), spec.nucleus.to_string());
    }
    for spec in NUCLEI {
        let base_raw = raw_key_for_nucleus(spec.nucleus);
        for v in ['a', 'e', 'i', 'o', 'u'] {
            let combined = match raw_to_display.get(&format!("{}{}", base_raw, v)) {
                Some(c) => c.clone(),
                None => continue,
            };
            if combined == format!("{}{}", spec.nucleus, v) {
                continue;
            }
            combine.insert(combine_key(spec.nucleus, v), combined);
        }
    }

    let syllables = generate_syllable_table();

    RimeMap {
        data,
        fold_e,
        fold_o,
        fold_a,
        fold_w,
        combine,
        syllables,
        alias_resolved,
        alias_parked_key,
        alias_parked_chars,
    }
}

pub fn key_cat(base: &[char], base_len: usize, ext: char) -> u32 {
    let mut chars: u32 = 0;
    for &c in &base[..base_len] {
        chars = (chars << 5) | char_index(c) as u32;
    }
    chars = (chars << 5) | char_index(ext) as u32;
    ((base_len as u32 + 1) << 25) | chars
}

pub fn key_cat_slice(base: &[char], base_len: usize, ext: &[char], ext_len: usize) -> u32 {
    let mut chars: u32 = 0;
    for &c in &base[..base_len] {
        chars = (chars << 5) | char_index(c) as u32;
    }
    for &c in &ext[..ext_len] {
        chars = (chars << 5) | char_index(c) as u32;
    }
    (((base_len + ext_len) as u32) << 25) | chars
}

pub fn extend_key(base_key: u32, cs: &[char], start: usize, length: usize) -> u32 {
    let mut chars = base_key & 0x1FF_FFFF;
    let mut len = base_key >> 25;
    for &c in &cs[start..start + length] {
        chars = (chars << 5) | char_index(c) as u32;
        len += 1;
    }
    (len << 25) | chars
}

pub fn extend_key_single(base_key: u32, c: char) -> u32 {
    let len = (base_key >> 25) + 1;
    let chars = ((base_key & 0x1FF_FFFF) << 5) | char_index(c) as u32;
    (len << 25) | chars
}

pub fn rime_key(s: &str) -> u32 {
    rime_key_str(s)
}

/// Pack an arbitrary char slice into a rime key.
pub fn rime_key_of_chars(cs: &[char]) -> u32 {
    rime_key_chars(cs)
}

pub fn rime_key_slice_of(cs: &[char], start: usize, length: usize) -> u32 {
    rime_key_slice(cs, start, length)
}

pub fn is_valid_prefix(key: u32) -> bool {
    tables().data.contains_key(&key)
}

pub fn is_complete(key: u32) -> bool {
    tables()
        .data
        .get(&key)
        .map_or(false, |v| v & 2 != 0)
}

pub fn is_stop(key: u32) -> bool {
    tables().data.get(&key).map_or(false, |v| v & 4 != 0)
}

pub fn tone_new_at(key: u32) -> u8 {
    tables().data.get(&key).map_or(0, |v| (v >> 3) & 3)
}

pub fn tone_old_at(key: u32) -> u8 {
    tables().data.get(&key).map_or(0, |v| (v >> 5) & 3)
}

pub fn is_valid_prefix_with_tone(key: u32, tone: i32) -> bool {
    let d = match tables().data.get(&key) {
        Some(v) => *v,
        None => return false,
    };
    if tone == 0 {
        return true;
    }
    if d & 4 == 0 {
        return true;
    }
    tone == 1 || tone == 5
}

pub fn is_rime_key_valid_for_tone(key: u32, tone: crate::unicode::Tone) -> bool {
    is_valid_prefix_with_tone(key, tone.index())
}

pub fn determine_tone_position(rime_key: u32, old_tone_placement: bool, nucleus_length: usize) -> usize {
    match tables().data.get(&rime_key) {
        Some(v) if v & 2 != 0 => {
            if old_tone_placement {
                ((*v >> 5) & 3) as usize
            } else {
                ((*v >> 3) & 3) as usize
            }
        }
        _ => nucleus_length.saturating_sub(1),
    }
}

pub fn fold_primary_at_slot(key: u32, fold_key: char) -> u16 {
    let t = tables();
    match to_lower(fold_key) {
        'e' => t.fold_e.get(&key).copied().unwrap_or(0),
        'o' => t.fold_o.get(&key).copied().unwrap_or(0),
        'a' => t.fold_a.get(&key).copied().unwrap_or(0),
        'w' => t.fold_w.get(&key).map_or(0, |f| f.primary),
        _ => 0,
    }
}

pub fn fold_primary(nucleus_key: u32, fold_key: char) -> u16 {
    fold_primary_at_slot(nucleus_key, fold_key)
}

pub fn fold_alt(nucleus_key: u32) -> u16 {
    tables().fold_w.get(&nucleus_key).map_or(0, |f| f.alt)
}

pub fn fold_w_primary_lookahead(nucleus_key: u32) -> bool {
    tables()
        .fold_w
        .get(&nucleus_key)
        .map_or(false, |f| f.primary_lookahead)
}

pub fn fold_pos(code: u16) -> i32 {
    (code & 7) as i32
}

pub fn start_fold_char(c: char) -> char {
    if to_lower(c) == 'w' {
        'ư'
    } else {
        '\0'
    }
}

pub fn apply_fold(nucleus: &[char], code: u16) -> Vec<char> {
    if code == 0 {
        return nucleus.to_vec();
    }
    let c1 = ((code >> 3) & 0x1F) as usize;
    let p1 = (code & 7) as usize;
    if c1 >= RIME_ALPHA.chars().count() || p1 >= nucleus.len() {
        return nucleus.to_vec();
    }
    let mut buf = nucleus.to_vec();
    let alpha: Vec<char> = RIME_ALPHA.chars().collect();
    let ch1 = alpha[c1];
    buf[p1] = if buf[p1].is_uppercase() {
        crate::unicode::to_upper(ch1)
    } else {
        ch1
    };
    let c2 = ((code >> 11) & 0x1F) as usize;
    if c2 < alpha.len() {
        let p2 = ((code >> 8) & 7) as usize;
        if p2 < buf.len() {
            let ch2 = alpha[c2];
            buf[p2] = if buf[p2].is_uppercase() {
                crate::unicode::to_upper(ch2)
            } else {
                ch2
            };
        }
    }
    buf
}

pub fn fold_coda_valid(
    nucleus: &[char],
    nucleus_key: u32,
    fold_key: char,
    tail: char,
    tone_index: i32,
) -> Option<Vec<char>> {
    let code = fold_primary_at_slot(nucleus_key, fold_key);
    if code == 0 {
        return None;
    }
    let folded = apply_fold(nucleus, code);
    if folded == nucleus {
        return None;
    }
    let rk = key_cat(&folded, folded.len(), tail);
    if !is_valid_prefix_with_tone(rk, tone_index) {
        return None;
    }
    Some(folded)
}

pub fn resolve_alias(display: &[char]) -> Option<Vec<char>> {
    let t = tables();
    let resolved = t.alias_resolved.get(&rime_key_chars(display))?;
    let mut uppers = 0u32;
    for (i, &c) in display.iter().enumerate() {
        if c.is_uppercase() {
            uppers |= 1 << i;
        }
    }
    let mut out = Vec::with_capacity(resolved.len());
    for (i, &ch) in resolved.iter().enumerate() {
        if uppers & (1 << i) != 0 {
            out.push(crate::unicode::to_upper(ch));
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

pub fn parked_display_chars(resolved: &[char]) -> Option<Vec<char>> {
    tables()
        .alias_parked_chars
        .get(&rime_key_chars(resolved))
        .cloned()
}

pub fn parked_rime_key(resolved: &[char]) -> u32 {
    tables()
        .alias_parked_key
        .get(&rime_key_chars(resolved))
        .copied()
        .unwrap_or(0)
}

pub fn is_base_vowel(c: char) -> bool {
    BASE_VOWELS.contains(to_lower(c))
}

pub fn is_tone_key(c: char) -> bool {
    TONE_KEYS.contains(to_lower(c))
}

pub fn is_fold_key(c: char) -> bool {
    VOWEL_MOD_KEYS.contains(to_lower(c))
}

pub fn plain_of(folded: char) -> char {
    strip_shape(folded)
}

pub fn fold_key_for(folded: char) -> Option<char> {
    match to_lower(folded) {
        'â' => Some('a'),
        'ê' => Some('e'),
        'ô' => Some('o'),
        'ă' | 'ơ' | 'ư' => Some('w'),
        _ => None,
    }
}

pub fn combine_nucleus(nucleus: &[char], ch: char) -> Option<Vec<char>> {
    let result = tables().combine.get(&key_cat(nucleus, nucleus.len(), ch))?;
    let nucleus_upper = nucleus.first().map(|c| c.is_uppercase()).unwrap_or(false);
    let char_upper = ch.is_uppercase();
    let mut out = Vec::with_capacity(result.chars().count());
    for (i, c) in result.chars().enumerate() {
        let make_upper = if i == 0 { nucleus_upper } else { char_upper };
        out.push(if make_upper {
            crate::unicode::to_upper(c)
        } else {
            c
        });
    }
    Some(out)
}

fn syl_pack_key(s: &str) -> Option<i64> {
    let chars: Vec<char> = s.chars().collect();
    if chars.is_empty() || chars.len() > 10 {
        return None;
    }
    let mut key = (chars.len() as i64) << 55;
    for (i, &c) in chars.iter().enumerate() {
        let idx = c as i64 - 'a' as i64;
        if !(0..26).contains(&idx) {
            return None;
        }
        key |= idx << (50 - 5 * i as i64);
    }
    Some(key)
}

fn syl_ascii_index(c: char) -> Option<usize> {
    let lower = to_lower(c);
    let idx = match lower {
        'ă' | 'â' => 'a',
        'ê' => 'e',
        'ô' | 'ơ' => 'o',
        'ư' => 'u',
        'đ' => 'd',
        other => other,
    };
    let code = idx as i64 - 'a' as i64;
    if (0..26).contains(&code) {
        Some(code as usize)
    } else {
        None
    }
}

fn syl_strip_diacritics(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_lowercase() {
            out.push(c);
            continue;
        }
        if c.is_ascii_uppercase() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        let stripped = strip_diacritics(c);
        if to_lower(stripped) != to_lower(c) {
            out.push(to_lower(stripped));
            continue;
        }
        if let Some(first) = crate::unicode::first_ascii_of(c) {
            out.push(first);
        }
    }
    out
}

pub fn is_syllable_prefix_valid(s: &str) -> bool {
    let key = match syl_pack_key(s) {
        Some(k) => k,
        None => return false,
    };
    tables().syllables.contains(&key)
}

pub fn is_syllable_display_prefix_valid(display: &str) -> bool {
    if display.is_empty() {
        return true;
    }
    let ascii = syl_strip_diacritics(display);
    if ascii.is_empty() {
        return true;
    }
    is_syllable_prefix_valid(&ascii)
}

pub fn is_syllable_display_prefix_valid_char(onset: &[char], c: char) -> bool {
    let total = onset.len() + 1;
    if total > 10 {
        return false;
    }
    let mut key = (total as i64) << 55;
    for (i, &ch) in onset.iter().enumerate() {
        let idx = match syl_ascii_index(ch) {
            Some(i) => i,
            None => {
                let s: String = onset.iter().collect::<String>() + &c.to_string();
                return is_syllable_display_prefix_valid(&s);
            }
        };
        key |= (idx as i64) << (50 - 5 * i as i64);
    }
    let idx = match syl_ascii_index(c) {
        Some(i) => i,
        None => {
            let s: String = onset.iter().collect::<String>() + &c.to_string();
            return is_syllable_display_prefix_valid(&s);
        }
    };
    key |= (idx as i64) << (50 - 5 * (total - 1) as i64);
    tables().syllables.contains(&key)
}

fn onset_allows_first_vowel(onset: &str, vowel: char) -> bool {
    if onset::is_gi_onset(onset) {
        return true;
    }
    if onset::is_qu_onset(onset) {
        return matches!(vowel, 'a' | 'e' | 'i' | 'o' | 'y');
    }
    match onset {
        "c" => matches!(
            vowel,
            'a' | 'ă' | 'â' | 'o' | 'ô' | 'ơ' | 'u' | 'ư'
        ),
        "k" => matches!(vowel, 'e' | 'ê' | 'i' | 'y'),
        "g" => matches!(
            vowel,
            'a' | 'ă' | 'â' | 'o' | 'ô' | 'ơ' | 'u' | 'ư'
        ),
        "gh" => matches!(vowel, 'e' | 'ê' | 'i'),
        "ng" => matches!(
            vowel,
            'a' | 'ă' | 'â' | 'o' | 'ô' | 'ơ' | 'u' | 'ư'
        ),
        "ngh" => matches!(vowel, 'e' | 'ê' | 'i'),
        _ => true,
    }
}

fn generate_syllable_table() -> HashSet<i64> {
    let mut table = HashSet::new();
    let mut insert = |s: &str| {
        if let Some(k) = syl_pack_key(s) {
            table.insert(k);
        }
    };

    for onset in ALL_ONSETS {
        if *onset == "w" {
            continue;
        }
        insert(onset);
        let chars: Vec<char> = onset.chars().collect();
        for len in 1..chars.len() {
            let p: String = chars[..len].iter().collect();
            insert(&p);
        }
    }
    for spec in NUCLEI {
        insert(spec.nucleus);
    }
    for onset in ALL_ONSETS {
        if *onset == "w" {
            continue;
        }
        for spec in NUCLEI {
            let nuc = spec.nucleus;
            let first_char = to_lower(nuc.chars().next().unwrap());
            if !onset_allows_first_vowel(onset, first_char) {
                continue;
            }
            let syllable = if onset::is_gi_onset(onset)
                && (nuc == "i" || nuc.starts_with('i'))
            {
                if nuc == "i" {
                    "gi".to_string()
                } else {
                    format!("gi{}", &nuc[1..])
                }
            } else {
                format!("{}{}", onset, nuc)
            };
            let onset_len = onset.chars().count();
            let syl_chars: Vec<char> = syllable.chars().collect();
            for len in onset_len..=syl_chars.len() {
                let p: String = syl_chars[..len].iter().collect();
                insert(&p);
            }
            for coda in spec.codas {
                let closed = format!("{}{}", syllable, coda);
                let closed_chars: Vec<char> = closed.chars().collect();
                for len in onset_len..=closed_chars.len() {
                    let p: String = closed_chars[..len].iter().collect();
                    insert(&p);
                }
            }
        }
    }
    table
}
