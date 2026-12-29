#!/usr/bin/env sh
set -eu

FROM_SOURCE=0
for arg in "$@"; do
  case "$arg" in
    --from-source)
      FROM_SOURCE=1
      ;;
    -h|--help)
      echo "Usage: $0 [--from-source]"
      echo "  Downloads a prebuilt sacredwaves release binary when available, or builds from source."
      exit 0
      ;;
    *)
      echo "error: unknown option '$arg' (supported: --from-source, --help)" >&2
      exit 1
      ;;
  esac
done

if [ -f "$HOME/.cargo/env" ]; then
  # shellcheck source=/dev/null
  . "$HOME/.cargo/env"
fi
if [ -n "${CARGO_HOME:-}" ] && [ -f "$CARGO_HOME/env" ] && [ "$CARGO_HOME/env" != "$HOME/.cargo/env" ]; then
  # shellcheck source=/dev/null
  . "$CARGO_HOME/env"
fi

CARGO_BIN="${CARGO_HOME:-$HOME/.cargo}/bin"
if [ -n "${SACREDWAVES_INSTALL_DIR:-}" ]; then
  INSTALL_DIR="$SACREDWAVES_INSTALL_DIR"
else
  case ":${PATH:-}:" in
    *":$CARGO_BIN:"*) INSTALL_DIR="$CARGO_BIN" ;;
    *) INSTALL_DIR="$HOME/.local/bin" ;;
  esac
fi

PERSISTED_PROFILE=""
PERSISTED_ADDED=0

persist_local_bin_path() {
  PERSISTED_PROFILE=""
  PERSISTED_ADDED=0
  if [ -z "${HOME:-}" ]; then
    return 0
  fi

  profile_target=""
  case "${SHELL:-}" in
    */zsh|zsh)
      if [ -f "$HOME/.zshrc" ]; then
        profile_target="$HOME/.zshrc"
      elif [ -f "$HOME/.zprofile" ]; then
        profile_target="$HOME/.zprofile"
      else
        profile_target="$HOME/.zshrc"
      fi
      ;;
    */bash|bash)
      if [ -f "$HOME/.bashrc" ]; then
        profile_target="$HOME/.bashrc"
      elif [ -f "$HOME/.bash_profile" ]; then
        profile_target="$HOME/.bash_profile"
      elif [ -f "$HOME/.profile" ]; then
        profile_target="$HOME/.profile"
      fi
      ;;
    *)
      if [ -f "$HOME/.zshrc" ]; then
        profile_target="$HOME/.zshrc"
      elif [ -f "$HOME/.profile" ]; then
        profile_target="$HOME/.profile"
      elif [ -f "$HOME/.bashrc" ]; then
        profile_target="$HOME/.bashrc"
      fi
      ;;
  esac

  if [ -n "$profile_target" ]; then
    if [ ! -f "$profile_target" ] || ! grep -qsF '$HOME/.local/bin' "$profile_target"; then
      printf '\nexport PATH="$HOME/.local/bin:$PATH"\n' >> "$profile_target"
      PERSISTED_ADDED=1
    fi
    PERSISTED_PROFILE="$profile_target"
  fi
}

print_next_steps() {
  installed_dir="$1"
  PERSISTED_PROFILE=""
  PERSISTED_ADDED=0
  case ":${PATH:-}:" in
    *":$installed_dir:"*) ;;
    *)
      if [ -n "${HOME:-}" ] && [ "$installed_dir" = "$HOME/.local/bin" ]; then
        persist_local_bin_path
      fi
      if [ -n "$PERSISTED_PROFILE" ]; then
        if [ "$PERSISTED_ADDED" -eq 1 ]; then
          echo "note: added $installed_dir to $PERSISTED_PROFILE (run 'export PATH=\"$installed_dir:\$PATH\"' for this current terminal)"
        else
          echo "note: $PERSISTED_PROFILE already includes $installed_dir (run 'export PATH=\"$installed_dir:\$PATH\"' for this current terminal)"
        fi
      else
        echo "note: add $installed_dir to PATH if 'sacredwaves' is not found:"
        echo "  export PATH=\"$installed_dir:\$PATH\""
        echo "To persist across terminal sessions:"
        echo "  echo 'export PATH=\"$installed_dir:\$PATH\"' >> ~/.zshrc  # or ~/.bashrc"
      fi
      ;;
  esac
  echo "Installed sacredwaves. Try:"
  echo "  sacredwaves sculpt demo:corner1 --preset lofi_cassette -o lofi.wav"
  echo "  sacredwaves serve --open"
}

