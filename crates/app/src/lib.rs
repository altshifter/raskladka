//! Desktop application around `raskladka-core`: settings, storage and the
//! keyboard backends. System APIs are declared by hand, so the program has no
//! third-party crates, and none of the code opens a network connection
//! (see `words` for the only, explicitly requested, download).

pub mod config;
pub mod hotkey;
pub mod platform;
pub mod service;
pub mod storage;
pub mod words;
