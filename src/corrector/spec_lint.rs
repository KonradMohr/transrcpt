use regex::Regex;
use std::collections::{BTreeMap, HashSet, VecDeque};

use crate::corrector::{closest_match, Severity};
use crate::parser::rule_parser::{parse_peg_rule, PegExpr};
use crate::spec::{LangSpec, TransformSpec};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecFix {
    AddLexerSymbol(String),
    AddSection(String),
    FixFilterTypo {
        from: String,
        to: String,
    },
    FixRuleRefTypo {
        rule_name: String,
        from: String,
        to: String,
    },
    AddEmitRuleStub {
        node: String,
        fields: Vec<String>,
    },
}

#[derive(Debug, Clone)]
pub struct SpecIssue {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub suggestion: Option<String>,
    pub fix: Option<SpecFix>,
}

const KNOWN_FILTERS: &[&str] = &[
    "raw",
    "trim",
    "indent",
    "join",
    "map",
    "default",
    "wrap",
    "replace",
    "map_type",
    "emit_op",
    "builtin",
    "method",
    "escape_str",
    "escape_js_template",
];

pub fn lint_spec(spec: &LangSpec) -> Vec<SpecIssue> {
    let mut issues = Vec::new();
    let ident_re = Regex::new(&format!("^(?:{})$", spec.lexer.ident_pattern)).ok();
    let symbol_set: HashSet<&str> = spec.lexer.symbols.iter().map(|s| s.as_str()).collect();
    let rule_names: Vec<&str> = spec.grammar.rules.keys().map(|s| s.as_str()).collect();
    let expr_rule_name = spec
        .grammar
        .expressions
        .as_ref()
        .map(|e| e.rule_name.as_str());

    let mut parsed_rules: BTreeMap<String, PegExpr> = BTreeMap::new();
    let mut missing_symbols_seen: HashSet<String> = HashSet::new();

    // S001: Validate PEG syntax for all rules
    for (name, def) in &spec.grammar.rules {
        match parse_peg_rule(def.pattern()) {
            Ok(peg) => {
                parsed_rules.insert(name.clone(), peg);
            }
            Err(err) => {
                issues.push(SpecIssue {
                    severity: Severity::Error,
                    code: "S001",
                    message: format!("Invalid PEG syntax in [grammar.rules.{name}]: {err}"),
                    suggestion: None,
                    fix: None,
                });
            }
        }
    }

    // Collect rule refs, literals, and captures from PEG rules
    let mut rule_captures: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut rule_edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // Map (rule_name, capture_field_name) -> referenced rule names inside that capture
    let mut capture_targets: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();

    for (name, peg) in &parsed_rules {
        let mut refs = Vec::new();
        let mut lits = Vec::new();
        let mut caps = Vec::new();
        collect_peg_info(peg, &mut refs, &mut lits, &mut caps, &mut capture_targets, name);

        // S002: Check undefined rule refs
        for r in &refs {
            if !spec.grammar.rules.contains_key(r) && expr_rule_name != Some(r.as_str()) {
                let mut candidates: Vec<&str> = rule_names.clone();
                if let Some(er) = expr_rule_name {
                    candidates.push(er);
                }
                let max_d = if r.len() <= 4 { 1 } else { 2 };
                let closest = closest_match(r, candidates, max_d);
                issues.push(SpecIssue {
                    severity: Severity::Error,
                    code: "S002",
                    message: format!("Rule '{name}' references undefined rule '{r}'"),
                    suggestion: closest.map(|c| format!("Did you mean '{c}'?")),
                    fix: closest.map(|c| SpecFix::FixRuleRefTypo {
                        rule_name: name.clone(),
                        from: r.clone(),
                        to: c.to_string(),
                    }),
                });
            }
        }

        // S003: Non-ident literals missing from lexer.symbols
        for lit in lits {
            check_symbol_lit(
                &lit,
                &format!("grammar rule '{name}'"),
                &ident_re,
                &symbol_set,
                &mut missing_symbols_seen,
                &mut issues,
            );
        }

        rule_captures.insert(name.clone(), caps);
        rule_edges.insert(name.clone(), refs);
    }

    // Check expressions block for undefined atoms & missing lexer symbols
    if let Some(expr_spec) = &spec.grammar.expressions {
        for atom in &expr_spec.atoms {
            if !spec.grammar.rules.contains_key(atom) {
                let max_d = if atom.len() <= 4 { 1 } else { 2 };
                let closest = closest_match(atom, rule_names.iter().copied(), max_d);
                issues.push(SpecIssue {
                    severity: Severity::Error,
                    code: "S002",
                    message: format!("[grammar.expressions].atoms references undefined rule '{atom}'"),
                    suggestion: closest.map(|c| format!("Did you mean '{c}'?")),
                    fix: None,
                });
            }
        }
        for p in &expr_spec.prefix {
            check_symbol_lit(
                &p.op,
                "[grammar.expressions].prefix",
                &ident_re,
                &symbol_set,
                &mut missing_symbols_seen,
                &mut issues,
            );
        }
        for inf in &expr_spec.infix {
            check_symbol_lit(
                &inf.op,
                "[grammar.expressions].infix",
                &ident_re,
                &symbol_set,
                &mut missing_symbols_seen,
                &mut issues,
            );
        }
        if let Some(cmp) = &expr_spec.chained_comparisons {
            for op in &cmp.ops {
                check_symbol_lit(
                    op,
                    "[grammar.expressions].chained_comparisons",
                    &ident_re,
                    &symbol_set,
                    &mut missing_symbols_seen,
                    &mut issues,
                );
            }
        }
        for pf in &expr_spec.postfix {
            for sym in [&pf.op, &pf.open, &pf.close, &pf.sep] {
                if !sym.is_empty() {
                    check_symbol_lit(
                        sym,
                        "[grammar.expressions].postfix",
                        &ident_re,
                        &symbol_set,
                        &mut missing_symbols_seen,
                        &mut issues,
                    );
                }
            }
        }
        if let Some(tern) = &expr_spec.ternary {
            for sym in [&tern.op1, &tern.op2] {
                if !sym.is_empty() {
                    check_symbol_lit(
                        sym,
                        "[grammar.expressions].ternary",
                        &ident_re,
                        &symbol_set,
                        &mut missing_symbols_seen,
                        &mut issues,
                    );
                }
            }
        }
    }

    // S007: Check emit templates, filters, and section names
    let section_set: HashSet<&str> = spec.emit.sections.iter().map(|s| s.as_str()).collect();
    let mut non_emitted_fields: HashSet<(String, String)> = HashSet::new();
    let mut emitted_fields: HashSet<(String, String)> = HashSet::new();

    check_template_placeholders(
        "file_template",
        "<file_template>",
        &spec.emit.file_template,
        &section_set,
        &mut non_emitted_fields,
        &mut emitted_fields,
        &mut issues,
    );

    for (node_name, rules) in &spec.emit.rules {
        for (idx, rule) in rules.iter().enumerate() {
            if let Some(sec) = &rule.section {
                if !section_set.contains(sec.as_str()) {
                    issues.push(SpecIssue {
                        severity: Severity::Error,
                        code: "S007",
                        message: format!(
                            "[emit.rules.{node_name}][{idx}] references unknown section '{sec}'"
                        ),
                        suggestion: Some(format!("Add '{sec}' to [emit].sections")),
                        fix: Some(SpecFix::AddSection(sec.clone())),
                    });
                }
            }
            check_template_placeholders(
                &format!("emit.rules.{node_name}[{idx}]"),
                node_name,
                &rule.template,
                &section_set,
                &mut non_emitted_fields,
                &mut emitted_fields,
                &mut issues,
            );
        }
    }

    // Determine rules that are ONLY consumed structurally (via `| map_type`, `| map(...)`, `| raw`)
    // and never emitted directly as nodes.
    let structural_only_rules = compute_structural_only_rules(
        spec,
        &parsed_rules,
        &capture_targets,
        &non_emitted_fields,
        &emitted_fields,
    );

    // Determine nodes eliminated unconditionally by transforms
    let mut eliminated_nodes: HashSet<&str> = HashSet::new();
    let mut produced_by_transform: HashSet<&str> = HashSet::new();
    for tr in &spec.transforms {
        match tr {
            TransformSpec::DesugarChain {
                target_node,
                bin_node,
                ..
            } => {
                eliminated_nodes.insert(target_node.as_str());
                produced_by_transform.insert(bin_node.as_str());
            }
            TransformSpec::RenameNode {
                from_kind,
                to_kind,
                when_field_eq,
            } => {
                if when_field_eq.is_none() {
                    eliminated_nodes.insert(from_kind.as_str());
                }
                produced_by_transform.insert(to_kind.as_str());
            }
            _ => {}
        }
    }

    // S005: Check that every produced AST node kind has at least one [[emit.rules.<Node>]]
    let mut produced_nodes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, def) in &spec.grammar.rules {
        if def.is_transparent() || structural_only_rules.contains(name) {
            continue;
        }
        let node = def.node_name(name).to_string();
        if eliminated_nodes.contains(node.as_str()) {
            continue;
        }
        let fields = rule_captures.get(name).cloned().unwrap_or_default();
        produced_nodes.entry(node).or_default().extend(fields);
    }

    if let Some(expr_spec) = &spec.grammar.expressions {
        for p in &expr_spec.prefix {
            if !eliminated_nodes.contains(p.node.as_str()) {
                produced_nodes
                    .entry(p.node.clone())
                    .or_insert_with(|| vec!["op".into(), "operand".into()]);
            }
        }
        for inf in &expr_spec.infix {
            if !eliminated_nodes.contains(inf.node.as_str()) {
                produced_nodes
                    .entry(inf.node.clone())
                    .or_insert_with(|| vec!["lhs".into(), "op".into(), "rhs".into()]);
            }
        }
        if let Some(cmp) = &expr_spec.chained_comparisons {
            if !eliminated_nodes.contains(cmp.node.as_str()) {
                produced_nodes
                    .entry(cmp.node.clone())
                    .or_insert_with(|| vec!["left".into(), "ops".into(), "comparators".into()]);
            }
        }
        for pf in &expr_spec.postfix {
            if !eliminated_nodes.contains(pf.node.as_str()) {
                let fields = match pf.kind.as_str() {
                    "method_call" => vec!["receiver".into(), "name".into(), "args".into()],
                    "attr" => vec!["object".into(), "attr".into()],
                    "call" => vec!["callee".into(), "args".into()],
                    "slice" => vec!["target".into(), "start".into(), "stop".into(), "step".into()],
                    "index" => vec!["target".into(), "index".into()],
                    _ => Vec::new(),
                };
                produced_nodes.entry(pf.node.clone()).or_insert(fields);
            }
        }
        if let Some(tern) = &expr_spec.ternary {
            if !eliminated_nodes.contains(tern.node.as_str()) {
                produced_nodes.entry(tern.node.clone()).or_insert_with(|| {
                    vec!["cond".into(), "then_expr".into(), "else_expr".into()]
                });
            }
        }
    }

    for tr_node in &produced_by_transform {
        produced_nodes
            .entry((*tr_node).to_string())
            .or_default();
    }

    if spec.lexer.strings.iter().any(|s| s.interpolated) {
        produced_nodes
            .entry("FString".to_string())
            .or_insert_with(|| vec!["parts".into()]);
        produced_nodes
            .entry("FStringLit".to_string())
            .or_insert_with(|| vec!["text".into()]);
        produced_nodes
            .entry("FStringExpr".to_string())
            .or_insert_with(|| vec!["expr".into()]);
    }

    for (node, mut fields) in produced_nodes.clone() {
        fields.dedup();
        if !spec.emit.rules.contains_key(&node) {
            issues.push(SpecIssue {
                severity: Severity::Error,
                code: "S005",
                message: format!("AST node '{node}' has no [[emit.rules.{node}]] rule"),
                suggestion: Some(format!("Add [[emit.rules.{node}]] to [emit.rules]")),
                fix: Some(SpecFix::AddEmitRuleStub { node, fields }),
            });
        }
    }

    // S006: Orphaned [[emit.rules.<K>]]
    let mut valid_emit_targets: HashSet<String> = produced_nodes.keys().cloned().collect();
    for s in &spec.lexer.strings {
        valid_emit_targets.insert(s.kind.clone());
    }
    for n in &spec.lexer.numbers {
        valid_emit_targets.insert(n.kind.clone());
    }
    for e in &spec.lexer.extra_tokens {
        valid_emit_targets.insert(e.kind.clone());
    }
    for k in ["IDENT", "KEYWORD", "SYMBOL"] {
        valid_emit_targets.insert(k.to_string());
    }

    for emit_key in spec.emit.rules.keys() {
        if !valid_emit_targets.contains(emit_key) {
            let max_d = if emit_key.len() <= 4 { 1 } else { 2 };
            let closest = closest_match(
                emit_key,
                valid_emit_targets.iter().map(|s| s.as_str()),
                max_d,
            );
            issues.push(SpecIssue {
                severity: Severity::Warning,
                code: "S006",
                message: format!(
                    "Orphaned [[emit.rules.{emit_key}]]: no grammar rule, Pratt op, or transform produces '{emit_key}'"
                ),
                suggestion: closest.map(|c| format!("Did you mean '{c}'?")),
                fix: None,
            });
        }
    }

    // S008: Unreachable grammar rules
    let mut reachable: HashSet<String> = HashSet::new();
    let mut queue = VecDeque::new();
    if spec.grammar.rules.contains_key(&spec.grammar.entry) {
        reachable.insert(spec.grammar.entry.clone());
        queue.push_back(spec.grammar.entry.clone());
    }
    if let Some(expr_spec) = &spec.grammar.expressions {
        for atom in &expr_spec.atoms {
            if spec.grammar.rules.contains_key(atom) && reachable.insert(atom.clone()) {
                queue.push_back(atom.clone());
            }
        }
    }
    while let Some(cur) = queue.pop_front() {
        if let Some(edges) = rule_edges.get(&cur) {
            for next in edges {
                if spec.grammar.rules.contains_key(next) && reachable.insert(next.clone()) {
                    queue.push_back(next.clone());
                }
            }
        }
    }
    for name in spec.grammar.rules.keys() {
        if !reachable.contains(name) {
            issues.push(SpecIssue {
                severity: Severity::Warning,
                code: "S008",
                message: format!("Grammar rule '{name}' is unreachable from entry '{}'", spec.grammar.entry),
                suggestion: Some("Remove it or reference it from a reachable rule / expressions.atoms".to_string()),
                fix: None,
            });
        }
    }

    // S009: Number regex ordering (int pattern before float pattern)
    let mut seen_plain_int = false;
    for num in &spec.lexer.numbers {
        let matches_decimal = num.pattern.contains("\\.") || num.pattern.contains('.');
        if !matches_decimal && (num.pattern.contains("\\d") || num.pattern.contains("[0-9]")) {
            seen_plain_int = true;
        } else if matches_decimal && seen_plain_int {
            issues.push(SpecIssue {
                severity: Severity::Warning,
                code: "S009",
                message: format!(
                    "Number pattern '{}' comes after an integer pattern in [[lexer.numbers]] and may be shadowed",
                    num.kind
                ),
                suggestion: Some("Place float/hex patterns before plain integer patterns in [[lexer.numbers]]".to_string()),
                fix: None,
            });
        }
    }

    issues
}

