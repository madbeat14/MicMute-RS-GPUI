//! Settings window: header, six tabs ported from the Tauri UI and the
//! debounced save pipeline.
//!
//! The view keeps an [`AppConfig`] draft. Controls edit the draft and schedule
//! a 300 ms save ([`widgets::Debounce`]) that calls
//! [`MicModel::update_config`]; the footer button saves immediately. Widget
//! state entities (selects, sliders, inputs) are created once and only their
//! contents are refreshed by [`SettingsView::apply_config_to_ui`].
//!
//! Only [`SettingsHeader`] observes the model directly, so the 10 Hz peak
//! samples re-render the VU bar and nothing else.

use std::time::{Duration, Instant};

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, Theme, ThemeMode,
    button::{Button, ButtonVariants as _},
    input::InputEvent,
    scroll::ScrollableElement as _,
    select::{SearchableVec, SelectEvent},
    slider::{SliderEvent, SliderValue},
    tab::{Tab, TabBar},
};
use gpui_kit::*;

use crate::core::config::{AppConfig, OsdConfig, OverlayConfig};
use crate::core::theme;
use crate::model::{MicModel, MicModelEvent};
use crate::monitors::MonitorInfo;
use crate::win32;

use self::audio::AudioTab;
use self::devices::DevicesTab;
use self::hotkeys::HotkeysTab;
use self::osd::OsdTab;
use self::overlay::OverlayTab;
use self::system::SystemTab;
use self::widgets::ChoiceItem;

pub mod audio;
pub mod devices;
pub mod hotkeys;
pub mod osd;
pub mod overlay;
pub mod system;
pub mod widgets;

/// Handles of the singleton settings window.
struct SettingsWindow {
    handle: AnyWindowHandle,
    view: Entity<SettingsView>,
}

impl Global for SettingsWindow {}

/// Follow the Windows light/dark personalization setting.
///
/// Called after the window exists and whenever it is shown or activated, never
/// from a build closure (the kit's theme init would land mid-construction).
/// Dev-only override for screenshots: `MICMUTE_FORCE_THEME=light|dark`.
pub(crate) fn system_theme_mode() -> ThemeMode {
    let forced = std::env::var("MICMUTE_FORCE_THEME")
        .unwrap_or_default()
        .to_ascii_lowercase();
    match forced.as_str() {
        "light" => ThemeMode::Light,
        "dark" => ThemeMode::Dark,
        _ => {
            if theme::is_system_light_theme() {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            }
        }
    }
}

pub(crate) fn apply_system_theme(window: &mut Window, cx: &mut App) {
    Theme::change(system_theme_mode(), Some(window), cx);
}

fn slider_u32(value: SliderValue) -> u32 {
    value.start().round().max(0.0) as u32
}

/// Everything that changes the monitor selectors or window placement.
fn monitor_signature(monitors: &[MonitorInfo]) -> String {
    monitors
        .iter()
        .map(|monitor| {
            format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                monitor.label_key,
                monitor.is_primary,
                monitor.x,
                monitor.y,
                monitor.width,
                monitor.height,
                monitor.work_x,
                monitor.work_y,
                monitor.work_width,
                monitor.work_height,
                monitor.scale_factor
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

// MARK: Header

/// Header with the mute badge, the 10 Hz VU bar and the toggle button.
///
/// This is the only view that observes [`MicModel`] notifications, keeping the
/// tab contents stable while peak samples arrive.
struct SettingsHeader {
    model: Entity<MicModel>,
}

impl SettingsHeader {
    fn new(model: Entity<MicModel>, cx: &mut Context<Self>) -> Self {
        cx.observe(&model, |_this, _model, cx| cx.notify()).detach();
        Self { model }
    }
}

impl Render for SettingsHeader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, peak, sensitivity) = {
            let model = self.model.read(cx);
            let sensitivity = model
                .config
                .persistent_overlay
                .get("primary")
                .map(|overlay| overlay.sensitivity)
                .unwrap_or(5);
            (model.muted, model.peak, sensitivity)
        };
        let fill = widgets::vu_fraction(peak, sensitivity);
        let background_light = !theme.is_dark();
        let icon = crate::ui::icon_path(muted, "Auto", background_light);
        let icon_color = crate::ui::icon_color("Auto", background_light);
        let model = self.model.clone();

        div()
            .flex()
            .items_center()
            .gap_3()
            .px(px(16.))
            .py(px(10.))
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child({
                // GPUI's SVG renderer rejects a zero-size layout pass. A hidden
                // window can produce one before its first show; use a plain
                // spacer for that frame and the icon once the window has size.
                let has_size =
                    window.bounds().size.width > px(0.) && window.bounds().size.height > px(0.);
                if has_size {
                    svg()
                        .path(icon)
                        .size(px(30.))
                        .text_color(icon_color)
                        .into_any_element()
                } else {
                    div().w(px(30.)).h(px(30.)).into_any_element()
                }
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_1()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .child("MicMuteRs"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .px(px(8.))
                                    .py(px(1.))
                                    .rounded(px(999.))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .bg(if muted { theme.danger } else { theme.success })
                                    .text_color(if muted {
                                        theme.danger_foreground
                                    } else {
                                        theme.success_foreground
                                    })
                                    .child(if muted { "Muted" } else { "Active" }),
                            )
                            .child(
                                div()
                                    .w(px(140.))
                                    .h(px(5.))
                                    .rounded(px(999.))
                                    .bg(theme.border)
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded(px(999.))
                                            .bg(theme.success)
                                            .w(px(140.0 * fill)),
                                    ),
                            ),
                    ),
            )
            .child(
                Button::new("header-toggle-mute")
                    .small()
                    .label(if muted { "Unmute" } else { "Mute" })
                    .on_click(cx.listener(move |_this, _event: &ClickEvent, _window, cx| {
                        model.update(cx, |model, _cx| model.toggle_mute());
                    })),
            )
    }
}

