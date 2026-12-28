//! Notification area icon and its menu.

use super::ffi::*;
use crate::storage;
use std::ptr::null;

pub const CALLBACK: u32 = 0x8000 + 1;

/// Resource 1 is the normal icon, 2 is for automatic correction being off.
fn icon(on: bool) -> Handle {
    const IMAGE_ICON: u32 = 1;
    unsafe {
        let size = 16 * GetDpiForSystem() as i32 / 96;
        LoadImageW(GetModuleHandleW(null()), if on { 1 } else { 2 }, IMAGE_ICON, size, size, 0)
    }
}

pub struct Tray {
    hwnd: Handle,
    icons: [Handle; 2],
}

impl Tray {
    pub fn new(hwnd: Handle) -> Tray {
        Tray { hwnd, icons: [icon(false), icon(true)] }
    }

    fn send(&self, msg: u32, auto: bool) {
        let mut d: NotifyIcon = unsafe { std::mem::zeroed() };
        d.size = std::mem::size_of::<NotifyIcon>() as u32;
        d.hwnd = self.hwnd;
        d.id = 1;
        d.flags = 1 | 2 | 4;
        d.callback = CALLBACK;
        d.icon = self.icons[auto as usize];
        let state =
            if auto { "исправляет автоматически" } else { "только горячие клавиши" };
        let tip = wide(&format!("Raskladka: {state}\nПрофиль: {}", storage::profile()));
        d.tip[..tip.len()].copy_from_slice(&tip);
        unsafe { Shell_NotifyIconW(msg, &mut d) };
    }

    pub fn show(&self, auto: bool) {
        self.send(0, auto);
    }

    pub fn update(&self, auto: bool) {
        self.send(1, auto);
    }

    pub fn hide(&self) {
        self.send(2, false);
    }
}

/// Value in `config.ini` and text.
pub const MODES: [(&str, &str); 3] =
    [("auto", "Исправлять автоматически"), ("manual", "Только горячие клавиши"), ("off", "Не работать совсем")];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Nothing,
    Toggle,
    Profile(usize),
    Mode(usize),
    /// Open the settings on this page.
    Settings(&'static str),
    Exit,
}

/// What the menu has to show.
pub struct View {
    pub auto: bool,
    /// Hotkey that does the same as the first line.
    pub toggle_key: String,
    pub profiles: Vec<String>,
    pub profile: String,
    /// The program used last; may be empty.
    pub app: String,
    /// Index in [`MODES`].
    pub mode: usize,
}

pub fn cursor() -> Point {
    let mut p = Point::default();
    unsafe { GetCursorPos(&mut p) };
    p
}

pub fn menu(hwnd: Handle, at: Point, view: &View) -> Choice {
    const CHECKED: u32 = 0x8;
    const POPUP: u32 = 0x10;
    const SEPARATOR: u32 = 0x800;
    const RETURN_ID: u32 = 0x100;
    const RIGHT_BUTTON: u32 = 0x2;
    let mut choices = vec![Choice::Nothing];
    unsafe {
        let mut add = |m: Handle, flags: u32, choice: Choice, text: &str| {
            choices.push(choice);
            AppendMenuW(m, flags, choices.len() - 1, wide(text).as_ptr());
        };
        let line = |m: Handle| AppendMenuW(m, SEPARATOR, 0, null());
        let mark = |on: bool| if on { CHECKED } else { 0 };
        let m = CreatePopupMenu();
        // `&` would underline the next letter
        let plain = |s: &str| s.replace('&', "&&");
        let key = if view.toggle_key.is_empty() { String::new() } else { format!("\t{}", view.toggle_key) };
        add(m, mark(view.auto), Choice::Toggle, &format!("Исправлять автоматически{key}"));
        line(m);
        let sub = CreatePopupMenu();
        for (i, name) in view.profiles.iter().enumerate() {
            add(sub, mark(*name == view.profile), Choice::Profile(i), &plain(name));
        }
        line(sub);
        add(sub, 0, Choice::Settings("profiles"), "Создать или удалить…");
        AppendMenuW(m, POPUP, sub as usize, wide(&format!("Профиль: {}", plain(&view.profile))).as_ptr());
        if !view.app.is_empty() {
            let sub = CreatePopupMenu();
            for (i, (_, text)) in MODES.iter().enumerate() {
                add(sub, mark(view.mode == i), Choice::Mode(i), text);
            }
            line(sub);
            add(sub, 0, Choice::Settings("apps"), "Другие программы…");
            AppendMenuW(m, POPUP, sub as usize, wide(&format!("В программе «{}»", plain(&view.app))).as_ptr());
        }
        line(m);
        add(m, 0, Choice::Settings(""), "Настройки…");
        add(m, 0, Choice::Settings("help"), "Справка");
        add(m, 0, Choice::Settings("about"), "О программе");
        line(m);
        add(m, 0, Choice::Exit, "Выход");
        // Required so that the menu closes on a click elsewhere.
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(m, RETURN_ID | RIGHT_BUTTON, at.x, at.y, 0, hwnd, null());
        PostMessageW(hwnd, 0, 0, 0);
        DestroyMenu(m);
        choices[id.max(0) as usize]
    }
}
