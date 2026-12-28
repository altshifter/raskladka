//! Selected text goes through the clipboard: there is no other way that works
//! in every application. The previous text is put back, and clipboard history
//! and cloud sync are told to ignore the temporary contents.

use super::ffi::*;
use std::{
    ptr::null_mut,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
    thread::sleep,
    time::{Duration, Instant},
};

const CF_UNICODETEXT: u32 = 13;

/// Clipboard state after our last change to it.
static OWN: AtomicU32 = AtomicU32::new(0);

struct Opened;

impl Opened {
    fn new() -> Option<Opened> {
        for _ in 0..20 {
            if unsafe { OpenClipboard(null_mut()) } != 0 {
                return Some(Opened);
            }
            sleep(Duration::from_millis(5));
        }
        None
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

fn read() -> Option<String> {
    let _c = Opened::new()?;
    unsafe {
        let h = GetClipboardData(CF_UNICODETEXT);
        if h.is_null() {
            return None;
        }
        let p = GlobalLock(h) as *const u16;
        if p.is_null() {
            return None;
        }
        let max = GlobalSize(h) / 2;
        let units = std::slice::from_raw_parts(p, max);
        let n = units.iter().position(|c| *c == 0).unwrap_or(max);
        let s = String::from_utf16_lossy(&units[..n]);
        GlobalUnlock(h);
        Some(s)
    }
}

unsafe fn put(format: u32, units: &[u16]) {
    const GMEM_MOVEABLE: u32 = 2;
    let h = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
    if h.is_null() {
        return;
    }
    let p = GlobalLock(h) as *mut u16;
    if !p.is_null() {
        std::ptr::copy_nonoverlapping(units.as_ptr(), p, units.len());
        GlobalUnlock(h);
        SetClipboardData(format, h);
    }
}

fn write(text: Option<&str>) {
    let Some(_c) = Opened::new() else { return };
    unsafe {
        EmptyClipboard();
        if let Some(t) = text {
            put(CF_UNICODETEXT, &wide(t));
            for name in
                ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"]
            {
                put(RegisterClipboardFormatW(wide(name).as_ptr()), &[0, 0]);
            }
        }
    }
    drop(_c);
    OWN.store(unsafe { GetClipboardSequenceNumber() }, Relaxed);
}

/// Put a text there for the user, as an ordinary copy.
pub fn copy(text: &str) {
    let Some(c) = Opened::new() else { return };
    unsafe {
        EmptyClipboard();
        put(CF_UNICODETEXT, &wide(text));
    }
    drop(c);
    OWN.store(unsafe { GetClipboardSequenceNumber() }, Relaxed);
}

/// The text the user has just copied. Nothing if it was us, or if a password
/// manager has marked the contents as secret.
pub fn copied() -> Option<String> {
    let secret = ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore", "CanIncludeInClipboardHistory"];
    unsafe {
        let marked = |name: &&str| IsClipboardFormatAvailable(RegisterClipboardFormatW(wide(name).as_ptr())) != 0;
        if GetClipboardSequenceNumber() == OWN.load(Relaxed) || secret.iter().any(marked) {
            return None;
        }
        // A large copy is not somebody's message.
        const LONGEST: usize = 2000;
        (IsClipboardFormatAvailable(CF_UNICODETEXT) != 0).then(read)?.filter(|t| t.len() < LONGEST * 2)
    }
}

/// Copies the selection, puts the clipboard back and returns the text.
pub fn peek_selection() -> Option<String> {
    let mut seen = None;
    convert_selection(|text| {
        seen = Some(text);
        None
    });
    seen
}

/// Copies the selection, converts and pastes it. Runs outside the hook thread.
pub fn convert_selection(convert: impl FnOnce(String) -> Option<String>) -> bool {
    let (any, has_text) = unsafe { (CountClipboardFormats() > 0, IsClipboardFormatAvailable(CF_UNICODETEXT) != 0) };
    if any && !has_text {
        return false; // a picture or files that could not be restored
    }
    let saved = if any { read() } else { None };
    let before = unsafe { GetClipboardSequenceNumber() };
    super::shortcut(b'C');
    let start = Instant::now();
    while unsafe { GetClipboardSequenceNumber() } == before {
        if start.elapsed() > Duration::from_millis(500) {
            return false; // nothing is selected
        }
        sleep(Duration::from_millis(5));
    }
    sleep(Duration::from_millis(10));
    let new = read().filter(|s| !s.is_empty()).and_then(convert);
    if let Some(t) = &new {
        write(Some(t));
        super::shortcut(b'V');
        sleep(Duration::from_millis(250));
    }
    write(saved.as_deref());
    new.is_some()
}
