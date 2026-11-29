//! Owns every overlay and OSD window and keeps them in sync with the model.
//!
//! One [`WindowManager`] lives in a GPUI global, created once in
//! [`crate::app::start`]. `ConfigChanged` re-enumerates monitors and resyncs
//! windows, `MuteToggled` shows the OSD, and `ReassertTopmost` bumps the
//! overlay z-order.

use std::collections::HashMap;

use gpui_kit::*;
use windows::Win32::Foundation::HWND;

use crate::core::config::OverlayConfig;
use crate::model::{MicModel, MicModelEvent};
use crate::monitors::{
    MonitorInfo, calculate_preset_position, clamp_custom_position, ensure_monitor_entries,
    get_monitor_info,
};
use crate::state::persist_config;
use crate::ui::MAX_MONITOR_WINDOWS;
use crate::ui::osd::{OsdView, osd_physical_size, osd_position};
use crate::ui::overlay::{OverlayView, overlay_logical_size, overlay_physical_size};
use crate::win32;

struct OverlayWindow {
    handle: AnyWindowHandle,
    view: Entity<OverlayView>,
    hwnd: HWND,
    shown: bool,
    geometry: Option<(i32, i32, i32, i32)>,
    click_through: Option<bool>,
}

struct OsdWindow {
    handle: AnyWindowHandle,
    view: Entity<OsdView>,
    hwnd: HWND,
}

/// All overlay/OSD windows, keyed by monitor `label_key`.
pub struct WindowManager {
    overlays: HashMap<String, OverlayWindow>,
    osds: HashMap<String, OsdWindow>,
    monitor_signature: Vec<String>,
}

impl Global for WindowManager {}

/// Primary first, then at most `limit` monitors (Tauri had two window labels).
fn sorted_monitors(monitors: &[MonitorInfo], limit: usize) -> Vec<MonitorInfo> {
    let mut sorted = monitors.to_vec();
    sorted.sort_by_key(|monitor| !monitor.is_primary);
    sorted.truncate(limit);
    sorted
}

fn monitor_signature(monitors: &[MonitorInfo]) -> Vec<String> {
    sorted_monitors(monitors, MAX_MONITOR_WINDOWS)
        .iter()
        .map(|monitor| {
            format!(
                "{}|{}|{}|{}|{}|{}|{}",
                monitor.label_key,
                monitor.is_primary,
                monitor.x,
                monitor.y,
                monitor.width,
                monitor.height,
                monitor.scale_factor
            )
        })
        .collect()
}

fn hwnd_hex(hwnd: HWND) -> String {
    format!("{:#x}", hwnd.0 as isize)
}

/// Best-effort GPUI display for a physical monitor rectangle.
fn display_for_monitor(cx: &App, monitor: &MonitorInfo) -> Option<DisplayId> {
    let scale = monitor.scale_factor.max(0.1) as f32;
    let origin = point(
        px(monitor.x as f32 / scale),
        px(monitor.y as f32 / scale),
    );
    cx.displays()
        .into_iter()
        .find(|display| display.bounds().contains(&origin))
        .map(|display| display.id())
}

impl WindowManager {
    pub fn new(monitors: &[MonitorInfo]) -> Self {
        Self {
            overlays: HashMap::new(),
            osds: HashMap::new(),
            monitor_signature: monitor_signature(monitors),
        }
    }

    /// Create the global and open the windows for the current monitor set.
    pub fn install(cx: &mut App, monitors: &[MonitorInfo]) {
        cx.set_global(Self::new(monitors));
        Self::update_global(cx, |manager, cx| manager.sync_inner(cx));
    }

    /// React to a model event (called from a deferred effect after the update).
    pub fn handle_model_event(event: MicModelEvent, cx: &mut App) {
        if !cx.has_global::<Self>() {
            return;
        }
        match event {
            // Any config change may enable/disable/reshape overlays and OSDs.
            MicModelEvent::ConfigChanged => Self::refresh_monitors(true, cx),
            // Only the worker's finalize_mute_change triggers the OSD, exactly
            // like Tauri (`finalize_mute_change` was the only `trigger_osd`).
            MicModelEvent::MuteToggled(muted) => {
                Self::update_global(cx, |manager, cx| manager.trigger_osd(muted, cx));
            }
            MicModelEvent::ReassertTopmost => {
                Self::update_global(cx, |manager, _cx| manager.reassert_topmost());
            }
            // Overlays observe the model and re-render themselves.
            MicModelEvent::MuteStateChanged(_) | MicModelEvent::DevicesChanged => {}
        }
    }

