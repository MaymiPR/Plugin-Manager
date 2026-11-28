//! Core logic for Plugin Manager: everything that does not need a window.
//!
//! The Tauri app (`src-tauri`) calls into this crate. Keeping the logic here
//! means it can be unit tested on any OS, and a future vendor (Sonnox) only has
//! to add a module next to `ample`.

pub mod ample;
pub mod batch;
pub mod download;
pub mod error;
pub mod format;
pub mod library;
pub mod pkg;
pub mod plan;
pub mod scan;
pub mod settings;
pub mod sonnox;
pub mod state;
pub mod status;
pub mod uninstall;
pub mod version;
pub mod worker;

pub use error::{Error, Result};
pub use format::Format;
