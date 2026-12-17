# Creating a Custom Language with `transcrpt`

This guide walks through building a custom language from scratch—a small statically typed imperative language called **`tiny`** that compiles to **Rust**—and installing it globally so you can run `transcrpt run tiny hello.tiny` from anywhere.

---

## Step 1: Scaffold a Starter Spec

Use `transcrpt spec new` (or `transcrpt init`) to generate a working starter TOML file:

```bash
transcrpt spec new tiny --source-ext .tiny --target-ext .rs
# or extend an existing spec:
transcrpt spec new my_py --extends py2js
# or import an existing .toml file:
transcrpt spec add ./path/to/custom.toml
```

This creates `~/.config/transcrpt/specs/tiny.toml` and automatically registers `tiny` on `transcrpt`'s search path. Verify and manage your specs:

```bash
transcrpt spec list
transcrpt spec info tiny
transcrpt spec use tiny
transcrpt check tiny
```

---

## Step 2: Design the Syntax

Suppose we want `tiny` to look like this:

```text
fn add(a: int, b: int) -> int {
    return a + b;
}

let x = add(10, 20);
if x > 20 {
    print("big:", x);
} else {
    print("small:", x);
}
```

Notice the key syntactic traits:
- **Brace-delimited blocks** (`{ ... }`), semicolons `;`, and `//` line comments (`block_style = "braces"`).
- **`fn` declarations** hoisted outside `main()`.
- **Expression precedence** (`*`, `/` tighter than `+`, `-` tighter than `>`).
- **`let` vs reassignment** tracked via lexical scope.

---

## Step 3: Write `~/.config/transcrpt/specs/tiny.toml`

