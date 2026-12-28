//! The part of the Windows API in use, declared by hand.
#![allow(non_snake_case, clippy::upper_case_acronyms)]

use std::ffi::c_void;

pub type Handle = *mut c_void;
pub type HookProc = unsafe extern "system" fn(i32, usize, isize) -> isize;
pub type EventProc = unsafe extern "system" fn(Handle, u32, Handle, i32, i32, u32, u32);
pub type WndProc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;

#[repr(C)]
pub struct KbdHook {
    pub vk: u32,
    pub scan: u32,
    pub flags: u32,
    pub time: u32,
    pub extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KeyInput {
    pub vk: u16,
    pub scan: u16,
    pub flags: u32,
    pub time: u32,
    pub extra: usize,
}

/// INPUT with the keyboard variant; the padding covers the larger mouse one.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Input {
    pub kind: u32,
    pub key: KeyInput,
    pub pad: [u8; 8],
}

#[repr(C)]
pub struct GuiThreadInfo {
    pub size: u32,
    pub flags: u32,
    pub active: Handle,
    pub focus: Handle,
    pub others: [Handle; 4],
    pub caret: [i32; 4],
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
pub struct Msg {
    pub hwnd: Handle,
    pub message: u32,
    pub wparam: usize,
    pub lparam: isize,
    pub time: u32,
    pub pt: Point,
    pub private: u32,
}

#[repr(C)]
pub struct WndClass {
    pub style: u32,
    pub proc_: WndProc,
    pub extra: [i32; 2],
    pub instance: Handle,
    pub icon: Handle,
    pub cursor: Handle,
    pub background: Handle,
    pub menu: *const u16,
    pub name: *const u16,
}

#[repr(C)]
pub struct NotifyIcon {
    pub size: u32,
    pub hwnd: Handle,
    pub id: u32,
    pub flags: u32,
    pub callback: u32,
    pub icon: Handle,
    pub tip: [u16; 128],
    pub state: u32,
    pub state_mask: u32,
    pub info: [u16; 256],
    pub version: u32,
    pub title: [u16; 64],
    pub info_flags: u32,
    pub guid: [u32; 4],
    pub balloon: Handle,
}

#[repr(C)]
pub struct MouseHook {
    pub at: Point,
    pub data: u32,
    pub flags: u32,
    pub time: u32,
    pub extra: usize,
}

#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { left: x, top: y, right: x + w, bottom: y + h }
    }
    pub fn w(&self) -> i32 {
        self.right - self.left
    }
    pub fn h(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn has(&self, p: Point) -> bool {
        (self.left..self.right).contains(&p.x) && (self.top..self.bottom).contains(&p.y)
    }
}

#[repr(C)]
pub struct PaintStruct {
    pub dc: Handle,
    pub erase: i32,
    pub rect: Rect,
    pub rest: [i32; 10],
}

#[repr(C)]
pub struct NotifyHeader {
    pub from: Handle,
    pub id: usize,
    pub code: i32,
}

/// NMCUSTOMDRAW
#[repr(C)]
pub struct CustomDraw {
    pub header: NotifyHeader,
    pub stage: u32,
    pub dc: Handle,
    pub rect: Rect,
    pub item: usize,
    pub state: u32,
    pub data: isize,
}

#[repr(C)]
pub struct DrawItem {
    pub kind: u32,
    pub id: u32,
    pub item: u32,
    pub action: u32,
    pub state: u32,
    pub from: Handle,
    pub dc: Handle,
    pub rect: Rect,
    pub data: usize,
}

#[repr(C)]
pub struct MonitorInfo {
    pub size: u32,
    pub monitor: Rect,
    pub work: Rect,
    pub flags: u32,
}

#[repr(C)]
pub struct FileInfo {
    pub icon: Handle,
    pub index: i32,
    pub attributes: u32,
    pub name: [u16; 260],
    pub kind: [u16; 80],
}

#[repr(C)]
pub struct GdiplusInput {
    pub version: u32,
    pub debug: *const c_void,
    pub no_thread: i32,
    pub no_codecs: i32,
}

