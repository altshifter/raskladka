//! Test helper: `xkbgroup` prints the active layout number, `xkbgroup N` sets it.
use std::ffi::{c_char, c_int, c_uint, c_void};

#[link(name = "dl")]
extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
}

fn main() {
    unsafe {
        let lib = dlopen(c"libX11.so.6".as_ptr(), 2);
        let open: extern "C" fn(*const c_char) -> *mut c_void = std::mem::transmute(dlsym(lib, c"XOpenDisplay".as_ptr()));
        let lock: extern "C" fn(*mut c_void, c_uint, c_uint) -> c_int = std::mem::transmute(dlsym(lib, c"XkbLockGroup".as_ptr()));
        let get: extern "C" fn(*mut c_void, c_uint, *mut u8) -> c_int = std::mem::transmute(dlsym(lib, c"XkbGetState".as_ptr()));
        let sync: extern "C" fn(*mut c_void, c_int) -> c_int = std::mem::transmute(dlsym(lib, c"XSync".as_ptr()));
        let d = open(std::ptr::null());
        assert!(!d.is_null(), "no display");
        if let Some(n) = std::env::args().nth(1) {
            lock(d, 0x100, n.parse().unwrap());
            sync(d, 0);
        }
        let mut s = [0u8; 64];
        get(d, 0x100, s.as_mut_ptr());
        println!("{}", s[0]);
    }
}
