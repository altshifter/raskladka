//! X11 backend. Xlib is loaded at run time, so the program also starts (for
//! `raskladka fix`) on systems without it.
//!
//! XRecord only observes: a separator reaches the application before we see
//! it, therefore corrections erase it and type it again, and nothing is
//! corrected automatically on Enter.

use crate::{
    config::{Action, AppMode},
    hotkey::Hotkey,
    service::{Key, Service},
};
use raskladka_core::{Edit, Lang};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    ffi::{c_char, c_int, c_uint, c_ulong, c_void, CStr, CString},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};

type Display = *mut c_void;

#[link(name = "dl")]
extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
}

#[repr(C)]
struct Intercept {
    id_base: c_ulong,
    server_time: c_ulong,
    client_seq: c_ulong,
    category: c_int,
    client_swapped: c_int,
    data: *const u8,
    data_len: c_ulong,
}

#[repr(C)]
struct ClassHint {
    name: *mut c_char,
    class: *mut c_char,
}

type RecordProc = unsafe extern "C" fn(*mut c_char, *mut Intercept);
type ErrorProc = unsafe extern "C" fn(Display, *mut c_void) -> c_int;

macro_rules! library {
    ($name:ident, $file:literal, $($f:ident: fn($($a:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct $name { $($f: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
        impl $name {
            fn load() -> Result<$name, String> {
                const RTLD_NOW: c_int = 2;
                let lib = unsafe { dlopen(CString::new($file).unwrap().as_ptr(), RTLD_NOW) };
                if lib.is_null() {
                    return Err(format!("не найдена библиотека {}", $file));
                }
                Ok($name { $($f: {
                    let p = unsafe { dlsym(lib, CString::new(stringify!($f)).unwrap().as_ptr()) };
                    if p.is_null() {
                        return Err(format!("в {} нет функции {}", $file, stringify!($f)));
                    }
                    // The declared signature is the documented one.
                    #[allow(clippy::missing_transmute_annotations)]
                    unsafe { std::mem::transmute(p) }
                },)* })
            }
        }
    };
}

library!(X11, "libX11.so.6",
    XOpenDisplay: fn(*const c_char) -> Display;
    XDefaultRootWindow: fn(Display) -> c_ulong;
    XSync: fn(Display, c_int) -> c_int;
    XFree: fn(*mut c_void) -> c_int;
    XSetErrorHandler: fn(ErrorProc) -> *mut c_void;
    XGetInputFocus: fn(Display, *mut c_ulong, *mut c_int) -> c_int;
    XQueryTree: fn(Display, c_ulong, *mut c_ulong, *mut c_ulong, *mut *mut c_ulong, *mut c_uint) -> c_int;
    XGetClassHint: fn(Display, c_ulong, *mut ClassHint) -> c_int;
    XQueryKeymap: fn(Display, *mut u8) -> c_int;
    XGrabKey: fn(Display, c_int, c_uint, c_ulong, c_int, c_int, c_int) -> c_int;
    XUngrabKeyboard: fn(Display, c_ulong) -> c_int;
    XPending: fn(Display) -> c_int;
    XNextEvent: fn(Display, *mut c_ulong) -> c_int;
    XRefreshKeyboardMapping: fn(*mut c_ulong) -> c_int;
    XkbKeycodeToKeysym: fn(Display, u8, c_int, c_int) -> c_ulong;
    XkbGetState: fn(Display, c_uint, *mut u8) -> c_int;
    XkbLockGroup: fn(Display, c_uint, c_uint) -> c_int;
);

library!(Xtst, "libXtst.so.6",
    XTestFakeKeyEvent: fn(Display, c_uint, c_int, c_ulong) -> c_int;
    XRecordQueryVersion: fn(Display, *mut c_int, *mut c_int) -> c_int;
    XRecordAllocRange: fn() -> *mut u8;
    XRecordCreateContext: fn(Display, c_int, *mut c_ulong, c_int, *mut *mut u8, c_int) -> c_ulong;
    XRecordEnableContext: fn(Display, c_ulong, RecordProc, *mut c_char) -> c_int;
    XRecordFreeData: fn(*mut Intercept);
);

const CORE_KEYBOARD: c_uint = 0x100;
const KEY_PRESS: u8 = 2;
const BUTTON_PRESS: u8 = 4;
const SHIFT: u16 = 1;
const LOCK: u16 = 2;
const CONTROL: u16 = 4;
const ALT: u16 = 8;
const NUM: u16 = 16;
const SUPER: u16 = 64;

const XK_BACKSPACE: c_ulong = 0xff08;
const XK_SHIFT_L: c_ulong = 0xffe1;

/// Cyrillic keysyms 0x6c0..=0x6ff follow KOI8-R.
const KOI8: &str = "юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ";

fn keysym_char(sym: c_ulong) -> Option<char> {
    match sym {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(sym as u32),
        0x6a3 => Some('ё'),
        0x6b3 => Some('Ё'),
        0x6b0 => Some('№'),
        0x6c0..=0x6ff => KOI8.chars().nth(sym as usize - 0x6c0),
        0x0100_0100..=0x0110_ffff => char::from_u32(sym as u32 - 0x0100_0000),
        _ => None,
    }
}

struct State {
    x: X11,
    t: Xtst,
    display: Display,
    service: Service,
    focus: c_ulong,
    /// Our own events that XRecord is going to report.
    expected: VecDeque<(u8, u8)>,
    injected_at: Instant,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

impl State {
    fn sym(&self, code: u8, group: u8, level: c_int) -> c_ulong {
        unsafe { (self.x.XkbKeycodeToKeysym)(self.display, code, group as c_int, level) }
    }

    fn find(&self, sym: c_ulong) -> Option<u8> {
        (8..=255).find(|c| self.sym(*c, 0, 0) == sym)
    }

    /// (current group, Caps Lock is on)
    fn layout(&self) -> (u8, bool) {
        let mut s = [0u8; 64];
        unsafe { (self.x.XkbGetState)(self.display, CORE_KEYBOARD, s.as_mut_ptr()) };
        (s[0], s[9] & LOCK as u8 != 0)
    }

    fn group_lang(&self, group: u8) -> Option<Lang> {
        // The letters on the home row tell the language.
        let has = |c: char| (8..=255).any(|k| keysym_char(self.sym(k, group, 0)) == Some(c));
        if has('ф') && has('ы') && has('ъ') {
            Some(Lang::Ru)
        } else if has('q') && has('z') {
            Some(Lang::En)
        } else {
            None
        }
    }

    fn fake(&mut self, code: u8, down: bool) {
        self.expected.push_back((if down { KEY_PRESS } else { KEY_PRESS + 1 }, code));
        unsafe { (self.t.XTestFakeKeyEvent)(self.display, code as c_uint, down as c_int, 0) };
    }

    fn tap(&mut self, code: u8) {
        self.fake(code, true);
        self.fake(code, false);
    }

    /// Every key that is down now, modifiers and typed keys apart.
    fn held(&self) -> (Vec<u8>, Vec<u8>) {
        let mut map = [0u8; 32];
        unsafe { (self.x.XQueryKeymap)(self.display, map.as_mut_ptr()) };
        (8..=255u8)
            .filter(|c| map[*c as usize / 8] & (1 << (c % 8)) != 0)
            // Shift, Ctrl, Meta, Alt, Super, but not Caps Lock
            .partition(|c| matches!(self.sym(*c, 0, 0), 0xffe1..=0xffe4 | 0xffe7..=0xffec))
    }

    fn apply(&mut self, edit: &Edit) {
        let (group, caps) = self.layout();
        let groups: Vec<u8> = (0..4).filter(|g| self.sym(38, *g, 0) != 0).collect();
        let mut keys: HashMap<(u8, char), (u8, bool)> = HashMap::new();
        for &g in &groups {
            for level in [1, 0] {
                for code in 8..=255u8 {
                    if let Some(c) = keysym_char(self.sym(code, g, level)) {
                        keys.insert((g, c), (code, level == 1));
                    }
                }
            }
        }
        let (Some(back), Some(shift)) = (self.find(XK_BACKSPACE), self.find(XK_SHIFT_L)) else { return };
        // Check first: never erase what cannot be typed again.
        let mut plan = vec![];
        let mut now = group;
        for c in edit.insert.chars() {
            let Some(g) = [now].iter().chain(&groups).find(|g| keys.contains_key(&(**g, c))).copied() else {
                eprintln!("в раскладках нет символа {c:?}: добавьте русскую и английскую раскладки");
                return;
            };
            let (code, upper) = keys[&(g, c)];
            plan.push((g, code, upper != (caps && c.is_alphabetic())));
            now = g;
        }
        let (held, typed) = self.held();
        // The server ignores a press of a key that is still down: the very
        // space that got us here, or the next letter of a fast typist.
        for m in held.iter().chain(&typed) {
            self.fake(*m, false);
        }
        for _ in 0..edit.erase {
            self.tap(back);
        }
        now = group;
        for (g, code, upper) in plan {
            if g != now {
                self.lock_group(g);
                now = g;
            }
            if upper {
                self.fake(shift, true);
            }
            self.tap(code);
            if upper {
                self.fake(shift, false);
            }
        }
        let wanted = edit.layout.and_then(|l| groups.iter().copied().find(|g| self.group_lang(*g) == Some(l)));
        let wanted = wanted.unwrap_or(group);
        if wanted != now {
            self.lock_group(wanted);
        }
        for m in held {
            self.fake(m, true);
        }
        unsafe { (self.x.XSync)(self.display, 0) };
        self.injected_at = Instant::now();
    }

    fn lock_group(&self, g: u8) {
        unsafe { (self.x.XkbLockGroup)(self.display, CORE_KEYBOARD, g as c_uint) };
    }

    /// Class of the focused window, looked up through its parents.
    fn check_focus(&mut self) {
        let (mut w, mut revert) = (0, 0);
        unsafe { (self.x.XGetInputFocus)(self.display, &mut w, &mut revert) };
        if w == self.focus {
            return;
        }
        self.focus = w;
        let mut class = String::new();
        while w > 1 && class.is_empty() {
            unsafe {
                let mut hint = ClassHint { name: null_mut(), class: null_mut() };
                if (self.x.XGetClassHint)(self.display, w, &mut hint) != 0 {
                    if !hint.class.is_null() {
                        class = CStr::from_ptr(hint.class).to_string_lossy().into_owned();
                        (self.x.XFree)(hint.class.cast());
                    }
                    if !hint.name.is_null() {
                        (self.x.XFree)(hint.name.cast());
                    }
                }
                let (mut root, mut parent, mut children, mut n) = (0, 0, null_mut(), 0);
                if (self.x.XQueryTree)(self.display, w, &mut root, &mut parent, &mut children, &mut n) == 0 {
                    break;
                }
                if !children.is_null() {
                    (self.x.XFree)(children.cast());
                }
                w = parent;
            }
        }
        self.service.enter_app(&class);
    }

    fn drain(&mut self) {
        const MAPPING_NOTIFY: c_int = 34;
        let mut ev = [0 as c_ulong; 24]; // XEvent
        unsafe {
            while (self.x.XPending)(self.display) > 0 {
                (self.x.XNextEvent)(self.display, ev.as_mut_ptr());
                if ev[0] as c_int == MAPPING_NOTIFY {
                    (self.x.XRefreshKeyboardMapping)(ev.as_mut_ptr());
                }
            }
        }
    }

    fn on_event(&mut self, kind: u8, code: u8, state: u16) {
        // The server may drop some of our events, so skip to the match, and
        // do not wait for the missing ones forever.
        if self.injected_at.elapsed() > Duration::from_millis(500) {
            self.expected.clear();
        }
        if let Some(i) = self.expected.iter().position(|e| *e == (kind, code)) {
            self.expected.drain(..=i);
            return;
        }
        if kind == BUTTON_PRESS {
            // 4..7 are the wheel
            if code < 4 {
                self.service.reset();
            }
            return;
        }
        if kind != KEY_PRESS {
            return;
        }
        self.drain();
        let base = self.sym(code, 0, 0);
        if matches!(base, 0xffe1..=0xffee | 0xfe01..=0xfe0f | 0xff7f) {
            return; // modifiers and layout switches
        }
        self.check_focus();
        let pressed = |key: String| Hotkey {
            ctrl: state & CONTROL != 0,
            shift: state & SHIFT != 0,
            alt: state & ALT != 0,
            meta: state & SUPER != 0,
            key,
        };
        if let Some(a) = key_name(base).and_then(|k| self.service.config.action(&pressed(k))) {
            // The grab has done its work; typed keys must reach the window.
            unsafe { (self.x.XUngrabKeyboard)(self.display, 0) };
            if matches!(a, Action::ConvertSelection | Action::PeekSelection) {
                return;
            }
            if let Some(e) = self.service.action(a) {
                self.apply(&e);
            }
            if a == Action::ToggleAuto {
                eprintln!("автозамена {}", if self.service.auto { "включена" } else { "выключена" });
            }
            return;
        }
        if self.service.mode == AppMode::Off {
            return;
        }
        let group = (state >> 13 & 3) as u8;
        let shift = state & SHIFT != 0;
        let key = match base {
            _ if state & (CONTROL | ALT | SUPER) != 0 => Key::Moved,
            XK_BACKSPACE => Key::Backspace,
            0x20 => Key::Separator(' '),
            0xff0d | 0xff8d => Key::Separator('\n'),
            0xff09 => Key::Separator('\t'),
            _ => {
                let lower = keysym_char(self.sym(code, group, 0));
                let caps = state & LOCK != 0 && lower.is_some_and(char::is_alphabetic);
                match keysym_char(self.sym(code, group, (shift != caps) as c_int)) {
                    Some(c) if self.group_lang(group).is_some() => Key::Char(c),
                    _ => Key::Moved,
                }
            }
        };
        let space = key == Key::Separator(' ');
        if let Some(mut e) = self.service.key(key, space) {
            // The space is already in the text.
            e.erase += 1;
            e.insert.push(' ');
            self.apply(&e);
        }
    }

    fn grab_hotkeys(&self) {
        let root = unsafe { (self.x.XDefaultRootWindow)(self.display) };
        for (_, h) in
            self.service.config.hotkeys.iter().filter(|h| !matches!(h.0, Action::ConvertSelection | Action::PeekSelection))
        {
            let Some(code) = (8..=255u8).find(|c| key_name(self.sym(*c, 0, 0)).as_deref() == Some(&h.key)) else { continue };
            let mods = [(h.ctrl, CONTROL), (h.shift, SHIFT), (h.alt, ALT), (h.meta, SUPER)];
            let mods: u16 = mods.iter().filter(|m| m.0).map(|m| m.1).sum();
            for extra in [0, LOCK, NUM, LOCK | NUM] {
                unsafe { (self.x.XGrabKey)(self.display, code as c_int, (mods | extra) as c_uint, root, 1, 1, 1) };
            }
        }
        unsafe { (self.x.XSync)(self.display, 0) };
    }
}

fn key_name(sym: c_ulong) -> Option<String> {
    Some(match sym {
        0x61..=0x7a => ((sym as u8 - 0x20) as char).to_string(),
        0x30..=0x39 => (sym as u8 as char).to_string(),
        0xffbe..=0xffd5 => format!("F{}", sym - 0xffbd),
        0xff13 | 0xff6b => "PAUSE".into(),
        0xff14 => "SCROLLLOCK".into(),
        0xff63 => "INSERT".into(),
        0x20 => "SPACE".into(),
        XK_BACKSPACE => "BACKSPACE".into(),
        0xff09 => "TAB".into(),
        0xffe5 => "CAPSLOCK".into(),
        0xff50 => "HOME".into(),
        0xff57 => "END".into(),
        _ => return None,
    })
}

unsafe extern "C" fn on_record(_: *mut c_char, data: *mut Intercept) {
    let d = &*data;
    if d.category == 0 && d.data_len >= 8 && !d.data.is_null() {
        // Wire format of a core input event.
        let e = std::slice::from_raw_parts(d.data, 32);
        let state = u16::from_ne_bytes([e[28], e[29]]);
        STATE.with(|s| {
            if let Some(s) = s.borrow_mut().as_mut() {
                s.on_event(e[0] & 0x7f, e[1], state);
            }
        });
    }
    STATE.with(|s| {
        if let Some(s) = s.borrow().as_ref() {
            (s.t.XRecordFreeData)(data);
        }
    });
}

/// Windows disappear while we look at them; that is not an error.
unsafe extern "C" fn on_error(_: Display, _: *mut c_void) -> c_int {
    0
}

pub fn run() -> Result<(), String> {
    if std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland") {
        eprintln!("Wayland не даёт программам следить за клавишами: работать будут только окна XWayland.");
    }
    let (x, t) = (X11::load()?, Xtst::load()?);
    unsafe {
        let (display, record) = ((x.XOpenDisplay)(null()), (x.XOpenDisplay)(null()));
        if display.is_null() || record.is_null() {
            return Err("нет доступа к X-серверу (переменная DISPLAY)".into());
        }
        (x.XSetErrorHandler)(on_error);
        let (mut major, mut minor) = (0, 0);
        if (t.XRecordQueryVersion)(display, &mut major, &mut minor) == 0 {
            return Err("X-сервер без расширения RECORD".into());
        }
        const ALL_CLIENTS: c_ulong = 3;
        const DEVICE_EVENTS: usize = 18; // offset in XRecordRange
        let mut range = (t.XRecordAllocRange)();
        *range.add(DEVICE_EVENTS) = KEY_PRESS;
        *range.add(DEVICE_EVENTS + 1) = BUTTON_PRESS;
        let mut clients = ALL_CLIENTS;
        let context = (t.XRecordCreateContext)(display, 0, &mut clients, 1, &mut range, 1);
        (x.XSync)(display, 0);
        if context == 0 {
            return Err("не удалось создать контекст XRecord".into());
        }
        let enable = t.XRecordEnableContext;
        let state =
            State { x, t, display, service: Service::load(), focus: 0, expected: VecDeque::new(), injected_at: Instant::now() };
        let langs: Vec<_> = (0..4).filter_map(|g| state.group_lang(g)).collect();
        if !langs.contains(&Lang::Ru) || !langs.contains(&Lang::En) {
            eprintln!("нужны обе раскладки, например: setxkbmap us,ru -option grp:alt_shift_toggle");
        }
        state.grab_hotkeys();
        STATE.with(|s| *s.borrow_mut() = Some(state));
        // Blocks and calls on_record for every event.
        if enable(record, context, on_record, null_mut()) == 0 {
            return Err("XRecordEnableContext отклонён".into());
        }
    }
    Ok(())
}
