//! GPUI application wiring: runtime startup and the main-thread event loop.
//!
//! The settings and About windows live in [`crate::ui::settings`] and
//! [`crate::ui::about`]; the `show_*` helpers are re-exported here for the tray.

use std::borrow::Cow;
use std::sync::Arc;
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::*;

use crate::core::{config::AppConfig, startup};
use crate::events::{self, EventSink, TrayCmd, UiEvent};
use crate::model::{GlobalModel, MicModel, MicModelEvent};
use crate::monitors::{ensure_monitor_entries, get_monitor_info};
use crate::state::{AppState, init_hotkeys, persist_config};
use crate::tray;
use crate::worker;

pub use crate::ui::about::show_about;
pub use crate::ui::settings::show_settings;

/// Application SVG assets, embedded next to the kit's bundled icon catalog.
///
/// GPUI resolves `svg("mic_white.svg")` through the app's [`AssetSource`], so
/// the source must answer for both our files and the kit's icons: our table is
/// consulted first, then `assets::Assets` for everything else.
struct AppAssets;

/// Our own SVGs, as `(asset path, bytes)`. Kept in sync with `assets/`.
const APP_ASSETS: [(&str, &[u8]); 4] = [
    ("mic_black.svg", include_bytes!("../assets/mic_black.svg")),
    (
        "mic_muted_black.svg",
        include_bytes!("../assets/mic_muted_black.svg"),
    ),
    (
        "mic_muted_white.svg",
        include_bytes!("../assets/mic_muted_white.svg"),
    ),
    ("mic_white.svg", include_bytes!("../assets/mic_white.svg")),
];

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = APP_ASSETS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths: Vec<SharedString> = APP_ASSETS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect();
        paths.extend(gpui_kit::assets::Assets.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

pub fn run() {
    application().with_assets(AppAssets).run(|cx| {
        init(cx);
        start(cx);
    });
}

fn start(cx: &mut App) {
    tracing::info!("Starting MicMuteRs application");

    tracing::debug!("Loading config");
    let config = AppConfig::load();
    tracing::info!(
        device_id = config.device_id.as_deref().unwrap_or("<none>"),
        "loaded MicMute config"
    );

    tracing::debug!("Getting audio devices");
    // Run on a separate thread so COM (COINIT_MULTITHREADED) never contaminates
    // the GPUI main thread's apartment.
    let devices = std::thread::spawn(|| crate::core::audio::get_audio_devices().unwrap_or_default())
        .join()
        .unwrap_or_default();

    tracing::debug!("Initializing hotkeys");
    let hotkey_mgr = init_hotkeys(&config);

    unsafe {
        use windows::Win32::System::Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass,
        };
        let _ = SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
    }

    tracing::debug!("Creating audio channel");
    let (audio_tx, audio_rx) = std_mpsc::sync_channel(10);
    let initial_device_id = config.device_id.clone();

    let state = Arc::new(AppState {
        config: parking_lot::Mutex::new(config.clone()),
        hotkeys: parking_lot::Mutex::new(hotkey_mgr),
        is_muted: parking_lot::Mutex::new(false),
        peak_level: std::sync::atomic::AtomicU32::new(0),
        available_devices: parking_lot::Mutex::new(devices.clone()),
        audio_tx,
    });

    let (sink, rx) = events::channel();

    tracing::debug!("Spawning audio worker");
    worker::spawn_audio_worker(
        sink.clone(),
        Arc::clone(&state),
        audio_rx,
        initial_device_id,
    );

    // Install the keyboard hook after a short delay so it lands last in the
    // Windows hook chain (LIFO - last registered = first called).
    {
        let state_hk = Arc::clone(&state);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            let hk = state_hk.hotkeys.lock();
            hk.start_hook();
            tracing::info!("Keyboard hook installed");
        });
    }

    tracing::debug!("Spawning hotkey loop");
    worker::spawn_hotkey_loop(sink.clone(), Arc::clone(&state));

    // Ensure every connected monitor has per-monitor overlay/OSD entries.
    let monitors = get_monitor_info();
    tracing::info!(
        monitor_count = monitors.len(),
        keys = ?monitors
            .iter()
            .map(|monitor| monitor.label_key.as_str())
            .collect::<Vec<_>>(),
        "Monitors enumerated"
    );
    let cfg_dirty = {
        let mut cfg = state.config.lock();
        ensure_monitor_entries(&mut cfg, &monitors)
    };
    if cfg_dirty
        && let Err(e) = persist_config(&state)
    {
        tracing::error!(error = %e, "Failed to save auto-populated monitor configs");
    }

    let model = cx.new(|_| MicModel::new(Arc::clone(&state), monitors.clone()));
    cx.set_global(GlobalModel(model.clone()));

    // Overlay + OSD windows, driven by model events through a deferred effect
    // (the emitting entity is still borrowed inside the callback).
    crate::ui::windows::WindowManager::install(cx, &monitors);
    cx.subscribe(&model, |_model, event: &MicModelEvent, cx| {
        let event = event.clone();
        cx.defer(move |cx| crate::ui::windows::WindowManager::handle_model_event(event, cx));
    })
    .detach();

    // Cheap Win32 enumeration; refresh the monitor set every 5 s.
    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(Duration::from_secs(5)).await;
        cx.update(|cx| crate::ui::windows::WindowManager::refresh_monitors(false, cx));
    })
    .detach();

    tray::install(cx, sink.clone());
    crate::ui::settings::open_settings_window(cx, model.clone());

    // "Run on startup" needs schtasks/UAC; resolve it off the main thread.
    {
        let model = model.clone();
        cx.spawn(async move |cx| {
            let enabled = cx
                .background_executor()
                .spawn(async { startup::get_run_on_startup() })
                .await;
            cx.update(|cx| {
                model.update(cx, |model, cx| {
                    model.run_on_startup = enabled;
                    cx.notify();
                });
                tray::refresh(cx);
            });
        })
        .detach();
    }

    // Main-thread event loop: the single consumer of worker/tray events.
    {
        let model = model.clone();
        let mut rx = rx;
        cx.spawn(async move |cx| {
            while let Some(event) = rx.next().await {
                cx.update(|cx| match event {
                    UiEvent::Tray(cmd) => tray::handle(cmd, cx),
                    other => {
                        model.update(cx, |model, cx| model.apply_ui_event(other, cx));
                        tray::refresh(cx);
                    }
                });
            }
            tracing::debug!("UI event loop ended");
        })
        .detach();
    }

    if std::env::var("MICMUTE_SHOW_SETTINGS").as_deref() == Ok("1") {
        show_settings(cx);
    }

    match std::env::var("MICMUTE_SELFTEST").as_deref() {
        Ok("1") => spawn_selftest(sink, SelfTestMode::Mute),
        Ok("overlay") => spawn_selftest(sink, SelfTestMode::Overlay),
        Ok("ui") => spawn_selftest(sink, SelfTestMode::Ui),
        _ => {}
    }

    tracing::info!("MicMuteRs startup complete");
}

