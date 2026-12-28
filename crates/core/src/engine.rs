//! Candidate generation and phrase-level decision.
//!
//! Every whitespace-separated chunk gets several readings ("as typed", "wrong
//! layout", "translit", "look-alikes"), each with a log-probability. A hidden
//! Markov model over the readings of neighbouring chunks then yields the
//! posterior probability of each one: people rarely change the way they write
//! from word to word, and word pairs help to choose between homographs.

use crate::{
    decode::{Decoder, Style},
    guard,
    keymap::{en_to_ru, ru_to_en},
    memory::Memory,
    model::{Lang, Model, Prefix},
};

/// How a chunk is to be read.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// Correct as typed.
    PlainEn,
    PlainRu,
    /// Russian typed in the English layout: `ghbdtn`.
    LayoutRu,
    /// English typed in the Russian layout: `руддщ`.
    LayoutEn,
    /// Russian by sound: `privet`, `4e`.
    Translit,
    /// Russian by shape: `npuBeT`, `9eJ|a`.
    Lookalike,
}

use Kind::*;

impl Kind {
    pub const ALL: [Kind; 6] = [PlainEn, PlainRu, LayoutRu, LayoutEn, Translit, Lookalike];

    pub fn is_plain(self) -> bool {
        matches!(self, PlainEn | PlainRu)
    }

    pub fn is_layout(self) -> bool {
        matches!(self, LayoutRu | LayoutEn)
    }

    pub fn lang(self) -> Lang {
        match self {
            PlainEn | LayoutEn => Lang::En,
            _ => Lang::Ru,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            PlainEn => "plain-en",
            PlainRu => "plain-ru",
            LayoutRu => "layout-ru",
            LayoutEn => "layout-en",
            Translit => "translit",
            Lookalike => "lookalike",
        }
    }

    pub fn from_name(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == s)
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    /// Posterior probability required to correct the word just typed.
    pub confidence: f32,
    /// Same for going back to earlier words of the phrase.
    pub retro_confidence: f32,
    pub layout: bool,
    pub translit: bool,
    pub lookalike: bool,
    /// Digits instead of letters: `4e`, `npuBeT, 9`.
    pub digits: bool,
    /// Go back to earlier words when the context becomes clear.
    pub retro: bool,
    /// Neighbouring keys mixed up when typing blind: `прывет`.
    pub typos: bool,
    /// Letters the user mixes up, in both directions.
    pub typo_pairs: Vec<(char, char)>,
    /// Keys that are punctuation in the other layout: `даю` = `да.`, `такЖ` = `так:`.
    pub typo_marks: bool,
    /// Leave text in quotes alone.
    pub skip_quoted: bool,
    /// Words never corrected automatically, lower case.
    pub ignore: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            confidence: 0.92,
            retro_confidence: 0.95,
            layout: true,
            translit: true,
            lookalike: true,
            digits: true,
            retro: true,
            typos: true,
            typo_pairs: parse_pairs(DEFAULT_PAIRS).unwrap_or_default(),
            typo_marks: true,
            skip_quoted: true,
            ignore: vec![],
        }
    }
}

/// Keys next to each other whose Russian letters are easy to mix up blind.
pub const DEFAULT_PAIRS: &str = "ит бю хъ жэ";