    /// Re-enumerate monitors off the main thread, then sync.
    pub fn refresh_monitors(force_sync: bool, cx: &mut App) {
        if !cx.has_global::<Self>() {
            return;
        }
        cx.spawn(async move |cx| {
            let monitors = cx
                .background_executor()
                .spawn(async { get_monitor_info() })
                .await;
            cx.update(|cx| Self::apply_monitors(monitors, force_sync, cx));
        })
        .detach();
    }

    fn apply_monitors(monitors: Vec<MonitorInfo>, force_sync: bool, cx: &mut App) {
        if !cx.has_global::<Self>() {
            return;
        }
        let signature = monitor_signature(&monitors);
        let changed = cx.global::<Self>().monitor_signature != signature;

        if changed {
            let model = MicModel::global(cx);
            let state = model.read(cx).state.clone();
            let dirty = {
                let mut cfg = state.config.lock();
                ensure_monitor_entries(&mut cfg, &monitors)
            };

            model.update(cx, |model, cx| {
                model.monitors = monitors.clone();
                cx.notify();
            });

            if dirty {
                if let Err(e) = persist_config(&state) {
                    tracing::error!(error = %e, "Failed to save auto-populated monitor configs");
                }
                model.update(cx, |model, _cx| {
                    model.config = model.state.config.lock().clone();
                });
            }

            cx.global_mut::<Self>().monitor_signature = signature;
            tracing::info!(
                monitor_count = monitors.len(),
                config_dirty = dirty,
                "Monitor set changed"
            );
        }

        if force_sync || changed {
            Self::update_global(cx, |manager, cx| manager.sync_inner(cx));
        }
    }

    /// Reconcile windows with the model's monitors and config.
    fn sync_inner(&mut self, cx: &mut App) {
        let model = MicModel::global(cx);
        let (config, monitors) = {
            let model = model.read(cx);
            (model.config.clone(), model.monitors.clone())
        };
        let sorted = sorted_monitors(&monitors, MAX_MONITOR_WINDOWS);
        let active: Vec<String> = sorted
            .iter()
            .map(|monitor| monitor.label_key.clone())
            .collect();

        let stale: Vec<String> = self
            .overlays
            .keys()
            .filter(|key| !active.contains(key))
            .cloned()
            .collect();
        for key in stale {
            self.remove_overlay(&key, cx);
        }
        let stale: Vec<String> = self
            .osds
            .keys()
            .filter(|key| !active.contains(key))
            .cloned()
            .collect();
        for key in stale {
            self.remove_osd(&key, cx);
        }

        for monitor in &sorted {
            let key = monitor.label_key.as_str();
            match config.persistent_overlay.get(key) {
                Some(cfg) if cfg.enabled => self.apply_overlay(&model, monitor, cfg, cx),
                _ => {
                    if let Some(window) = self.overlays.get_mut(key)
                        && window.shown
                    {
                        win32::hide(window.hwnd);
                        window.shown = false;
                        tracing::info!(monitor = %key, "Overlay hidden (disabled)");
                    }
                }
            }

            match config.osd.get(key) {
                Some(cfg) if cfg.enabled => self.ensure_osd(monitor, cfg, cx),
                _ => self.remove_osd(key, cx),
            }
        }
    }

