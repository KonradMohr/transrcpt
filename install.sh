#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DATA_SPECS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/transrcpt/specs"
USER_SPECS_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/transrcpt/specs"
CARGO_BIN_DIR="${CARGO_HOME:-$HOME/.cargo}/bin"
VSCODE_DIR="$SCRIPT_DIR/editors/vscode"

# Ensure cargo is available before attempting to build and install
if ! command -v cargo >/dev/null 2>&1; then
  echo "Error: 'cargo' not found in PATH. Install Rust from https://rustup.rs and retry." >&2
  exit 1
fi

# Read extension metadata dynamically from package.json when python3 is available
EXT_PUBLISHER="transrcpt"
EXT_NAME="transrcpt-vscode"
EXT_VERSION="0.1.0"
if command -v python3 >/dev/null 2>&1 && [ -f "$VSCODE_DIR/package.json" ]; then
  if meta_out="$(python3 -c 'import json, sys; d = json.load(open(sys.argv[1], encoding="utf-8")); print(d.get("publisher") or "transrcpt"); print(d.get("name") or "transrcpt-vscode"); print(d.get("version") or "0.1.0")' "$VSCODE_DIR/package.json" 2>/dev/null)"; then
    {
      IFS= read -r EXT_PUBLISHER || true
      IFS= read -r EXT_NAME || true
      IFS= read -r EXT_VERSION || true
    } <<< "$meta_out"
  fi
fi

EXT_DIR_NAME="${EXT_PUBLISHER}.${EXT_NAME}-${EXT_VERSION}"
VSIX_PATH="$VSCODE_DIR/${EXT_NAME}-${EXT_VERSION}.vsix"

echo "Installing transrcpt binary via cargo..."
cargo install --path "$SCRIPT_DIR" --force

echo "Installing bundled specs to $DATA_SPECS_DIR..."
mkdir -p "$DATA_SPECS_DIR" "$USER_SPECS_DIR"
if [ -d "$SCRIPT_DIR/specs" ]; then
  cp -Rf "$SCRIPT_DIR/specs/." "$DATA_SPECS_DIR/"
else
  echo "Warning: '$SCRIPT_DIR/specs' directory not found; skipping spec copy." >&2
fi

# Rebuild the VSIX if python3 and the packager script are present
if command -v python3 >/dev/null 2>&1 && [ -f "$VSCODE_DIR/build-vsix.py" ]; then
  echo "Packaging VS Code / VSCodium extension (.vsix)..."
  python3 "$VSCODE_DIR/build-vsix.py"
fi

# Install the VSIX (either freshly built or pre-bundled) into detected editors
if [ -f "$VSIX_PATH" ]; then
  # Only remove legacy un-indexed manual folder copies; deleting a live indexed extension
  # triggers VSCodium's "Please restart before reinstalling" error.
  for ext_root in "$HOME/.vscode-oss/extensions" "$HOME/.vscode/extensions"; do
    ext_dir="$ext_root/$EXT_DIR_NAME"
    if [ -d "$ext_dir" ] && ! grep -q "$EXT_DIR_NAME" "$ext_root/extensions.json" 2>/dev/null; then
      rm -rf "$ext_dir"
    fi
  done

  installed_any=0
  # Only target headless VS Code-compatible CLIs (calling `antigravity --help` launches its GUI)
  for cli in codium code; do
    if command -v "$cli" >/dev/null 2>&1; then
      echo "Installing extension into $cli..."
      if "$cli" --install-extension "$VSIX_PATH" --force; then
        installed_any=1
      else
        echo "Warning: Failed to install extension into '$cli'. If it is open, restart it and retry." >&2
      fi
    fi
  done

  if [ "$installed_any" -eq 0 ]; then
    echo "VSIX ready at $VSIX_PATH (install via Extensions -> Install from VSIX...)."
  fi
else
  echo "Warning: VSIX not found at $VSIX_PATH; skipping editor extension install." >&2
fi

INSTALLED_BIN="$CARGO_BIN_DIR/transrcpt"
RESOLVED_BIN="$(command -v transrcpt || true)"

echo ""
if [ -n "$RESOLVED_BIN" ]; then
  echo "Done! transrcpt is installed at $RESOLVED_BIN."
  if [ "$RESOLVED_BIN" != "$INSTALLED_BIN" ] && [ -x "$INSTALLED_BIN" ]; then
    echo "Warning: '$RESOLVED_BIN' shadows newly installed '$INSTALLED_BIN' in your PATH." >&2
  fi
else
  echo "Done! transrcpt is installed at $INSTALLED_BIN."
  echo "Note: Add '$CARGO_BIN_DIR' to your PATH to run 'transrcpt' from anywhere."
fi

echo ""
echo "Try it from anywhere:"
echo "  transrcpt specs"
echo "  transrcpt run py2rs \"$SCRIPT_DIR/examples/hello.pyrs\""
if [ -f "$DATA_SPECS_DIR/copperhead.toml" ] && [ -f "$SCRIPT_DIR/examples/demo.cp" ]; then
  echo "  transrcpt run copperhead \"$SCRIPT_DIR/examples/demo.cp\""
fi
echo "  transrcpt init mylang --global"
echo "  transrcpt docs editor"