//! OSD tab: per-monitor on-screen display settings.

use gpui_kit::component::{
    Disableable as _, Sizable as _,
    button::Button,
    select::{SearchableVec, Select, SelectState},
    slider::SliderState,
    switch::Switch,
};
use gpui_kit::*;

use super::SettingsView;
use super::widgets::{self, ChoiceItem, OSD_POSITIONS, THEMES};
use crate::core::config::{AppConfig, OsdConfig};
use crate::monitors::MonitorInfo;

/// Numeric OSD fields edited by the settings sliders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OsdField {
    Duration,
    Size,
    Opacity,
}

impl OsdField {
    pub fn value(self, osd: &OsdConfig) -> u32 {
        match self {
            OsdField::Duration => osd.duration,
            OsdField::Size => osd.size,
            OsdField::Opacity => osd.opacity as u32,
        }
    }

    pub fn set(self, osd: &mut OsdConfig, value: u32) {
        match self {
            OsdField::Duration => osd.duration = value,
            OsdField::Size => osd.size = value,
            OsdField::Opacity => osd.opacity = value.min(100) as u8,
        }
    }
}

pub struct OsdTab {
    pub monitor_select: Entity<SelectState<SearchableVec<ChoiceItem>>>,
    pub theme_select: Entity<SelectState<SearchableVec<ChoiceItem>>>,
    pub position_select: Entity<SelectState<SearchableVec<ChoiceItem>>>,
    pub duration: Entity<SliderState>,
    pub size: Entity<SliderState>,
    pub opacity: Entity<SliderState>,
    items: Vec<ChoiceItem>,
    pub monitors: Vec<MonitorInfo>,
    pub selected_key: String,
}

impl OsdTab {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            monitor_select: widgets::new_select(Vec::new(), None, window, cx),
            theme_select: widgets::new_select(widgets::string_items(&THEMES), Some(0), window, cx),
            position_select: widgets::new_select(
                widgets::string_items(&OSD_POSITIONS),
                Some(2),
                window,
                cx,
            ),
            duration: cx.new(|_| {
                SliderState::new()
                    .min(500.0)
                    .max(5000.0)
                    .step(100.0)
                    .default_value(1500.0)
            }),
            size: cx.new(|_| {
                SliderState::new()
                    .min(50.0)
                    .max(300.0)
                    .step(1.0)
                    .default_value(150.0)
            }),
            opacity: cx.new(|_| {
                SliderState::new()
                    .min(10.0)
                    .max(100.0)
                    .step(1.0)
                    .default_value(80.0)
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

        let osd = draft
            .osd
            .get(&self.selected_key)
            .cloned()
            .unwrap_or_else(widgets::osd_defaults);
        let theme = THEMES
            .iter()
            .position(|value| *value == osd.theme)
            .unwrap_or(0);
        let position = OSD_POSITIONS
            .iter()
            .position(|value| *value == osd.position)
            .unwrap_or(2);
        widgets::set_select_index(&self.theme_select, theme, window, cx);
        widgets::set_select_index(&self.position_select, position, window, cx);
        self.duration.update(cx, |state, cx| {
            state.set_value(osd.duration as f32, window, cx)
        });
        self.size
            .update(cx, |state, cx| state.set_value(osd.size as f32, window, cx));
        self.opacity.update(cx, |state, cx| {
            state.set_value(osd.opacity as f32, window, cx)
        });
    }

    pub fn render(&mut self, draft: &mut AppConfig, cx: &mut Context<SettingsView>) -> AnyElement {
        let osd = draft
            .osd
            .get(&self.selected_key)
            .cloned()
            .unwrap_or_else(widgets::osd_defaults);

        let mut options = div().flex().flex_col().gap_3().w_full();
        options = options.child(widgets::slider_row(
            "DURATION",
            format!("{}ms", osd.duration),
            &self.duration,
            !osd.enabled,
            cx,
        ));
        options = options.child(widgets::slider_row(
            "SIZE",
            format!("{}px", osd.size),
            &self.size,
            !osd.enabled,
            cx,
        ));
        options = options.child(
            Button::new("sync-osd-size")
                .small()
                .disabled(!osd.enabled)
                .label("Sync Size Across Monitors")
                .on_click(cx.listener(|view, _event: &ClickEvent, _window, cx| {
                    view.sync_osd_sizes(cx);
                })),
        );
        options = options.child(widgets::slider_row(
            "OPACITY",
            format!("{}%", osd.opacity),
            &self.opacity,
            !osd.enabled,
            cx,
        ));
        options = options.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(widgets::field_label("ICON THEME", cx))
                .child(
                    Select::new(&self.theme_select)
                        .w_full()
                        .disabled(!osd.enabled),
                ),
        );
        options = options.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(widgets::field_label("POSITION", cx))
                .child(
                    Select::new(&self.position_select)
                        .w_full()
                        .disabled(!osd.enabled),
                ),
        );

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
                "Enable OSD",
                Switch::new("chk-osd")
                    .checked(osd.enabled)
                    .on_change(cx.listener(|view, checked, _window, cx| {
                        view.edit_osd(|osd| osd.enabled = *checked);
                        view.schedule_save(cx);
                        cx.notify();
                    })),
            ))
            .child(widgets::dim_disabled(osd.enabled, options));

        widgets::section_card("On-Screen Display (OSD)", body, cx)
    }
}
