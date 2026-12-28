//! Windows backend: a low-level keyboard hook holds separators back until the
//! correction is typed, so the target program sees a consistent sequence.

mod apps;
mod bubble;
mod clipboard;
mod ffi;
mod paint;
mod password;
mod settings;
mod tray;

use crate::{
    config::{app_name, Action, AppMode},
    hotkey::Hotkey,
    service::{Key, Service},
    storage,
};
use ffi::*;
use password::{Field, Watcher};
use raskladka_core::{Edit, Lang};
use std::{
    cell::{Cell, RefCell},
    os::windows::process::CommandExt,
    ptr::{null, null_mut},
    sync::mpsc::{channel, Sender},
    time::Instant,
};

/// Marks our own input so that the hook lets it through ("RSKL").
const MARK: usize = 0x5253_4b4c;
const SELECTION: u32 = 0x8000 + 2;
/// A text to show in readable form: `Box<(String, Point)>`; `w` is 1 when the
/// user has asked for it, so that something is shown in any case.
const PEEK: u32 = 0x8000 + 3;
const BUBBLE_CLICK: u32 = 0x8000 + 5;
/// Sent by the settings window after it has changed a file.
const RELOAD: u32 = 0x8000 + 4;
const IDLE_SECONDS: u64 = 60;

const VK_BACK: u32 = 0x08;
const VK_TAB: u32 = 0x09;
const VK_RETURN: u32 = 0x0D;
const VK_PAUSE: u32 = 0x13;
const VK_CAPITAL: u32 = 0x14;
const VK_SPACE: u32 = 0x20;
const VK_CONTROL: u16 = 0x11;
/// Unassigned key: stops Alt and Win from opening menus when released.
const VK_MASK: u16 = 0xE8;
/// Left/right Shift, Ctrl, Alt, Win.
const MODIFIERS: [u16; 8] = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C];

const KEYUP: u32 = 2;
const UNICODE: u32 = 4;
const EXTENDED: u32 = 1;

struct State {
    service: Service,
    window: Handle,
    focus: Handle,
    mouse: Handle,
    /// Keys whose press was hidden from the application.
    hidden: Vec<u32>,
    last_key: Instant,
    password: Watcher,
    tray: tray::Tray,
    selection_busy: bool,
    /// The program the user worked in last, for the tray menu.
    last_app: String,
    /// The settings window has the focus: it must get every key.
    own_window: bool,
    /// Where to ask for the selected text.
    selection: Sender<Point>,
    /// The left button went down on the bubble: hide its release, too.
    swallow_up: bool,
}

/// Separate data folders (`RASKLADKA_DIR`) mean separate copies of the program.
fn window_class(name: &str) -> Vec<u16> {
    match std::env::var_os("RASKLADKA_DIR") {
        Some(d) => wide(&format!("{name}-{}", std::path::Path::new(&d).file_name().unwrap_or_default().to_string_lossy())),
        None => wide(name),
    }
}

/// The hidden window of the running program, if any.
fn service_window() -> Handle {
    unsafe { FindWindowW(window_class("RaskladkaWindow").as_ptr(), null()) }
}

pub fn settings(page: &str) -> Result<(), String> {
    settings::run(page)
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

fn is_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
}

fn event(vk: u16, scan: u16, flags: u32) -> Input {
    Input { kind: 1, key: KeyInput { vk, scan, flags, time: 0, extra: MARK }, pad: [0; 8] }
}

fn press(out: &mut Vec<Input>, vk: u16, scan: u16) {
    out.push(event(vk, scan, 0));
    out.push(event(vk, scan, KEYUP));
}

fn send(events: &[Input]) {
    unsafe { SendInput(events.len() as u32, events.as_ptr(), std::mem::size_of::<Input>() as i32) };
}

/// Lift the modifiers the user holds. Returns them for [`restore`].
fn lift(out: &mut Vec<Input>) -> Vec<u16> {
    let held: Vec<u16> = MODIFIERS.into_iter().filter(|m| is_down(*m)).collect();
    if held.iter().any(|m| *m >= 0xA4 || *m < 0xA0) {
        press(out, VK_MASK, 0);
    }
    out.extend(held.iter().map(|m| event(*m, 0, KEYUP | extended(*m))));
    held
}