fn check_symbol_lit(
    lit: &str,
    where_from: &str,
    ident_re: &Option<Regex>,
    symbol_set: &HashSet<&str>,
    seen_missing: &mut HashSet<String>,
    issues: &mut Vec<SpecIssue>,
) {
    for word in lit.split_whitespace() {
        if word.is_empty() {
            continue;
        }
        let is_word_ident = ident_re
            .as_ref()
            .is_some_and(|re| re.is_match(word));
        if is_word_ident || symbol_set.contains(word) {
            continue;
        }
        if seen_missing.insert(word.to_string()) {
            issues.push(SpecIssue {
                severity: Severity::Error,
                code: "S003",
                message: format!("Symbol '{word}' used in {where_from} is missing from [lexer].symbols"),
                suggestion: Some(format!("Add \"{word}\" to [lexer].symbols")),
                fix: Some(SpecFix::AddLexerSymbol(word.to_string())),
            });
        }
    }
}

fn collect_peg_info(
    expr: &PegExpr,
    refs: &mut Vec<String>,
    lits: &mut Vec<String>,
    caps: &mut Vec<String>,
    capture_targets: &mut BTreeMap<(String, String), Vec<String>>,
    rule_name: &str,
) {
    match expr {
        PegExpr::Empty | PegExpr::TokenKind(_) => {}
        PegExpr::Literal(s) => lits.push(s.clone()),
        PegExpr::RuleRef(r) => refs.push(r.clone()),
        PegExpr::Seq(items) | PegExpr::Choice(items) => {
            for it in items {
                collect_peg_info(it, refs, lits, caps, capture_targets, rule_name);
            }
        }
        PegExpr::Repeat { expr: inner, .. }
        | PegExpr::And(inner)
        | PegExpr::Not(inner) => {
            collect_peg_info(inner, refs, lits, caps, capture_targets, rule_name);
        }
        PegExpr::Sep { item, sep, .. } => {
            collect_peg_info(item, refs, lits, caps, capture_targets, rule_name);
            collect_peg_info(sep, refs, lits, caps, capture_targets, rule_name);
        }
        PegExpr::Capture { name, expr: inner } => {
            if !caps.contains(name) {
                caps.push(name.clone());
            }
            let before = refs.len();
            collect_peg_info(inner, refs, lits, caps, capture_targets, rule_name);
            let added = refs[before..].to_vec();
            capture_targets
                .entry((rule_name.to_string(), name.clone()))
                .or_default()
                .extend(added);
        }
    }
}