/// `ит бю` or `и-т, б-ю`; `None` when something is not a pair of letters.
pub fn parse_pairs(s: &str) -> Option<Vec<(char, char)>> {
    s.to_lowercase()
        .split([' ', ','])
        .filter(|p| !p.is_empty())
        .map(|p| {
            let c: Vec<char> = p.chars().filter(|c| *c != '-').collect();
            (c.len() == 2 && c[0] != c[1] && c.iter().all(|c| Lang::Ru.is_letter(*c))).then(|| (c[0], c[1]))
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct Reading {
    pub kind: Kind,
    pub text: String,
    /// ln P(chunk, reading).
    pub lp: f32,
    /// Every word of the reading is in the dictionary.
    pub known: bool,
    /// Some digits were read as letters.
    digits: bool,
    /// Letters were replaced by those of neighbouring keys.
    typo: bool,
    first: Vec<u8>,
    last: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Chunk {
    pub typed: String,
    pub readings: Vec<Reading>,
    /// Never changed automatically and carries no evidence about neighbours.
    pub neutral: bool,
    /// Inside quotes: the same, but only while the user wants it.
    pub quoted: bool,
}

impl Chunk {
    fn silent(&self) -> bool {
        self.neutral || self.quoted
    }
}

#[derive(Clone, Debug)]
pub struct Verdict {
    pub text: String,
    pub kind: Kind,
    /// Probability of this very text.
    pub share: f32,
    /// Probability that the chunk is not meant as typed.
    pub wrong: f32,
    /// The result consists of dictionary words.
    pub known: bool,
    /// The user has not switched this kind of correction off.
    pub allowed: bool,
}

impl Verdict {
    /// Correct only when the typed text is almost surely wrong and one
    /// replacement clearly leads.
    pub fn accept(&self, need: f32) -> bool {
        let need = if self.known { need } else { need.max(0.995) };
        self.allowed && self.wrong >= need && self.share >= 0.4
    }
}

pub struct Engine {
    model: Model,
    decoder: Decoder,
    pub memory: Memory,
    pub settings: Settings,
}

const CYRILLIC: fn(char) -> bool = |c| Lang::Ru.is_letter(c);
const LATIN: fn(char) -> bool = |c| Lang::En.is_letter(c);
const TRAILING: &[char] = &['.', ',', '!', '?', ':', ';', ')', '"', '»', '…'];
const LEADING: &[char] = &['(', '"', '«', '-', '—'];
/// Layout reading that keeps trailing punctuation as typed.
const KEPT_PUNCTUATION: f32 = -3.0;
/// ln P(a key is mistaken for its neighbour) and the same for a mark.
const TYPO: f32 = -4.0;
const TYPO_MARK: f32 = -6.0;

struct Scored {
    lp: f32,
    known: bool,
    first: Vec<u8>,
    last: Vec<u8>,
}

impl Engine {
    pub fn new(settings: Settings, memory: Memory) -> Engine {
        let mut e = Engine { model: Model::embedded(), decoder: Decoder::default(), memory, settings };
        e.set_words([]);
        e
    }

    /// Replace the words added at run time: (language, word, ln probability).
    /// Words the user has taught are always among them.
    pub fn set_words(&mut self, words: impl IntoIterator<Item = (Lang, String, f32)>) {
        self.model.clear_words();
        let all: Vec<_> = words.into_iter().chain(self.memory.words()).collect();
        for l in [Lang::Ru, Lang::En] {
            self.model.add_words(l, all.iter().filter(|w| w.0 == l).map(|w| (w.1.clone(), w.2)));
        }
    }

    /// Remember a decision of the user.
    pub fn learn(&mut self, typed: &str, kind: Kind, out: &str) {
        self.memory.learn(typed, kind, out);
        self.add_learned();
    }

    pub fn learn_word(&mut self, lang: Lang, word: &str) {
        self.memory.learn_word(lang, word);
        self.add_learned();
    }

    fn add_learned(&mut self) {
        let words: Vec<_> = self.memory.words().collect();
        for l in [Lang::Ru, Lang::En] {
            self.model.add_words(l, words.iter().filter(|w| w.0 == l).map(|w| (w.1.clone(), w.2)));
        }
    }

    pub fn knows(&self, l: Lang, word: &str) -> bool {
        l.encode(word).is_some_and(|c| self.model.known(l, &c).is_some())
    }

    /// Likelihood of `s` as ordinary text in language `l`.
    fn text_lp(&self, l: Lang, s: &str) -> Scored {
        let mut r = Scored { lp: 0.0, known: true, first: vec![], last: vec![] };
        let c: Vec<char> = s.chars().collect();
        let in_word = |i: usize| {
            l.is_letter(c[i])
                || (l == Lang::En
                    && c[i] == '\''
                    && i > 0
                    && i + 1 < c.len()
                    && c[i - 1].is_alphabetic()
                    && c[i + 1].is_alphabetic())
        };
        let mut i = 0;
        while i < c.len() {
            if in_word(i) {
                let start = i;
                while i < c.len() && in_word(i) {
                    i += 1;
                }
                let word: String = c[start..i].iter().collect::<String>().to_lowercase();
                let codes = l.encode(&word).unwrap_or_default();
                let mut lp = self.model.word(l, &codes);
                // camelCase identifiers and brand names
                if l == Lang::En {
                    let humps: Vec<usize> = (start + 1..i)
                        .filter(|&k| c[k].is_uppercase() && c[k - 1].is_lowercase() && k + 1 < i && c[k + 1].is_lowercase())
                        .collect();
                    if !humps.is_empty() {
                        let mut from = start;
                        let mut sum = 0.0;
                        for to in humps.into_iter().chain([i]) {
                            let part: String = c[from..to].iter().collect::<String>().to_lowercase();
                            sum += self.model.word(l, &l.encode(&part).unwrap_or_default()) + 2.0;
                            from = to;
                        }
                        lp = lp.max(sum - 4.0);
                    }
                }
                // Names are often missing from the dictionary.
                if l == Lang::En && c[start].is_uppercase() && i - start > 2 && self.model.known(l, &codes).is_none() {
                    lp += 2.5;
                }
                // RTX, ООО: any short run of capitals may be an acronym.
                if (2..=5).contains(&(i - start)) && c[start..i].iter().all(|c| c.is_uppercase()) {
                    lp = lp.max(-5.0 - 3.3 * (i - start) as f32);
                }
                r.lp += lp;
                r.known &= self.model.known(l, &codes).is_some();
                if r.first.is_empty() {
                    r.first = codes.clone();
                }
                r.last = codes;
                continue;
            }
            let inner = i > 0 && i + 1 < c.len() && c[i - 1].is_alphanumeric() && c[i + 1..].iter().any(|c| c.is_alphanumeric());
            r.lp += match c[i] {
                x if x.is_alphabetic() => -9.0,
                x if x.is_ascii_digit() => -3.0,
                '.' | ',' if inner && c[i + 1] != c[i] && matches!(c[i + 1], '.' | ',') => -14.0,
                '-' if inner => -2.0,
                // `.s` and `,kept` are not how words begin.
                '.' | ',' | '?' | '!' if i == 0 && c.get(1).is_some_and(|c| c.is_alphabetic()) => -8.0,
                '.' | ',' | '?' | '!' if !inner => -1.0,
                ':' | ';' | ')' | '(' | '"' | '«' | '»' | '-' | '—' | '…' if !inner => -2.0,
                '/' | '\'' | '.' | ',' if inner => -5.0,
                x if !x.is_ascii() => -1.0,
                _ => -6.0,
            };
            i += 1;
        }
        r
    }

    fn plain(&self, kind: Kind, text: &str) -> Reading {
        let s = self.text_lp(kind.lang(), text);
        Reading {
            kind,
            text: text.into(),
            lp: s.lp,
            known: s.known && !s.last.is_empty(),
            digits: false,
            typo: false,
            first: s.first,
            last: s.last,
        }
    }

    fn layout(&self, typed: &str, kind: Kind, out: &mut Vec<Reading>) {
        let flip = if kind == LayoutRu { en_to_ru } else { ru_to_en };
        let full: String = typed.chars().map(flip).collect();
        out.push(self.plain(kind, &full));
        let body = typed.trim_end_matches(TRAILING);
        // `"ghbdtn"` is a word in quotes rather than one that begins with э.
        let start = if body.len() > 1 && body.starts_with('"') { 1 } else { 0 };
        for (from, to) in [(0, body.len()), (start, body.len()), (start, typed.len())] {
            if from >= to || (from, to) == (0, typed.len()) {
                continue;
            }
            let kept = typed[..from].to_string() + &typed[from..to].chars().map(flip).collect::<String>() + &typed[to..];
            let mut r = self.plain(kind, &kept);
            // `kjenf,` is an unknown word in -б rather than one with a comma.
            if r.known && !out.iter().any(|x| x.kind == kind && x.text == kept) {
                r.lp += KEPT_PUNCTUATION;
                out.push(r);
            }
        }
    }

    /// Readings by sound or by shape. Hyphenated parts are read separately.
    fn spoken(&self, typed: &str, kind: Kind, out: &mut Vec<Reading>) {
        let style = if kind == Translit { Style::Sound } else { Style::Shape };
        let start = typed.len() - typed.trim_start_matches(LEADING).len();
        let rest = &typed[start..];
        let core = rest.trim_end_matches(TRAILING);
        if core.is_empty() {
            return;
        }
        let (head, tail) = (&typed[..start], &rest[core.len()..]);
        let edges = self.text_lp(Lang::Ru, head).lp + self.text_lp(Lang::Ru, tail).lp;

        let chars: Vec<char> = core.chars().collect();
        let mut parts: Vec<&[char]> = vec![];
        let mut from = 0;
        for i in 1..chars.len().saturating_sub(1) {
            if chars[i] == '-' && !"|I".contains(chars[i - 1]) && i > from {
                parts.push(&chars[from..i]);
                from = i + 1;
            }
        }
        parts.push(&chars[from..]);

        let limit = if parts.len() == 1 { 4 } else { 1 };
        let mut joined = vec![(String::new(), edges, true, vec![], vec![])];
        for (n, part) in parts.iter().enumerate() {
            let found = self.decoder.read(&self.model, part, style, limit);
            if found.is_empty() {
                return;
            }
            let base = joined.remove(0);
            for f in found {
                let raw = f.text();
                let sep = if n > 0 { "-" } else { "" };
                let text = format!("{}{sep}{}", base.0, recase(&raw, part, kind));
                let first = if n == 0 { f.codes.clone() } else { base.3.clone() };
                joined.push((text, base.1 + f.lp - if n > 0 { 2.0 } else { 0.0 }, base.2 && f.known, first, f.codes));
            }
        }
        let count = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).count();
        for (text, lp, known, first, last) in joined {
            let digits = count(&text) < count(core);
            out.push(Reading { digits, typo: false, kind, text: format!("{head}{text}{tail}"), lp, known, first, last });
        }
    }

    /// Russian words that differ from `r` by keys the user mixes up.
    fn typos(&self, r: &Reading, out: &mut Vec<Reading>) {
        let start = r.text.len() - r.text.trim_start_matches(LEADING).len();
        let core = r.text[start..].trim_end_matches(TRAILING);
        let (head, tail) = (&r.text[..start], &r.text[start + core.len()..]);
        let chars: Vec<char> = core.chars().collect();
        if chars.is_empty() || chars.len() > 30 || !chars.iter().all(|c| CYRILLIC(*c) || *c == '-') {
            return;
        }
        let plain = r.kind.is_plain();
        // `т.` and `т.д.` are abbreviations.
        if chars.len() > 1 || tail.is_empty() {
            let edges = self.text_lp(Lang::Ru, head).lp + self.text_lp(Lang::Ru, tail).lp;
            self.swapped(&chars, r.kind, (head, tail), edges, 1, out);
        }
        // In the other layout these keys are `.`, `,`, `:` and `"`.
        if plain && self.settings.typo_marks && chars.len() > 2 && tail.chars().all(|c| c == ')') && !r.known {
            let (last, word) = (chars[chars.len() - 1], &chars[..chars.len() - 1]);
            let mark = match last {
                'ю' => ".",
                'б' => ",",
                'Ж' => ":",
                'Э' => "\"",
                _ => return,
            };
            if last.is_lowercase() || word.iter().any(|c| c.is_lowercase()) {
                self.swapped(word, r.kind, (head, &format!("{mark}{tail}")), TYPO_MARK, 0, out);
            }
        }
    }

    /// Dictionary words that differ from `word` only by mixed-up keys.
    fn swapped(&self, word: &[char], kind: Kind, around: (&str, &str), lp: f32, least: usize, out: &mut Vec<Reading>) {
        /// Beginning of a reading: position in the word list, text, codes of
        /// the current word, replacements so far, score of finished words.
        struct Path {
            at: Prefix,
            text: String,
            codes: Vec<u8>,
            n: usize,
            lp: f32,
        }
        let low: Vec<char> = word.iter().map(|c| c.to_lowercase().next().unwrap()).collect();
        let most = [1, 1, 1, 2, 2].get(low.len()).copied().unwrap_or(3);
        // `т` for `и`: there is only one key to go wrong and few such words.
        let typo = if low.len() == 1 { TYPO + 1.5 } else { TYPO };
        let root = self.model.root(Lang::Ru);
        let mut paths = vec![Path { at: root, text: String::new(), codes: vec![], n: 0, lp }];
        for c in &low {
            let mut next = vec![];
            for p in paths {
                if *c == '-' {
                    if let Some(found) = self.model.finish(Lang::Ru, p.at) {
                        next.push(Path { at: root, text: p.text + "-", codes: vec![], n: p.n, lp: p.lp + found - 2.0 });
                    }
                    continue;
                }
                let others = self.settings.typo_pairs.iter().filter(|_| p.n < most).filter_map(|(a, b)| match *c {
                    x if x == *a => Some(*b),
                    x if x == *b => Some(*a),
                    _ => None,
                });
                for (d, n) in others.map(|o| (o, p.n + 1)).chain([(*c, p.n)]) {
                    let step = Lang::Ru.code(d).and_then(|code| Some((code, self.model.step(Lang::Ru, p.at, code)?)));
                    if let Some((code, at)) = step {
                        let mut codes = p.codes.clone();
                        codes.push(code);
                        next.push(Path { at, text: format!("{}{d}", p.text), codes, n, lp: p.lp });
                    }
                }
            }
            paths = next;
        }
        for Path { at, text, codes, n, lp } in paths {
            let Some(found) = self.model.finish(Lang::Ru, at).filter(|_| n >= least) else { continue };
            let text: String = text
                .chars()
                .zip(word)
                .map(|(c, old)| if old.is_uppercase() { c.to_uppercase().next().unwrap() } else { c })
                .collect();
            out.push(Reading {
                kind,
                text: format!("{}{text}{}", around.0, around.1),
                lp: lp + found + typo * n as f32,
                known: true,
                digits: false,
                typo: true,
                first: codes.clone(),
                last: codes,
            });
        }
    }

    /// All readings of one chunk, without context.
    pub fn read(&self, typed: &str) -> Chunk {
        let mut chunk = Chunk { typed: typed.into(), ..Default::default() };
        let (ru, en) = (typed.chars().filter(|c| CYRILLIC(*c)).count(), typed.chars().filter(|c| LATIN(*c)).count());
        let plain = if ru > 0 { PlainRu } else { PlainEn };
        let r = &mut chunk.readings;
        r.push(self.plain(plain, typed));
        // Layout keys that carry Russian letters but no Latin ones: `;` = ж.
        let letter_keys = typed.chars().any(|c| CYRILLIC(en_to_ru(c)));
        let digits = typed.chars().any(|c| "0346".contains(c));
        if typed.chars().count() <= 60 && (ru + en > 0 || letter_keys) {
            if ru == 0 {
                self.layout(typed, LayoutRu, r);
            } else if en == 0 {
                self.layout(typed, LayoutEn, r);
            }
            if en > 0 || (ru > 0 && digits && !is_ordinal(typed)) {
                self.spoken(typed, Translit, r);
                self.spoken(typed, Lookalike, r);
            }
        }
        if self.settings.typos {
            let from: Vec<Reading> = r.iter().filter(|x| matches!(x.kind, PlainRu | LayoutRu)).cloned().collect();
            for x in from {
                self.typos(&x, r);
            }
        }
        for x in r.iter_mut() {
            x.lp += self.memory.bonus(typed, x.kind, &x.text);
        }
        let taught = r.iter().any(|x| x.text != typed && self.memory.bonus(typed, x.kind, &x.text) > 0.0);
        chunk.neutral = ru + en == 0
            || (!taught
                && (self.is_protected(&chunk)
                    || self.settings.ignore.contains(&typed.trim_end_matches(TRAILING).to_lowercase())));
        chunk
    }

    fn is_protected(&self, c: &Chunk) -> bool {
        if !guard::is_protected(&c.typed) {
            return false;
        }
        // `Gj;fkeqcnf` has the variety of a password, but reads as a known word.
        let word = |r: &Reading| !r.kind.is_plain() && r.known && r.last.len() >= 5;
        !(guard::looks_random(&c.typed) && c.typed.len() < 24 && c.readings.iter().any(word))
    }

    fn enabled(&self, r: &Reading) -> bool {
        let s = &self.settings;
        let kind = match r.kind {
            PlainEn | PlainRu => true,
            LayoutRu | LayoutEn => s.layout,
            Translit => s.translit,
            Lookalike => s.lookalike,
        };
        kind && (s.digits || !r.digits)
    }

    /// Probability of every reading of every chunk, given the whole phrase.
    /// Neutral chunks get an empty list.
    pub fn posteriors(&self, chunks: &[&Chunk]) -> Vec<Vec<f32>> {
        let live: Vec<usize> = (0..chunks.len()).filter(|i| !chunks[*i].silent()).collect();
        let mut out = vec![vec![]; chunks.len()];
        let Some(&end) = live.last() else { return out };
        let readings = |t: usize| &chunks[live[t]].readings;
        let link = |t: usize, a: &Reading, b: &Reading| {
            let adjacent = live[t] == live[t - 1] + 1;
            let pair =
                if adjacent && a.kind.lang() == b.kind.lang() { self.model.pair(b.kind.lang(), &a.last, &b.first) } else { 0.0 };
            transition(Some(a.kind), b.kind).ln() + 0.8 * pair
        };
        let mut fwd: Vec<Vec<f32>> = Vec::with_capacity(live.len());
        for t in 0..live.len() {
            let row = readings(t).iter().map(|r| {
                r.lp + if t == 0 {
                    transition(None, r.kind).ln() + 0.8 * self.model.pair(r.kind.lang(), &[], &r.first)
                } else {
                    log_sum(readings(t - 1).iter().enumerate().map(|(i, p)| fwd[t - 1][i] + link(t, p, r)))
                }
            });
            let row = row.collect();
            fwd.push(row);
        }
        let mut back = vec![0.0f32; chunks[end].readings.len()];
        for t in (0..live.len()).rev() {
            let sums: Vec<f32> = fwd[t].iter().zip(&back).map(|(a, b)| a + b).collect();
            let total = log_sum(sums.iter().copied());
            out[live[t]] = sums.iter().map(|s| (s - total).exp()).collect();
            if t > 0 {
                let next = readings(t).iter().enumerate();
                back =
                    readings(t - 1).iter().map(|p| log_sum(next.clone().map(|(k, r)| link(t, p, r) + r.lp + back[k]))).collect();
            }
        }
        out
    }

    /// Best choice for every chunk of a phrase.
    pub fn resolve(&self, chunks: &[&Chunk]) -> Vec<Verdict> {
        let decide = |(c, p): (&&Chunk, Vec<f32>)| {
            // Different kinds may agree on the text (`kak`): add them up.
            let share = |text: &str| -> f32 { c.readings.iter().zip(&p).filter(|(r, _)| r.text == text).map(|x| x.1).sum() };
            let best = (0..p.len()).map(|i| (share(&c.readings[i].text), p[i], i)).max_by(|a, b| {
                let same = c.readings[a.2].text == c.readings[b.2].text;
                if same {
                    a.1.total_cmp(&b.1)
                } else {
                    a.0.total_cmp(&b.0)
                }
            });
            let Some((total, _, i)) = best else {
                let kind = c.readings.first().map_or(PlainEn, |r| r.kind);
                return Verdict { text: c.typed.clone(), kind, share: 1.0, wrong: 0.0, known: true, allowed: true };
            };
            let r = &c.readings[i];
            // Switched-off kinds still count as evidence, otherwise their words
            // would be taken for something else. They just are not applied.
            let enabled: f32 = c.readings.iter().zip(&p).filter(|(x, _)| x.text == r.text && self.enabled(x)).map(|x| x.1).sum();
            Verdict {
                text: r.text.clone(),
                kind: r.kind,
                share: total,
                wrong: 1.0 - share(&c.typed),
                known: r.known,
                allowed: enabled >= 0.1 * total,
            }
        };
        chunks.iter().zip(self.posteriors(chunks)).map(decide).collect()
    }

    /// Correct a whole text the way automatic mode would.
    pub fn fix_text(&self, text: &str) -> String {
        let mut quote = guard::Quote::default();
        self.map_lines(text, |chunks| {
            for c in chunks.iter_mut() {
                self.quote(&mut quote, c);
            }
            let refs: Vec<&Chunk> = chunks.iter().collect();
            let command = chunks.first().is_some_and(|c| guard::is_command(&c.typed, chunks.get(1).map(|c| &c.typed[..])));
            let v = self.resolve(&refs);
            chunks
                .iter()
                .zip(v)
                .map(|(c, v)| if !command && v.accept(self.settings.confidence) { v.text } else { c.typed.clone() })
                .collect()
        })
    }

    /// How a text written by somebody else reads, if most of it is garbled.
    /// Everything recognisable is recognised, whatever the settings are.
    pub fn peek(&mut self, text: &str) -> Option<String> {
        let all = Settings { typos: false, skip_quoted: false, ..Settings::default() };
        let own = std::mem::replace(&mut self.settings, all);
        let out = self.fix_text(text);
        self.settings = own;
        let letters = |w: &str| w.chars().filter(|c| c.is_alphabetic()).count();
        let (mut all, mut new) = (0, 0);
        for (a, b) in text.split_whitespace().zip(out.split_whitespace()) {
            all += letters(a);
            new += if a != b { letters(a) } else { 0 };
        }
        (new * 10 >= all * 6 && new > 0).then_some(out)
    }

    /// Convert everything convertible: used for explicit user requests.
    pub fn force_text(&self, text: &str) -> String {
        self.map_lines(text, |chunks| {
            let refs: Vec<&Chunk> = chunks.iter().collect();
            self.force(&refs).into_iter().map(|r| r.1).collect()
        })
    }

    /// Pick one way of writing for the phrase and apply it to every chunk.
    pub fn force(&self, chunks: &[&Chunk]) -> Vec<(Kind, String)> {
        let best = |c: &Chunk, layout: bool| {
            c.readings
                .iter()
                .filter(|r| !r.kind.is_plain() && r.kind.is_layout() == layout)
                .max_by(|a, b| a.lp.total_cmp(&b.lp))
                .cloned()
        };
        let keep = |c: &Chunk| c.neutral || c.readings.len() < 2;
        let score =
            |layout: bool| -> f32 { chunks.iter().filter(|c| !keep(c)).map(|c| best(c, layout).map_or(-60.0, |r| r.lp)).sum() };
        let layout = score(true) >= score(false);
        // A single protected chunk is still converted when asked for.
        let only = chunks.len() == 1;
        chunks
            .iter()
            .map(|c| {
                let r = if keep(c) && !only { None } else { best(c, layout).or_else(|| best(c, !layout)) };
                r.map_or((c.readings.first().map_or(PlainEn, |r| r.kind), c.typed.clone()), |r| (r.kind, r.text))
            })
            .collect()
    }

    /// Distinct alternatives to `typed`, most likely first, `typed` last.
    pub fn alternatives(&self, before: &[&Chunk], typed: &Chunk) -> Vec<(Kind, String)> {
        let prev = before.iter().rev().find(|c| !c.neutral).map(|c| self.resolve(&[c])[0].kind);
        let mut v: Vec<(f32, &Reading)> =
            typed.readings.iter().filter(|r| r.text != typed.typed).map(|r| (r.lp + transition(prev, r.kind).ln(), r)).collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<(Kind, String)> = vec![];
        for (_, r) in v {
            if out.len() < 4 && !out.iter().any(|o| o.1 == r.text) {
                out.push((r.kind, r.text.clone()));
            }
        }
        if let Some(plain) = typed.readings.first() {
            out.push((plain.kind, typed.typed.clone()));
        }
        out
    }

    /// Follow quotation marks and flag the chunk when it is inside them.
    pub fn quote(&self, quote: &mut guard::Quote, c: &mut Chunk) {
        // `"nj` is `это` in the wrong layout, not a quotation.
        let letter = || c.readings.iter().any(|r| r.kind == LayoutRu && r.known && !r.typo && r.text.starts_with(['Э', 'э']));
        c.quoted = quote.feed(&c.typed, letter) && self.settings.skip_quoted;
    }

    fn map_lines(&self, text: &str, mut f: impl FnMut(&mut [Chunk]) -> Vec<String>) -> String {
        let mut out = String::with_capacity(text.len() * 2);
        for line in text.split_inclusive('\n') {
            let words: Vec<&str> = line.split_whitespace().collect();
            let mut fixed: Vec<String> = Vec::with_capacity(words.len());
            // Bounded windows keep long lines linear in time and memory.
            for w in words.chunks(64) {
                let mut chunks: Vec<Chunk> = w.iter().map(|w| self.read(w)).collect();
                fixed.extend(f(&mut chunks));
            }
            let mut rest = line;
            for (w, new) in words.iter().zip(fixed) {
                let at = rest.find(w).unwrap();
                out.push_str(&rest[..at]);
                out.push_str(&new);
                rest = &rest[at + w.len()..];
            }
            out.push_str(rest);
        }
        out
    }
}

/// `5й`, `10х`, `2-го`: digits with a Russian ending are ordinary text.
fn is_ordinal(s: &str) -> bool {
    let rest = s.trim_start_matches(|c: char| c.is_ascii_digit());
    rest.len() < s.len()
        && [
            "й", "х", "м", "я", "го", "му", "ти", "ми", "ый", "ой", "ая", "ое", "ые", "ых", "кг", "км", "мм", "см", "г", "ч",
            "мин", "сек", "руб", "р", "шт", "тыс", "млн", "лет", "года", "год",
        ]
        .contains(&rest.trim_start_matches('-').trim_end_matches(TRAILING))
}

fn recase(word: &str, typed: &[char], kind: Kind) -> String {
    let caps: Vec<bool> = typed.iter().filter(|c| c.is_alphabetic()).map(|c| c.is_uppercase()).collect();
    let all = !caps.is_empty() && caps.iter().all(|c| *c);
    if all && caps.len() > 1 {
        return word.to_uppercase();
    }
    // Shapes borrow capitals freely (`npuBeT`), sounds do not.
    let title = caps.first() == Some(&true) && caps[1..].iter().all(|c| !c);
    let shaped = kind == Lookalike && !typed[0].is_ascii_alphabetic();
    if title && !shaped && (kind == Translit || typed.len() > 2) {
        let mut c = word.chars();
        return c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    }
    word.into()
}

/// P(next kind | previous kind), given which scripts are possible at all.
#[rustfmt::skip]
fn transition(prev: Option<Kind>, next: Kind) -> f32 {
    // Latin input:            PlainEn LayoutRu Translit Lookalike
    // Cyrillic input:         PlainRu LayoutEn          Lookalike/Translit
    let row = match prev {
        None =>            [0.86, 0.93, 0.08, 0.06, 0.045, 0.015],
        Some(PlainEn) =>   [0.955, 0.80, 0.025, 0.195, 0.015, 0.005],
        Some(PlainRu) =>   [0.50, 0.97, 0.40, 0.02, 0.06, 0.04],
        Some(LayoutRu) =>  [0.05, 0.97, 0.93, 0.02, 0.01, 0.01],
        Some(LayoutEn) =>  [0.95, 0.10, 0.03, 0.89, 0.01, 0.01],
        Some(Translit) =>  [0.05, 0.94, 0.01, 0.02, 0.90, 0.04],
        Some(Lookalike) => [0.05, 0.60, 0.01, 0.02, 0.19, 0.75],
    };
    row[Kind::ALL.iter().position(|k| *k == next).unwrap()]
}

fn log_sum(v: impl Iterator<Item = f32> + Clone) -> f32 {
    let max = v.clone().fold(f32::MIN, f32::max);
    max + v.map(|x| (x - max).exp()).sum::<f32>().ln()
}
