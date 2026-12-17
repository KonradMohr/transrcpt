#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
DATA_DIR="$DATA_HOME/transcrpt"
DATA_SPECS_DIR="$DATA_DIR/specs"
USER_CONFIG_DIR="$CONFIG_HOME/transcrpt"
CARGO_BIN_DIR="${CARGO_HOME:-$HOME/.cargo}/bin"

UNINSTALL=0
PURGE=0
NO_EDITOR=0
NO_STUDIO=0

for arg in "$@"; do
  case "$arg" in
    --uninstall) UNINSTALL=1 ;;
    --purge) UNINSTALL=1; PURGE=1 ;;
    --no-editor) NO_EDITOR=1 ;;
    --no-studio) NO_STUDIO=1 ;;
    -h|--help)
      cat <<EOF
Usage: ./install.sh [options]

Options:
  --no-editor   Skip packaging/installing the VS Code / VSCodium extension
  --no-studio   Skip building/installing Transcrpt Studio desktop app
  --uninstall   Remove transcrpt binary, bundled data, desktop app, and editor extension
  --purge       Same as --uninstall, plus remove ~/.config/transcrpt user specs and config
  -h, --help    Show this help
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 2
      ;;
  esac
done

if [ "$UNINSTALL" -eq 1 ]; then
  echo "Uninstalling transcrpt..."
  rm -f "$CARGO_BIN_DIR/transcrpt"
  rm -rf "$DATA_DIR"
  rm -f "$HOME/.local/bin/transcrpt-studio"
  rm -f "$HOME/.local/share/applications/transcrpt-studio.desktop"
  rm -f "$HOME/.local/share/icons/hicolor/scalable/apps/transcrpt-studio.svg"
  for ed in codium code; do
    if command -v "$ed" >/dev/null 2>&1; then
      "$ed" --uninstall-extension transcrpt.transcrpt-vscode >/dev/null 2>&1 || true
    fi
  done
  if [ "$PURGE" -eq 1 ]; then
    rm -rf "$USER_CONFIG_DIR"
    echo "Purged user configuration and specs at $USER_CONFIG_DIR"
  fi
  echo "Done."
  exit 0
fi

echo "[1/6] Checking prerequisites..."
if ! command -v cargo >/dev/null 2>&1; then
  echo "Error: 'cargo' not found. Install Rust from https://rustup.rs and try again." >&2
  exit 1
fi

echo "[2/6] Migrating legacy transrcpt installation (if present)..."
LEGACY_CONFIG_DIR="$CONFIG_HOME/transrcpt"
if [ -d "$LEGACY_CONFIG_DIR" ] && [ ! -e "$USER_CONFIG_DIR" ]; then
  mkdir -p "$(dirname "$USER_CONFIG_DIR")"
  cp -R "$LEGACY_CONFIG_DIR" "$USER_CONFIG_DIR"
  echo "  -> Migrated user config & specs from $LEGACY_CONFIG_DIR to $USER_CONFIG_DIR"
fi
rm -f "$CARGO_BIN_DIR/transrcpt"
rm -rf "$DATA_HOME/transrcpt"

echo "[3/6] Installing transcrpt CLI binary to $CARGO_BIN_DIR..."
cargo install --path "$SCRIPT_DIR" --force --locked 2>/dev/null || cargo install --path "$SCRIPT_DIR" --force

BIN_PATH="$CARGO_BIN_DIR/transcrpt"
if [ ! -x "$BIN_PATH" ] && command -v transcrpt >/dev/null 2>&1; then
  BIN_PATH="$(command -v transcrpt)"
fi

