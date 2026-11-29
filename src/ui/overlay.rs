//! Persistent overlay windows: a mic icon (optionally with a VU dot) that sits
//! on top of other windows. Visual rules ported from `frontend/js/overlay.js`
//! and `.overlay-*` / `.vu-dot*` in `frontend/styles.css`.

use std::time::{Duration, Instant};

use gpui_kit::*;
use windows::Win32::Foundation::HWND;

use crate::model::MicModel;
use crate::win32;

/// Logical window size for an overlay, matching `apply_overlay_config`.
pub fn overlay_logical_size(scale: u32, show_vu: bool) -> (f32, f32) {
    let width = if show_vu { scale + 30 } else { scale };
    (width as f32, scale as f32)
}

/// Logical overlay size -> physical pixels at the monitor's DPI.
pub fn overlay_physical_size(scale: u32, show_vu: bool, monitor_scale: f64) -> (i32, i32) {
    let (width, height) = overlay_logical_size(scale, show_vu);
    (
        ((width as f64) * monitor_scale).round() as i32,
        ((height as f64) * monitor_scale).round() as i32,
    )
}

/// The icon view inside one overlay window.
pub struct OverlayView {
    model: Entity<MicModel>,
    key: String,
    hwnd: Option<HWND>,
    /// `Auto` theme result, refreshed every 2 s on the background executor.
    background_light: bool,
    /// Saves are ignored until the window manager has shown/positioned us once.
    armed: bool,
    /// Debounce generation for drag-end saves.
    move_generation: u64,
    /// Programmatic moves must not be written back to the config.
    suppress_saves_until: Option<Instant>,
}

impl OverlayView {
    pub fn new(
        model: Entity<MicModel>,
        key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hwnd = win32::hwnd_of(window);

        cx.observe(&model, |_this, _model, cx| cx.notify())
            .detach();
        cx.observe_window_bounds(window, |this, _window, cx| {
            this.schedule_position_save(cx);
        })
        .detach();

        // Auto theme: sample the desktop behind this window every 2 s, like
        // overlay.js (which did it once per second). Sampling is GDI work, so
        // it runs on the background executor.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(2))
                .await;

            let Ok((hwnd, auto)) = this.update(cx, |this, cx| {
                let auto = this
                    .model
                    .read(cx)
                    .config
                    .persistent_overlay
                    .get(&this.key)
                    .map(|cfg| cfg.theme != "Light" && cfg.theme != "Dark")
                    .unwrap_or(false);
                (this.hwnd, auto)
            }) else {
                break;
            };
            let Some(hwnd) = hwnd else { continue };
            if !auto {
                continue;
            }

            let raw = hwnd.0 as isize;
            let light = cx
                .background_executor()
                .spawn(async move {
                    crate::core::theme::is_background_light(HWND(
                        raw as *mut core::ffi::c_void,
                    ))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.background_light != light {
                    this.background_light = light;
                    cx.notify();
                }
            });
        })
        .detach();

        let mut view = Self {
            model,
            key,
            hwnd,
            background_light: false,
            armed: false,
            move_generation: 0,
            suppress_saves_until: None,
        };
        view.note_programmatic_move();
        view
    }

    pub fn hwnd(&self) -> Option<HWND> {
        self.hwnd
    }

    /// Called by the window manager after the first show: from here on, a
    /// bounds change is treated as a user drag.
    pub fn arm(&mut self, cx: &mut Context<Self>) {
        self.armed = true;
        cx.notify();
    }

    /// Ignore the bounds notifications caused by our own `SetWindowPos`.
    pub fn note_programmatic_move(&mut self) {
        self.suppress_saves_until = Some(Instant::now() + Duration::from_millis(800));
        self.move_generation = self.move_generation.wrapping_add(1);
    }

    fn schedule_position_save(&mut self, cx: &mut Context<Self>) {
        if !self.armed {
            return;
        }
        self.move_generation = self.move_generation.wrapping_add(1);
        let generation = self.move_generation;
        cx.spawn(async move |this, cx| {
            // Same 300 ms debounce as Tauri's `overlay.js`.
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.move_generation == generation {
                    this.save_current_position(cx);
                }
            });
        })
        .detach();
    }

    fn save_current_position(&mut self, cx: &mut Context<Self>) {
        if let Some(until) = self.suppress_saves_until
            && Instant::now() < until
        {
            return;
        }
        let Some(hwnd) = self.hwnd else { return };
        let Some((x, y, _, _)) = win32::window_rect_physical(hwnd) else {
            return;
        };
        let model = self.model.clone();
        let key = self.key.clone();
        model.update(cx, |model, cx| {
            model.save_overlay_position(&key, x, y, cx);
        });
    }
}