// MARK: Settings view

/// The six-tab settings window body.
pub struct SettingsView {
    model: Entity<MicModel>,
    window: AnyWindowHandle,
    draft: AppConfig,
    tab: usize,
    header: Entity<SettingsHeader>,
    devices: DevicesTab,
    audio: AudioTab,
    hotkeys: HotkeysTab,
    overlay: OverlayTab,
    osd: OsdTab,
    system: SystemTab,
    save_debounce: widgets::Debounce,
    save_pending: bool,
    apply_queued: bool,
    status: Option<SharedString>,
    status_generation: u64,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    fn new(
        model: Entity<MicModel>,
        window_handle: AnyWindowHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let draft = model.read(cx).config.clone();
        let header = cx.new(|cx| SettingsHeader::new(model.clone(), cx));
        let devices = DevicesTab::new(window, cx);
        let audio = AudioTab::new(window, cx);
        let hotkeys = HotkeysTab::new(window, cx);
        let overlay = OverlayTab::new(window, cx);
        let osd = OsdTab::new(window, cx);
        let system = SystemTab::new(cx);

        let mut subscriptions = Vec::new();

        // Model events reload the draft only when no local edit is queued.
        subscriptions.push(
            cx.subscribe(
                &model,
                |view, _model, event: &MicModelEvent, cx| match event {
                    MicModelEvent::ConfigChanged => {
                        if !view.save_pending {
                            view.reload_from_model(cx);
                        } else {
                            // Keep model-derived controls (startup switch) fresh
                            // while a local draft edit is waiting to be saved.
                            cx.notify();
                        }
                    }
                    MicModelEvent::DevicesChanged => view.request_apply(cx),
                    _ => {}
                },
            ),
        );

        // Monitor re-enumeration only notifies, so watch the signature to avoid
        // re-rendering the settings body on every peak sample.
        let mut known_monitors = monitor_signature(&model.read(cx).monitors);
        subscriptions.push(cx.observe(&model, move |view, model, cx| {
            let signature = monitor_signature(&model.read(cx).monitors);
            if signature != known_monitors {
                known_monitors = signature;
                view.request_apply(cx);
            }
        }));

        subscriptions.push(cx.subscribe(
            &devices.select,
            |view, _state, event: &SelectEvent<SearchableVec<ChoiceItem>>, cx| {
                let SelectEvent::Confirm(value) = event;
                let device_id = value
                    .as_ref()
                    .and_then(|value| (!value.is_empty()).then(|| value.clone()));
                if view.draft.device_id == device_id {
                    return;
                }
                view.draft.device_id = device_id.clone();
                view.model
                    .update(cx, |model, cx| model.set_device(device_id, cx));
                cx.notify();
            },
        ));

        for (entity, key) in [
            (&audio.mute_volume, "mute"),
            (&audio.unmute_volume, "unmute"),
        ] {
            subscriptions.push(cx.subscribe(
                entity,
                move |view, _state, event: &SliderEvent, cx| {
                    let value = match event {
                        SliderEvent::Change(value) | SliderEvent::Release(value) => {
                            slider_u32(*value)
                        }
                    };
                    let current = audio::ensure_sound(&mut view.draft, key).volume;
                    if current == value {
                        return;
                    }
                    audio::ensure_sound(&mut view.draft, key).volume = value;
                    view.schedule_save(cx);
                    cx.notify();
                },
            ));
        }

        for input in audio::BeepInput::ALL {
            subscriptions.push(cx.subscribe(
                &audio.beep[input.index()],
                move |view, _state, event: &InputEvent, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    let text = view.audio.beep[input.index()].read(cx).value().to_string();
                    let parsed = text.trim().parse::<u32>().unwrap_or(0);
                    let value = widgets::clamp_beep(input.field(), parsed);
                    let current = view
                        .draft
                        .beep_mode_configs
                        .get(input.mode())
                        .map(|beep| input.value(beep))
                        .unwrap_or_else(|| input.value(&widgets::default_beep(input.mode())));
                    if current == value {
                        return;
                    }
                    let beep = view
                        .draft
                        .beep_mode_configs
                        .entry(input.mode().to_string())
                        .or_insert_with(|| widgets::default_beep(input.mode()));
                    input.set(beep, value);
                    view.schedule_save(cx);
                    cx.notify();
                },
            ));
        }

