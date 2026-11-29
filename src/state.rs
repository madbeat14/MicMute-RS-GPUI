//! Shared application state and the messages sent to the audio worker.
//!
//! Ported from the Tauri app (`lib.rs:23-51`, `persist_config`, `init_hotkeys`,
//! `do_toggle_mute`/`do_set_mute`). The Tauri `tray` field is gone: the tray
//! lives on the GPUI main thread (`crate::tray`), and worker threads report
//! their results through [`crate::events::EventSink`] instead of an
//! `AppHandle`.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc as std_mpsc;

use parking_lot::Mutex;

use crate::core::constants::DEFAULT_HOTKEY_VK;
use crate::core::{config, hotkey};

/// Message sent to the audio worker thread.
pub enum AudioMsg {
    /// Toggle mute state. Uses the provided config for sync logic.
    ToggleMute(config::AppConfig),
    /// Set explicit mute state.
    SetMute(bool, config::AppConfig),
    /// Change the active audio device.
    SetDevice(Option<String>),
    /// Play a sound preview. (mode, key, config)
    PlayPreview(String, String, config::AppConfig),
    /// Refresh the list of available audio devices.
    RefreshDevices,
    /// Refresh devices and notify the caller when done.
    RefreshDevicesSync(std_mpsc::SyncSender<()>),
}

/// State shared by the GPUI main thread, the audio worker and the hotkey loop.
///
/// Every field is either a `Mutex` or an atomic and no COM object lives here,
/// so `AppState` is `Send + Sync` without an `unsafe impl`.
pub struct AppState {
    pub config: Mutex<config::AppConfig>,
    pub hotkeys: Mutex<hotkey::HotkeyManager>,
    pub is_muted: Mutex<bool>,
    /// Latest peak level (0.0 to 1.0) stored as fixed-point (0 to 10000).
    pub peak_level: AtomicU32,
    pub available_devices: Mutex<Vec<(String, String)>>,
    pub audio_tx: std_mpsc::SyncSender<AudioMsg>,
}

impl AppState {
    /// Ask the audio worker to toggle mute, using a snapshot of the config.
    pub fn toggle_mute(&self) {
        tracing::info!("do_toggle_mute called");
        let cfg = self.config.lock().clone();
        if let Err(e) = self.audio_tx.try_send(AudioMsg::ToggleMute(cfg)) {
            tracing::error!(error = ?e, "do_toggle_mute: failed to send to audio worker");
        }
    }

    /// Ask the audio worker to set an explicit mute state.
    pub fn set_mute(&self, mute: bool) {
        let cfg = self.config.lock().clone();
        let _ = self.audio_tx.try_send(AudioMsg::SetMute(mute, cfg));
    }

    /// Current mute state as reported by the audio worker.
    pub fn is_muted(&self) -> bool {
        *self.is_muted.lock()
    }

    /// Current peak level (0.0 to 1.0).
    pub fn peak(&self) -> f32 {
        self.peak_level.load(Ordering::Relaxed) as f32 / 10000.0
    }
}

/// Persist the newest config from `state`, serialising concurrent writers.
/// Always takes `SAVE_LOCK` before the config lock, and never holds the config
/// lock while writing to disk.
pub fn persist_config(state: &AppState) -> Result<(), String> {
    let _guard = config::SAVE_LOCK.lock();
    let cfg = state.config.lock().clone();
    cfg.write_to_disk()
}

/// Build the hotkey manager from the configured virtual key codes.
pub fn init_hotkeys(cfg: &config::AppConfig) -> hotkey::HotkeyManager {
    let mut initial_vks: Vec<u32> = Vec::new();
    let get_vk = |val: &serde_json::Value| -> u32 {
        val.get("vk").and_then(|v| v.as_u64()).unwrap_or(0) as u32
    };
    if let Some(h) = cfg.hotkey.get("toggle") {
        let v = get_vk(h);
        if v != 0 {
            initial_vks.push(v);
        }
    }
    if let Some(h) = cfg.hotkey.get("mute") {
        let v = get_vk(h);
        if v != 0 {
            initial_vks.push(v);
        }
    }
    if let Some(h) = cfg.hotkey.get("unmute") {
        let v = get_vk(h);
        if v != 0 {
            initial_vks.push(v);
        }
    }
    if initial_vks.is_empty() {
        initial_vks.push(DEFAULT_HOTKEY_VK);
    }
    hotkey::HotkeyManager::new(initial_vks)
}
