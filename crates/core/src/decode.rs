//! Beam search that reads Latin letters, digits and symbols as Russian words.
//!
//! Two writing styles share one rule table: transliteration by sound
//! (`privet`, `4e`) and imitation by shape (`npuBeT`, `9eJ|a`). A word may mix
//! them, each off-style rule costs extra.

use crate::model::{Lang, Model, Prefix};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Sound = 1,
    Shape = 2,
}

const S: u8 = Style::Sound as u8;
const V: u8 = Style::Shape as u8;
const B: u8 = S | V;

const OFF_STYLE: f32 = -2.5;
const KNOWN_BEAM: usize = 32;
const FREE_BEAM: usize = 6;
const MAX_LEN: usize = 30;

/// (written, meant, cost in nats, styles). `Sound` rules ignore case.
#[rustfmt::skip]
const RULES: &[(&str, &str, f32, u8)] = &[
    // by sound
    ("a","а",0.0,B), ("b","б",0.0,S), ("v","в",0.0,S), ("w","в",0.7,S), ("g","г",0.0,S),
    ("d","д",0.0,S), ("e","е",0.1,B), ("e","э",1.0,S), ("e","ё",2.5,B), ("ye","е",1.5,S),
    ("je","е",1.5,S), ("yo","ё",0.1,S), ("jo","ё",0.3,S), ("io","ё",2.0,S), ("yo","е",1.0,S),
    ("jo","е",1.2,S), ("zh","ж",0.0,S), ("j","ж",0.7,S), ("g","ж",3.5,S), ("z","ж",3.5,S),
    ("z","з",0.0,S), ("i","и",0.1,B), ("i","й",1.8,S), ("i","ы",2.2,S), ("y","й",0.7,S),
    ("j","й",0.7,S), ("k","к",0.0,B), ("c","к",2.0,S), ("q","к",1.5,S), ("ck","к",2.0,S),
    ("l","л",0.0,S), ("m","м",0.0,B), ("n","н",0.0,S), ("o","о",0.0,B), ("p","п",0.0,S),
    ("r","р",0.0,S), ("s","с",0.0,S), ("c","с",1.2,S), ("t","т",0.0,B), ("u","у",0.05,S),
    ("oo","у",1.5,S), ("ou","у",2.5,S), ("y","у",3.0,S), ("f","ф",0.0,B), ("ph","ф",1.5,S),
    ("h","х",0.1,S), ("kh","х",0.3,S), ("x","х",0.6,S), ("ts","ц",0.2,S), ("c","ц",0.8,S),
    ("tc","ц",0.8,S), ("cz","ц",0.8,S), ("tz","ц",1.0,S), ("ch","ч",0.0,S), ("tch","ч",1.0,S),
    ("c","ч",2.5,S), ("sh","ш",0.1,S), ("w","ш",1.3,B), ("sch","щ",0.2,S), ("shch","щ",0.2,S),
    ("sh","щ",1.8,S), ("shh","щ",0.5,S), ("w","щ",2.5,S), ("y","ы",0.4,S), ("eh","э",1.0,S),
    ("yu","ю",0.1,S), ("ju","ю",0.3,S), ("iu","ю",0.7,S), ("u","ю",2.5,S), ("ya","я",0.1,S),
    ("ja","я",0.3,S), ("ia","я",0.6,S), ("q","я",1.5,S), ("x","кс",0.8,S), ("y","ый",1.2,S),
    ("y","ий",1.2,S), ("i","ий",1.8,S), ("iy","ий",0.3,S), ("ij","ий",0.3,S), ("yi","ый",0.3,S),
    ("yj","ый",0.3,S), ("iy","ый",1.5,S), ("ey","ей",0.2,S), ("'","ь",0.0,S), ("'","ъ",1.5,S),
    ("`","ь",0.5,S), ("\"","ъ",0.5,S), ("4","ч",0.1,B), ("6","ш",0.4,S), ("wh","щ",2.0,S),
    // by shape
    ("A","а",0.0,V), ("@","а",0.3,V), ("4","а",2.5,V), ("6","б",0.4,V), ("b","б",1.6,V),
    ("5","б",2.0,V), ("B","в",0.0,V), ("b","в",0.8,V), ("8","в",0.5,V), ("r","г",0.2,V),
    ("D","д",0.5,V), ("g","д",0.3,V), ("9","д",0.7,V), ("d","д",0.5,V), ("E","е",0.0,V),
    ("€","е",0.5,V), ("E","э",2.0,V), ("*","ж",1.0,V), ("}|{","ж",0.0,V), (">|<","ж",0.0,V),
    (")|(","ж",0.0,V), ("}{","ж",0.3,V), ("><","ж",0.5,V), ("3","з",0.1,B), ("3","э",2.0,V),
    ("u","и",0.1,V), ("U","и",0.8,V), ("N","и",0.6,V), ("|/|","и",0.0,V), ("I/I","и",0.2,V),
    ("1","и",2.0,B), ("u","й",1.8,V), ("N","й",1.6,V), ("U","й",2.0,V), ("K","к",0.0,V),
    ("|<","к",0.0,V), ("I<","к",0.2,V), ("J|","л",0.0,V), ("JI","л",0.0,V), ("Jl","л",0.1,V),
    ("JL","л",0.3,V), ("J1","л",0.3,V), ("/\\","л",0.0,V), ("/|","л",0.4,V), ("/I","л",0.5,V),
    ("/l","л",0.5,V), ("J","л",1.5,V), ("M","м",0.0,V), ("|\\/|","м",0.0,V), ("H","н",0.0,V),
    ("h","н",0.8,V), ("|-|","н",0.0,V), ("I-I","н",0.2,V), ("O","о",0.0,V), ("0","о",0.1,B),
    ("()","о",0.2,V), ("n","п",0.1,V), ("P","р",0.0,V), ("p","р",0.0,V), ("C","с",0.0,V),
    ("c","с",0.0,V), ("$","с",0.4,V), ("T","т",0.0,V), ("m","т",1.2,V), ("7","т",1.0,V),
    ("Y","у",0.0,V), ("y","у",0.1,V), ("X","х",0.0,V), ("x","х",0.1,V), ("}{","х",1.0,V),
    ("u","ц",3.0,V), ("U","ц",2.0,V), ("|_|","ц",0.4,V), ("LI","ц",0.4,V), ("L|","ц",0.4,V),
    ("U,","ц",0.2,V), ("u,","ц",0.2,V), ("III","ш",0.0,V), ("LLI","ш",0.0,V), ("LLl","ш",0.1,V),
    ("lll","ш",0.2,V), ("|||","ш",0.1,V), ("W","ш",0.1,V), ("|_|_|","ш",0.0,V), ("W,","щ",0.1,V),
    ("w,","щ",0.1,V), ("W","щ",2.0,V), ("bI","ы",0.0,V), ("bl","ы",0.1,V), ("b|","ы",0.0,V),
    ("b1","ы",0.2,V), ("bi","ы",0.5,V), ("b","ь",0.4,V), ("'b","ъ",0.3,V), ("IO","ю",0.0,V),
    ("I0","ю",0.1,V), ("|O","ю",0.0,V), ("|0","ю",0.1,V), ("|o","ю",0.1,V), ("lO","ю",0.2,V),
    ("lo","ю",1.0,V), ("Io","ю",0.2,V), ("10","ю",0.4,V), ("1o","ю",0.4,V), ("1O","ю",0.4,V),
    ("R","я",0.1,V), ("9I","я",0.1,V), ("9|","я",0.1,V), ("9l","я",0.2,V), ("91","я",0.4,V),
    ("9","я",0.8,V), ("q","я",1.0,V), ("a","д",4.0,V),
];

