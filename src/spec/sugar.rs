use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use regex::Regex;
use toml::map::Map;
use toml::Value;

use crate::diagnostic::TranspileError;

pub fn is_sugar_spec(val: &Value) -> bool {
    val.get("language").is_some()
        || val.get("syntax").is_some()
        || val.get("precedence").is_some()
        || val.get("expressions").is_some()
}

pub fn desugar_toml(raw: Value, spec_dir: &Path) -> Result<Value, TranspileError> {
    let mut root = match raw {
        Value::Table(t) => t,
        _ => return Err(TranspileError::Spec("Spec root must be a TOML table".into())),
    };

    let mut meta_tbl = ensure_table(&mut root, "meta");
    let mut lexer_tbl = ensure_table(&mut root, "lexer");
    let mut grammar_tbl = ensure_table(&mut root, "grammar");
    let mut rules_tbl = match grammar_tbl.remove("rules") {
        Some(Value::Table(t)) => t,
        _ => Map::new(),
    };
    let mut expr_tbl = match grammar_tbl.remove("expressions") {
        Some(Value::Table(t)) => t,
        _ => Map::new(),
    };
    let mut transforms_arr = match root.remove("transforms") {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    };
    let mut emit_tbl = ensure_table(&mut root, "emit");
    let mut emit_rules_tbl = match emit_tbl.remove("rules") {
        Some(Value::Table(t)) => t,
        _ => Map::new(),
    };
    let mut toolchain_tbl = ensure_table(&mut root, "toolchain");

    let mut keywords: Vec<String> = get_string_array(&lexer_tbl, "keywords");
    let mut symbols: Vec<String> = get_string_array(&lexer_tbl, "symbols");
    let mut target_kind = String::new();
    let mut blocks_mode = String::from("none");
    let mut has_prelude = emit_tbl.contains_key("prelude") || emit_tbl.contains_key("prelude_file");
    let mut has_fstring = false;

    // 1. [language] -> [meta], [lexer], [emit], [toolchain]
    if let Some(Value::Table(lang)) = root.remove("language") {
        if let Some(v) = lang.get("name") {
            meta_tbl.entry("name").or_insert_with(|| v.clone());
        }
        meta_tbl
            .entry("version")
            .or_insert_with(|| lang.get("version").cloned().unwrap_or_else(|| Value::String("0.1.0".into())));
        if let Some(v) = lang.get("from") {
            meta_tbl.entry("source_ext").or_insert_with(|| v.clone());
        }
        if let Some(v) = lang.get("to") {
            meta_tbl.entry("target_ext").or_insert_with(|| v.clone());
        }
        if let Some(v) = lang.get("description") {
            meta_tbl.entry("description").or_insert_with(|| v.clone());
        }

        if let Some(b) = lang.get("blocks").and_then(|v| v.as_str()) {
            blocks_mode = b.to_string();
            match b {
                "indent" => {
                    lexer_tbl.entry("block_style").or_insert_with(|| Value::String("indent".into()));
                    lexer_tbl.entry("significant_newlines").or_insert(Value::Boolean(true));
                    lexer_tbl.entry("indent_suppress_delimiters").or_insert_with(|| {
                        Value::Array(vec![
                            Value::Array(vec![Value::String("(".into()), Value::String(")".into())]),
                            Value::Array(vec![Value::String("[".into()), Value::String("]".into())]),
                            Value::Array(vec![Value::String("{".into()), Value::String("}".into())]),
                        ])
                    });
                }
                "braces" => {
                    lexer_tbl.entry("block_style").or_insert_with(|| Value::String("braces".into()));
                    lexer_tbl.entry("significant_newlines").or_insert(Value::Boolean(false));
                }
                "end" | "keywords" => {
                    lexer_tbl.entry("block_style").or_insert_with(|| Value::String("keywords".into()));
                    lexer_tbl.entry("significant_newlines").or_insert(Value::Boolean(true));
                }
                _ => {
                    lexer_tbl.entry("block_style").or_insert_with(|| Value::String("none".into()));
                    lexer_tbl.entry("significant_newlines").or_insert(Value::Boolean(false));
                }
            }
        }

        // Comments
        if let Some(cval) = lang.get("comments") {
            let arr = match cval {
                Value::String(s) => vec![Value::String(s.clone())],
                Value::Array(a) => a.clone(),
                _ => Vec::new(),
            };
            if !arr.is_empty() {
                lexer_tbl.entry("line_comments").or_insert(Value::Array(arr));
            }
        } else if !lexer_tbl.contains_key("line_comments") {
            let def_comment = match blocks_mode.as_str() {
                "braces" => "//",
                "lisp" => ";",
                _ => "#",
            };
            lexer_tbl.insert("line_comments".into(), Value::Array(vec![Value::String(def_comment.into())]));
        }

        // Strings
        if !lexer_tbl.contains_key("strings") {
            let strs = match lang.get("strings") {
                Some(Value::Array(a)) => a
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect::<Vec<_>>(),
                _ => vec!["\"".into(), "'".into()],
            };
            let mut str_specs = Vec::new();
            for st in strs {
                let mut tbl = Map::new();
                match st.as_str() {
                    "f\"" => {
                        has_fstring = true;
                        tbl.insert("kind".into(), Value::String("FSTRING".into()));
                        tbl.insert("open".into(), Value::String("f\"".into()));
                        tbl.insert("close".into(), Value::String("\"".into()));
                        tbl.insert("interpolated".into(), Value::Boolean(true));
                    }
                    "f'" => {
                        has_fstring = true;
                        tbl.insert("kind".into(), Value::String("FSTRING".into()));
                        tbl.insert("open".into(), Value::String("f'".into()));
                        tbl.insert("close".into(), Value::String("'".into()));
                        tbl.insert("interpolated".into(), Value::Boolean(true));
                    }
                    "\"\"\"" => {
                        tbl.insert("kind".into(), Value::String("STRING".into()));
                        tbl.insert("open".into(), Value::String("\"\"\"".into()));
                        tbl.insert("close".into(), Value::String("\"\"\"".into()));
                        tbl.insert("multiline".into(), Value::Boolean(true));
                    }
                    "'''" => {
                        tbl.insert("kind".into(), Value::String("STRING".into()));
                        tbl.insert("open".into(), Value::String("'''".into()));
                        tbl.insert("close".into(), Value::String("'''".into()));
                        tbl.insert("multiline".into(), Value::Boolean(true));
                    }
                    "\"" => {
                        tbl.insert("kind".into(), Value::String("STRING".into()));
                        tbl.insert("open".into(), Value::String("\"".into()));
                        tbl.insert("close".into(), Value::String("\"".into()));
                    }
                    "'" => {
                        tbl.insert("kind".into(), Value::String("STRING".into()));
                        tbl.insert("open".into(), Value::String("'".into()));
                        tbl.insert("close".into(), Value::String("'".into()));
                    }
                    other => {
                        tbl.insert("kind".into(), Value::String("STRING".into()));
                        tbl.insert("open".into(), Value::String(other.into()));
                        tbl.insert("close".into(), Value::String(other.into()));
                    }
                }
                str_specs.push(Value::Table(tbl));
            }
            lexer_tbl.insert("strings".into(), Value::Array(str_specs));
        }

        // Numbers
        if !lexer_tbl.contains_key("numbers") {
            let mut float_tbl = Map::new();
            float_tbl.insert("kind".into(), Value::String("FLOAT".into()));
            float_tbl.insert("pattern".into(), Value::String(r"\d+\.\d+(?:[eE][+-]?\d+)?".into()));
            let mut int_tbl = Map::new();
            int_tbl.insert("kind".into(), Value::String("INT".into()));
            int_tbl.insert("pattern".into(), Value::String(r"\d+".into()));
            lexer_tbl.insert("numbers".into(), Value::Array(vec![Value::Table(float_tbl), Value::Table(int_tbl)]));
        }

        // Prelude / prelude_files
        if let Some(Value::String(p)) = lang.get("prelude") {
            has_prelude = true;
            let looks_like_file = p.ends_with(".rs")
                || p.ends_with(".js")
                || p.ends_with(".sh")
                || p.ends_with(".py")
                || p.ends_with(".c")
                || spec_dir.join(p).is_file();
            if looks_like_file {
                emit_tbl.entry("prelude_file").or_insert_with(|| Value::String(p.clone()));
            } else {
                emit_tbl.entry("prelude").or_insert_with(|| Value::String(p.clone()));
            }
        }
        if let Some(Value::Array(pfiles)) = lang.get("prelude_files") {
            has_prelude = true;
            emit_tbl.entry("prelude_files").or_insert_with(|| Value::Array(pfiles.clone()));
        }

        if let Some(t) = lang.get("target").and_then(|v| v.as_str()) {
            target_kind = t.to_string();
        }
    }

    // Apply target defaults (sections, file_template, toolchain, literal emit rules)
    apply_target_defaults(
        &target_kind,
        has_prelude,
        has_fstring,
        &mut emit_tbl,
        &mut emit_rules_tbl,
        &mut toolchain_tbl,
    );

    // 2. [types] -> emit.types + type_expr grammar rules
    if let Some(Value::Table(types)) = root.remove("types") {
        let mut emit_types = match emit_tbl.remove("types") {
            Some(Value::Table(t)) => t,
            _ => Map::new(),
        };
        for (k, v) in types {
            if let Some(s) = v.as_str() {
                emit_types.insert(k, Value::String(subst_numbered_placeholders(s)));
            }
        }
        emit_tbl.insert("types".into(), Value::Table(emit_types));
    }

    if !rules_tbl.contains_key("type_expr") {
        let mut te = Map::new();
        te.insert("pattern".into(), Value::String("generic_type | none_type | simple_type".into()));
        te.insert("transparent".into(), Value::Boolean(true));
        rules_tbl.insert("type_expr".into(), Value::Table(te));
        rules_tbl.entry("generic_type").or_insert_with(|| {
            Value::String("name:IDENT '[' args:sep1(type_expr, ',') ']'".into())
        });
        rules_tbl.entry("none_type").or_insert_with(|| Value::String("name:'None'".into()));
        rules_tbl.entry("simple_type").or_insert_with(|| Value::String("name:IDENT".into()));
        for sym in ["[", "]", ","] {
            push_unique(&mut symbols, sym);
        }
    }

    // 3. [precedence] -> grammar.expressions + auto keywords/symbols + DesugarChain
    let mut prefix_ops: HashSet<String> = HashSet::new();
    let mut infix_ops: HashSet<String> = HashSet::new();
    if let Some(Value::Table(prec_tbl)) = root.remove("precedence") {
        let mut tiers: Vec<(u64, String)> = prec_tbl
            .iter()
            .filter_map(|(k, v)| {
                let n = k.parse::<u64>().ok()?;
                let s = v.as_str()?.to_string();
                Some((n, s))
            })
            .collect();
        tiers.sort_by_key(|(n, _)| *n);

        let mut infix_arr = Vec::new();
        let mut prefix_arr = Vec::new();
        let mut has_chain = false;

        for (idx, (_, tier_spec)) in tiers.iter().enumerate() {
            let prec_val = ((idx + 2) * 10).min(90) as i64; // 20, 30, ...
            let tokens = split_tier_ops(tier_spec);
            if tokens.is_empty() {
                continue;
            }
            match tokens[0].as_str() {
                "chain" => {
                    has_chain = true;
                    let ops: Vec<Value> = tokens[1..]
                        .iter()
                        .map(|op| {
                            register_op_tokens(op, &mut keywords, &mut symbols);
                            infix_ops.insert(op.clone());
                            Value::String(op.clone())
                        })
                        .collect();
                    let mut cmp = Map::new();
                    cmp.insert("ops".into(), Value::Array(ops));
                    cmp.insert("prec".into(), Value::Integer(prec_val));
                    cmp.insert("node".into(), Value::String("CompareChain".into()));
                    expr_tbl.insert("chained_comparisons".into(), Value::Table(cmp));
                }
                "prefix" => {
                    for op in &tokens[1..] {
                        register_op_tokens(op, &mut keywords, &mut symbols);
                        prefix_ops.insert(op.clone());
                        let mut pt = Map::new();
                        pt.insert("op".into(), Value::String(op.clone()));
                        pt.insert("prec".into(), Value::Integer(prec_val));
                        pt.insert("node".into(), Value::String("UnaryOp".into()));
                        prefix_arr.push(Value::Table(pt));
                    }
                }
                "right" => {
                    for op in &tokens[1..] {
                        register_op_tokens(op, &mut keywords, &mut symbols);
                        infix_ops.insert(op.clone());
                        let mut it = Map::new();
                        it.insert("op".into(), Value::String(op.clone()));
                        it.insert("prec".into(), Value::Integer(prec_val));
                        it.insert("assoc".into(), Value::String("right".into()));
                        it.insert("node".into(), Value::String("BinOp".into()));
                        infix_arr.push(Value::Table(it));
                    }
                }
                _ => {
                    for op in &tokens {
                        register_op_tokens(op, &mut keywords, &mut symbols);
                        infix_ops.insert(op.clone());
                        let mut it = Map::new();
                        it.insert("op".into(), Value::String(op.clone()));
                        it.insert("prec".into(), Value::Integer(prec_val));
                        it.insert("assoc".into(), Value::String("left".into()));
                        it.insert("node".into(), Value::String("BinOp".into()));
                        infix_arr.push(Value::Table(it));
                    }
                }
            }
        }

        // Always add default unary `-` / `+` if not explicitly listed in a prefix tier
        for (op, p) in [("-", 85i64), ("+", 85i64)] {
            if !prefix_ops.contains(op) {
                prefix_ops.insert(op.into());
                push_unique(&mut symbols, op);
                let mut pt = Map::new();
                pt.insert("op".into(), Value::String(op.into()));
                pt.insert("prec".into(), Value::Integer(p));
                pt.insert("node".into(), Value::String("UnaryOp".into()));
                prefix_arr.push(Value::Table(pt));
            }
        }

        expr_tbl.entry("prefix").or_insert(Value::Array(prefix_arr));
        expr_tbl.entry("infix").or_insert(Value::Array(infix_arr));

        if has_chain {
            let mut tr = Map::new();
            tr.insert("kind".into(), Value::String("desugar_chain".into()));
            tr.insert("target_node".into(), Value::String("CompareChain".into()));
            tr.insert("combine_op".into(), Value::String("and".into()));
            tr.insert("bin_node".into(), Value::String("BinOp".into()));
            transforms_arr.push(Value::Table(tr));
        }
    }

    // Standard atoms & postfix ops if not already provided
    ensure_standard_expr_atoms_and_postfix(
        &mut expr_tbl,
        &mut rules_tbl,
        &mut keywords,
        &mut symbols,
        has_fstring,
    );

    // 4b. [expressions] -> custom atom & postfix expression rules
    if let Some(Value::Table(custom_exprs)) = root.remove("expressions") {
        desugar_custom_expressions(
            custom_exprs,
            &blocks_mode,
            &mut expr_tbl,
            &mut rules_tbl,
            &mut emit_rules_tbl,
            &mut keywords,
            &mut symbols,
        )?;
    }

    emit_rules_tbl
        .entry("BinOp")
        .or_insert_with(|| Value::String("{{ op | emit_op(lhs, rhs) }}".into()));
    if !emit_rules_tbl.contains_key("UnaryOp") {
        emit_rules_tbl.insert(
            "UnaryOp".into(),
            Value::Array(vec![
                make_emit_rule(Some("op == \"-\""), "(-({{ operand }}))"),
                make_emit_rule(Some("op == \"+\""), "(+({{ operand }}))"),
                make_emit_rule(None, "{{ op | emit_op(operand) }}"),
            ]),
        );
    }

    // 4. [operators] -> emit.operators
    if let Some(Value::Table(ops)) = root.remove("operators") {
        let mut emit_ops = match emit_tbl.remove("operators") {
            Some(Value::Table(t)) => t,
            _ => Map::new(),
        };
        for (op, v) in ops {
            if let Some(s) = v.as_str() {
                let converted = if prefix_ops.contains(&op) && !infix_ops.contains(&op) {
                    s.replace("$a", "{{operand}}")
                        .replace("$op", "{{op}}")
                } else {
                    s.replace("$a", "{{lhs}}")
                        .replace("$b", "{{rhs}}")
                        .replace("$op", "{{op}}")
                };
                emit_ops.insert(op, Value::String(converted));
            }
        }
        emit_tbl.insert("operators".into(), Value::Table(emit_ops));
    }

    // 5. [builtins] and [methods]
    if let Some(Value::Table(bins)) = root.remove("builtins") {
        let mut emit_bins = match emit_tbl.remove("builtins") {
            Some(Value::Table(t)) => t,
            _ => Map::new(),
        };
        desugar_callable_table(bins, false, &mut emit_bins)?;
        emit_tbl.insert("builtins".into(), Value::Table(emit_bins));
    }
    if let Some(Value::Table(meths)) = root.remove("methods") {
        let mut emit_meths = match emit_tbl.remove("methods") {
            Some(Value::Table(t)) => t,
            _ => Map::new(),
        };
        desugar_callable_table(meths, true, &mut emit_meths)?;
        emit_tbl.insert("methods".into(), Value::Table(emit_meths));
    }

    // 6. [syntax] -> grammar.rules + emit.rules + auto keywords/symbols + stmt/program
    let mut stmt_names: Vec<String> = Vec::new();
    let mut has_expr_stmt = false;
    if let Some(Value::Table(syntax_tbl)) = root.remove("syntax") {
        for (rule_name, entry_val) in syntax_tbl {
            if rule_name == "expr_stmt" {
                has_expr_stmt = true;
            }
            let is_stmt = desugar_syntax_entry(
                &rule_name,
                entry_val,
                &blocks_mode,
                &mut rules_tbl,
                &mut emit_rules_tbl,
                &mut keywords,
                &mut symbols,
            )?;
            if is_stmt {
                stmt_names.push(rule_name);
            }
        }
    }

    // Standard block rule if not overridden
    if !rules_tbl.contains_key("block") {
        let block_pat = match blocks_mode.as_str() {
            "indent" => "NEWLINE INDENT stmts:stmt+ DEDENT",
            "braces" => "'{' stmts:stmt* '}'",
            "end" | "keywords" => "NEWLINE stmts:stmt* 'end' NEWLINE",
            _ => "stmts:stmt+",
        };
        if blocks_mode == "end" || blocks_mode == "keywords" {
            push_unique(&mut keywords, "end");
        }
        if blocks_mode == "braces" {
            push_unique(&mut symbols, "{");
            push_unique(&mut symbols, "}");
        }
        let mut b_tbl = Map::new();
        b_tbl.insert("pattern".into(), Value::String(block_pat.into()));
        b_tbl.insert("transparent".into(), Value::Boolean(true));
        rules_tbl.insert("block".into(), Value::Table(b_tbl));
    }

    if !has_expr_stmt && !rules_tbl.contains_key("expr_stmt") {
        let pat = if blocks_mode == "braces" {
            push_unique(&mut symbols, ";");
            "expr:expr ';'"
        } else {
            "expr:expr NEWLINE"
        };
        rules_tbl.insert("expr_stmt".into(), Value::String(pat.into()));
        emit_rules_tbl
            .entry("expr_stmt")
            .or_insert_with(|| Value::String("{{ expr }};".into()));
    }
    if !stmt_names.contains(&"expr_stmt".to_string()) {
        stmt_names.push("expr_stmt".to_string());
    }

    if !rules_tbl.contains_key("stmt") {
        let mut stmt_tbl = Map::new();
        stmt_tbl.insert("pattern".into(), Value::String(stmt_names.join(" | ")));
        stmt_tbl.insert("transparent".into(), Value::Boolean(true));
        rules_tbl.insert("stmt".into(), Value::Table(stmt_tbl));
    }

    grammar_tbl.entry("entry").or_insert_with(|| Value::String("program".into()));
    rules_tbl.entry("program").or_insert_with(|| Value::String("stmts:stmt* EOF".into()));
    emit_rules_tbl
        .entry("program")
        .or_insert_with(|| Value::String("{{ stmts }}".into()));

    // Store updated tables back
    lexer_tbl.insert(
        "keywords".into(),
        Value::Array(keywords.into_iter().map(Value::String).collect()),
    );
    lexer_tbl.insert(
        "symbols".into(),
        Value::Array(symbols.into_iter().map(Value::String).collect()),
    );

    grammar_tbl.insert("rules".into(), Value::Table(rules_tbl));
    if !expr_tbl.is_empty() {
        grammar_tbl.insert("expressions".into(), Value::Table(expr_tbl));
    }
    emit_tbl.insert("rules".into(), Value::Table(emit_rules_tbl));

    root.insert("meta".into(), Value::Table(meta_tbl));
    root.insert("lexer".into(), Value::Table(lexer_tbl));
    root.insert("grammar".into(), Value::Table(grammar_tbl));
    if !transforms_arr.is_empty() {
        root.insert("transforms".into(), Value::Array(transforms_arr));
    }
    root.insert("emit".into(), Value::Table(emit_tbl));
    if !toolchain_tbl.is_empty() {
        root.insert("toolchain".into(), Value::Table(toolchain_tbl));
    }

    Ok(Value::Table(root))
}

