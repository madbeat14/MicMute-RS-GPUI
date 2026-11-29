//! The single main-thread model every view observes.
//!
//! Ports the Tauri command layer (`commands.rs`) onto a GPUI entity: methods
//! mutate [`AppState`] plus the cached UI snapshot, persist when needed, and
//! emit [`MicModelEvent`]s. Views never touch worker threads directly.

use std::sync::Arc;
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use gpui_kit::*;

use crate::core::config::AppConfig;
use crate::core::error::CommandError;
use crate::core::startup;
use crate::events::UiEvent;
use crate::monitors::{MonitorInfo, get_monitor_info};
use crate::state::{AppState, AudioMsg, persist_config};

/// UI-facing snapshot of the runtime state.
pub struct MicModel {
    pub state: Arc<AppState>,
    pub muted: bool,
    pub peak: f32,
    pub config: AppConfig,
    pub devices: Vec<(String, String)>,
    pub monitors: Vec<MonitorInfo>,
    pub run_on_startup: bool,
}

/// Changes views (and the tray) can subscribe to.
#[derive(Clone, Debug)]
pub enum MicModelEvent {
    /// Mute state changed, including changes made outside the app.
    /// Drives the overlay icons.
    MuteStateChanged(bool),
    /// The audio worker finished an explicit toggle
    /// (`finalize_mute_change`). Drives the OSD, like Tauri.
    MuteToggled(bool),
    ConfigChanged,
    DevicesChanged,
    ReassertTopmost,
}

impl EventEmitter<MicModelEvent> for MicModel {}

/// GPUI global holding the one `MicModel` entity.
pub struct GlobalModel(pub Entity<MicModel>);

impl Global for GlobalModel {}

impl MicModel {
    pub fn new(state: Arc<AppState>, monitors: Vec<MonitorInfo>) -> Self {
        let muted = state.is_muted();
        let peak = state.peak();
        let config = state.config.lock().clone();
        let devices = state.available_devices.lock().clone();
        let run_on_startup = startup::cached_run_on_startup();
        Self {
            muted,
            peak,
            config,
            devices,
            monitors,
            run_on_startup,
            state,
        }
    }

    /// The shared model entity.
    pub fn global(cx: &App) -> Entity<MicModel> {
        cx.global::<GlobalModel>().0.clone()
    }

    /// Ask the audio worker to toggle mute.
    pub fn toggle_mute(&mut self) {
        self.state.toggle_mute();
    }

    /// Ask the audio worker to set an explicit mute state.
    pub fn set_mute(&mut self, muted: bool) {
        self.state.set_mute(muted);
    }

    /// Replace the config, re-register hotkeys, persist and notify views.
    pub fn update_config(&mut self, mut new_config: AppConfig, cx: &mut Context<Self>) {
        new_config.validate();

        // Preset positions are computed from the monitor geometry; persist the
        // computed x/y so a later Custom switch does not jump (Tauri did this
        // in `sync_overlay_windows` before saving).
        crate::monitors::normalize_preset_positions(&mut new_config, &self.monitors);

        // Preserve per-monitor overlay positions when mode is Custom.
        {
            let mut cfg = self.state.config.lock();
            for (key, existing) in cfg.persistent_overlay.iter() {
                if let Some(new_overlay) = new_config.persistent_overlay.get_mut(key)
                    && new_overlay.position_mode == "Custom"
                {
                    new_overlay.x = existing.x;
                    new_overlay.y = existing.y;
                }
            }
            *cfg = new_config.clone();
        }

        // Update hotkeys - register ALL configured VKs regardless of mode.
        // The hook must always consume the key (prevent pass-through to Windows).
        // The hotkey loop routes based on mode, so registering extra VKs is safe.
        let get_vk = |val: &serde_json::Value| -> u32 {
            val.get("vk").and_then(|v| v.as_u64()).unwrap_or(0) as u32
        };
        let mut vks: Vec<u32> = Vec::new();
        for key in &["toggle", "mute", "unmute"] {
            if let Some(h) = new_config.hotkey.get(*key) {
                let v = get_vk(h);
                if v != 0 && !vks.contains(&v) {
                    vks.push(v);
                }
            }
        }
        self.state.hotkeys.lock().set_hotkeys(vks);

        if let Err(e) = persist_config(&self.state) {
            tracing::error!("{}", e);
        }

        self.config = self.state.config.lock().clone();
        cx.emit(MicModelEvent::ConfigChanged);
        cx.notify();
    }

