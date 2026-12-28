//! Compact read-only language model: a sorted word list with unigram costs,
//! a character trigram model for unknown words and word-pair bonuses.
//!
//! All scores are natural-log probabilities (so they are <= 0).

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    /// Letter code used inside the model; 0 is the word boundary.
    pub fn code(self, c: char) -> Option<u8> {
        match self {
            Lang::Ru => match c {
                'а'..='я' => Some((c as u32 - 'а' as u32 + 1) as u8),
                'ё' => Some(33),
                _ => None,
            },
            Lang::En => match c {
                'a'..='z' => Some(c as u8 - b'a' + 1),
                '\'' => Some(27),
                _ => None,
            },
        }
    }

    /// Alphabet size including the boundary.
    pub const fn size(self) -> usize {
        match self {
            Lang::Ru => 34,
            Lang::En => 28,
        }
    }

    pub fn encode(self, word: &str) -> Option<Vec<u8>> {
        word.chars().map(|c| self.code(c)).collect()
    }

    pub fn is_letter(self, c: char) -> bool {
        match self {
            Lang::Ru => matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё'),
            Lang::En => c.is_ascii_alphabetic(),
        }
    }
}

pub const MAGIC: &[u8; 4] = b"RSK1";
/// Quantisation steps per nat.
pub const Q_WORD: f32 = 12.0;
pub const Q_CHAR: f32 = 20.0;
pub const Q_PAIR: f32 = 20.0;
/// Probability mass reserved for words missing from the list.
const OOV: f32 = -4.0;

pub fn pair_hash(a: &[u8], b: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &x in a.iter().chain(&[0u8]).chain(b) {
        h = (h ^ x as u32).wrapping_mul(0x0100_0193);
    }
    h ^ (h >> 15)
}

struct LangModel {
    offsets: &'static [u8],
    letters: &'static [u8],
    costs: &'static [u8],
    trigrams: &'static [u8],
    pair_keys: &'static [u8],
    pair_vals: &'static [u8],
    n: usize,
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])
}

/// Range of words sharing a prefix. Start with [`Model::root`].
#[derive(Clone, Copy, Debug)]
pub struct Prefix {
    lo: u32,
    hi: u32,
    /// The same range among the words added at run time.
    added: (u32, u32),
    depth: u8,
}

pub struct Model {
    ru: LangModel,
    en: LangModel,
    /// Sorted run-time words with their log-probabilities, per language.
    added: [Vec<(Vec<u8>, f32)>; 2],
}

