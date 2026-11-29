//! Audio tab: feedback enable, beep/custom mode, sound paths, volumes and beeps.

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _,
    button::Button,
    input::{Input, InputState},
    radio::{Radio, RadioGroup},
    slider::SliderState,
    switch::Switch,
};
use gpui_kit::*;

use std::path::Path;

use super::SettingsView;
use super::widgets::{self, BeepField};
use crate::core::config::{AppConfig, BeepConfig, SoundConfig};

/// The Tauri file dialog accepted exactly WAV, MP3 and OGG (`pick_audio_file`).
pub fn is_supported_audio_file(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
        return false;
    };
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "wav" | "mp3" | "ogg"
    )
}

/// One of the six beep number inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeepInput {
    MuteFreq,
    MuteDuration,
    MuteCount,
    UnmuteFreq,
    UnmuteDuration,
    UnmuteCount,
}

impl BeepInput {
    pub const ALL: [BeepInput; 6] = [
        BeepInput::MuteFreq,
        BeepInput::MuteDuration,
        BeepInput::MuteCount,
        BeepInput::UnmuteFreq,
        BeepInput::UnmuteDuration,
        BeepInput::UnmuteCount,
    ];

    pub fn index(self) -> usize {
        match self {
            BeepInput::MuteFreq => 0,
            BeepInput::MuteDuration => 1,
            BeepInput::MuteCount => 2,
            BeepInput::UnmuteFreq => 3,
            BeepInput::UnmuteDuration => 4,
            BeepInput::UnmuteCount => 5,
        }
    }

    pub fn mode(self) -> &'static str {
        match self {
            BeepInput::MuteFreq | BeepInput::MuteDuration | BeepInput::MuteCount => "mute",
            _ => "unmute",
        }
    }

    pub fn field(self) -> BeepField {
        match self {
            BeepInput::MuteFreq | BeepInput::UnmuteFreq => BeepField::Freq,
            BeepInput::MuteDuration | BeepInput::UnmuteDuration => BeepField::Duration,
            BeepInput::MuteCount | BeepInput::UnmuteCount => BeepField::Count,
        }
    }

    pub fn value(self, beep: &BeepConfig) -> u32 {
        match self.field() {
            BeepField::Freq => beep.freq,
            BeepField::Duration => beep.duration,
            BeepField::Count => beep.count,
        }
    }

    pub fn set(self, beep: &mut BeepConfig, value: u32) {
        match self.field() {
            BeepField::Freq => beep.freq = value,
            BeepField::Duration => beep.duration = value,
            BeepField::Count => beep.count = value,
        }
    }
}

pub struct AudioTab {
    pub mute_volume: Entity<SliderState>,
    pub unmute_volume: Entity<SliderState>,
    pub beep: [Entity<InputState>; 6],
}

