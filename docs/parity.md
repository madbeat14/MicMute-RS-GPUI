# Tauri -> GPUI parity audit

Scope: every user-visible behaviour and control in `MicMute-RS-Tauri` checked
against the GPUI port. Sources read read-only: the Tauri `README.md` feature
list and Usage table, `CLAUDE.md`, `CHANGELOG.md`, all `#[tauri::command]`
handlers in `commands.rs`, all tray menu ids in `lib.rs`, every control id in
`frontend/index.html`, and `overlay.js`, `osd.js`, `about.html`. Status legend:

- **Done** - already behaves the same (or better) in GPUI.
- **Fixed in this step** - gap found here and closed in Step 5.
- **Intentionally different** - deliberate native-GPUI equivalent; reason given.
- **Not ported** - only a Tauri/webview implementation detail, or a known larger gap listed at the end.

GPUI paths are relative to `src/` unless stated otherwise.

## 0. README feature checklist

| Tauri README feature | Status | GPUI implementation |
|---|---|---|
| Global hotkey, toggle/separate, media keys | Done | `core/hotkey.rs`, `worker.rs`, `ui/settings/hotkeys.rs` |
| System tray, left-click toggle + right-click menu | Done | `tray.rs`, `events.rs`, `app.rs` |
| Always-on-top persistent overlay, draggable, mute + VU | Done | `ui/windows.rs`, `ui/overlay.rs`, `win32.rs` |
| On-screen display popup on toggle | Done | `ui/windows.rs`, `ui/osd.rs` |
| Multi-monitor overlay/OSD, up to two monitors | Done | `ui/windows.rs`, `monitors.rs`, `MAX_MONITOR_WINDOWS` |
| Multi-device sync | Done | `core/audio.rs` sync + Devices tab |
| AFK auto-mute | Done | `worker.rs` AFK check, Settings switch/timeout |
| AFK auto-restore on activity (README claim) | Intentionally different | Tauri code only auto-mutes; GPUI matches the code, no undocumented restore |
| Audio feedback (beep/custom WAV, volume) | Done | `core/audio.rs`, `worker.rs`, Audio tab |
| Run on startup (Task Scheduler, tray/settings sync) | Done | `core/startup.rs`, `model.rs`, tray + System tab |
| Theme detection (system + overlay background) | Done | `core/theme.rs`, `ui/overlay.rs`, `ui/settings/mod.rs` |
| Portable single executable | Done | release workflow; `micmute-gpui.exe` |
| NSIS setup + WiX MSI bundles | Done | `installer/nsis/installer.nsi`, `installer/wix/main.wxs`, `installer/build-installers.ps1`; per-user setup and per-machine MSI, separate identity from the Tauri package, keep `%LOCALAPPDATA%\MicMute`, conditional `MicMuteStartup` task removal |

## 1. Runtime and backend behaviours

