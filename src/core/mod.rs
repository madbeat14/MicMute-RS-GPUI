//! Framework-agnostic backend, copied verbatim from the Tauri app
//! (`MicMute-RS-Tauri/src/backend/`).
//!
//! The only changes are `crate::<module>` paths rewritten to
//! `crate::core::<module>`, the two `include_bytes!` paths in [`audio`] pointed
//! at the crate-root `assets/` folder, and one doc link in [`config`], so the
//! modules compile from the new crate root. No logic was modified; the
//! original `#[cfg(test)]` modules are kept.

pub mod audio;
pub mod com_interfaces;
pub mod config;
pub mod constants;
pub mod error;
pub mod hotkey;
pub mod startup;
pub mod theme;
pub mod utils;
