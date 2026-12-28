//! Extra dictionaries next to the settings: `words.txt` belongs to the user,
//! `online.txt` is downloaded on request.
//!
//! The program itself cannot open connections. A download runs the `curl`
//! that comes with the system, and only when the user asks for it.

use crate::{config::Config, storage};
use raskladka_core::{lexicon, Lang};
use std::{collections::BTreeSet, fs, path::PathBuf, process::Command, thread::sleep, time::Duration};

const OWN: f32 = -11.5;
const ONLINE: f32 = -12.5;
/// Forms made by rule are less certain than the word itself.
const FORM: f32 = -1.5;
const MAX_ONLINE: usize = 100_000;

const WIKTIONARY: &str = "https://ru.wiktionary.org/w/api.php?action=query&format=json&formatversion=2&utf8=1\
                          &list=categorymembers&cmnamespace=0&cmlimit=500&cmprop=title&cmtitle=";
const CATEGORIES: [&str; 6] = [
    "Сленговые выражения/ru",
    "Жаргонизмы/ru",
    "Неологизмы/ru",
    "Жаргон игроков в компьютерные игры/ru",
    "Матерные выражения/ru",
    "Бранные выражения/ru",
];
/// Wikimedia asks automated clients not to hurry.
const PAUSE: Duration = Duration::from_secs(5);

pub fn own_path() -> PathBuf {
    storage::dir().join("words.txt")
}

pub fn online_path() -> PathBuf {
    storage::dir().join("online.txt")
}

pub fn ensure_own() -> Result<PathBuf, String> {
    let p = own_path();
    if !p.exists() {
        let text = "# Свои слова, по одному в строке. Формы (могнуть: могнул, могнет) добавятся сами.\n";
        storage::write_private(&p, text).map_err(|e| e.to_string())?;
    }
    Ok(p)
}

/// Everything from both files, inflected, for `Engine::set_words`.
pub fn load() -> Vec<(Lang, String, f32)> {
    let mut out = vec![];
    for (path, lp, min) in [(own_path(), OWN, 2), (online_path(), ONLINE, 4)] {
        let text = fs::read_to_string(path).unwrap_or_default();
        // Short downloaded words would only get in the way of real ones.
        for (l, w) in lexicon::parse(&text).filter(|w| w.1.chars().count() >= min) {
            if l == Lang::Ru {
                out.extend(lexicon::forms(&w).into_iter().map(|f| (l, f, lp + FORM)));
            }
            out.push((l, w, lp));
        }
    }
    out
}

/// Append words to `words.txt`; returns how many were new.
pub fn add(text: &str) -> Result<usize, String> {
    let path = ensure_own()?;
    let mut all = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut have: BTreeSet<String> = lexicon::parse(&all).map(|w| w.1).collect();
    let before = have.len();
    for (_, w) in lexicon::parse(text) {
        if have.insert(w.clone()) {
            if !all.ends_with('\n') {
                all.push('\n');
            }
            all += &(w + "\n");
        }
    }
    storage::write_private(&path, &all).map_err(|e| e.to_string())?;
    Ok(have.len() - before)
}

/// Download the list. `progress` gets the number of words so far.
pub fn update(config: &Config, mut progress: impl FnMut(usize)) -> Result<usize, String> {
    let mut words = BTreeSet::new();
    if config.words_source == "wiktionary" {
        for (n, category) in CATEGORIES.iter().enumerate() {
            let mut more = String::new();
            loop {
                if n > 0 || !more.is_empty() {
                    sleep(PAUSE);
                }
                let mut url = format!("{WIKTIONARY}{}", percent(&format!("Категория:{category}")));
                if !more.is_empty() {
                    url += &format!("&cmcontinue={}", percent(&more));
                }
                let page = curl(&url)?;
                if !page.contains("\"categorymembers\"") {
                    return Err("Викисловарь ответил не списком слов, попробуйте позже".into());
                }
                words.extend(
                    json_strings(&page, "title")
                        .flat_map(|t| lexicon::parse(&t).filter(|w| w.1 == t.to_lowercase()).map(|w| w.1).collect::<Vec<_>>()),
                );
                progress(words.len());
                let next = json_strings(&page, "cmcontinue").next();
                match next {
                    Some(c) if c != more => more = c,
                    _ => break,
                }
            }
        }
    } else {
        for url in config.words_source.split_whitespace() {
            words.extend(lexicon::parse(&curl(url)?).map(|w| w.1));
            progress(words.len());
        }
    }
    if words.is_empty() {
        return Err("в загруженном списке нет слов".into());
    }
    let mut text = format!("# Источник: {}\n", config.words_source);
    if config.words_source == "wiktionary" {
        text += "# Викисловарь, https://ru.wiktionary.org, лицензия CC BY-SA 4.0\n";
    }
    for w in words.iter().take(MAX_ONLINE) {
        text += w;
        text.push('\n');
    }
    storage::write_private(&online_path(), &text).map_err(|e| e.to_string())?;
    Ok(words.len().min(MAX_ONLINE))
}

fn curl(url: &str) -> Result<String, String> {
    if !url.starts_with("https://") {
        return Err(format!("адрес словаря должен начинаться с https:// : {url}"));
    }
    // The full path keeps a stray curl.exe in the current folder out of it.
    let program = match std::env::var_os("SystemRoot") {
        Some(root) if cfg!(windows) => PathBuf::from(root).join("System32").join("curl.exe"),
        _ => PathBuf::from("curl"),
    };
    let mut c = Command::new(program);
    c.args(["-q", "-fsSL", "--proto", "=https", "--max-time", "60", "--max-filesize", "20000000"]);
    c.args(["--retry", "4", "--retry-delay", "8", "-A", "wordlist-updater/1.0", "--", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    let out = c.output().map_err(|e| format!("не удалось запустить curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("загрузка не удалась: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    String::from_utf8(out.stdout).map_err(|_| "список слов не в UTF-8".into())
}

fn percent(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Values of every `"key":"..."` in a JSON text.
fn json_strings<'a>(json: &'a str, key: &str) -> impl Iterator<Item = String> + 'a {
    let mark = format!("\"{key}\":\"");
    let mut rest = json;
    std::iter::from_fn(move || {
        rest = &rest[rest.find(&mark)? + mark.len()..];
        let mut out = String::new();
        let mut c = rest.char_indices();
        while let Some((i, ch)) = c.next() {
            match ch {
                '"' => {
                    rest = &rest[i..];
                    return Some(out);
                }
                '\\' => match c.next()?.1 {
                    'u' => {
                        let hex: String = (0..4).filter_map(|_| c.next()).map(|x| x.1).collect();
                        out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('?'));
                    }
                    x => out.push(x),
                },
                x => out.push(x),
            }
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_api_answer() {
        let page = r#"{"continue":{"cmcontinue":"page|A\"B|12","continue":"-||"},"query":{"categorymembers":[{"ns":0,"title":"воздухан"},{"title":"\u0430\u0443\u0444"}]}}"#;
        assert_eq!(json_strings(page, "title").collect::<Vec<_>>(), ["воздухан", "ауф"]);
        assert_eq!(json_strings(page, "cmcontinue").next().unwrap(), "page|A\"B|12");
        assert_eq!(percent("Я/ru|1"), "%D0%AF%2Fru%7C1");
    }

    #[test]
    fn refuses_plain_http() {
        assert!(curl("http://example.com").is_err());
        assert!(curl("file:///etc/passwd").is_err());
    }
}
