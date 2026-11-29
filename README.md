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
- **Portable or installed** - one executable, plus MSI and NSIS installers

## Installation

Download the latest build from the
[Releases](https://github.com/madbeat14/MicMute-RS-GPUI/releases) page, or build
it yourself (below). Windows 10/11 x64 is required.

| File | Description |
|---|---|
| `MicMuteRs-GPUI_<version>_x64-setup.exe` | **Recommended.** Per-user NSIS installer. No admin rights needed; installs to `%LOCALAPPDATA%\Programs\MicMuteRs GPUI` with a Start Menu shortcut and an Add/Remove Programs entry. Silent: `/S`, custom directory: `/D=<dir>`. |
| `MicMuteRs-GPUI_<version>_x64_en-US.msi` | Per-machine WiX MSI for managed deployments. Installs to `Program Files\MicMuteRs GPUI` and needs elevation. |
| `micmute-gpui.exe` | Portable single executable - run it from anywhere, no installer. |
| `MicMuteRs.sha256` | SHA-256 checksums of the files above. |

Both installers keep their files, shortcuts and uninstall entries separate from
the Tauri `MicMuteRs` package, so the two builds can be installed side by side.
User settings stay in `%LOCALAPPDATA%\MicMute` and are not removed on uninstall.

### Build from source

Requires stable Rust and the MSVC toolchain (Visual Studio Build Tools with the
Windows SDK).

```powershell
git clone https://github.com/madbeat14/MicMute-RS-GPUI.git
cd MicMute-RS-GPUI
cargo build --release
```

The executable is `target/release/micmute-gpui.exe`.

### Build installers

The MSI (WiX 3.14) and the NSIS setup are built from the release executable; the
version is read from `Cargo.toml`.

```powershell
cargo build --release
.\installer\build-installers.ps1            # both installers
.\installer\build-installers.ps1 -SkipMsi   # NSIS setup only
.\installer\build-installers.ps1 -SkipNsis  # MSI only
```

Output:

```
target\release\bundle\msi\MicMuteRs-GPUI_<version>_x64_en-US.msi
target\release\bundle\nsis\MicMuteRs-GPUI_<version>_x64-setup.exe
```

Toolchain lookup order (nothing is installed automatically):

- **WiX 3.14** - `$env:WIX` (with or without a `bin` subdirectory),
  `candle.exe` on `PATH`, `%LOCALAPPDATA%\tauri\WixTools314`
- **NSIS 3** - `$env:NSIS_DIR`, `makensis.exe` on `PATH`,
  `%ProgramFiles(x86)%\NSIS`, `%ProgramFiles%\NSIS`,
  `%LOCALAPPDATA%\tauri\NSIS`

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
