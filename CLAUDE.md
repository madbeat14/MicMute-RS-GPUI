# CLAUDE.md

Guidance for working on MicMute-RS-GPUI, the native GPUI port of
MicMute-RS-Tauri.

## Project overview

A Windows-only system-tray microphone mute utility. The whole UI is native GPUI
(`gpui-kit = 0.11.0` / `gpui-pre 0.3.14`), not a webview. The runtime is a
faithful port of the Tauri backend in `src/core/`, with the command/event layer
replaced by a single main-thread model.

## Build / run / test

```powershell
cargo build
cargo build --release          # target/release/micmute-gpui.exe
cargo clippy --all-targets     # keep at zero warnings
cargo test

# MSI (WiX 3.14) + NSIS setup from the release exe, into target\release\bundle\
# (-SkipMsi / -SkipNsis to build only one)
.\installer\build-installers.ps1

# Show the settings window on startup
$env:MICMUTE_SHOW_SETTINGS='1'; cargo run

# Smoke tests (write to %TEMP%\micmute_debug.log)
$env:MICMUTE_SELFTEST='1';       cargo run   # mute toggles + settings + quit
$env:MICMUTE_SELFTEST='overlay'; cargo run   # overlay/OSD off/on + quit
$env:MICMUTE_SELFTEST='ui';      cargo run   # settings, Play Sound off/on, About, quit

# Screenshot helper (dev-only)
$env:MICMUTE_FORCE_THEME='light'; cargo run
```

The app loads the real config at `%LOCALAPPDATA%\MicMute\data\mic_config.json`.
Back it up before automated tests that save settings and restore it afterwards.
The file is shared with the Tauri build; do not run both apps simultaneously.

## Architecture

```
audio worker ─┐
hotkey loop  ─┼─> EventSink (futures mpsc) ─> main-thread async loop
tray callbacks┘                                      │
                                                     ├─> MicModel (GPUI entity)
                                                     └─> tray::handle / refresh
                                                              │
                                         settings / overlay / OSD / About views
```

- `src/app.rs` - GPUI application entry, startup order, single event-loop
  consumer, `MICMUTE_*` self-tests.
- `src/state.rs` - shared `AppState` (`Arc<Mutex<...>>` / atomics) and
  `persist_config`; `AudioMsg` sent to the worker.
- `src/worker.rs` - persistent audio worker (COM/STA isolation, reconnect,
  default-device follow, external mute detection, peak samples) and the hotkey
  polling loop (hotkey routing, AFK, topmost ticks, hook maintenance).
- `src/model.rs` - `MicModel`: the only UI-facing state; `update_config`,
  device selection, overlay position, audio preview, hotkey recording,
  startup, monitor refresh, `MicModelEvent`s.
- `src/events.rs` - `UiEvent` / `EventSink`; background threads never touch GPUI.
- `src/tray.rs` - tray icon/menu, all menu ids, theme-aware icon, rebuilds only
  when a fingerprint changes.
- `src/win32.rs` - Win32 helpers and the FIFO worker (see below).
- `src/monitors.rs` - Win32 monitor enumeration, per-monitor keys, preset and
  clamped overlay geometry, config entry creation.
- `src/ui/windows.rs` - `WindowManager`: creates/removes per-monitor overlay and
  OSD windows and reconciles them with config.
- `src/ui/overlay.rs`, `src/ui/osd.rs` - native overlay/OSD views.
- `src/ui/settings/` - six-tab settings window, widget states, draft/debounce.
- `src/ui/about.rs` - lazy About window.
- `src/core/` - framework-agnostic backend copied from MicMute-RS-Tauri:
  `audio`, `config`, `hotkey`, `startup`, `theme`, `utils`, `constants`,
  `error`, `com_interfaces`. Keep it in sync with the Tauri repo.

### FIFO Win32 worker

All `ShowWindow`/`SetWindowPos`/`SetWindowLongPtr` calls for overlays, OSD and
About go through `win32::enqueue` (one `win32-worker` thread, strict FIFO).
Reasons:

1. Calling Win32 while `App` is mutably borrowed can synchronously dispatch
   `WM_SIZE`/`WM_MOVE` and re-enter GPUI (`RefCell already borrowed`).
2. Order matters: `make_popup` must run before `set_bounds_physical` or the
   caption frame clamps the height to `SM_CYTRACK` (39 px).
3. Click-through, bounds and show must stay ordered so a window is never
   briefly interactive or visible at the wrong size.

Do not replace this with per-call `thread::spawn` or direct synchronous calls.
`set_bounds_blocking` is only for the OSD background sampling path (already off
the main thread).

