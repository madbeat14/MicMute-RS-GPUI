//! Shared settings widgets, pure config helpers and their tests.

use gpui_kit::component::{
    ActiveTheme as _, IndexPath,
    searchable_list::SearchableListItem,
    select::{SearchableVec, SelectState},
    slider::{Slider, SliderState},
};
use gpui_kit::*;

use crate::core::config::{AppConfig, BeepConfig, OsdConfig, OverlayConfig};
use crate::monitors::MonitorInfo;

/// Position presets from `index.html` (`#sel-overlay-pos`).
pub const OVERLAY_POSITIONS: [&str; 10] = [
    "Custom",
    "Top-Left",
    "Top-Center",
    "Top-Right",
    "Center-Left",
    "Center",
    "Center-Right",
    "Bottom-Left",
    "Bottom-Center",
    "Bottom-Right",
];

/// Icon theme choices from `index.html`.
pub const THEMES: [&str; 3] = ["Auto", "Dark", "Light"];

/// OSD position choices from `index.html` (`#sel-osd-pos`).
pub const OSD_POSITIONS: [&str; 3] = ["Top", "Center", "Bottom"];

/// A string value with a display label, used by every Select in the settings UI.
#[derive(Clone, Debug)]
pub struct ChoiceItem {
    pub value: String,
    pub title: SharedString,
}

impl SearchableListItem for ChoiceItem {
    type Value = String;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &String {
        &self.value
    }
}

pub fn choice(value: impl Into<String>, title: impl Into<SharedString>) -> ChoiceItem {
    ChoiceItem {
        value: value.into(),
        title: title.into(),
    }
}

/// One `ChoiceItem` per string, using the string for both value and label.
pub fn string_items(values: &[&str]) -> Vec<ChoiceItem> {
    values.iter().map(|value| choice(*value, *value)).collect()
}

/// Create a Select state over [`ChoiceItem`]s.
pub fn new_select(
    items: Vec<ChoiceItem>,
    selected: Option<usize>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SelectState<SearchableVec<ChoiceItem>>> {
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(items),
            selected.map(IndexPath::new),
            window,
            cx,
        )
    })
}

/// Replace a Select's items and selection without recreating the state entity.
pub fn set_select_items(
    state: &Entity<SelectState<SearchableVec<ChoiceItem>>>,
    items: Vec<ChoiceItem>,
    selected: usize,
    window: &mut Window,
    cx: &mut App,
) {
    set_select_items_optional(state, items, Some(selected), window, cx);
}

/// Replace a Select's items and selection, allowing "no selection" (used for
/// the hotkey "None" value).
pub fn set_select_items_optional(
    state: &Entity<SelectState<SearchableVec<ChoiceItem>>>,
    items: Vec<ChoiceItem>,
    selected: Option<usize>,
    window: &mut Window,
    cx: &mut App,
) {
    state.update(cx, |state, cx| {
        state.set_items(SearchableVec::new(items), window, cx);
    });
    set_select_optional_index(state, selected, window, cx);
}

pub fn set_select_index(
    state: &Entity<SelectState<SearchableVec<ChoiceItem>>>,
    index: usize,
    window: &mut Window,
    cx: &mut App,
) {
    set_select_optional_index(state, Some(index), window, cx);
}

pub fn set_select_optional_index(
    state: &Entity<SelectState<SearchableVec<ChoiceItem>>>,
    index: Option<usize>,
    window: &mut Window,
    cx: &mut App,
) {
    state.update(cx, |state, cx| {
        state.set_selected_index(index.map(IndexPath::new), window, cx);
    });
}

/// Monitor text matching `rebuildMonitorSelects` in `main.js`.
pub fn monitor_label(monitor: &MonitorInfo) -> String {
    if monitor.is_primary {
        format!(
            "{} (Primary) - {}×{}",
            monitor.name, monitor.width, monitor.height
        )
    } else {
        format!("{} - {}×{}", monitor.name, monitor.width, monitor.height)
    }
}

/// Select items (value = config `label_key`) and keys, in monitor order.
pub fn monitor_items(monitors: &[MonitorInfo]) -> Vec<ChoiceItem> {
    monitors
        .iter()
        .map(|monitor| choice(monitor.label_key.clone(), monitor_label(monitor)))
        .collect()
}