        // Tauri's per-row common-key dropdown. Selecting a key writes the same
        // `{vk, name}` JSON as recording.
        for key in hotkeys::ROW_KEYS {
            subscriptions.push(cx.subscribe(
                hotkeys.select(key),
                move |view, _state, event: &SelectEvent<SearchableVec<ChoiceItem>>, cx| {
                    let SelectEvent::Confirm(value) = event;
                    let Some(value) = value else {
                        return;
                    };
                    let Ok(vk) = value.parse::<u32>() else {
                        return;
                    };
                    view.set_hotkey(key, vk, cx);
                },
            ));
        }

        subscriptions.push(cx.subscribe(
            &overlay.monitor_select,
            |view, _state, event: &SelectEvent<SearchableVec<ChoiceItem>>, cx| {
                let SelectEvent::Confirm(value) = event;
                let Some(value) = value else {
                    return;
                };
                if view.overlay.selected_key == *value {
                    return;
                }
                view.overlay.selected_key = value.clone();
                view.request_apply(cx);
            },
        ));
        subscriptions.push(cx.subscribe(
            &overlay.position_select,
            |view, _state, event: &SelectEvent<SearchableVec<ChoiceItem>>, cx| {
                let SelectEvent::Confirm(value) = event;
                let Some(value) = value else {
                    return;
                };
                let current = view
                    .draft
                    .persistent_overlay
                    .get(&view.overlay.selected_key)
                    .map(|overlay| overlay.position_mode.as_str());
                if current == Some(value.as_str()) {
                    return;
                }
                view.edit_overlay(|overlay| overlay.position_mode = value.clone());
                // Tauri saved preset positions immediately: the windows move
                // as soon as the preset is picked.
                view.save_now(cx);
            },
        ));
        subscriptions.push(cx.subscribe(
            &overlay.theme_select,
            |view, _state, event: &SelectEvent<SearchableVec<ChoiceItem>>, cx| {
                let SelectEvent::Confirm(value) = event;
                let Some(value) = value else {
                    return;
                };
                let current = view
                    .draft
                    .persistent_overlay
                    .get(&view.overlay.selected_key)
                    .map(|overlay| overlay.theme.as_str());
                if current == Some(value.as_str()) {
                    return;
                }
                view.edit_overlay(|overlay| overlay.theme = value.clone());
                view.schedule_save(cx);
                cx.notify();
            },
        ));
        for (entity, field) in [
            (&overlay.scale, overlay::OverlayField::Scale),
            (&overlay.opacity, overlay::OverlayField::Opacity),
            (&overlay.sensitivity, overlay::OverlayField::Sensitivity),
        ] {
            subscriptions.push(cx.subscribe(
                entity,
                move |view, _state, event: &SliderEvent, cx| {
                    let value = match event {
                        SliderEvent::Change(value) | SliderEvent::Release(value) => {
                            slider_u32(*value)
                        }
                    };
                    let current = view
                        .draft
                        .persistent_overlay
                        .get(&view.overlay.selected_key)
                        .map(|overlay| field.value(overlay))
                        .unwrap_or_else(|| field.value(&widgets::overlay_defaults()));
                    if current == value {
                        return;
                    }
                    view.edit_overlay(|overlay| field.set(overlay, value));
                    view.schedule_save(cx);
                    cx.notify();
                },
            ));
        }

