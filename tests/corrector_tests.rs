use std::path::Path;

use transcrpt::corrector::source_fix::correct_source;
use transcrpt::corrector::spec_lint::{fix_spec_text, lint_spec};
use transcrpt::corrector::Severity;
use transcrpt::spec::LangSpec;
use transcrpt::toolchain::TempWorkdir;
use transcrpt::transpile_str;

#[test]
fn bundled_specs_pass_lint_with_zero_errors() {
    for path in [
        "specs/py2rs.toml",
        "specs/py2js.toml",
        "specs/lisp2rs.toml",
    ] {
        let spec = LangSpec::from_file(Path::new(path)).unwrap();
        let issues = lint_spec(&spec);
        let errors: Vec<_> = issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .collect();
        assert!(
            errors.is_empty(),
            "Spec '{path}' had lint errors: {errors:#?}"
        );
    }
}

#[test]
fn spec_linter_and_fixer_repair_broken_spec() {
    let broken_toml = r#"[meta]
name = "broken"
version = "0.1.0"
source_ext = ".brk"
target_ext = ".rs"

[lexer]
block_style = "none"
significant_newlines = false
keywords = ["let"]
symbols = ["=", "(", ")"]

[[lexer.numbers]]
kind = "INT"
pattern = "\\d+"

[grammar]
entry = "program"

[grammar.rules]
program  = "stmts:stmt* EOF"
stmt     = { pattern = "let_stmt | expr_stmt", transparent = true }
let_stmt = "'let' name:IDENT '=' value:exrp ';'"
expr_stmt = "expr:expr ';'"
int_lit  = "val:INT"
ident_expr = { pattern = "name:IDENT", transparent = true }

[grammar.expressions]
rule_name = "expr"
atoms = ["int_lit", "ident_expr"]
infix = [{ op = "+", prec = 50, assoc = "left", node = "BinOp" }]

[emit]
sections = ["main"]
default_section = "main"
file_template = "{{ sections.main | indnt(4) }}"

[[emit.rules.program]]
template = "{{ stmts }}"

[[emit.rules.let_stmt]]
template = "let {{ name | raw }} = {{ value }};"

[[emit.rules.expr_stmt]]
template = "{{ expr }};"

[[emit.rules.int_lit]]
template = "{{ val | raw }}"
"#;

    let work = TempWorkdir::new("transcrpt_spec_fix_test").unwrap();
    let spec_path = work.dir.join("broken.toml");
    std::fs::write(&spec_path, broken_toml).unwrap();
    let spec = LangSpec::from_file(&spec_path).unwrap();

    let issues = lint_spec(&spec);
    assert!(issues.iter().any(|i| i.code == "S002"), "expected S002 undefined rule: {issues:#?}");
    assert!(issues.iter().any(|i| i.code == "S003"), "expected S003 missing symbol: {issues:#?}");
    assert!(issues.iter().any(|i| i.code == "S005"), "expected S005 missing emit rule: {issues:#?}");
    assert!(issues.iter().any(|i| i.code == "S007"), "expected S007 filter typo: {issues:#?}");

    let (fixed_toml, applied) = fix_spec_text(broken_toml, &spec);
    assert!(!applied.is_empty(), "expected fixes to be applied");
    std::fs::write(&spec_path, &fixed_toml).unwrap();

    let fixed_spec = LangSpec::from_file(&spec_path).unwrap();
    let remaining_errors: Vec<_> = lint_spec(&fixed_spec)
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(
        remaining_errors.is_empty(),
        "Expected 0 errors after fix_spec_text, got: {remaining_errors:#?}\nFixed TOML:\n{fixed_toml}"
    );
}

#[test]
fn source_corrector_fixes_py2rs_typos_missing_tokens_and_indent() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let broken = "\
dfe add(a: int, b: int) -> int
return a + b

x: int = 10
if x = 10:
    print(\"ok\")
";
    let report = correct_source(&spec, broken);
    assert!(
        report.remaining_error.is_none(),
        "Expected source to be fully repaired, err: {:?}\nCorrected:\n{}",
        report.remaining_error,
        report.corrected
    );
    assert!(report.fixes.len() >= 4, "fixes: {:?}", report.fixes);
    assert!(report.corrected.contains("def add(a: int, b: int) -> int:"));
    assert!(report.corrected.contains("    return a + b"));
    assert!(report.corrected.contains("if x == 10:"));
    // Must actually transpile cleanly!
    transpile_str(&spec, &report.corrected).unwrap();
}

#[test]
fn source_corrector_fixes_unterminated_string_and_inconsistent_unindent() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let broken = "\
if True:
    msg: str = \"hello
  print(msg)
";
    let report = correct_source(&spec, broken);
    assert!(
        report.remaining_error.is_none(),
        "Expected repair, got: {:?}\nCorrected:\n{}",
        report.remaining_error,
        report.corrected
    );
    assert!(report.corrected.contains("\"hello\""));
    transpile_str(&spec, &report.corrected).unwrap();
}

#[test]
fn source_corrector_fixes_lisp_missing_paren_and_keyword_typo() {
    let spec = LangSpec::from_file(Path::new("specs/lisp2rs.toml")).unwrap();
    let broken = "(dfen inc ((x int)) int (+ x 1)\n(println (inc 5))\n";
    let report = correct_source(&spec, broken);
    assert!(
        report.remaining_error.is_none(),
        "Expected lisp repair, got: {:?}\nCorrected:\n{}",
        report.remaining_error,
        report.corrected
    );
    assert!(report.corrected.contains("(defn inc"));
    transpile_str(&spec, &report.corrected).unwrap();
}

#[test]
fn source_corrector_leaves_valid_source_untouched() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let valid = std::fs::read_to_string("examples/hello.pyrs").unwrap();
    let report = correct_source(&spec, &valid);
    assert!(report.fixes.is_empty());
    assert!(report.remaining_error.is_none());
    assert_eq!(report.corrected, valid);
}