/// The key a monitor tab should select: the primary, else the first monitor.
pub fn default_monitor_key(monitors: &[MonitorInfo]) -> String {
    monitors
        .iter()
        .find(|monitor| monitor.is_primary)
        .or_else(|| monitors.first())
        .map(|monitor| monitor.label_key.clone())
        .unwrap_or_else(|| "primary".to_string())
}

/// Select items for the primary device list: the default entry plus every device.
pub fn device_items(devices: &[(String, String)]) -> Vec<ChoiceItem> {
    let mut items = Vec::with_capacity(devices.len() + 1);
    items.push(choice("", "Default Windows Device"));
    for (id, name) in devices {
        items.push(choice(id.clone(), name.clone()));
    }
    items
}

/// Index of the selected device (the empty value is "Default Windows Device").
pub fn device_index(device_id: Option<&str>, items: &[ChoiceItem]) -> usize {
    let value = device_id.unwrap_or("");
    items
        .iter()
        .position(|item| item.value == value)
        .unwrap_or(0)
}

/// Defaults shown in the Overlay tab for a monitor without a stored entry
/// (`OVERLAY_UI_DEFAULTS` in `main.js`).
pub fn overlay_defaults() -> OverlayConfig {
    OverlayConfig {
        enabled: false,
        show_vu: false,
        opacity: 80,
        x: 100,
        y: 100,
        position_mode: "Custom".to_string(),
        locked: false,
        sensitivity: 5,
        device_id: None,
        scale: 100,
        theme: "Auto".to_string(),
    }
}

/// Defaults shown in the OSD tab for a monitor without a stored entry
/// (`OSD_UI_DEFAULTS` in `main.js`).
pub fn osd_defaults() -> OsdConfig {
    OsdConfig {
        enabled: false,
        duration: 1500,
        position: "Bottom".to_string(),
        size: 150,
        opacity: 80,
        theme: "Auto".to_string(),
    }
}

/// Get or create the overlay entry for `key`, positioned on its monitor
/// (`ensureOverlayConfigForMonitor` in `main.js`).
pub fn ensure_overlay<'a>(
    config: &'a mut AppConfig,
    key: &str,
    monitors: &[MonitorInfo],
) -> &'a mut OverlayConfig {
    let monitor = monitors.iter().find(|monitor| monitor.label_key == key);
    config
        .persistent_overlay
        .entry(key.to_string())
        .or_insert_with(|| {
            let mut defaults = overlay_defaults();
            if let Some(monitor) = monitor {
                defaults.x = monitor.x + 100;
                defaults.y = monitor.y + 100;
            }
            defaults
        })
}

/// Get or create the OSD entry for `key` (`ensureOsdConfigForMonitor`).
pub fn ensure_osd<'a>(config: &'a mut AppConfig, key: &str) -> &'a mut OsdConfig {
    config
        .osd
        .entry(key.to_string())
        .or_insert_with(osd_defaults)
}

/// Scale for a non-primary monitor, proportional to its logical height
/// (`btn-sync-overlay-size` in `main.js`).
pub fn synced_overlay_scale(primary: &MonitorInfo, other: &MonitorInfo, primary_scale: u32) -> u32 {
    let primary_height = primary.height as f64 / primary.scale_factor;
    let other_height = other.height as f64 / other.scale_factor;
    if primary_height <= 0.0 {
        return primary_scale;
    }
    (primary_scale as f64 * other_height / primary_height).round() as u32
}

/// Size for a non-primary monitor, proportional to its logical height
/// (`btn-sync-osd-size` in `main.js`).
pub fn synced_osd_size(primary: &MonitorInfo, other: &MonitorInfo, primary_size: u32) -> u32 {
    let primary_height = primary.height as f64 / primary.scale_factor;
    let other_height = other.height as f64 / other.scale_factor;
    if primary_height <= 0.0 {
        return primary_size;
    }
    (primary_size as f64 * other_height / primary_height).round() as u32
}

/// Copy the primary overlay's scale to every other monitor. Returns `false`
/// when there is nothing to sync (fewer than two monitors or no primary entry).
pub fn sync_overlay_sizes(config: &mut AppConfig, monitors: &[MonitorInfo]) -> bool {
    if monitors.len() < 2 {
        return false;
    }
    let Some(primary) = monitors
        .iter()
        .find(|monitor| monitor.is_primary)
        .or_else(|| monitors.first())
    else {
        return false;
    };
    let Some(primary_entry) = config.persistent_overlay.get("primary").cloned() else {
        return false;
    };
    for monitor in monitors {
        if monitor.is_primary {
            continue;
        }
        let synced = synced_overlay_scale(primary, monitor, primary_entry.scale);
        config
            .persistent_overlay
            .entry(monitor.label_key.clone())
            .or_insert_with(|| primary_entry.clone())
            .scale = synced;
    }
    true
}

