//! Offline engine that restores Russian/English text typed in the wrong
//! keyboard layout, in transliteration or with look-alike symbols.
//!
//! The crate has no dependencies and performs no I/O at all.
#![forbid(unsafe_code)]

pub mod decode;
pub mod engine;
pub mod guard;
pub mod keymap;
pub mod lexicon;
pub mod memory;
pub mod model;
pub mod session;

pub use engine::{parse_pairs, Engine, Kind, Settings, DEFAULT_PAIRS};
pub use memory::Memory;
pub use model::Lang;
pub use session::{Edit, Session};
