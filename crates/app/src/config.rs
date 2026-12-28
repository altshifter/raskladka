//! `config.ini`: a tiny `key = value` format with sections and `#` comments.

use crate::hotkey::Hotkey;
use raskladka_core::{parse_pairs, Settings};

/// What the program may do in an application.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppMode {
    /// Automatic correction and hotkeys.
    Auto,
    /// Hotkeys only.
    Manual,
    /// Keys are not looked at.
    Off,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    ConvertLast,
    ConvertPhrase,
    ConvertSelection,
    PeekSelection,
    ToggleAuto,
}

/// Names of the actions in `config.ini`.
pub const ACTIONS: [(&str, Action); 5] = [
    ("convert_last", Action::ConvertLast),
    ("convert_phrase", Action::ConvertPhrase),
    ("convert_selection", Action::ConvertSelection),
    ("peek_selection", Action::PeekSelection),
    ("toggle_auto", Action::ToggleAuto),
];

pub struct Config {
    pub auto: bool,
    pub learning: bool,
    pub autolearn: bool,
    /// Show how selected text reads on a right click, and copied text at once.
    pub peek: bool,
    pub peek_copied: bool,
    pub words_source: String,
    pub engine: Settings,
    pub hotkeys: Vec<(Action, Hotkey)>,
    /// First match wins; names are lower case, without `.exe`.
    pub apps: Vec<(String, AppMode)>,
    pub problems: Vec<String>,
}

pub const DEFAULT: &str = include_str!("default.ini");

impl Default for Config {
    fn default() -> Self {
        Config::parse(DEFAULT)
    }
}

impl Config {
    /// User settings on top of the built-in ones. Mistakes are reported, not fatal.
    pub fn with_defaults(user: &str) -> Config {
        let mut c = Config::default();
        let mut own = Config::parse_onto(Config { apps: vec![], ..Config::default() }, user);
        // The user's rules come before the built-in ones.
        own.apps.append(&mut c.apps);
        own
    }

    fn parse(s: &str) -> Config {
        let empty = Config {
            auto: true,
            learning: true,
            autolearn: false,
            peek: true,
            peek_copied: true,
            words_source: "wiktionary".into(),
            engine: Settings::default(),
            hotkeys: vec![],
            apps: vec![],
            problems: vec![],
        };
        Config::parse_onto(empty, s)
    }