#[derive(Clone, Copy)]
enum SelfTestMode {
    /// Two mute toggles (OSD), Settings, Exit.
    Mute,
    /// Overlay and OSD tray toggles off/on, then Exit.
    Overlay,
    /// Settings and About via tray menu events, then Exit.
    Ui,
}

/// Dev aid: `MICMUTE_SELFTEST` drives the runtime without a human clicking.
///
/// * `=1`: two left-clicks (toggle mute) 2 s apart, then "Settings" (shows the
///   window) and finally "Exit". Each toggle triggers the OSD.
/// * `=overlay`: toggles the overlay and OSD tray items off and back on (so the
///   config ends unchanged), then exits. Exercises window create/hide/show.
/// * `=ui`: opens Settings, toggles "Play Sound" off/on through the tray menu
///   events (config ends unchanged), opens About and exits.
fn spawn_selftest(sink: EventSink, mode: SelfTestMode) {
    let (name, steps): (&str, Vec<(&str, TrayCmd, Duration)>) = match mode {
        SelfTestMode::Mute => (
            "mute",
            vec![
                ("first left-click", TrayCmd::LeftClick, Duration::from_secs(2)),
                ("second left-click", TrayCmd::LeftClick, Duration::from_secs(2)),
                (
                    "tray Settings",
                    TrayCmd::Menu("settings".to_string()),
                    Duration::from_secs(2),
                ),
                (
                    "tray Exit",
                    TrayCmd::Menu("quit".to_string()),
                    Duration::from_secs(2),
                ),
            ],
        ),
        SelfTestMode::Overlay => (
            "overlay",
            vec![
                (
                    "toggle_overlay off",
                    TrayCmd::Menu("toggle_overlay".to_string()),
                    Duration::from_secs(2),
                ),
                (
                    "toggle_overlay on",
                    TrayCmd::Menu("toggle_overlay".to_string()),
                    Duration::from_secs(2),
                ),
                (
                    "toggle_osd off",
                    TrayCmd::Menu("toggle_osd".to_string()),
                    Duration::from_secs(2),
                ),
                (
                    "toggle_osd on",
                    TrayCmd::Menu("toggle_osd".to_string()),
                    Duration::from_secs(2),
                ),
                (
                    "tray Exit",
                    TrayCmd::Menu("quit".to_string()),
                    Duration::from_secs(2),
                ),
            ],
        ),
        SelfTestMode::Ui => (
            "ui",
            vec![
                (
                    "tray Settings",
                    TrayCmd::Menu("settings".to_string()),
                    Duration::from_secs(1),
                ),
                (
                    "Play Sound off",
                    TrayCmd::Menu("toggle_sound".to_string()),
                    Duration::from_secs(3),
                ),
                (
                    "Play Sound on",
                    TrayCmd::Menu("toggle_sound".to_string()),
                    Duration::from_secs(3),
                ),
                (
                    "tray About",
                    TrayCmd::Menu("about".to_string()),
                    Duration::from_secs(3),
                ),
                (
                    "tray Exit",
                    TrayCmd::Menu("quit".to_string()),
                    Duration::from_secs(2),
                ),
            ],
        ),
    };

    tracing::info!(mode = name, "SELFTEST enabled");
    std::thread::spawn(move || {
        for (label, cmd, delay) in steps {
            if delay > Duration::ZERO {
                std::thread::sleep(delay);
            }
            tracing::info!(label, "SELFTEST: sending tray command");
            sink.send(UiEvent::Tray(cmd));
        }
    });
}

