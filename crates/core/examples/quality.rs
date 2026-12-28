//! Quality and speed on held-out sentences that the model has never seen.
//! `cargo run --release --example quality [sentences] [show-errors]`

use raskladka_core::{keymap::*, *};
use std::{fs, time::Instant};

struct Rng(u64);
impl Rng {
    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        v[(self.0 >> 20) as usize % v.len()]
    }
}

/// Each letter's spellings; `|`-separated.
const SOUND: &str = "а=a б=b в=v|v|v|w г=g д=d е=e ё=yo|e|jo ж=zh|zh|j з=z и=i й=y|j|i к=k л=l м=m н=n о=o п=p р=r с=s т=t у=u ф=f х=h|h|kh|x ц=c|ts ч=ch ш=sh щ=sch|shch|sh ъ=| ы=y ь=|' э=e ю=yu|ju|u я=ya|ja|ia";
const DIGITS: &str = "а=a б=b в=v г=g д=d е=e ё=e ж=zh|j з=z|3 и=i й=y к=k л=l м=m н=n о=o|0 п=p р=r с=s т=t у=u ф=f х=h|x ц=c ч=4 ш=6|sh щ=sch ъ= ы=y ь=|' э=e ю=yu|u я=ya";
const SHAPE: &str = "а=a|A|@ б=6 в=B|8 г=r д=g|9 е=e|E ё=e ж=}|{ з=3 и=u й=u к=k|K л=J||JI|/\\ м=M н=H|H||-| о=o|0 п=n р=p|P с=c|C т=T|m у=y|Y ф=f х=x|X ц=u, ч=4 ш=III|W щ=W, ъ='b ы=bI|bl ь=b э=3 ю=IO||O я=9|R|9I";

fn table(s: &str) -> Vec<(char, Vec<String>)> {
    s.split(' ')
        .map(|e| {
            let (c, v) = e.split_once('=').unwrap();
            // `|` both separates and occurs in shapes: ambiguous ones are listed by hand
            let v = match (c, s.as_ptr() == SHAPE.as_ptr()) {
                ("ж", true) => vec!["}|{", ">|<"],
                ("л", true) => vec!["J|", "JI", "/\\"],
                ("н", true) => vec!["H", "H", "|-|"],
                ("ю", true) => vec!["IO", "|O"],
                _ => v.split('|').collect(),
            };
            (c.chars().next().unwrap(), v.into_iter().map(String::from).collect())
        })
        .collect()
}

fn spell(text: &str, t: &[(char, Vec<String>)], rng: &mut Rng) -> String {
    text.chars()
        .map(|c| {
            let low = c.to_lowercase().next().unwrap();
            match t.iter().find(|x| x.0 == low) {
                Some((_, v)) => {
                    let o = rng.pick(&v.iter().map(|s| s.as_str()).collect::<Vec<_>>()).to_string();
                    if c != low && o.is_ascii() && t[0].1.len() == 1 {
                        let mut k = o.chars();
                        k.next().map(|f| f.to_uppercase().collect::<String>() + k.as_str()).unwrap_or_default()
                    } else {
                        o
                    }
                }
                None => c.to_string(),
            }
        })
        .collect()
}

/// Type the text key by key, applying edits to a simulated text field.
fn typed(engine: &mut Engine, s: &str) -> String {
    let mut session = Session::new();
    let mut field = String::new();
    for c in s.chars().chain([' ']) {
        if c == ' ' {
            if let Some(e) = session.commit(' ', engine, true) {
                let keep = field.chars().count() - e.erase;
                field = field.chars().take(keep).collect::<String>() + &e.insert;
            }
        } else {
            session.type_char(c, engine);
        }
        field.push(c);
    }
    field.trim_end().to_string()
}

