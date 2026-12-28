//! Programs with a window on the screen, for the list in the settings.

use super::{ffi::*, process_name};
use crate::config::app_name;
use std::{ffi::c_void, ptr::null_mut};

pub struct App {
    /// As in `config.ini`: lower case, without `.exe`.
    pub name: String,
    pub title: String,
    pub icon: Handle,
    pub running: bool,
}

unsafe extern "system" fn collect(h: Handle, l: isize) -> i32 {
    const OWNER: u32 = 4;
    const TOOL: i32 = 0x80;
    const CLOAKED: u32 = 14;
    let mut hidden = 0u32;
    DwmGetWindowAttribute(h, CLOAKED, &mut hidden as *mut u32 as *mut c_void, 4);
    let shown = IsWindowVisible(h) != 0 && hidden == 0 && GetWindow(h, OWNER).is_null();
    if shown && GetWindowTextLengthW(h) > 0 && GetWindowLongW(h, -20) & TOOL == 0 {
        (*(l as *mut Vec<Handle>)).push(h);
    }
    1
}

/// Sorted by title, one entry for each program; `size` is that of the icons.
pub fn running(size: i32) -> Vec<App> {
    let mut windows: Vec<Handle> = vec![];
    unsafe { EnumWindows(collect, &mut windows as *mut _ as isize) };
    let mut out: Vec<App> = vec![];
    for h in windows {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        let path = process_name(pid);
        let name = app_name(&path);
        // The desktop and ourselves
        if name.is_empty() || name.starts_with("raskladka") || out.iter().any(|a| a.name == name) {
            continue;
        }
        let title = description(&path).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| name.clone());
        out.push(App { name, title, icon: icon(&path, size), running: true });
    }
    out.sort_by_key(|a| a.title.to_lowercase());
    out
}

fn icon(path: &str, size: i32) -> Handle {
    const ICON: u32 = 0x100;
    const SMALL: u32 = 0x1;
    let mut i: FileInfo = unsafe { std::mem::zeroed() };
    let small = if size <= 16 { SMALL } else { 0 };
    unsafe { SHGetFileInfoW(wide(path).as_ptr(), 0, &mut i, std::mem::size_of::<FileInfo>() as u32, ICON | small) };
    i.icon
}

/// `FileDescription` from the version information: "Google Chrome".
fn description(path: &str) -> Option<String> {
    let path = wide(path);
    unsafe {
        let n = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
        if n == 0 {
            return None;
        }
        let mut data = vec![0u8; n as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, n, data.as_mut_ptr() as *mut c_void) == 0 {
            return None;
        }
        let query = |what: &str| -> Option<(*mut c_void, u32)> {
            let (mut p, mut n) = (null_mut(), 0);
            let ok = VerQueryValueW(data.as_ptr() as *const c_void, wide(what).as_ptr(), &mut p, &mut n) != 0;
            (ok && !p.is_null() && n > 0).then_some((p, n))
        };
        let (p, n) = query("\\VarFileInfo\\Translation")?;
        if n < 4 {
            return None;
        }
        let pair = std::slice::from_raw_parts(p as *const u16, 2);
        let (p, n) = query(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", pair[0], pair[1]))?;
        let text = std::slice::from_raw_parts(p as *const u16, n as usize);
        Some(String::from_utf16_lossy(text).trim_end_matches('\0').to_string())
    }
}
