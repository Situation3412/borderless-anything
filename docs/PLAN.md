# Borderless: Rust + Slint tray app replacing RemoveTitleBar.ahk

## Context
`RemoveTitleBar.ahk` (AutoHotkey v2) toggles the active window borderless on Ctrl+Alt+F while keeping its visible footprint. It also watches the window, gives up on games that fight back, tracks moves, keeps state across reloads, and restores windows on exit. Guild Wars 2 and Diablo IV were proven unfixable from outside and are out of scope. The user wants a real Windows app instead: it starts at login, has a settings UI, lets any number of behaviours each be bound to a hotkey, adds forced fullscreen and centered sizes, and supports per-app profiles that apply automatically when a game launches.

Decisions:
- **Stack:** Rust with Slint, using its Fluent style. The user is a C# developer exploring Rust, so comments should use C# analogies where the idioms differ.
- **Build:** done entirely in WSL with `cargo-xwin`, targeting `x86_64-pc-windows-msvc`. Windows test binaries run through WSL interop.
- **Scope:**
  - core;
  - presets bound to hotkeys;
  - fill monitor, fill work area, and centered size or aspect ratio;
  - black out the rest of the screen;
  - lock the cursor;
  - always on top;
  - move to next monitor;
  - per-app profiles;
  - startup in normal and administrator modes.
- **Not a service:** services run in Session 0 and can't see desktop windows or register hotkeys, so this is a tray app.
- **Limitation (state it in the UI help):** forced fullscreen only works from a game's **windowed** mode. Exclusive fullscreen takes over the display and can't be converted from outside.

## Research findings that shape the design
- **Fluent style:** Slint 1.16 makes Fluent the default style everywhere and calls it its most polished. The style is chosen at compile time (`SLINT_STYLE`) and follows light/dark mode.
- **Tray icon:** Slint's `SystemTrayIcon` is declared in `.slint`, with a `Menu`/`MenuItem` context menu and a `clicked()` callback, and it's usable from Rust. When I checked, it was only documented for the *next* release, so confirm it exists at setup. The fallback is the `tray-icon` crate on the main thread, forwarding events via `slint::invoke_from_event_loop`.
- **Tray-only operation:** `slint::run_event_loop_until_quit()` keeps the app running with no window open.
- **Mica:** there's no first-party support. It's possible with `window-vibrancy` on the raw window handle (see `slint-ui-templates`). This is a stretch goal; otherwise use a solid Fluent background.
- **Microsoft's settings guidance:**
  - one scrollable column, at most about 1000–1100 px wide;
  - BodyStrong section headers;
  - one card per setting;
  - left navigation;
  - changes apply live, with no Save button.
- **Microsoft's notification-area guidance:** notify only about things the user would act on, never redundantly, and without sound.
- **Hotkeys:** `global-hotkey` wraps RegisterHotKey and needs a message loop on the thread that registers. Slint's loop provides one.

## Behaviour model
- **Preset:** a named bundle with these fields:
  - **Size mode**, one of:
    - KeepOutline (the current behaviour);
    - KeepGameSize (resolution unchanged);
    - FillMonitor (forced borderless fullscreen);
    - FillWorkArea (taskbar stays visible);
    - Centered, given either W×H or an aspect ratio fitted to the monitor, optionally within the work area;
    - SavedRect.
  - **Appearance:** corners (Match Windows / Rounded / Small / Square) and border (Match Windows / Hidden / Custom color). Fill modes default to square corners so the screen edges stay clean.
  - **Other fields:** strip leftover edge styles; always on top; lock the cursor; black out the rest of the monitor (with a color, default black).
- **Actions:** each can be bound to any number of hotkeys:
  - TogglePreset(id);
  - RestoreAll;
  - ToggleAlwaysOnTop;
  - NextMonitor;
  - ToggleCursorLock;
  - SaveActiveAsProfile;
  - Pause.
- **Toggle rules:**
  - A preset hotkey on a normal window applies that preset.
  - The same preset's hotkey again restores the window.
  - A different preset's hotkey switches the window to that preset, keeping the original saved state.
  - NextMonitor re-applies the window's preset on the next monitor (KeepOutline/KeepGameSize keep their position relative to the monitor, scaled). If the window isn't borderless, it just moves to the next monitor.
- **Shipped defaults** (user can edit):
  - "Borderless": KeepOutline, Ctrl+Alt+F.
  - "Borderless fullscreen": FillMonitor, square corners, Ctrl+Alt+Shift+F.
  - "Centered 16:9": aspect 16:9, black out, lock cursor, no hotkey by default.
  - Restore all: Ctrl+Alt+R.
