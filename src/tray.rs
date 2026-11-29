//! System tray (GPUI main thread only).
//!
//! Ported from the Tauri app (`build_tray_menu`, `load_tray_icon`,
//! `handle_tray_event`). Tray callbacks run on the main thread but must not
//! borrow GPUI state, so they only forward a [`TrayCmd`] through the
//! [`EventSink`]; the main event loop calls [`handle`] with the app context.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use gpui_kit::*;
use tray_icon::menu::{
    CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

use crate::core::config::AppConfig;
use crate::core::theme;
use crate::events::{EventSink, TrayCmd, UiEvent};
use crate::model::MicModel;

/// Owns the tray icon and the last rendered icon/menu state.
struct TrayGlobal {
    tray: TrayIcon,
    last_muted: Option<bool>,
    last_light: bool,
    last_menu: Option<u64>,
    /// The system theme is read from the registry; poll it at most every 2 s
    /// even though `refresh` runs on every ~10 Hz state sample.
    last_theme_check: std::time::Instant,
}

impl Global for TrayGlobal {}

/// Decode the `.ico` matching mute state and system theme.
///
/// Light system theme -> black icons, dark -> white (same mapping as Tauri's
/// `load_tray_icon`).
fn load_icon(is_muted: bool, is_light: bool) -> Option<tray_icon::Icon> {
    let bytes: &[u8] = match (is_muted, is_light) {
        (true, true) => include_bytes!("../assets/mic_muted_black.ico"),
        (false, true) => include_bytes!("../assets/mic_black.ico"),
        (true, false) => include_bytes!("../assets/mic_muted_white.ico"),
        (false, false) => include_bytes!("../assets/mic_white.ico"),
    };
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    tray_icon::Icon::from_rgba(image.into_raw(), width, height).ok()
}

fn tooltip(is_muted: bool) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let state = if is_muted { "Muted" } else { "Unmuted" };
    format!("MicMuteRs v{version} — {state}")
}

fn build_menu(cfg: &AppConfig, devices: &[(String, String)], run_on_startup: bool) -> Menu {
    let menu = Menu::new();

    let toggle_item = MenuItem::with_id("toggle_mute", "Toggle Mute", true, None);
    let _ = menu.append(&toggle_item);
    let _ = menu.append(&PredefinedMenuItem::separator());

    // Microphone submenu
    let mic_menu = Submenu::new("Select Microphone", true);
    let default_item = CheckMenuItem::with_id(
        "mic_default",
        "Default Windows Device",
        true,
        cfg.device_id.is_none(),
        None,
    );
    let _ = mic_menu.append(&default_item);
    for (id, name) in devices {
        let is_sel = cfg.device_id.as_ref() == Some(id);
        let key = format!("mic_{id}");
        let item = CheckMenuItem::with_id(key, name, true, is_sel, None);
        let _ = mic_menu.append(&item);
    }
    let _ = menu.append(&mic_menu);

    let _ = menu.append(&PredefinedMenuItem::separator());

    // Tray checkmarks reflect whether ANY monitor has the feature enabled
    let osd_any_enabled = cfg.osd.values().any(|o| o.enabled);
    let overlay_any_enabled = cfg.persistent_overlay.values().any(|o| o.enabled);

    let sound_item = CheckMenuItem::with_id(
        "toggle_sound",
        "Play Sound on Toggle",
        true,
        cfg.beep_enabled,
        None,
    );
    let osd_item = CheckMenuItem::with_id(
        "toggle_osd",
        "Enable OSD Notification",
        true,
        osd_any_enabled,
        None,
    );
    let overlay_item = CheckMenuItem::with_id(
        "toggle_overlay",
        "Show Persistent Overlay",
        true,
        overlay_any_enabled,
        None,
    );
    let boot_item = CheckMenuItem::with_id(
        "toggle_boot",
        "Start on Boot",
        true,
        run_on_startup,
        None,
    );

    let _ = menu.append_items(&[
        &sound_item,
        &osd_item,
        &overlay_item,
        &boot_item,
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("settings", "Settings", true, None),
        &MenuItem::with_id("help", "Help", true, None),
        &MenuItem::with_id("about", "About", true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("quit", "Exit", true, None),
    ]);

    menu
}

/// Cheap fingerprint of everything the tray menu displays, so `refresh` can
/// rebuild it only when the config or device list actually changed.
fn menu_fingerprint(cfg: &AppConfig, devices: &[(String, String)], run_on_startup: bool) -> u64 {
    let mut hasher = DefaultHasher::new();
    cfg.device_id.hash(&mut hasher);
    cfg.beep_enabled.hash(&mut hasher);
    cfg.osd.values().any(|o| o.enabled).hash(&mut hasher);
    cfg.persistent_overlay
        .values()
        .any(|o| o.enabled)
        .hash(&mut hasher);
    run_on_startup.hash(&mut hasher);
    for (id, name) in devices {
        id.hash(&mut hasher);
        name.hash(&mut hasher);
    }
    hasher.finish()
}

/// Create the tray icon, install the global event handlers and store the icon
/// in a GPUI global so it lives as long as the app.
pub fn install(cx: &mut App, sink: EventSink) {
    let (muted, cfg, devices, run_on_startup) = {
        let model = MicModel::global(cx);
        let model = model.read(cx);
        (
            model.muted,
            model.config.clone(),
            model.devices.clone(),
            model.run_on_startup,
        )
    };

    let is_light = theme::is_system_light_theme();
    let Some(icon) = load_icon(muted, is_light) else {
        tracing::error!("Failed to decode tray icon; tray disabled");
        return;
    };

    let menu = build_menu(&cfg, &devices, run_on_startup);
    let tray = match TrayIconBuilder::new()
        .with_id("main")
        .with_icon(icon)
        .with_tooltip(tooltip(muted))
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
    {
        Ok(tray) => tray,
        Err(e) => {
            tracing::error!(error = %e, "Failed to create tray icon");
            return;
        }
    };

    let click_sink = sink.clone();
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            click_sink.send(UiEvent::Tray(TrayCmd::LeftClick));
        }
    }));

    let menu_sink = sink;
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        menu_sink.send(UiEvent::Tray(TrayCmd::Menu(event.id.as_ref().to_string())));
    }));

    let fingerprint = menu_fingerprint(&cfg, &devices, run_on_startup);

    cx.set_global(TrayGlobal {
        tray,
        last_muted: Some(muted),
        last_light: is_light,
        last_menu: Some(fingerprint),
        last_theme_check: std::time::Instant::now(),
    });

    tracing::info!("System tray installed");
}

