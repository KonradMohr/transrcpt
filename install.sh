#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DATA_SPECS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/transrcpt/specs"
USER_SPECS_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/transrcpt/specs"
EXT_DIR_NAME="transrcpt.transrcpt-vscode-0.1.0"
VSIX_PATH="$SCRIPT_DIR/editors/vscode/transrcpt-vscode-0.1.0.vsix"

echo "Installing transrcpt binary via cargo..."
cargo install --path "$SCRIPT_DIR"

echo "Installing bundled specs to $DATA_SPECS_DIR..."
mkdir -p "$DATA_SPECS_DIR" "$USER_SPECS_DIR"
cp -R "$SCRIPT_DIR/specs/." "$DATA_SPECS_DIR/"

if command -v python3 >/dev/null 2>&1; then
  echo "Packaging VS Code / VSCodium extension (.vsix)..."
  python3 "$SCRIPT_DIR/editors/vscode/build-vsix.py"

  # Remove any previously un-indexed manual folder copies before VSIX install
  rm -rf "$HOME/.vscode-oss/extensions/$EXT_DIR_NAME" "$HOME/.vscode/extensions/$EXT_DIR_NAME"

  installed_any=0
  for cli in codium code antigravity; do
    if command -v "$cli" >/dev/null 2>&1; then
      if "$cli" --help 2>&1 | grep -q -- '--install-extension'; then
        echo "Installing extension into $cli..."
        if "$cli" --install-extension "$VSIX_PATH" --force; then
          installed_any=1
        fi
      fi
    fi
  done

  if [ "$installed_any" -eq 0 ]; then
    echo "VSIX built at $VSIX_PATH (install via Extensions -> Install from VSIX...)."
  fi
fi

echo ""
echo "Done! transrcpt is installed at $(command -v transrcpt || echo "$HOME/.cargo/bin/transrcpt")."
echo ""
echo "Try it from anywhere:"
echo "  transrcpt specs"
echo "  transrcpt run py2rs $SCRIPT_DIR/examples/hello.pyrs"
echo "  transrcpt init mylang --global"
echo "  transrcpt docs editor"