fn check_template_placeholders(
    loc: &str,
    node_name: &str,
    tpl: &str,
    section_set: &HashSet<&str>,
    non_emitted_fields: &mut HashSet<(String, String)>,
    emitted_fields: &mut HashSet<(String, String)>,
    issues: &mut Vec<SpecIssue>,
) {
    let mut pos = 0usize;
    while let Some(rel_start) = tpl[pos..].find("{{") {
        let start = pos + rel_start + 2;
        let Some(rel_end) = tpl[start..].find("}}") else {
            issues.push(SpecIssue {
                severity: Severity::Error,
                code: "S007",
                message: format!("Unclosed '{{{{' placeholder in {loc}"),
                suggestion: Some("Add matching '}}' to close the placeholder".to_string()),
                fix: None,
            });
            return;
        };
        let end = start + rel_end;
        let inner = tpl[start..end].trim();
        let stages = split_pipeline_simple(inner);
        if let Some(root) = stages.first().map(|s| s.trim()) {
            if let Some(sec_name) = root.strip_prefix("sections.") {
                if !section_set.contains(sec_name) {
                    issues.push(SpecIssue {
                        severity: Severity::Error,
                        code: "S007",
                        message: format!("{loc} references unknown section 'sections.{sec_name}'"),
                        suggestion: Some(format!("Add '{sec_name}' to [emit].sections")),
                        fix: Some(SpecFix::AddSection(sec_name.to_string())),
                    });
                }
            } else if root != "prelude" && !root.is_empty() {
                let first_field = root.split('.').next().unwrap_or(root).to_string();
                let filters_only_structural = stages[1..].iter().any(|f| {
                    let fname = f.trim().split('(').next().unwrap_or("").trim();
                    matches!(fname, "map_type" | "map" | "raw")
                });
                if filters_only_structural {
                    non_emitted_fields.insert((node_name.to_string(), first_field));
                } else {
                    emitted_fields.insert((node_name.to_string(), first_field));
                }
            }
        }

        for f in stages.iter().skip(1) {
            let trimmed = f.trim();
            let fname = trimmed.split('(').next().unwrap_or("").trim();
            if fname.is_empty() {
                continue;
            }
            if !KNOWN_FILTERS.contains(&fname) {
                let max_d = if fname.len() <= 4 { 1 } else { 2 };
                let closest = closest_match(fname, KNOWN_FILTERS.iter().copied(), max_d);
                issues.push(SpecIssue {
                    severity: Severity::Error,
                    code: "S007",
                    message: format!("Unknown template filter '{fname}' in {loc}"),
                    suggestion: closest.map(|c| format!("Did you mean '{c}'?")),
                    fix: closest.map(|c| SpecFix::FixFilterTypo {
                        from: fname.to_string(),
                        to: c.to_string(),
                    }),
                });
            }
        }

        pos = end + 2;
    }
}

