# Editor Integration (`transcrpt lsp`)

`transcrpt` includes a built-in **Language Server Protocol (LSP)** server (`transcrpt lsp`) that provides live autocomplete, hover documentation, real-time diagnostics, quick-fix code actions, and auto-correct on save for **all** TOML-defined custom languages as well as `.toml` spec files themselves.

---

## Live Features

- **Autofinisher / Autocomplete** (triggers on `.`, `:`, `|`, `{`):
  - **In source files** (`.pyrs`, `.lisp`, or any custom `source_ext`): completes keywords, built-in functions (with argument snippets), types (`int`, `list[...]`, `dict[...]`), dot-methods (`.append()`, `.upper()`, plus user-defined class methods/attributes in the current file), and local identifiers.
  - **In `.toml` specs**: completes template filters after `|` (`indent(...)`, `join(...)`, `map_type`, `emit_op(...)`, etc.), `when` guard predicates (`exists(...)`, `scope.is_defined(...)`, `in_context(...)`), PEG grammar rules/tokens, and TOML section headers.
- **Live Diagnostics & Quick Fixes**:
  - Highlights keyword typos (`dfe` → `def`), missing delimiters (`:`, `)`, `;`), wrong `=` vs `==`, inconsistent indentation, and unterminated strings as you type—with one-click Quick Fixes.
  - Lints `.toml` specs live as you edit them (catching missing `[lexer].symbols`, missing `[[emit.rules.*]]`, filter typos, and undefined grammar rules).
- **Live Auto-Correct on Save**:
  - Formatting (`Format Document`) and `transcrpt.autoFixOnSave` run `transcrpt`'s verifier-gated corrector on save.
- **Hover Docs**:
  - Hover over types, built-ins, methods, or TOML spec keys/filters to see their exact target mapping or reference doc.

---

## VS Code / VSCodium Extension

A zero-dependency extension lives in `editors/vscode/` and is packaged as `editors/vscode/transcrpt-vscode-0.1.0.vsix` and installed automatically by `./install.sh` via `codium --install-extension` / `code --install-extension`.

To install manually from the `.vsix`:

```bash
python3 editors/vscode/build-vsix.py
codium --install-extension editors/vscode/transcrpt-vscode-0.1.0.vsix --force
# or for VS Code:
code --install-extension editors/vscode/transcrpt-vscode-0.1.0.vsix --force
```

You can also install it from the Extensions sidebar (`...` menu → **Install from VSIX...**) and select `editors/vscode/transcrpt-vscode-0.1.0.vsix`.

### Commands (`Ctrl+Shift+P`)

- `transcrpt: Select Active TOML Spec` (sets the default spec for its extension and reloads diagnostics/autocomplete immediately)
- `transcrpt: Add TOML Spec File...` (imports & validates a `.toml` spec into `~/.config/transcrpt/specs/`)
- `transcrpt: Create New TOML Spec` (creates and opens a new starter `.toml` spec)
- `transcrpt: Open TOML Spec File` (quick-picks and opens any installed or user `.toml` spec)
- `transcrpt: Auto-Fix Current File`
- `transcrpt: Run Current File`
- `transcrpt: Restart Language Server`

### Settings

- `transcrpt.executablePath` (default `"transcrpt"`): path to the `transcrpt` binary.
- `transcrpt.autoFixOnSave` (default `true`): automatically apply auto-fixes when saving supported files.

---

## Spec Selection in Source Files

The LSP (and `transcrpt run <file>`) selects a spec in this priority order:

1. **Line-1 override**: `# transcrpt: py2js` (works with `#`, `//`, or `;` comments).
2. **Saved default** (`~/.config/transcrpt/config.toml`): set via `transcrpt spec use <name>` or `transcrpt: Select Active TOML Spec` in VSCodium.
3. **Automatic by extension**: matches `[meta].source_ext` across `~/.config/transcrpt/specs/` and `~/.local/share/transcrpt/specs/`.

---

## Other Editors (Neovim, Helix, Zed)

Any editor with LSP support can run `transcrpt lsp` over stdio:

### Neovim (`nvim-lspconfig` / built-in `vim.lsp`)

```lua
vim.api.nvim_create_autocmd("FileType", {
  pattern = { "pyrs", "lisp", "toml" },
  callback = function()
    vim.lsp.start({
      name = "transcrpt",
      cmd = { "transcrpt", "lsp" },
      root_dir = vim.fs.dirname(vim.fs.find({ "specs", ".git" }, { upward = true })[1]),
    })
  end,
})
```

### Helix (`~/.config/helix/languages.toml`)

```toml
[language-server.transcrpt]
command = "transcrpt"
args = ["lsp"]

[[language]]
name = "pyrs"
scope = "source.pyrs"
file-types = ["pyrs"]
language-servers = ["transcrpt"]
```
