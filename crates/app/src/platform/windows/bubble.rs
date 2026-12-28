//! A small window over other programs: how the selected text reads. It never
//! takes the focus; a click copies the text.

use super::{clipboard, ffi::*, paint::*, window_class};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
};

const CLOSE: usize = 1;
const SHOWN_MS: u32 = 9000;
const DONE_MS: u32 = 900;
const WIDEST: i32 = 460;
const TALLEST: i32 = 260;

struct Bubble {
    window: Handle,
    area: Rect,
    text: String,
    copied: bool,
    look: Look,
}

thread_local! {
    static BUBBLE: RefCell<Option<Bubble>> = const { RefCell::new(None) };
}

pub fn visible() -> bool {
    BUBBLE.with(|b| b.borrow().is_some())
}

pub fn has(p: Point) -> bool {
    BUBBLE.with(|b| b.borrow().as_ref().is_some_and(|b| b.area.has(p)))
}

pub fn hide() {
    // Destroying sends messages, so the state must be free by then.
    if let Some(b) = BUBBLE.with(|b| b.borrow_mut().take()) {
        unsafe { DestroyWindow(b.window) };
    }
}

/// Copy the text and say so.
pub fn click() {
    let Some((window, text)) = BUBBLE.with(|b| b.borrow().as_ref().filter(|b| !b.copied).map(|b| (b.window, b.text.clone())))
    else {
        return;
    };
    clipboard::copy(&text);
    BUBBLE.with(|b| {
        if let Some(b) = b.borrow_mut().as_mut() {
            b.copied = true;
        }
    });
    unsafe {
        InvalidateRect(window, null(), 0);
        SetTimer(window, CLOSE, DONE_MS, null());
    }
}

/// Above the cursor, because menus open below it.
pub fn show(text: String, at: Point) {
    hide();
    let mut m: MonitorInfo = unsafe { std::mem::zeroed() };
    m.size = std::mem::size_of::<MonitorInfo>() as u32;
    let window = unsafe {
        GetMonitorInfoW(MonitorFromPoint(at, 2), &mut m);
        let module = GetModuleHandleW(null());
        let class = window_class("RaskladkaBubble");
        let c = WndClass {
            style: 0,
            proc_: on_message,
            extra: [0; 2],
            instance: module,
            icon: null_mut(),
            cursor: LoadCursorW(null_mut(), 32649),
            background: null_mut(),
            menu: null(),
            name: class.as_ptr(),
        };
        RegisterClassW(&c); // fails harmlessly after the first time
        const NO_ACTIVATE_TOOL_TOPMOST: u32 = 0x0800_0000 | 0x80 | 0x8;
        const POPUP: u32 = 0x8000_0000;
        let title = wide(&text);
        // Created on the right monitor to get its scale.
        CreateWindowExW(
            NO_ACTIVATE_TOOL_TOPMOST,
            class.as_ptr(),
            title.as_ptr(),
            POPUP,
            at.x,
            at.y,
            1,
            1,
            null_mut(),
            null_mut(),
            module,
            null(),
        )
    };
    if window.is_null() {
        return;
    }
    let look = Look::new(unsafe { GetDpiForWindow(window) });
    let (w, h) = measure(&text, look.body, look.px(WIDEST));
    let (hint, _) = measure(HINT, look.small, look.px(WIDEST));
    let w = w.max(hint) + look.px(32);
    let h = h.min(look.px(TALLEST)) + look.px(12 + 6 + 18 + 10);
    let work = m.work;
    let gap = look.px(14);
    let x = at.x.min(work.right - w).max(work.left);
    let mut y = at.y - gap - h;
    let mut x = x;
    if y < work.top {
        // No room above: to the left of the cursor, else to the right of a menu.
        y = work.top;
        x = if at.x - gap - w >= work.left { at.x - gap - w } else { (at.x + look.px(340)).min(work.right - w) };
    }
    let area = Rect::new(x, y, w, h);
    dress(window, look.theme.dark, true);
    BUBBLE.with(|b| *b.borrow_mut() = Some(Bubble { window, area, text, copied: false, look }));
    unsafe {
        const TOPMOST: Handle = -1isize as Handle;
        const NO_ACTIVATE_SHOW: u32 = 0x10 | 0x40;
        SetWindowPos(window, TOPMOST, x, y, w, h, NO_ACTIVATE_SHOW);
        SetTimer(window, CLOSE, SHOWN_MS, null());
    }
}

const HINT: &str = "Щёлкните, чтобы скопировать";

unsafe extern "system" fn on_message(h: Handle, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        // WM_PAINT
        0x0F => {
            let mut p: PaintStruct = std::mem::zeroed();
            let dc = BeginPaint(h, &mut p);
            BUBBLE.with(|b| {
                if let Some(b) = b.borrow().as_ref() {
                    let (l, t) = (&b.look, b.look.theme);
                    let area = Rect::new(0, 0, b.area.w(), b.area.h());
                    let c = Canvas::new(dc, area, t.card);
                    c.round(area, l.px(8), Some(t.card), Some((t.line, l.dpi as f32 / 96.0)));
                    let (x, width) = (l.px(16), area.w() - l.px(32));
                    let bottom = area.h() - l.px(10 + 18);
                    c.text(&b.text, l.body, t.text, Rect::new(x, l.px(12), width, bottom - l.px(6 + 12)), WRAP | ELLIPSIS);
                    let (hint, color) = if b.copied { ("Скопировано", t.accent) } else { (HINT, t.dim) };
                    c.text(hint, l.small, color, Rect::new(x, bottom, width, l.px(18)), SINGLE | VCENTER);
                }
            });
            EndPaint(h, &p);
            0
        }
        0x14 => 1,
        // WM_MOUSEACTIVATE: stay in the background
        0x21 => 3,
        // Left button, when the mouse hook is not there to catch it
        0x201 => {
            click();
            0
        }
        // WM_TIMER
        0x113 => {
            hide();
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
