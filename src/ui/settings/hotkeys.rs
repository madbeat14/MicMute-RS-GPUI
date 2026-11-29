//! Hotkeys tab: mode switch, key rows, recording and clearing.

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _,
    button::Button,
    radio::{Radio, RadioGroup},
    select::{SearchableVec, Select, SelectState},
};
use gpui_kit::*;

use super::SettingsView;
use super::widgets::{self, ChoiceItem};
use crate::core::config::AppConfig;

/// Common keys first, exactly like `COMMON_KEYS` in `hotkey-ui.js`.
const COMMON_KEYS: &[(u32, &str)] = &[
    (0xB3, "Media Play/Pause"),
    (0x70, "F1"),
    (0x71, "F2"),
    (0x72, "F3"),
    (0x73, "F4"),
    (0x74, "F5"),
    (0x75, "F6"),
    (0x76, "F7"),
    (0x77, "F8"),
    (0x78, "F9"),
    (0x79, "F10"),
    (0x7A, "F11"),
    (0x7B, "F12"),
    (0x20, "Space"),
    (0x0D, "Enter"),
    (0xAD, "Volume Mute"),
    (0xAE, "Volume Down"),
    (0xAF, "Volume Up"),
];

/// Row order used by the settings view and the select arrays.
pub(crate) const ROW_KEYS: [&str; 3] = ["toggle", "mute", "unmute"];

fn row_index(key: &str) -> usize {
    match key {
        "mute" => 1,
        "unmute" => 2,
        _ => 0,
    }
}

/// Options for one hotkey row: the Tauri `COMMON_KEYS`, then a custom entry for
/// the current VK when it is not one of them. `vk == 0` means "None".
pub fn hotkey_choices(vk: u32, name: Option<&str>) -> Vec<ChoiceItem> {
    let mut items: Vec<ChoiceItem> = COMMON_KEYS
        .iter()
        .map(|(value, name)| widgets::choice(value.to_string(), *name))
        .collect();
    if vk != 0 && !COMMON_KEYS.iter().any(|(known, _)| *known == vk) {
        let title = name.map(str::to_string).unwrap_or_else(|| vk_name(vk));
        items.push(widgets::choice(vk.to_string(), title));
    }
    items
}

/// Index selected by [`hotkey_choices`], or `None` for VK 0.
pub fn hotkey_choice_index(vk: u32) -> Option<usize> {
    if vk == 0 {
        return None;
    }
    COMMON_KEYS
        .iter()
        .position(|(known, _)| *known == vk)
        .or(Some(COMMON_KEYS.len()))
}

fn hotkey_name(config: &AppConfig, key: &str) -> Option<String> {
    config
        .hotkey
        .get(key)
        .and_then(|value| value.get("name"))
        .and_then(|name| name.as_str())
        .map(str::to_string)
}

/// `VK_NAMES` from `hotkey-ui.js`.
const VK_NAMES: &[(u32, &str)] = &[
    (0x08, "Backspace"),
    (0x09, "Tab"),
    (0x0D, "Enter"),
    (0x10, "Shift"),
    (0x11, "Ctrl"),
    (0x12, "Alt"),
    (0x13, "Pause"),
    (0x14, "Caps Lock"),
    (0x1B, "Escape"),
    (0x20, "Space"),
    (0x21, "Page Up"),
    (0x22, "Page Down"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x2C, "Print Screen"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
    (0x5B, "Left Win"),
    (0x5C, "Right Win"),
    (0x5D, "Menu"),
    (0x6A, "Numpad *"),
    (0x6B, "Numpad +"),
    (0x6D, "Numpad -"),
    (0x6E, "Numpad ."),
    (0x6F, "Numpad /"),
    (0x90, "Num Lock"),
    (0x91, "Scroll Lock"),
    (0xA0, "Left Shift"),
    (0xA1, "Right Shift"),
    (0xA2, "Left Ctrl"),
    (0xA3, "Right Ctrl"),
    (0xA4, "Left Alt"),
    (0xA5, "Right Alt"),
    (0xBA, ";"),
    (0xBB, "="),
    (0xBC, ","),
    (0xBD, "-"),
    (0xBE, "."),
    (0xBF, "/"),
    (0xC0, "`"),
    (0xDB, "["),
    (0xDC, "\\"),
    (0xDD, "]"),
    (0xDE, "'"),
];

/// Verbatim port of `vkToName` in `hotkey-ui.js` (the name Tauri saved).
pub fn vk_name(vk: u32) -> String {
    if let Some((_, name)) = COMMON_KEYS.iter().find(|(value, _)| *value == vk) {
        return (*name).to_string();
    }
    if (0x41..=0x5A).contains(&vk) {
        return char::from_u32(vk).unwrap_or('?').to_string();
    }
    if (0x30..=0x39).contains(&vk) {
        return (vk - 0x30).to_string();
    }
    if (0x60..=0x69).contains(&vk) {
        return format!("Numpad {}", vk - 0x60);
    }
    if (0x70..=0x87).contains(&vk) {
        return format!("F{}", vk - 0x70 + 1);
    }
    if let Some((_, name)) = VK_NAMES.iter().find(|(value, _)| *value == vk) {
        return (*name).to_string();
    }
    format!("Key 0x{vk:02X}")
}

/// Rows shown for a hotkey mode.
pub fn hotkey_keys(mode: &str) -> Vec<&'static str> {
    if mode == "separate" {
        vec!["mute", "unmute"]
    } else {
        vec!["toggle"]
    }
}

