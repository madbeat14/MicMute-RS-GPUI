//! OSD (on-screen display) windows: a large mic icon that pops in, holds, then
//! fades out. Geometry and colours are ported from `trigger_osd` (Tauri
//! `lib.rs:1382`) and `frontend/js/osd.js`.

use std::time::Duration;

use gpui_kit::*;
use windows::Win32::Foundation::HWND;

use crate::monitors::MonitorInfo;
use crate::win32;

/// Physical top-left for an OSD window, ported from `trigger_osd`.
///
/// `size` is the OSD's logical side length; the window is centred
/// horizontally, `"Top"` is 50 logical px below the monitor top,
/// `"Bottom"`/`"Bottom-Center"` is 100 logical px above the taskbar edge, and
/// anything else (including the default `"Center"`) is centred vertically.
pub fn osd_position(position: &str, mon: &MonitorInfo, size: u32) -> (i32, i32) {
    let scale = mon.scale_factor;
    let mon_w = mon.width as f64 / scale;
    let mon_h = mon.height as f64 / scale;
    let w = size as f64;
    let h = size as f64;
    let x = (mon_w - w) / 2.0;
    let y = match position {
        "Top" => 50.0,
        "Bottom" | "Bottom-Center" => mon_h - h - 100.0,
        _ => (mon_h - h) / 2.0,
    };
    // Tauri truncates here (`(x * scale) as i32`), so keep that behaviour.
    (mon.x + (x * scale) as i32, mon.y + (y * scale) as i32)
}

/// Logical OSD size -> physical pixels at the monitor's DPI.
pub fn osd_physical_size(size: u32, monitor_scale: f64) -> i32 {
    ((size as f64) * monitor_scale).round() as i32
}

/// Generation counter for the OSD hide timer.
///
/// Every retrigger bumps the generation; a timer only hides the window if its
/// captured generation is still current. Pure so the retrigger rules are
/// tested without GPUI.
#[derive(Default, Debug)]
pub struct OsdGeneration(u64);

impl OsdGeneration {
    /// Start a new display period and return its generation.
    pub fn begin(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(1);
        self.0
    }

    /// Whether a captured generation is still the active one.
    pub fn is_current(&self, generation: u64) -> bool {
        self.0 == generation
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OsdPhase {
    Hidden,
    In,
    Out,
}

/// The icon view inside one OSD window.
pub struct OsdView {
    hwnd: Option<HWND>,
    visible: bool,
    phase: OsdPhase,
    muted: bool,
    opacity: f32,
    theme: String,
    background_light: bool,
    /// Logical side length of the OSD window (same as `OsdConfig::size`).
    size: f32,
    generation: OsdGeneration,
    animation_generation: u64,
}

impl OsdView {
    pub fn new(window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            hwnd: win32::hwnd_of(window),
            visible: false,
            phase: OsdPhase::Hidden,
            muted: false,
            opacity: 0.8,
            theme: "Auto".to_string(),
            background_light: false,
            size: 150.0,
            generation: OsdGeneration::default(),
            animation_generation: 0,
        }
    }

    /// The icon view inside one OSD window.
    pub fn hwnd(&self) -> Option<HWND> {
        self.hwnd
    }

    /// Show the OSD, restarting the in-animation and the hide timer.
    pub fn trigger(
        &mut self,
        muted: bool,
        background_light: bool,
        cfg: &crate::core::config::OsdConfig,
        cx: &mut Context<Self>,
    ) {
        let generation = self.generation.begin();
        self.animation_generation = generation;
        self.muted = muted;
        self.theme = cfg.theme.clone();
        self.background_light = background_light;
        self.opacity = (cfg.opacity as f32 / 100.0).clamp(0.0, 1.0);
        self.size = cfg.size as f32;
        self.visible = true;
        self.phase = OsdPhase::In;
        cx.notify();

        // Fade out over the last 300 ms, then hide the native window. Both
        // steps are generation-guarded so a retrigger wins over stale timers.
        let fade_after = cfg.duration.saturating_sub(300);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(fade_after as u64))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation.is_current(generation) && this.visible {
                    this.phase = OsdPhase::Out;
                    cx.notify();
                }
            });

            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation.is_current(generation) && this.visible {
                    this.visible = false;
                    this.phase = OsdPhase::Hidden;
                    cx.notify();
                    if let Some(hwnd) = this.hwnd {
                        win32::hide(hwnd);
                    }
                    tracing::debug!(generation, "OSD hidden");
                }
            });
        })
        .detach();
    }
}

