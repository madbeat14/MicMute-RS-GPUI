//! Devices tab: primary microphone, refresh, and the sync-device list.

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _,
    button::Button,
    checkbox::Checkbox,
    select::{SearchableVec, Select, SelectState},
};
use gpui_kit::*;

use super::SettingsView;
use super::widgets::{self, ChoiceItem};
use crate::core::config::AppConfig;
use crate::model::MicModel;

pub struct DevicesTab {
    pub select: Entity<SelectState<SearchableVec<ChoiceItem>>>,
    items: Vec<ChoiceItem>,
    devices: Vec<(String, String)>,
}

impl DevicesTab {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            select: widgets::new_select(Vec::new(), None, window, cx),
            items: Vec::new(),
            devices: Vec::new(),
        }
    }

    pub fn apply(
        &mut self,
        draft: &AppConfig,
        model: &Entity<MicModel>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let devices = model.read(cx).devices.clone();
        let items = widgets::device_items(&devices);
        let changed = self.items.len() != items.len()
            || self
                .items
                .iter()
                .zip(items.iter())
                .any(|(a, b)| a.value != b.value || a.title != b.title);
        let selected = widgets::device_index(draft.device_id.as_deref(), &items);
        if changed {
            widgets::set_select_items(&self.select, items.clone(), selected, window, cx);
            self.items = items;
            self.devices = devices;
        } else {
            widgets::set_select_index(&self.select, selected, window, cx);
        }
    }

    pub fn render(&mut self, draft: &mut AppConfig, cx: &mut Context<SettingsView>) -> AnyElement {
        let theme = cx.theme();
        let mut body = div().flex().flex_col().gap_3();

        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(widgets::field_label("MICROPHONE", cx))
                .child(
                    Select::new(&self.select)
                        .w_full()
                        .placeholder("Default Windows Device"),
                ),
        );

        body = body.child(
            Button::new("refresh-devices")
                .small()
                .label("Refresh")
                .on_click(cx.listener(|view, _event: &ClickEvent, _window, cx| {
                    view.model.update(cx, |model, cx| model.refresh_devices(cx));
                    view.show_debug("Refreshing audio devices…", cx);
                })),
        );

        let primary = draft.device_id.clone();
        let mut list = div().flex().flex_col().gap_2();
        let mut any = false;
        for (id, name) in &self.devices {
            if primary.as_deref() == Some(id.as_str()) {
                continue;
            }
            any = true;
            let checked = draft.sync_ids.iter().any(|synced| synced == id);
            list = list.child(
                Checkbox::new(SharedString::from(format!("sync-{id}")))
                    .label(name.clone())
                    .checked(checked)
                    .on_change(cx.listener({
                        let id = id.clone();
                        move |view, checked, _window, cx| {
                            if *checked {
                                if !view.draft.sync_ids.contains(&id) {
                                    view.draft.sync_ids.push(id.clone());
                                }
                            } else {
                                view.draft.sync_ids.retain(|synced| synced != &id);
                            }
                            view.schedule_save(cx);
                            cx.notify();
                        }
                    })),
            );
        }
        if !any {
            list = list.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("No other audio devices found."),
            );
        }

        let sync_card = super::widgets::section_card(
            "Sync Devices",
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("These devices mute/unmute alongside the primary device."),
                )
                .child(list),
            cx,
        );

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(super::widgets::section_card(
                "Audio Device",
                body.into_any_element(),
                cx,
            ))
            .child(sync_card)
            .into_any_element()
    }
}
