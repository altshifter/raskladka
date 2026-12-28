use raskladka_core::*;

/// A text field driven the way the OS layer drives a real one.
struct Field {
    engine: Engine,
    session: Session,
    text: String,
    layout: Option<Lang>,
    auto: bool,
}

impl Field {
    fn new() -> Field {
        Field {
            engine: Engine::new(Settings::default(), Memory::default()),
            session: Session::new(),
            text: String::new(),
            layout: None,
            auto: true,
        }
    }

    fn apply(&mut self, e: Option<Edit>) {
        if let Some(e) = e {
            let keep = self.text.chars().count().checked_sub(e.erase).expect("erased past the start");
            self.text = self.text.chars().take(keep).collect::<String>() + &e.insert;
            self.layout = e.layout;
        }
    }

    fn keys(&mut self, s: &str) -> &mut Self {
        for c in s.chars() {
            match c {
                '\u{8}' => {
                    self.session.backspace(&mut self.engine);
                    self.text.pop();
                }
                ' ' | '\n' => {
                    let e = self.session.commit(c, &mut self.engine, self.auto);
                    self.apply(e);
                    self.text.push(c);
                }
                c => {
                    self.session.type_char(c, &mut self.engine);
                    self.text.push(c);
                }
            }
        }
        self
    }

    fn hotkey(&mut self) -> &str {
        let e = self.session.convert_last(&self.engine);
        self.apply(e);
        &self.text
    }
}

#[test]
fn corrects_and_switches_layout() {
    let mut f = Field::new();
    f.keys("ghbdtn ");
    assert_eq!((f.text.as_str(), f.layout), ("привет ", Some(Lang::Ru)));
    f.keys("как дела\n");
    assert_eq!(f.text, "привет как дела\n");
}

#[test]
fn context_corrects_earlier_words() {
    let mut f = Field::new();
    f.keys("on ");
    assert_eq!(f.text, "on ");
    f.keys("nikogda ne ");
    assert_eq!(f.text, "он никогда не ");
}

#[test]
fn hotkey_cycles_and_returns_to_typed() {
    let mut f = Field::new();
    f.auto = false;
    f.keys("ghbdtn");
    assert_eq!(f.hotkey(), "привет");
    let mut seen = vec![f.text.clone()];
    while f.hotkey() != "ghbdtn" {
        assert!(!seen.contains(&f.text) && seen.len() < 6);
        seen.push(f.text.clone());
    }
    assert_eq!(f.hotkey(), "привет");
    f.keys(" ");
    assert_eq!(f.text, "привет ");
}

#[test]
fn hotkey_after_extra_spaces() {
    let mut f = Field::new();
    f.auto = false;
    f.keys("a ghbdtn   ");
    assert_eq!(f.hotkey(), "a привет   ");
}

#[test]
fn undo_teaches_the_engine() {
    let mut f = Field::new();
    f.keys("kak ");
    let auto = f.text.clone();
    f.keys("dela ");
    assert_eq!(f.text, "как дела ", "first pass gave {auto:?}");
    // hotkey right after a correction restores the typed word
    assert_eq!(f.hotkey(), "как dela ");
    f.keys("\n");
    f.text.clear();
    f.keys("dela ");
    assert_eq!(f.text, "dela ");
}

#[test]
fn erasing_and_retyping_is_a_refusal() {
    let mut f = Field::new();
    f.keys("ghbdtn \u{8}\u{8}\u{8}\u{8}\u{8}\u{8}\u{8}");
    assert_eq!(f.text, "");
    f.keys("ghbdtn ");
    assert_eq!(f.text, "ghbdtn ");
    f.keys("\n");
    f.text.clear();
    f.keys("ghbdtn ");
    assert_eq!(f.text, "ghbdtn ", "the refusal is remembered");
}

#[test]
fn learns_unknown_words() {
    let mut f = Field::new();
    f.auto = false;
    for _ in 0..2 {
        f.keys("vfkfabkm");
        assert_eq!(f.hotkey(), "малафиль");
        f.keys(" \n");
        f.text.clear();
    }
    f.auto = true;
    f.keys("vfkfabkm ");
    assert_eq!(f.text, "малафиль ");
    // and the memory survives a round trip
    let m = Memory::from_text(&f.engine.memory.to_text());
    assert_eq!(m.to_text(), f.engine.memory.to_text());
    assert!(!m.is_empty());
}

#[test]
fn phrase_hotkey() {
    let mut f = Field::new();
    f.auto = false;
    f.keys("rjulf ns ghbltim");
    let e = f.session.convert_phrase(&f.engine);
    f.apply(e);
    assert_eq!((f.text.as_str(), f.layout), ("когда ты придешь", Some(Lang::Ru)));
}

#[test]
fn phrase_hotkey_spares_correct_words() {
    let mut f = Field::new();
    f.keys("rjulf ты придешь");
    assert_eq!(f.text, "когда ты придешь");
    let mut phrase = |want: &str| {
        let e = f.session.convert_phrase(&f.engine);
        f.apply(e);
        assert_eq!(f.text, want);
    };
    // nothing to correct: convert it all, and back
    phrase("rjulf ns ghbltim");
    phrase("когда ты придешь");
}

#[test]
fn commands_stay_until_enter() {
    let mut f = Field::new();
    f.keys("git push privet kak dela \n");
    assert_eq!(f.text, "git push privet kak dela \n");
    f.keys("privet kak dela ");
    assert!(f.text.ends_with("\nпривет как дела "));
}

#[test]
fn random_editing_never_erases_too_much() {
    let mut seed = 7u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as usize % n
    };
    let keys: Vec<char> = "ghbdtnrfr4e|/\\J ,.;'aprivetkakdela  \u{8}\u{8}\u{8}шщруд".chars().collect();
    for _ in 0..200 {
        let mut f = Field::new();
        for _ in 0..120 {
            match next(40) {
                0 => {
                    f.hotkey();
                }
                1 => {
                    let e = f.session.convert_phrase(&f.engine);
                    f.apply(e);
                }
                _ => {
                    let k = keys[next(keys.len())].to_string();
                    // Backspace on an empty tracked buffer resets it in practice.
                    if k != "\u{8}" || !f.session.is_empty() {
                        f.keys(&k);
                    }
                }
            }
        }
    }
}
