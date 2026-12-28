//! Lists every word the engine would change in the given correct texts.
//! `cargo run --release --example changes FILE...`
use raskladka_core::*;

fn main() {
    let e = Engine::new(Settings::default(), Memory::default());
    let (mut total, mut changed) = (0, 0);
    for path in std::env::args().skip(1) {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        for line in text.lines() {
            let fixed = e.fix_text(line);
            for (a, b) in line.split_whitespace().zip(fixed.split_whitespace()) {
                total += 1;
                if a != b {
                    changed += 1;
                    println!("{a}\t{b}\t| {}", line.trim().chars().take(90).collect::<String>());
                }
            }
        }
    }
    println!("changed {changed} of {total}");
}