fn restore(out: &mut Vec<Input>, held: &[u16]) {
    out.extend(held.iter().map(|m| event(*m, 0, extended(*m))));
    if held.iter().any(|m| *m >= 0xA4 || *m < 0xA0) {
        press(out, VK_MASK, 0);
    }
}

fn extended(vk: u16) -> u32 {
    if matches!(vk, 0xA3 | 0xA5 | 0x5B | 0x5C) {
        EXTENDED
    } else {
        0
    }
}

/// Ctrl+`key` from a thread of its own.
///
/// Outside the hook thread the user's key events may slip in between ours, so
/// wait until the hotkey is released: otherwise a late Ctrl-up turns Ctrl+V
/// into a plain "v".
fn shortcut(key: u8) {
    let start = Instant::now();
    while MODIFIERS.into_iter().any(is_down) && start.elapsed().as_millis() < 1500 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut v = vec![];
    lift(&mut v);
    v.push(event(VK_CONTROL, 0x1D, 0));
    press(&mut v, key as u16, if key == b'C' { 0x2E } else { 0x2F });
    v.push(event(VK_CONTROL, 0x1D, KEYUP));
    send(&v);
}

fn apply(edit: &Edit, target: Handle, separator: Option<(u32, u32)>) {
    let mut v = Vec::with_capacity((edit.erase + edit.insert.len()) * 2 + 8);
    let held = lift(&mut v);
    for _ in 0..edit.erase {
        press(&mut v, VK_BACK as u16, 0x0E);
    }
    for unit in edit.insert.encode_utf16() {
        v.push(event(0, unit, UNICODE));
        v.push(event(0, unit, UNICODE | KEYUP));
    }
    restore(&mut v, &held);
    if let Some((vk, scan)) = separator {
        press(&mut v, vk as u16, scan as u16);
    }
    send(&v);
    if let Some(l) = edit.layout {
        switch_layout(target, l);
    }
}

fn lang_of(hkl: Handle) -> Option<Lang> {
    match hkl as usize & 0x3FF {
        0x19 => Some(Lang::Ru),
        0x09 => Some(Lang::En),
        _ => None,
    }
}

fn switch_layout(target: Handle, l: Lang) {
    const WM_INPUTLANGCHANGEREQUEST: u32 = 0x50;
    let mut list = [null_mut(); 32];
    let n = unsafe { GetKeyboardLayoutList(32, list.as_mut_ptr()) }.max(0) as usize;
    if let Some(hkl) = list[..n].iter().find(|h| lang_of(**h) == Some(l)) {
        unsafe { PostMessageW(target, WM_INPUTLANGCHANGEREQUEST, 0, *hkl as isize) };
    }
}

fn process_name(pid: u32) -> String {
    const QUERY_LIMITED: u32 = 0x1000;
    unsafe {
        let p = OpenProcess(QUERY_LIMITED, 0, pid);
        if p.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(p);
        if ok == 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }
}

fn key_name(vk: u32) -> Option<String> {
    Some(match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        // Ctrl+Pause arrives as Break
        VK_PAUSE | 0x03 => "PAUSE".into(),
        0x91 => "SCROLLLOCK".into(),
        0x2D => "INSERT".into(),
        VK_SPACE => "SPACE".into(),
        VK_BACK => "BACKSPACE".into(),
        VK_TAB => "TAB".into(),
        VK_CAPITAL => "CAPSLOCK".into(),
        0x24 => "HOME".into(),
        0x23 => "END".into(),
        _ => return None,
    })
}

impl State {
    /// Returns true when the application must not see this key.
    fn on_key(&mut self, k: &KbdHook, down: bool) -> bool {
        if !down {
            let hidden = self.hidden.iter().position(|v| *v == k.vk);
            return hidden.map(|i| self.hidden.swap_remove(i)).is_some();
        }
        let modifier = matches!(k.vk, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C);
        if modifier {
            return false;
        }
        let (ctrl, alt, shift) = (is_down(0x11), is_down(0x12), is_down(0x10));
        let win = is_down(0x5B) || is_down(0x5C);

        let top = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(top, &mut pid) };
        let mut gui: GuiThreadInfo = unsafe { std::mem::zeroed() };
        gui.size = std::mem::size_of::<GuiThreadInfo>() as u32;
        let ok = unsafe { GetGUIThreadInfo(thread, &mut gui) } != 0;
        let focus = if ok && !gui.focus.is_null() { gui.focus } else { top };
        if focus != self.focus {
            self.focus = focus;
            let auto = self.service.auto;
            let path = process_name(pid);
            self.own_window = app_name(&path).starts_with("raskladka");
            self.service.enter_app(&path);
            if self.service.auto != auto {
                self.tray.update(self.service.auto);
            }
        }

