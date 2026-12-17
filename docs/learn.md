# Learn Transcrpt: Build Your Own Language

Welcome! This guide walks you step by step through designing your own programming language with `transcrpt`—starting from zero compiler background and ending with a tested, type-aware transpiler and desktop Playground.

---

## Lesson 1: How a Transpiler Works

When you write code in your custom language and run `transcrpt run`, four clear steps happen behind the scenes:

1. **Lexer (`tokens`)**: Breaks raw text into labeled tokens like `IDENT`, `INT`, `STRING`, `'if'`, `INDENT`, and `NEWLINE`.
2. **Parser (`ast`)**: Groups tokens into a tree of meaning (statements, expressions, functions, types) using rules in your `.toml` file.
3. **Emitter (`emit`)**: Walks that tree and formats target code (Rust, JavaScript, Python, C, Bash) using templates.
4. **Toolchain (`build` / `run`)**: Compiles or executes the generated code and prints output (with source-line hints if the target compiler finds a bug).

You can inspect every stage directly while learning:

```bash
transcrpt tokens py2rs_simple examples/hello.pyrs
transcrpt ast    py2rs_simple examples/hello.pyrs
transcrpt emit   --no-prelude py2rs_simple examples/hello.pyrs
```

---

## Lesson 2: Your First Language in 15 Lines

Create a minimal `.toml` file (`calc.toml`) using Pattern-by-Example rules (`SOURCE => TARGET`):

```toml
[language]
name     = "calc"
from     = ".calc"
to       = ".rs"
blocks   = "indent"
comments = "#"
target   = "rust"

[precedence]
1 = "+ -"
2 = "* /"

[operators]
"+" = "($a + $b)"
"-" = "($a - $b)"
"*" = "($a * $b)"
"/" = "($a / $b)"

[syntax]
say = 'say $args:expr,* => println!("${args | map("{:?}") | join(" ")}", $args);'
set = [
  { when = "new $name", define = "name", rule = "set $name:ident = $val => let mut $name = $val;" },
  { rule = "set $name:ident = $val => $name = $val;" },
]
```

Now write `hello.calc`:

```text
set x = 6 * 7
set x = x + 1
say "answer =", x
```

Inspect the clean Rust output or run it:

```bash
transcrpt emit --no-prelude ./calc.toml hello.calc
transcrpt run ./calc.toml hello.calc
```

Notice how `transcrpt` tracks whether `x` is **new** or **already defined**: the first `set x = ...` becomes `let mut x = ...;`, while the second becomes `x = ...;`!

---

## Lesson 3: Variables, Scopes & Type-Aware Rules

Real languages often emit different target code depending on what type a variable holds. You can record types when defining variables with `define_type` and check them later with `type($var) == '...'` or `has_type($var)`:

```toml
[types]
int = "i64"
str = "String"

[syntax.decl]
when = "new $name"
define = "name"
define_type = "ty"
rule = "var $name:ident : $ty:type = $val => let mut $name: $ty = $val;"

[syntax]
show = [
  { when = "type($x) == 'str'", rule = 'show $x:ident => println!("str: {}", $x);' },
  { rule = 'show $x:ident => println!("num: {}", $x);' },
]
```

### How Scope Lookup Works

- **Current block / function**: Scopes automatically push when entering a function or loop (`scope = "function"` or `scope = "push"`) and pop when leaving.
- **Typed parameters**: Adding `define_list = "params"` on a function rule also records each parameter's `ty` field inside the function's scope automatically.
- **Type checks**: Use `type($x) == 'int'`, `type($x) != 'str'`, or `has_type($x)` inside `when` guards to tailor output by type.

---

## Lesson 4: Operators, Precedence & Custom Expressions

### Operator Precedence & Targets
Precedence tiers go from **lowest number** (loosest binding) to **highest number** (tightest binding):

```toml
[precedence]
1 = "or"
2 = "and"
3 = "prefix not"
4 = "chain == != < <= > >="
5 = "+ -"
6 = "* / %"
7 = "right **"

[operators]
"+"   = "($a + $b)"
"**"  = "($a).pow($b as u32)"
"not" = "(!($a))"
```

### Custom Expressions (`[expressions]`)
Want custom expression forms—like `when $c then $a else $b`, casts like `$x as $t:type`, or suffix try operators like `$x?`—that work anywhere an expression is expected? Put them in `[expressions]`:

