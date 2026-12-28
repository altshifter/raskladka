//! Platform-neutral names of key combinations.

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Hotkey {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
    /// `A`-`Z`, `0`-`9`, `F1`-`F24` or one of [`NAMED`].
    pub key: String,
}

const NAMED: &[&str] = &["PAUSE", "SCROLLLOCK", "INSERT", "SPACE", "BACKSPACE", "TAB", "CAPSLOCK", "HOME", "END"];

impl std::fmt::Display for Hotkey {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.shift, "Shift+"), (self.alt, "Alt+"), (self.meta, "Win+")] {
            if on {
                f.write_str(name)?;
            }
        }
        f.write_str(match self.key.as_str() {
            "PAUSE" => "Pause",
            "SCROLLLOCK" => "ScrollLock",
            "INSERT" => "Insert",
            "SPACE" => "Space",
            "BACKSPACE" => "Backspace",
            "TAB" => "Tab",
            "CAPSLOCK" => "CapsLock",
            "HOME" => "Home",
            "END" => "End",
            key => key,
        })
    }
}

impl Hotkey {
    pub fn parse(s: &str) -> Option<Hotkey> {
        let mut h = Hotkey::default();
        for part in s.split('+') {
            let p = part.trim().to_uppercase();
            match p.as_str() {
                "CTRL" | "CONTROL" => h.ctrl = true,
                "SHIFT" => h.shift = true,
                "ALT" | "OPTION" => h.alt = true,
                "WIN" | "CMD" | "SUPER" | "META" => h.meta = true,
                _ if !h.key.is_empty() => return None,
                "BREAK" => h.key = "PAUSE".into(),
                _ => {
                    let single = p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric();
                    let function = p.strip_prefix('F').and_then(|n| n.parse().ok()).is_some_and(|n: u8| (1..=24).contains(&n));
                    if !single && !function && !NAMED.contains(&p.as_str()) {
                        return None;
                    }
                    h.key = p;
                }
            }
        }
        (!h.key.is_empty()).then_some(h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        let h = Hotkey::parse("ctrl + Alt+z").unwrap();
        assert!(h.ctrl && h.alt && !h.shift && h.key == "Z");
        assert_eq!(h.to_string(), "Ctrl+Alt+Z");
        assert_eq!(Hotkey::parse(&Hotkey::parse("shift+pause").unwrap().to_string()).unwrap().key, "PAUSE");
        assert_eq!(Hotkey::parse("Break").unwrap().key, "PAUSE");
        for bad in ["", "Ctrl", "Ctrl+Ы", "A+B", "F99", "Foo"] {
            assert!(Hotkey::parse(bad).is_none(), "{bad}");
        }
    }
}