/// First index in `lo..hi` where `less` stops being true.
fn bound(mut lo: u32, mut hi: u32, less: impl Fn(u32) -> bool) -> u32 {
    while lo < hi {
        let mid = (lo + hi) / 2;
        if less(mid) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

static EMBEDDED: &[u8] = include_bytes!("../../../data/model.bin");

impl Model {
    pub fn embedded() -> Model {
        Model::parse(EMBEDDED).expect("embedded model is valid")
    }

    fn parse(mut b: &'static [u8]) -> Option<Model> {
        fn take(b: &mut &'static [u8], n: usize) -> Option<&'static [u8]> {
            let (a, rest) = b.split_at_checked(n)?;
            *b = rest;
            Some(a)
        }
        if take(&mut b, 4)? != MAGIC {
            return None;
        }
        let mut lang = |l: Lang| {
            let head = take(&mut b, 12)?;
            let (n, bytes, pairs) = (u32_at(head, 0) as usize, u32_at(head, 1) as usize, u32_at(head, 2) as usize);
            Some(LangModel {
                offsets: take(&mut b, (n + 1) * 4)?,
                letters: take(&mut b, bytes)?,
                costs: take(&mut b, n)?,
                trigrams: take(&mut b, l.size().pow(3))?,
                pair_keys: take(&mut b, pairs * 4)?,
                pair_vals: take(&mut b, pairs)?,
                n,
            })
        };
        Some(Model { ru: lang(Lang::Ru)?, en: lang(Lang::En)?, added: Default::default() })
    }

    fn lang(&self, l: Lang) -> &LangModel {
        match l {
            Lang::Ru => &self.ru,
            Lang::En => &self.en,
        }
    }

    /// Add words or raise the probability of present ones.
    pub fn add_words(&mut self, l: Lang, words: impl IntoIterator<Item = (String, f32)>) {
        let list = &mut self.added[l as usize];
        list.extend(words.into_iter().filter_map(|(w, lp)| Some((l.encode(&w)?, lp))).filter(|w| !w.0.is_empty()));
        // The likelier of two equal words comes first and stays.
        list.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
        list.dedup_by(|a, b| a.0 == b.0);
    }

    pub fn clear_words(&mut self) {
        self.added = Default::default();
    }

    pub fn root(&self, l: Lang) -> Prefix {
        Prefix { lo: 0, hi: self.lang(l).n as u32, added: (0, self.added[l as usize].len() as u32), depth: 0 }
    }

    /// Narrow a prefix by one letter; `None` when no word continues that way.
    pub fn step(&self, l: Lang, p: Prefix, code: u8) -> Option<Prefix> {
        let (m, list) = (self.lang(l), &self.added[l as usize]);
        let d = p.depth as usize;
        let at = |i: u32| m.word(i as usize).get(d).copied().unwrap_or(0);
        let at_added = |i: u32| list[i as usize].0.get(d).copied().unwrap_or(0);
        let lo = bound(p.lo, p.hi, |i| at(i) < code);
        let hi = bound(lo, p.hi, |i| at(i) <= code);
        let first = bound(p.added.0, p.added.1, |i| at_added(i) < code);
        let added = (first, bound(first, p.added.1, |i| at_added(i) <= code));
        (lo < hi || added.0 < added.1).then_some(Prefix { lo, hi, added, depth: p.depth + 1 })
    }

    /// Log-probability of the word spelled by exactly this prefix.
    pub fn finish(&self, l: Lang, p: Prefix) -> Option<f32> {
        let (m, d) = (self.lang(l), p.depth as usize);
        let own = (p.lo < p.hi && m.word(p.lo as usize).len() == d).then(|| -(m.costs[p.lo as usize] as f32) / Q_WORD);
        let list = &self.added[l as usize];
        let added = (p.added.0 < p.added.1 && list[p.added.0 as usize].0.len() == d).then(|| list[p.added.0 as usize].1);
        match (own, added) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    pub fn known(&self, l: Lang, codes: &[u8]) -> Option<f32> {
        let p = codes.iter().try_fold(self.root(l), |p, &c| self.step(l, p, c))?;
        if codes.is_empty() {
            return None;
        }
        self.finish(l, p)
    }

    /// Log-probability of `c` after `a`, `b`.
    pub fn trigram(&self, l: Lang, a: u8, b: u8, c: u8) -> f32 {
        let s = l.size();
        -(self.lang(l).trigrams[(a as usize * s + b as usize) * s + c as usize] as f32) / Q_CHAR
    }

    /// Log-probability of a word that is not in the list, from its spelling.
    pub fn spelled(&self, l: Lang, codes: &[u8]) -> f32 {
        let (mut a, mut b, mut sum) = (0, 0, OOV);
        for &c in codes.iter().chain(&[0]) {
            sum += self.trigram(l, a, b, c);
            (a, b) = (b, c);
        }
        sum
    }

    pub fn word(&self, l: Lang, codes: &[u8]) -> f32 {
        self.known(l, codes).unwrap_or(f32::MIN).max(self.spelled(l, codes))
    }

    /// Context bonus: how much likelier `b` is right after `a` than on its own.
    pub fn pair(&self, l: Lang, a: &[u8], b: &[u8]) -> f32 {
        let m = self.lang(l);
        let key = pair_hash(a, b);
        let (mut lo, mut hi) = (0, m.pair_vals.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            match u32_at(m.pair_keys, mid).cmp(&key) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return m.pair_vals[mid] as f32 / Q_PAIR,
            }
        }
        0.0
    }
}

impl LangModel {
    fn word(&self, i: usize) -> &'static [u8] {
        &self.letters[u32_at(self.offsets, i) as usize..u32_at(self.offsets, i + 1) as usize]
    }
}
