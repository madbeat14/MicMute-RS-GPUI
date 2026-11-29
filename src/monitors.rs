//! Monitor enumeration and per-monitor overlay geometry.
//!
//! Ported from the Tauri app (`lib.rs:59-232`). Tauri got monitors from
//! winit/tao; here we query Win32 directly with `EnumDisplayMonitors` +
//! `GetMonitorInfoW`, which yields the same `szDevice` names (`\\.\DISPLAY2`)
//! and therefore the same config keys (`____DISPLAY2`).

use serde::Serialize;
use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

use crate::core::config::AppConfig;

/// Sanitize a monitor name to be a valid config/window label component.
/// Replaces non-alphanumeric characters (except hyphens) with underscores.
pub fn sanitize_label(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' })
        .take(64)
        .collect();
    if sanitized.is_empty() {
        "monitor".to_string()
    } else {
        sanitized
    }
}

/// Snapshot of monitor properties in physical pixels.
#[derive(Clone, Debug, Serialize)]
pub struct MonitorInfo {
    /// The GDI device name, e.g. `\\.\DISPLAY2`.
    pub name: String,
    /// Config key: `"primary"` or [`sanitize_label`] of `name`.
    pub label_key: String,
    pub is_primary: bool,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Work area (excludes the taskbar), physical pixels.
    pub work_x: i32,
    pub work_y: i32,
    pub work_width: u32,
    pub work_height: u32,
    pub scale_factor: f64,
}

/// Gather information about all currently connected monitors.
pub fn get_monitor_info() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None::<&HDC>,
            None,
            Some(enum_monitor),
            LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize),
        );
    }

    // If no monitor was detected as primary (should not happen with the GDI
    // flag, but mirrors the Tauri fallback), treat the monitor at (0,0), or the
    // first monitor, as primary.
    if !monitors.is_empty() && !monitors.iter().any(|m| m.is_primary) {
        let primary_idx = monitors
            .iter()
            .position(|m| m.x == 0 && m.y == 0)
            .unwrap_or(0);
        tracing::debug!(
            selected_monitor = %monitors[primary_idx].name,
            "No primary monitor flag - resolving primary monitor"
        );
        monitors[primary_idx].is_primary = true;
        monitors[primary_idx].label_key = "primary".to_string();
    }

    monitors
}

unsafe extern "system" fn enum_monitor(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _clip: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    // SAFETY: `get_monitor_info` passes a pointer to a live `Vec<MonitorInfo>`
    // and keeps it alive for the duration of `EnumDisplayMonitors`.
    let monitors = unsafe { &mut *(lparam.0 as *mut Vec<MonitorInfo>) };

    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(hmonitor, &mut info.monitorInfo) }.as_bool() {
        return BOOL(1);
    }

    let name = String::from_utf16_lossy(&info.szDevice)
        .trim_end_matches('\0')
        .to_string();
    let is_primary = info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0;

    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    let scale_factor = match unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } {
        Ok(()) => dpi_x as f64 / 96.0,
        Err(_) => 1.0,
    };

    let rc = info.monitorInfo.rcMonitor;
    let work = info.monitorInfo.rcWork;
    monitors.push(MonitorInfo {
        label_key: if is_primary {
            "primary".to_string()
        } else {
            sanitize_label(&name)
        },
        name,
        is_primary,
        x: rc.left,
        y: rc.top,
        width: rc.right.saturating_sub(rc.left).max(0) as u32,
        height: rc.bottom.saturating_sub(rc.top).max(0) as u32,
        work_x: work.left,
        work_y: work.top,
        work_width: work.right.saturating_sub(work.left).max(0) as u32,
        work_height: work.bottom.saturating_sub(work.top).max(0) as u32,
        scale_factor,
    });

    BOOL(1)
}

/// Compute physical pixel coordinates for an overlay window based on preset
/// position mode.
pub fn calculate_preset_position(
    mode: &str,
    mon: &MonitorInfo,
    scale: u32,
    show_vu: bool,
) -> Option<(i32, i32)> {
    if mode == "Custom" {
        return None;
    }

    let logical_w = if show_vu { scale + 30 } else { scale } as f64;
    let logical_h = scale as f64;
    let overlay_w = (logical_w * mon.scale_factor).round() as i32;
    let overlay_h = (logical_h * mon.scale_factor).round() as i32;

    let margin = (20.0 * mon.scale_factor).round() as i32;

    let mon_w = mon.width as i32;
    let mon_h = mon.height as i32;

    let x = match mode {
        "Top-Left" | "Center-Left" | "Bottom-Left" => mon.x + margin,
        "Top-Center" | "Center" | "Bottom-Center" => mon.x + (mon_w - overlay_w).max(0) / 2,
        "Top-Right" | "Center-Right" | "Bottom-Right" => mon.x + mon_w - overlay_w - margin,
        _ => return None,
    };

    let y = match mode {
        "Top-Left" | "Top-Center" | "Top-Right" => mon.y + margin,
        "Center-Left" | "Center" | "Center-Right" => mon.y + (mon_h - overlay_h).max(0) / 2,
        "Bottom-Left" | "Bottom-Center" | "Bottom-Right" => mon.y + mon_h - overlay_h - margin,
        _ => return None,
    };

    Some((x, y))
}

