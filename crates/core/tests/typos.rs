//! Keys mixed up when typing blind, and text in quotes.
use raskladka_core::*;

fn engine(change: impl FnOnce(&mut Settings)) -> Engine {
    let mut s = Settings::default();
    change(&mut s);
    Engine::new(s, Memory::default())
}

#[test]
fn neighbouring_keys() {
    let e = engine(|_| {});
    for (typed, meant) in [
        ("прывет прткол жто хорошо", "прывет прикол это хорошо"),
        ("я лбюлб теюя", "я люблю тебя"),
        ("Нтчего не поъоже", "Ничего не похоже"),
        ("пртвеи как дела", "привет как дела"),
        ("сочный т сладкий", "сочный и сладкий"),
        ("когда-нтбудь ты поймёшь", "когда-нибудь ты поймёшь"),
        ("вот списокЖ раз два", "вот список: раз два"),
        ("ну приветб как дела", "ну привет, как дела"),
        ("уже приехалю жду", "уже приехал. жду"),
        ("очень хорошоЖ) спасибо", "очень хорошо:) спасибо"),
        // together with the wrong layout
        ("ghbdtn ;nj z", "привет это я"),
    ] {
        assert_eq!(e.fix_text(typed), meant);
    }
}

#[test]
fn right_words_stay() {
    let e = engine(|_| {});
    for s in [
        "и т. д. и т. п.",
        "и т д",
        "т.е. так",
        "я тебя люблю и уважаю",
        "бить или бит",
        "жду эту женщину",
        "объезд и подъезд",
        "он б пришёл, да не смог",
        "лбу больно, рыбу ловлю",
        "частью целого",
    ] {
        assert_eq!(e.fix_text(s), s);
    }
}

#[test]
fn typos_can_be_configured() {
    let off = engine(|s| s.typos = false);
    assert_eq!(off.fix_text("я лбюлб теюя"), "я лбюлб теюя");
    let other = engine(|s| s.typo_pairs = parse_pairs("ь-б, а п").unwrap_or_else(|| parse_pairs("ь-б, ап").unwrap()));
    assert_eq!(other.fix_text("он люьит теья прткол"), "он любит тебя прткол");
    assert!(parse_pairs("ит б").is_none() && parse_pairs("иитт").is_none() && parse_pairs("ab").is_none());
    let marks = engine(|s| s.typo_marks = false);
    assert_eq!(marks.fix_text("вот списокЖ раз два"), "вот списокЖ раз два");
}

#[test]
fn quotes_are_left_alone() {
    let e = engine(|_| {});
    for s in [
        "он написал \"ghbdtn rfr ltkf\" вчера",
        "слово «прткол» с ошибкой",
        "команда `ghbdtn vbh` и всё",
        "“ghbdtn” значит привет",
    ] {
        assert_eq!(e.fix_text(s), s);
    }
    // the quotation has ended
    assert_eq!(e.fix_text("слово «прткол» это прткол"), "слово «прткол» это прикол");
    // `"` is a letter here
    assert_eq!(e.fix_text("\"nj ghbdtn"), "Это привет");
    let all = engine(|s| s.skip_quoted = false);
    assert_eq!(all.fix_text("слово «прткол» здесь"), "слово «прикол» здесь");
}

#[test]
fn peeks_at_garbled_text_only() {
    let mut e = engine(|s| s.layout = false);
    assert_eq!(e.peek("ghbdtn rfr cfv").as_deref(), Some("привет как сам"));
    assert_eq!(e.peek("\"ghbdtn\", privet").as_deref(), Some("\"привет\", привет"));
    for s in ["привет как сам", "let x = foo(bar);", "Meet me at the station, ghbdtn", "", "12 34"] {
        assert_eq!(e.peek(s), None, "{s}");
    }
    assert!(!e.settings.layout);
}

#[test]
fn typing_with_quotes_and_typos() {
    let mut e = engine(|_| {});
    let mut s = Session::new();
    let mut text = String::new();
    for c in "слово \"прткол rfr ltkf\" вот прткол ".chars() {
        if c == ' ' {
            if let Some(x) = s.commit(' ', &mut e, true) {
                let keep = text.chars().count() - x.erase;
                text = text.chars().take(keep).collect::<String>() + &x.insert;
                assert_eq!(x.layout, None);
            }
        } else {
            s.type_char(c, &mut e);
        }
        text.push(c);
    }
    assert_eq!(text, "слово \"прткол rfr ltkf\" вот прикол ");
    // a rejected correction is remembered
    for _ in 0..7 {
        s.backspace(&mut e);
    }
    for c in "прткол".chars() {
        s.type_char(c, &mut e);
    }
    assert_eq!(s.commit(' ', &mut e, true), None);
    assert_eq!(e.fix_text("вот прткол"), "вот прткол");
}
