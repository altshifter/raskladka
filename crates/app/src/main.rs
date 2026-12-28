use raskladka_app::{config, platform, storage, words};
use raskladka_core::{Engine, Memory};
use std::io::{self, Read, Write};

const HELP: &str = "\
Raskladka: исправляет неправильную раскладку, транслит и подмену символов.
Работает полностью на этом компьютере, без сети.

  raskladka run                     следить за набором (горячие клавиши и автозамена)
  raskladka fix [--force] [ТЕКСТ]   исправить текст (без ТЕКСТ читает stdin)
                                    --force: преобразовать всё, как по горячей клавише
  raskladka explain ТЕКСТ           показать варианты и вероятности
  raskladka set НАСТРОЙКА on|off    layout, translit, lookalike, digits, retro, auto, learning, autolearn
                                    typos, typo_marks, skip_quoted, peek, peek_copied
  raskladka app ИМЯ auto|manual|off где исправлять, где только по клавишам, где не трогать
  raskladka profile                 список профилей настроек
  raskladka profile use|new|delete ИМЯ   выбрать, создать копию текущего, удалить
  raskladka settings                окно настроек (пока только Windows)
  raskladka words add СЛОВО...      добавить свои слова
  raskladka words import ФАЙЛ       добавить слова из файла, по одному в строке
  raskladka words update            скачать сленг из интернета (системным curl)
  raskladka words path              путь к своему словарю
  raskladka config path             путь к файлу настроек (создаёт его)
  raskladka config defaults         все настройки с пояснениями
  raskladka config check            проверить файл настроек
  raskladka memory show             чему программа научилась
  raskladka memory forget СЛОВО     забыть слово
  raskladka memory clear            забыть всё
  raskladka version
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    if let Err(e) = run(&words) {
        eprintln!("raskladka: {e}");
        std::process::exit(1);
    }
}

fn engine() -> Engine {
    let c = storage::load_config();
    let memory = if c.learning { storage::load_memory() } else { Memory::default() };
    let mut e = Engine::new(c.engine, memory);
    e.set_words(words::load());
    e
}

fn print(s: &str) -> Result<(), String> {
    match io::stdout().write_all(s.as_bytes()) {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(e.to_string()),
        _ => Ok(()),
    }
}

fn run(args: &[&str]) -> Result<(), String> {
    match args {
        ["run"] => platform::run(),
        ["fix", rest @ ..] => {
            let (force, rest) = match rest {
                ["--force", r @ ..] => (true, r),
                r => (false, r),
            };
            let text = if rest.is_empty() {
                let mut s = String::new();
                io::stdin().read_to_string(&mut s).map_err(|e| format!("stdin: {e}"))?;
                s
            } else {
                rest.join(" ") + "\n"
            };
            let e = engine();
            print(&if force { e.force_text(&text) } else { e.fix_text(&text) })
        }
        ["explain", rest @ ..] if !rest.is_empty() => explain(&rest.join(" ")),
        ["set", key, value] => change("general", key, value),
        ["app", name, mode] => change("apps", &config::app_name(name), mode),
        ["profile"] => {
            let now = storage::profile();
            let mark = |p: &String| format!("{} {p}\n", if *p == now { "*" } else { " " });
            print(&storage::profiles().iter().map(mark).collect::<String>())
        }
        ["profile", "use", name] => storage::use_profile(name),
        ["profile", "new", name] => storage::new_profile(name),
        ["profile", "delete", name] => storage::delete_profile(name),
        ["settings"] => platform::settings(""),
        ["settings", page] => platform::settings(page),
        ["words", "add", list @ ..] if !list.is_empty() => {
            let n = words::add(&list.join("\n"))?;
            print(&format!("добавлено слов: {n}\n"))
        }
        ["words", "import", file] => {
            let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
            let n = words::add(&text)?;
            print(&format!("добавлено слов: {n}\n"))
        }
        ["words", "update"] => {
            let c = storage::load_config();
            eprintln!("источник: {}, это займёт около двух минут", c.words_source);
            let n = words::update(&c, |n| eprintln!("  слов: {n}"))?;
            print(&format!("загружено слов: {n}\n"))
        }
        ["words", "path"] => print(&format!("{}\n", words::ensure_own()?.display())),
        ["config", "path"] => {
            let p = storage::ensure_config().map_err(|e| e.to_string())?;
            print(&format!("{}\n", p.display()))
        }
        ["config", "defaults"] => print(config::DEFAULT),
        ["config", "check"] => {
            let c = storage::load_config();
            match c.problems.is_empty() {
                true => print("ok\n"),
                false => Err(format!("config.ini\n{}", c.problems.join("\n"))),
            }
        }
        ["memory", "show"] => print(&storage::load_memory().to_text()),
        ["memory", "forget", word] => {
            let mut m = storage::load_memory();
            let n = m.forget(word);
            storage::save_memory(&m).map_err(|e| e.to_string())?;
            print(&format!("удалено записей: {n}\n"))
        }
        ["memory", "clear"] => {
            let mut m = storage::load_memory();
            m.clear();
            storage::save_memory(&m).map_err(|e| e.to_string())?;
            print("память очищена\n")
        }
        ["version" | "--version" | "-V"] => print(concat!("raskladka ", env!("CARGO_PKG_VERSION"), "\n")),
        [] | ["help" | "--help" | "-h"] => print(HELP),
        _ => Err("неизвестная команда, список команд: raskladka help".into()),
    }
}

/// Change a setting unless the program would not understand it.
fn change(section: &str, key: &str, value: &str) -> Result<(), String> {
    let old = std::fs::read_to_string(storage::config_path()).unwrap_or_default();
    let wrong = |text: &str| config::Config::with_defaults(text).problems.len();
    if wrong(&config::with_setting(&old, section, key, value)) > wrong(&old) {
        return Err(format!("не понимаю настройку: {key} = {value}"));
    }
    storage::set(section, key, value).map_err(|e| e.to_string())?;
    print(&format!("{key} = {value}\n"))
}

fn explain(text: &str) -> Result<(), String> {
    let e = engine();
    let chunks: Vec<_> = text.split_whitespace().map(|w| e.read(w)).collect();
    let verdicts = e.resolve(&chunks.iter().collect::<Vec<_>>());
    let mut out = String::new();
    for (c, v) in chunks.iter().zip(verdicts) {
        let note = if c.neutral { "защищено или без букв" } else { "" };
        out += &format!(
            "{} -> {}  [{}] ошибка {:.1}%, вариант {:.1}% {note}\n",
            c.typed,
            v.text,
            v.kind.name(),
            v.wrong * 100.0,
            v.share * 100.0
        );
        let mut r: Vec<_> = c.readings.iter().collect();
        r.sort_by(|a, b| b.lp.total_cmp(&a.lp));
        for r in r.iter().take(6) {
            out += &format!("    {:>7.1}  {:<10} {}\n", r.lp, r.kind.name(), r.text);
        }
    }
    print(&out)
}
