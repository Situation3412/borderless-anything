#!/usr/bin/env bash
# Run a cargo command against the Windows target from WSL, e.g.
#   scripts/win.sh build --release
#   scripts/win.sh test -p borderless-core
# Test binaries run directly on Windows through WSL interop (not Wine).
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
export XWIN_ACCEPT_LICENSE=1
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=env
cmd="$1"; shift
# Release builds: keep this machine's paths out of the exe.
if [[ " $* " == *" --release "* ]]; then
  repo="$(cd "$(dirname "$0")/.." && pwd)"
  cargo_home="${CARGO_HOME:-$HOME/.cargo}"
  export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$repo=/borderless"
fi
exec cargo xwin "$cmd" --target x86_64-pc-windows-msvc "$@"
