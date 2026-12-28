//! Follows the text being typed and turns decisions into edits:
//! "erase N characters, insert this". Knows nothing about the OS.

use crate::{
    engine::{Chunk, Engine, Kind},
    guard,
    model::Lang,
};

/// How many earlier words may be corrected once the context becomes clear.
const RETRO: usize = 4;
const WINDOW: usize = 10;

/// Replace the last `erase` characters before the cursor with `insert`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub erase: usize,
    pub insert: String,
    /// Keyboard layout the user evidently meant to have.
    pub layout: Option<Lang>,
}

struct Word {
    chunk: Chunk,
    shown: String,
    sep: char,
    /// Decided by the user: never change automatically.
    pinned: bool,
    /// State of quotation marks before this word.
    quote: guard::Quote,
}

struct Cycle {
    options: Vec<(Kind, String)>,
    at: usize,
    typed: String,
    /// The word is still being typed (no separator after it).
    open: bool,
}

#[derive(Default)]
pub struct Session {
    words: Vec<Word>,
    current: String,
    /// `current` was produced by a manual conversion.
    current_pinned: bool,
    command_line: bool,
    line_started: bool,
    quote: guard::Quote,
    /// An automatic correction the user has just erased.
    erased: Option<String>,
    cycle: Option<Cycle>,
}

impl Session {
    pub fn new() -> Session {
        Session::default()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty() && self.current.is_empty()
    }

    /// The cursor may have moved: forget everything about the text.
    pub fn reset(&mut self, engine: &mut Engine) {
        self.settle(engine);
        *self = Session::default();
    }

    pub fn type_char(&mut self, c: char, engine: &mut Engine) {
        self.settle(engine);
        if self.current.chars().count() > 100 {
            self.words.clear();
            self.current.clear();
        }
        self.current.push(c);
    }

    pub fn backspace(&mut self, engine: &mut Engine) {
        self.settle(engine);
        if self.current.pop().is_some() {
            return;
        }
        // The separator goes, the word before it becomes current again.
        if let Some(w) = self.words.pop() {
            if w.shown != w.chunk.typed && !w.pinned {
                self.erased = Some(w.chunk.typed.clone());
            }
            self.quote = w.quote;
            self.current_pinned = w.pinned;
            self.current = w.shown;
        }
    }

