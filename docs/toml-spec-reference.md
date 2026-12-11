# TOML Language Spec Reference

Every `transrcpt` language definition is a TOML file composed of six sections plus optional inheritance (`extends`).

```toml
extends = "py2rs.toml"   # optional path relative to this spec file
```

When `extends` is set, TOML tables from the parent spec are recursively merged with the child spec (child keys win; arrays and scalar values in the child replace the parent's).

---

## 1. `[meta]`

Metadata describing the language pair.

```toml
[meta]
name = "py2rs"
version = "0.1.0"
source_ext = ".pyrs"
target_ext = ".rs"
description = "Statically typed Python-like language transpiled to idiomatic Rust"
```

- `target_ext` is used by `transrcpt build` and `transrcpt run` when writing the intermediate emitted file.

---

## 2. `[lexer]`

Controls tokenization.

```toml
[lexer]
block_style = "indent"
indent_suppress_delimiters = [["(", ")"], ["[", "]"], ["{", "}"]]
significant_newlines = true
line_comments = ["#"]
ident_pattern = "[A-Za-z_][A-Za-z0-9_]*"
keywords = ["def", "if", "else", "return"]
symbols = ["==", "!=", "<=", ">=", "+", "-", "*", "/", "=", "(", ")", ":"]
```

| Field | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `block_style` | `"indent" \| "braces" \| "keywords" \| "none"` | `"none"` | `"indent"` tracks leading indentation and emits `INDENT` / `DEDENT` tokens. |
| `indent_suppress_delimiters` | `[[String, String]]` | `[]` | Open/close pairs inside which `NEWLINE`, `INDENT`, and `DEDENT` are suppressed (e.g., `[["(", ")"], ["[", "]"]]`). |
| `significant_newlines` | `bool` | `true` if `block_style == "indent"`, else `false` | Emits `NEWLINE` tokens at line ends when outside suppress delimiters. |
| `line_comments` | `[String]` | `[]` | Line comment prefixes (e.g., `["#"]` or `["//"]`). |
| `block_comments` | `[{ open, close, nested }]` | `[]` | Block comments with optional `nested = true` support. |
| `ident_pattern` | `String` (regex) | `"[A-Za-z_][A-Za-z0-9_]*"` | Regex matching identifiers. Matched text present in `keywords` gets token kind `"KEYWORD"`; others get `"IDENT"`. |
| `keywords` | `[String]` | `[]` | Reserved words emitted with kind `"KEYWORD"`. |
| `symbols` | `[String]` | `[]` | Punctuation/operators matched via maximal munch (longest match first) with kind `"SYMBOL"`. |
| `numbers` | `[{ kind, pattern }]` | `[]` | Regex patterns checked in declaration order (put floats before ints). |
| `extra_tokens` | `[{ kind, pattern }]` | `[]` | Additional regex token classes checked after numbers and before identifiers. |

### `[[lexer.strings]]`

String literal definitions (automatically sorted longest `open` delimiter first so `f"` and `"""` match before `"`):

```toml
[[lexer.strings]]
kind = "FSTRING"
open = "f\""
close = "\""
interpolated = true
interp_open = "{"
interp_close = "}"
```

| Field | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `kind` | `String` | required | Token kind name (`"STRING"`, `"FSTRING"`, etc.). |
| `open`, `close` | `String` | required | Opening and closing delimiters. |
| `escape` | `String` | `"\\"` | Escape prefix character. |
| `multiline` | `bool` | `false` | Allow literal newlines inside the string. |
| `raw` | `bool` | `false` | Disable escape decoding. |
| `interpolated` | `bool` | `false` | Split string into literal segments (`FStringLit`) and embedded expressions (`FStringExpr`); doubled `interp_open`/`interp_close` (e.g. `{{` / `}}`) produce literal braces. |
| `interp_open`, `interp_close` | `String` | `"{"`, `"}"` | Interpolation delimiters when `interpolated = true`. |

---

## 3. `[grammar]`

Combines a Packrat-memoized PEG parser (`[grammar.rules]`) with an optional Pratt expression parser (`[grammar.expressions]`).

```toml
[grammar]
entry = "program"
```

### `[grammar.rules]`

Each rule can be a pattern string or a detailed table `{ pattern = "...", node = "...", transparent = true }`:

- `transparent = true`: unwraps single-capture or single-value sequences instead of wrapping them in an AST node.
- `node = "CustomName"`: overrides the AST node kind name (defaults to the rule name).

#### PEG Pattern DSL

| Syntax | Meaning |
| :--- | :--- |
| `'lit'` or `"lit"` | Match a `KEYWORD`, `SYMBOL`, or `IDENT` token with exact text `lit` |
| `UPPERCASE` | Match token kind (`IDENT`, `INT`, `FLOAT`, `STRING`, `FSTRING`, `NEWLINE`, `INDENT`, `DEDENT`, `EOF`) |
| `lowercase` | Call grammar rule (or the Pratt expression rule if it matches `expressions.rule_name`) |
| `name:expr` | Capture matched value under field `name` |
| `a b c` | Sequence |
| `a \| b` | Ordered choice |
| `e*`, `e+`, `e?` | Zero-or-more (list), one-or-more (list), optional (`Null` if absent) |
| `sep(item, ',')` | Zero or more `item` separated by `','` |
| `sep1(item, ',')` | One or more `item` separated by `','` |
| `sep_trailing(item, ',')` | Zero or more `item` separated by `','`, allowing an optional trailing `','` |
| `sep_trailing1(item, ',')` | One or more `item` separated by `','`, allowing an optional trailing `','` |
| `&e`, `!e` | Positive / negative lookahead (consumes no tokens) |
| `(...)` | Grouping |

### `[grammar.expressions]` (Pratt Parser)

When a PEG rule references `rule_name` (default `"expr"`), the configurable Pratt parser handles atoms, prefix ops, postfix ops, chained comparisons, infix ops, and ternary expressions.

```toml
[grammar.expressions]
rule_name = "expr"
atoms = ["paren_expr", "str_lit", "float_lit", "int_lit", "ident_expr"]
prefix = [{ op = "-", prec = 85, node = "UnaryOp" }]
infix = [
  { op = "**", prec = 90, assoc = "right", node = "BinOp" },
  { op = "+",  prec = 70, assoc = "left",  node = "BinOp" },
]
chained_comparisons = { ops = ["==", "!=", "<=", ">=", "<", ">", "not in", "in"], prec = 40, node = "CompareChain" }
postfix = [
  { kind = "method_call", prec = 95, op = ".", open = "(", close = ")", sep = ",", node = "MethodCall" },
  { kind = "attr",        prec = 95, op = ".", node = "Attr" },
  { kind = "call",        prec = 95, open = "(", close = ")", sep = ",", node = "Call" },
  { kind = "slice",       prec = 95, open = "[", close = "]", sep = ":", node = "Slice" },
  { kind = "index",       prec = 95, open = "[", close = "]", node = "Index" },
]
ternary = { style = "python", op1 = "if", op2 = "else", prec = 10, node = "Ternary" }
```

- **Multi-word operators** (e.g. `"not in"`) are matched across consecutive tokens (longest match wins).
- **Postfix node fields**:
  - `method_call`: `receiver`, `name`, `args`
  - `attr`: `object`, `attr`
  - `call`: `callee`, `args`
  - `slice`: `target`, `start`, `stop`, `step`
  - `index`: `target`, `index`
- **Prefix node fields**: `op`, `operand`
- **Infix node fields**: `lhs`, `op`, `rhs`
- **Ternary node fields**: `cond`, `then_expr`, `else_expr` (`style = "python"` parses `then_expr op1 cond op2 else_expr`; `style = "c"` parses `cond op1 then_expr op2 else_expr`).

---

## 4. `[[transforms]]`

Declarative AST rewrites applied in order after parsing and before emitting:

| `kind` | Parameters | Effect |
| :--- | :--- | :--- |
| `"desugar_chain"` | `target_node`, `combine_op`, `bin_node` | Converts `a < b < c` (`CompareChain` with `left`, `ops`, `comparators`) into nested `bin_node`s combined with `combine_op`. |
| `"strip_first_param"` | `target_node`, `param_field`, `name_field`, `param_name` | Removes the first parameter from `param_field` if its `name_field` equals `param_name` (e.g., stripping `self`). |
| `"rewrite_ident_in_node"` | `target_node`, `from`, `to`, optional `when_field_eq = [field, val]` | Recursively rewrites `IDENT` tokens matching `from` to `to` inside `target_node`. |
| `"rename_node"` | `from_kind`, `to_kind`, optional `when_field_eq = [field, val]` | Renames AST nodes from `from_kind` to `to_kind`. |

---

## 5. `[emit]`

Controls scoping, output sections, type/operator/builtin/method tables, and AST node emission rules.

```toml
[emit]
scope_mode = "function"   # "block" | "function"
sections = ["prelude", "declarations", "main"]
default_section = "main"
prelude_file = "preludes/typed_py_helpers.rs"
file_template = """{{ prelude }}
{{ sections.declarations }}
fn main() {
{{ sections.main | indent(4) }}
}
"""
```

- Placeholders use `{{ ... }}` so literal `{` and `}` in target languages (Rust, JS, C, etc.) do not need escaping.
- `prelude` (inline string) and `prelude_file` (relative to the spec file) provide `{{ prelude }}`. Set `prelude_file = ""` in a child spec to disable an inherited prelude file.

### Mapping Tables

- `[emit.types]`: Maps simple types (`int = "i64"`) and generic templates (`list = "Vec<{{0}}>"`, `dict = "HashMap<{{0}}, {{1}}>"`, using `{{0}}`, `{{1}}`, ..., `{{args}}`).
- `[emit.operators]`: Maps operator strings (`"+"`, `"not"`) using `{{lhs}}`, `{{rhs}}`, `{{op}}`, or `{{operand}}`.
- `[emit.builtins]`: Maps built-in calls. Looks up `"name/arity"` first (e.g. `"range/1"`, `"range/2"`), then `"name"`, with `{{0}}`, `{{1}}`, ..., `{{args}}`.
- `[emit.methods]`: Maps method calls. Looks up `"name/arity"` first, then `"name"`, with `{{receiver}}`, `{{0}}`, `{{1}}`, ..., `{{args}}`.

### `[[emit.rules.<node_kind>]]`

Rules for each AST node kind (or token kind like `STRING`) are checked in order; the first whose `when` guard evaluates to `true` (or has no `when`) is used.

| Field | Description |
| :--- | :--- |
| `when` | Optional boolean guard expression |
| `section` | Optional section name to append rendered output to (returns empty string inline) |
| `scope` | Optional `"push"` or `"function"` — pushes a new lexical scope frame for the duration of the rule |
| `define` | Field name whose raw identifier is added to the active scope |
| `define_list` | Field name of a parameter list (registers each item's `name` field in the active scope) |
| `context` | Pushes a context name (e.g., `"class_body"`) while rendering this rule |
| `template` | Output template using `{{ ... }}` |

### `when` Guard Expressions

- Boolean operators: `and`, `or`, `not`, `(...)`
- Field checks: `exists(field)`, `is_empty(field)`, `is_null(field)`, `field == "val"`, `field != "val"`, `kind(field) == "NodeKind"`
- Length comparisons: `len(field) == N` (also `!=`, `<`, `<=`, `>`, `>=`)
- Scope & context: `scope.is_defined(field)`, `in_context("name")`, `has_context("name")`
- Tables: `has_builtin(field)`, `has_method(field)` (checks both `name/arity` and `name` when `args` exists)

### Template Filters (`{{ expr | filter1 | filter2 }}`)

| Filter | Description |
| :--- | :--- |
| `raw` | Raw text of a token/string without running emit rules |
| `trim` | Trim leading/trailing whitespace |
| `indent(N)` | Indent every non-empty line by `N` spaces |
| `join("sep")` | Emit non-empty list items and join with `"sep"` |
| `map("tpl")` | Render each list item using `$item`, `$item.<field>`, `$item.<field>\|raw`, `$item.<field>\|map_type` |
| `default("val")` | Return `"val"` if the rendered string is empty |
| `map_type` | Recursively resolve a type AST node through `[emit.types]` |
| `emit_op(lhs, rhs)` / `emit_op(operand)` | Expand operator via `[emit.operators]` |
| `builtin(args_field)` | Expand built-in call via `[emit.builtins]` |
| `method(recv_field, args_field)` | Expand method call via `[emit.methods]` |
| `escape_str` | Escape `\`, `"`, `\n`, `\t`, `\r`, `\0` |
| `escape_js_template` | Escape `\`, `` ` ``, `$` for JS template literals |

---

## 6. `[toolchain]`

Optional external commands invoked by `transrcpt build` and `transrcpt run`.

```toml
[toolchain]
format  = ["rustfmt", "{out}"]                  # optional
compile = ["rustc", "--edition", "2021", "{out}", "-o", "{bin}"]  # optional; omit or [] for interpreted targets
run     = ["{bin}"]                             # or ["node", "{out}"]
```

- `{out}` is replaced with the path to the emitted target file.
- `{bin}` is replaced with the compiled output binary path.
