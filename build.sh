#!/bin/bash
# One-command build on your Mac. Run from this folder:  bash build.sh
# Everything is also written to build.log, so a failed build can be shared.

cd "$(dirname "$0")" || exit 1
LOG="$PWD/build.log"
: > "$LOG"
exec > >(tee -a "$LOG") 2>&1

STEP="starting"
fail() {
  echo
  echo "BUILD FAILED during: $STEP"
  echo "The full output is in: $LOG"
  exit 1
}
step() { STEP="$1"; echo; echo "==> $1"; }

step "Checking Apple command line tools"
if ! xcode-select -p >/dev/null 2>&1; then
  echo "Apple's command line tools are missing. A window will ask to install them."
  echo "When that finishes, run 'bash build.sh' again."
  xcode-select --install
  exit 1
fi
echo "OK: $(xcode-select -p)"

step "Checking Rust"
if [ -f "$HOME/.cargo/env" ]; then
  . "$HOME/.cargo/env"
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust not found, installing it with rustup..."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y || fail
  . "$HOME/.cargo/env" || fail
fi
if command -v rustup >/dev/null 2>&1; then
  rustup update stable || echo "(rustup update failed, trying with the installed version)"
fi
echo "Using $(rustc --version) from $(command -v rustc)"

# This project needs Rust 1.82 or newer.
RV=$(rustc --version | awk '{print $2}')
MAJOR=${RV%%.*}; REST=${RV#*.}; MINOR=${REST%%.*}
if [ "$MAJOR" -lt 1 ] || { [ "$MAJOR" -eq 1 ] && [ "$MINOR" -lt 82 ]; }; then
  echo "Rust $RV is too old (need 1.82+)."
  echo "If Rust came from Homebrew, run: brew upgrade rust"
  echo "Or install rustup: https://rustup.rs and run this script again."
  STEP="checking Rust version"; fail
fi

step "Checking the Tauri build tool"
if ! cargo tauri --version >/dev/null 2>&1; then
  echo "Installing tauri-cli (takes a few minutes the first time)..."
  cargo install tauri-cli --version "^2" --locked || fail
fi
cargo tauri --version

step "Making the app icon"
cargo tauri icon src-tauri/icons/icon.png || fail

step "Building Plugin Manager (10 to 20 minutes the first time)"
cargo tauri build || fail

APP="target/release/bundle/macos/Plugin Manager.app"
[ -d "$APP" ] || { STEP="finding the built app"; fail; }

step "Copying to /Applications"
rm -rf "/Applications/Plugin Manager.app"
ditto "$APP" "/Applications/Plugin Manager.app" || fail
# Each build is a new app as far as macOS privacy is concerned. Clear any old
# removable-drive decision so this build asks again instead of being refused.
tccutil reset SystemPolicyRemovableVolumes local.pluginmanager.app >/dev/null 2>&1 || true

echo
echo "Done. Opening Plugin Manager."
echo "If macOS asks to let Plugin Manager access files on a removable volume, click Allow."
open "/Applications/Plugin Manager.app"