        subscriptions.push(cx.subscribe(
            &osd.monitor_select,
            |view, _state, event: &SelectEvent<SearchableVec<ChoiceItem>>, cx| {
                let SelectEvent::Confirm(value) = event;
                let Some(value) = value else {
                    return;
                };
                if view.osd.selected_key == *value {
                    return;
                }
                view.osd.selected_key = value.clone();
                view.request_apply(cx);
            },
        ));
        subscriptions.push(cx.subscribe(
            &osd.theme_select,
            |view, _state, event: &SelectEvent<SearchableVec<ChoiceItem>>, cx| {
                let SelectEvent::Confirm(value) = event;
                let Some(value) = value else {
                    return;
                };
                let current = view
                    .draft
                    .osd
                    .get(&view.osd.selected_key)
                    .map(|osd| osd.theme.as_str());
                if current == Some(value.as_str()) {
                    return;
                }
                view.edit_osd(|osd| osd.theme = value.clone());
                view.schedule_save(cx);
                cx.notify();
            },
        ));
        subscriptions.push(cx.subscribe(
            &osd.position_select,
            |view, _state, event: &SelectEvent<SearchableVec<ChoiceItem>>, cx| {
                let SelectEvent::Confirm(value) = event;
                let Some(value) = value else {
                    return;
                };
                let current = view
                    .draft
                    .osd
                    .get(&view.osd.selected_key)
                    .map(|osd| osd.position.as_str());
                if current == Some(value.as_str()) {
                    return;
                }
                view.edit_osd(|osd| osd.position = value.clone());
                view.schedule_save(cx);
                cx.notify();
            },
        ));
        for (entity, field) in [
            (&osd.duration, osd::OsdField::Duration),
            (&osd.size, osd::OsdField::Size),
            (&osd.opacity, osd::OsdField::Opacity),
        ] {
            subscriptions.push(cx.subscribe(
                entity,
                move |view, _state, event: &SliderEvent, cx| {
                    let value = match event {
                        SliderEvent::Change(value) | SliderEvent::Release(value) => {
                            slider_u32(*value)
                        }
                    };
                    let current = view
                        .draft
                        .osd
                        .get(&view.osd.selected_key)
                        .map(|osd| field.value(osd))
                        .unwrap_or_else(|| field.value(&widgets::osd_defaults()));
                    if current == value {
                        return;
                    }
                    view.edit_osd(|osd| field.set(osd, value));
                    view.schedule_save(cx);
                    cx.notify();
                },
            ));
        }

        subscriptions.push(cx.subscribe(
            &system.afk_timeout,
            |view, _state, event: &SliderEvent, cx| {
                let value = match event {
                    SliderEvent::Change(value) | SliderEvent::Release(value) => {
                        slider_u32(*value).clamp(5, 3600)
                    }
                };
                if view.draft.afk.timeout == value {
                    return;
                }
                view.draft.afk.timeout = value;
                view.schedule_save(cx);
                cx.notify();
            },
        ));

        subscriptions.push(cx.observe_window_activation(window, |_view, window, cx| {
            if window.is_window_active() {
                apply_system_theme(window, cx);
            }
        }));

        // A resize can expose new scroll-viewport area; repaint the tab content
        // explicitly so the body never leaves a stale/blank band (step 4 issue).
        subscriptions.push(cx.observe_window_bounds(window, |_view, _window, cx| cx.notify()));

