//! Local files: settings (`config.ini` or `profiles/NAME.ini`), `memory.tsv`.
//! Profiles are complete sets of settings; words and memory are shared.

use crate::config::{self, Config};
use raskladka_core::Memory;
use std::{env, fs, io, io::Write, path::PathBuf, time::SystemTime};

pub fn dir() -> PathBuf {
    if let Some(d) = env::var_os("RASKLADKA_DIR") {
        return d.into();
    }
    let var = |n: &str| env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    base.unwrap_or_else(env::temp_dir).join("raskladka")
}

/// The profile kept in `config.ini`.
pub const MAIN_PROFILE: &str = "Основной";

fn profile_path(name: &str) -> PathBuf {
    if name == MAIN_PROFILE {
        dir().join("config.ini")
    } else {
        dir().join("profiles").join(format!("{name}.ini"))
    }
}

fn chosen_path() -> PathBuf {
    dir().join("profile.txt")
}

/// The profile in use.
pub fn profile() -> String {
    let name = fs::read_to_string(chosen_path()).unwrap_or_default().trim().to_string();
    if check_name(&name).is_ok() && profile_path(&name).exists() {
        name
    } else {
        MAIN_PROFILE.into()
    }
}

/// All profiles, the main one first.
pub fn profiles() -> Vec<String> {
    let files = fs::read_dir(dir().join("profiles")).into_iter().flatten().flatten();
    let mut names: Vec<String> = files
        .filter_map(|f| f.file_name().to_str()?.strip_suffix(".ini").map(str::to_string))
        .filter(|n| check_name(n).is_ok() && n != MAIN_PROFILE)
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.insert(0, MAIN_PROFILE.into());
    names
}

/// The name becomes a file name, also on Windows.
fn check_name(name: &str) -> Result<(), String> {
    let device = ["con", "prn", "aux", "nul"].contains(&name.to_lowercase().as_str());
    let bad = |c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c);
    let fits = (1..=40).contains(&name.chars().count());
    if !fits || device || name.trim() != name || name.starts_with('.') || name.ends_with('.') || name.contains(bad) {
        return Err(format!("имя профиля «{name}» не подходит: до 40 знаков, без \\ / : * ? \" < > |"));
    }
    Ok(())
}

pub fn use_profile(name: &str) -> Result<(), String> {
    let all = profiles();
    let name = all.iter().find(|p| p.to_lowercase() == name.to_lowercase()).ok_or(format!("нет профиля «{name}»"))?;
    write_private(&chosen_path(), name).map_err(|e| e.to_string())
}

/// A new profile starts as a copy of the current one and is chosen at once.
pub fn new_profile(name: &str) -> Result<(), String> {
    let name = name.trim();
    check_name(name)?;
    if profiles().iter().any(|p| p.to_lowercase() == name.to_lowercase()) {
        return Err(format!("профиль «{name}» уже есть"));
    }
    let text = ensure_config().and_then(fs::read_to_string).map_err(|e| e.to_string())?;
    write_private(&profile_path(name), &text).map_err(|e| e.to_string())?;
    use_profile(name)
}

pub fn delete_profile(name: &str) -> Result<(), String> {
    if name == MAIN_PROFILE {
        return Err("основной профиль удалить нельзя".into());
    }
    if !profiles().iter().any(|p| p == name) {
        return Err(format!("нет профиля «{name}»"));
    }
    if profile() == name {
        use_profile(MAIN_PROFILE)?;
    }
    fs::remove_file(profile_path(name)).map_err(|e| e.to_string())
}

/// Settings of the profile in use.
pub fn config_path() -> PathBuf {
    profile_path(&profile())
}

pub fn memory_path() -> PathBuf {
    dir().join("memory.tsv")
}

pub fn load_config() -> Config {
    Config::with_defaults(&fs::read_to_string(config_path()).unwrap_or_default())
}

/// Create a short starter file unless there is one.
pub fn ensure_config() -> io::Result<PathBuf> {
    let path = config_path();
    if !path.exists() {
        write_private(
            &path,
            "# Здесь только ваши изменения. Все настройки с пояснениями: raskladka config defaults\n\n\
             [general]\n# auto = off\n\n[ignore]\n# words = слово, word\n\n[apps]\n# notepad = manual\n",
        )?;
    }
    Ok(path)
}

/// Change one line of `config.ini`.
pub fn set(section: &str, key: &str, value: &str) -> io::Result<()> {
    let path = ensure_config()?;
    let text = fs::read_to_string(&path)?;
    write_private(&path, &config::with_setting(&text, section, key, value))
}

/// Return one setting to its built-in value.
pub fn unset(section: &str, key: &str) -> io::Result<()> {
    let path = ensure_config()?;
    let text = fs::read_to_string(&path)?;
    write_private(&path, &config::without_setting(&text, section, key))
}

/// Changes whenever one of the files the user may edit does.
pub fn stamp() -> [Option<SystemTime>; 4] {
    let time = |p: PathBuf| fs::metadata(p).and_then(|m| m.modified()).ok();
    [time(chosen_path()), time(config_path()), time(crate::words::own_path()), time(crate::words::online_path())]
}

pub fn memory_stamp() -> Option<SystemTime> {
    fs::metadata(memory_path()).and_then(|m| m.modified()).ok()
}

pub fn load_memory() -> Memory {
    Memory::from_text(&fs::read_to_string(memory_path()).unwrap_or_default())
}

pub fn save_memory(m: &Memory) -> io::Result<()> {
    write_private(&memory_path(), &m.to_text())
}

/// Atomic replacement; on Unix only the owner may read the file.
pub fn write_private(path: &PathBuf, text: &str) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap_or(&PathBuf::from(".")))?;
    let tmp = path.with_extension("tmp");
    let mut opt = fs::OpenOptions::new();
    opt.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opt.mode(0o600);
    }
    let mut f = opt.open(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_separate_settings() {
        let d = env::temp_dir().join(format!("raskladka-test-{}", std::process::id()));
        env::set_var("RASKLADKA_DIR", &d);
        set("general", "translit", "off").unwrap();
        assert_eq!(profiles(), [MAIN_PROFILE]);
        new_profile("Игры").unwrap();
        assert_eq!(profile(), "Игры");
        assert!(!load_config().engine.translit);
        let before = stamp();
        set("general", "translit", "on").unwrap();
        use_profile("основной").unwrap();
        assert!(!load_config().engine.translit && stamp() != before);
        assert!(new_profile("игры").is_err() && new_profile("../x").is_err() && new_profile("").is_err());
        use_profile("Игры").unwrap();
        delete_profile("Игры").unwrap();
        assert_eq!((profile().as_str(), profiles().len()), (MAIN_PROFILE, 1));
        assert!(delete_profile(MAIN_PROFILE).is_err() && use_profile("Игры").is_err());
        fs::remove_dir_all(&d).unwrap();
    }
}