try_prebuilt() {
  OS="$(uname -s 2>/dev/null || echo unknown)"
  ARCH="$(uname -m 2>/dev/null || echo unknown)"
  TARGET=""
  case "$OS:$ARCH" in
    Linux:x86_64|Linux:amd64) TARGET="x86_64-unknown-linux-gnu" ;;
    Darwin:x86_64) TARGET="x86_64-apple-darwin" ;;
    Darwin:arm64|Darwin:aarch64) TARGET="aarch64-apple-darwin" ;;
  esac

  if [ -z "$TARGET" ]; then
    return 1
  fi

  RELEASE_BASE="${SACREDWAVES_RELEASE_BASE_URL:-https://github.com/clintburgos/sacredwaves2/releases/latest/download}"
  ARCHIVE_URL="$RELEASE_BASE/sacredwaves-$TARGET.tar.gz"
  TMP_DIR="$(mktemp -d 2>/dev/null || mktemp -d -t sacredwaves)"
  trap 'rm -rf "$TMP_DIR"' EXIT INT TERM

  DOWNLOADED=0
  if command -v curl >/dev/null 2>&1; then
    if curl -fsSL "$ARCHIVE_URL" -o "$TMP_DIR/sacredwaves.tar.gz" 2>/dev/null; then
      DOWNLOADED=1
    fi
  elif command -v wget >/dev/null 2>&1; then
    if wget -qO "$TMP_DIR/sacredwaves.tar.gz" "$ARCHIVE_URL" 2>/dev/null; then
      DOWNLOADED=1
    fi
  else
    rm -rf "$TMP_DIR"
    trap - EXIT INT TERM
    return 1
  fi

  if [ "$DOWNLOADED" -ne 1 ]; then
    rm -rf "$TMP_DIR"
    trap - EXIT INT TERM
    return 1
  fi

  if ! tar -xzf "$TMP_DIR/sacredwaves.tar.gz" -C "$TMP_DIR" 2>/dev/null || [ ! -f "$TMP_DIR/sacredwaves" ]; then
    rm -rf "$TMP_DIR"
    trap - EXIT INT TERM
    return 1
  fi

  mkdir -p "$INSTALL_DIR"
  cp "$TMP_DIR/sacredwaves" "$INSTALL_DIR/sacredwaves"
  chmod +x "$INSTALL_DIR/sacredwaves"
  rm -rf "$TMP_DIR"
  trap - EXIT INT TERM

  echo "Installed prebuilt sacredwaves ($TARGET) to $INSTALL_DIR/sacredwaves"
  print_next_steps "$INSTALL_DIR"
  return 0
}

if [ "$FROM_SOURCE" -eq 0 ]; then
  if try_prebuilt; then
    exit 0
  fi
  echo "note: prebuilt binary unavailable; falling back to building from source." >&2
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: 'cargo' not found on PATH." >&2
  echo "Install Rust (1.85+) via rustup:" >&2
  echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
  exit 1
fi

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
REPO_ROOT="$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)"
CLI_MANIFEST="$REPO_ROOT/crates/sacredwaves_cli/Cargo.toml"

if [ ! -f "$CLI_MANIFEST" ]; then
  echo "note: no local repository checkout at $REPO_ROOT; installing from GitHub via Cargo..."
  echo "Note: the first release build compiles dependencies and typically takes ~45-60s."
  cargo install --git https://github.com/clintburgos/sacredwaves2 sacredwaves_cli
else
  echo "Building and installing sacredwaves CLI from $REPO_ROOT..."
  echo "Note: the first release build compiles dependencies and typically takes ~45-60s."
  cargo install --path "$REPO_ROOT/crates/sacredwaves_cli"
fi

print_next_steps "$CARGO_BIN"
