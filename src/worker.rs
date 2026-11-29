//! Audio and hotkey worker threads.
//!
//! Ported from the Tauri app (`lib.rs:561-1087`). The threads never touch
//! GPUI: they report through [`EventSink`], and the main thread applies the
//! events to the model and the tray.

use std::sync::Arc;
use std::sync::mpsc as std_mpsc;
use std::time::{Duration, Instant};

use crate::core::{audio, config, constants, utils};
use crate::events::{EventSink, UiEvent};
use crate::state::{AppState, AudioMsg};

/// Emit a state sample to the main thread.
fn emit_state(sink: &EventSink, is_muted: bool, peak: f32) {
    sink.send(UiEvent::State {
        muted: is_muted,
        peak,
    });
}

/// Refresh cached mute state and device list after a controller swap.
/// Returns the new controller's current mute state.
fn resync_after_reconnect(
    controller: &Option<audio::AudioController>,
    state: &Arc<AppState>,
) -> bool {
    let muted = controller
        .as_ref()
        .map(|c| c.is_muted().unwrap_or(false))
        .unwrap_or(false);
    *state.is_muted.lock() = muted;
    if let Ok(devices) = audio::get_audio_devices() {
        *state.available_devices.lock() = devices;
    }
    muted
}

pub fn spawn_audio_worker(
    sink: EventSink,
    state: Arc<AppState>,
    rx: std_mpsc::Receiver<AudioMsg>,
    initial_device_id: Option<String>,
) {
    match std::thread::Builder::new()
        .name("audio-worker".into())
        .spawn(move || {
            // Initialize COM for this thread (Multithreaded Apartment)
            unsafe {
                let hr = windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_MULTITHREADED,
                );
                if hr.is_err() {
                    tracing::warn!(hresult = ?hr, "CoInitializeEx: COM may already be initialized with a different apartment model on audio worker thread");
                }
            }

            let mut controller = match audio::AudioController::new(initial_device_id.as_ref()) {
                Ok(c) => Some(c),
                Err(e) => {
                    tracing::error!(
                        error = ?e,
                        "Failed to initialize audio controller, falling back to default"
                    );
                    audio::AudioController::new(None).ok()
                }
            };

            if controller.is_none() {
                tracing::error!("Failed to initialize audio controller and fallback failed. Audio features will be disabled.");
            } else {
                tracing::info!("Audio worker: controller initialized OK");
            }

            let mut _active_sink: Option<rodio::Sink> = None;
            let mut last_peak_poll = Instant::now();
            let mut last_reconnect_attempt = Instant::now();
            let mut last_device_check = Instant::now();
            let mut consecutive_com_errors: u32 = 0;
            const MAX_COM_ERRORS_BEFORE_RECONNECT: u32 = 3;
            const RECONNECT_INTERVAL: Duration =
                Duration::from_millis(constants::AUDIO_RECONNECT_INTERVAL_MS);
            const DEVICE_CHECK_INTERVAL: Duration =
                Duration::from_millis(constants::AUDIO_DEVICE_CHECK_INTERVAL_MS);
            let mut current_muted = controller
                .as_ref()
                .map(|c| c.is_muted().unwrap_or(false))
                .unwrap_or(false);
            {
                *state.is_muted.lock() = current_muted;
            }

            // Helper: attempt to reconnect the audio controller using the current config device ID.
            let try_reconnect =
                |controller: &mut Option<audio::AudioController>, state: &Arc<AppState>| -> bool {
                    let device_id = state.config.lock().device_id.clone();
                    tracing::warn!("Audio worker: attempting COM reconnection");
                    match audio::AudioController::new(device_id.as_ref()) {
                        Ok(new_ctrl) => {
                            *controller = Some(new_ctrl);
                            tracing::info!("Audio worker: COM reconnection succeeded");
                            true
                        }
                        Err(e) => {
                            tracing::error!(error = ?e, "Audio worker: COM reconnection failed");
                            // Try default device as last resort
                            match audio::AudioController::new(None) {
                                Ok(fallback) => {
                                    *controller = Some(fallback);
                                    tracing::info!("Audio worker: COM reconnection succeeded with default device");
                                    true
                                }
                                Err(e2) => {
                                    tracing::error!(error = ?e2, "Audio worker: COM reconnection with default also failed");
                                    *controller = None;
                                    false
                                }
                            }
                        }
                    }
                };

            loop {
                // Check for messages with a short timeout to allow for periodic peak polling
                match rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(msg) => match msg {
                        AudioMsg::ToggleMute(cfg) => {
                            tracing::info!("Audio worker: received ToggleMute");
                            // Recover a lost controller first, then fall through to
                            // the normal toggle path so the first press is not swallowed.
                            if controller.is_none() && try_reconnect(&mut controller, &state) {
                                consecutive_com_errors = 0;
                                current_muted = resync_after_reconnect(&controller, &state);
                            }
                            if let Some(ref mut c) = controller {
                                match c.toggle_mute(&cfg) {
                                    Ok(new_muted) => {
                                        consecutive_com_errors = 0;
                                        tracing::info!(muted = new_muted, "Audio worker: mute toggled");
                                        current_muted = new_muted;
                                        let peak = c.get_peak_value().unwrap_or(0.0);
                                        finalize_mute_change(&sink, &state, new_muted, peak);
                                        _active_sink = audio::play_feedback(
                                            c.stream_handle().as_ref(),
                                            new_muted,
                                            &cfg,
                                        );
                                    }
                                    Err(e) => {
                                        consecutive_com_errors += 1;
                                        tracing::error!(error = ?e, consecutive = consecutive_com_errors, "Audio worker: toggle_mute COM call failed");
                                        if consecutive_com_errors >= MAX_COM_ERRORS_BEFORE_RECONNECT
                                            && try_reconnect(&mut controller, &state)
                                        {
                                            consecutive_com_errors = 0;
                                            current_muted = resync_after_reconnect(&controller, &state);
                                        }
                                    }
                                }
                            } else {
                                tracing::error!("Audio worker: ToggleMute received but controller is unavailable");
                            }
                        }
                        AudioMsg::SetMute(mute, cfg) => {
                            // Recover a lost controller first, then continue into
                            // the normal set path in the same message.
                            if controller.is_none() && try_reconnect(&mut controller, &state) {
                                consecutive_com_errors = 0;
                                current_muted = resync_after_reconnect(&controller, &state);
                            }
                            if let Some(ref mut c) = controller {
                                match c.set_mute(mute, &cfg) {
                                    Ok(()) => {
                                        consecutive_com_errors = 0;
                                        current_muted = mute;
                                        let peak = c.get_peak_value().unwrap_or(0.0);
                                        finalize_mute_change(&sink, &state, mute, peak);
                                        _active_sink = audio::play_feedback(
                                            c.stream_handle().as_ref(),
                                            mute,
                                            &cfg,
                                        );
                                    }
                                    Err(e) => {
                                        consecutive_com_errors += 1;
                                        tracing::error!(error = ?e, consecutive = consecutive_com_errors, "Audio worker: set_mute COM call failed");
                                        if consecutive_com_errors >= MAX_COM_ERRORS_BEFORE_RECONNECT
                                            && try_reconnect(&mut controller, &state)
                                        {
                                            consecutive_com_errors = 0;
                                        }
                                    }
                                }
                            } else {
                                tracing::error!("Audio worker: SetMute received but controller is unavailable");
                            }
                        }
                        AudioMsg::SetDevice(id) => match audio::AudioController::new(id.as_ref()) {
                            Ok(new_ctrl) => {
                                controller = Some(new_ctrl);
                                consecutive_com_errors = 0;
                                current_muted = resync_after_reconnect(&controller, &state);
                            }
                            Err(e) => {
                                tracing::error!(error = ?e, "Audio worker: SetDevice failed");
                            }
                        },
                        AudioMsg::PlayPreview(mode, key, mut cfg) => {
                            if let Some(ref c) = controller {
                                cfg.audio_mode = mode;
                                _active_sink = audio::play_feedback(
                                    c.stream_handle().as_ref(),
                                    key == "mute",
                                    &cfg,
                                );
                            }
                        }
                        AudioMsg::RefreshDevices => {
                            if let Ok(devices) = audio::get_audio_devices() {
                                *state.available_devices.lock() = devices;
                            }
                        }
                        AudioMsg::RefreshDevicesSync(tx) => {
                            if let Ok(devices) = audio::get_audio_devices() {
                                *state.available_devices.lock() = devices;
                            }
                            let _ = tx.send(());
                        }
                    },
                    Err(std_mpsc::RecvTimeoutError::Timeout) => {
                        // Recover a lost controller every RECONNECT_INTERVAL.
                        if controller.is_none()
                            && last_reconnect_attempt.elapsed() >= RECONNECT_INTERVAL
                        {
                            last_reconnect_attempt = Instant::now();
                            tracing::warn!(
                                "Audio worker: controller is None - attempting periodic reconnect"
                            );
                            if try_reconnect(&mut controller, &state) {
                                consecutive_com_errors = 0;
                                current_muted = resync_after_reconnect(&controller, &state);
                            }
                        }

                        // Follow default render/capture device changes every
                        // DEVICE_CHECK_INTERVAL (~2s).
                        if controller.is_some()
                            && last_device_check.elapsed() >= DEVICE_CHECK_INTERVAL
                        {
                            last_device_check = Instant::now();

                            if let Some(c) = controller.as_mut() {
                                c.refresh_output_stream_if_changed();
                            }

                            let default_capture_id = match audio::get_default_endpoint_id(
                                windows::Win32::Media::Audio::eCapture,
                            ) {
                                Ok(id) => Some(id),
                                Err(e) => {
                                    tracing::debug!(error = ?e, "Audio worker: failed to query default capture endpoint");
                                    None
                                }
                            };
                            let capture_changed_to = match (controller.as_ref(), default_capture_id)
                            {
                                (Some(c), Some(id))
                                    if c.follows_default() && c.device_id() != id.as_str() =>
                                {
                                    Some(id)
                                }
                                _ => None,
                            };

                            if let Some(default_id) = capture_changed_to {
                                tracing::info!(
                                    device_id = %default_id,
                                    "Audio worker: default capture device changed - rebuilding controller"
                                );
                                // No sink may outlive the stream it was created on.
                                _active_sink = None;
                                match audio::AudioController::new(None) {
                                    Ok(new_ctrl) => {
                                        controller = Some(new_ctrl);
                                        consecutive_com_errors = 0;
                                        current_muted =
                                            resync_after_reconnect(&controller, &state);
                                    }
                                    Err(e) => {
                                        tracing::error!(error = ?e, "Audio worker: rebuild after default device change failed");
                                    }
                                }
                            }
                        }

                        // Periodic peak level polling (~10Hz)
                        if last_peak_poll.elapsed() >= Duration::from_millis(100) {
                            if let Some(ref c) = controller {
                                match c.get_peak_value() {
                                    Ok(peak) => {
                                        consecutive_com_errors = 0;
                                        // Detect external mute changes (e.g. Windows Sound Settings)
                                        let os_muted = c.is_muted().unwrap_or(current_muted);
                                        if os_muted != current_muted {
                                            tracing::info!(
                                                old = current_muted, new = os_muted,
                                                "Audio worker: external mute change detected"
                                            );
                                            current_muted = os_muted;
                                            *state.is_muted.lock() = current_muted;
                                        }
                                        state.peak_level.store(
                                            (peak * 10000.0) as u32,
                                            std::sync::atomic::Ordering::Relaxed,
                                        );
                                        emit_state(&sink, current_muted, peak);
                                    }
                                    Err(_) => {
                                        consecutive_com_errors += 1;
                                        if consecutive_com_errors >= MAX_COM_ERRORS_BEFORE_RECONNECT {
                                            tracing::warn!("Audio worker: repeated peak poll failures - reconnecting");
                                            if try_reconnect(&mut controller, &state) {
                                                consecutive_com_errors = 0;
                                                current_muted = resync_after_reconnect(&controller, &state);
                                            }
                                        }
                                    }
                                }
                            }
                            last_peak_poll = Instant::now();
                        }
                    }
                    Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        }) {
        Ok(_) => tracing::debug!("Audio worker thread spawned"),
        Err(e) => tracing::error!(error = %e, "Failed to spawn audio worker thread - audio features disabled"),
    }
}