- **Profiles:** match on exe name, optionally also window class or a title fragment. Each profile has a preset, an auto-apply switch, a delay after launch (default 2 s), and a "won't stay borderless" flag. The flag is set automatically when a game hits give-up, and the user can clear it with Try again.

## Storyboard

**Tray.** Left-click opens Settings. Right-click menu:
```
 Borderless                      (header, disabled)
 ─────────────────────────────
 Borderless windows ▸   Diablo IV — Borderless fullscreen   (click = restore)
                        Hades II  — Centered 16:9
 Restore all                     (disabled when none)
 Pause                  ✓ when paused: watcher, auto-apply, cursor lock off
 ─────────────────────────────
 Settings…
 Exit                            (restores windows if that option is on)
```
Tooltip: "Borderless — 2 windows" or "Borderless — paused".

**First run.** Settings opens once with a banner: `ⓘ Borderless runs in the tray. Press Ctrl+Alt+F in any window to toggle it.  [Got it]`

**Settings window.** Left navigation; changes apply live.
```
┌──────────────┬───────────────────────────────────────────────┐
│ ⚙ General    │ General                                       │
│ ▣ Presets    │ Startup                                       │
│ ⌨ Hotkeys    │ ┌───────────────────────────────────────────┐ │
│ ↻ Behavior   │ │ Start with Windows                   [●○] │ │
│ ▤ Apps       │ ├───────────────────────────────────────────┤ │
│              │ │ Run as administrator 🛡              [○●] │ │
│              │ │ Needed for games that run as admin. Asks  │ │
│              │ │ for permission once, not at every login.  │ │
│              │ └───────────────────────────────────────────┘ │
│              │ While running                                 │
│              │ ┌───────────────────────────────────────────┐ │
│              │ │ Show notifications                   [●○] │ │
│ ⓘ About      │ │ Restore windows when Borderless exits[●○] │ │
└──────────────┴───────────────────────────────────────────────┘
```

**Presets page.** List of expanders, plus `[ + New preset ]`. Each one shows its hotkey(s) for reference.
```
 ▾ Centered 16:9                                   (no hotkey) [⋯]
   Size        [ Centered ▾ ]   ( ) 2560 × 1440   (●) Aspect [16]:[9]
               ☐ Stay within the work area (keep the taskbar visible)
               [ preview: monitor outline with the game rectangle drawn ]
   Corners     [ Match Windows ▾ ]     Border  [ Match Windows ▾ ]
   Black out the rest of the screen        [●○]   Color ■ #000000
   Lock the cursor to the window           [●○]
   Always on top                           [○●]
   Remove leftover edges                   [●○]
   ⓘ Fullscreen and centered sizes need the game set to Windowed mode.
 ▸ Borderless                                       Ctrl+Alt+F
 ▸ Borderless fullscreen                            Ctrl+Alt+Shift+F
```
`[⋯]` opens Rename, Duplicate and Delete. Deleting a preset that's in use asks first and lists which hotkeys and profiles use it.

**Hotkeys page.** One row per binding, plus `[ + Add hotkey ]`. The key-capture field works like this: click it, press the combination; Esc cancels and ⌫ clears.
```
 [ Ctrl + Alt + F       ]  →  [ Preset: Borderless ▾          ]  🗑
 [ Ctrl + Alt + Shift+F ]  →  [ Preset: Borderless fullscreen ▾]  🗑
 [ Ctrl + Alt + R       ]  →  [ Restore all ▾                 ]  🗑
 [ Ctrl + Alt + T       ]  →  [ Toggle always on top ▾        ]  🗑
 [ Ctrl + Alt + M       ]  →  [ Move to next monitor ▾        ]  🗑
 ⚠ Ctrl+Alt+T is already used by another app
```

**Behavior page:**
```
 ▾ Keep title bars off                                         [●○]
     Check every            [ 100 ms ▾ ]
     Give up after          [ 3 ] returns within [ 3 ] seconds
 Ignore maximized windows                                      [●○]
 Excluded apps              [ + Add ]   explorer.exe ✕   obs64.exe ✕
```

