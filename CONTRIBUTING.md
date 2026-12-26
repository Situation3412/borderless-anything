# Contributing

Thanks for helping. Bug reports, ideas and pull requests are all welcome.

## Reporting a problem

[Open an issue](https://github.com/Situation3412/borderless-anything/issues) with:
- the game or program, and what you expected to happen;
- your Windows version and the Borderless version (on the About page);
- a recording from *About → Troubleshoot*, if a window misbehaves.

Recordings and logs contain program names and window titles. Check them before attaching.

If you find a security problem, please don't open a public issue. Use *Security → Report a vulnerability* on GitHub instead.

## Suggesting a change

For anything bigger than a small fix, open an issue first so we can agree on the approach. Two limits are fixed:
- Nothing may be injected into a game or hook into its process. Anti-cheat software would ban people for it.
- Borderless stays small and local: no accounts, no telemetry.

## Building

### On Windows

Install [Rust](https://rustup.rs) with the Visual Studio C++ build tools, then:

```sh
cargo build --release -p borderless
cargo test --workspace
```

### From WSL or Linux

1. Install `clang`, `lld`, `llvm`, `libfontconfig-dev` and `pkg-config`.
2. Run `rustup target add x86_64-pc-windows-msvc`.
3. Run `cargo install --locked cargo-xwin`.

```sh
cargo test                                     # core and UI, on Linux
scripts/win.sh test --workspace                # everything, on real Windows (WSL only)
scripts/win.sh build --release -p borderless   # target/x86_64-pc-windows-msvc/release/borderless.exe
```

`scripts/win.sh` downloads Microsoft's CRT and SDK and accepts their license for you.

The Windows tests briefly open real windows and lock the cursor. They use their own settings folder, so they don't touch an installed copy.

## Making a change

- Read [docs/DESIGN.md](docs/DESIGN.md) for the structure. Logic goes in `crates/core`, where it can be tested without Windows.
- Add a test for every fix and feature. It should fail without your change.
- Before opening a pull request, run:

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
```

CI repeats these and runs the Windows tests.

- Keep pull requests to one topic, and say what you tested by hand. Include a screenshot for UI changes, in light and dark mode if colors changed. (`BORDERLESS_LIGHT=1` forces light mode.)

By contributing, you agree that your work is released under the [MIT license](LICENSE).

### What the tests cover

- **Unit tests** run the logic against a fake window API with several monitors, games that fight back, administrator windows and more.
- **Headless UI tests** drive the real settings window through accessible labels, clicks and key presses.
- **Integration tests** check styles, positions, stacking order and cursor clipping on real windows.
- **End-to-end tests** launch an isolated `borderless.exe` and drive it through its command line.
- **Mutation tests** change the code and check that some test notices. For changes in `core` or the UI mapping modules, please run:

```sh
cargo install --locked cargo-mutants
git diff main > /tmp/change.diff
cargo mutants -p borderless-core --exclude 'crates/core/src/platform/**' --in-diff /tmp/change.diff
cargo mutants -p borderless-ui -f crates/ui/src/rows.rs -f crates/ui/src/keys.rs -f crates/ui/src/messages.rs --in-diff /tmp/change.diff
```

## Releasing (maintainers)

1. Set the version in `Cargo.toml` and `crates/app/res/borderless.rc`, and commit.
2. Push a tag such as `v0.2.0`. The Release workflow builds the installer, zip and checksums into a **draft** release.
3. Try the draft's files, then publish it.

Only release files built by that workflow. It scans them with Microsoft Defender and stops if anything is flagged. If that happens, report the file to [Microsoft](https://www.microsoft.com/en-us/wdsi/filesubmission) as a false positive. Don't obfuscate or rearrange code to dodge a detection.