| Behaviour | Tauri source | Status | GPUI implementation |
|---|---|---|---|
| Panic hook logs payload/location and mirrors to stderr | `lib.rs:run` | Done | `main.rs::install_panic_hook` |
| Log file `%TEMP%\micmute_debug.log`, default `debug`, stderr fallback | `lib.rs:run` | Done | `main.rs::init_logging` |
| `ABOVE_NORMAL_PRIORITY_CLASS` | `lib.rs:run` | Done | `app.rs::start` |
| Keyboard hook installed after 200 ms (last in hook chain) | `lib.rs` setup | Done | `app.rs::start` |
| Persistent single audio worker + COM reconnection | `lib.rs::spawn_audio_worker` | Done | `worker.rs::spawn_audio_worker`, `core/audio.rs` |
| External mute detection about 10 Hz | `lib.rs::spawn_audio_worker` | Done | `worker.rs` peak poll |
| Follow default capture device changes every 2 s | `lib.rs::spawn_audio_worker` | Done | `worker.rs` device check |
| Rebuild controller after repeated COM errors | `lib.rs::spawn_audio_worker` | Done | `worker.rs` `MAX_COM_ERRORS_BEFORE_RECONNECT` |
| Re-sync mute after reconnect | `lib.rs::resync_after_reconnect` | Done | `worker.rs::resync_after_reconnect` |
| AFK auto-mute after idle timeout | `lib.rs::spawn_hotkey_loop` | Done | `worker.rs::spawn_hotkey_loop` |
| Auto-restore after AFK (README claim) | README only | Intentionally different | Tauri code only auto-mutes; GPUI matches the actual code. No restore is invented. |
| Hotkey poll cache and 5 s reinstall maintenance | `lib.rs::spawn_hotkey_loop`, `hotkey.rs` | Done | `worker.rs`, `core/hotkey.rs` |
| Dual interception (`WH_KEYBOARD_LL` + `RegisterHotKey` backup) | `core/hotkey.rs` | Done | `core/hotkey.rs` (copied) |
| Re-assert overlay topmost every 500 ms | `lib.rs::spawn_hotkey_loop` | Done | `worker.rs` -> `UiEvent::ReassertTopmost` -> `windows.rs` |
| Monitor auto-entries for every connected monitor | `lib.rs` setup | Done | `app.rs`, `ui/windows.rs`, `monitors.rs::ensure_monitor_entries` |
| Preset coordinates written back to config and persisted on save | `commands.rs::update_config` + `sync_overlay_windows` | Fixed in this step | `model.rs::update_config` now normalizes preset x/y before persisting (`monitors.rs::normalize_preset_positions`). |
| Config migration (flat overlay/OSD -> per-monitor maps, old `hotkey.mode`) | `config.rs::load` | Done | `core/config.rs` (copied) |
| Config validation/clamping | `config.rs::validate` | Done | `core/config.rs` |
| Config save lock + atomic write + error logging | `config.rs`, `persist_config` | Done | `core/config.rs`, `state.rs` |
| Background Tauri command config changes emitted to all windows | `sync_tray_and_emit` + JS events | Done | `MicModel` events + direct view observation |
| Close request on Settings/About hides, does not quit | `lib.rs::on_window_event` | Done | `ui/settings/mod.rs`, `ui/about.rs` |
| Startup is hidden to tray | Tauri config `visible:false` | Done | No main window; tray only |
| First Settings show is instant and quiet | Step 4 known issue | Fixed in this step | Settings window is pre-created hidden; widget state is deferred until show and the header icon skips zero-size layout passes. Measured first show <1 ms, no zero-size render log. |
| System tab renders its whole card stack at the default size and after resize | Step 4 capture issue | Fixed in this step | Scroll body hardened (`w_full`/`bg`/flex sizing), resize repaint observer added; the step-4 black band was reproduced only when the capture included a window partly outside the display/occluded. Default and resized captures are complete. |
| Forced theme for dev captures (`MICMUTE_FORCE_THEME`) | None (new) | Fixed in this step | `ui/settings/mod.rs::apply_system_theme`; settings + About. |

## 2. Tauri commands -> native equivalents

| Command | Status | GPUI equivalent |
|---|---|---|
| `get_state` | Done | `MicModel` fields fed by `UiEvent::State` (10 Hz) |
| `toggle_mute` | Done | `MicModel::toggle_mute` from tray/header/hotkey loop |
| `set_mute` | Done | `MicModel::set_mute`, hotkey loop separate mode |
| `get_config` | Done | `MicModel::config` / `SettingsView` draft |
| `update_config` | Done | `MicModel::update_config` (validate, hotkey registration, persist, event) |
| `get_devices` | Done | `MicModel::refresh_devices` + `DevicesChanged` |
| `get_cached_devices` | Done | `MicModel::devices` |
| `set_device` | Done | `MicModel::set_device` from Devices select/tray |
| `start_recording_hotkey` | Done | `MicModel::start_recording_hotkey` + 100 ms poll task |
| `stop_recording_hotkey` | Done | `MicModel::stop_recording_hotkey` |
| `get_recorded_hotkey` | Done | `MicModel::recorded_hotkey` |
| `set_run_on_startup_cmd` | Done | `MicModel::set_run_on_startup` (background schtasks/UAC) |
| `get_run_on_startup_cmd` | Done | `MicModel::run_on_startup` refreshed at startup |
| `preview_audio_feedback` | Done | `MicModel::preview_audio_feedback`; draft is flushed first so the current UI values are previewed |
| `open_url` | Intentionally different | No IPC/arbitrary URLs; Help/About use hard-coded https links via `open::that` |
| `get_app_version` | Done | `env!("CARGO_PKG_VERSION")` in Settings/About |
| `pick_audio_file` | Fixed in this step | `Window::prompt_for_paths` (native picker has no filter); the selected path is validated against the Tauri filter set (`wav`, `mp3`, `ogg`, case-insensitive) and rejected with a footer message without changing config (`audio::is_supported_audio_file`). |
| `get_overlay_background_is_light` | Done | `OverlayView` samples its own HWND every 2 s; `core/theme.rs` |
| `get_overlay_topmost_interval` | Done | `OVERLAY_TOPMOST_INTERVAL_MS` constant used by hotkey loop |
| `save_overlay_position` | Done | `MicModel::save_overlay_position`; validation/locked guard preserved |
| `get_monitors` | Done | `monitors::get_monitor_info` + `MicModel::monitors` |
| `get_window_monitor_key` | Done | Native windows are keyed by `MonitorInfo::label_key`; no lookup IPC needed |