/// Clamp custom overlay coordinates within the target monitor's bounds,
/// ensuring the overlay never teleports across the screen or disappears off-edge.
pub fn clamp_custom_position(
    x: i32,
    y: i32,
    mon: &MonitorInfo,
    scale: u32,
    show_vu: bool,
) -> (i32, i32) {
    let logical_w = if show_vu { scale + 30 } else { scale } as f64;
    let logical_h = scale as f64;
    let overlay_w = (logical_w * mon.scale_factor).round() as i32;
    let overlay_h = (logical_h * mon.scale_factor).round() as i32;

    let mon_x_min = mon.x;
    let mon_y_min = mon.y;
    let max_x = (mon.x + mon.width as i32 - overlay_w).max(mon_x_min);
    let max_y = (mon.y + mon.height as i32 - overlay_h).max(mon_y_min);

    let clamped_x = x.clamp(mon_x_min, max_x);
    let clamped_y = y.clamp(mon_y_min, max_y);

    (clamped_x, clamped_y)
}

/// Write the computed physical coordinates for every preset overlay position.
///
/// Tauri's `sync_overlay_windows` did this before `update_config` persisted the
/// config; without it a preset mode could be saved with stale x/y and flip the
/// window on the next restart. `Custom` positions are left untouched.
pub fn normalize_preset_positions(config: &mut AppConfig, monitors: &[MonitorInfo]) {
    for monitor in monitors {
        let Some(overlay) = config.persistent_overlay.get_mut(&monitor.label_key) else {
            continue;
        };
        if let Some((x, y)) = calculate_preset_position(
            &overlay.position_mode,
            monitor,
            overlay.scale,
            overlay.show_vu,
        ) {
            overlay.x = x;
            overlay.y = y;
        }
    }
}