    fn parse_onto(mut c: Config, s: &str) -> Config {
        let mut section = String::new();
        for (n, raw) in s.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = raw.split(" #").next().unwrap().trim();
            if line.is_empty() || line.starts_with(['#', ';']) {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.trim().to_lowercase();
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                c.problems.push(format!("line {}: expected `key = value`", n + 1));
                continue;
            };
            if let Err(e) = c.set(&section, key.trim(), value.trim()) {
                c.problems.push(format!("line {}: {e}", n + 1));
            }
        }
        c
    }

    fn set(&mut self, section: &str, key: &str, value: &str) -> Result<(), String> {
        let flag = || match value.to_lowercase().as_str() {
            "on" | "yes" | "true" | "1" => Ok(true),
            "off" | "no" | "false" | "0" => Ok(false),
            _ => Err(format!("`{key}` must be on or off")),
        };
        let share = || match value.parse::<f32>() {
            Ok(x) if (0.5..=0.9999).contains(&x) => Ok(x),
            _ => Err(format!("`{key}` must be between 0.5 and 0.9999")),
        };
        match (section, key) {
            ("general", "auto") => self.auto = flag()?,
            ("general", "learning") => self.learning = flag()?,
            ("general", "layout") => self.engine.layout = flag()?,
            ("general", "translit") => self.engine.translit = flag()?,
            ("general", "lookalike") => self.engine.lookalike = flag()?,
            ("general", "digits") => self.engine.digits = flag()?,
            ("general", "retro") => self.engine.retro = flag()?,
            ("general", "typos") => self.engine.typos = flag()?,
            ("general", "typo_marks") => self.engine.typo_marks = flag()?,
            ("general", "skip_quoted") => self.engine.skip_quoted = flag()?,
            ("general", "peek") => self.peek = flag()?,
            ("general", "peek_copied") => self.peek_copied = flag()?,
            ("typos", "pairs") => {
                self.engine.typo_pairs = parse_pairs(value).ok_or("pairs must look like `ит бю`: two Russian letters each")?
            }
            ("general", "autolearn") => self.autolearn = flag()?,
            ("words", "source") => self.words_source = value.into(),
            ("general", "confidence") => self.engine.confidence = share()?,
            ("general", "retro_confidence") => self.engine.retro_confidence = share()?,
            ("ignore", "words") => {
                self.engine.ignore = value.split([',', ' ']).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
            }
            ("hotkeys", _) => {
                let Some(&(_, action)) = ACTIONS.iter().find(|a| a.0 == key) else {
                    return Err(format!("unknown hotkey `{key}`"));
                };
                let keys = value
                    .split(',')
                    .map(str::trim)
                    .filter(|k| !k.is_empty())
                    .map(|k| Hotkey::parse(k).ok_or(format!("cannot understand the key `{k}`")))
                    .collect::<Result<Vec<_>, _>>()?;
                self.hotkeys.retain(|h| h.0 != action);
                self.hotkeys.extend(keys.into_iter().map(|k| (action, k)));
            }
            ("apps", _) => {
                let mode = match value.to_lowercase().as_str() {
                    "auto" => AppMode::Auto,
                    "manual" => AppMode::Manual,
                    "off" => AppMode::Off,
                    _ => return Err(format!("mode of `{key}` must be auto, manual or off")),
                };
                self.apps.extend(key.split(',').map(|k| (app_name(k), mode)));
            }
            _ => return Err(format!("unknown setting `{key}` in [{section}]")),
        }
        Ok(())
    }

    /// Rules for applications written by the user, without the built-in ones.
    pub fn own_apps(user: &str) -> Vec<(String, AppMode)> {
        Config::parse_onto(Config { apps: vec![], ..Config::default() }, user).apps
    }

    pub fn app_mode(&self, app: &str) -> AppMode {
        let app = app_name(app);
        let hit = |rule: &str| match rule.strip_suffix('*') {
            Some(prefix) => app.starts_with(prefix),
            None => app == rule,
        };
        self.apps.iter().find(|(r, _)| hit(r)).map_or(AppMode::Auto, |x| x.1)
    }

    pub fn action(&self, pressed: &Hotkey) -> Option<Action> {
        self.hotkeys.iter().find(|h| h.1 == *pressed).map(|h| h.0)
    }
}

/// Change one setting in the text of `config.ini`, keeping everything else.
/// Rules for applications go first in their section, because the first match wins.
pub fn with_setting(text: &str, section: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let header = |l: &str| l.trim().strip_prefix('[').and_then(|l| l.strip_suffix(']')).map(|n| n.trim().to_lowercase());
    let new = format!("{key} = {value}");
    let Some(start) = lines.iter().position(|l| header(l).as_deref() == Some(section)) else {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.extend([format!("[{section}]"), new]);
        return lines.join("\n") + "\n";
    };
    let end = (start + 1..lines.len()).find(|i| header(&lines[*i]).is_some()).unwrap_or(lines.len());
    let found: Vec<usize> = (start + 1..end)
        .filter(|i| lines[*i].split_once('=').is_some_and(|(k, _)| k.trim().to_lowercase() == key.to_lowercase()))
        .collect();
    match found.last() {
        Some(&i) if section != "apps" => lines[i] = new,
        _ => {
            for i in found.into_iter().rev() {
                lines.remove(i);
            }
            lines.insert(start + 1, new);
        }
    }
    lines.join("\n") + "\n"
}