fn compute_structural_only_rules(
    spec: &LangSpec,
    parsed_rules: &BTreeMap<String, PegExpr>,
    capture_targets: &BTreeMap<(String, String), Vec<String>>,
    _non_emitted_fields: &HashSet<(String, String)>,
    emitted_fields: &HashSet<(String, String)>,
) -> HashSet<String> {
    let mut non_structural_reachable: HashSet<String> = HashSet::new();
    let mut structural_targets: HashSet<String> = HashSet::new();

    for ((node, field), targets) in capture_targets {
        let is_emitted = emitted_fields.contains(&(node.clone(), field.clone()));
        for t in targets {
            if is_emitted {
                non_structural_reachable.insert(t.clone());
            } else {
                structural_targets.insert(t.clone());
            }
        }
    }

    non_structural_reachable.insert(spec.grammar.entry.clone());
    if let Some(expr_spec) = &spec.grammar.expressions {
        for atom in &expr_spec.atoms {
            non_structural_reachable.insert(atom.clone());
        }
    }

    // Propagate reachability:
    // - Transparent rules in non_structural_reachable expose all their direct rule refs as non-structural.
    // - Rules in structural_targets (and not non_structural_reachable) expose their sub-rules as structural targets.
    let mut changed = true;
    while changed {
        changed = false;
        for (rname, def) in &spec.grammar.rules {
            if def.is_transparent() && non_structural_reachable.contains(rname) {
                if let Some(peg) = parsed_rules.get(rname) {
                    for child in direct_rule_refs(peg) {
                        if non_structural_reachable.insert(child) {
                            changed = true;
                        }
                    }
                }
            }
            if structural_targets.contains(rname) && !non_structural_reachable.contains(rname) {
                if let Some(peg) = parsed_rules.get(rname) {
                    for child in direct_rule_refs(peg) {
                        if structural_targets.insert(child) {
                            changed = true;
                        }
                    }
                }
            }
        }
    }

    structural_targets
        .into_iter()
        .filter(|r| !non_structural_reachable.contains(r))
        .collect()
}