fn norm(s: &str) -> String {
    s.to_lowercase().replace('ё', "е")
}

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|x| x.parse().ok()).unwrap_or(2000);
    let show: usize = std::env::args().nth(2).and_then(|x| x.parse().ok()).unwrap_or(0);
    let load = |p: &str, l: Lang| -> Vec<String> {
        let text = fs::read_to_string(p).expect(p);
        text.lines()
            .map(|l| l.split_whitespace().filter(|w| *w != "-" && *w != "—").collect::<Vec<_>>().join(" "))
            .filter(|s| s.split(' ').count() >= 2 && s.chars().filter(|c| c.is_alphabetic()).all(|c| l.is_letter(c)))
            .take(n)
            .collect()
    };
    let (ru, en) = (load(".cache/eval_ru.txt", Lang::Ru), load(".cache/eval_en.txt", Lang::En));
    let show_quotes = Settings { skip_quoted: false, ..Settings::default() };
    let mut engine = Engine::new(show_quotes, Memory::default());
    let mut rng = Rng(42);
    let (sound, digits, shape) = (table(SOUND), table(DIGITS), table(SHAPE));

    let mut sets: Vec<(&str, Vec<(String, String)>)> = vec![
        ("clean russian", ru.iter().map(|s| (s.clone(), s.clone())).collect()),
        ("clean english", en.iter().map(|s| (s.clone(), s.clone())).collect()),
        ("layout ru", ru.iter().map(|s| (s.chars().map(ru_to_en).collect(), s.clone())).collect()),
        ("layout en", en.iter().map(|s| (s.chars().map(en_to_ru).collect(), s.clone())).collect()),
    ];
    for (name, t) in [("translit", &sound), ("digit translit", &digits), ("look-alike", &shape)] {
        let v = ru.iter().map(|s| (spell(s, t, &mut rng), s.clone())).collect();
        sets.push((name, v));
    }
    let mut slips = |s: &String| -> String {
        s.chars()
            .map(|c| {
                let low = c.to_lowercase().next().unwrap();
                let other = engine.settings.typo_pairs.iter().find_map(|(a, b)| match low {
                    x if x == *a => Some(*b),
                    x if x == *b => Some(*a),
                    _ => None,
                });
                rng.0 = rng.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let new = other.filter(|_| (rng.0 >> 33) % 100 < 15).unwrap_or(low);
                if low == c {
                    new
                } else {
                    new.to_uppercase().next().unwrap()
                }
            })
            .collect()
    };
    let slipped: Vec<(String, String)> = ru.iter().map(|s| (slips(s), s.clone())).collect();
    let both = slipped.iter().map(|(t, s)| (t.chars().map(ru_to_en).collect(), s.clone())).collect();
    sets.push(("typos", slipped));
    sets.push(("typos+layout", both));
    println!("{:<16}{:>9}{:>12}{:>12}{:>12}", "set", "words", "typed ok %", "whole ok %", "us/word");
    for (name, set) in &sets {
        let (mut words, mut ok, mut ok_whole, mut shown) = (0, 0, 0, 0);
        let start = Instant::now();
        let out: Vec<String> = set.iter().map(|(s, _)| typed(&mut engine, s)).collect();
        let time = start.elapsed();
        for ((src, want), got) in set.iter().zip(&out) {
            let whole = engine.fix_text(src);
            for (((w, g), f), s) in want.split(' ').zip(got.split(' ')).zip(whole.split(' ')).zip(src.split(' ')) {
                words += 1;
                ok += (norm(w) == norm(g)) as usize;
                ok_whole += (norm(w) == norm(f)) as usize;
                if norm(w) != norm(g) && shown < show {
                    shown += 1;
                    println!("    {s}  want {w}  got {g} / {f}   [{src}]");
                }
            }
        }
        println!(
            "{name:<16}{words:>9}{:>12.2}{:>12.2}{:>12.1}",
            ok as f64 * 100.0 / words as f64,
            ok_whole as f64 * 100.0 / words as f64,
            time.as_micros() as f64 / words as f64
        );
    }
}
