# Borderless

A Windows tray app that makes game windows borderless: strip the title bar and frame while keeping the window's footprint, force borderless fullscreen or centered sizes, and auto-apply per-game profiles. Any number of behaviours can each be bound to a hotkey.

Written in Rust with [Slint](https://slint.dev) (Fluent style). It's cross-compiled from WSL/Linux to Windows with [cargo-xwin](https://github.com/rust-cross/cargo-xwin).

See [docs/PLAN.md](docs/PLAN.md) for the design, storyboard and architecture. `docs/RemoveTitleBar.ahk` is the AutoHotkey script this app replaces.

## Building (from WSL/Linux)

One-time setup: `rustup`, `rustup target add x86_64-pc-windows-msvc`, `clang`/`lld`/`llvm` from your package manager, then `cargo install --locked cargo-xwin`.

```sh
cargo test -p borderless-core          # core logic, natively on Linux (fast)
scripts/win.sh test -p borderless-core # same plus real-Windows integration tests, run via WSL interop
scripts/win.sh build --release         # target/x86_64-pc-windows-msvc/release/borderless.exe
```

`scripts/win.sh` wraps `cargo xwin` for the Windows target, accepts the Microsoft CRT/SDK license (`XWIN_ACCEPT_LICENSE=1`) and runs test binaries on Windows instead of Wine.

## Status

Milestone 1 (parity with the AHK script) is done: a tray icon, Ctrl+Alt+F to toggle the active window, the watcher with give-up, move tracking, state that survives restarts, and restore on exit. Logs go to `%LOCALAPPDATA%\Borderless\logs`.
