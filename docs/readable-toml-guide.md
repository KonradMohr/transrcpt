# Readable TOML Guide (Pattern-by-Example)

`transcrpt` specs can be written using a concise **Pattern-by-Example** TOML syntax (`SOURCE => TARGET`) instead of hundreds of lines of verbose AST node definitions and regexes. See [specs/py2rs_simple.toml](specs/py2rs_simple.toml) for a ~130-line working Python-to-Rust spec that compiles and matches `python3`.

All classic (v1) TOML fields (`[[tokens.rules]]`, `[grammar.rules]`, `[emit.rules]`, etc.) still work unchanged, and both styles can be mixed freely in the same `.toml` file.

---

## 1. Quick Start (~25 lines)

```toml
[language]
name = "py2rs_mini"
version = "0.1.0"
from = ".pyrs"
to = ".rs"
blocks = "indent"
comments = "#"
target = "rust"
description = "Minimal custom language compiled to Rust"

[precedence]
1 = "== !="
2 = "+ -"
3 = "* /"

[operators]
"+"  = "($a + $b)"
"-"  = "($a - $b)"
"*"  = "($a * $b)"
"/"  = "($a / $b)"
"==" = "($a == $b)"
"!=" = "($a != $b)"

[syntax]
print_stmt = 'print($args:expr,*) => println!("{{ args | map("{:?}") | join(" ") }}", $args);'
let_stmt = [
  { when = "new $name", define = "name", rule = "let $name:ident = $value => let mut $name = $value;" },
  { rule = "let $name:ident = $value => $name = $value;" },
]
```

---

## 2. Top-Level Sections

### `[language]`
Replaces separate `[meta]`, `[lexer]`, and `[emit]` headers for common settings:

- `name` — spec name (used by `transcrpt run <name> ...`)
- `version` — spec version string (default `"0.1.0"`)
- `from` / `to` — source and target extensions (e.g. `".pyrs"`, `".rs"`)
- `blocks` — `"indent"` (Python-style `INDENT`/`DEDENT`/`NEWLINE`), `"braces"`, `"end"` / `"keywords"`, or `"none"`
- `comments` — line comment prefix string or array (e.g. `"#"` or `["//", "/*..*/"]`)
- `strings` — quote styles such as `['"', "'", 'f"']`
- `target` — preset target toolchain (`"rust"`, `"js"`, `"node"`, `"python"`, `"c"`, `"bash"`, etc.)
- `prelude` or `prelude_files` — target prelude file path(s) emitted at the top of output
- `description` — short summary shown in `transcrpt spec info` and Transcrpt Studio

### `[types]`
Maps source type names (including parameterized types with `$1`, `$2`) to target types:

```toml
[types]
int   = "i64"
float = "f64"
str   = "String"
bool  = "bool"
None  = "()"
list  = "Vec<$1>"
dict  = "HashMap<$1, $2>"
```

### `[precedence]` & `[operators]`
Numbered precedence levels (lowest integer binds loosest) with optional `prefix`, `chain`, or `right` modifiers, plus emit templates using `$a` and `$b` (`$a` for unary `prefix`):

```toml
[precedence]
1 = "or"
2 = "and"
3 = "prefix not"
4 = "chain == != <= >= < > in 'not in'"
5 = "+ -"
6 = "* / // %"
7 = "right **"

[operators]
"+"   = "py_add(($a).clone(), ($b).clone())"
"**"  = "py_pow($a, $b)"
"not" = "(!py_truthy(&($a)))"
```

### `[builtins]` & `[methods]`
Map builtin functions and method calls cleanly without writing custom grammar rules:

```toml
[builtins]
print = "py_print!($args)"
len   = "py_len(&($1))"
range = [
  "($1)         => py_range1($1)",
  "($1, $2)     => py_range2($1, $2)",
  "($1, $2, $3) => py_range3($1, $2, $3)",
]

[methods]
append = "($self).push(($1).clone())"
upper  = "($self).to_uppercase()"
```

---

## 3. `[syntax]` Pattern-by-Example Rules

Each named entry in `[syntax]` defines a statement or helper rule in `SOURCE => TARGET` form (declaration order is preserved, so put more specific patterns/variants first):

```toml
[syntax]
fn_def = { hoist = true, scope = "function", define_list = "params", rule = """
  def $name:ident($params:param,*) ?[-> $ret:type]:
      $body
  =>
  fn $name($params)?[ -> $ret] {
      $body?[if $ret:
      Default::default()]
  }
""" }

while_stmt = """
  while $cond:
      $body
  =>
  while py_truthy(&($cond)) {
      $body
  }
"""
```

### Capture Placeholders

| Placeholder | Matches |
|---|---|
| `$name` | Any expression (or indented/braced statement body block inside a block rule) |
| `$name:ident` | Identifier token |
| `$name:type` | Type annotation (`int`, `list[T]`, etc.) |
| `$name:int` / `$name:str` | Integer or string literal |
| `$name:rule` | Named `[syntax]` helper rule (e.g., `$params:param`, `$elifs:elif*`) |
| `$name:rule,*` | Comma-separated repetition of `rule` (0 or more) |
| `$name:rule,+` | Comma-separated repetition of `rule` (1 or more) |
| `$name:expr,*` | Comma-separated expression list |

### Optional Clauses: `?[...]` and `?[if $var: ...]`

- On the **source** side, `?[...]` makes that token sequence optional: `?[-> $ret:type]`, `?[else:\n$else]`, or `return ?[$val]`.
- On the **target** side, `?[...]` emits its content only when its captured variable(s) are present, and `?[if $var: ...]` checks `$var` explicitly to emit fallback text such as a default return value.

### Rule Metadata Keys

| Key | Purpose |
|---|---|
| `helper = true` | Exclude rule from top-level statement choices (use only when referenced like `$p:param`) |
| `hoist = true` | Emit into `declarations` section above `main` |
| `scope = "function"` / `"push"` | Open a lexical variable scope (`function` or block `push`) |
| `define = "name"` / `define_list = "params"` | Register captured identifier(s) as defined in current scope |
| `when = "new $name"` / `"has $var"` / `"not $flag"` | Plain-English scope/field guard for multi-variant rules |

---

## 4. Includes, Shorthand Rules, Filters & Inline `{% if %}`

### `include = [...]`
Merge shared rules from other `.toml` files (paths resolve relative to the current spec file):

```toml
include = ["base_types.toml"]
```

### `[emit.rules]` Shorthand, `wrap`, and Inline `{% if %}`
In classic `[emit.rules]`, you can write direct string templates or single-variant tables instead of full `[[emit.rules.<name>.variants]]` blocks, and use inline `{% if %}` or `wrap`:

```toml
[emit.rules]
return_stmt = "return{{ value | wrap(\" \", \"\", \"\") }};"
if_stmt = "{% if has_else %}if {{ cond }} { {{ then_body }} } else { {{ else_body }} }{% else %}if {{ cond }} { {{ then_body }} }{% endif %}"
```
