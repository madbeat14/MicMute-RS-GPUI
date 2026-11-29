# Changelog

All notable changes to MicMute-RS-GPUI. The config format is shared with
MicMute-RS-Tauri.

## [0.2.0] - 2026-11-29

Initial native GPUI port of MicMute-RS-Tauri.

### Added

- Native GPUI settings window with six tabs: Devices, Audio, Hotkeys, Overlay,
  OSD, System & Startup. Live mute status and 10 Hz VU bar in the header.
- Settings draft model with 300 ms debounced saves, immediate **Save Settings**,
  and tray-change reloads.
- Native persistent overlay windows (up to two monitors) with draggable icon,
  VU dot, lock/click-through, opacity, size, position presets, and Auto/Dark/Light
  icon themes with desktop pixel sampling.
- Native OSD windows with per-monitor duration, size, opacity, position, theme,
  pop-in/fade-out animation and generation-guarded hide timers.
- Native About window (lazy, reused, taskbar-excluded) with version and repo link.
- System tray with the complete Tauri menu: mute, microphone selection, sound,
  OSD, overlay, run on boot, Settings, Help, About, Exit; theme-aware icons.
- Global hotkeys (single or separate mute/unmute) with low-level hook,
  `RegisterHotKey` backup, hook maintenance, recording in Settings, and media-key
  support.
- Multi-monitor overlay/OSD config entries, preset clamping and proportional
  size sync; per-monitor config keys are compatible with Tauri.
- Audio feedback (beep or custom sound), volume, mute/unmute beep frequency,
  duration and count; previews apply the current settings draft.
- Run on startup via Task Scheduler with registry fallback; AFK auto-mute.
- WiX 3.14 MSI (`installer/wix/main.wxs`) and NSIS 3 setup
  (`installer/nsis/installer.nsi`) built by `installer/build-installers.ps1`;
  both close a running instance, register their own uninstall entry and only
  remove the shared `MicMuteStartup` scheduled task when it launches their own
  installation. The release workflow downloads WiX 3.14 (SHA-256 verified),
  installs NSIS with Chocolatey and uploads both packages.
- External mute detection, default-device following, COM reconnection and
  automatic controller recovery in the audio worker.
- Deferred native Win32 worker (FIFO) for popup styling, click-through, bounds
  and show/hide, avoiding GPUI re-entrancy.
- `MICMUTE_SHOW_SETTINGS`, `MICMUTE_SELFTEST=1|overlay|ui` and dev-only
  `MICMUTE_FORCE_THEME=light|dark` diagnostics; log file
  `%TEMP%\micmute_debug.log`.

### Changed

- Settings/About close buttons hide their windows instead of quitting.
- Settings window is created hidden and shown instantly on first use; the
  hidden zero-size SVG render warning is fixed.
- Hotkeys rows now have the Tauri common-key dropdown (`COMMON_KEYS` order and
  labels, plus a custom entry for a recorded off-list VK); it stays in sync
  with Record/Clear and config reloads.
- Picked sound files are validated against the Tauri filter set (`wav`, `mp3`,
  `ogg`, case-insensitive); unsupported files leave the config unchanged and
  show a footer error.
- Clearing a hotkey writes the Tauri `{"vk":0,"name":"None"}` value.

### Known gaps

- Diagnostics binaries from the Tauri repo are not ported.