```toml
[expressions]
cast_expr   = "$lhs as $ty:type => (($lhs) as $ty)"
try_expr    = "$lhs? => ($lhs)?"
inline_when = "when $cond then $a else $b => (if $cond { $a } else { $b })"
```

- Patterns starting with `$lhs` + a keyword/symbol become **postfix operators** (`$lhs?`, `$lhs as $ty:type`).
- Other patterns become **expression atoms**, usable inside function arguments, math, and assignments.

### Built-in Functions & Methods
```toml
[builtins]
len   = "($1).len() as i64"
clamp = "($1).clamp($2, $3)"

[methods]
upper = "($self).to_uppercase()"
```

---

## Lesson 5: Functions, Blocks, Templates & Clear Error Messages

### Hoisted Functions & Optional Clauses
Use `hoist = true` so functions emit into Rust's top-level `declarations` section above `fn main()`, and `?[...]` for optional parts:

```toml
[syntax]
param = { helper = true, rule = "$name:ident : $ty:type => mut $name: $ty" }

[syntax.fn_def]
hoist = true
scope = "function"
define_list = "params"
label = "function definition"
rule = """
  fn $name:ident($params:param,*) ?[-> $ret:type]:
      $body
  =>
  fn $name($params)?[ -> $ret] {
      $body
  }
"""
```

- Adding **`label = "function definition"`** makes syntax errors much friendlier for users (e.g., `expected function definition`) instead of cryptic raw token names.
- Adding **`helper = true`** marks `param` as reusable inside other rules instead of a top-level statement.

### Unified Filters (`${var | filter}`)
In templates, you can either substitute a plain `$var` or apply formatting filters inside `${...}`:

```toml
print_stmt = 'print($args:expr,*) => println!("${args | map("{:?}") | join(" ")}", $args);'
tuple_lit  = '($items:expr,*) => (${items | join(", ")})'
```

Common filters: `raw`, `map_type`, `join(", ")`, `map("fmt")`, `indent(4)`, `default("0")`, `wrap("pre", "post", "empty")`.

---

## Lesson 6: Testing & Using Transcrpt Studio

### Self-Testing Inside Your Spec (`[[tests]]`)
Add live runnable tests right inside your `.toml` file:

```toml
[[tests]]
name = "basic_math"
input = """
say 2 + 3 * 4
"""
expect_emit = "println!"
expect_stdout = "14"
```

Then run them anytime with one command:

```bash
transcrpt test ./calc.toml
```

### Checking, Auto-Fixing, & Visual Building
- Run `transcrpt lint ./calc.toml` to catch missing rules or typos, and `transcrpt fix ./calc.toml` to repair common issues.
- Open the desktop workbench (`transcrpt studio`):
  - **Playground** (`Ctrl+1`): Edit sample code on the left and inspect clean **Generated Code** (with **Hide prelude** enabled), **Run Output**, **AST**, **Tokens**, or **Lint** on the right.
  - **Language Builder** (`Ctrl+2`): Manage **Overview**, **Syntax Rules** (including reordering up/down and editing rules visually), **Expressions**, **Operators**, **Types**, **Builtins & Methods**, or drop down to **Raw TOML**.
  - Press `Ctrl+T` (or **More → Run Spec Tests**) to run your embedded `[[tests]]` right inside Studio.

---

## Quick-Reference Cheat Sheet

| Goal | What to Write in TOML |
|---|---|
| Language basics & target | `[language]` with `name`, `from`, `to`, `blocks`, `target` |
| Type mapping | `[types]` (`int = "i64"`, `list = "Vec<$1>"`) |
| Operator order & emission | `[precedence]` + `[operators]` (`$a`, `$b`) |
| Statement syntax | `[syntax]` with `'SOURCE => TARGET'` |
| Expression / cast syntax | `[expressions]` (`$lhs as $ty:type => (($lhs) as $ty)`) |
| First vs repeat variable | `when = "new $x"`, `define = "x"` |
| Check recorded variable type | `define_type = "ty"` + `when = "type($x) == 'str'"` |
| Optional section | `?[...]` or `?[if $var: ... | ...]` |
| Filter expression | `${args | map("{:?}") | join(" ")}` |
| Friendlier parse error | `label = "if condition"` |
| Embedded unit tests | `[[tests]]` + `transcrpt test <spec>` |