### Windows and kinds

- Settings: normal decorated window, 580x600 logical, min 480x300, hidden by
  default. Created at startup; first show is a fast show/activate. The header
  icon is omitted on a zero-size layout pass (GPUI's SVG renderer errors there).
- About: normal decorated 360x280, lazy on first tray About, reused, X hides,
  `WS_EX_TOOLWINDOW` (no taskbar) via `win32::exclude_from_taskbar`.
- Overlay/OSD: GPUI `WindowKind::PopUp`, transparent, no title bar, no taskbar,
  one per monitor (max 2). `make_popup` converts GPUI's `WS_OVERLAPPED` style
  to a real `WS_POPUP` so DWM does not add a shadow/dark tint.
- Per-monitor config/window keys are `MonitorInfo::label_key`: `"primary"` for
  the primary display, otherwise `sanitize_label(name)` (e.g.
  `____DISPLAY2`). Overlay/OSD windows are keyed by these strings, not by the
  Tauri window labels.

## Conventions

- Never block the GPUI main thread: COM/audio, schtasks/UAC, monitor
  enumeration, file dialogs and pixel sampling run on background executors or
  dedicated threads.
- All Win32 window-state changes go through the FIFO worker (see above).
- Background threads must not touch GPUI; send a `UiEvent` via `EventSink`.
- Use `persist_config`/`AppConfig::save` (atomic write + `SAVE_LOCK`); do not
  write the JSON ad hoc.
- Avoid `unwrap`/`expect` on runtime paths (tests may use them).
- Widget state entities (selects, sliders, inputs) are created once. Update
  them with `set_items`/`set_value`; never recreate children per frame.
- The Settings view keeps a draft `AppConfig`; edits schedule a 300 ms debounced
  save with a generation counter. `ConfigChanged` from the tray reloads the
  draft only when no local save is pending.
- Only the Settings header observes the model's 10 Hz peak samples. The rest of
  the settings view must not rebuild select delegates/device lists per frame.
- Keep `src/core/` behaviour aligned with the Tauri repo; when a bug is fixed
  there, port it here and add a regression test where possible.

## GPUI 0.3.14/gpui-kit 0.11 gotchas that bit us

Detailed notes: `docs/gpui-kit-0.11-notes.md`.

- **PopUp shadow/size**: GPUI PopUp windows are created `WS_OVERLAPPED`; DWM
  adds a caption/shadow over the transparent DirectComposition surface and
  `SetWindowPos` clamps height. Call `win32::make_popup(hwnd)` before bounds.
- **Dragging on Windows**: `Window::start_window_move()` is a no-op on Windows.
  Use `WindowControlArea::Drag` on the draggable element (the overlay root when
  unlocked). Locked overlays are click-through, so they never drag.
- **`ShowWindow` re-entrancy**: `ShowWindow`/`SetWindowPos` from inside an App
  update can dispatch window messages synchronously and re-enter GPUI. Use
  `ShowWindowAsync` (via `win32::show_window/hide`) or the FIFO worker.
- **Theme timing**: call `Theme::change(mode, Some(window), cx)` after a window
  exists, not inside its build closure. On a hidden zero-sized window it can
  trigger an SVG zero-size render; the Settings and About icon renders guard
  that pass.
- **SVG tint**: GPUI renders SVGs as alpha masks; set `.text_color(...)` or the
  icon is invisible. Use `ui::icon_path` / `ui::icon_color`.
- **`open_window` wraps the view in `Root`**: `AnyWindowHandle::update` gives an
  `AnyView`, not your `SettingsView`; keep the `Entity<SettingsView>` when you
  need to call view methods.
- **Widget events are entity events**: subscribe to `SelectEvent::Confirm`,
  `SliderEvent::{Change,Release}`, `InputEvent::Change`. `InputState::set_value`
  suppresses events, but guard handlers with a same-value check anyway.
- **Scroll containers**: `overflow_y_scrollbar()` needs a `min_h_0()` flex child;
  give the body `w_full`/background and force a notify on window resize.
- **Lazy state**: `SelectState::set_items` resets selection; call
  `set_selected_index` after it. Sliders clamp with `set_value`.

## CI / release

`.github/workflows/release.yml` runs on a `v*` tag: windows-latest, stable Rust,
cargo cache, `cargo test`, `cargo build --release`, WiX 3.14 (downloaded and
SHA-256 verified) plus NSIS (Chocolatey), `installer/build-installers.ps1`, then
uploads `target/release/micmute-gpui.exe`, the MSI, the NSIS setup and a SHA-256
file with softprops/action-gh-release.
