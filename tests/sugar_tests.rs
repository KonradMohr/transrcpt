use std::path::Path;
use std::process::Command;

use transcrpt::corrector::spec_lint::lint_spec;
use transcrpt::corrector::Severity;
use transcrpt::spec::LangSpec;
use transcrpt::toolchain::{compile_output, run_target, TempWorkdir};
use transcrpt::transpile_str;

#[test]
fn py2rs_simple_sugar_spec_lints_cleanly_and_matches_python3() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs_simple.toml")).unwrap();
    let issues = lint_spec(&spec);
    let errors: Vec<_> = issues
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "py2rs_simple lint errors: {errors:#?}");

    let py_out = Command::new("python3")
        .arg("examples/hello.pyrs")
        .output()
        .unwrap();
    assert!(py_out.status.success());
    let expected = String::from_utf8(py_out.stdout).unwrap();

    let source = std::fs::read_to_string("examples/hello.pyrs").unwrap();
    let emitted = transpile_str(&spec, &source).unwrap();

    let work = TempWorkdir::new("transcrpt_sugar_e2e").unwrap();
    let rs_file = work.dir.join("out.rs");
    let bin_file = work.dir.join("prog");
    std::fs::write(&rs_file, emitted).unwrap();
    compile_output(&spec.toolchain, &rs_file, &bin_file).unwrap();
    let rs_out = run_target(&spec.toolchain, &rs_file, &bin_file).unwrap();
    let actual = String::from_utf8(rs_out.stdout).unwrap();

    assert_eq!(actual, expected);
}

#[test]
fn inline_if_wrap_shorthand_and_include_work() {
    let work = TempWorkdir::new("transcrpt_v2_features").unwrap();
    let part_path = work.dir.join("types_part.toml");
    std::fs::write(
        &part_path,
        r#"[emit.types]
int = "i64"
"#,
    )
    .unwrap();

    let main_path = work.dir.join("mini.toml");
    std::fs::write(
        &main_path,
        r#"include = ["types_part.toml"]

[meta]
name = "mini"
version = "0.1.0"
source_ext = ".mn"
target_ext = ".rs"

[lexer]
keywords = ["fn"]
symbols = ["(", ")", ":"]

[grammar]
entry = "program"

[grammar.rules]
program = "items:fn_decl* EOF"
fn_decl = "'fn' name:IDENT '(' ')' ret:(':' IDENT)? ';'"

[emit]
sections = ["main"]
default_section = "main"
file_template = "fn main() {\n{{ sections.main }}\n}"

[emit.rules]
program = "{{ items }}"
fn_decl = "fn {{ name | raw }}(){% if exists(ret) %} -> {{ ret | map_type }}{% endif %}{{ ret | wrap(\" /* ret: \", \" */\", \"\") }} {}"
"#,
    )
    .unwrap();

    // Update grammar to allow ';'
    let mut s = std::fs::read_to_string(&main_path).unwrap();
    s = s.replace("[\"(\", \")\", \":\"]", "[\"(\", \")\", \":\", \";\"]");
    std::fs::write(&main_path, s).unwrap();

    let spec = LangSpec::from_file(&main_path).unwrap();
    let out = transpile_str(&spec, "fn a(); fn b(): int;").unwrap();
    assert!(out.contains("fn a() {}"), "got:\n{out}");
    assert!(out.contains("fn b() -> i64 /* ret: int */ {}"), "got:\n{out}");
}

#[test]
fn type_aware_scope_expressions_dollar_filters_and_labels_work() {
    let spec_src = r##"
[language]
name = "flex_demo"
from = ".fx"
to = ".rs"
blocks = "indent"
comments = "#"
target = "rust"

[types]
int = "i64"
str = "String"

[precedence]
1 = "+ -"

[operators]
"+" = "($a + $b)"

[expressions]
cast_expr = "$lhs as $ty:type => (($lhs) as $ty)"
try_expr = "$lhs? => ($lhs)?"
when_expr = "when $cond then $a else $b => (if $cond { $a } else { $b })"

[syntax]
show = [
  { when = "type($x) == 'str'", rule = 'show $x:ident => println!("str: {}", $x);' },
  { rule = 'show $x:ident => println!("other: {}", $x);' },
]

pack = 'pack($items:expr,*) => (${items | join(", ")});'

[syntax.decl]
when = "new $name"
define = "name"
define_type = "ty"
label = "variable declaration"
rule = "let $name:ident : $ty:type = $val => let mut $name: $ty = $val;"
"##;

    let spec = LangSpec::from_str_in_dir(spec_src, Path::new(".")).unwrap();
    let code = r#"
let name : str = "ada"
let count : int = 5
show name
show count
pack(when 1 then 10 else 20, count as int, count?)
"#;
    let emitted = transpile_str(&spec, code).unwrap();
    assert!(emitted.contains("let mut name: String = \"ada\".to_string();"), "got:\n{emitted}");
    assert!(emitted.contains("println!(\"str: {}\", name);"), "got:\n{emitted}");
    assert!(emitted.contains("println!(\"other: {}\", count);"), "got:\n{emitted}");
    assert!(emitted.contains("((if 1i64 { 10i64 } else { 20i64 }), ((count) as i64), (count)?);"), "got:\n{emitted}");

    // Verify friendly parse error label is surfaced on invalid statement
    let err = transpile_str(&spec, "let 123\n").unwrap_err().to_string();
    assert!(err.contains("variable declaration"), "expected label in parse error, got: {err}");
}

#[test]
fn cli_test_and_learn_docs_work() {
    let bin = env!("CARGO_BIN_EXE_transcrpt");

    let test_out = Command::new(bin)
        .args(["test", "py2rs_simple"])
        .output()
        .unwrap();
    assert!(
        test_out.status.success(),
        "transcrpt test failed:\n{}\n{}",
        String::from_utf8_lossy(&test_out.stdout),
        String::from_utf8_lossy(&test_out.stderr)
    );
    let stdout = String::from_utf8(test_out.stdout).unwrap();
    assert!(stdout.contains("[PASS] arithmetic_and_print"), "got:\n{stdout}");
    assert!(stdout.contains("[PASS] function_and_loop"), "got:\n{stdout}");

    let learn = Command::new(bin)
        .args(["docs", "--plain", "learn"])
        .output()
        .unwrap();
    assert!(learn.status.success());
    let learn_text = String::from_utf8(learn.stdout).unwrap();
    assert!(learn_text.contains("# Learn Transcrpt"));
    assert!(learn_text.contains("## Lesson 1:"));

    let html = transcrpt::docs_site::build_html_docs();
    assert!(html.contains("Learn Transcrpt"));
}