/// Take a setting out of the text, so that the built-in value applies again.
pub fn without_setting(text: &str, section: &str, key: &str) -> String {
    let mut inside = false;
    let keep = |line: &&str| {
        if let Some(name) = line.trim().strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name.trim().to_lowercase() == section;
        }
        !(inside && line.split_once('=').is_some_and(|(k, _)| k.trim().to_lowercase() == key.to_lowercase()))
    };
    text.lines().filter(keep).map(|l| format!("{l}\n")).collect()
}

/// File name of a program: lower case, no directory, no `.exe`.
pub fn app_name(path: &str) -> String {
    let name = path.trim().rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    name.strip_suffix(".exe").map(str::to_string).unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        let c = Config::default();
        assert_eq!(c.problems, Vec::<String>::new());
        assert_eq!(c.app_mode(r"C:\Program Files\KeePass\KeePass.exe"), AppMode::Off);
        assert_eq!(c.app_mode("/usr/bin/kitty"), AppMode::Manual);
        assert_eq!(c.app_mode("notepad.exe"), AppMode::Auto);
        let last = c.action(&Hotkey::parse("Pause").unwrap());
        assert_eq!(last, Some(Action::ConvertLast));
    }

    #[test]
    fn changes_one_setting() {
        let a = "# мои настройки\n[general]\n# auto = off\nauto = on\n\n[apps]\nko* = off\nkot = auto\n";
        let b = with_setting(a, "general", "auto", "off");
        assert_eq!(b, a.replace("\nauto = on", "\nauto = off"));
        let b = with_setting(&b, "general", "translit", "off");
        let b = with_setting(&b, "apps", "kot", "manual");
        let b = with_setting(&b, "words", "source", "https://example.com/a.txt");
        let c = Config::with_defaults(&b);
        assert_eq!(c.problems, Vec::<String>::new());
        assert!(!c.auto && !c.engine.translit && c.engine.layout);
        assert_eq!((c.app_mode("kot"), c.app_mode("korova")), (AppMode::Manual, AppMode::Off));
        assert_eq!(c.words_source, "https://example.com/a.txt");
        assert!(b.starts_with("# мои настройки\n[general]\n") && b.matches("kot").count() == 1);
        assert!(!Config::with_defaults(&with_setting("", "general", "auto", "off")).auto);
    }

    #[test]
    fn removes_a_setting() {
        let a = "[general]\nkot = 1\n[apps]\n# kot = off\nkot = off\npes = off\n";
        assert_eq!(without_setting(a, "apps", "kot"), "[general]\nkot = 1\n[apps]\n# kot = off\npes = off\n");
        assert_eq!(Config::own_apps(a), [("kot".into(), AppMode::Off), ("pes".into(), AppMode::Off)]);
    }

    #[test]
    fn typo_settings() {
        let c = Config::with_defaults("[general]\ntypos = off\n[typos]\npairs = а-о, шщ\n");
        assert_eq!((c.problems.len(), c.engine.typos), (0, false));
        assert_eq!(c.engine.typo_pairs, [('а', 'о'), ('ш', 'щ')]);
        assert_eq!(Config::with_defaults("[typos]\npairs = абв\n").problems.len(), 1);
    }

    #[test]
    fn user_settings_override() {
        let c = Config::with_defaults(
            "[general]\nauto = off\nconfidence = 7\n[hotkeys]\nconvert_last = F9\n[apps]\nkitty = auto\nmy* = off\n* = manual\n",
        );
        assert!(!c.auto);
        assert_eq!(c.problems.len(), 1, "{:?}", c.problems);
        assert_eq!(c.action(&Hotkey::parse("Pause").unwrap()), None);
        assert_eq!(c.action(&Hotkey::parse("f9").unwrap()), Some(Action::ConvertLast));
        assert_eq!(c.app_mode("kitty"), AppMode::Auto);
        assert_eq!(c.app_mode("MyBank.exe"), AppMode::Off);
        assert_eq!(c.app_mode("notepad"), AppMode::Manual);
    }
}