    fn create_overlay(
        &self,
        model: &Entity<MicModel>,
        monitor: &MonitorInfo,
        cfg: &OverlayConfig,
        cx: &mut App,
    ) -> Option<OverlayWindow> {
        let key = monitor.label_key.as_str();
        let (x, y) = match calculate_preset_position(
            &cfg.position_mode,
            monitor,
            cfg.scale,
            cfg.show_vu,
        ) {
            Some(position) => position,
            None => clamp_custom_position(cfg.x, cfg.y, monitor, cfg.scale, cfg.show_vu),
        };
        let (logical_width, logical_height) = overlay_logical_size(cfg.scale, cfg.show_vu);
        let scale = monitor.scale_factor.max(0.1) as f32;
        let bounds = Bounds {
            origin: point(px(x as f32 / scale), px(y as f32 / scale)),
            size: size(px(logical_width), px(logical_height)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            // GPUI implements Windows dragging through WM_NCHITTEST ->
            // HTCAPTION, which requires a movable platform window. Locked
            // overlays are click-through, so they never start a drag.
            is_movable: true,
            is_resizable: false,
            is_minimizable: false,
            display_id: display_for_monitor(cx, monitor),
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };

        let model = model.clone();
        let key_owned = monitor.label_key.clone();
        let mut built: Option<Entity<OverlayView>> = None;
        let opened = cx.open_window(options, |window, cx| {
            let view = cx.new(|cx| OverlayView::new(model.clone(), key_owned.clone(), window, cx));
            built = Some(view.clone());
            view
        });

        match opened {
            Ok(handle) => {
                let view = built?;
                let hwnd = view.read(cx).hwnd()?;
                // GPUI's PopUp style is WS_OVERLAPPED, which Windows decorates
                // with a caption + DWM shadow that tints the transparent area.
                win32::make_popup(hwnd);
                tracing::info!(
                    monitor = %key,
                    hwnd = %hwnd_hex(hwnd),
                    "Overlay window created"
                );
                Some(OverlayWindow {
                    handle: handle.into(),
                    view,
                    hwnd,
                    shown: false,
                    geometry: None,
                    click_through: None,
                })
            }
            Err(e) => {
                tracing::error!(error = %e, monitor = %key, "Failed to create overlay window");
                None
            }
        }
    }

    fn apply_overlay(
        &mut self,
        model: &Entity<MicModel>,
        monitor: &MonitorInfo,
        cfg: &OverlayConfig,
        cx: &mut App,
    ) {
        let key = monitor.label_key.clone();
        if !self.overlays.contains_key(&key)
            && let Some(window) = self.create_overlay(model, monitor, cfg, cx)
        {
            self.overlays.insert(key.clone(), window);
        }

        let preset = calculate_preset_position(&cfg.position_mode, monitor, cfg.scale, cfg.show_vu);
        let (x, y) = match preset {
            Some(position) => position,
            None => clamp_custom_position(cfg.x, cfg.y, monitor, cfg.scale, cfg.show_vu),
        };
        let (width, height) = overlay_physical_size(cfg.scale, cfg.show_vu, monitor.scale_factor);
        let geometry = (x, y, width, height);

        // Tauri's sync_overlay_windows writes preset coordinates back into the
        // in-memory config so a later switch to Custom keeps the placement.
        if preset.is_some() && (cfg.x != x || cfg.y != y) {
            model.update(cx, |model, _cx| {
                if let Some(overlay) = model.config.persistent_overlay.get_mut(&key) {
                    overlay.x = x;
                    overlay.y = y;
                }
                if let Some(overlay) = model
                    .state
                    .config
                    .lock()
                    .persistent_overlay
                    .get_mut(&key)
                {
                    overlay.x = x;
                    overlay.y = y;
                }
            });
        }

        let Some(window) = self.overlays.get_mut(&key) else {
            return;
        };

        // FIFO on the Win32 worker: MakePopup (at creation) -> click-through
        // -> bounds -> show. Click-through must be queued before bounds/show so
        // the window is never briefly interactive, and make_popup must precede
        // SetWindowPos so the caption frame cannot clamp the height.
        if window.click_through != Some(cfg.locked) {
            win32::set_click_through(window.hwnd, cfg.locked);
            window.click_through = Some(cfg.locked);
            tracing::info!(
                monitor = %key,
                locked = cfg.locked,
                "Overlay click-through queued"
            );
        }

        if window.geometry != Some(geometry) {
            window.geometry = Some(geometry);
            win32::set_bounds_physical(window.hwnd, geometry.0, geometry.1, geometry.2, geometry.3);
            window.view.update(cx, |view, cx| {
                view.note_programmatic_move();
                view.arm(cx);
            });
            tracing::info!(
                monitor = %key,
                hwnd = %hwnd_hex(window.hwnd),
                x = geometry.0,
                y = geometry.1,
                width = geometry.2,
                height = geometry.3,
                "Overlay window positioned"
            );
        }

        if !window.shown {
            win32::show_no_activate(window.hwnd);
            window.shown = true;
            window.view.update(cx, |view, cx| view.arm(cx));
            tracing::info!(monitor = %key, "Overlay window shown");
        }
    }

    fn remove_overlay(&mut self, key: &str, cx: &mut App) {
        if let Some(window) = self.overlays.remove(key) {
            tracing::info!(monitor = %key, "Overlay window removed");
            let _ = window
                .handle
                .update(cx, |_view, window, _cx| window.remove_window());
        }
    }

    fn ensure_osd(
        &mut self,
        monitor: &MonitorInfo,
        cfg: &crate::core::config::OsdConfig,
        cx: &mut App,
    ) {
        let key = monitor.label_key.clone();
        if self.osds.contains_key(&key) {
            return;
        }

        let scale = monitor.scale_factor.max(0.1) as f32;
        let logical_size = cfg.size as f32;
        let bounds = Bounds {
            origin: point(
                px(monitor.x as f32 / scale),
                px(monitor.y as f32 / scale),
            ),
            size: size(px(logical_size), px(logical_size)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            display_id: display_for_monitor(cx, monitor),
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };

        let mut built: Option<Entity<OsdView>> = None;
        let opened = cx.open_window(options, |window, cx| {
            let view = cx.new(|cx| OsdView::new(window, cx));
            built = Some(view.clone());
            view
        });

        match opened {
            Ok(handle) => {
                let Some(view) = built else { return };
                let hwnd = match view.read(cx).hwnd() {
                    Some(hwnd) => hwnd,
                    None => {
                        tracing::error!(monitor = %key, "OSD window has no HWND");
                        let _ = handle.update(cx, |_view, window, _cx| window.remove_window());
                        return;
                    }
                };
                // The Tauri page used `pointer-events: none`; make the whole
                // OSD window click-through so it never blocks the app below.
                win32::make_popup(hwnd);
                win32::set_click_through(hwnd, true);
                tracing::info!(
                    monitor = %key,
                    hwnd = %hwnd_hex(hwnd),
                    "OSD window created (hidden)"
                );
                self.osds.insert(
                    key,
                    OsdWindow {
                        handle: handle.into(),
                        view,
                        hwnd,
                    },
                );
            }
            Err(e) => {
                tracing::error!(error = %e, monitor = %key, "Failed to create OSD window");
            }
        }
    }

    fn remove_osd(&mut self, key: &str, cx: &mut App) {
        if let Some(window) = self.osds.remove(key) {
            tracing::info!(monitor = %key, "OSD window removed");
            let _ = window
                .handle
                .update(cx, |_view, window, _cx| window.remove_window());
        }
    }

    fn trigger_osd(&mut self, muted: bool, cx: &mut App) {
        let model = MicModel::global(cx);
        let (config, monitors) = {
            let model = model.read(cx);
            (model.config.clone(), model.monitors.clone())
        };
        let sorted = sorted_monitors(&monitors, MAX_MONITOR_WINDOWS);

        for monitor in &sorted {
            let key = monitor.label_key.as_str();
            let Some(cfg) = config.osd.get(key).filter(|cfg| cfg.enabled) else {
                continue;
            };
            let Some(window) = self.osds.get(key) else {
                tracing::warn!(monitor = %key, "OSD enabled but no window exists");
                continue;
            };

            let size = cfg.size;
            let duration = cfg.duration;
            let theme = cfg.theme.clone();
            let cfg_for_view = cfg.clone();
            let (x, y) = osd_position(&cfg.position, monitor, size);
            let physical = osd_physical_size(size, monitor.scale_factor);
            let hwnd = window.hwnd;
            let hwnd_raw = hwnd.0 as isize;
            let view = window.view.clone();
            let monitor_key = monitor.label_key.clone();

            tracing::info!(
                monitor = %monitor_key,
                muted,
                x,
                y,
                size = physical,
                duration,
                "OSD show"
            );

            cx.spawn(async move |cx| {
                let theme_for_sample = theme.clone();
                let background_light = cx
                    .background_executor()
                    .spawn(async move {
                        // Position before sampling so the pixels behind the OSD
                        // are sampled; Win32/GDI stays off the main thread.
                        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
                        win32::set_bounds_blocking(hwnd, x, y, physical, physical);
                        if theme_for_sample == "Auto" {
                            crate::core::theme::sample_background_brightness(hwnd)
                                .map(|brightness| brightness > 170)
                                .unwrap_or_else(crate::core::theme::is_system_light_theme)
                        } else {
                            false
                        }
                    })
                    .await;

                cx.update(|cx| {
                    // Set the content before showing so the first presented
                    // frame is already the new OSD, not the previous one.
                    view.update(cx, |view, cx| {
                        view.trigger(muted, background_light, &cfg_for_view, cx);
                    });
                    win32::show_no_activate(HWND(hwnd_raw as *mut core::ffi::c_void));
                });
            })
            .detach();
        }
    }

    fn reassert_topmost(&mut self) {
        let hwnds: Vec<HWND> = self
            .overlays
            .values()
            .filter(|window| window.shown)
            .map(|window| window.hwnd)
            .collect();
        tracing::trace!(count = hwnds.len(), "Re-asserting overlay topmost");
        win32::force_topmost_all(&hwnds);
    }
}