## 3. Tray menu ids

| Id | Status | GPUI implementation |
|---|---|---|
| `toggle_mute` | Done | `tray.rs` -> `MicModel::toggle_mute` |
| `mic_default` | Done | `tray.rs` -> `MicModel::set_device(None)` |
| `mic_<id>` | Done | `tray.rs` -> `MicModel::set_device(Some(id))` |
| `toggle_sound` | Done | `tray.rs` -> `edit_config(beep_enabled)` |
| `toggle_osd` | Done | `tray.rs` all per-monitor OSD entries toggle as a group |
| `toggle_overlay` | Done | `tray.rs` all per-monitor overlay entries toggle as a group |
| `toggle_boot` | Done | `tray.rs` -> `MicModel::set_run_on_startup` |
| `settings` | Done | `app::show_settings` |
| `help` | Done | Hard-coded GitHub repository URL |
| `about` | Done | `app::show_about` |
| `quit` | Done | `cx.quit()` |

Tray checkmarks (any-monitor OSD/overlay, sound, boot), left-click toggle, tooltip
version/state, light/dark icon selection and menu rebuilds are all implemented in
`tray.rs`; no id is unhandled.

## 4. Settings control ids

Every id in `frontend/index.html` is listed here.

| Tab / id | Status | GPUI equivalent |
|---|---|---|
| Global `btn-tab-devices` | Done | `TabBar` "Devices" |
| Global `btn-tab-audio` | Done | `TabBar` "Audio" |
| Global `btn-tab-hotkeys` | Done | `TabBar` "Hotkeys" |
| Global `btn-tab-overlay` | Done | `TabBar` "Overlay" |
| Global `btn-tab-osd` | Done | `TabBar` "OSD" |
| Global `btn-tab-system` | Done | `TabBar` "System & Startup" |
| Global `btn-toggle-mute` | Done | `SettingsHeader` Mute/Unmute button |
| Global `btn-mute-icon` | Done | `SettingsHeader` mic SVG |
| Global `mute-status` | Done | `SettingsHeader` Active/Muted badge |
| Global `vu-bar` | Done | `SettingsHeader` 10 Hz VU bar |
| Global `debug-msg` | Done | `SettingsView` footer status (3 s auto-clear) |
| Global `btn-save` | Done | Footer "Save Settings" immediate save |
| Devices `tab-devices` / `sec-device` | Done | Devices tab + `section_card` |
| Devices `sel-device` | Done | Primary mic `Select` |
| Devices `btn-refresh-devices` | Done | Refresh button |
| Devices `sec-sync` / `sync-list` | Done | Sync Devices card + checkboxes |
| Audio `tab-audio` / `sec-audio` | Done | Audio tab + `section_card` |
| Audio `chk-beep` | Done | Enable Audio Feedback switch |
| Audio `radio-beep` / `radio-custom` | Done | Audio mode `RadioGroup` |
| Audio `audio-custom-controls` | Done | Custom panels shown in custom mode |
| Audio `path-mute` / `path-unmute` | Done | Read-only displayed path text (same read-only intent) |
| Audio `btn-browse-mute` / `btn-browse-unmute` | Done | Browse file picker |
| Audio `btn-preview-mute` / `btn-preview-unmute` | Done | Preview custom sound |
| Audio `vol-mute-val` / `vol-unmute-val` | Done | Volume labels |
| Audio `slider-vol-mute` / `slider-vol-unmute` | Done | Volume sliders (0-100) |
| Audio `audio-beep-controls` | Done | Beep panels shown in beep mode |
| Audio `beep-mute-freq` / `beep-mute-dur` / `beep-mute-count` | Done | Inputs, clamped to config.rs bounds |
| Audio `beep-unmute-freq` / `beep-unmute-dur` / `beep-unmute-count` | Done | Inputs, clamped to config.rs bounds |
| Audio `btn-preview-beep-mute` / `btn-preview-beep-unmute` | Done | Preview beeps |
| Hotkeys `tab-hotkeys` / `sec-hotkeys` | Done | Hotkeys tab + `section_card` |
| Hotkeys `hk-mode-toggle` / `hk-mode-sep` | Done | Single/Separate `RadioGroup` |
| Hotkeys `hotkey-rows` | Fixed in this step | Generated Toggle/Mute/Unmute rows with a per-row `Select` (`SelectState` created once per key) listing Tauri's exact `COMMON_KEYS` plus a custom VK entry, kept in sync with Record/Clear/config reloads, alongside Record/Clear and VK names. |
| Overlay `tab-overlay` / `sec-overlay` | Done | Overlay tab + `section_card` |
| Overlay `sel-overlay-monitor` | Done | Monitor `Select` |
| Overlay `chk-overlay` | Done | Enable Overlay switch |
| Overlay `overlay-options` | Fixed in this step | Dimmed and mouse-blocked while disabled, matching `pointer-events:none` |
| Overlay `chk-overlay-vu` | Done | Show VU Meter Dot switch |
| Overlay `chk-overlay-locked` | Done | Lock Position switch |
| Overlay `sel-overlay-pos` | Done | Position preset `Select`; presets are implemented (Tauri analysis had them inert) |
| Overlay `sel-overlay-theme` | Done | Auto/Dark/Light `Select` |
| Overlay `overlay-scale-val` / `slider-overlay-scale` | Done | Size label + 16-256 slider |
| Overlay `btn-sync-overlay-size` | Done | Proportional sync across monitors |
| Overlay `overlay-opacity-val` / `slider-overlay-opacity` | Done | Opacity label + 10-100 slider |
| Overlay `overlay-sens-val` / `slider-overlay-sens` | Done | Sensitivity label + 1-50 slider |
| OSD `tab-osd` / `sec-osd` | Done | OSD tab + `section_card` |
| OSD `sel-osd-monitor` | Done | Monitor `Select` |
| OSD `chk-osd` | Done | Enable OSD switch |
| OSD `osd-options` | Fixed in this step | Dimmed and mouse-blocked while disabled |
| OSD `osd-dur-val` / `slider-osd-dur` | Done | Duration label + 500-5000 ms slider |
| OSD `osd-size-val` / `slider-osd-size` | Done | Size label + 50-300 slider |
| OSD `btn-sync-osd-size` | Done | Proportional sync across monitors |
| OSD `osd-opacity-val` / `slider-osd-opacity` | Done | Opacity label + 10-100 slider |
| OSD `sel-osd-theme` | Done | Auto/Dark/Light `Select` |
| OSD `sel-osd-pos` | Done | Top/Center/Bottom `Select` |
| System `tab-system` / `sec-system` | Done | System tab + `section_card` |
| System `chk-startup` | Done | Boot switch driven by actual `MicModel::run_on_startup` |
| System `chk-afk` | Done | AFK switch |
| System `afk-timeout-row` | Fixed in this step | Dimmed and mouse-blocked while AFK disabled |
| System `afk-timeout-val` / `slider-afk-timeout` | Done | Timeout label + 5-3600 s slider |
| System `sec-about` | Done | Help & About card |
| System `settings-app-version` | Done | "MicMuteRs v0.2.0" |
| System `link-help` | Done | GitHub Repository button |