impl AudioTab {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let mute_volume = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .default_value(50.0)
        });
        let unmute_volume = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .default_value(50.0)
        });
        let beep = std::array::from_fn(|_| cx.new(|cx| InputState::new(window, cx)));
        Self {
            mute_volume,
            unmute_volume,
            beep,
        }
    }

    pub fn apply(&mut self, draft: &AppConfig, window: &mut Window, cx: &mut App) {
        let mute_volume = draft
            .sound_mode_configs
            .get("mute")
            .map(|config| config.volume)
            .unwrap_or(50);
        let unmute_volume = draft
            .sound_mode_configs
            .get("unmute")
            .map(|config| config.volume)
            .unwrap_or(50);
        self.mute_volume.update(cx, |state, cx| {
            state.set_value(mute_volume as f32, window, cx)
        });
        self.unmute_volume.update(cx, |state, cx| {
            state.set_value(unmute_volume as f32, window, cx)
        });

        for input in BeepInput::ALL {
            let beep = draft
                .beep_mode_configs
                .get(input.mode())
                .cloned()
                .unwrap_or_else(|| widgets::default_beep(input.mode()));
            let text = input.value(&beep).to_string();
            let state = &self.beep[input.index()];
            if state.read(cx).value().as_ref() != text {
                state.update(cx, |state, cx| state.set_value(text, window, cx));
            }
        }
    }

    fn panel(title: &str, body: impl IntoElement, cx: &App) -> AnyElement {
        let theme = cx.theme();
        div()
            .w_full()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .p(px(10.))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.to_string()),
            )
            .child(div().mt_2().child(body))
            .into_any_element()
    }

    fn beep_panel(&self, mode: &str, title: &str, cx: &mut Context<SettingsView>) -> AnyElement {
        let inputs: [BeepInput; 3] = if mode == "mute" {
            [
                BeepInput::MuteFreq,
                BeepInput::MuteDuration,
                BeepInput::MuteCount,
            ]
        } else {
            [
                BeepInput::UnmuteFreq,
                BeepInput::UnmuteDuration,
                BeepInput::UnmuteCount,
            ]
        };
        let mut grid = div().flex().gap_3().w_full();
        for (input, label) in inputs.iter().zip(["Freq (Hz)", "Dur (ms)", "Count"]) {
            grid = grid.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label.to_string()),
                    )
                    .child(Input::new(&self.beep[input.index()]).w_full()),
            );
        }
        Self::panel(
            title,
            div().flex().flex_col().gap_2().child(grid).child(
                Button::new(SharedString::from(format!("preview-beep-{mode}")))
                    .small()
                    .label(format!(
                        "Preview {} Beep",
                        if mode == "mute" { "Mute" } else { "Unmute" }
                    ))
                    .on_click(cx.listener({
                        let mode = mode.to_string();
                        move |view, _event: &ClickEvent, _window, cx| {
                            view.preview_audio("beep", &mode, cx);
                        }
                    })),
            ),
            cx,
        )
    }

    fn custom_panel(
        &self,
        draft: &AppConfig,
        mode: &str,
        title: &str,
        volume: &Entity<SliderState>,
        cx: &mut Context<SettingsView>,
    ) -> AnyElement {
        let theme = cx.theme();
        let file = draft
            .sound_mode_configs
            .get(mode)
            .map(|config| config.file.clone())
            .unwrap_or_default();
        let volume_value = draft
            .sound_mode_configs
            .get(mode)
            .map(|config| config.volume)
            .unwrap_or(50);

        let path_text = if file.is_empty() {
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("No file selected")
        } else {
            div()
                .text_xs()
                .text_color(theme.foreground)
                .truncate()
                .child(file.clone())
        };

        Self::panel(
            title,
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(path_text))
                        .child(
                            Button::new(SharedString::from(format!("browse-{mode}")))
                                .small()
                                .label("Browse")
                                .on_click(cx.listener({
                                    let mode = mode.to_string();
                                    move |view, _event: &ClickEvent, _window, cx| {
                                        view.browse_audio_file(&mode, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("preview-{mode}")))
                                .small()
                                .label("Preview")
                                .on_click(cx.listener({
                                    let mode = mode.to_string();
                                    move |view, _event: &ClickEvent, _window, cx| {
                                        view.preview_audio("custom", &mode, cx);
                                    }
                                })),
                        ),
                )
                .child(widgets::slider_row(
                    "VOLUME",
                    format!("{volume_value}%"),
                    volume,
                    false,
                    cx,
                )),
            cx,
        )
    }
}

impl AudioTab {
    pub fn render(&mut self, draft: &mut AppConfig, cx: &mut Context<SettingsView>) -> AnyElement {
        let mode = draft.audio_mode.clone();
        let mut body = div().flex().flex_col().gap_3();

        body = body.child(widgets::toggle_row(
            "Enable Audio Feedback",
            Switch::new("chk-beep")
                .checked(draft.beep_enabled)
                .on_change(cx.listener(|view, checked, _window, cx| {
                    view.draft.beep_enabled = *checked;
                    view.schedule_save(cx);
                    cx.notify();
                })),
        ));

        body = body.child(
            RadioGroup::new("audio-mode")
                .children([
                    Radio::new("audio-beep").label("Beep"),
                    Radio::new("audio-custom").label("Custom WAV"),
                ])
                .selected_index(Some(if mode == "custom" { 1 } else { 0 }))
                .on_change(cx.listener(|view, index, _window, cx| {
                    view.draft.audio_mode = if *index == 1 { "custom" } else { "beep" }.to_string();
                    view.schedule_save(cx);
                    cx.notify();
                })),
        );

        body = if mode == "custom" {
            body.child(self.custom_panel(draft, "mute", "Mute Sound", &self.mute_volume, cx))
                .child(self.custom_panel(draft, "unmute", "Unmute Sound", &self.unmute_volume, cx))
        } else {
            body.child(self.beep_panel("mute", "Mute Beep", cx))
                .child(self.beep_panel("unmute", "Unmute Beep", cx))
        };

        body.into_any_element()
    }
}

pub fn ensure_sound<'a>(draft: &'a mut AppConfig, key: &str) -> &'a mut SoundConfig {
    draft
        .sound_mode_configs
        .entry(key.to_string())
        .or_insert_with(|| SoundConfig {
            file: String::new(),
            volume: 50,
        })
}

#[cfg(test)]
mod tests {
    use super::is_supported_audio_file;
    use std::path::Path;

    #[test]
    fn audio_extensions_match_tauri_picker_filter() {
        for accepted in ["sound.wav", "SOUND.WAV", "a.mp3", "b.OGG", "nested/x.Mp3"] {
            assert!(is_supported_audio_file(Path::new(accepted)), "{accepted}");
        }
        for rejected in [
            "sound.flac",
            "sound.aac",
            "sound.txt",
            "sound",
            "sound.wav.txt",
            ".wav",
        ] {
            assert!(!is_supported_audio_file(Path::new(rejected)), "{rejected}");
        }
    }
}