fn ensure_table(root: &mut Map<String, Value>, key: &str) -> Map<String, Value> {
    match root.remove(key) {
        Some(Value::Table(t)) => t,
        _ => Map::new(),
    }
}

fn get_string_array(tbl: &Map<String, Value>, key: &str) -> Vec<String> {
    tbl.get(key)
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn push_unique(vec: &mut Vec<String>, item: &str) {
    if !item.is_empty() && !vec.iter().any(|x| x == item) {
        vec.push(item.to_string());
    }
}

fn subst_numbered_placeholders(s: &str) -> String {
    s.replace("$args", "{{args}}")
        .replace("$1", "{{0}}")
        .replace("$2", "{{1}}")
        .replace("$3", "{{2}}")
        .replace("$4", "{{3}}")
}

fn split_tier_ops(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        if chars[i] == '\'' || chars[i] == '"' {
            let q = chars[i];
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != q {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
            if i < chars.len() {
                i += 1;
            }
        } else {
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        }
    }
    out
}

fn register_op_tokens(op: &str, keywords: &mut Vec<String>, symbols: &mut Vec<String>) {
    for word in op.split_whitespace() {
        if word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && word.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        {
            push_unique(keywords, word);
        } else {
            push_unique(symbols, word);
        }
    }
}

fn make_emit_rule(when: Option<&str>, template: &str) -> Value {
    let mut tbl = Map::new();
    if let Some(w) = when {
        tbl.insert("when".into(), Value::String(w.into()));
    }
    tbl.insert("template".into(), Value::String(template.into()));
    Value::Table(tbl)
}

fn apply_target_defaults(
    target: &str,
    has_prelude: bool,
    has_fstring: bool,
    emit_tbl: &mut Map<String, Value>,
    emit_rules: &mut Map<String, Value>,
    toolchain: &mut Map<String, Value>,
) {
    match target {
        "rust" => {
            emit_tbl.entry("scope_mode").or_insert_with(|| Value::String("function".into()));
            emit_tbl.entry("sections").or_insert_with(|| {
                Value::Array(vec![
                    Value::String("prelude".into()),
                    Value::String("declarations".into()),
                    Value::String("main".into()),
                ])
            });
            emit_tbl.entry("default_section").or_insert_with(|| Value::String("main".into()));
            emit_tbl.entry("file_template").or_insert_with(|| {
                Value::String(
                    "#![allow(unused_variables, unused_mut, dead_code, non_snake_case, unused_parens, unreachable_code)]\n{{ prelude }}\n\n{{ sections.declarations }}\n\nfn main() {\n{{ sections.main | indent(4) }}\n}\n".into(),
                )
            });
            toolchain.entry("compile").or_insert_with(|| {
                Value::Array(vec![
                    Value::String("rustc".into()),
                    Value::String("--edition".into()),
                    Value::String("2021".into()),
                    Value::String("{out}".into()),
                    Value::String("-o".into()),
                    Value::String("{bin}".into()),
                ])
            });
            toolchain
                .entry("run")
                .or_insert_with(|| Value::Array(vec![Value::String("{bin}".into())]));

            emit_rules
                .entry("str_lit")
                .or_insert_with(|| Value::String("\"{{ val | raw | escape_str }}\".to_string()".into()));
            emit_rules
                .entry("float_lit")
                .or_insert_with(|| Value::String("{{ val | raw }}".into()));
            emit_rules
                .entry("int_lit")
                .or_insert_with(|| Value::String("{{ val | raw }}i64".into()));
            emit_rules.entry("bool_lit").or_insert_with(|| {
                Value::Array(vec![
                    make_emit_rule(Some("val == \"True\" or val == \"true\""), "true"),
                    make_emit_rule(None, "false"),
                ])
            });
            emit_rules
                .entry("none_lit")
                .or_insert_with(|| Value::String("()".into()));
            emit_rules.entry("list_lit").or_insert_with(|| {
                Value::String("vec![{{ items | map(\"($item).clone()\") | join(\", \") }}]".into())
            });
            emit_rules.entry("dict_lit").or_insert_with(|| {
                Value::Array(vec![
                    make_emit_rule(Some("is_empty(entries)"), "HashMap::new()"),
                    make_emit_rule(None, "{ let mut __d = HashMap::new(); {{ entries }} __d }"),
                ])
            });
            emit_rules.entry("dict_entry").or_insert_with(|| {
                Value::String("__d.insert(({{ key }}).clone(), ({{ val }}).clone());".into())
            });
            emit_rules.entry("Call").or_insert_with(|| {
                Value::Array(vec![
                    make_emit_rule(Some("has_builtin(callee)"), "{{ callee | builtin(args) }}"),
                    make_emit_rule(
                        None,
                        "{{ callee }}({{ args | map(\"($item).clone()\") | join(\", \") }})",
                    ),
                ])
            });
            emit_rules.entry("MethodCall").or_insert_with(|| {
                Value::Array(vec![
                    make_emit_rule(Some("has_method(name)"), "{{ name | method(receiver, args) }}"),
                    make_emit_rule(
                        None,
                        "({{ receiver }}).{{ name | raw }}({{ args | map(\"($item).clone()\") | join(\", \") }})",
                    ),
                ])
            });
            emit_rules
                .entry("Attr")
                .or_insert_with(|| Value::String("({{ object }}).{{ attr | raw }}".into()));
            if has_prelude {
                emit_rules
                    .entry("Index")
                    .or_insert_with(|| Value::String("py_get(&({{ target }}), {{ index }})".into()));
                emit_rules.entry("Slice").or_insert_with(|| {
                    Value::String(
                        "py_slice(&({{ target }}), {{ start | wrap(\"Some(\", \")\", \"None\") }}, {{ stop | wrap(\"Some(\", \")\", \"None\") }}, {{ step | wrap(\"Some(\", \")\", \"None\") }})".into(),
                    )
                });
                if has_fstring {
                    emit_rules.entry("FString").or_insert_with(|| {
                        Value::Array(vec![
                            make_emit_rule(Some("is_empty(parts)"), "String::new()"),
                            make_emit_rule(None, "vec![{{ parts | join(\", \") }}].concat()"),
                        ])
                    });
                    emit_rules.entry("FStringLit").or_insert_with(|| {
                        Value::String("\"{{ text | escape_str }}\".to_string()".into())
                    });
                    emit_rules
                        .entry("FStringExpr")
                        .or_insert_with(|| Value::String("py_fmt(&({{ expr }}))".into()));
                }
            } else {
                emit_rules.entry("Index").or_insert_with(|| {
                    Value::String("({{ target }})[({{ index }}) as usize].clone()".into())
                });
                emit_rules.entry("Slice").or_insert_with(|| {
                    Value::String("({{ target }})[..].to_vec()".into())
                });
                if has_fstring {
                    emit_rules.entry("FString").or_insert_with(|| {
                        Value::Array(vec![
                            make_emit_rule(Some("is_empty(parts)"), "String::new()"),
                            make_emit_rule(None, "vec![{{ parts | join(\", \") }}].concat()"),
                        ])
                    });
                    emit_rules.entry("FStringLit").or_insert_with(|| {
                        Value::String("\"{{ text | escape_str }}\".to_string()".into())
                    });
                    emit_rules
                        .entry("FStringExpr")
                        .or_insert_with(|| Value::String("format!(\"{}\", {{ expr }})".into()));
                }
            }
        }
        "js" => {
            emit_tbl.entry("scope_mode").or_insert_with(|| Value::String("function".into()));
            emit_tbl.entry("sections").or_insert_with(|| {
                Value::Array(vec![
                    Value::String("declarations".into()),
                    Value::String("main".into()),
                ])
            });
            emit_tbl.entry("default_section").or_insert_with(|| Value::String("main".into()));
            emit_tbl.entry("file_template").or_insert_with(|| {
                Value::String("{{ prelude }}\n\n{{ sections.declarations }}\n\n{{ sections.main }}\n".into())
            });
            toolchain.entry("compile").or_insert_with(|| Value::Array(vec![]));
            toolchain.entry("run").or_insert_with(|| {
                Value::Array(vec![Value::String("node".into()), Value::String("{out}".into())])
            });
            emit_rules
                .entry("str_lit")
                .or_insert_with(|| Value::String("\"{{ val | raw | escape_str }}\"".into()));
            emit_rules
                .entry("float_lit")
                .or_insert_with(|| Value::String("{{ val | raw }}".into()));
            emit_rules
                .entry("int_lit")
                .or_insert_with(|| Value::String("{{ val | raw }}".into()));
            emit_rules.entry("bool_lit").or_insert_with(|| {
                Value::Array(vec![
                    make_emit_rule(Some("val == \"True\" or val == \"true\""), "true"),
                    make_emit_rule(None, "false"),
                ])
            });
            emit_rules
                .entry("none_lit")
                .or_insert_with(|| Value::String("null".into()));
            emit_rules
                .entry("list_lit")
                .or_insert_with(|| Value::String("[{{ items | join(\", \") }}]".into()));
            emit_rules.entry("dict_lit").or_insert_with(|| {
                Value::Array(vec![
                    make_emit_rule(Some("is_empty(entries)"), "({})"),
                    make_emit_rule(None, "({ {{ entries | join(\", \") }} })"),
                ])
            });
            emit_rules
                .entry("dict_entry")
                .or_insert_with(|| Value::String("[{{ key }}]: {{ val }}".into()));
            emit_rules.entry("Call").or_insert_with(|| {
                Value::Array(vec![
                    make_emit_rule(Some("has_builtin(callee)"), "{{ callee | builtin(args) }}"),
                    make_emit_rule(None, "{{ callee }}({{ args | join(\", \") }})"),
                ])
            });
            emit_rules.entry("MethodCall").or_insert_with(|| {
                Value::Array(vec![
                    make_emit_rule(Some("has_method(name)"), "{{ name | method(receiver, args) }}"),
                    make_emit_rule(None, "({{ receiver }}).{{ name | raw }}({{ args | join(\", \") }})"),
                ])
            });
            emit_rules
                .entry("Attr")
                .or_insert_with(|| Value::String("({{ object }}).{{ attr | raw }}".into()));
            emit_rules
                .entry("Index")
                .or_insert_with(|| Value::String("({{ target }})[{{ index }}]".into()));
            emit_rules.entry("Slice").or_insert_with(|| {
                Value::String(
                    "({{ target }}).slice({{ start | default(\"0\") }}, {{ stop | default(\"undefined\") }})".into(),
                )
            });
            if has_fstring {
                emit_rules.entry("FString").or_insert_with(|| {
                    Value::Array(vec![
                        make_emit_rule(Some("is_empty(parts)"), "\"\""),
                        make_emit_rule(None, "`{{ parts | join(\"\") }}`"),
                    ])
                });
                emit_rules.entry("FStringLit").or_insert_with(|| {
                    Value::String("{{ text | escape_js_template }}".into())
                });
                emit_rules
                    .entry("FStringExpr")
                    .or_insert_with(|| Value::String("${ {{ expr }} }".into()));
            }
        }
        "bash" => {
            emit_tbl.entry("sections").or_insert_with(|| {
                Value::Array(vec![
                    Value::String("declarations".into()),
                    Value::String("main".into()),
                ])
            });
            emit_tbl.entry("default_section").or_insert_with(|| Value::String("main".into()));
            emit_tbl.entry("file_template").or_insert_with(|| {
                Value::String("#!/usr/bin/env bash\nset -euo pipefail\n{{ prelude }}\n{{ sections.declarations }}\n{{ sections.main }}\n".into())
            });
            toolchain.entry("compile").or_insert_with(|| Value::Array(vec![]));
            toolchain.entry("run").or_insert_with(|| {
                Value::Array(vec![Value::String("bash".into()), Value::String("{out}".into())])
            });
        }
        "python" => {
            emit_tbl.entry("sections").or_insert_with(|| {
                Value::Array(vec![
                    Value::String("declarations".into()),
                    Value::String("main".into()),
                ])
            });
            emit_tbl.entry("default_section").or_insert_with(|| Value::String("main".into()));
            emit_tbl.entry("file_template").or_insert_with(|| {
                Value::String("{{ prelude }}\n{{ sections.declarations }}\n{{ sections.main }}\n".into())
            });
            toolchain.entry("compile").or_insert_with(|| Value::Array(vec![]));
            toolchain.entry("run").or_insert_with(|| {
                Value::Array(vec![Value::String("python3".into()), Value::String("{out}".into())])
            });
        }
        "verilog" | "sv" => {
            emit_tbl.entry("scope_mode").or_insert_with(|| Value::String("function".into()));
            emit_tbl.entry("sections").or_insert_with(|| {
                Value::Array(vec![
                    Value::String("prelude".into()),
                    Value::String("declarations".into()),
                    Value::String("main".into()),
                ])
            });
            emit_tbl.entry("default_section").or_insert_with(|| Value::String("main".into()));
            emit_tbl.entry("file_template").or_insert_with(|| {
                Value::String("{{ prelude }}\n{{ sections.declarations }}\n{{ sections.main }}\n".into())
            });
            toolchain.entry("compile").or_insert_with(|| {
                Value::Array(vec![
                    Value::String("iverilog".into()),
                    Value::String("-g2012".into()),
                    Value::String("-o".into()),
                    Value::String("{bin}".into()),
                    Value::String("{out}".into()),
                ])
            });
            toolchain.entry("run").or_insert_with(|| {
                Value::Array(vec![Value::String("vvp".into()), Value::String("{bin}".into())])
            });
            emit_rules
                .entry("str_lit")
                .or_insert_with(|| Value::String("\"{{ val | raw | escape_str }}\"".into()));
            emit_rules
                .entry("int_lit")
                .or_insert_with(|| Value::String("{{ val | raw }}".into()));
            emit_rules
                .entry("Index")
                .or_insert_with(|| Value::String("{{ target }}[{{ index }}]".into()));
            emit_rules
                .entry("Slice")
                .or_insert_with(|| Value::String("{{ target }}[{{ start }}:{{ stop }}]".into()));
            emit_rules
                .entry("Attr")
                .or_insert_with(|| Value::String("{{ object }}.{{ attr | raw }}".into()));
        }
        _ => {}
    }
}

fn ensure_standard_expr_atoms_and_postfix(
    expr_tbl: &mut Map<String, Value>,
    rules_tbl: &mut Map<String, Value>,
    keywords: &mut Vec<String>,
    symbols: &mut Vec<String>,
    has_fstring: bool,
) {
    if !expr_tbl.contains_key("atoms") {
        let mut atoms = Vec::new();
        for (rule, pat, need_syms) in [
            ("list_lit", "'[' items:sep_trailing(expr, ',') ']'", &["[", "]", ","][..]),
            ("dict_lit", "'{' entries:sep_trailing(dict_entry, ',') '}'", &["{", "}", ",", ":"][..]),
            ("paren_expr", "'(' inner:expr ')'", &["(", ")"][..]),
        ] {
            if !rules_tbl.contains_key(rule) {
                if rule == "paren_expr" {
                    let mut pt = Map::new();
                    pt.insert("pattern".into(), Value::String(pat.into()));
                    pt.insert("transparent".into(), Value::Boolean(true));
                    rules_tbl.insert(rule.into(), Value::Table(pt));
                } else {
                    rules_tbl.insert(rule.into(), Value::String(pat.into()));
                }
            }
            for s in need_syms {
                push_unique(symbols, s);
            }
            atoms.push(Value::String(rule.into()));
        }
        rules_tbl
            .entry("dict_entry")
            .or_insert_with(|| Value::String("key:expr ':' val:expr".into()));

        if has_fstring {
            if !rules_tbl.contains_key("fstring_lit") {
                let mut ft = Map::new();
                ft.insert("pattern".into(), Value::String("val:FSTRING".into()));
                ft.insert("transparent".into(), Value::Boolean(true));
                rules_tbl.insert("fstring_lit".into(), Value::Table(ft));
            }
            atoms.push(Value::String("fstring_lit".into()));
        }
        rules_tbl.entry("str_lit").or_insert_with(|| Value::String("val:STRING".into()));
        rules_tbl.entry("float_lit").or_insert_with(|| Value::String("val:FLOAT".into()));
        rules_tbl.entry("int_lit").or_insert_with(|| Value::String("val:INT".into()));
        if !rules_tbl.contains_key("bool_lit") {
            rules_tbl.insert(
                "bool_lit".into(),
                Value::String("val:('True' | 'False' | 'true' | 'false')".into()),
            );
            push_unique(keywords, "True");
            push_unique(keywords, "False");
            push_unique(keywords, "true");
            push_unique(keywords, "false");
        }
        if !rules_tbl.contains_key("none_lit") {
            rules_tbl.insert("none_lit".into(), Value::String("val:('None' | 'null')".into()));
            push_unique(keywords, "None");
        }
        if !rules_tbl.contains_key("ident_expr") {
            let mut it = Map::new();
            it.insert("pattern".into(), Value::String("name:IDENT".into()));
            it.insert("transparent".into(), Value::Boolean(true));
            rules_tbl.insert("ident_expr".into(), Value::Table(it));
        }

        for r in ["str_lit", "float_lit", "int_lit", "bool_lit", "none_lit", "ident_expr"] {
            atoms.push(Value::String(r.into()));
        }
        expr_tbl.insert("atoms".into(), Value::Array(atoms));
    }

    if !expr_tbl.contains_key("postfix") {
        for s in [".", "(", ")", ",", "[", "]", ":"] {
            push_unique(symbols, s);
        }
        let mk = |pairs: &[(&str, Value)]| {
            let mut m = Map::new();
            for (k, v) in pairs {
                m.insert((*k).into(), v.clone());
            }
            Value::Table(m)
        };
        expr_tbl.insert(
            "postfix".into(),
            Value::Array(vec![
                mk(&[
                    ("kind", Value::String("method_call".into())),
                    ("prec", Value::Integer(95)),
                    ("op", Value::String(".".into())),
                    ("open", Value::String("(".into())),
                    ("close", Value::String(")".into())),
                    ("sep", Value::String(",".into())),
                    ("node", Value::String("MethodCall".into())),
                ]),
                mk(&[
                    ("kind", Value::String("attr".into())),
                    ("prec", Value::Integer(95)),
                    ("op", Value::String(".".into())),
                    ("node", Value::String("Attr".into())),
                ]),
                mk(&[
                    ("kind", Value::String("call".into())),
                    ("prec", Value::Integer(95)),
                    ("open", Value::String("(".into())),
                    ("close", Value::String(")".into())),
                    ("sep", Value::String(",".into())),
                    ("node", Value::String("Call".into())),
                ]),
                mk(&[
                    ("kind", Value::String("slice".into())),
                    ("prec", Value::Integer(95)),
                    ("open", Value::String("[".into())),
                    ("close", Value::String("]".into())),
                    ("sep", Value::String(":".into())),
                    ("node", Value::String("Slice".into())),
                ]),
                mk(&[
                    ("kind", Value::String("index".into())),
                    ("prec", Value::Integer(95)),
                    ("open", Value::String("[".into())),
                    ("close", Value::String("]".into())),
                    ("node", Value::String("Index".into())),
                ]),
            ]),
        );
    }
}

fn desugar_callable_table(
    tbl: Map<String, Value>,
    is_method: bool,
    out: &mut Map<String, Value>,
) -> Result<(), TranspileError> {
    for (name, val) in tbl {
        match val {
            Value::String(s) => {
                out.insert(name, Value::String(format_callable_tpl(&s, is_method)));
            }
            Value::Array(arr) => {
                for item in arr {
                    let s = item.as_str().ok_or_else(|| {
                        TranspileError::Spec(format!("Expected string in arity array for '{name}'"))
                    })?;
                    let (lhs, rhs) = s.split_once("=>").ok_or_else(|| {
                        TranspileError::Spec(format!(
                            "Expected '(<args>) => <template>' in '{name}': {s}"
                        ))
                    })?;
                    let trimmed = lhs.trim();
                    let inner = trimmed
                        .strip_prefix('(')
                        .and_then(|x| x.strip_suffix(')'))
                        .unwrap_or(trimmed)
                        .trim();
                    let arity = if inner.is_empty() {
                        0
                    } else {
                        inner.split(',').count()
                    };
                    out.insert(
                        format!("{name}/{arity}"),
                        Value::String(format_callable_tpl(rhs.trim(), is_method)),
                    );
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn format_callable_tpl(s: &str, is_method: bool) -> String {
    let mut out = subst_numbered_placeholders(s);
    if is_method {
        out = out.replace("$self", "{{receiver}}");
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureKind {
    Ident,
    Type,
    Block,
    CommaList,
    List,
    Expr,
}

#[derive(Debug, Clone)]
struct SyntaxSpecEntry {
    rule_arrow: String,
    when: Option<String>,
    hoist: bool,
    scope: Option<String>,
    define: Option<String>,
    define_type: Option<String>,
    define_list: Option<String>,
    context: Option<String>,
    label: Option<String>,
    helper: bool,
    transparent: bool,
}

fn parse_syntax_entry_obj(val: Value, name: &str) -> Result<SyntaxSpecEntry, TranspileError> {
    match val {
        Value::String(s) => Ok(SyntaxSpecEntry {
            rule_arrow: s,
            when: None,
            hoist: false,
            scope: None,
            define: None,
            define_type: None,
            define_list: None,
            context: None,
            label: None,
            helper: false,
            transparent: false,
        }),
        Value::Table(t) => {
            let rule_arrow = t
                .get("rule")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    TranspileError::Spec(format!("[syntax.{name}] table must have a `rule` string"))
                })?
                .to_string();
            Ok(SyntaxSpecEntry {
                rule_arrow,
                when: t.get("when").and_then(|v| v.as_str()).map(|s| s.to_string()),
                hoist: t.get("hoist").and_then(|v| v.as_bool()).unwrap_or(false),
                scope: t.get("scope").and_then(|v| v.as_str()).map(|s| s.to_string()),
                define: t.get("define").and_then(|v| v.as_str()).map(|s| s.to_string()),
                define_type: t
                    .get("define_type")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                define_list: t
                    .get("define_list")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                context: t.get("context").and_then(|v| v.as_str()).map(|s| s.to_string()),
                label: t.get("label").and_then(|v| v.as_str()).map(|s| s.to_string()),
                helper: t.get("helper").and_then(|v| v.as_bool()).unwrap_or(false),
                transparent: t
                    .get("transparent")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            })
        }
        _ => Err(TranspileError::Spec(format!(
            "[syntax.{name}] must be a string, table, or array of variants"
        ))),
    }
}

fn make_grammar_rule_value(peg: String, transparent: bool, label: Option<&str>) -> Value {
    if !transparent && label.is_none() {
        return Value::String(peg);
    }
    let mut rt = Map::new();
    rt.insert("pattern".into(), Value::String(peg));
    if transparent {
        rt.insert("transparent".into(), Value::Boolean(true));
    }
    if let Some(l) = label {
        rt.insert("label".into(), Value::String(l.to_string()));
    }
    Value::Table(rt)
}

fn desugar_syntax_entry(
    rule_name: &str,
    entry_val: Value,
    blocks_mode: &str,
    rules_tbl: &mut Map<String, Value>,
    emit_rules_tbl: &mut Map<String, Value>,
    keywords: &mut Vec<String>,
    symbols: &mut Vec<String>,
) -> Result<bool, TranspileError> {
    let entries = match entry_val {
        Value::Array(arr) => arr
            .into_iter()
            .map(|v| parse_syntax_entry_obj(v, rule_name))
            .collect::<Result<Vec<_>, _>>()?,
        other => vec![parse_syntax_entry_obj(other, rule_name)?],
    };

    if entries.is_empty() {
        return Ok(false);
    }

    let first_is_helper = entries[0].helper;

    if entries.len() == 1 {
        let e = &entries[0];
        let (peg, captures) = compile_single_syntax_rule(
            rule_name,
            e,
            blocks_mode,
            rules_tbl,
            emit_rules_tbl,
            keywords,
            symbols,
        )?;
        let _ = captures;
        rules_tbl.insert(
            rule_name.into(),
            make_grammar_rule_value(peg, e.transparent, e.label.as_deref()),
        );
        return Ok(!first_is_helper);
    }

    // Multiple variants: check if they share the exact same source pattern (or later omit `=>`)
    let first_src = entries[0]
        .rule_arrow
        .split_once("=>")
        .map(|(s, _)| s.trim().to_string());
    let all_same_source = entries.iter().enumerate().all(|(idx, e)| {
        if idx == 0 {
            true
        } else if let Some((s, _)) = e.rule_arrow.split_once("=>") {
            Some(s.trim().to_string()) == first_src
        } else {
            true // omitted `SOURCE =>` means same source as first variant
        }
    });

    if all_same_source {
        let mut emit_arr = Vec::new();
        let mut first_peg = String::new();
        let mut first_caps = BTreeMap::new();
        for (idx, e) in entries.iter().enumerate() {
            let (src_part, tgt_part) = if let Some((s, t)) = e.rule_arrow.split_once("=>") {
                (s, t)
            } else {
                ("", e.rule_arrow.as_str())
            };
            if idx == 0 {
                let (peg, caps) = compile_source_pattern(
                    src_part,
                    blocks_mode,
                    !e.helper,
                    keywords,
                    symbols,
                )?;
                first_peg = peg;
                first_caps = caps;
            }
            let emit_tpl = compile_target_template(tgt_part, &first_caps)?;
            emit_arr.push(build_emit_rule_value(e, &emit_tpl));
        }
        rules_tbl.insert(
            rule_name.into(),
            make_grammar_rule_value(first_peg, entries[0].transparent, entries[0].label.as_deref()),
        );
        emit_rules_tbl.insert(rule_name.into(), Value::Array(emit_arr));
        return Ok(!first_is_helper);
    }

    // Different source patterns: generate sub-rules `<rule>__0`, `<rule>__1` and transparent choice
    let mut sub_names = Vec::new();
    for (idx, e) in entries.iter().enumerate() {
        let sub_name = format!("{rule_name}__{idx}");
        let (peg, _) = compile_single_syntax_rule(
            &sub_name,
            e,
            blocks_mode,
            rules_tbl,
            emit_rules_tbl,
            keywords,
            symbols,
        )?;
        rules_tbl.insert(sub_name.clone(), Value::String(peg));
        sub_names.push(sub_name);
    }
    let mut choice_tbl = Map::new();
    choice_tbl.insert("pattern".into(), Value::String(sub_names.join(" | ")));
    choice_tbl.insert("transparent".into(), Value::Boolean(true));
    rules_tbl.insert(rule_name.into(), Value::Table(choice_tbl));
    Ok(!first_is_helper)
}

fn compile_single_syntax_rule(
    rule_name: &str,
    entry: &SyntaxSpecEntry,
    blocks_mode: &str,
    _rules_tbl: &mut Map<String, Value>,
    emit_rules_tbl: &mut Map<String, Value>,
    keywords: &mut Vec<String>,
    symbols: &mut Vec<String>,
) -> Result<(String, BTreeMap<String, CaptureKind>), TranspileError> {
    let (src_part, tgt_part) = entry.rule_arrow.split_once("=>").ok_or_else(|| {
        TranspileError::Spec(format!(
            "[syntax.{rule_name}] rule must use `SOURCE => TARGET`: {}",
            entry.rule_arrow
        ))
    })?;
    let (peg, caps) =
        compile_source_pattern(src_part, blocks_mode, !entry.helper, keywords, symbols)?;
    if !entry.transparent {
        let emit_tpl = compile_target_template(tgt_part, &caps)?;
        let emit_val = build_emit_rule_value(entry, &emit_tpl);
        emit_rules_tbl.insert(rule_name.into(), Value::Array(vec![emit_val]));
    }
    Ok((peg, caps))
}

fn build_emit_rule_value(entry: &SyntaxSpecEntry, template: &str) -> Value {
    let mut tbl = Map::new();
    if let Some(w) = &entry.when {
        tbl.insert("when".into(), Value::String(desugar_guard(w)));
    }
    if entry.hoist {
        tbl.insert("section".into(), Value::String("declarations".into()));
    }
    if let Some(sc) = &entry.scope {
        tbl.insert("scope".into(), Value::String(sc.clone()));
    }
    if let Some(def) = &entry.define {
        tbl.insert("define".into(), Value::String(def.clone()));
    }
    if let Some(dt) = &entry.define_type {
        tbl.insert("define_type".into(), Value::String(dt.clone()));
    }
    if let Some(dl) = &entry.define_list {
        tbl.insert("define_list".into(), Value::String(dl.clone()));
    }
    if let Some(ctx) = &entry.context {
        tbl.insert("context".into(), Value::String(ctx.clone()));
    }
    tbl.insert("template".into(), Value::String(template.to_string()));
    Value::Table(tbl)
}

fn desugar_guard(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    let re_new = Regex::new(r"\bnew\s+\$([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    s = re_new.replace_all(&s, "not scope.is_defined($1)").to_string();
    let re_def = Regex::new(r"\bdefined\s+\$([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    s = re_def.replace_all(&s, "scope.is_defined($1)").to_string();
    let re_has_type = Regex::new(r"\bhas_type\s*\(\s*\$([A-Za-z_][A-Za-z0-9_]*)\s*\)").unwrap();
    s = re_has_type.replace_all(&s, "scope.has_type($1)").to_string();
    let re_type =
        Regex::new(r#"\btype\s*\(\s*\$([A-Za-z_][A-Za-z0-9_]*)\s*\)\s*(==|!=)\s*['"]([^'"]*)['"]"#)
            .unwrap();
    s = re_type
        .replace_all(&s, r#"scope.type_of($1) $2 "$3""#)
        .to_string();
    let re_has = Regex::new(r"\bhas\s+\$([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    s = re_has.replace_all(&s, "exists($1)").to_string();
    let re_miss = Regex::new(r"\bmissing\s+\$([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    s = re_miss.replace_all(&s, "is_empty($1)").to_string();
    let re_inside = Regex::new(r"\binside\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    s = re_inside.replace_all(&s, "in_context(\"$1\")").to_string();
    s
}

fn compile_source_pattern(
    src_raw: &str,
    blocks_mode: &str,
    is_stmt: bool,
    keywords: &mut Vec<String>,
    symbols: &mut Vec<String>,
) -> Result<(String, BTreeMap<String, CaptureKind>), TranspileError> {
    let dedented = dedent_block(src_raw);
    let mut caps = BTreeMap::new();
    let (mut peg, ends_with_block) =
        compile_source_chunk(&dedented, blocks_mode, &mut caps, keywords, symbols)?;

    if is_stmt && !ends_with_block {
        if blocks_mode == "braces" {
            if !peg.ends_with("'}'") && !peg.ends_with("';'") {
                push_unique(symbols, ";");
                peg.push_str(" ';'");
            }
        } else if (blocks_mode == "indent" || blocks_mode == "end" || blocks_mode == "keywords")
            && !peg.ends_with("NEWLINE")
            && !peg.ends_with("block")
            && !peg.ends_with("block)?")
        {
            peg.push_str(" NEWLINE");
        }
    }

    Ok((peg, caps))
}

fn compile_source_chunk(
    chunk: &str,
    blocks_mode: &str,
    caps: &mut BTreeMap<String, CaptureKind>,
    keywords: &mut Vec<String>,
    symbols: &mut Vec<String>,
) -> Result<(String, bool), TranspileError> {
    // Preprocess indented block captures: line ending with `:` followed by indented single `$var` line
    let normalized = normalize_block_lines(chunk, blocks_mode);
    let bytes = normalized.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut parts: Vec<String> = Vec::new();
    let mut ends_with_block = false;

    while i < len {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        ends_with_block = false;

        // Optional group: ?[ ... ]
        if normalized[i..].starts_with("?[") {
            let close = find_matching_bracket(&normalized, i + 1).ok_or_else(|| {
                TranspileError::Spec(format!("Unclosed '?[' in syntax pattern: {chunk}"))
            })?;
            let inner = &normalized[i + 2..close];
            let (inner_peg, inner_ends_block) =
                compile_source_chunk(inner, blocks_mode, caps, keywords, symbols)?;
            if inner_ends_block {
                ends_with_block = true;
            }
            // If inner has exactly 1 capture and literals, unwrap `(...)?` so that field captures properly!
            // Note: in our PEG engine, `('else' ':' else:block)?` propagates `else` capture on match and leaves Null/absent if omitted!
            parts.push(format!("({inner_peg})?"));
            i = close + 1;
            continue;
        }

        // Capture: $name...
        if bytes[i] == b'$' {
            i += 1;
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let name = normalized[start..i].to_string();
            if name.is_empty() {
                return Err(TranspileError::Spec(format!(
                    "Empty '$' capture name in syntax pattern: {chunk}"
                )));
            }

            let mut kind_str: Option<String> = None;
            let mut quant = String::new();
            if i + 1 < len
                && bytes[i] == b':'
                && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_')
            {
                i += 1;
                let kstart = i;
                while i < len
                    && (bytes[i].is_ascii_alphanumeric()
                        || bytes[i] == b'_'
                        || bytes[i] == b','
                        || bytes[i] == b'*'
                        || bytes[i] == b'+')
                {
                    i += 1;
                }
                let raw_spec = &normalized[kstart..i];
                if let Some(base) = raw_spec.strip_suffix(",*") {
                    kind_str = Some(base.to_string());
                    quant = ",*".to_string();
                } else if let Some(base) = raw_spec.strip_suffix(",+") {
                    kind_str = Some(base.to_string());
                    quant = ",+".to_string();
                } else if let Some(base) = raw_spec.strip_suffix('*') {
                    kind_str = Some(base.to_string());
                    quant = "*".to_string();
                } else if let Some(base) = raw_spec.strip_suffix('+') {
                    kind_str = Some(base.to_string());
                    quant = "+".to_string();
                } else {
                    kind_str = Some(raw_spec.to_string());
                }
            } else if i < len && (bytes[i] == b'*' || bytes[i] == b'+') {
                quant = (bytes[i] as char).to_string();
                i += 1;
            }

            let (peg_target, cap_kind) = match (kind_str.as_deref(), quant.as_str()) {
                (Some("ident"), "") => ("IDENT".to_string(), CaptureKind::Ident),
                (Some("type"), "") => ("type_expr".to_string(), CaptureKind::Type),
                (Some("block"), "") => {
                    ends_with_block = true;
                    ("block".to_string(), CaptureKind::Block)
                }
                (Some(r), ",*") => (format!("sep({r}, ',')"), CaptureKind::CommaList),
                (Some(r), ",+") => (format!("sep1({r}, ',')"), CaptureKind::CommaList),
                (Some(r), "*") => (format!("{r}*"), CaptureKind::List),
                (Some(r), "+") => (format!("{r}+"), CaptureKind::List),
                (Some(r), "") => (r.to_string(), CaptureKind::Expr),
                (None, "*") => ("expr*".to_string(), CaptureKind::List),
                (None, "+") => ("expr+".to_string(), CaptureKind::List),
                (None, "") => ("expr".to_string(), CaptureKind::Expr),
                (Some(r), q) => (format!("{r}{q}"), CaptureKind::Expr),
                (None, q) => (format!("expr{q}"), CaptureKind::Expr),
            };
            if quant == ",*" || quant == ",+" {
                push_unique(symbols, ",");
            }
            caps.insert(name.clone(), cap_kind);
            parts.push(format!("{name}:{peg_target}"));
            continue;
        }

        // Bare word -> keyword
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &normalized[start..i];
            push_unique(keywords, word);
            parts.push(format!("'{word}'"));
            continue;
        }

        // Multi-char or single-char punctuation symbol
        let sym = match_source_symbol(&normalized[i..]);
        i += sym.len();
        push_unique(symbols, sym);
        if sym == "=" {
            parts.push("'=' !'='".to_string());
        } else {
            parts.push(format!("'{sym}'"));
        }
    }

    Ok((parts.join(" "), ends_with_block))
}

fn normalize_block_lines(chunk: &str, blocks_mode: &str) -> String {
    if blocks_mode != "indent" && blocks_mode != "end" && blocks_mode != "keywords" {
        return chunk.to_string();
    }
    let lines: Vec<&str> = chunk.lines().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < lines.len() {
        let cur = lines[i];
        let cur_indent = cur.len() - cur.trim_start().len();
        out.push_str(cur.trim_end());
        if i + 1 < lines.len() {
            let next = lines[i + 1];
            let next_trim = next.trim();
            let next_indent = next.len() - next.trim_start().len();
            if next_indent > cur_indent
                && next_trim.starts_with('$')
                && !next_trim.contains(' ')
                && !next_trim.contains(':')
            {
                let inner_name = next_trim.trim_end_matches(']');
                let had_bracket = next_trim.ends_with(']');
                out.push(' ');
                out.push_str(inner_name);
                out.push_str(":block");
                if had_bracket {
                    out.push(']');
                }
                i += 2;
                if i < lines.len() {
                    out.push('\n');
                }
                continue;
            }
            out.push('\n');
        }
        i += 1;
    }
    out
}

fn match_source_symbol(rest: &str) -> &str {
    const MULTI: &[&str] = &[
        "**=", "//=", "->", "==", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=", "**", "//", "::",
        "..",
    ];
    for m in MULTI {
        if rest.starts_with(m) {
            return m;
        }
    }
    let ch = rest.chars().next().unwrap();
    &rest[..ch.len_utf8()]
}

fn find_matching_bracket(s: &str, open_idx: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut i = open_idx;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            depth += 1;
        } else if bytes[i] == b']' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn compile_target_template(
    tgt_raw: &str,
    caps: &BTreeMap<String, CaptureKind>,
) -> Result<String, TranspileError> {
    let dedented = dedent_block(tgt_raw);
    let expanded_opt = expand_target_optionals(&dedented, caps)?;
    let mut out_lines = Vec::new();

    for line in expanded_opt.split('\n') {
        let trimmed = line.trim();
        let leading_spaces = line.len() - line.trim_start().len();
        if leading_spaces > 0 && trimmed.starts_with('$') && !trimmed.contains(' ') {
            let var = &trimmed[1..];
            if let Some(kind) = caps.get(var) {
                if matches!(kind, CaptureKind::Block | CaptureKind::List) {
                    let expr = format_capture_placeholder(var, *kind);
                    // Put `| indent(N)` on block/list placeholders on indented lines
                    let inner = expr.trim_start_matches("{{").trim_end_matches("}}").trim();
                    out_lines.push(format!("{{{{ {inner} | indent({leading_spaces}) }}}}"));
                    continue;
                }
            }
        }
        out_lines.push(subst_target_vars(line, caps));
    }

    Ok(out_lines.join("\n"))
}

fn expand_target_optionals(
    s: &str,
    caps: &BTreeMap<String, CaptureKind>,
) -> Result<String, TranspileError> {
    let mut out = String::new();
    let mut i = 0usize;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        if s[i..].starts_with("?[") {
            let close = find_matching_bracket(s, i + 1).ok_or_else(|| {
                TranspileError::Spec(format!("Unclosed '?[' in target template: {s}"))
            })?;
            let inner = &s[i + 2..close];
            let expanded_inner = expand_target_optionals(inner, caps)?;
            if let Some(rest_after_if) = expanded_inner.trim_start().strip_prefix("if $") {
                let vlen = rest_after_if
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                    .count();
                let cond_var = &rest_after_if[..vlen];
                if caps.contains_key(cond_var) && rest_after_if[vlen..].starts_with(':') {
                    let body = &rest_after_if[vlen + 1..];
                    if let Some((then_part, else_part)) = split_top_level_pipe(body) {
                        out.push_str(&format!(
                            "{{% if exists({cond_var}) %}}{then_part}{{% else %}}{else_part}{{% endif %}}"
                        ));
                    } else {
                        out.push_str(&format!(
                            "{{% if exists({cond_var}) %}}{body}{{% endif %}}"
                        ));
                    }
                    i = close + 1;
                    continue;
                }
            }
            let var_opt = find_first_captured_var(&expanded_inner, caps);
            if let Some(var) = var_opt {
                if let Some((then_part, else_part)) = split_top_level_pipe(&expanded_inner) {
                    out.push_str(&format!(
                        "{{% if exists({var}) %}}{then_part}{{% else %}}{else_part}{{% endif %}}"
                    ));
                } else {
                    out.push_str(&format!(
                        "{{% if exists({var}) %}}{expanded_inner}{{% endif %}}"
                    ));
                }
            } else {
                out.push_str("?[");
                out.push_str(&expanded_inner);
                out.push(']');
            }
            i = close + 1;
        } else {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    Ok(out)
}

fn find_first_captured_var(s: &str, caps: &BTreeMap<String, CaptureKind>) -> Option<String> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            let name = &s[start..end];
            if caps.contains_key(name) {
                return Some(name.to_string());
            }
            i = end;
        } else {
            i += 1;
        }
    }
    None
}

fn split_top_level_pipe(s: &str) -> Option<(String, String)> {
    let mut depth = 0usize;
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        if s[i..].starts_with("?[") {
            depth += 1;
        } else if bytes[i] == b']' && depth > 0 {
            depth -= 1;
        } else if bytes[i] == b'|' && depth == 0 {
            return Some((s[..i].trim().to_string(), s[i + 1..].trim().to_string()));
        }
    }
    None
}

fn subst_target_vars(line: &str, caps: &BTreeMap<String, CaptureKind>) -> String {
    let mut out = String::new();
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        // Unified `${var | filter}` or `${var}` template interpolation
        if i + 1 < bytes.len() && bytes[i] == b'$' && bytes[i + 1] == b'{' {
            if let Some((inner, end_idx)) = scan_dollar_brace(line, i + 2) {
                let trimmed = inner.trim();
                if !trimmed.contains('|') {
                    if let Some(kind) = caps.get(trimmed) {
                        out.push_str(&format_capture_placeholder(trimmed, *kind));
                        i = end_idx;
                        continue;
                    }
                }
                out.push_str("{{ ");
                out.push_str(trimmed);
                out.push_str(" }}");
                i = end_idx;
                continue;
            }
        }
        if bytes[i] == b'$' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            let name = &line[start..end];
            if let Some(kind) = caps.get(name) {
                out.push_str(&format_capture_placeholder(name, *kind));
                i = end;
                continue;
            }
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn scan_dollar_brace(s: &str, start: usize) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    let mut i = start;
    let mut depth = 1usize;
    let mut in_quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
        } else if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some((&s[start..i], i + 1));
            }
        }
        i += 1;
    }
    None
}

fn desugar_custom_expressions(
    custom_exprs: Map<String, Value>,
    blocks_mode: &str,
    expr_tbl: &mut Map<String, Value>,
    rules_tbl: &mut Map<String, Value>,
    emit_rules_tbl: &mut Map<String, Value>,
    keywords: &mut Vec<String>,
    symbols: &mut Vec<String>,
) -> Result<(), TranspileError> {
    let mut custom_atoms: Vec<Value> = Vec::new();
    let mut custom_postfix: Vec<Value> = Vec::new();

    for (name, val) in custom_exprs {
        let arrow = val
            .as_str()
            .or_else(|| val.get("rule").and_then(|v| v.as_str()))
            .ok_or_else(|| {
                TranspileError::Spec(format!(
                    "[expressions.{name}] must be a `'SOURCE => TARGET'` string"
                ))
            })?;
        let (src_part, tgt_part) = arrow.split_once("=>").ok_or_else(|| {
            TranspileError::Spec(format!(
                "[expressions.{name}] must use `SOURCE => TARGET`: {arrow}"
            ))
        })?;
        let src_trimmed = src_part.trim();
        let node_kind = format!("expr_{name}");

        if let Some(pf_spec) =
            try_compile_postfix_expression(src_trimmed, tgt_part, &node_kind, keywords, symbols, emit_rules_tbl)?
        {
            custom_postfix.push(pf_spec);
            continue;
        }

        // Custom atom expression rule (prepended before built-in atoms)
        let entry = if let Value::Table(mut t) = val.clone() {
            t.entry("helper").or_insert(Value::Boolean(true));
            Value::Table(t)
        } else {
            let mut t = Map::new();
            t.insert("rule".into(), Value::String(arrow.to_string()));
            t.insert("helper".into(), Value::Boolean(true));
            Value::Table(t)
        };
        let parsed = parse_syntax_entry_obj(entry, &name)?;
        let (peg, caps) =
            compile_source_pattern(src_trimmed, blocks_mode, false, keywords, symbols)?;
        let emit_tpl = compile_target_template(tgt_part, &caps)?;
        let emit_val = build_emit_rule_value(&parsed, &emit_tpl);
        rules_tbl.insert(
            name.clone(),
            make_grammar_rule_value(peg, parsed.transparent, parsed.label.as_deref()),
        );
        emit_rules_tbl.insert(name.clone(), Value::Array(vec![emit_val]));
        custom_atoms.push(Value::String(name));
    }

    if !custom_atoms.is_empty() {
        let atoms = match expr_tbl.remove("atoms") {
            Some(Value::Array(a)) => a,
            _ => Vec::new(),
        };
        custom_atoms.extend(atoms);
        expr_tbl.insert("atoms".into(), Value::Array(custom_atoms));
    }
    if !custom_postfix.is_empty() {
        let existing = match expr_tbl.remove("postfix") {
            Some(Value::Array(a)) => a,
            _ => Vec::new(),
        };
        custom_postfix.extend(existing);
        expr_tbl.insert("postfix".into(), Value::Array(custom_postfix));
    }
    Ok(())
}

fn try_compile_postfix_expression(
    src_trimmed: &str,
    tgt_part: &str,
    node_kind: &str,
    keywords: &mut Vec<String>,
    symbols: &mut Vec<String>,
    emit_rules_tbl: &mut Map<String, Value>,
) -> Result<Option<Value>, TranspileError> {
    if !src_trimmed.starts_with('$') {
        return Ok(None);
    }
    let after_dollar = &src_trimmed[1..];
    let lhs_len = after_dollar
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    if lhs_len == 0 {
        return Ok(None);
    }
    let lhs_var = &after_dollar[..lhs_len];
    let rest = after_dollar[lhs_len..].trim();
    if rest.is_empty() || rest.starts_with(':') {
        return Ok(None);
    }

    // Check for cast pattern: `$lhs <op> $ty:type`
    if let Some(dollar_pos) = rest.rfind('$') {
        let before = rest[..dollar_pos].trim();
        let after = rest[dollar_pos + 1..].trim();
        if let Some((ty_var, "type")) = after.split_once(':') {
            if !before.is_empty()
                && !before.contains('$')
                && ty_var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                register_op_tokens(before, keywords, symbols);
                let mut caps = BTreeMap::new();
                caps.insert(lhs_var.to_string(), CaptureKind::Expr);
                caps.insert(ty_var.to_string(), CaptureKind::Type);
                let tpl = compile_target_template(tgt_part, &caps)?;
                emit_rules_tbl.insert(node_kind.into(), Value::String(tpl));
                let mut pf = Map::new();
                pf.insert("kind".into(), Value::String("cast".into()));
                pf.insert("prec".into(), Value::Integer(90));
                pf.insert("op".into(), Value::String(before.to_string()));
                pf.insert("sep".into(), Value::String(lhs_var.to_string()));
                pf.insert("close".into(), Value::String(ty_var.to_string()));
                pf.insert("node".into(), Value::String(node_kind.to_string()));
                return Ok(Some(Value::Table(pf)));
            }
        }
        return Ok(None);
    }

    // Suffix pattern: `$lhs <literal_op>` (no additional captures)
    register_op_tokens(rest, keywords, symbols);
    let mut caps = BTreeMap::new();
    caps.insert(lhs_var.to_string(), CaptureKind::Expr);
    let tpl = compile_target_template(tgt_part, &caps)?;
    emit_rules_tbl.insert(node_kind.into(), Value::String(tpl));
    let mut pf = Map::new();
    pf.insert("kind".into(), Value::String("suffix".into()));
    pf.insert("prec".into(), Value::Integer(90));
    pf.insert("op".into(), Value::String(rest.to_string()));
    pf.insert("sep".into(), Value::String(lhs_var.to_string()));
    pf.insert("node".into(), Value::String(node_kind.to_string()));
    Ok(Some(Value::Table(pf)))
}

fn format_capture_placeholder(name: &str, kind: CaptureKind) -> String {
    match kind {
        CaptureKind::Ident => format!("{{{{ {name} | raw }}}}"),
        CaptureKind::Type => format!("{{{{ {name} | map_type }}}}"),
        CaptureKind::CommaList => format!("{{{{ {name} | join(\", \") }}}}"),
        CaptureKind::List => format!("{{{{ {name} | join(\"\") }}}}"),
        CaptureKind::Block | CaptureKind::Expr => format!("{{{{ {name} }}}}"),
    }
}

fn dedent_block(s: &str) -> String {
    let trimmed = s.trim_matches('\n');
    let min_indent = trimmed
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    trimmed
        .lines()
        .map(|l| {
            if l.len() >= min_indent {
                &l[min_indent..]
            } else {
                l.trim_start()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
