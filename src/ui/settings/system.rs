//! System tab: startup registration, AFK auto-mute and the Help & About card.

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    slider::SliderState,
    switch::Switch,
};
use gpui_kit::*;

use super::SettingsView;
use super::widgets;
use crate::core::config::AppConfig;
use crate::model::MicModel;

/// Same URL the tray Help item and the Tauri About page open.
pub const REPO_URL: &str = "https://github.com/madbeat14/MicMute-RS-Tauri";

pub struct SystemTab {
    pub afk_timeout: Entity<SliderState>,
}

impl SystemTab {
    pub fn new(cx: &mut App) -> Self {
        Self {
            afk_timeout: cx.new(|_| {
                SliderState::new()
                    .min(5.0)
                    .max(3600.0)
                    .step(1.0)
                    .default_value(60.0)
            }),
        }
    }

    pub fn apply(&mut self, draft: &AppConfig, window: &mut Window, cx: &mut App) {
        self.afk_timeout.update(cx, |state, cx| {
            state.set_value(draft.afk.timeout as f32, window, cx)
        });
    }

    pub fn render(
        &mut self,
        draft: &mut AppConfig,
        model: &Entity<MicModel>,
        cx: &mut Context<SettingsView>,
    ) -> AnyElement {
        let theme = cx.theme();
        let run_on_startup = model.read(cx).run_on_startup;
        let version = env!("CARGO_PKG_VERSION");

        let startup = widgets::section_card(
            "System & Startup",
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(widgets::toggle_row(
                    "Start MicMuteRs on Boot",
                    Switch::new("chk-startup")
                        .checked(run_on_startup)
                        .on_change(cx.listener(|view, checked, _window, cx| {
                            view.set_startup(*checked, cx);
                        })),
                ))
                .child(widgets::toggle_row(
                    "Enable AFK Auto-Mute",
                    Switch::new("chk-afk")
                        .checked(draft.afk.enabled)
                        .on_change(cx.listener(|view, checked, _window, cx| {
                            view.draft.afk.enabled = *checked;
                            view.schedule_save(cx);
                            cx.notify();
                        })),
                ))
                .child(widgets::dim_disabled(
                    draft.afk.enabled,
                    widgets::slider_row(
                        "AFK TIMEOUT",
                        format!("{}s", draft.afk.timeout),
                        &self.afk_timeout,
                        !draft.afk.enabled,
                        cx,
                    ),
                )),
            cx,
        );

        let about = widgets::section_card(
            "Help & About",
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("MicMuteRs v{version}")),
                )
                .child(div().text_xs().text_color(theme.muted_foreground).child(
                    "A lightweight, non-intrusive microphone mute toggle utility \
                             with native hooks, overlay, and OSD notifications.",
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Author: madbeat14"),
                )
                .child(
                    Button::new("open-github")
                        .small()
                        .text()
                        .label("GitHub Repository")
                        .on_click(|_event: &ClickEvent, _window, _cx| {
                            if let Err(error) = open::that(REPO_URL) {
                                tracing::error!(%error, "Failed to open help URL");
                            }
                        }),
                ),
            cx,
        );

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .child(startup)
            .child(about)
            .into_any_element()
    }
}
