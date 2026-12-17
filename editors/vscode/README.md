# transcrpt Language Support & Auto-Corrector

Live autocomplete, hover documentation, real-time diagnostics, quick-fix code actions, and auto-fix on save for **all** `transcrpt` TOML-defined custom languages (`.pyrs`, `.lisp`, etc.) and `.toml` spec files.

## Features

- **Autocomplete / Autofinisher** (`.` for methods & attributes, `:`/`->` for types, `|` for TOML template filters, plus keywords, built-ins, and identifiers).
- **Live Diagnostics & Quick Fixes** for keyword typos, missing delimiters, indentation errors, unterminated strings, and TOML spec lint issues.
- **Auto-Fix on Save** (`transcrpt.autoFixOnSave`, enabled by default).

## Commands (`Ctrl+Shift+P`)

- `transcrpt: Auto-Fix Current File`
- `transcrpt: Run Current File`
- `transcrpt: Restart Language Server`

## Settings

- `transcrpt.executablePath`: Path to the `transcrpt` binary (default `"transcrpt"`).
- `transcrpt.autoFixOnSave`: Automatically apply auto-fixes when saving supported files (default `true`).
