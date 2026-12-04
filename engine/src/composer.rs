// SPDX-License-Identifier: AGPL-3.0-or-later
//! Single-resegment Vietnamese Telex composer — port of
//! `VietnameseComposer.kt` from GoViet.
//!
//! The composer derives every state from the raw key buffer.  Nothing is
//! incrementally mutated between keystrokes beyond the raw buffer itself, which
//! is what makes `process(raw)` and `processKey` agree by construction.

use std::sync::OnceLock;

use crate::onset;
use crate::rime;
use crate::unicode::{
    apply_casing_from_raw, apply_tone, normalize_nfc, strip_tone, strip_tone_from_word, to_lower,
    to_upper, tone_of, Tone,
};

#[derive(Clone, Debug, Default)]
pub struct EngineOptions {
    pub macro_enabled: bool,
    pub direct_w: bool,
    pub old_tone_placement: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompositionResult {
    Update(String),
    CommitAndStartNew { commit_text: String, new_char: char },
}

impl CompositionResult {
    pub fn text(&self) -> &str {
        match self {
            CompositionResult::Update(s) => s,
            CompositionResult::CommitAndStartNew { commit_text, .. } => commit_text,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SyllableState {
    pub onset: Vec<char>,
    pub nucleus: Vec<char>,
    pub coda: Vec<char>,
    pub tone: Tone,
    pub raw_suffix: Vec<char>,
    pub parked: bool,
}

impl SyllableState {
    pub fn reset(&mut self) {
        self.onset.clear();
        self.nucleus.clear();
        self.coda.clear();
        self.tone = Tone::None;
        self.raw_suffix.clear();
        self.parked = false;
    }

    pub fn is_empty(&self) -> bool {
        self.onset.is_empty()
            && self.nucleus.is_empty()
            && self.coda.is_empty()
            && self.raw_suffix.is_empty()
    }

    pub fn append_nucleus_display(&self, out: &mut Vec<char>) {
        if !self.parked {
            out.extend_from_slice(&self.nucleus);
            return;
        }
        match rime::parked_display_chars(&self.nucleus) {
            Some(chars) => {
                for (i, ch) in chars.iter().enumerate() {
                    let upper = i < self.nucleus.len() && self.nucleus[i].is_uppercase();
                    out.push(if upper { to_upper(*ch) } else { *ch });
                }
            }
            None => out.extend_from_slice(&self.nucleus),
        }
    }

    pub fn to_display_string(&self, old_tone_placement: bool) -> String {
        let mut out = Vec::new();
        self.to_display_buffer(&mut out, old_tone_placement);
        out.into_iter().collect()
    }

    pub fn to_display_buffer(&self, out: &mut Vec<char>, old_tone_placement: bool) {
        out.clear();
        if self.is_empty() {
            return;
        }
        if self.parked {
            out.extend_from_slice(&self.onset);
            self.append_nucleus_display(out);
            out.extend_from_slice(&self.raw_suffix);
            return;
        }
        if self.tone == Tone::None || self.nucleus.is_empty() {
            out.extend_from_slice(&self.onset);
            self.append_nucleus_display(out);
            out.extend_from_slice(&self.coda);
            out.extend_from_slice(&self.raw_suffix);
            return;
        }
        let rime_key = rime::key_cat_slice(&self.nucleus, self.nucleus.len(), &self.coda, self.coda.len());
        let mut tone_idx =
            rime::determine_tone_position(rime_key, old_tone_placement, self.nucleus.len());
        if self.coda.is_empty() && !self.raw_suffix.is_empty() {
            let pending = self.pending_fold_coda_index();
            if pending >= 0 {
                tone_idx = pending as usize;
            }
        }
        out.extend_from_slice(&self.onset);
        for (i, &ch) in self.nucleus.iter().enumerate() {
            if i == tone_idx {
                out.push(apply_tone(ch, self.tone));
            } else {
                out.push(ch);
            }
        }
        out.extend_from_slice(&self.coda);
        out.extend_from_slice(&self.raw_suffix);
    }

    fn pending_fold_coda_index(&self) -> i32 {
        if self.nucleus.is_empty() || !self.coda.is_empty() || self.raw_suffix.is_empty() {
            return -1;
        }
        let c0 = to_lower(self.raw_suffix[0]);
        if !matches!(c0, 'm' | 'p' | 'n' | 't' | 'c') {
            return -1;
        }
        let key = rime::rime_key_of_chars(&self.nucleus);
        for fk in rime::VOWEL_MOD_KEYS.chars() {
            if rime::fold_coda_valid(&self.nucleus, key, fk, c0, 0).is_some() {
                return (self.nucleus.len() as i32 - 1).max(0);
            }
        }
        -1
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum NucleusExtend {
    Rejected,
    Extended,
    DisplayRejected,
}

#[derive(Clone, Debug)]
struct FoldAnchor {
    key: char,
    raw_pos: i32,
    standalone: bool,
    plain_nucleus: Vec<char>,
}

impl FoldAnchor {
    fn new() -> FoldAnchor {
        FoldAnchor {
            key: '\0',
            raw_pos: -1,
            standalone: false,
            plain_nucleus: Vec::new(),
        }
    }

    fn active(&self) -> bool {
        self.key != '\0'
    }

    fn set(&mut self, key: char, raw_pos: i32, plain: Option<&[char]>, standalone: bool) {
        self.key = key;
        self.raw_pos = raw_pos;
        self.standalone = standalone;
        self.plain_nucleus.clear();
        if let Some(p) = plain {
            self.plain_nucleus.extend_from_slice(p);
        }
    }

    fn clear(&mut self) {
        self.key = '\0';
        self.raw_pos = -1;
        self.standalone = false;
        self.plain_nucleus.clear();
    }
}

struct ScanCtx {
    o_key: u32,
    nuc_key: u32,
    rime_key: u32,
    last_tone_key: char,
    open: bool,
    just_untoggled: bool,
    fold: FoldAnchor,
    pending_tone: Tone,
    pending_tone_key: char,
}

impl ScanCtx {
    fn new() -> ScanCtx {
        ScanCtx {
            o_key: 0,
            nuc_key: 0,
            rime_key: 0,
            last_tone_key: '\0',
            open: true,
            just_untoggled: false,
            fold: FoldAnchor::new(),
            pending_tone: Tone::None,
            pending_tone_key: '\0',
        }
    }

    fn reset(&mut self, o_key: u32) {
        self.o_key = o_key;
        self.nuc_key = 0;
        self.rime_key = 0;
        self.last_tone_key = '\0';
        self.open = true;
        self.just_untoggled = false;
        self.fold.clear();
        self.pending_tone = Tone::None;
        self.pending_tone_key = '\0';
    }

    fn repack_nucleus(&mut self, out: &SyllableState) {
        self.nuc_key = rime::rime_key_of_chars(&out.nucleus);
        self.rime_key = rime::extend_key(self.nuc_key, &out.coda, 0, out.coda.len());
    }
}

#[derive(Clone, Debug)]
pub struct AdoptResult {
    pub is_valid: bool,
    pub onset_length: usize,
    pub canonical_raw: String,
    pub canonical_fold_last: Option<String>,
    pub nucleus_length: usize,
}

pub struct Composer {
    pub options: EngineOptions,
    pub vietnamese_mode_enabled: bool,
    pub auto_capitalize: bool,
    pub compose_as_vietnamese: bool,
    process_raw: Vec<char>,
    process_state: SyllableState,
}

impl Default for Composer {
    fn default() -> Self {
        Self::new()
    }
}

impl Composer {
    pub fn new() -> Composer {
        Composer {
            options: EngineOptions::default(),
            vietnamese_mode_enabled: true,
            auto_capitalize: false,
            compose_as_vietnamese: true,
            process_raw: Vec::new(),
            process_state: SyllableState::default(),
        }
    }

    pub fn reset(&mut self) {
        self.process_raw.clear();
        self.process_state.reset();
        self.compose_as_vietnamese = true;
    }

    pub fn to_display_string(&self) -> String {
        self.process_state
            .to_display_string(self.options.old_tone_placement)
    }

    pub fn is_composing(&self) -> bool {
        !self.process_raw.is_empty()
    }

    pub fn composing_raw(&self) -> String {
        self.process_raw.iter().collect()
    }

    pub fn composing_raw_length(&self) -> usize {
        self.process_raw.len()
    }

    pub fn literal_tail_length(&self) -> usize {
        self.process_state.raw_suffix.len()
    }

    fn refresh_process_state(&mut self) {
        if self.compose_as_vietnamese {
            let raw = self.process_raw.clone();
            let mut state = SyllableState::default();
            self.resegment(&raw, &mut state);
            self.process_state = state;
        } else {
            self.process_state.reset();
            self.process_state.raw_suffix = self.process_raw.clone();
        }
    }

    pub fn set_composing_raw(&mut self, raw: &str) {
        self.process_raw = raw.chars().collect();
        self.refresh_process_state();
    }

    pub fn insert_composing_key(&mut self, index: usize, key: char) {
        if index >= self.process_raw.len() {
            self.process_raw.push(key);
        } else {
            self.process_raw.insert(index, key);
        }
        self.refresh_process_state();
    }

    pub fn process_key(&mut self, key: char) -> CompositionResult {
        if is_boundary_key(key) {
            let commit_text = self
                .process_state
                .to_display_string(self.options.old_tone_placement);
            self.process_raw.clear();
            self.process_state.reset();
            self.compose_as_vietnamese = true;
            return CompositionResult::CommitAndStartNew {
                commit_text,
                new_char: key,
            };
        }
        let len = self.process_raw.len();
        self.insert_composing_key(len, key);
        CompositionResult::Update(
            self.process_state
                .to_display_string(self.options.old_tone_placement),
        )
    }

    pub fn backspace(&mut self) -> String {
        if self.process_raw.is_empty() {
            return String::new();
        }
        let display = self
            .process_state
            .to_display_string(self.options.old_tone_placement);
        let chars: Vec<char> = display.chars().collect();
        let start = previous_boundary(&chars, chars.len());
        if start == 0 {
            self.process_raw.clear();
            self.process_state.reset();
            return String::new();
        }
        let survivor: String = chars[..start].iter().collect();
        let canonical = self.adopt_round_trip(&survivor);
        self.compose_as_vietnamese = canonical.is_some();
        match canonical {
            Some(raw) => self.set_composing_raw(&raw),
            None => self.set_composing_raw(&survivor),
        }
        self.process_state
            .to_display_string(self.options.old_tone_placement)
    }

    fn resegment(&self, raw: &[char], out: &mut SyllableState) {
        out.reset();
        if raw.is_empty() {
            return;
        }
        self.match_onset(raw, out);
        let mut ctx = ScanCtx::new();
        let o_key = if out.onset.is_empty() {
            0
        } else {
            onset::onset_key_of(&out.onset)
        };
        ctx.reset(o_key);
        self.scan_body(raw, out, &mut ctx);
    }

    fn match_onset(&self, raw: &[char], out: &mut SyllableState) {
        let len = raw.len();
        if len == 0 || !onset::is_consonant(raw[0]) {
            return;
        }
        let max_onset = len.min(3);
        let mut onset_end = 0usize;
        for onset_len in (1..=max_onset).rev() {
            if onset::is_complete_onset_chars(raw, 0, onset_len) {
                if onset_len == 1 && rime::is_base_vowel(raw[0]) {
                    continue;
                }
                if !self.options.direct_w
                    && onset_len == 1
                    && to_lower(raw[0]) == 'w'
                {
                    continue;
                }
                if onset_len > 1 && onset::is_onset_needing_vowel_chars(raw, 0, onset_len) {
                    let mut vowel_after = false;
                    for &ch in &raw[onset_len..] {
                        let ch = to_lower(ch);
                        if rime::is_base_vowel(ch) || ch == 'w' {
                            vowel_after = true;
                            break;
                        }
                    }
                    if !vowel_after {
                        continue;
                    }
                }
                onset_end = onset_len;
                break;
            }
        }
        if onset_end > 0 {
            out.onset = raw[..onset_end].to_vec();
        }
    }

    fn scan_body(&self, raw: &[char], out: &mut SyllableState, ctx: &mut ScanCtx) {
        let mut pos = out.onset.len();
        while pos < raw.len() {
            let c = raw[pos];
            let c_low = to_lower(c);

            if self.try_onset_fold(c, c_low, out, ctx) {
                pos += 1;
                continue;
            }

            let cat = key_cat(c_low);
            if cat & CAT_TONE != 0 {
                self.handle_tone_key(c, c_low, out, ctx);
            } else if cat & CAT_FOLD != 0 {
                if c_low == 'w' {
                    self.handle_w_key(raw, c, pos, out, ctx);
                } else {
                    self.handle_modifier_key(raw, c, c_low, pos, out, ctx);
                }
            } else if cat & CAT_VOWEL != 0 && ctx.open && self.try_plain_vowel(c, out, ctx) {
                // consumed
            } else if cat & CAT_CONSONANT != 0
                && ctx.open
                && !out.nucleus.is_empty()
                && self.try_coda(c, out, ctx)
            {
                // consumed
            } else {
                lock_literal(out, ctx, c);
            }
            pos += 1;
        }
    }

    fn try_onset_fold(
        &self,
        c: char,
        c_low: char,
        out: &mut SyllableState,
        ctx: &mut ScanCtx,
    ) -> bool {
        if !ctx.open || out.onset.is_empty() || !onset::is_registered_fold_key(c_low) {
            return false;
        }
        let o_fold = onset::fold_target(ctx.o_key, c_low);
        if o_fold != 0 {
            let folded = onset::apply_fold(&out.onset.iter().collect::<String>(), o_fold);
            out.onset = folded.chars().collect();
            ctx.o_key = onset::onset_key_of(&out.onset);
            return true;
        }
        let uf_key = onset::fold_key_for_target(ctx.o_key);
        if uf_key != '\0' && c_low == uf_key {
            let unfolded = onset::unfold_onset(&out.onset.iter().collect::<String>(), uf_key);
            out.onset = unfolded.chars().collect();
            ctx.o_key = onset::onset_key_of(&out.onset);
            lock_literal(out, ctx, c);
            return true;
        }
        false
    }

    fn handle_tone_key(&self, c: char, c_low: char, out: &mut SyllableState, ctx: &mut ScanCtx) {
        if !ctx.open {
            out.raw_suffix.push(c);
            return;
        }
        let target_tone = Tone::from_key(c_low);
        if target_tone.is_some() && !out.nucleus.is_empty() {
            if out.nucleus.len() >= 2 {
                let n0 = to_lower(out.nucleus[0]);
                let n1 = to_lower(out.nucleus[1]);
                if (n0 == 'a' && n1 == 'a') || (n0 == 'e' && n1 == 'e') {
                    lock_literal(out, ctx, c);
                    return;
                }
            }
            let target = target_tone.unwrap();
            if target == Tone::None && out.tone == Tone::None {
                lock_literal(out, ctx, c);
                return;
            }
            if target == Tone::None && out.tone != Tone::None {
                out.tone = Tone::None;
                ctx.last_tone_key = '\0';
                return;
            }
            if ctx.last_tone_key != '\0' && c_low == ctx.last_tone_key {
                if out.tone != Tone::None {
                    out.tone = Tone::None;
                    ctx.last_tone_key = '\0';
                }
                lock_literal(out, ctx, c);
                return;
            }
            if rime::is_rime_key_valid_for_tone(ctx.rime_key, target) {
                out.parked = false;
                out.tone = target;
                ctx.last_tone_key = c_low;
            } else {
                lock_literal(out, ctx, c);
            }
            return;
        }
        if out.nucleus.is_empty()
            && onset::is_onset_parking_early_tone(&out.onset.iter().collect::<String>())
        {
            if let Some(target) = target_tone {
                if target != Tone::None {
                    if ctx.pending_tone != Tone::None && c_low == ctx.pending_tone_key {
                        ctx.pending_tone = Tone::None;
                        ctx.pending_tone_key = '\0';
                    } else {
                        ctx.pending_tone = target;
                        ctx.pending_tone_key = c_low;
                    }
                    return;
                }
            }
            if target_tone == Some(Tone::None) && ctx.pending_tone != Tone::None {
                ctx.pending_tone = Tone::None;
                ctx.pending_tone_key = '\0';
                return;
            }
        }
        lock_literal(out, ctx, c);
    }

    fn handle_w_key(
        &self,
        raw: &[char],
        c: char,
        pos: usize,
        out: &mut SyllableState,
        ctx: &mut ScanCtx,
    ) {
        if !self.options.direct_w
            && ctx.open
            && out.nucleus.is_empty()
            && (out.onset.is_empty() || to_lower(out.onset[0]) != 'w')
        {
            let start_fold = rime::start_fold_char(c);
            if start_fold != '\0' {
                let w_char = if c.is_uppercase() {
                    to_upper(start_fold)
                } else {
                    start_fold
                };
                let combo_ok = out.onset.is_empty()
                    || rime::is_syllable_display_prefix_valid_char(&out.onset, w_char);
                if combo_ok {
                    out.nucleus = vec![w_char];
                    out.parked = false;
                    ctx.repack_nucleus(out);
                    ctx.fold.set('w', pos as i32, None, true);
                    self.apply_pending_tone(out, ctx);
                    return;
                }
            }
        }
        self.handle_modifier_key(raw, c, 'w', pos, out, ctx);
    }

    fn handle_modifier_key(
        &self,
        raw: &[char],
        c: char,
        c_low: char,
        pos: usize,
        out: &mut SyllableState,
        ctx: &mut ScanCtx,
    ) {
        if ctx.open && !out.nucleus.is_empty() && !ctx.just_untoggled {
            let adjacent = pos as i32 == ctx.fold.raw_pos + 1;
            let w_with_coda =
                c_low == 'w' && !out.coda.is_empty() && (pos as i32) > ctx.fold.raw_pos;
            let tail_ok = is_fold_tail_coda_or_semivowel(raw, ctx.fold.raw_pos, pos as i32);
            if ctx.fold.active()
                && c_low == ctx.fold.key
                && (adjacent || w_with_coda || tail_ok)
                && out.nucleus != ctx.fold.plain_nucleus
            {
                if ctx.fold.standalone {
                    out.nucleus.clear();
                    out.parked = false;
                    out.raw_suffix.push(c);
                    ctx.open = false;
                } else {
                    out.nucleus = unfold_to_base(&out.nucleus);
                    out.parked = false;
                    if !out.coda.is_empty() {
                        out.raw_suffix.push(c);
                        ctx.open = false;
                    } else {
                        out.nucleus.push(c);
                    }
                }
                ctx.fold.clear();
                ctx.repack_nucleus(out);
                ctx.just_untoggled = true;
                return;
            }

            let mut display = Vec::new();
            out.append_nucleus_display(&mut display);
            let fold_idx = self.apply_fold_rules(c, ctx.nuc_key, pos, raw, out);
            if fold_idx >= 0 {
                ctx.fold.set(c_low, pos as i32, Some(&display), false);
                ctx.repack_nucleus(out);
                ctx.just_untoggled = false;
                return;
            }
        }
        if ctx.open && !out.nucleus.is_empty() && c_low != 'w' {
            if let Some(combo) = rime::combine_nucleus(&out.nucleus, c) {
                out.nucleus = combo;
                out.parked = false;
                ctx.repack_nucleus(out);
                return;
            }
        }
        if ctx.open {
            match self.extend_nucleus(c, out, ctx, false) {
                NucleusExtend::Extended => {
                    ctx.fold.clear();
                    self.apply_pending_tone(out, ctx);
                    return;
                }
                NucleusExtend::DisplayRejected => {
                    lock_literal(out, ctx, c);
                    return;
                }
                NucleusExtend::Rejected => {}
            }
        }
        ctx.just_untoggled = false;
        lock_literal(out, ctx, c);
    }

    fn try_plain_vowel(&self, c: char, out: &mut SyllableState, ctx: &mut ScanCtx) -> bool {
        if out.nucleus.is_empty() {
            if !out.onset.is_empty()
                && !rime::is_syllable_display_prefix_valid_char(&out.onset, c)
            {
                return false;
            }
            out.nucleus = vec![c];
            out.parked = false;
            ctx.repack_nucleus(out);
            ctx.just_untoggled = false;
            self.apply_pending_tone(out, ctx);
            return true;
        }
        self.extend_nucleus(c, out, ctx, true) == NucleusExtend::Extended
    }

    fn extend_nucleus(
        &self,
        c: char,
        out: &mut SyllableState,
        ctx: &mut ScanCtx,
        resolve_alias_first: bool,
    ) -> NucleusExtend {
        if !out.coda.is_empty() {
            return NucleusExtend::Rejected;
        }
        let candidate_key = rime::extend_key_single(ctx.nuc_key, c);
        if !rime::is_valid_prefix(candidate_key) {
            return NucleusExtend::Rejected;
        }
        if out.nucleus.is_empty()
            && !out.onset.is_empty()
            && !rime::is_syllable_display_prefix_valid_char(&out.onset, c)
        {
            return NucleusExtend::DisplayRejected;
        }
        if resolve_alias_first {
            out.parked = false;
        }
        out.nucleus.push(c);
        if let Some(resolved) = rime::resolve_alias(&out.nucleus) {
            out.nucleus = resolved;
            out.parked = true;
        } else {
            out.parked = false;
        }
        ctx.repack_nucleus(out);
        NucleusExtend::Extended
    }

    fn try_coda(&self, c: char, out: &mut SyllableState, ctx: &mut ScanCtx) -> bool {
        if out.coda.len() >= 2 {
            lock_literal(out, ctx, c);
            return true;
        }
        let key = rime::extend_key_single(ctx.rime_key, c);
        if !rime::is_valid_prefix_with_tone(key, out.tone.index()) {
            lock_literal(out, ctx, c);
            return true;
        }
        out.parked = false;
        out.coda.push(c);
        ctx.rime_key = key;
        true
    }

    fn apply_fold_rules(
        &self,
        c: char,
        nuc_key: u32,
        raw_pos: usize,
        raw: &[char],
        out: &mut SyllableState,
    ) -> i32 {
        let nuc_for_fold: Vec<char> = if out.parked {
            let mut v = Vec::new();
            out.append_nucleus_display(&mut v);
            v
        } else {
            out.nucleus.clone()
        };
        let slot = if out.parked {
            rime::parked_rime_key(&out.nucleus)
        } else {
            nuc_key
        };
        let primary = rime::fold_primary_at_slot(slot, c);
        if primary == 0 {
            return -1;
        }
        let alt = if to_lower(c) == 'w' {
            rime::fold_alt(slot)
        } else {
            0
        };

        if alt == 0 {
            let new_nuc = rime::apply_fold(&nuc_for_fold, primary);
            let mut ok = self.is_valid_rime(&new_nuc, &out.coda);
            if !ok && rime::fold_w_primary_lookahead(slot) {
                let tail = self.predict_consonant_tail(raw, raw_pos + 1);
                if !tail.is_empty() {
                    ok = self.is_valid_rime_tail(&new_nuc, &out.coda, &tail);
                }
            }
            if !ok {
                return -1;
            }
            out.nucleus = new_nuc;
            out.parked = false;
            return rime::fold_pos(primary);
        }

        let tail = self.predict_consonant_tail(raw, raw_pos + 1);
        let prim_nuc = rime::apply_fold(&nuc_for_fold, primary);
        let alt_nuc = rime::apply_fold(&nuc_for_fold, alt);

        let mut chosen =
            self.pick_w_variant(&out.coda, &tail, &prim_nuc, &alt_nuc, raw, raw_pos, out);
        if chosen.is_none() && !tail.is_empty() {
            for k in (0..tail.len()).rev() {
                chosen =
                    self.pick_w_variant(&out.coda, &tail[..k], &prim_nuc, &alt_nuc, raw, raw_pos, out);
                if chosen.is_some() {
                    break;
                }
            }
        }
        match chosen {
            Some(nuc) => {
                out.nucleus = nuc;
                out.parked = false;
                rime::fold_pos(primary)
            }
            None => -1,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pick_w_variant(
        &self,
        coda: &[char],
        tail: &[char],
        prim_nuc: &[char],
        alt_nuc: &[char],
        raw: &[char],
        raw_pos: usize,
        out: &SyllableState,
    ) -> Option<Vec<char>> {
        let pv = self.is_valid_rime_tail(prim_nuc, coda, tail);
        let av = self.is_valid_rime_tail(alt_nuc, coda, tail);
        if pv != av {
            return Some(if pv { prim_nuc.to_vec() } else { alt_nuc.to_vec() });
        }
        if !pv {
            return None;
        }
        let vt = self.predict_vowel_tail(raw, raw_pos + 1);
        if !vt.is_empty() {
            let prim_key = rime::key_cat_slice(prim_nuc, prim_nuc.len(), &vt, vt.len());
            let alt_key = rime::key_cat_slice(alt_nuc, alt_nuc.len(), &vt, vt.len());
            let pe = rime::is_valid_prefix(rime::extend_key(prim_key, coda, 0, coda.len()));
            let ae = rime::is_valid_prefix(rime::extend_key(alt_key, coda, 0, coda.len()));
            if pe != ae {
                return Some(if pe { prim_nuc.to_vec() } else { alt_nuc.to_vec() });
            }
        }
        let open_uo_ok = out.onset.is_empty() || onset::allows_open_uo(&out.onset);
        Some(if !coda.is_empty() || !open_uo_ok {
            prim_nuc.to_vec()
        } else {
            alt_nuc.to_vec()
        })
    }

    fn is_valid_rime(&self, nucleus: &[char], coda: &[char]) -> bool {
        rime::is_valid_prefix(rime::key_cat_slice(nucleus, nucleus.len(), coda, coda.len()))
    }

    fn is_valid_rime_tail(&self, nucleus: &[char], coda: &[char], tail: &[char]) -> bool {
        let key = rime::extend_key(
            rime::key_cat_slice(nucleus, nucleus.len(), coda, coda.len()),
            tail,
            0,
            tail.len(),
        );
        rime::is_valid_prefix(key)
    }

    fn predict_consonant_tail(&self, raw: &[char], from: usize) -> Vec<char> {
        let mut out = Vec::new();
        let mut i = from;
        while i < raw.len() {
            let c = to_lower(raw[i]);
            if rime::is_tone_key(c) || rime::is_fold_key(c) {
                i += 1;
                continue;
            }
            if onset::is_consonant(c) {
                out.push(c);
                i += 1;
            } else {
                break;
            }
        }
        out
    }

    fn predict_vowel_tail(&self, raw: &[char], from: usize) -> Vec<char> {
        let mut out = Vec::new();
        let mut i = from;
        while i < raw.len() {
            let c = to_lower(raw[i]);
            if rime::is_base_vowel(c) {
                out.push(c);
                i += 1;
            } else {
                break;
            }
        }
        out
    }

    fn apply_pending_tone(&self, out: &mut SyllableState, ctx: &mut ScanCtx) {
        if ctx.pending_tone != Tone::None {
            let rk = rime::key_cat_slice(
                &out.nucleus,
                out.nucleus.len(),
                &out.coda,
                out.coda.len(),
            );
            if rime::is_rime_key_valid_for_tone(rk, ctx.pending_tone) {
                out.tone = ctx.pending_tone;
                ctx.last_tone_key = ctx.pending_tone_key;
            }
            ctx.pending_tone = Tone::None;
            ctx.pending_tone_key = '\0';
        }
    }

    pub fn compile_raw_into(&self, raw: &[char], vietnamese: bool, out: &mut Vec<char>) {
        out.clear();
        if raw.is_empty() {
            return;
        }
        if !vietnamese || !self.vietnamese_mode_enabled {
            out.extend_from_slice(raw);
            return;
        }
        let mut replay = SyllableState::default();
        let mut rendered = Vec::new();
        let mut i = 0;
        while i < raw.len() {
            if is_boundary_key(raw[i]) {
                out.push(raw[i]);
                replay.reset();
                i += 1;
                continue;
            }
            let start = i;
            while i < raw.len() && !is_boundary_key(raw[i]) {
                i += 1;
            }
            self.resegment(&raw[start..i], &mut replay);
            replay.to_display_buffer(&mut rendered, self.options.old_tone_placement);
            out.extend_from_slice(&rendered);
        }
    }

    pub fn process(&self, raw: &str) -> String {
        if raw.is_empty() {
            return String::new();
        }
        let chars: Vec<char> = raw.chars().collect();
        let mut out = Vec::new();
        self.compile_raw_into(&chars, true, &mut out);
        out.into_iter().collect()
    }

    pub fn adopt_word(&self, word: &str) -> Option<AdoptResult> {
        if word.is_empty() {
            return None;
        }
        let nfc_word = normalize_nfc(word);
        let nfc_chars: Vec<char> = nfc_word.chars().collect();

        let mut detected_tone = Tone::None;
        let mut untoned = String::new();
        for &c in &nfc_chars {
            let t = tone_of(c);
            if t != Tone::None && detected_tone == Tone::None {
                detected_tone = t;
            }
            untoned.push(strip_tone(c));
        }
        let base_word = untoned;
        let base_chars: Vec<char> = base_word.chars().collect();
        let base_lower: String = base_chars.iter().map(|&c| to_lower(c)).collect();

        let onset_len = onset::longest_onset_prefix(&base_lower);
        let mut onset: Vec<char> = base_chars[..onset_len].to_vec();
        let mut remaining_after_onset: Vec<char> = base_chars[onset_len..].to_vec();

        let nucleus_end = scan_nucleus_end(&remaining_after_onset);
        let mut nucleus: Vec<char> = remaining_after_onset[..nucleus_end].to_vec();
        let mut remaining_after_nucleus: Vec<char> =
            remaining_after_onset[nucleus_end..].to_vec();

        if nucleus.is_empty() && onset::is_gi_onset(&chars_to_string(&onset)) {
            let shorter_len = onset.len().saturating_sub(1);
            let shorter: Vec<char> = base_chars[..shorter_len].to_vec();
            if onset::is_complete_onset(&chars_to_string(&shorter)) {
                onset = shorter;
                remaining_after_onset = base_chars[onset.len()..].to_vec();
                let nuc_end2 = scan_nucleus_end(&remaining_after_onset);
                nucleus = remaining_after_onset[..nuc_end2].to_vec();
                remaining_after_nucleus = remaining_after_onset[nuc_end2..].to_vec();
            }
        }

        let mut coda: Vec<char> = Vec::new();
        let mut raw_suffix: Vec<char> = Vec::new();
        if !nucleus.is_empty() {
            let rem_lower: String = remaining_after_nucleus
                .iter()
                .map(|&c| to_lower(c))
                .collect();
            let mut matched_coda = false;
            for cand in rime::CODAS {
                if rem_lower.starts_with(cand) {
                    let candidate_rime: String = nucleus
                        .iter()
                        .map(|&c| to_lower(c))
                        .collect::<String>()
                        + cand;
                    let candidate_key = rime::rime_key(&candidate_rime.to_lowercase());
                    if rime::is_rime_key_valid_for_tone(candidate_key, detected_tone) {
                        coda = remaining_after_nucleus[..cand.chars().count()].to_vec();
                        raw_suffix = remaining_after_nucleus[cand.chars().count()..].to_vec();
                        matched_coda = true;
                        break;
                    }
                }
            }
            if !matched_coda {
                raw_suffix = remaining_after_nucleus;
            }
        } else {
            raw_suffix = remaining_after_nucleus;
        }

        let nucleus_str = chars_to_string(&nucleus);
        let rime_nucleus = if nucleus_str.to_lowercase() == "ưo" {
            "uo".to_string()
        } else {
            nucleus_str.clone()
        };
        let rime_key_str = rime_nucleus.to_lowercase() + &chars_to_string(&coda).to_lowercase();
        let rime_key_full = if rime_key_str.is_empty() {
            0
        } else {
            rime::rime_key(&rime_key_str)
        };
        let has_valid_rime = !nucleus.is_empty() && rime::is_valid_prefix(rime_key_full);
        let valid_tone = if has_valid_rime {
            detected_tone
        } else {
            Tone::None
        };
        let valid_suffix: Vec<char> = if has_valid_rime {
            raw_suffix.clone()
        } else if detected_tone != Tone::None {
            word.chars().skip(onset.len()).collect()
        } else {
            raw_suffix.clone()
        };

        let is_valid_rime_or_prefix = if nucleus.is_empty() {
            !onset.is_empty() && coda.is_empty()
        } else {
            rime::is_rime_key_valid_for_tone(rime_key_full, valid_tone)
        };
        let is_valid = valid_suffix.is_empty() && is_valid_rime_or_prefix;

        let (canonical_raw, canonical_fold_last) = if is_valid {
            let nucleus_raw: Vec<char> = nucleus_to_raw(&nucleus).chars().collect();
            let canonical = canonical_raw_of(
                &onset,
                &nucleus,
                &nucleus_raw,
                &coda,
                None,
                valid_tone,
                word,
            );
            let fold_last =
                canonical_fold_last_raw(&onset, &nucleus, &coda, valid_tone, word);
            (canonical, fold_last)
        } else {
            (word.to_string(), None)
        };

        Some(AdoptResult {
            is_valid,
            onset_length: onset.len(),
            canonical_raw,
            canonical_fold_last,
            nucleus_length: nucleus.len(),
        })
    }

    pub fn canonical_raw_if_round_trips(
        &self,
        adopt: Option<&AdoptResult>,
        display: &str,
    ) -> Option<String> {
        let adopt = adopt?;
        if !adopt.is_valid {
            return None;
        }
        if let Some(folded_last) = &adopt.canonical_fold_last {
            if self.process(folded_last) == display {
                return Some(folded_last.clone());
            }
        }
        if self.process(&adopt.canonical_raw) == display {
            Some(adopt.canonical_raw.clone())
        } else {
            None
        }
    }

    pub fn adopt_round_trip(&self, display: &str) -> Option<String> {
        let adopt = self.adopt_word(display)?;
        self.canonical_raw_if_round_trips(Some(&adopt), display)
    }

    pub fn retone_composing(&mut self, display: &str, key: char) -> bool {
        if !self.is_composing() || !self.compose_as_vietnamese || !self.vietnamese_mode_enabled {
            return false;
        }
        if display.is_empty() {
            return false;
        }
        let adopt = match self.adopt_word(display) {
            Some(a) => a,
            None => return false,
        };
        let canonical = adopt.canonical_raw.clone();
        if self.process(&canonical) != display {
            return false;
        }
        if adopt.nucleus_length == 0 {
            return false;
        }

        let lower = to_lower(key);
        let target_tone = match Tone::from_key(lower) {
            Some(t) => t,
            None => return false,
        };
        let canonical_chars: Vec<char> = canonical.chars().collect();
        let tone_key_char = canonical_chars
            .last()
            .copied()
            .filter(|c| rime::is_tone_key(*c));
        let current_tone = tone_key_char
            .and_then(Tone::from_key)
            .unwrap_or(Tone::None);
        let base: Vec<char> = match tone_key_char {
            Some(_) => canonical_chars[..canonical_chars.len() - 1].to_vec(),
            None => canonical_chars.clone(),
        };
        let new_raw: Vec<char> = match target_tone {
            Tone::None => base,
            t if t == current_tone => return false,
            _ => {
                let mut v = base;
                v.push(key);
                v
            }
        };
        if new_raw.is_empty() || new_raw == canonical_chars {
            return false;
        }
        let new_raw_str = chars_to_string(&new_raw);
        let new_display = self.process(&new_raw_str);
        if new_display.is_empty() || self.adopt_round_trip(&new_display).is_none() {
            return false;
        }
        self.set_composing_raw(&new_raw_str);
        true
    }
}

fn lock_literal(out: &mut SyllableState, ctx: &mut ScanCtx, c: char) {
    out.raw_suffix.push(c);
    ctx.open = false;
}

fn unfold_to_base(nuc: &[char]) -> Vec<char> {
    let mut changed = false;
    for &c in nuc {
        if rime::plain_of(c) != c {
            changed = true;
            break;
        }
    }
    if !changed {
        return nuc.to_vec();
    }
    nuc.iter().map(|&c| rime::plain_of(c)).collect()
}

fn is_fold_tail_coda_or_semivowel(raw: &[char], fold_pos: i32, pos: i32) -> bool {
    if pos <= fold_pos + 1 {
        return false;
    }
    for i in (fold_pos + 1) as usize..pos as usize {
        let c = to_lower(raw[i]);
        if rime::is_base_vowel(c) {
            continue;
        }
        if rime::is_tone_key(c) {
            continue;
        }
        if onset::is_consonant(c) {
            continue;
        }
        return false;
    }
    true
}

fn scan_nucleus_end(chars: &[char]) -> usize {
    let mut i = 0;
    while i < chars.len() && rime::is_base_vowel(chars[i]) {
        i += 1;
    }
    i
}

fn chars_to_string(chars: &[char]) -> String {
    chars.iter().collect()
}

fn nucleus_to_raw(nucleus: &[char]) -> String {
    if nucleus.is_empty() {
        return String::new();
    }
    let raw = rime::raw_key_for_nucleus(&chars_to_string(nucleus));
    let all_upper = nucleus.iter().all(|c| c.is_uppercase());
    let first_upper = nucleus.first().map(|c| c.is_uppercase()).unwrap_or(false);
    if all_upper {
        raw.chars().map(to_upper).collect()
    } else if first_upper {
        let mut out = String::with_capacity(raw.len());
        let mut first = true;
        for c in raw.chars() {
            if first {
                out.push(to_upper(c));
                first = false;
            } else {
                out.push(c);
            }
        }
        out
    } else {
        raw
    }
}

fn canonical_raw_of(
    onset: &[char],
    nucleus: &[char],
    nucleus_raw: &[char],
    coda: &[char],
    extra_raw: Option<char>,
    tone: Tone,
    word: &str,
) -> String {
    let mut scratch = String::new();
    scratch.push_str(&onset::raw_key_for_onset(&chars_to_string(onset)));
    scratch.extend(nucleus_raw.iter());
    scratch.extend(coda.iter());
    if let Some(extra) = extra_raw {
        scratch.push(extra);
    }
    if let Some(tone_key) = tone.key() {
        let nuc_all_upper = !nucleus.is_empty() && nucleus.iter().all(|c| c.is_uppercase());
        scratch.push(if nuc_all_upper {
            to_upper(tone_key)
        } else {
            tone_key
        });
    }
    apply_casing_from_raw(&scratch, word)
}

fn canonical_fold_last_raw(
    onset: &[char],
    nucleus: &[char],
    coda: &[char],
    tone: Tone,
    word: &str,
) -> Option<String> {
    if nucleus.is_empty() || coda.is_empty() {
        return None;
    }
    let mut plain = Vec::new();
    let mut fold_key: Option<char> = None;
    let mut folded_count = 0;
    for &ch in nucleus {
        let lc = to_lower(ch);
        let pc = rime::plain_of(lc);
        let fk = rime::fold_key_for(ch);
        if pc != lc && fk.is_some() {
            plain.push(pc);
            folded_count += 1;
            if fold_key.is_none() {
                fold_key = fk;
            }
        } else {
            plain.push(ch);
        }
    }
    let fk = fold_key?;
    if folded_count != 1 {
        return None;
    }
    Some(canonical_raw_of(
        onset,
        nucleus,
        &plain,
        coda,
        Some(fk),
        tone,
        word,
    ))
}

fn previous_boundary(text: &[char], cursor: usize) -> usize {
    if text.is_empty() || cursor == 0 {
        return 0;
    }
    let clamped = cursor.min(text.len());
    let boundaries = grapheme_boundaries(text);
    boundaries
        .iter()
        .copied()
        .take_while(|&b| b < clamped)
        .last()
        .unwrap_or(0)
}

/// Loose approximation of UAX #29 extended grapheme clusters.  It covers the
/// cases that matter for a Vietnamese IME: combining marks, emoji modifiers,
/// variation selectors, ZWJ sequences, flags and emoji tag sequences.
fn grapheme_boundaries(chars: &[char]) -> Vec<usize> {
    let mut out = Vec::with_capacity(chars.len() + 1);
    out.push(0);
    if chars.is_empty() {
        return out;
    }
    let mut ri_run = usize::from(is_regional_indicator(chars[0]));
    for i in 1..chars.len() {
        let prev = chars[i - 1];
        let cur = chars[i];
        let no_break = (prev == '\r' && cur == '\n')
            || cur == '\u{200D}'
            || is_grapheme_extend(cur)
            || (prev == '\u{200D}' && is_extended_pictographic(cur))
            || (is_regional_indicator(prev) && is_regional_indicator(cur) && ri_run % 2 == 1);
        if !no_break {
            out.push(i);
        }
        if is_regional_indicator(cur) {
            ri_run += 1;
        } else {
            ri_run = 0;
        }
    }
    if out.last().copied() != Some(chars.len()) {
        out.push(chars.len());
    }
    out
}

fn is_grapheme_extend(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05BD
            | 0x05BF
            | 0x05C1..=0x05C2
            | 0x05C4..=0x05C5
            | 0x05C7
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06DC
            | 0x06DF..=0x06E4
            | 0x06E7..=0x06E8
            | 0x06EA..=0x06ED
            | 0x0711
            | 0x0730..=0x074A
            | 0x07A6..=0x07B0
            | 0x07EB..=0x07F3
            | 0x0816..=0x0819
            | 0x081B..=0x0823
            | 0x0825..=0x0827
            | 0x0829..=0x082D
            | 0x0859..=0x085B
            | 0x08D3..=0x08E1
            | 0x08E3..=0x0902
            | 0x093A
            | 0x093C
            | 0x0941..=0x0948
            | 0x094D
            | 0x0951..=0x0957
            | 0x0962..=0x0963
            | 0x0981
            | 0x09BC
            | 0x09C1..=0x09C4
            | 0x09CD
            | 0x09E2..=0x09E3
            | 0x0A01..=0x0A02
            | 0x0A3C
            | 0x0A41..=0x0A42
            | 0x0A47..=0x0A48
            | 0x0A4B..=0x0A4D
            | 0x0A51
            | 0x0A70..=0x0A71
            | 0x0A75
            | 0x0A81..=0x0A82
            | 0x0ABC
            | 0x0AC1..=0x0AC5
            | 0x0AC7..=0x0AC8
            | 0x0ACD
            | 0x0AE2..=0x0AE3
            | 0x0B01
            | 0x0B3C
            | 0x0B3F
            | 0x0B41..=0x0B44
            | 0x0B4D
            | 0x0B56
            | 0x0B62..=0x0B63
            | 0x0B82
            | 0x0BC0
            | 0x0BCD
            | 0x0C00
            | 0x0C3E..=0x0C40
            | 0x0C46..=0x0C48
            | 0x0C4A..=0x0C4D
            | 0x0C55..=0x0C56
            | 0x0C62..=0x0C63
            | 0x0C81
            | 0x0CBC
            | 0x0CBF
            | 0x0CC6
            | 0x0CCC..=0x0CCD
            | 0x0CE2..=0x0CE3
            | 0x0D00..=0x0D01
            | 0x0D3B..=0x0D3C
            | 0x0D41..=0x0D44
            | 0x0D4D
            | 0x0D62..=0x0D63
            | 0x0DCA
            | 0x0DD2..=0x0DD4
            | 0x0DD6
            | 0x0E31
            | 0x0E34..=0x0E3A
            | 0x0E47..=0x0E4E
            | 0x0EB1
            | 0x0EB4..=0x0EBC
            | 0x0EC8..=0x0ECD
            | 0x0F18..=0x0F19
            | 0x0F35
            | 0x0F37
            | 0x0F39
            | 0x0F71..=0x0F7E
            | 0x0F80..=0x0F84
            | 0x0F86..=0x0F87
            | 0x0F8D..=0x0F97
            | 0x0F99..=0x0FBC
            | 0x0FC6
            | 0x102D..=0x1030
            | 0x1032..=0x1037
            | 0x1039..=0x103A
            | 0x103D..=0x103E
            | 0x1058..=0x1059
            | 0x105E..=0x1060
            | 0x1071..=0x1074
            | 0x1082
            | 0x1085..=0x1086
            | 0x108D
            | 0x109D
            | 0x135D..=0x135F
            | 0x1712..=0x1714
            | 0x1732..=0x1734
            | 0x1752..=0x1753
            | 0x1772..=0x1773
            | 0x17B4..=0x17B5
            | 0x17B7..=0x17BD
            | 0x17C6
            | 0x17C9..=0x17D3
            | 0x17DD
            | 0x180B..=0x180D
            | 0x18A9
            | 0x1920..=0x1922
            | 0x1927..=0x1928
            | 0x1932
            | 0x1939..=0x193B
            | 0x1A17..=0x1A18
            | 0x1A1B
            | 0x1A56
            | 0x1A58..=0x1A5E
            | 0x1A60
            | 0x1A62
            | 0x1A65..=0x1A6C
            | 0x1A73..=0x1A7C
            | 0x1A7F
            | 0x1AB0..=0x1AFF
            | 0x1B00..=0x1B03
            | 0x1B34
            | 0x1B36..=0x1B3A
            | 0x1B3C
            | 0x1B42
            | 0x1B6B..=0x1B73
            | 0x1B80..=0x1B81
            | 0x1BA2..=0x1BA5
            | 0x1BA8..=0x1BA9
            | 0x1BAB..=0x1BAD
            | 0x1BE6
            | 0x1BE8..=0x1BE9
            | 0x1BED
            | 0x1BEF..=0x1BF1
            | 0x1C2C..=0x1C33
            | 0x1C36..=0x1C37
            | 0x1CD0..=0x1CD2
            | 0x1CD4..=0x1CE0
            | 0x1CE2..=0x1CE8
            | 0x1CED
            | 0x1CF4
            | 0x1CF8..=0x1CF9
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20F0
            | 0x2CEF..=0x2CF1
            | 0x2D7F
            | 0x2DE0..=0x2DFF
            | 0x302A..=0x302F
            | 0x3099..=0x309A
            | 0xA66F..=0xA672
            | 0xA674..=0xA67D
            | 0xA69E..=0xA69F
            | 0xA6F0..=0xA6F1
            | 0xA802
            | 0xA806
            | 0xA80B
            | 0xA825..=0xA826
            | 0xA8C4..=0xA8C5
            | 0xA8E0..=0xA8F1
            | 0xA926..=0xA92D
            | 0xA947..=0xA951
            | 0xA980..=0xA982
            | 0xA9B3
            | 0xA9B6..=0xA9B9
            | 0xA9BC
            | 0xA9E5
            | 0xAA29..=0xAA2E
            | 0xAA31..=0xAA32
            | 0xAA35..=0xAA36
            | 0xAA43
            | 0xAA4C
            | 0xAA7C
            | 0xAAB0
            | 0xAAB2..=0xAAB4
            | 0xAAB7..=0xAAB8
            | 0xAABE..=0xAABF
            | 0xAAC1
            | 0xAAEC..=0xAAED
            | 0xAAF6
            | 0xABE5
            | 0xABE8
            | 0xABED
            | 0xFB1E
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0xFEFF
            | 0x101FD
            | 0x102E0
            | 0x10376..=0x1037A
            | 0x10A01..=0x10A03
            | 0x10A05..=0x10A06
            | 0x10A0C..=0x10A0F
            | 0x10A38..=0x10A3A
            | 0x10A3F
            | 0x10AE5..=0x10AE6
            | 0x10D24..=0x10D27
            | 0x10F46..=0x10F50
            | 0x11001
            | 0x11038..=0x11046
            | 0x1107F..=0x11081
            | 0x110B3..=0x110B6
            | 0x110B9..=0x110BA
            | 0x11100..=0x11102
            | 0x11127..=0x1112B
            | 0x1112D..=0x11134
            | 0x11173
            | 0x11180..=0x11181
            | 0x111B6..=0x111BE
            | 0x111CA..=0x111CC
            | 0x1122F..=0x11231
            | 0x11234
            | 0x11236..=0x11237
            | 0x1123E
            | 0x112DF
            | 0x112E3..=0x112EA
            | 0x11300..=0x11301
            | 0x1133B..=0x1133C
            | 0x11340
            | 0x11366..=0x1136C
            | 0x11370..=0x11374
            | 0x11438..=0x1143F
            | 0x11442..=0x11444
            | 0x11446
            | 0x1145E
            | 0x114B3..=0x114B8
            | 0x114BA
            | 0x114BF..=0x114C0
            | 0x114C2..=0x114C3
            | 0x115B2..=0x115B5
            | 0x115BC..=0x115BD
            | 0x115BF..=0x115C0
            | 0x115DC..=0x115DD
            | 0x11633..=0x1163A
            | 0x1163D
            | 0x1163F..=0x11640
            | 0x116AB
            | 0x116AD
            | 0x116B0..=0x116B5
            | 0x116B7
            | 0x1171D..=0x1171F
            | 0x11722..=0x11725
            | 0x11727..=0x1172B
            | 0x1182F..=0x11837
            | 0x11839..=0x1183A
            | 0x1193B..=0x1193C
            | 0x1193E
            | 0x11943
            | 0x119D4..=0x119D7
            | 0x119DA..=0x119DB
            | 0x119E0
            | 0x11A01..=0x11A0A
            | 0x11A33..=0x11A38
            | 0x11A3B..=0x11A3E
            | 0x11A47
            | 0x11A51..=0x11A56
            | 0x11A59..=0x11A5B
            | 0x11A8A..=0x11A96
            | 0x11A98..=0x11A99
            | 0x11C30..=0x11C36
            | 0x11C38..=0x11C3D
            | 0x11C3F
            | 0x11C92..=0x11CA7
            | 0x11CAA..=0x11CB0
            | 0x11CB2..=0x11CB3
            | 0x11CB5..=0x11CB6
            | 0x11D31..=0x11D36
            | 0x11D3A
            | 0x11D3C..=0x11D3D
            | 0x11D3F..=0x11D45
            | 0x11D47
            | 0x11D90..=0x11D91
            | 0x11D95
            | 0x11D97
            | 0x11EF3..=0x11EF4
            | 0x16AF0..=0x16AF4
            | 0x16B30..=0x16B36
            | 0x16F4F
            | 0x16F8F..=0x16F92
            | 0x1BC9D..=0x1BC9E
            | 0x1D167..=0x1D169
            | 0x1D17B..=0x1D182
            | 0x1D185..=0x1D18B
            | 0x1D1AA..=0x1D1AD
            | 0x1D242..=0x1D244
            | 0x1DA00..=0x1DA36
            | 0x1DA3B..=0x1DA6C
            | 0x1DA75
            | 0x1DA84
            | 0x1DA9B..=0x1DA9F
            | 0x1DAA1..=0x1DAAF
            | 0x1E000..=0x1E006
            | 0x1E008..=0x1E018
            | 0x1E01B..=0x1E021
            | 0x1E023..=0x1E024
            | 0x1E026..=0x1E02A
            | 0x1E130..=0x1E136
            | 0x1E2EC..=0x1E2EF
            | 0x1E8D0..=0x1E8D6
            | 0x1E944..=0x1E94A
            | 0xE0020..=0xE007F
            | 0xE0100..=0xE01EF
            | 0x1F3FB..=0x1F3FF
    )
}

fn is_regional_indicator(c: char) -> bool {
    matches!(c as u32, 0x1F1E6..=0x1F1FF)
}

fn is_extended_pictographic(c: char) -> bool {
    matches!(
        c as u32,
        0x00A9
            | 0x00AE
            | 0x203C
            | 0x2049
            | 0x2122
            | 0x2139
            | 0x2190..=0x21FF
            | 0x2300..=0x23FF
            | 0x2460..=0x24FF
            | 0x25A0..=0x27BF
            | 0x2934..=0x2935
            | 0x2B05..=0x2B55
            | 0x3030
            | 0x303D
            | 0x3297
            | 0x3299
            | 0x1F000..=0x1FAFF
            | 0x1FC00..=0x1FFFD
    )
}

pub fn is_boundary_key(c: char) -> bool {
    c == '\n'
        || c == '\r'
        || c.is_whitespace()
        || matches!(
            c,
            '.' | '?'
                | '!'
                | ','
                | ';'
                | ':'
                | '-'
                | '/'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '"'
                | '\''
                | '«'
                | '»'
                | '`'
                | '~'
                | '@'
                | '#'
                | '$'
                | '%'
                | '^'
                | '&'
                | '*'
                | '_'
                | '='
                | '+'
                | '|'
                | '\\'
                | '<'
                | '>'
        )
}

const CAT_TONE: i32 = 1;
const CAT_FOLD: i32 = 2;
const CAT_VOWEL: i32 = 4;
const CAT_CONSONANT: i32 = 8;

fn key_cat(c: char) -> i32 {
    static CAT: OnceLock<[i32; 512]> = OnceLock::new();
    let table = CAT.get_or_init(|| {
        let mut cat = [0i32; 512];
        for c in rime::TONE_KEYS.chars() {
            cat[c as usize] |= CAT_TONE;
        }
        for c in rime::VOWEL_MOD_KEYS.chars() {
            cat[c as usize] |= CAT_FOLD;
        }
        for c in rime::BASE_VOWELS.chars() {
            cat[c as usize] |= CAT_VOWEL;
        }
        for i in 0..512u32 {
            if let Some(ch) = char::from_u32(i) {
                if onset::is_consonant(ch) {
                    cat[i as usize] |= CAT_CONSONANT;
                }
            }
        }
        cat
    });
    let code = to_lower(c) as usize;
    if code < table.len() {
        table[code]
    } else {
        0
    }
}

/// Helper kept public for tests / the C ABI: strip tone from a word.
pub fn strip_word_tones(word: &str) -> String {
    strip_tone_from_word(word)
}