fn direct_rule_refs(expr: &PegExpr) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(e: &PegExpr, out: &mut Vec<String>) {
        match e {
            PegExpr::RuleRef(r) => out.push(r.clone()),
            PegExpr::Seq(xs) | PegExpr::Choice(xs) => {
                for x in xs {
                    walk(x, out);
                }
            }
            PegExpr::Repeat { expr: inner, .. }
            | PegExpr::Capture { expr: inner, .. }
            | PegExpr::And(inner)
            | PegExpr::Not(inner) => walk(inner, out),
            PegExpr::Sep { item, sep, .. } => {
                walk(item, out);
                walk(sep, out);
            }
            _ => {}
        }
    }
    walk(expr, &mut out);
    out
}

fn split_pipeline_simple(expr: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_quote: Option<char> = None;
    let mut depth = 0usize;
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = in_quote {
            cur.push(ch);
            if ch == '\\' && i + 1 < chars.len() {
                i += 1;
                cur.push(chars[i]);
            } else if ch == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        match ch {
            '"' | '\'' => {
                in_quote = Some(ch);
                cur.push(ch);
            }
            '(' => {
                depth += 1;
                cur.push(ch);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                cur.push(ch);
            }
            '|' if depth == 0 => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
        i += 1;
    }
    parts.push(cur);
    parts
}

/// Applies auto-fixable SpecFix issues to the raw TOML spec text, returning (fixed_text, applied_descriptions).
pub fn fix_spec_text(raw_toml: &str, spec: &LangSpec) -> (String, Vec<String>) {
    let issues = lint_spec(spec);
    let mut text = raw_toml.to_string();
    let mut applied = Vec::new();

    // 1. Add missing lexer symbols
    let missing_syms: Vec<String> = issues
        .iter()
        .filter_map(|i| match &i.fix {
            Some(SpecFix::AddLexerSymbol(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();
    if !missing_syms.is_empty() {
        if let Some(updated) = append_to_toml_string_array(&text, "symbols", &missing_syms) {
            text = updated;
            applied.push(format!(
                "Added missing [lexer].symbols: {}",
                missing_syms.join(", ")
            ));
        }
    }

    // 2. Add missing emit sections
    let missing_secs: Vec<String> = issues
        .iter()
        .filter_map(|i| match &i.fix {
            Some(SpecFix::AddSection(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();
    if !missing_secs.is_empty() {
        if let Some(updated) = append_to_toml_string_array(&text, "sections", &missing_secs) {
            text = updated;
            applied.push(format!(
                "Added missing [emit].sections: {}",
                missing_secs.join(", ")
            ));
        }
    }

    // 3. Fix filter typos inside {{ ... }}
    for issue in &issues {
        if let Some(SpecFix::FixFilterTypo { from, to }) = &issue.fix {
            let re = Regex::new(&format!(r"(\|\s*){}\b", regex::escape(from))).unwrap();
            let next = re.replace_all(&text, format!("${{1}}{to}")).to_string();
            if next != text {
                text = next;
                applied.push(format!("Fixed template filter typo '{from}' -> '{to}'"));
            }
        }
    }

    // 4. Fix undefined rule reference typos on the defining rule's lines
    for issue in &issues {
        if let Some(SpecFix::FixRuleRefTypo {
            rule_name,
            from,
            to,
        }) = &issue.fix
        {
            let rule_re = Regex::new(&format!(r"(?m)^(\s*{}\s*=.*)$", regex::escape(rule_name)))
                .unwrap();
            let word_re = Regex::new(&format!(r"\b{}\b", regex::escape(from))).unwrap();
            let mut changed = false;
            let next = rule_re
                .replace(&text, |caps: &regex::Captures| {
                    let line = &caps[1];
                    let replaced = word_re.replace_all(line, to.as_str()).to_string();
                    if replaced != line {
                        changed = true;
                    }
                    replaced
                })
                .to_string();
            if changed {
                text = next;
                applied.push(format!(
                    "Fixed rule reference typo in '{rule_name}': '{from}' -> '{to}'"
                ));
            }
        }
    }

    // 5. Append stub [[emit.rules.<Node>]] blocks for missing AST nodes
    let mut stubs = Vec::new();
    for issue in &issues {
        if let Some(SpecFix::AddEmitRuleStub { node, fields }) = &issue.fix {
            let tpl = if fields.is_empty() {
                format!("/* TODO: emit {node} */")
            } else {
                fields
                    .iter()
                    .map(|f| format!("{{{{ {f} }}}}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            stubs.push(format!(
                "\n[[emit.rules.{node}]]\ntemplate = \"{}\"\n",
                tpl.replace('\"', "\\\"")
            ));
            applied.push(format!("Added stub [[emit.rules.{node}]]"));
        }
    }
    if !stubs.is_empty() {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        for s in stubs {
            text.push_str(&s);
        }
    }

    (text, applied)
}

fn append_to_toml_string_array(text: &str, key: &str, items: &[String]) -> Option<String> {
    // Find `key = [` (supporting single-line or multi-line array)
    let re = Regex::new(&format!(r"(?m)^\s*{}\s*=\s*\[", regex::escape(key))).ok()?;
    let m = re.find(text)?;
    let open_pos = m.end();
    let bytes = text.as_bytes();
    let mut i = open_pos;
    let mut in_quote: Option<u8> = None;
    let mut close_pos = None;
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
        } else if b == b']' {
            close_pos = Some(i);
            break;
        }
        i += 1;
    }
    let close = close_pos?;
    let inside = text[open_pos..close].trim();
    let formatted_items: Vec<String> = items
        .iter()
        .map(|s| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    let insertion = if inside.is_empty() {
        formatted_items.join(", ")
    } else if inside.ends_with(',') {
        format!(" {}", formatted_items.join(", "))
    } else {
        format!(", {}", formatted_items.join(", "))
    };
    let mut out = String::with_capacity(text.len() + insertion.len() + 2);
    out.push_str(&text[..close]);
    out.push_str(&insertion);
    out.push_str(&text[close..]);
    Some(out)
}
