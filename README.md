# Borderless

A Windows tray app that makes game windows borderless: strip the title bar and frame while keeping the window's footprint, force borderless fullscreen or centered sizes, and auto-apply per-game profiles. Any number of behaviours can each be bound to a hotkey.

Written in Rust with [Slint](https://slint.dev) (Fluent style). It's cross-compiled from WSL/Linux to Windows with [cargo-xwin](https://github.com/rust-cross/cargo-xwin).

See [docs/PLAN.md](docs/PLAN.md) for the design, storyboard and architecture. `docs/RemoveTitleBar.ahk` is the AutoHotkey script this app replaces.

## Building

```sh
rustup target add x86_64-pc-windows-msvc
cargo install --locked cargo-xwin            # needs clang, lld, llvm
XWIN_ACCEPT_LICENSE=1 cargo xwin build --release --target x86_64-pc-windows-msvc
```

Core logic tests run natively: `cargo test -p borderless-core`.
