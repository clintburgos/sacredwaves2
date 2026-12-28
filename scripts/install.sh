#!/usr/bin/env sh
set -eu

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: 'cargo' not found on PATH." >&2
  echo "Install Rust (1.75+) via rustup:" >&2
  echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
  exit 1
fi

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
REPO_ROOT="$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)"
CLI_MANIFEST="$REPO_ROOT/crates/sacredwaves_cli/Cargo.toml"

if [ ! -f "$CLI_MANIFEST" ]; then
  echo "error: expected CLI crate manifest at $CLI_MANIFEST" >&2
  exit 1
fi

echo "Building and installing sacredwaves CLI from $REPO_ROOT..."
echo "Note: the first release build compiles dependencies and typically takes ~45-60s."
cargo install --path "$REPO_ROOT/crates/sacredwaves_cli"

CARGO_BIN="${CARGO_HOME:-$HOME/.cargo}/bin"
case ":${PATH:-}:" in
  *":$CARGO_BIN:"*) ;;
  *)
    echo "note: add Cargo's bin directory to PATH if 'sacredwaves' is not found:"
    echo "  export PATH=\"$CARGO_BIN:\$PATH\""
    ;;
esac

echo "Installed sacredwaves. Try:"
echo "  sacredwaves sculpt demo:corner1 --preset lofi_cassette -o lofi.wav"
echo "  sacredwaves serve --open"
