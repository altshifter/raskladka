//! What the user taught the engine. Only words from explicit corrections are
//! stored; ordinary typing never gets here.

use crate::{engine::Kind, model::Lang};
use std::{collections::HashMap, fmt::Write};

const HEADER: &str = "# raskladka memory v1";
const MAX_ENTRIES: usize = 20_000;

#[derive(Default, Debug)]
pub struct Memory {
    /// (what was typed, chosen reading, resulting word) -> times
    choices: HashMap<(String, Kind, String), u32>,
    /// Words the user confirmed, usable in any style of writing.
    words: HashMap<(Lang, String), u32>,
    dirty: bool,
}

/// Lower-cased chunk without surrounding sentence punctuation.
fn key(s: &str) -> String {
    s.trim_end_matches(['.', ',', '!', '?', ':', ';', ')', '…']).to_lowercase()
}

fn word_of(out: &str) -> String {
    out.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

impl Memory {
    pub fn learn(&mut self, typed: &str, kind: Kind, out: &str) {
        let word = word_of(out);
        if word.is_empty() || word.chars().count() > 40 || self.choices.len() >= MAX_ENTRIES {
            return;
        }
        // A new decision outweighs older contradicting ones.
        let k = key(typed);
        for ((t, kd, w), n) in self.choices.iter_mut() {
            if *t == k && (*kd != kind || *w != word) {
                *n /= 2;
            }
        }
        self.choices.retain(|_, n| *n > 0);
        *self.choices.entry((k, kind, word.clone())).or_default() += 1;
        for lang in [Lang::Ru, Lang::En] {
            if lang.encode(&word).is_some() {
                *self.words.entry((lang, word.clone())).or_default() += 1;
            }
        }
        self.dirty = true;
    }

    /// Score bonus for a reading that matches earlier decisions.
    pub fn bonus(&self, typed: &str, kind: Kind, out: &str) -> f32 {
        if self.choices.is_empty() {
            return 0.0;
        }
        match self.choices.get(&(key(typed), kind, word_of(out))) {
            Some(&n) => 4.0 + 2.0 * n.min(4) as f32,
            None => 0.0,
        }
    }

    /// Remember a word without a correction it came from.
    pub fn learn_word(&mut self, lang: Lang, word: &str) {
        *self.words.entry((lang, word.to_string())).or_default() += 1;
        self.dirty = true;
    }

    /// Confirmed words with log-probabilities for the dictionary.
    pub fn words(&self) -> impl Iterator<Item = (Lang, String, f32)> + '_ {
        self.words.iter().map(|((l, w), &n)| (*l, w.clone(), -11.0 + (n.min(20) as f32).ln()))
    }

    pub fn forget(&mut self, word: &str) -> usize {
        let w = word.to_lowercase();
        let before = self.choices.len() + self.words.len();
        self.choices.retain(|(t, _, o), _| *t != w && *o != w);
        self.words.retain(|(_, o), _| *o != w);
        let removed = before - self.choices.len() - self.words.len();
        self.dirty |= removed > 0;
        removed
    }

    pub fn clear(&mut self) {
        *self = Memory { dirty: true, ..Default::default() };
    }

    pub fn len(&self) -> usize {
        self.choices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.choices.is_empty() && self.words.is_empty()
    }

    /// True once after every change, so that callers know when to save.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn to_text(&self) -> String {
        let mut lines: Vec<String> =
            self.choices.iter().map(|((t, k, w), n)| format!("fix\t{t}\t{}\t{w}\t{n}", k.name())).collect();
        lines
            .extend(self.words.iter().map(|((l, w), n)| format!("word\t{}\t{w}\t{n}", if *l == Lang::Ru { "ru" } else { "en" })));
        lines.sort();
        let mut s = String::from(HEADER);
        for l in lines {
            write!(s, "\n{l}").unwrap();
        }
        s.push('\n');
        s
    }

    /// Unreadable lines are skipped: a damaged file must not stop typing.
    pub fn from_text(s: &str) -> Memory {
        let mut m = Memory::default();
        for line in s.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            match f[..] {
                ["fix", t, k, w, n] => {
                    if let (Some(k), Ok(n)) = (Kind::from_name(k), n.parse()) {
                        m.choices.insert((t.into(), k, w.into()), n);
                    }
                }
                ["word", l, w, n] => {
                    let lang = if l == "ru" { Lang::Ru } else { Lang::En };
                    if let Ok(n) = n.parse() {
                        m.words.insert((lang, w.into()), n);
                    }
                }
                _ => {}
            }
        }
        m
    }
}