fn finalize_mute_change(sink: &EventSink, state: &Arc<AppState>, muted: bool, peak: f32) {
    tracing::info!(muted = muted, "finalize_mute_change: start");
    *state.is_muted.lock() = muted;
    state
        .peak_level
        .store((peak * 10000.0) as u32, std::sync::atomic::Ordering::Relaxed);

    // The main thread owns the tray icon and the OSD windows; it reacts to
    // this event (and to the next `State` sample).
    sink.send(UiEvent::MuteChanged { muted });
}

pub fn spawn_hotkey_loop(sink: EventSink, state: Arc<AppState>) {
    std::thread::spawn(move || {
        // Hook installation moved to app startup for faster startup.
        // Wait briefly for the hook thread to be ready before entering the poll loop.
        std::thread::sleep(Duration::from_millis(300));

        let mut topmost_counter: u32 = 0;
        let mut afk_counter: u32 = 0;
        let mut hook_maint_counter: u32 = 0;

        let extract_vk = |val: &serde_json::Value| -> u32 {
            val.get("vk").and_then(|v| v.as_u64()).unwrap_or(0) as u32
        };
        let refresh_hotkey_cache = |st: &config::AppConfig| -> (bool, u32, u32, u32) {
            let is_toggle = st.hotkey_mode == "toggle";
            let toggle_vk = st.hotkey.get("toggle").map(&extract_vk).unwrap_or(0);
            let mute_vk = st.hotkey.get("mute").map(&extract_vk).unwrap_or(0);
            let unmute_vk = st.hotkey.get("unmute").map(&extract_vk).unwrap_or(0);
            (is_toggle, toggle_vk, mute_vk, unmute_vk)
        };

        let st = state.config.lock();
        let hk_init = refresh_hotkey_cache(&st);
        let mut cached_is_toggle = hk_init.0;
        let mut cached_toggle_vk = hk_init.1;
        let mut cached_mute_vk = hk_init.2;
        let mut cached_unmute_vk = hk_init.3;
        let mut cached_afk_enabled = st.afk.enabled;
        let mut cached_afk_timeout = st.afk.timeout;
        #[allow(unused_assignments)]
        let mut cached_overlay_enabled = st.persistent_overlay.values().any(|o| o.enabled);
        drop(st);

        const AFK_CHECK_TICKS: u32 = 100;
        const HOOK_MAINT_TICKS: u32 = 500; // Every 5 seconds
        let topmost_ticks =
            (constants::OVERLAY_TOPMOST_INTERVAL_MS / constants::HOTKEY_POLL_INTERVAL_MS) as u32;
        let mut diag_counter: u32 = 0;

        loop {
            // Periodic diagnostic heartbeat (every ~5s)
            diag_counter += 1;
            if diag_counter >= 500 {
                diag_counter = 0;
                tracing::debug!(
                    toggle_vk = cached_toggle_vk,
                    is_toggle = cached_is_toggle,
                    "hotkey loop heartbeat"
                );
            }

            // Process hotkey events
            {
                let hk = state.hotkeys.lock();
                while let Some(vk) = hk.try_recv() {
                    tracing::info!(vk = vk, "Hotkey VK received from hook");
                    if cached_is_toggle {
                        if cached_toggle_vk == vk {
                            state.toggle_mute();
                        }
                    } else if cached_mute_vk == cached_unmute_vk && cached_mute_vk == vk {
                        state.toggle_mute();
                    } else if cached_mute_vk == vk {
                        state.set_mute(true);
                    } else if cached_unmute_vk == vk {
                        state.set_mute(false);
                    }
                }
            }

            // AFK Logic
            afk_counter += 1;
            if afk_counter >= AFK_CHECK_TICKS {
                afk_counter = 0;
                if cached_afk_enabled {
                    let idle_s = utils::get_idle_duration();
                    if idle_s > (cached_afk_timeout as f32) && !state.is_muted() {
                        state.set_mute(true);
                    }
                }
            }

            // Periodic maintenance
            topmost_counter += 1;
            if topmost_counter >= topmost_ticks {
                topmost_counter = 0;

                // Refresh cached config values
                {
                    let st = state.config.lock();
                    let new_cache = refresh_hotkey_cache(&st);
                    cached_is_toggle = new_cache.0;
                    cached_toggle_vk = new_cache.1;
                    cached_mute_vk = new_cache.2;
                    cached_unmute_vk = new_cache.3;
                    cached_afk_enabled = st.afk.enabled;
                    cached_afk_timeout = st.afk.timeout;
                    cached_overlay_enabled = st.persistent_overlay.values().any(|o| o.enabled);
                }

                // Re-assert always-on-top for all active overlay windows.
                // The main thread applies it to the overlay windows.
                if cached_overlay_enabled {
                    sink.send(UiEvent::ReassertTopmost);
                }
            }

            hook_maint_counter += 1;
            if hook_maint_counter >= HOOK_MAINT_TICKS {
                hook_maint_counter = 0;
                let hk = state.hotkeys.lock();
                hk.ensure_hook_active();
            }

            std::thread::sleep(Duration::from_millis(constants::HOTKEY_POLL_INTERVAL_MS));
        }
    });
}
