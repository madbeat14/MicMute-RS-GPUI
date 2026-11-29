//! Overlay, OSD, settings and About windows.
//!
//! One transparent pop-up per monitor (max two, primary first), keyed by
//! [`crate::monitors::MonitorInfo::label_key`]. Views only observe
//! [`crate::model::MicModel`]; window lifecycle and Win32 geometry live in
//! [`windows::WindowManager`]. [`settings`] holds the six-tab settings window
//! and [`about`] the lazily created About window.

use gpui_kit::{Hsla, rgba};

pub mod about;
pub mod osd;
pub mod overlay;
pub mod settings;
pub mod windows;

/// Keep in sync with the Tauri app's two static overlay/OSD window labels.
pub const MAX_MONITOR_WINDOWS: usize = 2;

/// Whether the icon should be black (dark) for this theme/background.
pub fn icon_is_dark(theme: &str, background_light: bool) -> bool {
    match theme {
        "Dark" => true,
        "Light" => false,
        _ => background_light,
    }
}

/// Mic SVG for a mute state and overlay/OSD theme.
///
/// Mirrors `overlay.js` / `osd.js`: `"Dark"` means a black icon, `"Light"` a
/// white icon, and `"Auto"` uses black when the sampled background is light.
pub fn icon_path(muted: bool, theme: &str, background_light: bool) -> &'static str {
    match (muted, icon_is_dark(theme, background_light)) {
        (true, true) => "mic_muted_black.svg",
        (true, false) => "mic_muted_white.svg",
        (false, true) => "mic_black.svg",
        (false, false) => "mic_white.svg",
    }
}

/// Tint for [`icon_path`]. GPUI rasterizes SVGs as alpha masks and paints them
/// with the text colour, so this is what makes the icon black or white.
pub fn icon_color(theme: &str, background_light: bool) -> Hsla {
    if icon_is_dark(theme, background_light) {
        rgba(0x000000ff).into()
    } else {
        rgba(0xffffffff).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_choice_matches_overlay_and_osd_js() {
        // Explicit themes win over the sampled background.
        assert_eq!(icon_path(false, "Dark", false), "mic_black.svg");
        assert_eq!(icon_path(true, "Dark", false), "mic_muted_black.svg");
        assert_eq!(icon_path(false, "Light", true), "mic_white.svg");
        assert_eq!(icon_path(true, "Light", true), "mic_muted_white.svg");

        // Auto: overlay.js uses is_background_light, osd.js uses isSystemLight.
        assert_eq!(icon_path(false, "Auto", true), "mic_black.svg");
        assert_eq!(icon_path(true, "Auto", true), "mic_muted_black.svg");
        assert_eq!(icon_path(false, "Auto", false), "mic_white.svg");
        assert_eq!(icon_path(true, "Auto", false), "mic_muted_white.svg");

        // Unknown theme is treated like Auto.
        assert_eq!(icon_path(false, "nonsense", true), "mic_black.svg");
    }

    #[test]
    fn icon_color_follows_the_theme() {
        let dark = icon_color("Dark", false);
        assert_eq!((dark.l, dark.a), (0.0, 1.0));
        let light = icon_color("Light", true);
        assert_eq!((light.l, light.a), (1.0, 1.0));
        assert_eq!(icon_color("Auto", true).l, 0.0);
        assert_eq!(icon_color("Auto", false).l, 1.0);
    }
}