## 5. Overlay, OSD and About behaviour

| Behaviour | Tauri source | Status | GPUI implementation |
|---|---|---|---|
| Overlay always-on-top transparent window per monitor (max 2) | `lib.rs::sync_overlay_windows`, `overlay.js` | Done | `ui/windows.rs::WindowManager`, `ui/overlay.rs` |
| Overlay is not a taskbar button | Tauri `skipTaskbar` | Done | `WindowKind::PopUp` + `win32::make_popup` |
| Icon theme Auto samples screen behind that window | `overlay.js` + `utils/theme` | Done | `OverlayView` background sampling every 2 s |
| Explicit Dark/Light icon themes | `overlay.js` | Done | `ui::icon_path` / `icon_color` |
| Opacity and scale applied to icon/window | `overlay.js` | Done | Root opacity, `overlay_logical_size` / physical resize |
| VU dot only when unmuted and peak above sensitivity | `overlay.js` | Done | `OverlayView` render |
| Drag when unlocked, click-through when locked | `overlay.js` + `apply_overlay_config` | Done | `WindowControlArea::Drag`, FIFO click-through |
| Drag position saved after debounce | `overlay.js` (300 ms) | Fixed in this step | 300 ms debounce in `OverlayView::schedule_position_save` |
| Position save ignores locked/programmatic/uninitialized moves | `overlay.js::saveCurrentPosition` | Done | `OverlayView` armed/suppression guards |
| Topmost re-assertion | `overlay.js` interval + hotkey loop | Done | `UiEvent::ReassertTopmost` + `win32::force_topmost_all` |
| OSD per-monitor window, max 2 | `osd.js`, `trigger_osd` | Done | `WindowManager::trigger_osd`, `ui/osd.rs` |
| OSD only on explicit mute toggle/finalize | `finalize_mute_change` | Done | `MicModelEvent::MuteToggled` |
| OSD position Top=50, Bottom=100 above edge, Center | `trigger_osd` | Done | `osd_position` |
| OSD background sample before show for Auto | `trigger_osd` | Done | background executor samples before `show_no_activate` |
| OSD pop-in/fade-out and 300 ms fade before hide | `osd.js` + CSS | Done | `OsdView` animations + generation timer |
| OSD retrigger generation, stale timers ignored | `OsdTimer` | Done | `OsdGeneration` |
| About title/version/description/repo/author | `about.html` | Done | `ui/about.rs` |
| About 360x280, non-resizable, decorated, centered, skip taskbar | `tauri.conf.json`, `about` handler | Done | `ui/about.rs`; taskbar exclusion via `win32` |
| About hide on X, reuse window | `on_window_event` | Done | `ui/about.rs` |
| About re-center on every show | `handle_tray_event` calls `center()` | Intentionally different | Centered once at creation; harmless on one monitor, avoids moving a window the user may have placed |