/// Copy the primary OSD's size to every other monitor.
pub fn sync_osd_sizes(config: &mut AppConfig, monitors: &[MonitorInfo]) -> bool {
    if monitors.len() < 2 {
        return false;
    }
    let Some(primary) = monitors
        .iter()
        .find(|monitor| monitor.is_primary)
        .or_else(|| monitors.first())
    else {
        return false;
    };
    let Some(primary_entry) = config.osd.get("primary").cloned() else {
        return false;
    };
    for monitor in monitors {
        if monitor.is_primary {
            continue;
        }
        let synced = synced_osd_size(primary, monitor, primary_entry.size);
        config
            .osd
            .entry(monitor.label_key.clone())
            .or_insert_with(|| primary_entry.clone())
            .size = synced;
    }
    true
}

/// Beep fields, for validation and input wiring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeepField {
    Freq,
    Duration,
    Count,
}

/// Same bounds as `AppConfig::validate` in `core/config.rs`.
pub fn clamp_beep(field: BeepField, value: u32) -> u32 {
    match field {
        BeepField::Freq => value.clamp(20, 20_000),
        BeepField::Duration => value.clamp(10, 5_000),
        BeepField::Count => value.clamp(1, 10),
    }
}

/// Default beep values used by `applyConfigToUI` when an entry is missing.
pub fn default_beep(mode: &str) -> BeepConfig {
    if mode == "mute" {
        BeepConfig {
            freq: 650,
            duration: 180,
            count: 2,
        }
    } else {
        BeepConfig {
            freq: 700,
            duration: 200,
            count: 1,
        }
    }
}

/// VU bar fill fraction, ported from `updateVU` in `ui-helpers.js`.
pub fn vu_fraction(peak: f32, sensitivity_percent: u32) -> f32 {
    let threshold = (sensitivity_percent as f32 / 100.0).clamp(0.0, 1.0);
    if peak < threshold || threshold >= 1.0 {
        return 0.0;
    }
    let above = (peak - threshold) / (1.0 - threshold);
    (above * 10.0).min(1.0).sqrt().clamp(0.0, 1.0)
}

/// Generation counter for the 300 ms save debounce (same idea as the OSD timer).
#[derive(Default, Debug)]
pub struct Debounce {
    generation: u64,
}

impl Debounce {
    pub fn begin(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.generation
    }

    pub fn is_current(&self, generation: u64) -> bool {
        self.generation == generation
    }
}

// MARK: UI helpers

pub fn field_label(text: &str, cx: &App) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
        .child(text.to_string())
}

pub fn section_card(title: &str, body: impl IntoElement, cx: &App) -> AnyElement {
    let theme = cx.theme();
    div()
        .w_full()
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .overflow_hidden()
        .child(
            div()
                .px(px(14.))
                .py(px(10.))
                .border_b_1()
                .border_color(theme.border)
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.foreground)
                .child(title.to_string()),
        )
        .child(div().px(px(14.)).py(px(12.)).child(body))
        .into_any_element()
}

/// Dim a sub-option block whose controls are individually disabled, matching
/// the Tauri `pointer-events: none` appearance.
pub fn dim_disabled(enabled: bool, content: impl IntoElement) -> AnyElement {
    div()
        .opacity(if enabled { 1.0 } else { 0.4 })
        .child(content)
        .into_any_element()
}

pub fn toggle_row(label: &str, control: impl IntoElement) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(div().text_sm().child(label.to_string()))
        .child(control)
        .into_any_element()
}

