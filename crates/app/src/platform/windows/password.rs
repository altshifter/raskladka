//! Questions to UI Automation. Is the focused element a password field? The
//! call may take milliseconds, so it lives in its own thread; until the answer
//! arrives nothing is corrected automatically.

use super::ffi::*;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicU64, Ordering::SeqCst},
        mpsc::{channel, Sender},
    },
};

const PENDING: u64 = 0;
const NO: u64 = 1;
const YES: u64 = 2;

/// `question number * 4 + answer`
static ANSWER: AtomicU64 = AtomicU64::new(NO);

pub struct Watcher {
    ask: Sender<u64>,
    question: u64,
}

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum Field {
    Unknown,
    Plain,
    Password,
}

impl Watcher {
    pub fn start() -> Watcher {
        let (ask, questions) = channel::<u64>();
        std::thread::spawn(move || {
            let automation = unsafe { Automation::new() };
            while let Ok(mut q) = questions.recv() {
                while let Ok(newer) = questions.try_recv() {
                    q = newer;
                }
                // Without UI Automation only the classic check remains.
                let yes = automation.as_ref().and_then(|a| unsafe { a.focused_is_password() }).unwrap_or(false);
                let answer = q * 4 + if yes { YES } else { NO };
                let _ = ANSWER.compare_exchange(q * 4 + PENDING, answer, SeqCst, SeqCst);
            }
        });
        Watcher { ask, question: 0 }
    }

    /// Call when typing starts in a possibly different field.
    pub fn check(&mut self, focus: Handle) {
        self.question += 1;
        if is_classic_password(focus) {
            ANSWER.store(self.question * 4 + YES, SeqCst);
            return;
        }
        ANSWER.store(self.question * 4 + PENDING, SeqCst);
        let _ = self.ask.send(self.question);
    }

    pub fn field(&self) -> Field {
        match ANSWER.load(SeqCst) % 4 {
            YES => Field::Password,
            NO => Field::Plain,
            _ => Field::Unknown,
        }
    }
}

fn is_classic_password(h: Handle) -> bool {
    const GWL_STYLE: i32 = -16;
    const ES_PASSWORD: i32 = 0x20;
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), 64) }.max(0) as usize;
    let class = String::from_utf16_lossy(&buf[..n]).to_lowercase();
    // "Edit", "RichEdit20W", "WindowsForms10.EDIT.app.0..."
    class.contains("edit") && unsafe { GetWindowLongW(h, GWL_STYLE) } & ES_PASSWORD != 0
}

/// Reads the selected text of the focused control without touching the
/// clipboard. Answers through `reply`; silent where nothing can be read.
pub fn selection_reader(reply: impl Fn(String, Point) + Send + 'static) -> Sender<Point> {
    let (ask, questions) = channel::<Point>();
    std::thread::spawn(move || {
        let automation = unsafe { Automation::new() };
        while let (Some(a), Ok(mut at)) = (&automation, questions.recv()) {
            while let Ok(newer) = questions.try_recv() {
                at = newer;
            }
            if let Some(text) = unsafe { a.selected_text(at) } {
                reply(text, at);
            }
        }
    });
    ask
}

/// Minimal COM client: only the vtable slots needed here.
struct Automation(*mut c_void);

unsafe fn slot(object: *mut c_void, index: usize) -> *const c_void {
    *(*(object as *const *const *const c_void)).add(index)
}

impl Automation {
    unsafe fn new() -> Option<Automation> {
        const CLASS: Guid = Guid(0xff48dba4, 0x60ef, 0x4201, [0xaa, 0x87, 0x54, 0x10, 0x3e, 0xef, 0x59, 0x4e]);
        const IID: Guid = Guid(0x30cbe57d, 0xd9d0, 0x452a, [0xab, 0x13, 0x7a, 0xc5, 0xac, 0x48, 0x25, 0xee]);
        CoInitializeEx(null(), 0);
        let mut out = null_mut();
        let hr = CoCreateInstance(&CLASS, null(), 1, &IID, &mut out);
        (hr >= 0 && !out.is_null()).then_some(Automation(out))
    }

    unsafe fn selected_text(&self, at: Point) -> Option<String> {
        const ELEMENT_FROM_POINT: usize = 7;
        const GET_FOCUSED_ELEMENT: usize = 8;
        type GetFocused = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
        type FromPoint = unsafe extern "system" fn(*mut c_void, Point, *mut *mut c_void) -> i32;
        let get: GetFocused = std::mem::transmute(slot(self.0, GET_FOCUSED_ELEMENT));
        let from: FromPoint = std::mem::transmute(slot(self.0, ELEMENT_FROM_POINT));
        // Take them now, while the context menu has not got the focus.
        let sources: Vec<Source> = [
            focused_control().map(Source::Edit),
            Com::get(|p| get(self.0, p)).map(Source::Element),
            Com::get(|p| from(self.0, at, p)).map(Source::Element),
        ]
        .into_iter()
        .flatten()
        .collect();
        let wait = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
        // Browsers prepare the answer only after the first question.
        for _ in 0..5 {
            if let Some((source, text)) = sources.iter().find_map(|s| s.read().map(|t| (s, t))) {
                // A click elsewhere clears the selection: then it was not meant.
                wait(120);
                return (source.read().as_ref() == Some(&text)).then_some(text);
            }
            wait(200);
        }
        None
    }

    unsafe fn focused_is_password(&self) -> Option<bool> {
        const GET_FOCUSED_ELEMENT: usize = 8;
        const IS_PASSWORD: i32 = 30019;
        type GetFocused = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
        let get: GetFocused = std::mem::transmute(slot(self.0, GET_FOCUSED_ELEMENT));
        property(Com::get(|p| get(self.0, p))?.0, IS_PASSWORD)
    }
}

