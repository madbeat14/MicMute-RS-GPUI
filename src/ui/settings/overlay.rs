//! Overlay tab: per-monitor persistent overlay settings.

use gpui_kit::component::{
    Disableable as _, Sizable as _,
    button::Button,
    select::{SearchableVec, Select, SelectState},
    slider::SliderState,
    switch::Switch,
};
use gpui_kit::*;

use super::SettingsView;
use super::widgets::{self, ChoiceItem, OVERLAY_POSITIONS, THEMES};
use crate::core::config::{AppConfig, OverlayConfig};
use crate::monitors::MonitorInfo;

/// Numeric overlay fields edited by the settings sliders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayField {
    Scale,
    Opacity,
    Sensitivity,
}

impl OverlayField {
    pub fn value(self, overlay: &OverlayConfig) -> u32 {
        match self {
            OverlayField::Scale => overlay.scale,
            OverlayField::Opacity => overlay.opacity as u32,
            OverlayField::Sensitivity => overlay.sensitivity,
        }
    }

    pub fn set(self, overlay: &mut OverlayConfig, value: u32) {
        match self {
            OverlayField::Scale => overlay.scale = value,
            OverlayField::Opacity => overlay.opacity = value.min(100) as u8,
            OverlayField::Sensitivity => overlay.sensitivity = value,
        }
    }
}

pub struct OverlayTab {
    pub monitor_select: Entity<SelectState<SearchableVec<ChoiceItem>>>,
    pub position_select: Entity<SelectState<SearchableVec<ChoiceItem>>>,
    pub theme_select: Entity<SelectState<SearchableVec<ChoiceItem>>>,
    pub scale: Entity<SliderState>,
    pub opacity: Entity<SliderState>,
    pub sensitivity: Entity<SliderState>,
    items: Vec<ChoiceItem>,
    pub monitors: Vec<MonitorInfo>,
    pub selected_key: String,
}