pub fn slider_row(
    label: &str,
    value: impl Into<String>,
    state: &Entity<SliderState>,
    disabled: bool,
    cx: &App,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(field_label(label, cx))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().foreground)
                        .child(value.into()),
                ),
        )
        .child(Slider::new(state).w_full().disabled(disabled))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{
        BeepField, Debounce, clamp_beep, default_monitor_key, monitor_label, sync_osd_sizes,
        sync_overlay_sizes, synced_osd_size, synced_overlay_scale, vu_fraction,
    };
    use crate::core::config::AppConfig;
    use crate::monitors::MonitorInfo;

    fn monitor(name: &str, primary: bool, x: i32, height: u32, scale: f64) -> MonitorInfo {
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
            height,
            work_x: x,
            work_y: 0,
            work_width: 1920,
            work_height: height.saturating_sub(40),
            scale_factor: scale,
        }
    }

    #[test]
    fn monitor_labels_match_main_js() {
        let primary = monitor("\\\\.\\DISPLAY1", true, 0, 1080, 1.0);
        let secondary = monitor("\\\\.\\DISPLAY2", false, 1920, 1080, 1.0);
        assert_eq!(
            monitor_label(&primary),
            "\\\\.\\DISPLAY1 (Primary) - 1920×1080"
        );
        assert_eq!(monitor_label(&secondary), "\\\\.\\DISPLAY2 - 1920×1080");
        assert_eq!(
            default_monitor_key(&[secondary.clone(), primary.clone()]),
            "primary"
        );
        assert_eq!(
            default_monitor_key(std::slice::from_ref(&secondary)),
            "____DISPLAY2"
        );
    }

    #[test]
    fn beep_clamps_match_config_validate() {
        assert_eq!(clamp_beep(BeepField::Freq, 0), 20);
        assert_eq!(clamp_beep(BeepField::Freq, 50_000), 20_000);
        assert_eq!(clamp_beep(BeepField::Freq, 650), 650);
        assert_eq!(clamp_beep(BeepField::Duration, 0), 10);
        assert_eq!(clamp_beep(BeepField::Duration, 9_000), 5_000);
        assert_eq!(clamp_beep(BeepField::Duration, 180), 180);
        assert_eq!(clamp_beep(BeepField::Count, 0), 1);
        assert_eq!(clamp_beep(BeepField::Count, 50), 10);
        assert_eq!(clamp_beep(BeepField::Count, 2), 2);
    }

    #[test]
    fn overlay_size_sync_matches_main_js() {
        // The user's real monitors: 2560x1440 primary, 1080p secondary at 100%.
        let primary = monitor("\\\\.\\DISPLAY1", true, 0, 1440, 1.0);
        let secondary = monitor("\\\\.\\DISPLAY2", false, 2560, 1080, 1.0);
        assert_eq!(synced_overlay_scale(&primary, &secondary, 36), 27);
        assert_eq!(synced_osd_size(&primary, &secondary, 90), 68);

        // A 150% secondary uses its logical height (1080 / 1.5 = 720).
        let hidpi = monitor("\\\\.\\DISPLAY2", false, 1920, 1080, 1.5);
        assert_eq!(synced_overlay_scale(&primary, &hidpi, 36), 18);
        assert_eq!(synced_osd_size(&primary, &hidpi, 150), 75);

        let mut config = AppConfig::default();
        config.persistent_overlay.get_mut("primary").unwrap().scale = 36;
        config.osd.get_mut("primary").unwrap().size = 90;
        assert!(sync_overlay_sizes(
            &mut config,
            &[primary.clone(), secondary.clone()]
        ));
        assert!(sync_osd_sizes(
            &mut config,
            &[primary.clone(), secondary.clone()]
        ));
        assert_eq!(config.persistent_overlay["primary"].scale, 36);
        assert_eq!(config.persistent_overlay["____DISPLAY2"].scale, 27);
        assert_eq!(config.osd["primary"].size, 90);
        assert_eq!(config.osd["____DISPLAY2"].size, 68);
        // A single monitor cannot be synced.
        assert!(!sync_overlay_sizes(&mut config, &[primary]));
    }

    #[test]
    fn debounce_generation_ignores_stale_timers() {
        let mut debounce = Debounce::default();
        let first = debounce.begin();
        assert!(debounce.is_current(first));
        let second = debounce.begin();
        assert!(!debounce.is_current(first));
        assert!(debounce.is_current(second));
    }

    #[test]
    fn vu_fraction_matches_ui_helpers() {
        assert_eq!(vu_fraction(0.0, 5), 0.0);
        assert_eq!(vu_fraction(0.04, 5), 0.0);
        let mid = vu_fraction(0.10, 5);
        assert!(mid > 0.7 && mid < 0.75, "mid = {mid}");
        assert_eq!(vu_fraction(1.0, 5), 1.0);
    }
}