/// Where a selection can be read.
enum Source {
    /// A classic input field: often it has no text pattern.
    Edit(Handle),
    Element(Com),
}

impl Source {
    unsafe fn read(&self) -> Option<String> {
        match self {
            Source::Edit(h) => edit_selection(*h),
            Source::Element(e) => e.selected_text(),
        }
        .filter(|t| !t.trim().is_empty())
    }
}

unsafe fn focused_control() -> Option<Handle> {
    let mut gui: GuiThreadInfo = std::mem::zeroed();
    gui.size = std::mem::size_of::<GuiThreadInfo>() as u32;
    let thread = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
    (GetGUIThreadInfo(thread, &mut gui) != 0 && !gui.focus.is_null()).then_some(gui.focus)
}

unsafe fn edit_selection(h: Handle) -> Option<String> {
    const WM_GETTEXT: u32 = 0x0D;
    const EM_GETSEL: u32 = 0xB0;
    const EM_GETPASSWORDCHAR: u32 = 0xD2;
    const ABORT_IF_HUNG: u32 = 2;
    const LONGEST: usize = 0x1_0000;
    let mut name = [0u16; 128];
    let n = GetClassNameW(h, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
    let name = String::from_utf16_lossy(&name[..n]).to_lowercase();
    if name != "edit" && !name.contains(".edit.") {
        return None;
    }
    let ask = |msg, w: usize, l: isize| {
        let mut out = 0usize;
        (SendMessageTimeoutW(h, msg, w, l, ABORT_IF_HUNG, 100, &mut out) != 0).then_some(out)
    };
    if ask(EM_GETPASSWORDCHAR, 0, 0)? != 0 {
        return None;
    }
    // Two 16-bit positions; in a longer text the answer does not fit.
    let positions = ask(EM_GETSEL, 0, 0)?;
    let (start, end) = (positions & 0xFFFF, positions >> 16 & 0xFFFF);
    if start >= end || end - start > 2000 {
        return None;
    }
    let mut text = vec![0u16; LONGEST];
    let n = ask(WM_GETTEXT, LONGEST, text.as_mut_ptr() as isize)?.min(LONGEST);
    text[..n].get(start..end).map(String::from_utf16_lossy)
}

/// Owned COM object.
struct Com(*mut c_void);

impl Com {
    fn get(f: impl FnOnce(*mut *mut c_void) -> i32) -> Option<Com> {
        let mut p = null_mut();
        // Lazily: dropping a wrapper around null would release null.
        (f(&mut p) >= 0 && !p.is_null()).then(|| Com(p))
    }

    /// Of an element that supports the text pattern.
    unsafe fn selected_text(&self) -> Option<String> {
        const GET_PATTERN_AS: usize = 14;
        const GET_SELECTION: usize = 5;
        const LENGTH: usize = 3;
        const GET_ELEMENT: usize = 4;
        const GET_TEXT: usize = 12;
        const TEXT_PATTERN: i32 = 10014;
        const IS_PASSWORD: i32 = 30019;
        const LONGEST: i32 = 2000;
        const IID: Guid = Guid(0x32eba289, 0x3583, 0x42c9, [0x9c, 0x59, 0x3b, 0x6d, 0x9a, 0x1e, 0x9b, 0x6a]);
        type Get = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
        type PatternAs = unsafe extern "system" fn(*mut c_void, i32, *const Guid, *mut *mut c_void) -> i32;
        type Count = unsafe extern "system" fn(*mut c_void, *mut i32) -> i32;
        type At = unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> i32;
        type Text = unsafe extern "system" fn(*mut c_void, i32, *mut *mut u16) -> i32;

        if property(self.0, IS_PASSWORD) == Some(true) {
            return None;
        }
        let f: PatternAs = std::mem::transmute(slot(self.0, GET_PATTERN_AS));
        let pattern = Com::get(|p| f(self.0, TEXT_PATTERN, &IID, p))?;
        let f: Get = std::mem::transmute(slot(pattern.0, GET_SELECTION));
        let ranges = Com::get(|p| f(pattern.0, p))?;
        let f: Count = std::mem::transmute(slot(ranges.0, LENGTH));
        let mut n = 0;
        if f(ranges.0, &mut n) < 0 || n < 1 {
            return None;
        }
        let f: At = std::mem::transmute(slot(ranges.0, GET_ELEMENT));
        let range = Com::get(|p| f(ranges.0, 0, p))?;
        let f: Text = std::mem::transmute(slot(range.0, GET_TEXT));
        let mut s = null_mut();
        if f(range.0, LONGEST, &mut s) < 0 || s.is_null() {
            return None;
        }
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, SysStringLen(s) as usize));
        SysFreeString(s);
        Some(out)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;
        unsafe {
            let release: Release = std::mem::transmute(slot(self.0, 2));
            release(self.0);
        }
    }
}

/// A yes-or-no property of an element.
unsafe fn property(element: *mut c_void, id: i32) -> Option<bool> {
    const GET_CURRENT_PROPERTY: usize = 10;
    const VT_BOOL: u16 = 11;
    type GetProperty = unsafe extern "system" fn(*mut c_void, i32, *mut Variant) -> i32;
    let mut v = Variant { vt: 0, reserved: [0; 3], value: [0; 2] };
    let get: GetProperty = std::mem::transmute(slot(element, GET_CURRENT_PROPERTY));
    (get(element, id, &mut v) >= 0 && v.vt == VT_BOOL).then_some(v.value[0] as u16 != 0)
}