struct Rule {
    src: Vec<char>,
    dst: Vec<u8>,
    cost: f32,
    style: u8,
}

pub struct Decoder {
    by_first: HashMap<char, Vec<Rule>>,
    /// Consonants that may be followed by an unwritten soft sign.
    softenable: Vec<u8>,
}

#[derive(Clone)]
struct State {
    prefix: Option<Prefix>,
    channel: f32,
    spell: f32,
    out: [u8; MAX_LEN + 2],
    len: u8,
}

pub struct Reading {
    pub codes: Vec<u8>,
    pub lp: f32,
    pub known: bool,
}

fn letters(codes: &[u8]) -> String {
    codes.iter().map(|&c| if c == 33 { 'ё' } else { char::from_u32('а' as u32 + c as u32 - 1).unwrap_or('?') }).collect()
}

impl Reading {
    pub fn text(&self) -> String {
        letters(&self.codes)
    }
}

impl State {
    fn codes(&self) -> &[u8] {
        &self.out[..self.len as usize]
    }

    fn push(&mut self, m: &Model, code: u8) -> bool {
        let n = self.len as usize;
        if n >= MAX_LEN {
            return false;
        }
        let a = if n > 1 { self.out[n - 2] } else { 0 };
        let b = if n > 0 { self.out[n - 1] } else { 0 };
        self.spell += m.trigram(Lang::Ru, a, b, code);
        self.prefix = self.prefix.and_then(|p| m.step(Lang::Ru, p, code));
        self.out[n] = code;
        self.len += 1;
        true
    }
}