/// Refresh the icon/tooltip (mute or theme changed) and rebuild the menu when
/// the config/device snapshot changed.
pub fn refresh(cx: &mut App) {
    if !cx.has_global::<TrayGlobal>() {
        return;
    }

    let model = MicModel::global(cx);
    // Cheap every-call work: mute + menu fingerprint from borrowed data. The
    // config/device clones only happen when the menu actually changes.
    let (muted, fingerprint) = {
        let model = model.read(cx);
        (
            model.muted,
            menu_fingerprint(&model.config, &model.devices, model.run_on_startup),
        )
    };

    let is_light = {
        let global = cx.global_mut::<TrayGlobal>();
        let now = std::time::Instant::now();
        if now.duration_since(global.last_theme_check) >= std::time::Duration::from_secs(2) {
            global.last_theme_check = now;
            theme::is_system_light_theme()
        } else {
            global.last_light
        }
    };

    let global = cx.global_mut::<TrayGlobal>();
    if global.last_muted != Some(muted) || global.last_light != is_light {
        match load_icon(muted, is_light) {
            Some(icon) => {
                let _ = global.tray.set_icon(Some(icon));
                let _ = global.tray.set_tooltip(Some(tooltip(muted)));
                global.last_muted = Some(muted);
                global.last_light = is_light;
            }
            None => tracing::error!("Failed to decode tray icon"),
        }
    }

    if global.last_menu != Some(fingerprint) {
        let (cfg, devices, run_on_startup) = {
            let model = model.read(cx);
            (
                model.config.clone(),
                model.devices.clone(),
                model.run_on_startup,
            )
        };
        let global = cx.global_mut::<TrayGlobal>();
        global
            .tray
            .set_menu(Some(Box::new(build_menu(&cfg, &devices, run_on_startup))));
        global.last_menu = Some(fingerprint);
    }
}

/// Apply one tray interaction on the main thread.
pub fn handle(cmd: TrayCmd, cx: &mut App) {
    match cmd {
        TrayCmd::LeftClick => {
            tracing::info!("Tray left-click: toggling mute");
            with_model(cx, |model, _cx| model.toggle_mute());
        }
        TrayCmd::Menu(id) => {
            if handle_menu(&id, cx) {
                // Config/selection changes rebuild the menu immediately.
                refresh(cx);
            }
        }
    }
}

/// Returns `false` when the app is quitting (no further UI work).
fn handle_menu(id: &str, cx: &mut App) -> bool {
    tracing::info!(id, "Tray menu event fired");
    match id {
        "quit" => {
            cx.quit();
            false
        }
        "toggle_mute" => {
            with_model(cx, |model, _cx| model.toggle_mute());
            true
        }
        "toggle_sound" => {
            with_model(cx, |model, cx| {
                model.edit_config(cx, |cfg| cfg.beep_enabled = !cfg.beep_enabled);
            });
            true
        }
        "toggle_osd" => {
            with_model(cx, |model, cx| {
                model.edit_config(cx, |cfg| {
                    let any_enabled = cfg.osd.values().any(|o| o.enabled);
                    for osd_cfg in cfg.osd.values_mut() {
                        osd_cfg.enabled = !any_enabled;
                    }
                });
            });
            true
        }
        "toggle_overlay" => {
            with_model(cx, |model, cx| {
                model.edit_config(cx, |cfg| {
                    let any_enabled = cfg.persistent_overlay.values().any(|o| o.enabled);
                    for overlay_cfg in cfg.persistent_overlay.values_mut() {
                        overlay_cfg.enabled = !any_enabled;
                    }
                });
            });
            true
        }
        "toggle_boot" => {
            let enable = {
                let model = MicModel::global(cx);
                !model.read(cx).run_on_startup
            };
            with_model(cx, |model, cx| model.set_run_on_startup(enable, cx));
            true
        }
        "settings" => {
            tracing::info!("Settings menu item clicked");
            crate::app::show_settings(cx);
            true
        }
        "help" => {
            // Same URL as the Tauri app.
            if let Err(e) = open::that("https://github.com/madbeat14/MicMute-RS-Tauri") {
                tracing::error!(error = %e, "Failed to open help URL");
            }
            true
        }
        "about" => {
            crate::app::show_about(cx);
            true
        }
        id if id.starts_with("mic_") => {
            let dev_id = &id[4..];
            let new_device_id = if dev_id == "default" {
                None
            } else {
                Some(dev_id.to_string())
            };
            with_model(cx, |model, cx| model.set_device(new_device_id, cx));
            true
        }
        _ => {
            tracing::debug!(id, "Unhandled tray menu item");
            true
        }
    }
}

fn with_model(cx: &mut App, f: impl FnOnce(&mut MicModel, &mut Context<MicModel>)) {
    let model = MicModel::global(cx);
    model.update(cx, |model, cx| f(model, cx));
}
