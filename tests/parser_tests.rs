use std::path::Path;
use transrcpt::diagnostic::format_diagnostic;
use transrcpt::parse_source;
use transrcpt::parser::ast::AstValue;
use transrcpt::spec::LangSpec;

#[test]
fn parse_pratt_precedence_and_right_assoc_power() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let ast = parse_source(&spec, "x = 2 ** 3 ** 2 + 1\n").unwrap();
    let AstValue::Node { fields, .. } = ast else {
        panic!("expected program node");
    };
    let AstValue::List(stmts) = &fields["stmts"] else {
        panic!("expected stmts list");
    };
    let AstValue::Node { fields: af, .. } = &stmts[0] else {
        panic!("expected assign node");
    };
    // Root expr should be BinOp(+, BinOp(**, 2, BinOp(**, 3, 2)), 1)
    let AstValue::Node { kind, fields: ef, .. } = &af["value"] else {
        panic!("expected BinOp");
    };
    assert_eq!(kind, "BinOp");
    assert_eq!(ef["op"].raw_text(), Some("+"));
    let AstValue::Node { fields: pf1, .. } = &ef["lhs"] else {
        panic!("expected lhs BinOp");
    };
    assert_eq!(pf1["op"].raw_text(), Some("**"));
    // Right associativity: rhs of outer ** is itself a ** node
    let AstValue::Node { fields: pf2, .. } = &pf1["rhs"] else {
        panic!("expected right-assoc ** node");
    };
    assert_eq!(pf2["op"].raw_text(), Some("**"));
}

#[test]
fn parse_chained_comparison_desugared() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let ast = parse_source(&spec, "ok = 0 <= x < 10\n").unwrap();
    let pretty = ast.pretty_print();
    assert!(pretty.contains("op: \"and\""), "expected desugared 'and':\n{pretty}");
    assert!(pretty.contains("op: \"<=\""), "expected '<=':\n{pretty}");
    assert!(pretty.contains("op: \"<\""), "expected '<':\n{pretty}");
}

#[test]
fn parse_postfix_slice_vs_index_and_method_call() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let ast = parse_source(&spec, "a = xs[1:4]\nb = xs[-1]\nc = s.upper()\n").unwrap();
    let pretty = ast.pretty_print();
    assert!(pretty.contains("Slice {"), "expected Slice:\n{pretty}");
    assert!(pretty.contains("Index {"), "expected Index:\n{pretty}");
    assert!(pretty.contains("MethodCall {"), "expected MethodCall:\n{pretty}");
}

#[test]
fn parse_syntax_error_reports_line_and_caret() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let src = "x: int = 1\ny = (1 + )\n";
    let err = parse_source(&spec, src).unwrap_err();
    let formatted = format_diagnostic(&err, "bad.pyrs", src);
    assert!(formatted.contains("bad.pyrs:2:"), "got:\n{formatted}");
    assert!(formatted.contains("^"), "got:\n{formatted}");
}