        if bubble::visible() {
            bubble::hide();
        }
        if self.own_window {
            return false;
        }
        if let Some(key) = key_name(k.vk) {
            let pressed = Hotkey { ctrl, shift, alt, meta: win, key };
            if let Some(action) = self.service.config.action(&pressed) {
                if self.hidden.contains(&k.vk) {
                    return true; // auto-repeat
                }
                if self.service.mode == AppMode::Off && action != Action::ToggleAuto {
                    return false;
                }
                self.hidden.push(k.vk);
                self.on_action(action);
                return true;
            }
        }
        // Auto-repeat of a separator we replaced: from now on the key is seen.
        self.hidden.retain(|v| *v != k.vk);
        if k.vk == VK_CAPITAL {
            return false;
        }
        if self.service.mode == AppMode::Off {
            return false;
        }
        self.last_key = Instant::now();
        if ctrl || alt || win {
            self.forget();
            return false;
        }
        let hkl = unsafe { GetKeyboardLayout(thread) };
        let key = match k.vk {
            VK_BACK => Key::Backspace,
            VK_SPACE => Key::Separator(' '),
            VK_RETURN => Key::Separator('\n'),
            VK_TAB => Key::Separator('\t'),
            _ => match lang_of(hkl).and_then(|_| to_char(k, shift, hkl)) {
                Some(c) => Key::Char(c),
                None => Key::Moved,
            },
        };
        if key == Key::Moved {
            self.forget();
            return false;
        }
        if self.service.session.is_empty() {
            if !matches!(key, Key::Char(_)) {
                return false;
            }
            self.password.check(focus);
            self.sync_mouse(true);
        }
        let field = self.password.field();
        if field == Field::Password {
            self.forget();
            return false;
        }
        let Some(edit) = self.service.key(key, field == Field::Plain) else {
            if self.service.session.is_empty() {
                self.sync_mouse(false);
            }
            return false;
        };
        apply(&edit, focus, Some((k.vk, k.scan)));
        self.hidden.push(k.vk);
        true
    }

    fn on_action(&mut self, action: Action) {
        if action == Action::PeekSelection {
            if !self.selection_busy {
                self.selection_busy = true;
                let mut mask = vec![];
                press(&mut mask, VK_MASK, 0);
                send(&mask);
                let window = self.window as usize;
                std::thread::spawn(move || {
                    match clipboard::peek_selection() {
                        Some(text) => peek(window as Handle, text, tray::cursor(), true),
                        None => unsafe {
                            MessageBeep(0);
                        },
                    }
                    unsafe { PostMessageW(window as Handle, SELECTION, 1, 0) };
                });
            }
            return;
        }
        if action == Action::ConvertSelection {
            if !self.selection_busy {
                self.selection_busy = true;
                // Releasing Alt alone would open the window menu.
                let mut mask = vec![];
                press(&mut mask, VK_MASK, 0);
                send(&mask);
                self.forget();
                let window = self.window as usize;
                std::thread::spawn(move || {
                    let done = clipboard::convert_selection(|text| {
                        // The engine belongs to the hook thread.
                        let (tx, rx) = channel::<String>();
                        let job = Box::into_raw(Box::new((text, tx)));
                        unsafe { PostMessageW(window as Handle, SELECTION, 0, job as isize) };
                        rx.recv().ok()
                    });
                    if !done {
                        unsafe { MessageBeep(0) };
                    }
                    unsafe { PostMessageW(window as Handle, SELECTION, 1, 0) };
                });
            }
            return;
        }
        if self.password.field() == Field::Password && action != Action::ToggleAuto {
            return;
        }
        if let Some(edit) = self.service.action(action) {
            apply(&edit, self.focus, None);
        }
        if action == Action::ToggleAuto {
            self.tray.update(self.service.auto);
        }
    }

    fn view(&self) -> tray::View {
        let c = &self.service.config;
        tray::View {
            auto: self.service.auto,
            toggle_key: c.hotkeys.iter().find(|h| h.0 == Action::ToggleAuto).map_or(String::new(), |h| h.1.to_string()),
            profiles: storage::profiles(),
            profile: storage::profile(),
            app: self.last_app.clone(),
            mode: c.app_mode(&self.last_app) as usize,
        }
    }

    /// The files have changed.
    fn reload(&mut self) {
        self.service.reload();
        // Look up the mode of the application again at the next key.
        self.focus = null_mut();
        self.tray.update(self.service.auto);
        self.sync_mouse(false);
    }

    fn change(&mut self, section: &str, key: &str, value: &str) {
        self.service.set(section, key, value);
        self.reload();
    }

    fn forget(&mut self) {
        self.service.reset();
        self.sync_mouse(false);
    }

    fn may_peek(&self) -> bool {
        let c = &self.service.config;
        c.app_mode(&self.last_app) != AppMode::Off
    }

    /// Clicks move the cursor, and the right one may ask for a reading. The
    /// mouse is watched only while one of these matters.
    fn sync_mouse(&mut self, typing: bool) {
        const WH_MOUSE_LL: i32 = 14;
        let peek = self.service.config.peek && self.may_peek();
        let need = typing || peek || !self.service.session.is_empty() || bubble::visible();
        unsafe {
            if need && self.mouse.is_null() {
                self.mouse = SetWindowsHookExW(WH_MOUSE_LL, on_mouse, GetModuleHandleW(null()), 0);
            } else if !need && !self.mouse.is_null() {
                UnhookWindowsHookEx(self.mouse);
                self.mouse = null_mut();
            }
        }
    }

    /// Returns true when the click was for the bubble.
    fn on_click(&mut self, message: usize, at: Point) -> bool {
        const LEFT: usize = 0x201;
        const RIGHT: usize = 0x204;
        if message == LEFT && bubble::has(at) {
            self.swallow_up = true;
            unsafe { PostMessageW(self.window, BUBBLE_CLICK, 0, 0) };
            return true;
        }
        bubble::hide();
        self.forget();
        if message == RIGHT && self.service.config.peek && self.may_peek() {
            let _ = self.selection.send(at);
        }
        false
    }
}

