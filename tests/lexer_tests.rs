use std::path::Path;
use transcrpt::lexer::{InterpPart, Lexer};
use transcrpt::spec::{BlockCommentSpec, BlockStyle, LangSpec, LexerSpec, StringSpec};

#[test]
fn lex_indent_dedent_and_newline_suppression() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let lexer = Lexer::new(&spec.lexer).unwrap();
    let src = "if x > 0:\n    y = (\n        1 +\n        2\n    )\nprint(y)\n";
    let tokens = lexer.tokenize(src).unwrap();
    let kinds: Vec<&str> = tokens.iter().map(|t| t.kind.as_str()).collect();
    assert_eq!(
        kinds,
        vec![
            "KEYWORD", "IDENT", "SYMBOL", "INT", "SYMBOL", "NEWLINE",
            "INDENT", "IDENT", "SYMBOL", "SYMBOL", "INT", "SYMBOL", "INT", "SYMBOL", "NEWLINE",
            "DEDENT", "IDENT", "SYMBOL", "IDENT", "SYMBOL", "NEWLINE",
            "EOF"
        ]
    );
}

#[test]
fn lex_inconsistent_unindent_error() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let lexer = Lexer::new(&spec.lexer).unwrap();
    let src = "if True:\n    x = 1\n  y = 2\n";
    let err = lexer.tokenize(src).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("Inconsistent unindent"), "got: {msg}");
}

#[test]
fn lex_fstrings_and_escaped_braces() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let lexer = Lexer::new(&spec.lexer).unwrap();
    let src = "s = f\"hello {{world}} {a + b}!\"\n";
    let tokens = lexer.tokenize(src).unwrap();
    let ftok = tokens.iter().find(|t| t.kind == "FSTRING").unwrap();
    let parts = ftok.interp_parts.as_ref().unwrap();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], InterpPart::Literal("hello {world} ".to_string()));
    match &parts[1] {
        InterpPart::Expr(code, ..) => assert_eq!(code, "a + b"),
        other => panic!("expected Expr, got {other:?}"),
    }
    assert_eq!(parts[2], InterpPart::Literal("!".to_string()));
}

#[test]
fn lex_nested_block_comments_and_custom_idents() {
    let mut lex_spec = LexerSpec {
        block_style: BlockStyle::None,
        significant_newlines: Some(false),
        line_comments: vec!["//".to_string()],
        block_comments: vec![BlockCommentSpec {
            open: "/*".to_string(),
            close: "*/".to_string(),
            nested: true,
        }],
        ident_pattern: "[A-Za-z_][A-Za-z0-9_?!-]*".to_string(),
        keywords: vec!["fn".to_string()],
        symbols: vec!["(".to_string(), ")".to_string()],
        strings: vec![StringSpec {
            kind: "STRING".to_string(),
            open: "\"".to_string(),
            close: "\"".to_string(),
            escape: None,
            multiline: false,
            raw: false,
            interpolated: false,
            interp_open: None,
            interp_close: None,
        }],
        ..Default::default()
    };
    lex_spec.keywords.push("let".to_string());
    let lexer = Lexer::new(&lex_spec).unwrap();
    let src = "/* outer /* inner */ still comment */ fn is-empty? // line\n";
    let tokens = lexer.tokenize(src).unwrap();
    assert_eq!(tokens[0].kind, "KEYWORD");
    assert_eq!(tokens[0].text, "fn");
    assert_eq!(tokens[1].kind, "IDENT");
    assert_eq!(tokens[1].text, "is-empty?");
    assert_eq!(tokens[2].kind, "EOF");
}
