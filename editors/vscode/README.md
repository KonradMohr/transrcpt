# transrcpt Language Support & Auto-Corrector

Live autocomplete, hover documentation, real-time diagnostics, quick-fix code actions, and auto-fix on save for **all** `transrcpt` TOML-defined custom languages (`.pyrs`, `.lisp`, etc.) and `.toml` spec files.

## Features

- **Autocomplete / Autofinisher** (`.` for methods & attributes, `:`/`->` for types, `|` for TOML template filters, plus keywords, built-ins, and identifiers).
- **Live Diagnostics & Quick Fixes** for keyword typos, missing delimiters, indentation errors, unterminated strings, and TOML spec lint issues.
- **Auto-Fix on Save** (`transrcpt.autoFixOnSave`, enabled by default).

## Commands (`Ctrl+Shift+P`)

- `transrcpt: Auto-Fix Current File`
- `transrcpt: Run Current File`
- `transrcpt: Restart Language Server`

## Settings

- `transrcpt.executablePath`: Path to the `transrcpt` binary (default `"transrcpt"`).
- `transrcpt.autoFixOnSave`: Automatically apply auto-fixes when saving supported files (default `true`).