impl Render for OsdView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().size_full().flex().items_center().justify_center();
        if !self.visible {
            return root.into_any_element();
        }

        // `osd-icon` is 60% of the 90% card, i.e. 54% of the window.
        let icon_px = self.size * 0.54;
        let path = crate::ui::icon_path(self.muted, &self.theme, self.background_light);
        let color = crate::ui::icon_color(&self.theme, self.background_light);
        let opacity = self.opacity;
        let generation = self.animation_generation;

        match self.phase {
            OsdPhase::In => root
                .with_animation(
                    ElementId::named_usize("osd-in", generation as usize),
                    Animation::new(Duration::from_millis(200)).with_easing(ease_out_quint()),
                    move |el, delta| {
                        let size = icon_px * (0.8 + 0.2 * delta);
                        el.opacity(opacity * delta)
                            .child(svg().path(path).text_color(color).w(px(size)).h(px(size)))
                    },
                )
                .into_any_element(),
            OsdPhase::Out => root
                .with_animation(
                    ElementId::named_usize("osd-out", generation as usize),
                    Animation::new(Duration::from_millis(300)),
                    move |el, delta| el.opacity(opacity * (1.0 - delta)).child(
                        svg()
                            .path(path)
                            .text_color(color)
                            .w(px(icon_px))
                            .h(px(icon_px)),
                    ),
                )
                .into_any_element(),
            OsdPhase::Hidden => root
                .opacity(opacity)
                .child(
                    svg()
                        .path(path)
                        .text_color(color)
                        .w(px(icon_px))
                        .h(px(icon_px)),
                )
                .into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{OsdGeneration, osd_physical_size, osd_position};
    use crate::monitors::MonitorInfo;
    use crate::ui::MAX_MONITOR_WINDOWS;

    fn monitor(name: &str, primary: bool, x: i32, scale: f64) -> MonitorInfo {
        MonitorInfo {
            name: name.to_string(),
            label_key: if primary {
                "primary".to_string()
            } else {
                "____DISPLAY2".to_string()
            },
            is_primary: primary,
            x,
            y: 0,
            width: 1920,
            height: 1080,
            work_x: x,
            work_y: 0,
            work_width: 1920,
            work_height: 1040,
            scale_factor: scale,
        }
    }

    #[test]
    fn osd_positions_primary_1080p() {
        let mon = monitor("\\\\.\\DISPLAY1", true, 0, 1.0);
        let size = 150;
        // mon_w = 1920, mon_h = 1080; x = (1920 - 150) / 2 = 885.
        assert_eq!(osd_position("Top", &mon, size), (885, 50));
        assert_eq!(osd_position("Bottom", &mon, size), (885, 830));
        assert_eq!(osd_position("Bottom-Center", &mon, size), (885, 830));
        assert_eq!(osd_position("Center", &mon, size), (885, 465));
        assert_eq!(osd_position("anything-else", &mon, size), (885, 465));
        assert_eq!(osd_physical_size(size, mon.scale_factor), 150);
    }

    #[test]
    fn osd_positions_secondary_at_150_percent() {
        let mon = monitor("\\\\.\\DISPLAY2", false, 1920, 1.5);
        let size = 150;
        // Logical monitor: 1280x720. x = (1280 - 150) / 2 = 565.
        assert_eq!(osd_position("Top", &mon, size), (1920 + 847, 75));
        assert_eq!(osd_position("Bottom", &mon, size), (1920 + 847, 705));
        assert_eq!(osd_position("Center", &mon, size), (1920 + 847, 427));
        assert_eq!(osd_position("Bottom-Center", &mon, size), (1920 + 847, 705));
        assert_eq!(osd_physical_size(size, mon.scale_factor), 225);
        // A second size exercises rounding of the physical square.
        assert_eq!(osd_physical_size(68, mon.scale_factor), 102);
    }

    #[test]
    fn generation_counter_ignores_stale_timers() {
        let mut generation = OsdGeneration::default();
        let first = generation.begin();
        assert!(generation.is_current(first));

        let second = generation.begin();
        assert_ne!(first, second);
        assert!(!generation.is_current(first));
        assert!(generation.is_current(second));

        // Wrapping must still distinguish the newest generation.
        generation = OsdGeneration(u64::MAX);
        let wrapped = generation.begin();
        assert_eq!(wrapped, 0);
        assert!(generation.is_current(wrapped));
        assert!(!generation.is_current(u64::MAX));
    }

    #[test]
    fn tauri_had_two_osd_windows() {
        assert_eq!(MAX_MONITOR_WINDOWS, 2);
    }
}