/// Hand a text over to the hook thread, where the engine lives.
fn peek(window: Handle, text: String, at: Point, asked: bool) {
    let job = Box::into_raw(Box::new((text, at)));
    unsafe { PostMessageW(window, PEEK, asked as usize, job as isize) };
}

fn to_char(k: &KbdHook, shift: bool, hkl: Handle) -> Option<char> {
    const KEEP_STATE: u32 = 1 << 2;
    let mut state = [0u8; 256];
    if shift {
        state[0x10] = 0x80;
    }
    unsafe {
        if GetKeyState(VK_CAPITAL as i32) & 1 != 0 {
            state[VK_CAPITAL as usize] = 1;
        }
        state[0x90] = (GetKeyState(0x90) & 1) as u8;
        let mut buf = [0u16; 8];
        let n = ToUnicodeEx(k.vk, k.scan, state.as_ptr(), buf.as_mut_ptr(), 8, KEEP_STATE, hkl);
        if n != 1 {
            return None;
        }
        char::from_u32(buf[0] as u32).filter(|c| !c.is_control())
    }
}

unsafe extern "system" fn on_keyboard(code: i32, w: usize, l: isize) -> isize {
    const WM_KEYDOWN: usize = 0x100;
    const WM_SYSKEYDOWN: usize = 0x104;
    if code == 0 {
        let k = &*(l as *const KbdHook);
        let down = w == WM_KEYDOWN || w == WM_SYSKEYDOWN;
        if k.extra != MARK && with(|s| s.on_key(k, down)) == Some(true) {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}

unsafe extern "system" fn on_mouse(code: i32, w: usize, l: isize) -> isize {
    // Movements come by the hundred: let them through at once.
    if code == 0 && w != 0x200 {
        let at = (*(l as *const MouseHook)).at;
        let hide = match w {
            // left, right and middle button down
            0x201 | 0x204 | 0x207 => with(|s| s.on_click(w, at)),
            0x202 => with(|s| std::mem::take(&mut s.swallow_up)),
            _ => None,
        };
        if hide == Some(true) {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}

/// A control got the focus, possibly the same one again: its text may be new.
unsafe extern "system" fn on_focus(_: Handle, _: u32, _: Handle, object: i32, child: i32, _: u32, _: u32) {
    const OBJID_CLIENT: i32 = -4;
    // Items inside a control, such as search suggestions, have a child id.
    if object == OBJID_CLIENT && child == 0 {
        with(|s| {
            if !s.service.session.is_empty() {
                s.forget();
            }
        });
    }
}

/// The settings window is a separate process.
fn open_settings(page: &str) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = std::process::Command::new(exe);
    c.arg("settings");
    if !page.is_empty() {
        c.arg(page);
    }
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if let Ok(child) = c.creation_flags(CREATE_NO_WINDOW).spawn() {
        unsafe { AllowSetForegroundWindow(child.id()) };
    }
}

unsafe fn on_choice(window: Handle, choice: tray::Choice, view: &tray::View) {
    match choice {
        tray::Choice::Toggle => {
            with(|s| s.change("general", "auto", if view.auto { "off" } else { "on" }));
        }
        tray::Choice::Mode(i) => {
            with(|s| s.change("apps", &view.app, tray::MODES[i].0));
        }
        tray::Choice::Profile(i) => {
            if storage::use_profile(&view.profiles[i]).is_ok() {
                with(|s| s.reload());
            }
        }
        tray::Choice::Settings(page) => open_settings(page),
        tray::Choice::Exit => {
            DestroyWindow(window);
        }
        tray::Choice::Nothing => {}
    }
}

/// Remembers the program in front, except the taskbar and ourselves.
unsafe extern "system" fn on_foreground(_: Handle, _: u32, window: Handle, _: i32, _: i32, _: u32, _: u32) {
    const SHELL: [&str; 6] =
        ["explorer", "shellexperiencehost", "startmenuexperiencehost", "searchhost", "raskladka", "raskladka-tray"];
    let mut pid = 0;
    GetWindowThreadProcessId(window, &mut pid);
    let name = app_name(&process_name(pid));
    if !name.is_empty() && !SHELL.contains(&name.as_str()) {
        with(|s| {
            s.last_app = name;
            s.sync_mouse(false);
        });
    }
}

/// The context menu has done its work once the reading is copied.
unsafe fn close_menu() {
    const IN_MENU: u32 = 0x4 | 0x10;
    const VK_ESCAPE: u16 = 0x1B;
    let mut gui: GuiThreadInfo = std::mem::zeroed();
    gui.size = std::mem::size_of::<GuiThreadInfo>() as u32;
    let thread = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
    if GetGUIThreadInfo(thread, &mut gui) != 0 && gui.flags & IN_MENU != 0 {
        let mut v = vec![];
        press(&mut v, VK_ESCAPE, 1);
        send(&v);
    }
}

unsafe extern "system" fn on_message(h: Handle, msg: u32, w: usize, l: isize) -> isize {
    const WM_DESTROY: u32 = 0x02;
    const WM_CLOSE: u32 = 0x10;
    const WM_TIMER: u32 = 0x113;
    const WM_CLIPBOARDUPDATE: u32 = 0x31D;
    const LEFT_UP: u32 = 0x202;
    const RIGHT_UP: u32 = 0x205;
    match msg {
        WM_TIMER => {
            with(|s| {
                if !s.service.session.is_empty() && s.last_key.elapsed().as_secs() >= IDLE_SECONDS {
                    s.forget();
                }
            });
        }
        SELECTION if w == 0 => {
            let (text, reply) = *Box::from_raw(l as *mut (String, Sender<String>));
            if let Some(new) = with(|s| s.service.engine.force_text(&text)) {
                let _ = reply.send(new);
            }
        }
        SELECTION => {
            with(|s| s.selection_busy = false);
        }
        tray::CALLBACK if l as u32 & 0xFFFF == LEFT_UP => open_settings(""),
        tray::CALLBACK if l as u32 & 0xFFFF == RIGHT_UP => {
            let at = tray::cursor();
            if let Some(view) = with(|s| s.view()) {
                on_choice(h, tray::menu(h, at, &view), &view);
            }
        }
        RELOAD => {
            with(|s| s.reload());
        }
        PEEK => {
            let (text, at) = *Box::from_raw(l as *mut (String, Point));
            let read = with(|s| {
                let e = &mut s.service.engine;
                e.peek(&text).or_else(|| (w == 1).then(|| e.force_text(&text)))
            });
            if let Some(read) = read.flatten() {
                bubble::show(read.trim().to_string(), at);
                with(|s| s.sync_mouse(false));
            }
        }
        BUBBLE_CLICK => {
            bubble::click();
            close_menu();
        }
        WM_CLIPBOARDUPDATE => {
            let watch = with(|s| s.service.config.peek_copied && !s.selection_busy && !s.own_window && s.may_peek());
            if watch == Some(true) {
                let window = h as usize;
                // The clipboard may be busy, and the hook must not wait.
                std::thread::spawn(move || {
                    if let Some(text) = clipboard::copied() {
                        peek(window as Handle, text, tray::cursor(), false);
                    }
                });
            }
        }
        WM_CLOSE => {
            DestroyWindow(h);
        }
        WM_DESTROY => {
            with(|s| {
                s.forget();
                s.tray.hide();
            });
            PostQuitMessage(0);
        }
        // Explorer was restarted: its icons are gone.
        _ if msg == TASKBAR_CREATED.get() && msg != 0 => {
            with(|s| s.tray.show(s.service.auto));
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}

pub fn run() -> Result<(), String> {
    const ERROR_ALREADY_EXISTS: u32 = 183;
    const WH_KEYBOARD_LL: i32 = 13;
    unsafe {
        CreateMutexW(null(), 0, window_class("Local\\raskladka-running").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Err("программа уже запущена".into());
        }
        let module = GetModuleHandleW(null());
        let class = window_class("RaskladkaWindow");
        let c = WndClass {
            style: 0,
            proc_: on_message,
            extra: [0; 2],
            instance: module,
            icon: null_mut(),
            cursor: null_mut(),
            background: null_mut(),
            menu: null(),
            name: class.as_ptr(),
        };
        RegisterClassW(&c);
        let window = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), module, null());
        if window.is_null() {
            return Err(format!("CreateWindowEx: ошибка {}", GetLastError()));
        }
        let tray = tray::Tray::new(window);
        let first_time = !storage::config_path().exists() && storage::ensure_config().is_ok();
        let service = Service::load();
        tray.show(service.auto);
        let shared = window as usize;
        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                service,
                window,
                focus: null_mut(),
                mouse: null_mut(),
                hidden: vec![],
                last_key: Instant::now(),
                password: Watcher::start(),
                tray,
                selection_busy: false,
                last_app: String::new(),
                own_window: false,
                selection: password::selection_reader(move |text, at| peek(shared as Handle, text, at, false)),
                swallow_up: false,
            })
        });
        TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, on_keyboard, module, 0);
        if hook.is_null() {
            DestroyWindow(window);
            return Err(format!("SetWindowsHookEx: ошибка {}", GetLastError()));
        }
        const EVENT_OBJECT_FOCUS: u32 = 0x8005;
        let focus = SetWinEventHook(EVENT_OBJECT_FOCUS, EVENT_OBJECT_FOCUS, null_mut(), on_focus, 0, 0, 0);
        const EVENT_SYSTEM_FOREGROUND: u32 = 3;
        let front = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), on_foreground, 0, 0, 0);
        on_foreground(null_mut(), 0, GetForegroundWindow(), 0, 0, 0, 0);
        AddClipboardFormatListener(window);
        SetTimer(window, 1, 15_000, null());
        with(|s| s.sync_mouse(false));
        if first_time {
            open_settings("");
        }
        let mut m: Msg = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        UnhookWinEvent(front);
        UnhookWinEvent(focus);
        UnhookWindowsHookEx(hook);
    }
    Ok(())
}
