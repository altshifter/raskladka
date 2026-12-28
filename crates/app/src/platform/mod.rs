//! Keyboard backends. Each one provides `run() -> Result<(), String>`.
//! `settings(page)` opens the settings window where there is one.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::run;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::run;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{run, settings};

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn run() -> Result<(), String> {
    Err("this system is not supported yet; `raskladka fix` still works".into())
}

#[cfg(not(windows))]
pub fn settings(_page: &str) -> Result<(), String> {
    Err("окно настроек пока есть только в Windows; здесь команды set, app, profile и файл `raskladka config path`".into())
}