impl OverlayTab {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            monitor_select: widgets::new_select(Vec::new(), None, window, cx),
            position_select: widgets::new_select(
                widgets::string_items(&OVERLAY_POSITIONS),
                Some(0),
                window,
                cx,
            ),
            theme_select: widgets::new_select(widgets::string_items(&THEMES), Some(0), window, cx),
            scale: cx.new(|_| {
                SliderState::new()
                    .min(16.0)
                    .max(256.0)
                    .step(1.0)
                    .default_value(48.0)
            }),
            opacity: cx.new(|_| {
                SliderState::new()
                    .min(10.0)
                    .max(100.0)
                    .step(1.0)
                    .default_value(80.0)
            }),
            sensitivity: cx.new(|_| {
                SliderState::new()
                    .min(1.0)
                    .max(50.0)
                    .step(1.0)
                    .default_value(5.0)
            }),
            items: Vec::new(),
            monitors: Vec::new(),
            selected_key: "primary".to_string(),
        }
    }

    pub fn ensure_selected(&mut self, monitors: &[MonitorInfo]) {
        if !monitors
            .iter()
            .any(|monitor| monitor.label_key == self.selected_key)
        {
            self.selected_key = widgets::default_monitor_key(monitors);
        }
    }

    pub fn apply(
        &mut self,
        draft: &AppConfig,
        monitors: &[MonitorInfo],
        window: &mut Window,
        cx: &mut App,
    ) {
        self.monitors = monitors.to_vec();
        self.ensure_selected(monitors);
        let items = widgets::monitor_items(monitors);
        let selected = monitors
            .iter()
            .position(|monitor| monitor.label_key == self.selected_key)
            .unwrap_or(0);
        let changed = self.items.len() != items.len()
            || self
                .items
                .iter()
                .zip(items.iter())
                .any(|(a, b)| a.value != b.value || a.title != b.title);
        if changed {
            widgets::set_select_items(&self.monitor_select, items.clone(), selected, window, cx);
            self.items = items;
        } else {
            widgets::set_select_index(&self.monitor_select, selected, window, cx);
        }

        let overlay = draft
            .persistent_overlay
            .get(&self.selected_key)
            .cloned()
            .unwrap_or_else(widgets::overlay_defaults);
        let position = OVERLAY_POSITIONS
            .iter()
            .position(|value| *value == overlay.position_mode)
            .unwrap_or(0);
        let theme = THEMES
            .iter()
            .position(|value| *value == overlay.theme)
            .unwrap_or(0);
        widgets::set_select_index(&self.position_select, position, window, cx);
        widgets::set_select_index(&self.theme_select, theme, window, cx);
        self.scale.update(cx, |state, cx| {
            state.set_value(overlay.scale as f32, window, cx)
        });
        self.opacity.update(cx, |state, cx| {
            state.set_value(overlay.opacity as f32, window, cx)
        });
        self.sensitivity.update(cx, |state, cx| {
            state.set_value(overlay.sensitivity as f32, window, cx)
        });
    }

    pub fn render(&mut self, draft: &mut AppConfig, cx: &mut Context<SettingsView>) -> AnyElement {
        let overlay = draft
            .persistent_overlay
            .get(&self.selected_key)
            .cloned()
            .unwrap_or_else(widgets::overlay_defaults);

        let mut options = div().flex().flex_col().gap_3().w_full();
        options = options.child(widgets::toggle_row(
            "Show VU Meter Dot",
            Switch::new("chk-overlay-vu")
                .checked(overlay.show_vu)
                .disabled(!overlay.enabled)
                .on_change(cx.listener(|view, checked, _window, cx| {
                    view.edit_overlay(|overlay| overlay.show_vu = *checked);
                    view.schedule_save(cx);
                    cx.notify();
                })),
        ));
        options = options.child(widgets::toggle_row(
            "Lock Position",
            Switch::new("chk-overlay-locked")
                .checked(overlay.locked)
                .disabled(!overlay.enabled)
                .on_change(cx.listener(|view, checked, _window, cx| {
                    view.edit_overlay(|overlay| overlay.locked = *checked);
                    view.schedule_save(cx);
                    cx.notify();
                })),
        ));
        options = options.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(widgets::field_label("POSITION", cx))
                .child(
                    Select::new(&self.position_select)
                        .w_full()
                        .disabled(!overlay.enabled),
                ),
        );
        options = options.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(widgets::field_label("ICON THEME", cx))
                .child(
                    Select::new(&self.theme_select)
                        .w_full()
                        .disabled(!overlay.enabled),
                ),
        );
        options = options.child(widgets::slider_row(
            "SIZE",
            format!("{}px", overlay.scale),
            &self.scale,
            !overlay.enabled,
            cx,
        ));
        options = options.child(
            Button::new("sync-overlay-size")
                .small()
                .disabled(!overlay.enabled)
                .label("Sync Size Across Monitors")
                .on_click(cx.listener(|view, _event: &ClickEvent, _window, cx| {
                    view.sync_overlay_sizes(cx);
                })),
        );
        options = options.child(widgets::slider_row(
            "OPACITY",
            format!("{}%", overlay.opacity),
            &self.opacity,
            !overlay.enabled,
            cx,
        ));
        options = options.child(widgets::slider_row(
            "VU SENSITIVITY",
            format!("{}%", overlay.sensitivity),
            &self.sensitivity,
            !overlay.enabled,
            cx,
        ));

        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(widgets::field_label("MONITOR", cx))
                    .child(Select::new(&self.monitor_select).w_full()),
            )
            .child(widgets::toggle_row(
                "Enable Overlay",
                Switch::new("chk-overlay")
                    .checked(overlay.enabled)
                    .on_change(cx.listener(|view, checked, _window, cx| {
                        view.edit_overlay(|overlay| overlay.enabled = *checked);
                        view.schedule_save(cx);
                        cx.notify();
                    })),
            ))
            .child(widgets::dim_disabled(overlay.enabled, options));

        widgets::section_card("Persistent Overlay", body, cx)
    }
}
