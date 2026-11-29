//! MicMuteRs - native GPUI port of the Tauri tray app.
//!
//! [`core`] holds the framework-agnostic backend copied from the Tauri build.
//! [`state`], [`events`], [`worker`], [`model`], [`monitors`], [`tray`] and
//! [`win32`] make up the runtime; [`app`] wires them into a GPUI application.

pub mod app;
pub mod core;
pub mod events;
pub mod model;
pub mod monitors;
pub mod state;
pub mod tray;
pub mod ui;
pub mod win32;
pub mod worker;