echo "[4/6] Installing bundled specs and offline HTML documentation..."
mkdir -p "$DATA_SPECS_DIR"
cp "$SCRIPT_DIR"/specs/*.toml "$DATA_SPECS_DIR/"
if [ -d "$SCRIPT_DIR/specs/preludes" ]; then
  rm -rf "$DATA_SPECS_DIR/preludes"
  cp -R "$SCRIPT_DIR/specs/preludes" "$DATA_SPECS_DIR/"
fi
"$BIN_PATH" docs --write "$DATA_DIR/docs/index.html"

if [ "$NO_EDITOR" -eq 0 ]; then
  echo "[5/6] Packaging & installing VS Code / VSCodium extension..."
  VSCODE_EXT_DIR="$SCRIPT_DIR/editors/vscode"
  if [ -d "$VSCODE_EXT_DIR" ]; then
    EXT_ID=$(node -e "const p=require('$VSCODE_EXT_DIR/package.json'); console.log(p.publisher + '.' + p.name)")
    EXT_NAME=$(node -e "const p=require('$VSCODE_EXT_DIR/package.json'); console.log(p.name)")
    EXT_VER=$(node -e "const p=require('$VSCODE_EXT_DIR/package.json'); console.log(p.version)")
    VSIX_PATH="$VSCODE_EXT_DIR/$EXT_NAME-$EXT_VER.vsix"

    if command -v npx >/dev/null 2>&1 || [ -x "$VSCODE_EXT_DIR/node_modules/.bin/vsce" ]; then
      rm -f "$VSCODE_EXT_DIR"/transrcpt-vscode-*.vsix
      rm -f "$VSCODE_EXT_DIR"/transcrpt-vscode-*.vsix
      (
        cd "$VSCODE_EXT_DIR"
        if [ -x "./node_modules/.bin/vsce" ]; then
          ./node_modules/.bin/vsce package --out "$VSIX_PATH" >/dev/null
        else
          npx --yes @vscode/vsce package --out "$VSIX_PATH" >/dev/null
        fi
      )
    fi

    for ed in codium code; do
      if command -v "$ed" >/dev/null 2>&1; then
        "$ed" --uninstall-extension transrcpt.transrcpt-vscode >/dev/null 2>&1 || true
        "$ed" --uninstall-extension "$EXT_ID" >/dev/null 2>&1 || true
        if [ -f "$VSIX_PATH" ]; then
          echo "  -> Installing $VSIX_PATH into $ed"
          "$ed" --install-extension "$VSIX_PATH" --force >/dev/null
        fi
      fi
    done
  fi
else
  echo "[5/6] Skipping editor extension (--no-editor)."
fi

if [ "$NO_STUDIO" -eq 0 ] && [ -f "$SCRIPT_DIR/studio/CMakeLists.txt" ]; then
  echo "[6/6] Building & installing Transcrpt Studio desktop app..."
  if command -v cmake >/dev/null 2>&1; then
    cmake -B "$SCRIPT_DIR/studio/build" -S "$SCRIPT_DIR/studio" -DCMAKE_BUILD_TYPE=Release >/dev/null
    cmake --build "$SCRIPT_DIR/studio/build" --parallel
    cmake --install "$SCRIPT_DIR/studio/build" --prefix "$HOME/.local" >/dev/null
    echo "  -> Installed transcrpt-studio to $HOME/.local/bin/transcrpt-studio"
  else
    echo "  -> Warning: cmake not found; skipping Transcrpt Studio build."
  fi
else
  echo "[6/6] Skipping Transcrpt Studio desktop app."
fi

# Warn if another 'transcrpt' earlier in PATH shadows ~/.cargo/bin/transcrpt
RESOLVED_PATH="$(command -v transcrpt 2>/dev/null || true)"
if [ -n "$RESOLVED_PATH" ] && [ -x "$CARGO_BIN_DIR/transcrpt" ] && [ "$RESOLVED_PATH" != "$CARGO_BIN_DIR/transcrpt" ]; then
  echo ""
  echo "WARNING: '$RESOLVED_PATH' shadows '$CARGO_BIN_DIR/transcrpt' on your PATH."
  echo "  Remove the shadowing binary or put '$CARGO_BIN_DIR' earlier in PATH."
fi

echo ""
"$BIN_PATH" doctor || true
echo ""
echo "Installation complete!"
echo "Try:"
echo "  transcrpt run py2rs examples/hello.pyrs"
echo "  transcrpt docs"
echo "  transcrpt studio"
