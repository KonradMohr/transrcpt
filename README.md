# transrcpt

A general-purpose, **TOML-configured transpiler engine** written in Rust. Define a custom source language—its lexer, PEG grammar, operator precedence, AST rewrites, scoping, and output templates—in a single `.toml` file, and transpile it into any target language (Rust, JavaScript, C, Python, etc.).

## Features

- **100% data-driven**: Zero language-specific logic is hardcoded in the engine.
- **Any syntax family**: Supports Python-style indentation (`INDENT`/`DEDENT`/`NEWLINE`), C/Rust braces, keyword blocks, or S-expression / free-form grammars.
- **Packrat PEG + Pratt parser**: Backtracking statement/declaration grammar combined with configurable operator precedence, associativity, chained comparisons, postfix calls/methods/attributes/slices/indexing, and ternary operators.
- **Interpolated strings**: Configurable f-strings / template literals whose embedded expressions are parsed and emitted using the same grammar.
- **Scoped multi-section emission**: Route functions/classes to a `declarations` section while keeping top-level statements in `main`, track variable definitions (`scope.is_defined`), and apply conditional `when` guards and filter pipelines.
- **Spec inheritance (`extends`)**: Reuse a source language's lexer and grammar while targeting a completely different backend (e.g., `py2js.toml` extends `py2rs.toml`).
- **Global CLI & short names**: Run `transrcpt run py2rs app.pyrs` from any directory.

## Pipeline Overview

```
Source File + Language Spec (.toml)
   │
   ▼
1. Configurable Lexer      (indent stack, comments, strings/f-strings, numbers, keywords, symbols)
   │
   ▼
2. Packrat PEG + Pratt     (grammar rules, operator precedence, chained comparisons, postfix ops)
   │
   ▼
3. AST Transforms          (desugar chains, strip self, rewrite identifiers, rename nodes)
   │
   ▼
4. Scoped Section Emitter  (when guards, scope tracking, sections, template filters, prelude)
   │
   ▼
5. Target Toolchain        (optional format / compile / run commands)
```

## Installation

Requires Rust (`cargo` / `rustc`).

```bash
git clone <repo-url>
cd transrcpt
./install.sh
```

`install.sh` installs the release binary into `~/.cargo/bin/transrcpt` and copies the bundled specs (`py2rs`, `py2js`, `lisp2rs`) into `~/.local/share/transrcpt/specs/`.

Verify the installation from any directory:

```bash
transrcpt --version
transrcpt specs
```

## Quickstart

Run a statically typed Python-like program compiled natively via Rust (`py2rs`):

```bash
transrcpt run py2rs examples/hello.pyrs
transrcpt run py2rs examples/algorithms.pyrs
transrcpt run py2rs examples/classes.pyrs
```

Emit the generated Rust code instead of running it:

```bash
transrcpt emit py2rs examples/hello.pyrs -o hello.rs
```

Run the exact same `.pyrs` files via JavaScript/Node.js (`py2js`), or run the Lisp S-expression example (`lisp2rs`):

```bash
transrcpt run py2js examples/classes.pyrs
transrcpt run lisp2rs examples/math.lisp
```

Scaffold a new custom language spec globally and validate it:

```bash
transrcpt init mylang --global
transrcpt check mylang
```

## Example: Statically Typed Python to Rust (`py2rs`)

Input (`examples/classes.pyrs`):

```python
class Counter:
    label: str
    count: int

    def __init__(self, label: str, start: int):
        self.label = label
        self.count = start

    def inc(self, amount: int) -> int:
        self.count += amount
        return self.count

    def summary(self) -> str:
        return f"{self.label}: {self.count}"

c: Counter = Counter("hits", 10)
print(c.summary())
after: int = c.inc(5)
print("after inc:", after)
```

`transrcpt` compiles this into native Rust (`struct Counter`, `impl Counter`, `fn Counter(...)`, `i64`, `String`, `Vec<T>`, `HashMap<K, V>`) with Python semantics (`//`, `%` floor modulo, negative indexing/slicing, `True`/`False` formatting, f-strings), and produces output byte-for-byte identical to `python3`.

## CLI Reference

| Command | Description |
| :--- | :--- |
| `transrcpt run <spec> <source>` | Transpile, compile (if configured), and execute the target |
| `transrcpt build <spec> <source> [-o <bin>]` | Transpile and build an output binary (or script for interpreted targets) |
| `transrcpt emit <spec> <source> [-o <out>]` | Print transpiled target source to stdout or `-o` file |
| `transrcpt ast <spec> <source>` | Pretty-print the parsed and transformed AST |
| `transrcpt tokens <spec> <source>` | Print the lexer token stream with line/column spans |
| `transrcpt check <spec>` | Validate a TOML language spec |
| `transrcpt lint <spec> [source]` | Lint a TOML spec (missing rules/symbols/filters) or check source with repair hints |
| `transrcpt fix <spec> [source] [--dry-run \| -o <out>]` | Auto-fix a TOML spec or repair syntax/typo/indent errors in a source file |
| `transrcpt specs` (or `list`) | List all discoverable specs and their search paths |
| `transrcpt init <name> [-o <path> \| --global]` | Create a starter TOML spec locally or in `~/.config/transrcpt/specs/` |
| `transrcpt docs [topic]` (or `doc`) | Show built-in documentation (`overview`, `spec`, `guide`, `editor`, `all`, `topics`) |
| `transrcpt lsp` | Start the built-in LSP server (autocomplete, hover, live diagnostics, quick-fix) |
| `transrcpt --version` / `-V` | Show version |

## Spec Discovery

`<spec>` can be either a file path (`./my_lang.toml`) or a short name (`py2rs`). When given a short name, `transrcpt` searches in order:

1. Directories in `$TRANSRCPT_SPECS` (colon-separated)
2. `./specs` (current working directory)
3. `${XDG_CONFIG_HOME:-$HOME/.config}/transrcpt/specs` (your custom specs)
4. `${XDG_DATA_HOME:-$HOME/.local/share}/transrcpt/specs` (installed bundled specs)

## Bundled Specs

- **[specs/py2rs.toml](specs/py2rs.toml)** (`.pyrs` → `.rs`): Statically typed Python-like language compiled to native Rust using [specs/preludes/typed_py_helpers.rs](specs/preludes/typed_py_helpers.rs).
- **[specs/py2js.toml](specs/py2js.toml)** (`.pyrs` → `.js`): Extends `py2rs.toml` to emit JavaScript runnable with `node`.
- **[specs/lisp2rs.toml](specs/lisp2rs.toml)** (`.lisp` → `.rs`): S-expression prefix language compiled to native Rust.

## Documentation

- [TOML Spec Reference](docs/toml-spec-reference.md) — Complete schema for `[lexer]`, `[grammar]`, `[[transforms]]`, `[emit]`, filters, guards, and `[toolchain]`.
- [Creating a Custom Language](docs/creating-a-language.md) — Step-by-step guide to designing, debugging, and installing your own language spec.
- [Editor Integration & VS Code / VSCodium](docs/editor-integration.md) — Built-in `transrcpt lsp` server for live autocomplete, diagnostics, and auto-fix on save.
