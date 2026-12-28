//! macOS backend: a session event tap. Needs the Accessibility permission.
//! While secure input is on (password fields) the system hides the keys.

use crate::{
    config::{Action, AppMode},
    hotkey::Hotkey,
    service::{Key, Service},
};
use raskladka_core::{Edit, Lang};
use std::{
    cell::RefCell,
    ffi::{c_char, c_void},
    ptr::{null, null_mut},
};

type Ref = *mut c_void;
type TapProc = unsafe extern "C" fn(Ref, u32, Ref, *mut c_void) -> Ref;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, f: TapProc, user: *mut c_void) -> Ref;
    fn CGEventTapEnable(tap: Ref, on: bool);
    fn CGEventTapPostEvent(proxy: Ref, event: Ref);
    fn CGEventCreateKeyboardEvent(source: Ref, code: u16, down: bool) -> Ref;
    fn CGEventKeyboardSetUnicodeString(event: Ref, n: usize, s: *const u16);
    fn CGEventKeyboardGetUnicodeString(event: Ref, max: usize, n: *mut usize, s: *mut u16);
    fn CGEventGetIntegerValueField(event: Ref, field: u32) -> i64;
    fn CGEventGetFlags(event: Ref) -> u64;
    fn CGEventSetFlags(event: Ref, flags: u64);
    fn CGRequestPostEventAccess() -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: Ref;
    fn CFMachPortCreateRunLoopSource(alloc: Ref, port: Ref, order: isize) -> Ref;
    fn CFRunLoopGetCurrent() -> Ref;
    fn CFRunLoopAddSource(l: Ref, s: Ref, mode: Ref);
    fn CFRunLoopRun();
    fn CFRelease(r: Ref);
    fn CFArrayGetCount(a: Ref) -> isize;
    fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
    fn CFStringGetCString(s: Ref, buf: *mut c_char, n: isize, encoding: u32) -> u8;
    fn CFBooleanGetValue(b: Ref) -> u8;
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    static kTISPropertyInputSourceLanguages: Ref;
    static kTISPropertyInputSourceIsSelectCapable: Ref;
    static kTISPropertyInputSourceCategory: Ref;
    static kTISCategoryKeyboardInputSource: Ref;
    fn TISCopyCurrentKeyboardInputSource() -> Ref;
    fn TISCreateInputSourceList(filter: Ref, all: u8) -> Ref;
    fn TISGetInputSourceProperty(source: Ref, key: Ref) -> Ref;
    fn TISSelectInputSource(source: Ref) -> i32;
    fn IsSecureEventInputEnabled() -> u8;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
}

extern "C" {
    fn proc_pidpath(pid: i32, buf: *mut c_void, n: u32) -> i32;
}

const KEY_DOWN: u32 = 10;
const TAP_DISABLED: [u32; 2] = [0xFFFF_FFFE, 0xFFFF_FFFF];
const FIELD_KEYCODE: u32 = 9;
const FIELD_TARGET_PID: u32 = 40;
const SHIFT: u64 = 0x2_0000;
const CTRL: u64 = 0x4_0000;
const ALT: u64 = 0x8_0000;
const CMD: u64 = 0x10_0000;
const BACKSPACE: u16 = 51;

struct State {
    service: Service,
    tap: Ref,
    pid: i64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn key_name(code: u16) -> Option<String> {
    const LETTERS: &[(u16, &str)] = &[
        (0, "A"),
        (1, "S"),
        (2, "D"),
        (3, "F"),
        (4, "H"),
        (5, "G"),
        (6, "Z"),
        (7, "X"),
        (8, "C"),
        (9, "V"),
        (11, "B"),
        (12, "Q"),
        (13, "W"),
        (14, "E"),
        (15, "R"),
        (16, "Y"),
        (17, "T"),
        (18, "1"),
        (19, "2"),
        (20, "3"),
        (21, "4"),
        (22, "6"),
        (23, "5"),
        (25, "9"),
        (26, "7"),
        (28, "8"),
        (29, "0"),
        (31, "O"),
        (32, "U"),
        (34, "I"),
        (35, "P"),
        (37, "L"),
        (38, "J"),
        (40, "K"),
        (45, "N"),
        (46, "M"),
        (122, "F1"),
        (120, "F2"),
        (99, "F3"),
        (118, "F4"),
        (96, "F5"),
        (97, "F6"),
        (98, "F7"),
        (100, "F8"),
        (101, "F9"),
        (109, "F10"),
        (103, "F11"),
        (111, "F12"),
        (105, "F13"),
        (107, "F14"),
        // F15 is where a PC keyboard has Pause
        (113, "PAUSE"),
        (49, "SPACE"),
        (BACKSPACE, "BACKSPACE"),
        (48, "TAB"),
        (115, "HOME"),
        (119, "END"),
    ];
    LETTERS.iter().find(|l| l.0 == code).map(|l| l.1.into())
}

unsafe fn source_lang(source: Ref) -> Option<Lang> {
    const UTF8: u32 = 0x0800_0100;
    let list = TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages);
    if list.is_null() || CFArrayGetCount(list) == 0 {
        return None;
    }
    let mut buf = [0 as c_char; 16];
    CFStringGetCString(CFArrayGetValueAtIndex(list, 0), buf.as_mut_ptr(), 16, UTF8);
    match (buf[0] as u8, buf[1] as u8) {
        (b'r', b'u') => Some(Lang::Ru),
        (b'e', b'n') => Some(Lang::En),
        _ => None,
    }
}

unsafe fn current_lang() -> Option<Lang> {
    let s = TISCopyCurrentKeyboardInputSource();
    if s.is_null() {
        return None;
    }
    let l = source_lang(s);
    CFRelease(s);
    l
}