    /// A separator (space, Enter, Tab) is about to be typed. The returned edit
    /// applies to the text before the separator.
    pub fn commit(&mut self, sep: char, engine: &mut Engine, auto: bool) -> Option<Edit> {
        self.settle(engine);
        let typed = std::mem::take(&mut self.current);
        let pinned = std::mem::take(&mut self.current_pinned);
        let mut edit = None;
        if typed.is_empty() {
            // Repeated separators are empty words, so erasing stays exact.
            if !self.words.is_empty() {
                self.words.push(Word { chunk: neutral(""), shown: String::new(), sep, pinned: true, quote: self.quote });
            }
        } else {
            let mut chunk = engine.read(&typed);
            let mut pinned = pinned;
            if self.erased.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(&typed)) {
                // Corrected, erased, typed again: the user means it.
                engine.learn(&typed, chunk.readings[0].kind, &typed);
                chunk = engine.read(&typed);
                pinned = true;
            }
            self.erased = None;
            if !self.line_started {
                self.command_line = guard::is_command(&typed, None);
            } else if self.words.len() == 1 && guard::is_command(&self.words[0].chunk.typed, Some(&typed)) {
                self.command_line = true;
            }
            self.line_started = true;
            let quote = self.quote;
            engine.quote(&mut self.quote, &mut chunk);
            self.words.push(Word { chunk, shown: typed, sep: '\0', pinned, quote });
            if auto && !self.command_line {
                edit = self.correct(engine);
            }
            self.words.last_mut().unwrap().sep = sep;
        }
        if sep == '\n' || sep == '\t' {
            *self = Session::default();
        } else if self.words.len() > WINDOW * 2 {
            self.words.drain(..WINDOW);
        }
        edit
    }

    /// The word just committed, if it was left as typed and is in no dictionary.
    pub fn unknown_word(&self, engine: &Engine) -> Option<(Lang, String)> {
        let w = self.words.last()?;
        let word = w.shown.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        let lang = [Lang::Ru, Lang::En].into_iter().find(|l| l.encode(&word).is_some())?;
        let fits = (4..=25).contains(&word.chars().count());
        (fits
            && !self.command_line
            && !w.chunk.neutral
            && !w.chunk.quoted
            && w.shown == w.chunk.typed
            && !engine.knows(lang, &word))
        .then_some((lang, word))
    }

    fn correct(&mut self, engine: &Engine) -> Option<Edit> {
        let from = self.words.len().saturating_sub(WINDOW);
        let window = &self.words[from..];
        let decided: Vec<Chunk> = window
            .iter()
            .map(|w| {
                let mut c = w.chunk.clone();
                if w.pinned && !c.neutral {
                    // Keep only what is on the screen as evidence.
                    c.readings.retain(|r| r.text == w.shown);
                    c.neutral = c.readings.is_empty();
                }
                c
            })
            .collect();
        let verdicts = engine.resolve(&decided.iter().collect::<Vec<_>>());
        let last = window.len() - 1;
        let lone = decided.iter().filter(|c| !c.neutral && !c.quoted).count() == 1;
        let mut new: Vec<String> = window.iter().map(|w| w.shown.clone()).collect();
        for (i, v) in verdicts.iter().enumerate().skip(window.len().saturating_sub(RETRO + 1)) {
            if window[i].pinned || decided[i].neutral || decided[i].quoted || (i < last && !engine.settings.retro) {
                continue;
            }
            let mut need = if i == last { engine.settings.confidence } else { engine.settings.retro_confidence };
            // One letter says little on its own: wait for the next word.
            if window[i].chunk.typed.chars().filter(|c| c.is_alphanumeric()).count() <= 1 {
                need = need.max(if lone { 0.999 } else { 0.96 });
            }
            if v.accept(need) {
                new[i] = v.text.clone();
            }
        }
        let kind = verdicts[last].kind;
        let layout = (kind.is_layout() && new[last] != window[last].shown).then(|| kind.lang());
        let edit = diff(window, &new)?;
        for (w, n) in self.words[from..].iter_mut().zip(new) {
            w.shown = n;
        }
        Some(Edit { layout, ..edit })
    }

    /// Hotkey: convert the last word; repeated presses walk through the other
    /// readings and end with the text as typed.
    pub fn convert_last(&mut self, engine: &Engine) -> Option<Edit> {
        let open = !self.current.is_empty();
        let last = self.words.iter().rposition(|w| !w.chunk.typed.is_empty());
        if self.cycle.is_none() {
            let (chunk, shown, n) = if open {
                (engine.read(&self.current), &self.current, self.words.len())
            } else {
                let i = last?;
                (self.words[i].chunk.clone(), &self.words[i].shown, i)
            };
            let before: Vec<&Chunk> = self.words[n.saturating_sub(3)..n].iter().map(|w| &w.chunk).collect();
            let options = engine.alternatives(&before, &chunk);
            if options.len() < 2 {
                return None;
            }
            let end = options.len() - 1;
            // From the typed text go to the best reading; after an automatic
            // correction the first press undoes it.
            let at = if options[end].1 == *shown { end } else { end - 1 };
            self.cycle = Some(Cycle { options, at, typed: chunk.typed, open });
        }
        let c = self.cycle.as_mut()?;
        c.at = (c.at + 1) % c.options.len();
        let (kind, text) = c.options[c.at].clone();
        let layout = (kind.is_layout() || kind.is_plain()).then(|| kind.lang());
        if c.open {
            let old = std::mem::replace(&mut self.current, text);
            self.current_pinned = true;
            let (erase, insert) = splice(&old, &self.current)?;
            return Some(Edit { erase, insert, layout });
        }
        let i = last?;
        let mut new: Vec<String> = self.words[i..].iter().map(|w| w.shown.clone()).collect();
        new[0] = text.clone();
        let edit = diff(&self.words[i..], &new)?;
        self.words[i].shown = text;
        self.words[i].pinned = true;
        Some(Edit { layout, ..edit })
    }

    /// Hotkey: correct everything typed since the last cursor movement. Words
    /// that are more likely wrong than right are corrected first; if there are
    /// none, the whole phrase is converted.
    pub fn convert_phrase(&mut self, engine: &Engine) -> Option<Edit> {
        self.cycle = None;
        let open = !self.current.is_empty();
        if open {
            let typed = std::mem::take(&mut self.current);
            self.words.push(Word { chunk: engine.read(&typed), shown: typed, sep: '\0', pinned: false, quote: self.quote });
        }
        let read = |f: fn(&Word) -> &str| -> Vec<Chunk> {
            self.words.iter().map(|w| if w.chunk.typed.is_empty() { w.chunk.clone() } else { engine.read(f(w)) }).collect()
        };
        let typed = read(|w| &w.chunk.typed);
        let mut forced: Vec<(Kind, String)> = engine
            .resolve(&typed.iter().collect::<Vec<_>>())
            .into_iter()
            .zip(&self.words)
            .map(|(v, w)| if v.wrong >= 0.5 { (v.kind, v.text) } else { (Kind::PlainRu, w.shown.clone()) })
            .collect();
        if forced.iter().zip(&self.words).all(|(f, w)| f.1 == w.shown) {
            let shown = read(|w| &w.shown);
            forced = engine.force(&shown.iter().collect::<Vec<_>>());
        }
        let layout = forced.iter().rev().find(|f| f.0.is_layout()).map(|f| f.0.lang());
        let new: Vec<String> = forced.into_iter().map(|f| f.1).collect();
        let edit = diff(&self.words, &new);
        for (w, n) in self.words.iter_mut().zip(new) {
            if !n.is_empty() {
                // From here on this is the text the user has.
                w.chunk = engine.read(&n);
            }
            w.shown = n;
            w.pinned = true;
        }
        if open {
            self.current = self.words.pop()?.shown;
            self.current_pinned = true;
        }
        Some(Edit { layout, ..edit? })
    }

    /// The user moved on: whatever the cycle shows now is their choice.
    fn settle(&mut self, engine: &mut Engine) {
        if let Some(c) = self.cycle.take() {
            let (kind, text) = &c.options[c.at];
            engine.learn(&c.typed, *kind, text);
        }
    }
}

fn neutral(s: &str) -> Chunk {
    Chunk { typed: s.into(), readings: vec![], neutral: true, quoted: false }
}

fn diff(words: &[Word], new: &[String]) -> Option<Edit> {
    let join = |f: &dyn Fn(usize) -> String| -> String {
        (0..words.len())
            .map(|i| {
                let mut s = f(i);
                if words[i].sep != '\0' {
                    s.push(words[i].sep);
                }
                s
            })
            .collect()
    };
    let (erase, insert) = splice(&join(&|i| words[i].shown.clone()), &join(&|i| new[i].clone()))?;
    Some(Edit { erase, insert, layout: None })
}

/// Smallest suffix replacement that turns `old` into `new`.
fn splice(old: &str, new: &str) -> Option<(usize, String)> {
    if old == new {
        return None;
    }
    let same = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).count();
    Some((old.chars().count() - same, new.chars().skip(same).collect()))
}
