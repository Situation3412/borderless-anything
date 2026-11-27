# Borderless

A Windows tray app that makes game windows borderless. It can:
- remove the title bar and frame while keeping the window's footprint;
- force borderless fullscreen;
- center a game at a fixed size or aspect ratio, with the rest of the screen blacked out;
- lock the cursor to the game;
- keep a window on top;
- move a window to the next monitor;
- apply per-game profiles automatically when a game starts.

Every behaviour can be bound to its own hotkey.

It's written in Rust with [Slint](https://slint.dev) (Fluent style) and cross-compiled from WSL/Linux to Windows with [cargo-xwin](https://github.com/rust-cross/cargo-xwin). The release build idles at about 6 MB of private memory with Settings closed. See [docs/PLAN.md](docs/PLAN.md) for the design, storyboard and architecture. `docs/RemoveTitleBar.ahk` is the AutoHotkey script it replaces.

## Using it

Run `borderless.exe`. It lives in the notification area:
- **Left-click** the tray icon to open Settings.
- **Right-click** it for the list of borderless windows (click one to restore it), Restore all, Pause and Exit.

Default hotkeys (all editable on the Hotkeys page):

| Hotkey | Action |
|---|---|
| Ctrl+Alt+F | Borderless, keeping the window's outline (press again to restore) |
| Ctrl+Alt+Shift+F | Borderless fullscreen |
| Ctrl+Alt+R | Restore all borderless windows |

The **Centered 16:9** preset (with black-out and cursor lock) has no hotkey by default. You can also bind these actions:
- toggle always on top;
- move to the next monitor;
- toggle cursor lock;
- save the active window as an app profile;
- pause.

**Forced fullscreen and centered sizes** work from a game's *windowed* mode. Exclusive fullscreen can't be changed from outside the game.

**Games that won't stay borderless:** some games put their title bar back every time it's removed (Guild Wars 2 and Diablo IV, for example). Borderless notices, puts the window back to normal and tells you. An app profile for that game stops applying automatically.

### Command line

A second launch passes its command to the running instance, which is handy for shortcuts, scripts or a Stream Deck:

```
borderless.exe --settings
borderless.exe --quit
borderless.exe --action <action> [--window <handle>]
```

`<action>` is one of:
- `preset:<name or id>`
- `restore-all`
- `topmost`
- `next-monitor`
- `cursor-lock`
- `save-profile`
- `pause`

Without `--window`, the action applies to the window in front. Errors go to the terminal when there is one, otherwise to a message box.

### Files

- `%APPDATA%\Borderless\settings.json`: presets, hotkeys, app profiles and options.
- `%LOCALAPPDATA%\Borderless\state.json`: windows that are currently borderless, so a restart or crash never strands them.
- `%LOCALAPPDATA%\Borderless\logs\`: daily logs, plus recordings made from *About → Troubleshoot*.

**Starting with Windows:** normally this uses the `HKCU\…\Run` registry key. With **Run as administrator** turned on, it uses a Task Scheduler logon task instead. That's created once, with one permission prompt, so there's no prompt at every sign-in.

## Layout

```
crates/core   Engine, settings, geometry, profiles, CLI/IPC commands, startup plan.
              Win32 sits behind a WindowApi trait, with an in-memory fake for tests.
crates/ui     Slint settings window and tray menu, plus the controller that maps
              settings to the UI and back. Built and tested headlessly on Linux.
crates/app    The Windows exe: engine thread (message loop + WinEvent hooks), hotkeys,
              tray, IPC, toasts, startup entries, elevation, icon/manifest.
```

## Building and testing (from WSL/Linux)

One-time setup:
1. Install `rustup`, then run `rustup target add x86_64-pc-windows-msvc`.
2. Install `clang`, `lld`, `llvm`, `libfontconfig-dev` and `pkg-config` from your package manager.
3. Run `cargo install --locked cargo-xwin cargo-mutants`.

```sh
cargo test                                # core + UI on Linux (unit + headless UI tests)
scripts/win.sh test --workspace           # everything on real Windows, incl. integration + e2e
scripts/win.sh build --release            # target/x86_64-pc-windows-msvc/release/borderless.exe

# Mutation testing (keep its temp builds off the /tmp RAM disk)
TMPDIR=~/.cache/mutants-tmp cargo mutants -p borderless-core --exclude 'crates/core/src/platform/**'
TMPDIR=~/.cache/mutants-tmp cargo mutants -p borderless-ui -j 3 -f crates/ui/src/rows.rs -f crates/ui/src/keys.rs -f crates/ui/src/messages.rs
```

`scripts/win.sh` wraps `cargo xwin` for the Windows target. It accepts the Microsoft CRT/SDK license (`XWIN_ACCEPT_LICENSE=1`) and runs test binaries directly on Windows through WSL interop instead of Wine.

What's tested:

- **Unit tests** run the core logic and UI mappings against a fake window API. The fake simulates multiple monitors, games that fight back, elevated windows, failed moves, vanishing windows and missing DWM.
- **Headless UI tests** drive the real settings window through Slint's testing backend: accessible labels, clicks, typing, and real key events for hotkey capture.
- **Win32 integration tests** run against real windows. They check styles, outlines, fullscreen, topmost, the curtain's z-order and cursor clipping.
- **End-to-end tests** launch an isolated `borderless.exe` and drive it through its command line. They cover actions, presets, restore on exit, crash recovery and profile auto-apply, and use their own data folder and instance name, with hotkeys, notifications and dialogs off.
- **Mutation testing** uses cargo-mutants. In core, every viable mutant is caught (326/326), and so is every mutant in the UI mapping modules.

The settings UI uses Slint under its royalty-free desktop license; the About page shows the required attribution.
