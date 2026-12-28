//! Development tool. `cargo run -p model-builder` reads `.cache/` (see
//! docker/fetch-data.sh) and `data/slang_*.txt`, writes `data/model.bin` and
//! held-out sentences for the quality benchmark to `.cache/eval_*.txt`.

use raskladka_core::lexicon::forms;
use raskladka_core::model::{pair_hash, Lang, MAGIC, Q_CHAR, Q_PAIR, Q_WORD};
use std::{collections::HashMap, fs, io::Write};

const RU_WORDS: usize = 220_000;
const EN_WORDS: usize = 80_000;
const PAIRS: usize = 160_000;
/// Every n-th Tatoeba sentence is kept out of training.
const HOLDOUT: u64 = 20;

fn quant(ln_p: f64, steps: f32) -> u8 {
    (-ln_p * steps as f64).round().clamp(0.0, 255.0) as u8
}

fn words(line: &str, l: Lang) -> Vec<String> {
    let lower = line.to_lowercase().replace('’', "'");
    lower.split(|c| l.code(c).is_none()).map(|w| w.trim_matches('\'').to_string()).filter(|w| !w.is_empty()).collect()
}

fn build(l: Lang, freq: &str, sents: &str, slang: &str, eval: &str, limit: usize, out: &mut Vec<u8>) {
    let mut counts: HashMap<String, f64> = HashMap::new();
    for line in fs::read_to_string(freq).expect(freq).lines() {
        let Some((w, n)) = line.split_once(' ') else { continue };
        let w = w.trim_matches('\'');
        if !w.is_empty() && w.chars().all(|c| l.code(c).is_some()) {
            *counts.entry(w.into()).or_default() += n.trim().parse::<f64>().unwrap_or(0.0);
        }
    }
    let list_total: f64 = counts.values().sum();

    let (mut uni, mut pairs) = (HashMap::<String, f64>::new(), HashMap::<(String, String), f64>::new());
    let mut held = String::new();
    let (mut n_held, mut tokens) = (0, 0.0);
    for line in fs::read_to_string(sents).expect(sents).lines() {
        let mut f = line.split('\t');
        let id: u64 = f.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        let text = f.nth(1).unwrap_or("");
        if id.is_multiple_of(HOLDOUT) {
            if n_held < 6000 {
                held.push_str(text);
                held.push('\n');
                n_held += 1;
            }
            continue;
        }
        let mut prev = String::new();
        *uni.entry(String::new()).or_default() += 1.0;
        for w in words(text, l) {
            *uni.entry(w.clone()).or_default() += 1.0;
            tokens += 1.0;
            *pairs.entry((prev, w.clone())).or_default() += 1.0;
            prev = w;
        }
    }
    fs::write(eval, held).unwrap();

    for (w, n) in &uni {
        if !w.is_empty() {
            *counts.entry(w.clone()).or_default() += n * 3.0;
        }
    }
    // Slang entries carry occurrences per million words.
    for line in fs::read_to_string(slang).expect(slang).lines() {
        let line = line.split('#').next().unwrap().trim();
        let mut f = line.split_whitespace();
        let Some(w) = f.next() else { continue };
        let ppm: f64 = f.next().and_then(|x| x.parse().ok()).unwrap_or(5.0);
        assert!(w.chars().all(|c| l.code(c).is_some()), "bad slang entry {w}");
        let mut raise = |w: String, ppm: f64| {
            let c = counts.entry(w).or_default();
            *c = c.max(ppm * list_total / 1e6);
        };
        raise(w.into(), ppm);
        if f.next() == Some("+") {
            forms(w).into_iter().for_each(|f| raise(f, ppm / 4.0));
        }
    }

    let mut top: Vec<_> = counts.into_iter().filter(|(_, n)| *n >= 4.0).collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    println!("{l:?}: {} candidates, cut-off count {:?}", top.len(), top.get(limit).map(|x| x.1));
    top.truncate(limit);
    let total: f64 = top.iter().map(|x| x.1).sum();
    let mut list: Vec<(Vec<u8>, f64)> = top.iter().map(|(w, n)| (l.encode(w).unwrap(), (n / total).ln())).collect();
    list.sort_by(|a, b| a.0.cmp(&b.0));

    // Trigrams are trained on word types: unknown words resemble rare ones.
    let s = l.size();
    let mut tri = vec![0f64; s * s * s];
    let mut bi = vec![0f64; s * s];
    let mut one = vec![0f64; s];
    for (w, lp) in &list {
        let weight = (lp + 20.0).max(1.0).sqrt();
        let (mut a, mut b) = (0usize, 0usize);
        for &c in w.iter().chain(&[0]) {
            tri[(a * s + b) * s + c as usize] += weight;
            bi[b * s + c as usize] += weight;
            one[c as usize] += weight;
            (a, b) = (b, c as usize);
        }
    }
    let one_total: f64 = one.iter().sum();
    let bi_total: Vec<f64> = (0..s).map(|b| bi[b * s..b * s + s].iter().sum()).collect();
    let mut tri_q = vec![0u8; s * s * s];
    for ab in 0..s * s {
        let row_total: f64 = tri[ab * s..ab * s + s].iter().sum();
        let b = ab % s;
        for c in 0..s {
            let p1 = (one[c] + 1.0) / (one_total + s as f64);
            let p2 = (bi[b * s + c] + 20.0 * p1) / (bi_total[b] + 20.0);
            let p3 = (tri[ab * s + c] + 20.0 * p2) / (row_total + 20.0);
            tri_q[ab * s + c] = quant(p3.ln(), Q_CHAR);
        }
    }

    let mut scored: Vec<(f64, u32, u8)> = pairs
        .iter()
        .filter(|(_, n)| **n >= 3.0)
        .filter_map(|((a, b), n)| {
            let gain = ((n - 0.7) / uni[a]).ln() - (uni[b] / tokens).ln();
            (gain > 0.4).then(|| {
                let key = pair_hash(&l.encode(a).unwrap(), &l.encode(b).unwrap());
                (n * gain, key, (gain.min(6.0) * Q_PAIR as f64).round() as u8)
            })
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    println!("{l:?}: {} word pairs", scored.len());
    scored.truncate(PAIRS);
    scored.sort_by_key(|x| x.1);
    scored.dedup_by_key(|x| x.1);

    let letters: usize = list.iter().map(|x| x.0.len()).sum();
    for n in [list.len(), letters, scored.len()] {
        out.extend((n as u32).to_le_bytes());
    }
    let mut off = 0u32;
    for (w, _) in &list {
        out.extend(off.to_le_bytes());
        off += w.len() as u32;
    }
    out.extend(off.to_le_bytes());
    list.iter().for_each(|(w, _)| out.extend(w));
    out.extend(list.iter().map(|(_, lp)| quant(*lp, Q_WORD)));
    out.extend(tri_q);
    scored.iter().for_each(|x| out.extend(x.1.to_le_bytes()));
    out.extend(scored.iter().map(|x| x.2));
}

fn main() {
    let mut out = MAGIC.to_vec();
    build(Lang::Ru, ".cache/ru_full.txt", ".cache/rus.tsv", "data/slang_ru.txt", ".cache/eval_ru.txt", RU_WORDS, &mut out);
    build(Lang::En, ".cache/en_full.txt", ".cache/eng.tsv", "data/slang_en.txt", ".cache/eval_en.txt", EN_WORDS, &mut out);
    fs::File::create("data/model.bin").unwrap().write_all(&out).unwrap();
    println!("model.bin: {:.2} MB", out.len() as f64 / 1e6);
}
