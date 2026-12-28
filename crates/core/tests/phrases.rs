use raskladka_core::*;

fn engine() -> Engine {
    Engine::new(Settings::default(), Memory::default())
}

#[track_caller]
fn check(cases: &[(&str, &str)]) {
    let e = engine();
    let bad: Vec<String> = cases
        .iter()
        .filter_map(|(src, want)| {
            let got = e.fix_text(src);
            (got != *want).then(|| format!("\n  {src:?}\n    want {want:?}\n    got  {got:?}"))
        })
        .collect();
    assert!(bad.is_empty(), "{} of {} failed:{}", bad.len(), cases.len(), bad.concat());
}

#[test]
fn examples_from_the_specification() {
    check(&[
        ("ghbdtn? xt rfr", "привет, че как"),
        ("privet kak dela", "привет как дела"),
        ("privet 4e kak", "привет че как"),
        ("npubeT kak 9eJ|a?", "привет как дела?"),
    ]);
}

#[test]
fn slang_and_profanity() {
    check(&[
        ("rfgtw? xt pf abuyz", "капец, че за фигня"),
        ("ye b [eqyz", "ну и хуйня"),
        ("blb yf[eq", "иди нахуй"),
        (",kznm? jgznm ghjl egfk", "блять, опять прод упал"),
        ("cgc? xtk", "спс, чел"),
        ("pf,bkb yf 'njn ,fu", "забили на этот баг"),
        ("4e za huynya", "че за хуйня"),
        ("blyat, opyat server upal", "блять, опять сервер упал"),
        ("ya ohuel ot etogo", "я охуел от этого"),
        ("koro4e pofig", "короче пофиг"),
        ("spasibo, 4uvak", "спасибо, чувак"),
        ("hz 4e delat", "хз че делать"),
        ("nihuya sebe", "нихуя себе"),
        ("vse zaebis", "все заебись"),
        ("wtf ghjbc[jlbn", "wtf происходит"),
        ("ny u xyuH9", "ну и хуйня"),
    ]);
}

#[test]
fn mixed_writing() {
    check(&[
        ("privet, rfr ltkf?", "привет, как дела,"),
        ("я тебе gjpdjy. pfdnhf", "я тебе позвоню завтра"),
        ("скинь ccskre yf github", "скинь ссылку на github"),
        ("руддщ цщкдв", "hello world"),
        ("открой ызщешан", "открой spotify"),
        ("ty 4to де|\\аешь", "ты что де|\\аешь"),
        ("zahodi na github ve4erom", "заходи на github вечером"),
        // A loanword exists in Russian: either spelling would do.
        ("zahodi v discord ve4erom", "заходи в дискорд вечером"),
        ("CKoJIbKo cTouT?", "сколько стоит?"),
        ("KAK DELA", "КАК ДЕЛА"),
        ("Ghbdtn! Rfr ns&", "Привет! Как ты?"),
        ("4то делаешь", "что делаешь"),
    ]);
}

#[test]
fn leaves_correct_text_alone() {
    let same = [
        "Привет, как дела? Че нового?",
        "Hey, how are you doing? lol wtf",
        "Открой Settings и нажми Apply",
        "мой ник xXx_Vasya_xXx, пиши",
        "git commit -m privet",
        "sudo apt install mc",
        "https://example.com/privet?kak=dela",
        "пиши на ivan.petrov@mail.ru",
        "let userName = getUserName();",
        "Tr0ub4dor&3xK",
        "kX9#mP2$vL",
        "версия v1.2.3 и x86_64",
        "C:\\Program Files\\Git",
        "OK, see you at 10:30 pm",
        "I love Rust and TypeScript",
        "1 000 000 руб, 5й этаж, 3х комнатная",
        "utf8 mp3 h264 sha256 i18n k8s",
        "SELECT id FROM users WHERE id = 5",
        "My name is Ivan Petrov, I live in Omsk",
        "iPhone 15 Pro Max, RTX 4090",
        "npm run build",
        "to be or not to be",
        "@durov #rust",
        "no",
        "on",
        "a",
    ];
    check(&same.map(|s| (s, s)));
}

#[test]
fn fresh_slang() {
    check(&[
        ("ns vjuyek", "ты могнул"),
        ("nu ty i vozduhan", "ну ты и воздухан"),
        ("gjikb d kjenf,", "пошли в лоутаб"),
        ("fea ,hfn", "ауф брат"),
        ("kakoy delulu", "какой делулу"),
        ("eto polnyy sigma", "это полный сигма"),
        ("z dfq,rjlbk dtcm ltym", "я вайбкодил весь день"),
    ]);
}

#[test]
fn kinds_can_be_switched_off() {
    let with = |f: fn(&mut Settings)| {
        let mut s = Settings::default();
        f(&mut s);
        Engine::new(s, Memory::default())
    };
    let samples = ["ghbdtn rfr ltkf", "privet kak dela", "4e kak dela", "npuBeT KaK geJIa"];
    let run = |e: &Engine| samples.map(|s| e.fix_text(s) != s);
    assert_eq!(run(&with(|_| {})), [true, true, true, true]);
    assert_eq!(run(&with(|s| s.layout = false)), [false, true, true, true]);
    assert_eq!(run(&with(|s| s.translit = false))[..2], [true, false]);
    assert_eq!(run(&with(|s| s.lookalike = false)), [true, true, true, false]);
    assert!(with(|s| s.digits = false).fix_text("4e kak dela").starts_with("4e "));
    let only_layout = with(|s| (s.translit, s.lookalike, s.digits) = (false, false, false));
    assert_eq!(run(&only_layout), [true, false, false, false]);
}

#[test]
fn added_words_work_in_every_spelling() {
    let mut e = engine();
    assert_eq!(e.fix_text("nasha flumbrica"), "наша flumbrica");
    let word = "флумбрика".to_string();
    e.set_words([(Lang::Ru, word, -11.5)]);
    assert_eq!(e.fix_text("nasha flumbrika"), "наша флумбрика");
    assert_eq!(e.fix_text("yfif akev,hbrf"), "наша флумбрика");
}