impl Render for OverlayView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (cfg, muted, peak) = {
            let model = self.model.read(cx);
            (
                model.config.persistent_overlay.get(&self.key).cloned(),
                model.muted,
                model.peak,
            )
        };

        let Some(cfg) = cfg else {
            return div().size_full().into_any_element();
        };

        let icon = crate::ui::icon_path(muted, &cfg.theme, self.background_light);
        let icon_size = cfg.scale as f32;

        // The window itself is transparent; opacity lives on the root element
        // (never on a layered native window).
        let mut root = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .opacity((cfg.opacity as f32 / 100.0).clamp(0.0, 1.0));

        if !cfg.locked {
            // GPUI's Windows drag is hit-test based: WM_NCHITTEST returns
            // HTCAPTION for this area (the platform's `start_window_move` has
            // no Windows implementation).
            root = root.window_control_area(WindowControlArea::Drag);
        }

        root = root.child(
            svg()
                .path(icon)
                .text_color(crate::ui::icon_color(&cfg.theme, self.background_light))
                .w(px(icon_size))
                .h(px(icon_size))
                .flex_none(),
        );

        if cfg.show_vu {
            let active = !muted && peak > cfg.sensitivity as f32 / 100.0;
            let dot_color: Hsla = if active {
                rgb(0x22c55e).into()
            } else {
                rgba(0xffffff1a).into()
            };
            let mut dot = div()
                .w(px(12.))
                .h(px(12.))
                .ml(px(10.))
                .flex_none()
                .rounded_full()
                .border_1()
                .border_color(rgba(0xffffff26))
                .bg(dot_color);
            if active {
                dot = dot.shadow(vec![
                    BoxShadow::new(px(0.), px(0.), rgb(0x22c55e).into()).blur_radius(px(6.)),
                ]);
            }
            root = root.child(dot);
        }

        root.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{overlay_logical_size, overlay_physical_size};

    #[test]
    fn logical_sizes_match_tauri() {
        assert_eq!(overlay_logical_size(100, false), (100.0, 100.0));
        assert_eq!(overlay_logical_size(100, true), (130.0, 100.0));
        assert_eq!(overlay_logical_size(150, false), (150.0, 150.0));
        assert_eq!(overlay_logical_size(150, true), (180.0, 150.0));
    }

    #[test]
    fn physical_sizes_scale_with_monitor_dpi() {
        // 100% primary.
        assert_eq!(overlay_physical_size(100, false, 1.0), (100, 100));
        assert_eq!(overlay_physical_size(100, true, 1.0), (130, 100));
        // 150% secondary.
        assert_eq!(overlay_physical_size(100, false, 1.5), (150, 150));
        assert_eq!(overlay_physical_size(100, true, 1.5), (195, 150));
        assert_eq!(overlay_physical_size(150, false, 1.5), (225, 225));
        assert_eq!(overlay_physical_size(150, true, 1.5), (270, 225));
        // The user's real config values.
        assert_eq!(overlay_physical_size(36, true, 1.0), (66, 36));
        assert_eq!(overlay_physical_size(27, true, 1.5), (86, 41));
    }
}