```toml
[meta]
name = "tiny"
version = "0.1.0"
source_ext = ".tiny"
target_ext = ".rs"
description = "Minimal brace-delimited language transpiled to Rust"

[lexer]
block_style = "braces"
significant_newlines = false
line_comments = ["//"]
ident_pattern = "[A-Za-z_][A-Za-z0-9_]*"
keywords = ["fn", "let", "if", "else", "return", "print", "true", "false"]
symbols = ["->", "==", "!=", "<=", ">=", "+", "-", "*", "/", "<", ">", "=", "(", ")", "{", "}", ":", ",", ";"]

[[lexer.strings]]
kind = "STRING"
open = "\""
close = "\""

[[lexer.numbers]]
kind = "INT"
pattern = "\\d+"

[grammar]
entry = "program"

[grammar.rules]
program     = "stmts:stmt* EOF"
stmt        = { pattern = "fn_def | if_stmt | return_stmt | print_stmt | let_stmt | assign_stmt | expr_stmt", transparent = true }
block       = { pattern = "'{' stmts:stmt* '}'", transparent = true }

fn_def      = "'fn' name:IDENT '(' params:sep(param, ',') ')' ret:('->' type_expr)? body:block"
param       = "name:IDENT ':' ty:type_expr"
type_expr   = { pattern = "name:IDENT", transparent = true }

if_stmt     = "'if' cond:expr then:block else_body:else_clause?"
else_clause = "'else' body:block"
return_stmt = "'return' value:expr? ';'"
print_stmt  = "'print' '(' args:sep(expr, ',') ')' ';'"
let_stmt    = "'let' name:IDENT '=' value:expr ';'"
assign_stmt = "name:IDENT '=' !'=' value:expr ';'"
expr_stmt   = "expr:expr ';'"

paren_expr  = { pattern = "'(' inner:expr ')'", transparent = true }
str_lit     = "val:STRING"
int_lit     = "val:INT"
bool_lit    = "val:('true' | 'false')"
ident_expr  = { pattern = "name:IDENT", transparent = true }

[grammar.expressions]
rule_name = "expr"
atoms = ["paren_expr", "str_lit", "int_lit", "bool_lit", "ident_expr"]
prefix = [{ op = "-", prec = 80, node = "UnaryOp" }]
infix = [
  { op = "*",  prec = 70, assoc = "left", node = "BinOp" },
  { op = "/",  prec = 70, assoc = "left", node = "BinOp" },
  { op = "+",  prec = 60, assoc = "left", node = "BinOp" },
  { op = "-",  prec = 60, assoc = "left", node = "BinOp" },
  { op = "==", prec = 40, assoc = "left", node = "BinOp" },
  { op = "!=", prec = 40, assoc = "left", node = "BinOp" },
  { op = "<=", prec = 40, assoc = "left", node = "BinOp" },
  { op = ">=", prec = 40, assoc = "left", node = "BinOp" },
  { op = "<",  prec = 40, assoc = "left", node = "BinOp" },
  { op = ">",  prec = 40, assoc = "left", node = "BinOp" },
]
postfix = [
  { kind = "call", prec = 90, open = "(", close = ")", sep = ",", node = "Call" },
]

[emit]
scope_mode = "block"
sections = ["declarations", "main"]
default_section = "main"
file_template = """#![allow(unused_variables, unused_mut, dead_code)]
{{ sections.declarations }}

fn main() {
{{ sections.main | indent(4) }}
}
"""

[emit.types]
int = "i64"
str = "String"
bool = "bool"

[emit.operators]
"+" = "({{lhs}} + {{rhs}})"
"-" = "({{lhs}} - {{rhs}})"
"*" = "({{lhs}} * {{rhs}})"
"/" = "({{lhs}} / {{rhs}})"
"==" = "({{lhs}} == {{rhs}})"
"!=" = "({{lhs}} != {{rhs}})"
"<=" = "({{lhs}} <= {{rhs}})"
">=" = "({{lhs}} >= {{rhs}})"
"<" = "({{lhs}} < {{rhs}})"
">" = "({{lhs}} > {{rhs}})"

[[emit.rules.program]]
template = "{{ stmts }}"

[[emit.rules.fn_def]]
when = "exists(ret)"
section = "declarations"
scope = "function"
define_list = "params"
template = """fn {{ name | raw }}({{ params | map("$item.name|raw: $item.ty|map_type") | join(", ") }}) -> {{ ret | map_type }} {
{{ body | indent(4) }}
}"""

[[emit.rules.fn_def]]
section = "declarations"
scope = "function"
define_list = "params"
template = """fn {{ name | raw }}({{ params | map("$item.name|raw: $item.ty|map_type") | join(", ") }}) {
{{ body | indent(4) }}
}"""

[[emit.rules.if_stmt]]
scope = "push"
template = """if {{ cond }} {
{{ then | indent(4) }}
}{{ else_body }}"""

[[emit.rules.else_clause]]
scope = "push"
template = """ else {
{{ body | indent(4) }}
}"""

[[emit.rules.return_stmt]]
when = "exists(value)"
template = "return {{ value }};"

[[emit.rules.return_stmt]]
template = "return;"

[[emit.rules.print_stmt]]
template = "println!(\"{{ args | map(\"{}\") | join(\" \") }}\", {{ args | join(\", \") }});"

[[emit.rules.let_stmt]]
define = "name"
template = "let mut {{ name | raw }} = {{ value }};"

[[emit.rules.assign_stmt]]
template = "{{ name | raw }} = {{ value }};"

[[emit.rules.expr_stmt]]
template = "{{ expr }};"

[[emit.rules.Call]]
template = "{{ callee }}({{ args | join(\", \") }})"

[[emit.rules.BinOp]]
template = "{{ op | emit_op(lhs, rhs) }}"

[[emit.rules.UnaryOp]]
template = "(-({{ operand }}))"

[[emit.rules.str_lit]]
template = "\"{{ val | raw | escape_str }}\".to_string()"

[[emit.rules.int_lit]]
template = "{{ val | raw }}i64"

[[emit.rules.bool_lit]]
template = "{{ val | raw }}"

[toolchain]
compile = ["rustc", "--edition", "2021", "{out}", "-o", "{bin}"]
run = ["{bin}"]
```

---

## Step 4: Debug & Run Step-by-Step

Save your test program to `hello.tiny` and inspect every stage of the pipeline:

```bash
transcrpt check tiny
transcrpt lint tiny
transcrpt fix tiny --dry-run
transcrpt tokens tiny hello.tiny
transcrpt ast tiny hello.tiny
transcrpt emit tiny hello.tiny
transcrpt lint tiny hello.tiny
transcrpt fix tiny hello.tiny --dry-run
transcrpt run tiny hello.tiny
```

### Tips for Authoring Specs

1. **Order alternatives from most specific to least specific** in PEG choices (e.g., `let_stmt | assign_stmt | expr_stmt`, `method_call` before `attr`, `slice` before `index`).
2. **Sort multi-character symbols before single-character ones** (`symbols` is automatically sorted longest-first by the lexer, and `numbers` are tried in TOML declaration order—put floats before integers).
3. **Use `transparent = true`** on wrapper rules (`stmt`, `block`, `paren_expr`, `ident_expr`) so you don't need boilerplate emit rules for passthrough nodes.
4. **Use `extends`** when targeting a second backend for the same syntax—override `[meta]`, `[emit]`, and `[toolchain]` while keeping `[lexer]`, `[grammar]`, and `[[transforms]]` intact.