/// The `{vk, name}` JSON the Tauri UI stored for a recorded key. Clearing uses
/// the explicit `"None"` name Tauri wrote (`vkToName(0)` itself is `Key 0x00`).
pub fn hotkey_value(vk: u32) -> serde_json::Value {
    let name = if vk == 0 {
        "None".to_string()
    } else {
        vk_name(vk)
    };
    serde_json::json!({ "vk": vk, "name": name })
}

pub fn hotkey_vk(config: &AppConfig, key: &str) -> u32 {
    config
        .hotkey
        .get(key)
        .and_then(|value| value.get("vk"))
        .and_then(|value| value.as_u64())
        .unwrap_or(0) as u32
}

#[derive(Clone, Debug)]
pub struct Recording {
    pub key: String,
    pub generation: u64,
}

pub struct HotkeysTab {
    pub recording: Option<Recording>,
    pub generation: super::widgets::Debounce,
    /// One select per row key, created once (not per render).
    pub selects: [Entity<SelectState<SearchableVec<ChoiceItem>>>; 3],
    /// Last applied (vk, name) per row, to avoid rebuilding unchanged items.
    last: [Option<(u32, String)>; 3],
}

impl HotkeysTab {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            recording: None,
            generation: super::widgets::Debounce::default(),
            selects: std::array::from_fn(|_| widgets::new_select(Vec::new(), None, window, cx)),
            last: std::array::from_fn(|_| None),
        }
    }

    /// Keep each row's select in sync with the draft. `set_selected_index`
    /// does not emit `Confirm`, so this never schedules a save.
    pub fn apply(&mut self, draft: &AppConfig, window: &mut Window, cx: &mut App) {
        for key in ROW_KEYS {
            let index = row_index(key);
            let vk = hotkey_vk(draft, key);
            let name = hotkey_name(draft, key).unwrap_or_else(|| vk_name(vk));
            let selected = hotkey_choice_index(vk);
            let unchanged = self.last[index]
                .as_ref()
                .is_some_and(|(last_vk, last_name)| *last_vk == vk && *last_name == name);
            if unchanged {
                widgets::set_select_optional_index(&self.selects[index], selected, window, cx);
            } else {
                widgets::set_select_items_optional(
                    &self.selects[index],
                    hotkey_choices(vk, Some(&name)),
                    selected,
                    window,
                    cx,
                );
                self.last[index] = Some((vk, name));
            }
        }
    }

    pub fn select(&self, key: &str) -> &Entity<SelectState<SearchableVec<ChoiceItem>>> {
        &self.selects[row_index(key)]
    }

    pub fn render(&mut self, draft: &mut AppConfig, cx: &mut Context<SettingsView>) -> AnyElement {
        let theme = cx.theme();
        let mode = draft.hotkey_mode.clone();
        let mut rows = div().flex().flex_col().gap_2().w_full();

        for key in hotkey_keys(&mode) {
            let label = match key {
                "toggle" => "Toggle",
                "mute" => "Mute",
                _ => "Unmute",
            };
            let recording_this = self
                .recording
                .as_ref()
                .is_some_and(|recording| recording.key == key);
            let record_label = if recording_this { "Cancel" } else { "Record" };

            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(70.))
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(format!("{label}:")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Select::new(self.select(key)).w_full().placeholder("None")),
                    )
                    .child(
                        Button::new(SharedString::from(format!("record-{key}")))
                            .small()
                            .label(record_label)
                            .on_click(cx.listener({
                                let key = key.to_string();
                                move |view, _event: &ClickEvent, _window, cx| {
                                    view.toggle_hotkey_recording(key.clone(), cx);
                                }
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("clear-{key}")))
                            .small()
                            .label("Clear")
                            .on_click(cx.listener({
                                let key = key.to_string();
                                move |view, _event: &ClickEvent, _window, cx| {
                                    view.clear_hotkey(&key, cx);
                                }
                            })),
                    ),
            );
        }

        if let Some(recording) = &self.recording {
            rows = rows.child(div().text_xs().text_color(theme.primary).child(format!(
                "Recording \"{}\"… press a key (10 s timeout).",
                recording.key
            )));
        }

        let mut body = div().flex().flex_col().gap_3();
        body = body.child(
            RadioGroup::new("hotkey-mode")
                .children([
                    Radio::new("hotkey-toggle").label("Single Toggle Key"),
                    Radio::new("hotkey-separate").label("Separate Mute/Unmute Keys"),
                ])
                .selected_index(Some(if mode == "separate" { 1 } else { 0 }))
                .on_change(cx.listener(|view, index, _window, cx| {
                    view.set_hotkey_mode(if *index == 1 { "separate" } else { "toggle" }, cx);
                })),
        );
        body = body.child(rows);
        body.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        COMMON_KEYS, hotkey_choice_index, hotkey_choices, hotkey_keys, hotkey_value, vk_name,
    };

    #[test]
    fn hotkey_choices_append_custom_vk_once() {
        let items = hotkey_choices(0x41, Some("Letter A"));
        assert_eq!(items.len(), COMMON_KEYS.len() + 1);
        // COMMON_KEYS keep their exact order/labels.
        for (item, (vk, name)) in items.iter().zip(COMMON_KEYS) {
            assert_eq!(item.value, vk.to_string());
            assert_eq!(item.title.as_ref(), *name);
        }
        // The custom VK is the last entry and appears exactly once.
        let custom = items.last().expect("custom entry");
        assert_eq!(custom.value, "65");
        assert_eq!(custom.title.as_ref(), "Letter A");
        assert_eq!(items.iter().filter(|item| item.value == "65").count(), 1);
        assert_eq!(hotkey_choice_index(0x41), Some(COMMON_KEYS.len()));
    }

    #[test]
    fn hotkey_choices_do_not_duplicate_common_vk() {
        let items = hotkey_choices(0x70, Some("F1"));
        assert_eq!(items.len(), COMMON_KEYS.len());
        assert_eq!(items.iter().filter(|item| item.value == "112").count(), 1);
        assert_eq!(hotkey_choice_index(0x70), Some(1));
        assert_eq!(hotkey_choice_index(0), None);
        // VK 0 is "None" via the select placeholder, not an extra item.
        assert_eq!(hotkey_choices(0, Some("None")).len(), COMMON_KEYS.len());
    }

    #[test]
    fn hotkey_rows_follow_mode() {
        assert!(hotkey_keys("toggle") == ["toggle"]);
        assert!(hotkey_keys("separate") == ["mute", "unmute"]);
        assert!(hotkey_keys("anything-else") == ["toggle"]);
    }

    #[test]
    fn recorded_hotkey_json_matches_tauri_ui() {
        // hotkey-ui.js: window.config.hotkey[key] = { vk, name: vkToName(vk) }.
        let f9: serde_json::Value =
            serde_json::from_str(r#"{"vk":120,"name":"F9"}"#).expect("valid JSON");
        assert_eq!(hotkey_value(0x78), f9);
        let media: serde_json::Value =
            serde_json::from_str(r#"{"vk":179,"name":"Media Play/Pause"}"#).expect("valid JSON");
        assert_eq!(hotkey_value(0xB3), media);
        // The existing config in this machine's Tauri file parses equal regardless
        // of key order.
        let from_tauri: serde_json::Value =
            serde_json::from_str(r#"{"name":"F9","vk":120}"#).expect("valid JSON");
        assert_eq!(hotkey_value(0x78), from_tauri);
        assert_eq!(vk_name(0x1B), "Escape");
        assert_eq!(vk_name(0xA2), "Left Ctrl");
        assert_eq!(vk_name(0x21), "Page Up");
        assert_eq!(vk_name(0x60), "Numpad 0");
        assert_eq!(vk_name(0x30), "0");
        assert_eq!(vk_name(0x1F), "Key 0x1F");
        let cleared: serde_json::Value =
            serde_json::from_str(r#"{"vk":0,"name":"None"}"#).expect("valid JSON");
        assert_eq!(hotkey_value(0), cleared);
    }
}
