//! Colours, fonts and smooth shapes shared by our own windows.

use super::ffi::*;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};

pub const SINGLE: u32 = 0x20 | 0x800; // one line, `&` is not special
pub const VCENTER: u32 = 0x4;
pub const CENTER: u32 = 0x1;
pub const RIGHT: u32 = 0x2;
pub const WRAP: u32 = 0x10 | 0x800;
pub const ELLIPSIS: u32 = 0x8000;
const CALC: u32 = 0x400;

/// Colours are 0xRRGGBB.
#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub back: u32,
    pub card: u32,
    pub hover: u32,
    pub field: u32,
    pub line: u32,
    pub text: u32,
    pub dim: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub off: u32,
    pub bad: u32,
}

const LIGHT: Theme = Theme {
    dark: false,
    back: 0xF5F6F8,
    card: 0xFFFFFF,
    hover: 0xEEF1F6,
    field: 0xFFFFFF,
    line: 0xD8DCE3,
    text: 0x1B1D21,
    dim: 0x5C626D,
    accent: 0x2563EB,
    on_accent: 0xFFFFFF,
    off: 0x8B919C,
    bad: 0xB42318,
};
const DARK: Theme = Theme {
    dark: true,
    back: 0x1C1D20,
    card: 0x27292D,
    hover: 0x31343A,
    field: 0x18191B,
    line: 0x3C4047,
    text: 0xF1F2F4,
    dim: 0xA9AFBA,
    accent: 0x5B95FF,
    on_accent: 0x0B1220,
    off: 0x7D838E,
    bad: 0xFF8A80,
};

const CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;

pub fn system_theme() -> Theme {
    let (mut light, mut n) = (1u32, 4u32);
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    const DWORD: u32 = 0x10;
    unsafe {
        let out = &mut light as *mut u32 as *mut c_void;
        RegGetValueW(CURRENT_USER, key.as_ptr(), wide("AppsUseLightTheme").as_ptr(), DWORD, null_mut(), out, &mut n);
    }
    if light == 0 {
        DARK
    } else {
        LIGHT
    }
}

/// 0xRRGGBB to the COLORREF of GDI.
pub fn gdi(c: u32) -> u32 {
    (c & 0xFF) << 16 | c & 0xFF00 | c >> 16
}

pub struct Look {
    pub theme: Theme,
    pub dpi: u32,
    pub body: Handle,
    pub bold: Handle,
    pub small: Handle,
    pub title: Handle,
    pub back: Handle,
    pub card: Handle,
    pub field: Handle,
}

impl Look {
    pub fn new(dpi: u32) -> Look {
        start_gdiplus();
        let theme = system_theme();
        let font = |size: i32, weight: i32| unsafe {
            const CLEARTYPE: u32 = 5;
            let h = -(size * dpi as i32 / 96);
            CreateFontW(h, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, CLEARTYPE, 0, wide("Segoe UI").as_ptr())
        };
        let brush = |c| unsafe { CreateSolidBrush(gdi(c)) };
        Look {
            theme,
            dpi,
            body: font(15, 400),
            bold: font(15, 600),
            small: font(13, 400),
            title: font(26, 600),
            back: brush(theme.back),
            card: brush(theme.card),
            field: brush(theme.field),
        }
    }

    /// Size at 96 dpi to pixels.
    pub fn px(&self, n: i32) -> i32 {
        n * self.dpi as i32 / 96
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        for o in [self.body, self.bold, self.small, self.title, self.back, self.card, self.field] {
            unsafe { DeleteObject(o) };
        }
    }
}

fn start_gdiplus() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let mut token = 0;
        GdiplusStartup(&mut token, &GdiplusInput { version: 1, debug: null(), no_thread: 0, no_codecs: 0 }, null_mut());
    });
}

/// Off-screen drawing surface, copied to the window when dropped.
pub struct Canvas {
    target: Handle,
    pub dc: Handle,
    bitmap: Handle,
    old: Handle,
    graphics: Handle,
    pub area: Rect,
}

impl Canvas {
    pub fn new(target: Handle, area: Rect, back: u32) -> Canvas {
        unsafe {
            let dc = CreateCompatibleDC(target);
            let bitmap = CreateCompatibleBitmap(target, area.w(), area.h());
            let old = SelectObject(dc, bitmap);
            let brush = CreateSolidBrush(gdi(back));
            FillRect(dc, &Rect::new(0, 0, area.w(), area.h()), brush);
            DeleteObject(brush);
            SetBkMode(dc, 1);
            let mut graphics = null_mut();
            GdipCreateFromHDC(dc, &mut graphics);
            const ANTIALIAS: i32 = 4;
            GdipSetSmoothingMode(graphics, ANTIALIAS);
            GdipSetPixelOffsetMode(graphics, ANTIALIAS);
            Canvas { target, dc, bitmap, old, graphics, area }
        }
    }