#[repr(C)]
pub struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);

/// VARIANT; large enough on both 32- and 64-bit systems.
#[repr(C)]
pub struct Variant {
    pub vt: u16,
    pub reserved: [u16; 3],
    pub value: [usize; 2],
}

#[link(name = "user32")]
extern "system" {
    pub fn SetWindowsHookExW(id: i32, f: HookProc, module: Handle, thread: u32) -> Handle;
    pub fn UnhookWindowsHookEx(h: Handle) -> i32;
    pub fn CallNextHookEx(h: Handle, code: i32, w: usize, l: isize) -> isize;
    pub fn SetWinEventHook(min: u32, max: u32, module: Handle, f: EventProc, pid: u32, thread: u32, flags: u32) -> Handle;
    pub fn UnhookWinEvent(h: Handle) -> i32;
    pub fn GetMessageW(m: *mut Msg, h: Handle, min: u32, max: u32) -> i32;
    pub fn TranslateMessage(m: *const Msg) -> i32;
    pub fn DispatchMessageW(m: *const Msg) -> isize;
    pub fn PostMessageW(h: Handle, msg: u32, w: usize, l: isize) -> i32;
    pub fn PostQuitMessage(code: i32);
    pub fn RegisterClassW(c: *const WndClass) -> u16;
    pub fn RegisterWindowMessageW(s: *const u16) -> u32;
    pub fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *const c_void,
    ) -> Handle;
    pub fn DestroyWindow(h: Handle) -> i32;
    pub fn DefWindowProcW(h: Handle, m: u32, w: usize, l: isize) -> isize;
    pub fn SetTimer(h: Handle, id: usize, ms: u32, f: *const c_void) -> usize;
    pub fn SendInput(n: u32, i: *const Input, size: i32) -> u32;
    pub fn GetAsyncKeyState(vk: i32) -> i16;
    pub fn GetKeyState(vk: i32) -> i16;
    pub fn GetForegroundWindow() -> Handle;
    pub fn SetForegroundWindow(h: Handle) -> i32;
    pub fn GetWindowThreadProcessId(h: Handle, pid: *mut u32) -> u32;
    pub fn GetGUIThreadInfo(thread: u32, i: *mut GuiThreadInfo) -> i32;
    pub fn GetClassNameW(h: Handle, s: *mut u16, n: i32) -> i32;
    pub fn GetWindowLongW(h: Handle, i: i32) -> i32;
    pub fn GetKeyboardLayout(thread: u32) -> Handle;
    pub fn GetKeyboardLayoutList(n: i32, l: *mut Handle) -> i32;
    pub fn ToUnicodeEx(vk: u32, scan: u32, state: *const u8, buf: *mut u16, n: i32, flags: u32, hkl: Handle) -> i32;
    pub fn OpenClipboard(h: Handle) -> i32;
    pub fn CloseClipboard() -> i32;
    pub fn EmptyClipboard() -> i32;
    pub fn GetClipboardData(f: u32) -> Handle;
    pub fn SetClipboardData(f: u32, h: Handle) -> Handle;
    pub fn IsClipboardFormatAvailable(f: u32) -> i32;
    pub fn CountClipboardFormats() -> i32;
    pub fn RegisterClipboardFormatW(s: *const u16) -> u32;
    pub fn GetClipboardSequenceNumber() -> u32;
    pub fn MessageBoxW(h: Handle, text: *const u16, title: *const u16, kind: u32) -> i32;
    pub fn MessageBeep(t: u32) -> i32;
    pub fn CreatePopupMenu() -> Handle;
    pub fn AppendMenuW(m: Handle, flags: u32, id: usize, s: *const u16) -> i32;
    pub fn TrackPopupMenu(m: Handle, flags: u32, x: i32, y: i32, r: i32, h: Handle, rect: *const c_void) -> i32;
    pub fn DestroyMenu(m: Handle) -> i32;
    pub fn GetCursorPos(p: *mut Point) -> i32;
    pub fn FindWindowW(class: *const u16, name: *const u16) -> Handle;
    pub fn SendMessageW(h: Handle, msg: u32, w: usize, l: isize) -> isize;
    pub fn ShowWindow(h: Handle, how: i32) -> i32;
    pub fn SetWindowPos(h: Handle, after: Handle, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    pub fn AdjustWindowRectExForDpi(r: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
    pub fn InvalidateRect(h: Handle, r: *const Rect, erase: i32) -> i32;
    pub fn BeginPaint(h: Handle, p: *mut PaintStruct) -> Handle;
    pub fn EndPaint(h: Handle, p: *const PaintStruct) -> i32;
    pub fn GetDC(h: Handle) -> Handle;
    pub fn ReleaseDC(h: Handle, dc: Handle) -> i32;
    pub fn DrawTextW(dc: Handle, s: *const u16, n: i32, r: *mut Rect, flags: u32) -> i32;
    pub fn FillRect(dc: Handle, r: *const Rect, brush: Handle) -> i32;
    pub fn DrawIconEx(dc: Handle, x: i32, y: i32, i: Handle, w: i32, h: i32, step: u32, brush: Handle, flags: u32) -> i32;
    pub fn DestroyIcon(i: Handle) -> i32;
    pub fn LoadCursorW(m: Handle, id: usize) -> Handle;
    pub fn LoadImageW(m: Handle, id: usize, kind: u32, w: i32, h: i32, flags: u32) -> Handle;
    pub fn GetDlgItem(h: Handle, id: i32) -> Handle;
    pub fn SetFocus(h: Handle) -> Handle;
    pub fn GetFocus() -> Handle;
    pub fn SetWindowTextW(h: Handle, s: *const u16) -> i32;
    pub fn GetWindowTextW(h: Handle, s: *mut u16, n: i32) -> i32;
    pub fn GetWindowTextLengthW(h: Handle) -> i32;
    pub fn IsDialogMessageW(h: Handle, m: *const Msg) -> i32;
    pub fn IsWindowVisible(h: Handle) -> i32;
    pub fn IsIconic(h: Handle) -> i32;
    pub fn GetWindow(h: Handle, what: u32) -> Handle;
    pub fn EnumWindows(f: unsafe extern "system" fn(Handle, isize) -> i32, l: isize) -> i32;
    pub fn GetDpiForWindow(h: Handle) -> u32;
    pub fn GetDpiForSystem() -> u32;
    pub fn SendMessageTimeoutW(h: Handle, m: u32, w: usize, l: isize, flags: u32, ms: u32, out: *mut usize) -> isize;
    pub fn MonitorFromPoint(p: Point, flags: u32) -> Handle;
    pub fn GetMonitorInfoW(m: Handle, i: *mut MonitorInfo) -> i32;
    pub fn AddClipboardFormatListener(h: Handle) -> i32;
    pub fn AllowSetForegroundWindow(pid: u32) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(s: *const u16) -> Handle;
    pub fn GetLastError() -> u32;
    pub fn CreateMutexW(sec: *const c_void, own: i32, name: *const u16) -> Handle;
    pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    pub fn CloseHandle(h: Handle) -> i32;
    pub fn QueryFullProcessImageNameW(p: Handle, flags: u32, s: *mut u16, n: *mut u32) -> i32;
    pub fn GlobalAlloc(flags: u32, n: usize) -> Handle;
    pub fn GlobalLock(h: Handle) -> *mut c_void;
    pub fn GlobalUnlock(h: Handle) -> i32;
    pub fn GlobalSize(h: Handle) -> usize;
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(msg: u32, d: *mut NotifyIcon) -> i32;
    pub fn SHGetFileInfoW(path: *const u16, attributes: u32, i: *mut FileInfo, n: u32, flags: u32) -> usize;
    pub fn ShellExecuteW(h: Handle, op: *const u16, file: *const u16, args: *const u16, dir: *const u16, show: i32) -> Handle;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(dc: Handle) -> Handle;
    pub fn CreateCompatibleBitmap(dc: Handle, w: i32, h: i32) -> Handle;
    pub fn SelectObject(dc: Handle, o: Handle) -> Handle;
    pub fn DeleteObject(o: Handle) -> i32;
    pub fn DeleteDC(dc: Handle) -> i32;
    pub fn BitBlt(to: Handle, x: i32, y: i32, w: i32, h: i32, from: Handle, sx: i32, sy: i32, how: u32) -> i32;
    pub fn CreateSolidBrush(c: u32) -> Handle;
    pub fn SetTextColor(dc: Handle, c: u32) -> u32;
    pub fn SetBkColor(dc: Handle, c: u32) -> u32;
    pub fn SetBkMode(dc: Handle, m: i32) -> i32;
    pub fn CreateFontW(
        h: i32,
        w: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> Handle;
}

#[link(name = "gdiplus")]
extern "system" {
    pub fn GdiplusStartup(token: *mut usize, i: *const GdiplusInput, out: *mut c_void) -> i32;
    pub fn GdipCreateFromHDC(dc: Handle, g: *mut Handle) -> i32;
    pub fn GdipDeleteGraphics(g: Handle) -> i32;
    pub fn GdipSetSmoothingMode(g: Handle, m: i32) -> i32;
    pub fn GdipSetPixelOffsetMode(g: Handle, m: i32) -> i32;
    pub fn GdipCreateSolidFill(argb: u32, b: *mut Handle) -> i32;
    pub fn GdipDeleteBrush(b: Handle) -> i32;
    pub fn GdipCreatePen1(argb: u32, w: f32, unit: i32, p: *mut Handle) -> i32;
    pub fn GdipDeletePen(p: Handle) -> i32;
    pub fn GdipCreatePath(mode: i32, p: *mut Handle) -> i32;
    pub fn GdipDeletePath(p: Handle) -> i32;
    pub fn GdipAddPathArc(p: Handle, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32) -> i32;
    pub fn GdipClosePathFigure(p: Handle) -> i32;
    pub fn GdipFillPath(g: Handle, b: Handle, p: Handle) -> i32;
    pub fn GdipDrawPath(g: Handle, pen: Handle, p: Handle) -> i32;
    pub fn GdipFillEllipse(g: Handle, b: Handle, x: f32, y: f32, w: f32, h: f32) -> i32;
}

#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmSetWindowAttribute(h: Handle, what: u32, v: *const c_void, n: u32) -> i32;
    pub fn DwmGetWindowAttribute(h: Handle, what: u32, v: *mut c_void, n: u32) -> i32;
}

#[link(name = "uxtheme")]
extern "system" {
    pub fn SetWindowTheme(h: Handle, app: *const u16, ids: *const u16) -> i32;
}

#[link(name = "version")]
extern "system" {
    pub fn GetFileVersionInfoSizeW(f: *const u16, zero: *mut u32) -> u32;
    pub fn GetFileVersionInfoW(f: *const u16, zero: u32, n: u32, data: *mut c_void) -> i32;
    pub fn VerQueryValueW(data: *const c_void, what: *const u16, out: *mut *mut c_void, n: *mut u32) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegGetValueW(k: isize, sub: *const u16, v: *const u16, f: u32, t: *mut u32, d: *mut c_void, n: *mut u32) -> i32;
    pub fn RegSetKeyValueW(k: isize, sub: *const u16, v: *const u16, t: u32, d: *const c_void, n: u32) -> i32;
    pub fn RegDeleteKeyValueW(k: isize, sub: *const u16, v: *const u16) -> i32;
}

#[link(name = "oleaut32")]
extern "system" {
    pub fn SysFreeString(s: *mut u16);
    pub fn SysStringLen(s: *const u16) -> u32;
}

#[link(name = "ole32")]
extern "system" {
    pub fn CoInitializeEx(r: *const c_void, flags: u32) -> i32;
    pub fn CoCreateInstance(class: *const Guid, outer: *const c_void, ctx: u32, iid: *const Guid, out: *mut *mut c_void) -> i32;
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
