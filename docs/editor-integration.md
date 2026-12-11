# Editor Integration (`transrcpt lsp`)

`transrcpt` includes a built-in **Language Server Protocol (LSP)** server (`transrcpt lsp`) that provides live autocomplete, hover documentation, real-time diagnostics, quick-fix code actions, and auto-correct on save for **all** TOML-defined custom languages as well as `.toml` spec files themselves.

---

## Live Features

- **Autofinisher / Autocomplete** (triggers on `.`, `:`, `|`, `{`):
  - **In source files** (`.pyrs`, `.lisp`, or any custom `source_ext`): completes keywords, built-in functions (with argument snippets), types (`int`, `list[...]`, `dict[...]`), dot-methods (`.append()`, `.upper()`, plus user-defined class methods/attributes in the current file), and local identifiers.
  - **In `.toml` specs**: completes template filters after `|` (`indent(...)`, `join(...)`, `map_type`, `emit_op(...)`, etc.), `when` guard predicates (`exists(...)`, `scope.is_defined(...)`, `in_context(...)`), PEG grammar rules/tokens, and TOML section headers.
- **Live Diagnostics & Quick Fixes**:
  - Highlights keyword typos (`dfe` → `def`), missing delimiters (`:`, `)`, `;`), wrong `=` vs `==`, inconsistent indentation, and unterminated strings as you type—with one-click Quick Fixes.
  - Lints `.toml` specs live as you edit them (catching missing `[lexer].symbols`, missing `[[emit.rules.*]]`, filter typos, and undefined grammar rules).
- **Live Auto-Correct on Save**:
  - Formatting (`Format Document`) and `transrcpt.autoFixOnSave` run `transrcpt`'s verifier-gated corrector on save.
- **Hover Docs**:
  - Hover over types, built-ins, methods, or TOML spec keys/filters to see their exact target mapping or reference doc.

---

## VS Code / VSCodium Extension

A zero-dependency extension lives in `editors/vscode/` and is packaged as `editors/vscode/transrcpt-vscode-0.1.0.vsix` and installed automatically by `./install.sh` via `codium --install-extension` / `code --install-extension`.

To install manually from the `.vsix`:

```bash
python3 editors/vscode/build-vsix.py
codium --install-extension editors/vscode/transrcpt-vscode-0.1.0.vsix --force
# or for VS Code:
code --install-extension editors/vscode/transrcpt-vscode-0.1.0.vsix --force
```

You can also install it from the Extensions sidebar (`...` menu → **Install from VSIX...**) and select `editors/vscode/transrcpt-vscode-0.1.0.vsix`.

### Commands (`Ctrl+Shift+P`)

- `transrcpt: Auto-Fix Current File`
- `transrcpt: Run Current File`
- `transrcpt: Restart Language Server`

### Settings

- `transrcpt.executablePath` (default `"transrcpt"`): path to the `transrcpt` binary.
- `transrcpt.autoFixOnSave` (default `true`): automatically apply auto-fixes when saving supported files.

---

## Spec Selection in Source Files

The LSP automatically matches a file's extension against your installed specs (`~/.config/transrcpt/specs/` and `~/.local/share/transrcpt/specs/`). If multiple specs share an extension (e.g. `py2rs` and `py2js` both use `.pyrs`), `py2rs` is used by default, or you can pin a specific spec on line 1:

```python
# transrcpt: py2js
```

---

## Other Editors (Neovim, Helix, Zed)

Any editor with LSP support can run `transrcpt lsp` over stdio:

### Neovim (`nvim-lspconfig` / built-in `vim.lsp`)

```lua
vim.api.nvim_create_autocmd("FileType", {
  pattern = { "pyrs", "lisp", "toml" },
  callback = function()
    vim.lsp.start({
      name = "transrcpt",
      cmd = { "transrcpt", "lsp" },
      root_dir = vim.fs.dirname(vim.fs.find({ "specs", ".git" }, { upward = true })[1]),
    })
  end,
})
```

### Helix (`~/.config/helix/languages.toml`)

```toml
[language-server.transrcpt]
command = "transrcpt"
args = ["lsp"]

[[language]]
name = "pyrs"
scope = "source.pyrs"
file-types = ["pyrs"]
language-servers = ["transrcpt"]
```