## 6. CHANGELOG user-visible items

| Item | Status | GPUI notes |
|---|---|---|
| COLORREF byte-order fix in background brightness | Done | `core/theme.rs` samples BGR correctly |
| COM `GetMixFormat` RAII guard | Done | `core/audio.rs::CoTaskMemGuard` |
| URL scheme validation | Intentionally different | No arbitrary URL IPC; hard-coded links |
| Config validation/clamping | Done | `core/config.rs::validate` |
| Log config save errors | Done | `persist_config` call sites log errors |
| Audio sink leak / instant feedback on rapid toggles | Done | Single audio worker keeps latest `Sink` (`worker.rs`) |
| One persistent audio worker thread | Done | `worker.rs::spawn_audio_worker` |
| OSD generation tracking | Done | `osd::OsdGeneration` |
| Hotkey config cache + AFK throttle | Done | `worker.rs` cached values, 1 s AFK check |
| Lower process priority to ABOVE_NORMAL | Done | `app.rs` |
| Dual-layer hotkey interception | Done | `core/hotkey.rs` |
| Position presets actually work | Done | `monitors::calculate_preset_position`, settings save |
| Monitor coordinate sync with disk | Fixed in this step | `monitors::normalize_preset_positions` called by `MicModel::update_config` |
| Hotkey recording timer leak fix | Done | Poll task exits on generation change/timeout |
| JS `innerHTML` replacement | Intentionally different | Native Rust widgets; no DOM/XSS surface |
| Settings window auto-fit | Intentionally different | Step 4 fixed 580x600 window with scrolling; Tauri resized to content |
| VU poll 100 ms | Done | Audio worker 100 ms state samples |
| Debug message 3 s clear | Done | `SettingsView::show_debug` |
| README "portable single exe" | Done | Release workflow uploads `micmute-gpui.exe` |

## 7. Open gaps (larger than ~100 lines or outside this step)

1. **Diagnostic binaries** (`diagnostics`, `test_audio_playback`,
   `test_cx31993`, `test_direct_mute`, `test_meter`, `test_peak`): dev-only
   Tauri tools, not ported. `cargo test` covers the pure logic.
2. **Settings auto-fit width/height**: intentionally omitted in favor of the
   approved fixed 580x600 scrollable window.