unsafe fn switch_layout(l: Lang) {
    let list = TISCreateInputSourceList(null_mut(), 0);
    if list.is_null() {
        return;
    }
    for i in 0..CFArrayGetCount(list) {
        let s = CFArrayGetValueAtIndex(list, i);
        let can = TISGetInputSourceProperty(s, kTISPropertyInputSourceIsSelectCapable);
        let keyboard = TISGetInputSourceProperty(s, kTISPropertyInputSourceCategory) == kTISCategoryKeyboardInputSource;
        if keyboard && !can.is_null() && CFBooleanGetValue(can) != 0 && source_lang(s) == Some(l) {
            TISSelectInputSource(s);
            break;
        }
    }
    CFRelease(list);
}

/// Events posted through the proxy go before the one being handled and are
/// not shown to this tap again.
unsafe fn apply(proxy: Ref, edit: &Edit) {
    let post = |code: u16, text: Option<&[u16]>| {
        for down in [true, false] {
            let e = CGEventCreateKeyboardEvent(null_mut(), code, down);
            if e.is_null() {
                return;
            }
            CGEventSetFlags(e, 0);
            if let Some(t) = text {
                CGEventKeyboardSetUnicodeString(e, t.len(), t.as_ptr());
            }
            CGEventTapPostEvent(proxy, e);
            CFRelease(e);
        }
    };
    for _ in 0..edit.erase {
        post(BACKSPACE, None);
    }
    let mut buf = [0u16; 2];
    for c in edit.insert.chars() {
        post(0, Some(c.encode_utf16(&mut buf)));
    }
    if let Some(l) = edit.layout {
        switch_layout(l);
    }
}

impl State {
    /// Returns true when the application must not see this key.
    unsafe fn on_key(&mut self, proxy: Ref, event: Ref) -> bool {
        if IsSecureEventInputEnabled() != 0 {
            self.service.reset();
            return false;
        }
        let pid = CGEventGetIntegerValueField(event, FIELD_TARGET_PID);
        if pid != self.pid {
            self.pid = pid;
            let mut buf = [0u8; 4096];
            let n = proc_pidpath(pid as i32, buf.as_mut_ptr().cast(), buf.len() as u32).max(0) as usize;
            self.service.enter_app(&String::from_utf8_lossy(&buf[..n]));
        }
        let code = CGEventGetIntegerValueField(event, FIELD_KEYCODE) as u16;
        let flags = CGEventGetFlags(event);
        if let Some(key) = key_name(code) {
            let h =
                Hotkey { ctrl: flags & CTRL != 0, shift: flags & SHIFT != 0, alt: flags & ALT != 0, meta: flags & CMD != 0, key };
            match self.service.config.action(&h) {
                None | Some(Action::ConvertSelection | Action::PeekSelection) => {}
                Some(a) => {
                    if self.service.mode == AppMode::Off && a != Action::ToggleAuto {
                        return false;
                    }
                    if let Some(e) = self.service.action(a) {
                        apply(proxy, &e);
                    }
                    return true;
                }
            }
        }
        let key = if flags & (CTRL | CMD) != 0 {
            Key::Moved
        } else {
            match code {
                BACKSPACE if flags & ALT == 0 => Key::Backspace,
                49 => Key::Separator(' '),
                36 | 76 => Key::Separator('\n'),
                48 => Key::Separator('\t'),
                _ => {
                    let (mut n, mut buf) = (0usize, [0u16; 8]);
                    CGEventKeyboardGetUnicodeString(event, 8, &mut n, buf.as_mut_ptr());
                    let c = (n == 1).then(|| char::from_u32(buf[0] as u32)).flatten();
                    // Arrows and function keys use the private area.
                    match c.filter(|c| !c.is_control() && !('\u{e000}'..='\u{f8ff}').contains(c)) {
                        Some(c) if current_lang().is_some() => Key::Char(c),
                        _ => Key::Moved,
                    }
                }
            }
        };
        if let Some(e) = self.service.key(key, true) {
            apply(proxy, &e);
        }
        false
    }
}

unsafe extern "C" fn on_event(proxy: Ref, kind: u32, event: Ref, _: *mut c_void) -> Ref {
    let hide = STATE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return false };
        let Some(s) = s.as_mut() else { return false };
        if TAP_DISABLED.contains(&kind) {
            CGEventTapEnable(s.tap, true);
            s.service.reset();
            false
        } else if kind == KEY_DOWN {
            s.on_key(proxy, event)
        } else {
            s.service.reset(); // mouse button
            false
        }
    });
    if hide {
        null_mut()
    } else {
        event
    }
}

pub fn run() -> Result<(), String> {
    const SESSION_TAP: u32 = 1;
    // key down; left, right and other mouse button down
    const MASK: u64 = 1 << KEY_DOWN | 1 << 1 | 1 << 3 | 1 << 25;
    unsafe {
        if AXIsProcessTrusted() == 0 {
            CGRequestPostEventAccess();
            return Err("нужно разрешение: Системные настройки → Конфиденциальность и безопасность → \
                        Универсальный доступ. Включите там raskladka и запустите её снова."
                .into());
        }
        let tap = CGEventTapCreate(SESSION_TAP, 0, 0, MASK, on_event, null::<c_void>() as *mut c_void);
        if tap.is_null() {
            return Err("CGEventTapCreate: отказано в доступе".into());
        }
        STATE.with(|s| *s.borrow_mut() = Some(State { service: Service::load(), tap, pid: -1 }));
        let source = CFMachPortCreateRunLoopSource(null_mut(), tap, 0);
        CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopCommonModes);
        CGEventTapEnable(tap, true);
        CFRunLoopRun();
    }
    Ok(())
}