    pub fn round(&self, r: Rect, radius: i32, fill: Option<u32>, line: Option<(u32, f32)>) {
        let inset = line.map_or(0.0, |l| l.1 / 2.0);
        let (x, y) = (r.left as f32 + inset, r.top as f32 + inset);
        let (w, h) = (r.w() as f32 - 2.0 * inset, r.h() as f32 - 2.0 * inset);
        let d = (radius as f32 * 2.0).min(w).min(h);
        unsafe {
            let mut path = null_mut();
            GdipCreatePath(0, &mut path);
            GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
            GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
            GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
            GdipClosePathFigure(path);
            if let Some(c) = fill {
                let mut b = null_mut();
                GdipCreateSolidFill(0xFF00_0000 | c, &mut b);
                GdipFillPath(self.graphics, b, path);
                GdipDeleteBrush(b);
            }
            if let Some((c, width)) = line {
                let mut p = null_mut();
                GdipCreatePen1(0xFF00_0000 | c, width, 2, &mut p);
                GdipDrawPath(self.graphics, p, path);
                GdipDeletePen(p);
            }
            GdipDeletePath(path);
        }
    }

    pub fn fill(&self, r: Rect, c: u32) {
        unsafe {
            let brush = CreateSolidBrush(gdi(c));
            FillRect(self.dc, &r, brush);
            DeleteObject(brush);
        }
    }

    pub fn dot(&self, x: i32, y: i32, size: i32, c: u32) {
        unsafe {
            let mut b = null_mut();
            GdipCreateSolidFill(0xFF00_0000 | c, &mut b);
            GdipFillEllipse(self.graphics, b, x as f32, y as f32, size as f32, size as f32);
            GdipDeleteBrush(b);
        }
    }

    pub fn text(&self, s: &str, font: Handle, color: u32, mut r: Rect, flags: u32) {
        let s = wide(s);
        unsafe {
            let old = SelectObject(self.dc, font);
            SetTextColor(self.dc, gdi(color));
            DrawTextW(self.dc, s.as_ptr(), -1, &mut r, flags);
            SelectObject(self.dc, old);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        const COPY: u32 = 0x00CC_0020;
        let a = self.area;
        unsafe {
            GdipDeleteGraphics(self.graphics);
            BitBlt(self.target, a.left, a.top, a.w(), a.h(), self.dc, 0, 0, COPY);
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// Width and height of wrapped text no wider than `width`.
pub fn measure(s: &str, font: Handle, width: i32) -> (i32, i32) {
    let s = wide(s);
    let mut r = Rect::new(0, 0, width, 0);
    unsafe {
        let dc = GetDC(null_mut());
        let old = SelectObject(dc, font);
        DrawTextW(dc, s.as_ptr(), -1, &mut r, WRAP | CALC);
        SelectObject(dc, old);
        ReleaseDC(null_mut(), dc);
    }
    (r.w(), r.h())
}

/// Dark or light title bar and rounded corners.
pub fn dress(window: Handle, dark: bool, round: bool) {
    const DARK_MODE: u32 = 20;
    const CORNERS: u32 = 33;
    let on = dark as i32;
    let corner = 2i32;
    unsafe {
        DwmSetWindowAttribute(window, DARK_MODE, &on as *const i32 as *const c_void, 4);
        if round {
            DwmSetWindowAttribute(window, CORNERS, &corner as *const i32 as *const c_void, 4);
        }
    }
}

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

pub fn autostart() -> bool {
    const ANY: u32 = 0xFFFF;
    let (key, name) = (wide(RUN), wide("Raskladka"));
    unsafe { RegGetValueW(CURRENT_USER, key.as_ptr(), name.as_ptr(), ANY, null_mut(), null_mut(), null_mut()) == 0 }
}

pub fn set_autostart(on: bool) -> bool {
    let (key, name) = (wide(RUN), wide("Raskladka"));
    unsafe {
        if !on {
            return RegDeleteKeyValueW(CURRENT_USER, key.as_ptr(), name.as_ptr()) == 0;
        }
        let Ok(exe) = std::env::current_exe() else { return false };
        let tray = exe.with_file_name("raskladka-tray.exe");
        let command = if tray.exists() { format!("\"{}\"", tray.display()) } else { format!("\"{}\" run", exe.display()) };
        let v = wide(&command);
        RegSetKeyValueW(CURRENT_USER, key.as_ptr(), name.as_ptr(), 1, v.as_ptr() as *const c_void, v.len() as u32 * 2) == 0
    }
}