        Self {
            model,
            window: window_handle,
            draft,
            tab: 0,
            header,
            devices,
            audio,
            hotkeys,
            overlay,
            osd,
            system,
            save_debounce: widgets::Debounce::default(),
            save_pending: false,
            apply_queued: false,
            status: None,
            status_generation: 0,
            _subscriptions: subscriptions,
        }
    }

    fn reload_from_model(&mut self, cx: &mut Context<Self>) {
        self.draft = self.model.read(cx).config.clone();
        self.request_apply(cx);
    }

    /// Queue one deferred pass that pushes the draft into every widget state
    /// entity. Deferred so callers never mutate select/input entities while
    /// they are delivering their own events.
    fn request_apply(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.apply_queued {
            return;
        }
        self.apply_queued = true;
        let window = self.window;
        let view = cx.entity().downgrade();
        cx.defer(move |cx| {
            let result = window.update(cx, |_root, window, cx| {
                let _ = view.update(cx, |view, cx| {
                    view.apply_queued = false;
                    view.apply_config_to_ui(window, cx, true);
                });
            });
            if let Err(error) = result {
                tracing::warn!(?error, "Settings window unavailable while applying config");
            }
        });
    }

    fn apply_config_to_ui(&mut self, window: &mut Window, cx: &mut Context<Self>, notify: bool) {
        let monitors = self.model.read(cx).monitors.clone();
        let model = self.model.clone();
        self.devices.apply(&self.draft, &model, window, cx);
        self.audio.apply(&self.draft, window, cx);
        self.hotkeys.apply(&self.draft, window, cx);
        self.overlay.apply(&self.draft, &monitors, window, cx);
        self.osd.apply(&self.draft, &monitors, window, cx);
        self.system.apply(&self.draft, window, cx);
        if notify {
            cx.notify();
        }
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        let generation = self.save_debounce.begin();
        self.save_pending = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |this, cx| this.commit_draft(generation, true, cx));
        })
        .detach();
    }

    fn save_now(&mut self, cx: &mut Context<Self>) {
        let generation = self.save_debounce.begin();
        self.save_pending = true;
        self.commit_draft(generation, true, cx);
    }

    fn commit_draft(&mut self, generation: u64, announce: bool, cx: &mut Context<Self>) {
        if !self.save_debounce.is_current(generation) {
            return;
        }
        self.draft.validate();
        let draft = self.draft.clone();
        self.model
            .update(cx, |model, cx| model.update_config(draft, cx));
        if !self.save_debounce.is_current(generation) {
            return;
        }
        self.save_pending = false;
        // Adopt the persisted config so clamping is reflected in the controls.
        self.draft = self.model.read(cx).config.clone();
        if announce {
            self.show_debug("Settings saved", cx);
        }
        self.request_apply(cx);
    }

    fn show_debug(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.status = Some(message.into());
        self.status_generation = self.status_generation.wrapping_add(1);
        let generation = self.status_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |this, cx| {
                if this.status_generation == generation {
                    this.status = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn set_startup(&mut self, enable: bool, cx: &mut Context<Self>) {
        self.model
            .update(cx, |model, cx| model.set_run_on_startup(enable, cx));
        self.show_debug("Updating startup setting…", cx);
    }

    fn preview_audio(&mut self, mode: &str, key: &str, cx: &mut Context<Self>) {
        // Preview the current draft, not the last persisted config.
        let generation = self.save_debounce.begin();
        self.save_pending = true;
        self.commit_draft(generation, false, cx);
        match self.model.read(cx).preview_audio_feedback(mode, key) {
            Ok(()) => self.show_debug(format!("Previewing {mode} sound"), cx),
            Err(error) => self.show_debug(format!("Preview failed: {error}"), cx),
        }
    }

    fn browse_audio_file(&mut self, key: &str, cx: &mut Context<Self>) {
        let key = key.to_string();
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select an audio file".into()),
        });
        cx.spawn(async move |this, cx| match paths.await {
            Ok(Ok(Some(paths))) => {
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                if !audio::is_supported_audio_file(&path) {
                    let path = path.to_string_lossy().into_owned();
                    let _ = this.update(cx, |this, cx| {
                        this.show_debug(
                            format!("Unsupported audio file (use WAV, MP3 or OGG): {path}"),
                            cx,
                        );
                    });
                    return;
                }
                let path = path.to_string_lossy().into_owned();
                let _ = this.update(cx, |this, cx| {
                    audio::ensure_sound(&mut this.draft, &key).file = path.clone();
                    this.schedule_save(cx);
                    this.show_debug(format!("Selected {path}"), cx);
                    cx.notify();
                });
            }
            Ok(Err(error)) => {
                let _ = this.update(cx, |this, cx| {
                    this.show_debug(format!("File picking failed: {error}"), cx);
                });
            }
            _ => {}
        })
        .detach();
    }

    fn toggle_hotkey_recording(&mut self, key: String, cx: &mut Context<Self>) {
        if self
            .hotkeys
            .recording
            .as_ref()
            .is_some_and(|recording| recording.key == key)
        {
            self.stop_hotkey_recording(cx);
            return;
        }
        if self.hotkeys.recording.is_some() {
            self.stop_hotkey_recording(cx);
        }

        let model = self.model.clone();
        model.read(cx).start_recording_hotkey();
        let generation = self.hotkeys.generation.begin();
        self.hotkeys.recording = Some(hotkeys::Recording {
            key: key.clone(),
            generation,
        });
        self.show_debug(
            format!("Recording \"{key}\": press a key (10 s timeout)"),
            cx,
        );
        cx.spawn(async move |this, cx| {
            for _ in 0..100 {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let vk = cx.update(|app| model.read(app).recorded_hotkey());
                let keep_going = this
                    .update(cx, |this, cx| {
                        let still_recording =
                            this.hotkeys.recording.as_ref().is_some_and(|recording| {
                                recording.generation == generation && recording.key == key
                            });
                        if !still_recording {
                            return false;
                        }
                        if vk != 0 {
                            this.finish_hotkey_recording(&key, vk, cx);
                            return false;
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                let still_recording = this
                    .hotkeys
                    .recording
                    .as_ref()
                    .is_some_and(|recording| recording.generation == generation);
                if still_recording {
                    this.hotkeys.recording = None;
                    model.read(cx).stop_recording_hotkey();
                    this.show_debug("Hotkey recording timed out", cx);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn stop_hotkey_recording(&mut self, cx: &mut Context<Self>) {
        self.model.read(cx).stop_recording_hotkey();
        self.hotkeys.recording = None;
        cx.notify();
    }

    /// Select/record entry point: writes the Tauri `{vk, name}` JSON and uses
    /// the normal debounced save path.
    fn set_hotkey(&mut self, key: &str, vk: u32, cx: &mut Context<Self>) {
        if hotkeys::hotkey_vk(&self.draft, key) == vk {
            return;
        }
        self.draft
            .hotkey
            .insert(key.to_string(), hotkeys::hotkey_value(vk));
        // Reflect Record/Clear/select immediately; the debounced save that
        // follows also runs through apply_config_to_ui.
        self.request_apply(cx);
        self.schedule_save(cx);
        cx.notify();
    }

    fn finish_hotkey_recording(&mut self, key: &str, vk: u32, cx: &mut Context<Self>) {
        self.model.read(cx).stop_recording_hotkey();
        self.hotkeys.recording = None;
        self.set_hotkey(key, vk, cx);
        let name = hotkeys::vk_name(vk);
        self.show_debug(format!("Recorded {name}"), cx);
    }

    fn clear_hotkey(&mut self, key: &str, cx: &mut Context<Self>) {
        self.set_hotkey(key, 0, cx);
    }

    fn set_hotkey_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        if self.draft.hotkey_mode == mode {
            return;
        }
        self.draft.hotkey_mode = mode.to_string();
        self.schedule_save(cx);
        cx.notify();
    }

    fn edit_overlay(&mut self, edit: impl FnOnce(&mut OverlayConfig)) {
        let key = self.overlay.selected_key.clone();
        let overlay = widgets::ensure_overlay(&mut self.draft, &key, &self.overlay.monitors);
        edit(overlay);
    }

    fn edit_osd(&mut self, edit: impl FnOnce(&mut OsdConfig)) {
        let key = self.osd.selected_key.clone();
        edit(widgets::ensure_osd(&mut self.draft, &key));
    }

    fn sync_overlay_sizes(&mut self, cx: &mut Context<Self>) {
        let monitors = self.model.read(cx).monitors.clone();
        if monitors.len() < 2 {
            self.show_debug("Need multiple monitors to sync", cx);
            return;
        }
        if !self.draft.persistent_overlay.contains_key("primary") {
            self.show_debug("No primary overlay config", cx);
            return;
        }
        widgets::sync_overlay_sizes(&mut self.draft, &monitors);
        self.schedule_save(cx);
        self.show_debug("Overlay size synced across monitors", cx);
        self.request_apply(cx);
    }

    fn sync_osd_sizes(&mut self, cx: &mut Context<Self>) {
        let monitors = self.model.read(cx).monitors.clone();
        if monitors.len() < 2 {
            self.show_debug("Need multiple monitors to sync", cx);
            return;
        }
        if !self.draft.osd.contains_key("primary") {
            self.show_debug("No primary OSD config", cx);
            return;
        }
        widgets::sync_osd_sizes(&mut self.draft, &monitors);
        self.schedule_save(cx);
        self.show_debug("OSD size synced across monitors", cx);
        self.request_apply(cx);
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = self.header.clone();

        let content = match self.tab {
            0 => self.devices.render(&mut self.draft, cx),
            1 => self.audio.render(&mut self.draft, cx),
            2 => self.hotkeys.render(&mut self.draft, cx),
            3 => self.overlay.render(&mut self.draft, cx),
            4 => self.osd.render(&mut self.draft, cx),
            _ => self.system.render(&mut self.draft, &self.model, cx),
        };

        let theme = cx.theme();
        let tabs = TabBar::new("settings-tabs")
            .underline()
            .selected_index(self.tab)
            .children([
                Tab::new().label("Devices"),
                Tab::new().label("Audio"),
                Tab::new().label("Hotkeys"),
                Tab::new().label("Overlay"),
                Tab::new().label("OSD"),
                Tab::new().label("System & Startup"),
            ])
            .on_click(cx.listener(|view, index, _window, cx| {
                view.tab = *index;
                view.request_apply(cx);
            }));

        let status = self.status.clone();
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px(px(14.))
            .py(px(8.))
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                div()
                    .flex_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(status.unwrap_or_default()),
            )
            .child(
                Button::new("save-settings")
                    .primary()
                    .label("Save Settings")
                    .on_click(cx.listener(|view, _event: &ClickEvent, _window, cx| {
                        view.save_now(cx);
                    })),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(header)
            .child(div().px(px(12.)).pt(px(4.)).child(tabs))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(theme.background)
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .p(px(14.))
                            .child(content),
                    ),
            )
            .child(footer)
    }
}

// MARK: Window lifecycle

/// Create the hidden settings window and its view at startup.
///
/// The view deliberately does not notify during construction: a hidden GPUI
/// window has a zero client size and a render request would log `can't render
/// at a zero size`. Widget states are applied silently and the first visible
/// frame renders them.
pub fn open_settings_window(cx: &mut App, model: Entity<MicModel>) {
    let bounds = Bounds::centered(None, size(px(580.), px(600.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(480.), px(300.))),
        titlebar: Some(TitlebarOptions {
            title: Some("MicMuteRs Settings".into()),
            ..Default::default()
        }),
        // Tauri: `visible: false`; first `show_settings` is instant.
        show: false,
        focus: false,
        ..Default::default()
    };

    let opened = open_window(options, cx, |window, cx| {
        window.on_window_should_close(cx, |window, _cx| {
            tracing::info!("Settings window close requested: hiding");
            win32::hide_window(window);
            false
        });
        let handle = window.window_handle();
        cx.new(|cx| SettingsView::new(model.clone(), handle, window, cx))
    });

    match opened {
        Ok((handle, view)) => {
            cx.set_global(SettingsWindow { handle, view });
            // Do not apply widget state or the theme here: both can request a
            // frame while the hidden window still has a zero client size. The
            // first show applies them after the client area exists.
            tracing::info!("Settings window created (hidden)");
        }
        Err(error) => tracing::error!(?error, "Failed to create settings window"),
    }
}

/// Show and focus the settings window (tray "Settings"). The window and view
/// are pre-created at startup, so this stays a fast show/activate path.
pub fn show_settings(cx: &mut App) {
    let started = Instant::now();
    let Some((handle, view)) = cx
        .try_global::<SettingsWindow>()
        .map(|window| (window.handle, window.view.clone()))
    else {
        tracing::error!("Settings window is not available");
        return;
    };
    let result = handle.update(cx, |_root, window, cx| {
        win32::show_window(window);
        apply_system_theme(window, cx);
        // Now that the window has a real client size, push the draft into the
        // widget states before the first visible frame paints.
        view.update(cx, |view, cx| {
            view.apply_config_to_ui(window, cx, true);
        });
    });
    if let Err(error) = result {
        tracing::error!(?error, "Failed to show settings window");
        return;
    }
    tracing::info!(
        elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
        "Showing settings window"
    );
    cx.activate(true);
}