    /// Apply an in-place config edit (tray toggles), persist and notify.
    pub fn edit_config(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut AppConfig)) {
        {
            let mut cfg = self.state.config.lock();
            edit(&mut cfg);
        }
        if let Err(e) = persist_config(&self.state) {
            tracing::error!("{}", e);
        }
        self.config = self.state.config.lock().clone();
        cx.emit(MicModelEvent::ConfigChanged);
        cx.notify();
    }

    /// Switch the active audio device and persist the choice.
    pub fn set_device(&mut self, device_id: Option<String>, cx: &mut Context<Self>) {
        let _ = self
            .state
            .audio_tx
            .try_send(AudioMsg::SetDevice(device_id.clone()));
        {
            let mut cfg = self.state.config.lock();
            cfg.device_id = device_id;
        }
        if let Err(e) = persist_config(&self.state) {
            tracing::error!("{}", e);
        }
        self.config = self.state.config.lock().clone();
        cx.emit(MicModelEvent::ConfigChanged);
        cx.notify();
    }

    /// Save an overlay's dropped position (port of `save_overlay_position`).
    ///
    /// Deliberately does not emit `ConfigChanged`: that would resync every
    /// overlay window and fight the drag that just ended.
    pub fn save_overlay_position(
        &mut self,
        monitor_key: &str,
        x: i32,
        y: i32,
        cx: &mut Context<Self>,
    ) {
        if monitor_key.is_empty()
            || monitor_key.len() > 64
            || !monitor_key
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        {
            tracing::warn!(monitor_key, "save_overlay_position: invalid monitor key");
            return;
        }
        if !(-32768..=32767).contains(&x) || !(-32768..=32767).contains(&y) {
            tracing::warn!(x, y, "save_overlay_position: coordinates out of bounds");
            return;
        }

        let saved = {
            let mut cfg = self.state.config.lock();
            let Some(overlay) = cfg.persistent_overlay.get_mut(monitor_key) else {
                tracing::warn!(
                    monitor_key,
                    "save_overlay_position: unknown monitor key"
                );
                return;
            };
            if overlay.locked {
                tracing::warn!(
                    monitor_key,
                    "save_overlay_position: overlay is locked, ignoring move"
                );
                return;
            }
            if overlay.x == x && overlay.y == y {
                return;
            }
            overlay.x = x;
            overlay.y = y;
            overlay.position_mode = "Custom".to_string();
            cfg.clone()
        };

        if let Err(e) = persist_config(&self.state) {
            tracing::error!("{}", e);
        }
        self.config = saved;
        tracing::info!(monitor_key, x, y, "Overlay position saved");
        cx.notify();
    }

    /// Re-enumerate audio devices through the worker, then refresh the cache.
    pub fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        let (tx, rx) = std_mpsc::sync_channel::<()>(1);
        if let Err(e) = self.state.audio_tx.try_send(AudioMsg::RefreshDevicesSync(tx)) {
            tracing::error!(error = ?e, "refresh_devices: failed to send to audio worker");
            return;
        }
        cx.spawn(async move |this, cx| {
            // The worker needs a moment to enumerate; never wait on the main thread.
            cx.background_executor()
                .spawn(async move {
                    let _ = rx.recv_timeout(Duration::from_millis(500));
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.devices = this.state.available_devices.lock().clone();
                cx.emit(MicModelEvent::DevicesChanged);
                cx.notify();
            });
            // The tray submenu lists devices; refresh after the entity borrow.
            cx.update(crate::tray::refresh);
        })
        .detach();
    }

    /// Play a feedback sound preview through the audio worker.
    pub fn preview_audio_feedback(&self, mode: &str, key: &str) -> Result<(), CommandError> {
        if !matches!(mode, "beep" | "custom") {
            return Err(CommandError::InvalidInput("Invalid audio mode".into()));
        }
        if !matches!(key, "mute" | "unmute") {
            return Err(CommandError::InvalidInput("Invalid audio key".into()));
        }

        let mut config = self.config.clone();
        config.validate();

        self.state
            .audio_tx
            .try_send(AudioMsg::PlayPreview(
                mode.to_string(),
                key.to_string(),
                config,
            ))
            .map_err(|_| CommandError::AudioWorkerUnavailable)
    }

    pub fn start_recording_hotkey(&self) {
        self.state.hotkeys.lock().start_recording();
    }

    pub fn stop_recording_hotkey(&self) {
        self.state.hotkeys.lock().stop_recording();
    }

    /// The recorded virtual key code, or 0 if none was captured.
    pub fn recorded_hotkey(&self) -> u32 {
        self.state.hotkeys.lock().try_recv_record().unwrap_or(0)
    }

    /// Enable/disable "run on startup" off the main thread, then refresh.
    pub fn set_run_on_startup(&mut self, enable: bool, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            // schtasks / UAC prompts can block for seconds - background only.
            let actual = cx
                .background_executor()
                .spawn(async move {
                    startup::set_run_on_startup(enable);
                    startup::get_run_on_startup()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.run_on_startup = actual;
                cx.emit(MicModelEvent::ConfigChanged);
                cx.notify();
            });
            // The tray "Start on Boot" checkmark reads `run_on_startup`.
            cx.update(crate::tray::refresh);
        })
        .detach();
    }

    /// Re-enumerate monitors off the main thread.
    pub fn refresh_monitors(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let monitors = cx
                .background_executor()
                .spawn(async { get_monitor_info() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.monitors = monitors;
                cx.notify();
            });
        })
        .detach();
    }

    /// Apply one event from the worker/tray channel.
    pub fn apply_ui_event(&mut self, event: UiEvent, cx: &mut Context<Self>) {
        match event {
            UiEvent::State { muted, peak } => {
                let changed = muted != self.muted;
                self.muted = muted;
                self.peak = peak;
                if changed {
                    cx.emit(MicModelEvent::MuteStateChanged(muted));
                }
                cx.notify();
            }
            UiEvent::MuteChanged { muted } => {
                // `MuteChanged` comes from `finalize_mute_change`, i.e. an
                // explicit toggle. The OSD must fire even if the state did not
                // change (Tauri triggered it on every finalize).
                let changed = muted != self.muted;
                self.muted = muted;
                if changed {
                    cx.emit(MicModelEvent::MuteStateChanged(muted));
                }
                cx.emit(MicModelEvent::MuteToggled(muted));
                cx.notify();
            }
            UiEvent::ConfigChanged => {
                self.config = self.state.config.lock().clone();
                cx.emit(MicModelEvent::ConfigChanged);
                cx.notify();
            }
            UiEvent::DevicesChanged => {
                self.devices = self.state.available_devices.lock().clone();
                cx.emit(MicModelEvent::DevicesChanged);
                cx.notify();
            }
            UiEvent::ReassertTopmost => {
                cx.emit(MicModelEvent::ReassertTopmost);
            }
            UiEvent::Tray(_) => {
                tracing::debug!("Tray event routed to tray::handle");
            }
        }
    }
}