impl Default for Decoder {
    fn default() -> Self {
        let enc = |s: &str| Lang::Ru.encode(s).unwrap();
        let mut by_first: HashMap<char, Vec<Rule>> = HashMap::new();
        for &(src, dst, cost, style) in RULES {
            let src: Vec<char> = src.chars().collect();
            by_first.entry(src[0]).or_default().push(Rule { src, dst: enc(dst), cost: -cost, style });
        }
        Decoder { by_first, softenable: enc("бвдзлмнпрстфжшщч") }
    }
}

impl Decoder {
    /// Best Russian readings of one word, most likely first.
    pub fn read(&self, m: &Model, word: &[char], style: Style, limit: usize) -> Vec<Reading> {
        if word.is_empty() || word.len() > MAX_LEN {
            return vec![];
        }
        let lower: Vec<char> = word.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
        let mut at: Vec<Vec<State>> = vec![vec![]; word.len() + 1];
        at[0].push(State { prefix: Some(m.root(Lang::Ru)), channel: 0.0, spell: 0.0, out: [0; MAX_LEN + 2], len: 0 });
        let soft = Lang::Ru.code('ь').unwrap();
        for i in 0..word.len() {
            let states = prune(std::mem::take(&mut at[i]));
            // Letters that are already Russian stand for themselves.
            if let Some(code) = Lang::Ru.code(lower[i]) {
                for s in &states {
                    let mut t = s.clone();
                    if t.push(m, code) {
                        at[i + 1].push(t);
                    }
                }
                continue;
            }
            let by_sound =
                self.by_first.get(&lower[i]).into_iter().flatten().filter(|r| r.style & S != 0 && lower[i..].starts_with(&r.src));
            let by_shape =
                self.by_first.get(&word[i]).into_iter().flatten().filter(|r| r.style == V && word[i..].starts_with(&r.src));
            for r in by_sound.chain(by_shape) {
                let off = r.style & style as u8 == 0;
                let cost = r.cost + if off { OFF_STYLE } else { 0.0 };
                for s in &states {
                    let mut t = s.clone();
                    if !r.dst.iter().all(|&c| t.push(m, c)) {
                        continue;
                    }
                    t.channel += cost;
                    let end = i + r.src.len();
                    if r.style & S != 0 && self.softenable.contains(r.dst.last().unwrap()) {
                        let mut u = t.clone();
                        if u.push(m, soft) && u.prefix.is_some() {
                            u.channel -= 0.8;
                            at[end].push(u);
                        }
                    }
                    at[end].push(t);
                }
            }
        }
        let mut done: Vec<Reading> = prune(at.pop().unwrap())
            .into_iter()
            .map(|s| {
                let known = s.prefix.and_then(|p| m.finish(Lang::Ru, p));
                let lp = known.unwrap_or(f32::MIN).max(m.spelled(Lang::Ru, s.codes()));
                Reading { codes: s.codes().to_vec(), lp: lp + s.channel, known: known.is_some() }
            })
            .collect();
        done.sort_by(|a, b| b.lp.total_cmp(&a.lp));
        done.truncate(limit);
        done
    }
}

/// Keep the most promising states, with separate quotas for prefixes of known
/// words and for free spelling. Equal outputs keep only the cheapest path.
fn prune(mut v: Vec<State>) -> Vec<State> {
    v.sort_by(|a, b| (b.channel + b.spell).total_cmp(&(a.channel + a.spell)));
    let (mut known, mut free) = (0, 0);
    let mut kept: Vec<State> = Vec::with_capacity(KNOWN_BEAM + FREE_BEAM);
    for s in v {
        let (count, limit) = if s.prefix.is_some() { (&mut known, KNOWN_BEAM) } else { (&mut free, FREE_BEAM) };
        if *count < limit && !kept.iter().any(|k| k.codes() == s.codes()) {
            *count += 1;
            kept.push(s);
        }
        if known == KNOWN_BEAM && free == FREE_BEAM {
            break;
        }
    }
    kept
}
