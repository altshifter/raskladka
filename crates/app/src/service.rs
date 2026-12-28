//! Everything the keyboard backends share.

use crate::{
    config::{Action, AppMode, Config},
    storage, words,
};
use raskladka_core::{Edit, Engine, Lang, Memory, Session};
use std::{collections::HashMap, time::SystemTime};

/// A word typed this often in one run is worth remembering (`autolearn`).
const OFTEN: u8 = 4;

/// A key press after the platform has translated it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Char(char),
    /// Space, Enter (`\n`) or Tab.
    Separator(char),
    Backspace,
    /// Arrows, Esc, shortcuts, clicks: the text before the cursor is unknown.
    Moved,
}

pub struct Service {
    pub engine: Engine,
    pub session: Session,
    pub config: Config,
    pub auto: bool,
    pub mode: AppMode,
    /// Unknown words of this run; only the frequent ones ever reach the disk.
    unknown: HashMap<(Lang, String), u8>,
    stamp: [Option<SystemTime>; 4],
    /// `memory.tsv` as we know it: the settings window can clear it.
    memory_stamp: Option<SystemTime>,
}

impl Service {
    pub fn load() -> Service {
        let config = storage::load_config();
        for p in &config.problems {
            eprintln!("config.ini: {p}");
        }
        let memory = if config.learning { storage::load_memory() } else { Memory::default() };
        let mut engine = Engine::new(config.engine.clone(), memory);
        engine.set_words(words::load());
        Service {
            engine,
            session: Session::new(),
            auto: config.auto,
            mode: AppMode::Auto,
            unknown: HashMap::new(),
            stamp: storage::stamp(),
            memory_stamp: storage::memory_stamp(),
            config,
        }
    }

    pub fn reload(&mut self) {
        self.reset();
        let c = storage::load_config();
        if self.memory_stamp != storage::memory_stamp() {
            self.memory_stamp = storage::memory_stamp();
            self.engine.memory = if c.learning { storage::load_memory() } else { Memory::default() };
        }
        self.engine.settings = c.engine.clone();
        self.engine.set_words(words::load());
        self.auto = c.auto;
        self.config = c;
        self.stamp = storage::stamp();
    }

    pub fn reset(&mut self) {
        self.session.reset(&mut self.engine);
        self.save();
    }

    /// The input focus went to another application.
    pub fn enter_app(&mut self, name: &str) {
        self.reset();
        // Files edited by hand or by `raskladka set` apply by themselves.
        if storage::stamp() != self.stamp || storage::memory_stamp() != self.memory_stamp {
            self.reload();
        }
        self.mode = self.config.app_mode(name);
    }

    /// `may_correct` is false when an automatic edit is unsafe right now
    /// (password field, separator that cannot be held back).
    pub fn key(&mut self, key: Key, may_correct: bool) -> Option<Edit> {
        if self.mode == AppMode::Off {
            return None;
        }
        match key {
            Key::Char(c) => self.session.type_char(c, &mut self.engine),
            Key::Backspace => self.session.backspace(&mut self.engine),
            Key::Moved => self.session.reset(&mut self.engine),
            Key::Separator(c) => {
                let auto = self.auto && may_correct && self.mode == AppMode::Auto;
                let edit = self.session.commit(c, &mut self.engine, auto);
                if self.config.autolearn && self.config.learning && auto && edit.is_none() {
                    self.notice();
                }
                self.save();
                return edit;
            }
        }
        None
    }

    /// Change a setting for good.
    pub fn set(&mut self, section: &str, key: &str, value: &str) {
        if let Err(e) = storage::set(section, key, value) {
            eprintln!("cannot save settings: {e}");
        }
        self.reload();
    }

    fn notice(&mut self) {
        let Some(word) = self.session.unknown_word(&self.engine) else { return };
        if self.unknown.len() > 5000 {
            self.unknown.clear();
        }
        let n = self.unknown.entry(word.clone()).or_default();
        *n += 1;
        if *n >= OFTEN {
            self.unknown.remove(&word);
            self.engine.learn_word(word.0, &word.1);
        }
    }

    pub fn action(&mut self, a: Action) -> Option<Edit> {
        if a == Action::ToggleAuto {
            self.auto = !self.auto;
            self.set("general", "auto", if self.auto { "on" } else { "off" });
            return None;
        }
        if self.mode == AppMode::Off {
            return None;
        }
        match a {
            Action::ConvertLast => self.session.convert_last(&self.engine),
            Action::ConvertPhrase => self.session.convert_phrase(&self.engine),
            _ => None,
        }
    }

    pub fn save(&mut self) {
        if self.engine.memory.take_dirty() && self.config.learning {
            // Losing one lesson is better than interrupting typing.
            if let Err(e) = storage::save_memory(&self.engine.memory) {
                eprintln!("cannot save memory: {e}");
            }
            self.memory_stamp = storage::memory_stamp();
        }
    }
}
