# MicMuteRs (GPUI port)

A native Windows microphone mute utility written in Rust and
[GPUI](https://gpui.rs/) (via [gpui-kit 0.11](https://crates.io/crates/gpui-kit)).
This is the native GPUI port of
[MicMute-RS-Tauri](https://github.com/madbeat14/MicMute-RS-Tauri), itself a
rewrite of the original Python [MicMute](https://github.com/madbeat14/MicMute).

## Features

- **Global hotkey** - toggle or separate mute/unmute keys, including media keys
- **System tray** - left-click toggles mute; right-click opens the menu
- **Always-on-top overlay** - persistent draggable mic indicator with an optional
  voice-activity dot
- **On-screen display (OSD)** - transient popup on every explicit mute toggle
- **Multi-monitor** - independent overlay and OSD settings on up to two monitors
- **Multi-device sync** - mute/unmute several microphones together
- **AFK auto-mute** - mutes after a configurable idle timeout
- **Audio feedback** - beep or custom sound on mute/unmute, with volume control
- **Run on startup** - Windows Task Scheduler with registry fallback
- **Theme detection** - follows Windows light/dark mode, and samples the desktop
  behind the overlay for `Auto` icon colour
- **Portable** - one executable, no installer

## Installation

Download `micmute-gpui.exe` from the
[Releases](https://github.com/madbeat14/MicMute-RS-GPUI/releases) page, or build
it yourself (below). Windows 10/11 x64 is required.

### Build from source

Requires stable Rust and the MSVC toolchain (Visual Studio Build Tools with the
Windows SDK).

```powershell
git clone https://github.com/madbeat14/MicMute-RS-GPUI.git
cd MicMute-RS-GPUI
cargo build --release
```

The executable is `target/release/micmute-gpui.exe`.

## Usage

1. Run `micmute-gpui.exe`; it starts in the system tray.
2. Left-click the tray icon to toggle mute, or right-click for the menu.
3. Open **Settings** from the tray menu to configure the tabs:

| Tab | Options |
|-----|---------|
| **Devices** | Primary microphone, refresh, sync devices |
| **Audio** | Beep/custom sound feedback (WAV/MP3/OGG), volume, beep frequency/duration/count |
| **Hotkeys** | Single toggle or separate mute/unmute, common-key dropdown, record/clear |
| **Overlay** | Per-monitor size, opacity, VU dot, lock, position preset, theme |
| **OSD** | Per-monitor duration, size, opacity, position, theme |
| **System & Startup** | Run on boot, AFK auto-mute timeout, Help & About |

Settings save automatically 300 ms after a change; **Save Settings** writes
immediately. The title-bar X hides Settings/About instead of closing the app;
use tray **Exit** to quit.

## Configuration

The config file is:

```
%LOCALAPPDATA%\MicMute\data\mic_config.json
```

It uses the same schema and location as MicMute-RS-Tauri, so existing settings
carry over and the two builds can share the file (do not run both at the same
time). Old flat overlay/OSD configs are migrated automatically on first load.

## Tech stack

- **UI**: Rust + GPUI (`gpui-kit 0.11`, `gpui-component` widgets)
- **Windows integration**: `windows` crate, Core Audio COM
  (`IAudioEndpointVolume`, `IAudioMeterInformation`), low-level keyboard hook
  (`WH_KEYBOARD_LL`) plus `RegisterHotKey` backup, `tray-icon`
- **Audio playback**: `rodio`
- **No webview**: native GPUI windows only

## Environment variables (development)

| Variable | Values | Purpose |
|---|---|---|
| `MICMUTE_SHOW_SETTINGS` | `1` | Show Settings on startup |
| `MICMUTE_SELFTEST` | `1`, `overlay`, `ui` | Automated smoke tests (see below) |
| `MICMUTE_FORCE_THEME` | `light`, `dark` | Dev-only override of the Settings/About theme; useful for screenshots without changing Windows settings |
| `RUST_LOG` | e.g. `debug`, `micmute=debug` | Log filter |

Logs are written to `%TEMP%\micmute_debug.log` (truncated per run). If the file
cannot be opened, logging falls back to stderr.

### Self-tests

- `MICMUTE_SELFTEST=1` - two mute toggles (OSD), open Settings, exit
- `MICMUTE_SELFTEST=overlay` - toggle overlay and OSD off/on, exit
- `MICMUTE_SELFTEST=ui` - open Settings, toggle "Play Sound" off/on, open About, exit

## Credits & license

Based on [MicMute-RS-Tauri](https://github.com/madbeat14/MicMute-RS-Tauri) and
the original [MicMute](https://github.com/madbeat14/MicMute) by madbeat14.

MIT License. See [LICENSE](LICENSE).
