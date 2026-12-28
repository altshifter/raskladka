#![windows_subsystem = "windows"]

use raskladka_app::platform;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.iter().map(|s| s.as_str()).collect::<Vec<_>>()[..] {
        ["settings"] => platform::settings(""),
        ["settings", page] => platform::settings(page),
        _ => platform::run(),
    };
    if done.is_err() {
        std::process::exit(1);
    }
}