**Apps page (profiles):**
```
 [ + Add app ▾ ]  → choose from open windows… | browse for .exe…
 ┌─────────────────────────────────────────────────────────────┐
 │ 🎮 Hades II        hades2.exe         Centered 16:9   ▾     │
 │   Make borderless automatically                       [●○]  │
 │   Preset                         [ Centered 16:9 ▾ ]        │
 │   Wait after launch              [ 2 s ▾ ]                  │
 │   ▸ Matching (window class / title contains)                │
 │   [ Remove ]                                                │
 ├─────────────────────────────────────────────────────────────┤
 │ 🎮 Guild Wars 2    Gw2-64.exe   ⚠ Won't stay borderless  ▸ │
 │   This game puts its title bar back every time. [Try again] │
 └─────────────────────────────────────────────────────────────┘
```
For a profile using a SavedRect preset, a "Use this window's current spot" button captures the position.

**About page:**
- Version and "Built with Slint" attribution (required by Slint's royalty-free license).
- Buttons to open the settings and logs folders.
- **Troubleshoot:** "Record what a game does to its window (10 s)". This is the BorderlessDiag logger built in.

**Toasts.** Shown only for things the user can act on; success is silent.
- `Couldn't change Elden Ring — it runs as administrator.  [Turn on "Run as administrator"]`
- `Guild Wars 2 won't stay borderless, so it was restored.  [Don't try again]`
- `Saved Hades II as an app profile.  [Edit]`

## Architecture

### Workspace
The repo lives in WSL at `~/projects/borderless`. The release exe goes to `%LOCALAPPDATA%\Programs\Borderless\`.
```
Cargo.toml                 workspace
crates/core/               lib; logic builds on Linux for fast tests
  platform/mod.rs          trait WindowApi: styles, rects, visible bounds, DWM attrs, topmost,
                           monitors (bounds/work area), process name, is_window, min/max,
                           foreground, clip cursor
  platform/win32.rs        #[cfg(windows)] real impl over the `windows` crate
  platform/fake.rs         in-memory fake (multi-monitor, "fighting" windows) for unit tests
  geometry.rs              size-mode resolution: KeepOutline/KeepGameSize/Fill*/Centered/SavedRect,
                           aspect fitting, next-monitor mapping
  styler.rs                apply(preset) / restore / switch preset, appearance attributes
  session.rs               per-window record: original rect + styles + topmost, preset id,
                           footprint, reapply log, curtain handle
  extras.rs                always-on-top, cursor lock (re-clip on foreground), black-out curtain
  engine.rs                owns sessions; handles Commands; tick() = watcher + give-up + track_move
                           + re-assert topmost/cursor clip; foreground hook drives curtain/cursor
  presets.rs / actions.rs  models, defaults, toggle/switch rules
  profiles.rs              matching + auto-apply decision
  settings.rs              serde model (presets, bindings, profiles, behavior), schema version + migration
  store.rs                 JSON load/save, atomic write, debounce
  startup.rs               #[cfg(windows)] Run key | Task Scheduler logon task (ITaskService COM, RunLevel Highest)
  elevation.rs             #[cfg(windows)] is_elevated, relaunch with "runas"
  diag.rs                  window-change recorder (Troubleshoot)
crates/app/                bin (windows_subsystem = "windows")
  ui/*.slint               AppWindow (nav + pages), Tray, HotkeyBox, Card/Expander, MonitorPreview
  main.rs                  single instance, logging, threads, event loop
  bridge.rs                Settings <-> Slint models; live apply
  hotkeys.rs               global-hotkey: binding table -> Action; re-register on change
  notify.rs                toasts via the `windows` crate (fallback: balloon)
  build.rs                 slint-build + embed-resource (icon, manifest: PerMonitorV2, asInvoker)
```

### Threads and data flow
```
 Main thread (Slint event loop = Win32 message pump)
   UI, tray, global hotkeys
   hotkey → GetForegroundWindow() → Command::Run(action, hwnd)
        │  crossbeam channel: Command                ▲ slint::invoke_from_event_loop(Event)
        ▼                                            │
 Engine thread (own message loop)
   All Win32 calls on game windows (cross-process SetWindowPos can block
   on a hung game, so these never run on the UI thread)
   Curtain windows (black-out) are created here: WS_POPUP, WS_EX_TOOLWINDOW|NOACTIVATE,
   z-ordered directly beneath the game, cover its monitor, shown only while it's foreground
   SetWinEventHook(EVENT_OBJECT_SHOW) → profile auto-apply
   SetWinEventHook(EVENT_SYSTEM_FOREGROUND) → curtain show/hide, ClipCursor on/off
   SetTimer(interval) → engine.tick()
```
- **`Command`:** Run(Action, hwnd), Restore(hwnd), ApplySettings(Arc<Settings>), SetPaused, StartDiag, Shutdown.
- **`Event`:** SessionsChanged(Vec<SessionSummary>), Notify(kind), ProfileMarkedFighting(id), SettingsError.
- **Cursor lock:** clips to the game area while the game is in the foreground and is released otherwise. It's also released when the app is paused, the window is restored, the app exits, or the game crashes, so the mouse is never left trapped.
- **Always on top:** remember the original WS_EX_TOPMOST state and put it back on restore. If the game drops topmost, it's re-asserted on tick.
- **Persistence:**
  - `%APPDATA%\Borderless\settings.json` holds presets, bindings, profiles and behaviour.
  - `%LOCALAPPDATA%\Borderless\state.json` holds live sessions, so they survive a crash or update. An exe-name check guards against a reused window handle.
  - Logs go to `%LOCALAPPDATA%\Borderless\logs` (`tracing` with a rolling file).
- **Exit:** restore all windows if the option is on, otherwise keep state. Always release the cursor clip and destroy curtains. Tray Exit sends Shutdown and joins the engine thread.
- **Single instance:** a named mutex. A second launch signals the first one to open Settings.
- **Run as administrator:**
  - Enabling it relaunches the app elevated once with `--install-task`, showing a single UAC prompt; that process creates the logon task and exits.
  - If the setting is on but the app is running unelevated, General shows a "Restart as administrator" button.

### Ported from RemoveTitleBar.ahk (behaviour kept)
| AHK | Rust |
|---|---|
| `MakeBorderless`, `ApplyBorderless`, `RestoreWindow`, `RefreshFrame`, `GetVisibleBounds` | `styler.rs` + `geometry.rs` (KeepOutline) |
| `WatchBorderless`, give-up (3 times in 3 s → restore + notify), `TrackMove` | `engine.rs` tick |
| state file + `PruneClosedWindows` | `store.rs` / `engine.rs` |
| `RestoreAllOnExit` | app shutdown |

The toggle is keyed on "did we change it", not on the window's current style. Windows without a caption are skipped. If a change fails, roll it back and show the administrator hint.

### Key crates
`slint`, `windows`, `global-hotkey`, `tray-icon` (only if Slint's tray isn't available), `crossbeam-channel`, `serde`/`serde_json`, `directories`, `tracing`/`tracing-appender`, `embed-resource`, `slint-build`, `window-vibrancy` (stretch).

## Setup (each install needs the user's OK)
- Install `rustup` in WSL and add the target with `rustup target add x86_64-pc-windows-msvc`.
- Install `cargo-xwin`; it needs `clang` and `lld` from apt, and you'll accept Microsoft's CRT/SDK license.
- `git init` in `~/projects/borderless`.

## Milestones
1. Toolchain, workspace, the core port behind `WindowApi` with fake-based tests, and a tray-only app with a hard-coded Ctrl+Alt+F (parity with the AHK script).
2. Presets, actions and the geometry modes (fill, centered, next monitor), the settings model and store, and the Slint settings window (General / Presets / Hotkeys / Behavior) with live apply and hotkey rebinding.
3. Extras: always on top, cursor lock, black-out curtain.
4. Startup and elevation.
5. The Apps page: profiles, auto-apply, flagging games that fight back, toasts.
6. About and the Troubleshoot recorder, polish (Mica stretch, icons, first-run banner), and the release build copied to `%LOCALAPPDATA%\Programs\Borderless`.

## Verification
- **`cargo test -p core`** (native Linux, fast):
  - geometry for every size mode, including 16:9 on 5120×1440 → 2560×1440 at x=1280, the work-area variant, and next-monitor mapping;
  - toggle and switch rules between presets;
  - the give-up sliding window and track_move;
  - profile matching;
  - settings migration and round-trip;
  - a fake fighting window → restore + ProfileMarkedFighting;
  - cursor lock released on every exit path.
- **`cargo xwin test --target x86_64-pc-windows-msvc`** (runs on Windows via interop): integration tests that spawn a throwaway captioned window and apply each size mode, check topmost on and off, check the curtain sits beneath the window, and confirm restore puts back the exact styles and rect.
- **Manual, on the user's machine:**
  - presets on a game that works;
  - forced fullscreen from windowed mode;
  - centered 16:9 with black-out and cursor lock on the ultrawide, then alt-tab (curtain hides, cursor freed);
  - next monitor;
  - FancyZones move, then restore;
  - tray exit restores everything;
  - GW2 give-up toast, and the profile gets flagged;
  - startup in both modes;
  - elevated mode on an app running as administrator;
  - profile auto-apply on game launch;
  - light/dark theme;
  - idle memory with Settings closed.
- **After parity:** retire RemoveTitleBar.ahk. The default hotkey is shared, so don't run both.