/// Ensure every connected monitor has per-monitor overlay and OSD config
/// entries, cloning the `"primary"` entry for new monitors.
///
/// Returns `true` when the config was modified and should be persisted.
pub fn ensure_monitor_entries(cfg: &mut AppConfig, monitors: &[MonitorInfo]) -> bool {
    let mut cfg_dirty = false;
    for mon in monitors {
        let key = &mon.label_key;
        if !cfg.persistent_overlay.contains_key(key) {
            let base = cfg
                .persistent_overlay
                .get("primary")
                .cloned()
                .unwrap_or_default();
            cfg.persistent_overlay.insert(key.clone(), base);
            cfg_dirty = true;
            tracing::info!(monitor = %key, "Created overlay config entry from primary");
        }
        if !cfg.osd.contains_key(key) {
            let base = cfg.osd.get("primary").cloned().unwrap_or_default();
            cfg.osd.insert(key.clone(), base);
            cfg_dirty = true;
            tracing::info!(monitor = %key, "Created OSD config entry from primary");
        }
    }
    cfg_dirty
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, label: &str, primary: bool, x: i32, scale: f64) -> MonitorInfo {
        MonitorInfo {
            name: name.to_string(),
            label_key: label.to_string(),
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
    fn test_sanitize_label() {
        assert_eq!(sanitize_label("\\\\.\\DISPLAY2"), "____DISPLAY2");
        assert_eq!(sanitize_label(""), "monitor");
        assert_eq!(sanitize_label("mon-1"), "mon-1");
        assert_eq!(sanitize_label(&"a".repeat(100)).len(), 64);
    }

    #[test]
    fn test_preset_positions_primary() {
        let mon = monitor("\\\\.\\DISPLAY1", "primary", true, 0, 1.0);
        for (mode, expected) in [
            ("Top-Left", (20, 20)),
            ("Top-Center", (910, 20)),
            ("Top-Right", (1800, 20)),
            ("Center-Left", (20, 490)),
            ("Center", (910, 490)),
            ("Center-Right", (1800, 490)),
            ("Bottom-Left", (20, 960)),
            ("Bottom-Center", (910, 960)),
            ("Bottom-Right", (1800, 960)),
        ] {
            assert_eq!(
                calculate_preset_position(mode, &mon, 100, false),
                Some(expected),
                "mode {mode}"
            );
        }
        assert_eq!(calculate_preset_position("Custom", &mon, 100, false), None);
        assert_eq!(calculate_preset_position("Nope", &mon, 100, false), None);
    }

    #[test]
    fn test_preset_positions_secondary_150_scale() {
        let mon = monitor("\\\\.\\DISPLAY2", "____DISPLAY2", false, 1920, 1.5);
        // 100 logical px at 150% = 150 physical px; margin 20 -> 30.
        assert_eq!(
            calculate_preset_position("Top-Left", &mon, 100, false),
            Some((1950, 30))
        );
        assert_eq!(
            calculate_preset_position("Center", &mon, 100, false),
            Some((2805, 465))
        );
        assert_eq!(
            calculate_preset_position("Bottom-Right", &mon, 100, false),
            Some((3660, 900))
        );
        // VU widens the overlay by 30 logical px (195 physical at 150%).
        assert_eq!(
            calculate_preset_position("Center", &mon, 100, true),
            Some((2782, 465))
        );
        assert_eq!(
            calculate_preset_position("Bottom-Right", &mon, 100, true),
            Some((3615, 900))
        );
    }

    #[test]
    fn test_clamp_custom_position_keeps_window_inside() {
        let mon = monitor("\\\\.\\DISPLAY1", "primary", true, 0, 1.0);
        assert_eq!(clamp_custom_position(-50, -10, &mon, 100, false), (0, 0));
        assert_eq!(
            clamp_custom_position(5000, 2000, &mon, 100, false),
            (1820, 980)
        );
        assert_eq!(
            clamp_custom_position(500, 400, &mon, 100, false),
            (500, 400)
        );

        let secondary = monitor("\\\\.\\DISPLAY2", "____DISPLAY2", false, 1920, 1.5);
        // Below the secondary's origin -> pinned to its top-left.
        assert_eq!(
            clamp_custom_position(1000, 5000, &secondary, 100, false),
            (1920, 930)
        );
        assert_eq!(
            clamp_custom_position(9999, 9999, &secondary, 100, true),
            (3645, 930)
        );
    }

    #[test]
    fn test_normalize_preset_positions() {
        let mut cfg = AppConfig::default();
        let primary = monitor("\\\\.\\DISPLAY1", "primary", true, 0, 1.0);
        cfg.persistent_overlay.get_mut("primary").unwrap().position_mode = "Top-Left".into();
        cfg.persistent_overlay.get_mut("primary").unwrap().x = 1;
        cfg.persistent_overlay.get_mut("primary").unwrap().y = 2;

        normalize_preset_positions(&mut cfg, std::slice::from_ref(&primary));
        assert_eq!(cfg.persistent_overlay["primary"].x, 20);
        assert_eq!(cfg.persistent_overlay["primary"].y, 20);

        // Custom coordinates are preserved.
        let overlay = cfg.persistent_overlay.get_mut("primary").unwrap();
        overlay.position_mode = "Custom".into();
        overlay.x = 123;
        overlay.y = 456;
        normalize_preset_positions(&mut cfg, std::slice::from_ref(&primary));
        assert_eq!(cfg.persistent_overlay["primary"].x, 123);
        assert_eq!(cfg.persistent_overlay["primary"].y, 456);
    }

    #[test]
    fn test_ensure_monitor_entries() {
        let mut cfg = AppConfig::default();
        let monitors = vec![
            monitor("\\\\.\\DISPLAY1", "primary", true, 0, 1.0),
            monitor("\\\\.\\DISPLAY2", "____DISPLAY2", false, 1920, 1.5),
        ];

        assert!(ensure_monitor_entries(&mut cfg, &monitors));
        assert!(cfg.persistent_overlay.contains_key("____DISPLAY2"));
        assert!(cfg.osd.contains_key("____DISPLAY2"));
        // New entries inherit from "primary".
        assert_eq!(
            cfg.persistent_overlay["____DISPLAY2"].scale,
            cfg.persistent_overlay["primary"].scale
        );
        assert_eq!(
            cfg.osd["____DISPLAY2"].duration,
            cfg.osd["primary"].duration
        );

        // Nothing left to add.
        assert!(!ensure_monitor_entries(&mut cfg, &monitors));
    }
}
