# transcrpt

A general-purpose, **TOML-configured transpiler engine** written in Rust. Define a custom source language—its lexer, PEG grammar, operator precedence, AST rewrites, scoping, and output templates—in a single `.toml` file, and transpile it into any target language (Rust, JavaScript, C, Python, etc.).

## Features

- **100% data-driven**: Zero language-specific logic is hardcoded in the engine.
- **Any syntax family**: Supports Python-style indentation (`INDENT`/`DEDENT`/`NEWLINE`), C/Rust braces, keyword blocks, or S-expression / free-form grammars.
- **Packrat PEG + Pratt parser**: Backtracking statement/declaration grammar combined with configurable operator precedence, associativity, chained comparisons, postfix calls/methods/attributes/slices/indexing, and ternary operators.
- **Interpolated strings**: Configurable f-strings / template literals whose embedded expressions are parsed and emitted using the same grammar.
- **Scoped multi-section emission**: Route functions/classes to a `declarations` section while keeping top-level statements in `main`, track variable definitions (`scope.is_defined`), and apply conditional `when` guards and filter pipelines.
- **Spec inheritance (`extends`)**: Reuse a source language's lexer and grammar while targeting a completely different backend (e.g., `py2js.toml` extends `py2rs.toml`).
- **Global CLI & short names**: Run `transcrpt run py2rs app.pyrs` from any directory.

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
cd transcrpt
./install.sh
```

`install.sh` installs the release binary into `~/.cargo/bin/transcrpt` and copies the bundled specs (`py2rs`, `py2js`, `lisp2rs`) into `~/.local/share/transcrpt/specs/`.

Verify the installation from any directory:

```bash
transcrpt --version
transcrpt specs
```

## Quickstart

Run a statically typed Python-like program compiled natively via Rust (`py2rs`):

```bash
transcrpt run py2rs examples/hello.pyrs
transcrpt run py2rs examples/algorithms.pyrs
transcrpt run py2rs examples/classes.pyrs
```

Emit the generated Rust code instead of running it:

```bash
transcrpt emit py2rs examples/hello.pyrs -o hello.rs
```

Run the exact same `.pyrs` files via JavaScript/Node.js (`py2js`), or run the Lisp S-expression example (`lisp2rs`):

```bash
transcrpt run py2js examples/classes.pyrs
transcrpt run lisp2rs examples/math.lisp
```

Scaffold a new custom language spec globally and validate it:

```bash
transcrpt init mylang --global
transcrpt check mylang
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

`transcrpt` compiles this into native Rust (`struct Counter`, `impl Counter`, `fn Counter(...)`, `i64`, `String`, `Vec<T>`, `HashMap<K, V>`) with Python semantics (`//`, `%` floor modulo, negative indexing/slicing, `True`/`False` formatting, f-strings), and produces output byte-for-byte identical to `python3`.

## CLI Reference

| Command | Description |
| :--- | :--- |
| `transcrpt run [spec] <source>` | Transpile, compile (if configured), and execute the target (auto-detects spec from extension/default when omitted) |
| `transcrpt build <spec> <source> [-o <bin>]` | Transpile and build an output binary (or script for interpreted targets) |
| `transcrpt emit <spec> <source> [-o <out>]` | Print transpiled target source to stdout or `-o` file |
| `transcrpt ast <spec> <source>` | Pretty-print the parsed and transformed AST |
| `transcrpt tokens <spec> <source>` | Print the lexer token stream with line/column spans |
| `transcrpt check <spec>` | Validate a TOML language spec |
| `transcrpt lint <spec> [source]` | Lint a TOML spec (missing rules/symbols/filters) or check source with repair hints |
| `transcrpt fix <spec> [source] [--dry-run \| -o <out>]` | Auto-fix a TOML spec or repair syntax/typo/indent errors in a source file |
| `transcrpt test <spec>` | Run embedded `[[tests]]` self-test cases defined in a spec |
| `transcrpt spec <action> ...` | Manage TOML specs (`list`, `add`, `new`, `clone`, `remove`, `use`, `default`, `info`, `path`, `edit`) |
| `transcrpt studio [spec]` | Launch the Transcrpt Studio desktop GUI |
| `transcrpt doctor` | Check installation paths, specs, target toolchains, editor extension, and Studio app |
| `transcrpt specs [--json]` (or `list`) | List all discoverable specs, origins, active defaults, and search paths |
| `transcrpt clean` | Clear cached dependency project workspaces |
| `transcrpt init <name> [-o <path> \| --global]` | Create a starter TOML spec locally or in `~/.config/transcrpt/specs/` |
| `transcrpt docs [topic\|--write\|--plain\|serve]` (or `doc`) | Open offline HTML documentation in browser, `--write` HTML, `serve` on localhost, or `--plain` |
| `transcrpt lsp` | Start the built-in LSP server (autocomplete, hover, live diagnostics, quick-fix) |
| `transcrpt --version` / `-V` | Show version |

## Spec Discovery

`<spec>` can be either a file path (`./my_lang.toml`) or a short name (`py2rs`). When given a short name, `transcrpt` searches in order:

1. Directories in `$TRANSCRPT_SPECS` (colon-separated)
2. `./specs` (current working directory)
3. `${XDG_CONFIG_HOME:-$HOME/.config}/transcrpt/specs` (your custom specs)
4. `${XDG_DATA_HOME:-$HOME/.local/share}/transcrpt/specs` (installed bundled specs)

## Bundled Specs

- **[specs/py2rs.toml](specs/py2rs.toml)** (`.pyrs` → `.rs`): Statically typed Python-like language compiled to native Rust using [specs/preludes/typed_py_helpers.rs](specs/preludes/typed_py_helpers.rs).
- **[specs/py2js.toml](specs/py2js.toml)** (`.pyrs` → `.js`): Extends `py2rs.toml` to emit JavaScript runnable with `node`.
- **[specs/lisp2rs.toml](specs/lisp2rs.toml)** (`.lisp` → `.rs`): S-expression prefix language compiled to native Rust.
- **[specs/logic2v.toml](specs/logic2v.toml)** (`.lv` → `.sv`): Logic-first HDL (truth tables, FSM transitions, gates/wires, word boolean ops) compiling to SystemVerilog (`iverilog` / `verilator` / `yosys`).

## Documentation

- [Learn Transcrpt](docs/learn.md) — Step-by-step lessons teaching how transpilers work, scopes & type-aware rules (`type($x)`), `[expressions]`, `${var | filter}`, `[[tests]]`, and Studio.
- [Readable TOML Guide](docs/readable-toml-guide.md) — Pattern-by-Example `SOURCE => TARGET` syntax (`[language]`, `[types]`, `[precedence]`, `[operators]`, `[builtins]`, `[methods]`, `[syntax]`, `[expressions]`).
- [TOML Spec Reference](docs/toml-spec-reference.md) — Complete schema for `[lexer]`, `[grammar]`, `[[transforms]]`, `[emit]`, filters, guards, and `[toolchain]`.
- [Creating a Custom Language](docs/creating-a-language.md) — Step-by-step guide to designing, debugging, and installing your own language spec.
- [Editor Integration & VS Code / VSCodium](docs/editor-integration.md) — Built-in `transcrpt lsp` server for live autocomplete, diagnostics, and auto-fix on save.
