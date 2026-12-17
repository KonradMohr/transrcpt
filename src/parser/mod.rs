pub mod ast;
pub mod pratt;
pub mod rule_parser;

use std::collections::{BTreeMap, HashMap};

use crate::diagnostic::{Diagnostic, TranspileError};
use crate::lexer::{InterpPart, Lexer, Token};
use crate::spec::{GrammarSpec, LexerSpec, RuleDef};
use ast::AstValue;
use rule_parser::{parse_peg_rule, PegExpr};

#[derive(Debug, Clone)]
pub struct ParseErrorDetail {
    pub diagnostic: Diagnostic,
    pub token_index: usize,
    pub expected: Vec<String>,
}

struct CompiledRule {
    def: RuleDef,
    expr: PegExpr,
}

pub struct Parser<'a> {
    grammar: &'a GrammarSpec,
    lexer_spec: &'a LexerSpec,
    rules: HashMap<String, CompiledRule>,
    pub(crate) tokens: Vec<Token>,
    memo: HashMap<(String, usize), Result<(AstValue, usize), usize>>,
    furthest_pos: usize,
    furthest_expected: Vec<String>,
}

impl<'a> Parser<'a> {
    pub fn new(grammar: &'a GrammarSpec, lexer_spec: &'a LexerSpec) -> Result<Self, TranspileError> {
        let mut rules = HashMap::new();
        for (name, def) in &grammar.rules {
            let expr = parse_peg_rule(def.pattern())?;
            rules.insert(
                name.clone(),
                CompiledRule {
                    def: def.clone(),
                    expr,
                },
            );
        }
        Ok(Self {
            grammar,
            lexer_spec,
            rules,
            tokens: Vec::new(),
            memo: HashMap::new(),
            furthest_pos: 0,
            furthest_expected: Vec::new(),
        })
    }

    pub fn parse(self, tokens: &[Token]) -> Result<AstValue, TranspileError> {
        self.parse_detailed(tokens)
            .map_err(|detail| TranspileError::Parse(detail.diagnostic))
    }

    pub fn parse_detailed(mut self, tokens: &[Token]) -> Result<AstValue, ParseErrorDetail> {
        self.tokens = tokens.to_vec();
        self.memo.clear();
        self.furthest_pos = 0;
        self.furthest_expected.clear();

        let entry = self.grammar.entry.clone();
        match self.eval_rule(&entry, 0) {
            Ok((val, _end_pos)) => Ok(val),
            Err(_) => {
                let tok = self
                    .tokens
                    .get(self.furthest_pos)
                    .or_else(|| self.tokens.last());
                let (span, found) = match tok {
                    Some(t) => (
                        Some(t.span),
                        if t.text.is_empty() {
                            t.kind.clone()
                        } else {
                            format!("{} ({:?})", t.kind, t.text)
                        },
                    ),
                    None => (None, "EOF".to_string()),
                };
                let mut uniq = self.furthest_expected.clone();
                uniq.sort();
                uniq.dedup();

                let expected = if uniq.is_empty() {
                    "valid syntax".to_string()
                } else {
                    let mut display = uniq.clone();
                    if display.len() > 5 {
                        display.truncate(5);
                        display.push("...".to_string());
                    }
                    display.join(", ")
                };
                let mut diag = Diagnostic::new(format!(
                    "Unexpected {found}, expected {expected}"
                ));
                if let Some(sp) = span {
                    diag = diag.with_span(sp);
                }
                Err(ParseErrorDetail {
                    diagnostic: diag,
                    token_index: self.furthest_pos,
                    expected: uniq,
                })
            }
        }
    }

    pub(crate) fn record_failure(&mut self, pos: usize, expected: String) {
        if pos > self.furthest_pos {
            self.furthest_pos = pos;
            self.furthest_expected.clear();
            self.furthest_expected.push(expected);
        } else if pos == self.furthest_pos && !self.furthest_expected.contains(&expected) {
            self.furthest_expected.push(expected);
        }
    }

    pub(crate) fn eval_rule(
        &mut self,
        rule_name: &str,
        pos: usize,
    ) -> Result<(AstValue, usize), usize> {
        let key = (rule_name.to_string(), pos);
        if let Some(cached) = self.memo.get(&key) {
            return cached.clone();
        }

        // Check if this rule is the configured Pratt expression rule
        if let Some(expr_spec) = &self.grammar.expressions {
            if expr_spec.rule_name == rule_name {
                let res = self.parse_pratt_expr(expr_spec, pos, 0);
                self.memo.insert(key, res.clone());
                return res;
            }
        }

        let compiled = match self.rules.get(rule_name) {
            Some(r) => (r.def.clone(), r.expr.clone()),
            None => {
                // Unknown rule
                self.record_failure(pos, format!("defined rule '{rule_name}'"));
                return Err(pos);
            }
        };
        let (def, expr) = compiled;

        let res = match self.eval_peg(&expr, pos) {
            Ok((val, end_pos, captures)) => {
                let start_span = self.tokens.get(pos).map(|t| t.span).unwrap_or_default();
                let end_span = if end_pos > pos {
                    self.tokens.get(end_pos - 1).map(|t| t.span).unwrap_or(start_span)
                } else {
                    start_span
                };
                let span = start_span.merge(end_span);

                let out_val = if def.is_transparent() {
                    if captures.len() == 1 {
                        captures.into_values().next().unwrap()
                    } else if !captures.is_empty() {
                        AstValue::Node {
                            kind: def.node_name(rule_name).to_string(),
                            fields: captures,
                            span,
                        }
                    } else {
                        val
                    }
                } else {
                    AstValue::Node {
                        kind: def.node_name(rule_name).to_string(),
                        fields: captures,
                        span,
                    }
                };
                Ok((out_val, end_pos))
            }
            Err(err_pos) => {
                if let Some(lbl) = def.label() {
                    if err_pos >= self.furthest_pos {
                        self.record_failure(err_pos, lbl.to_string());
                    }
                }
                Err(err_pos)
            }
        };

        self.memo.insert(key, res.clone());
        res
    }

    fn eval_peg(
        &mut self,
        expr: &PegExpr,
        pos: usize,
    ) -> Result<(AstValue, usize, BTreeMap<String, AstValue>), usize> {
        match expr {
            PegExpr::Empty => Ok((AstValue::Null, pos, BTreeMap::new())),
            PegExpr::Literal(lit) => {
                if let Some(tok) = self.tokens.get(pos) {
                    if self.is_literal_token(tok, lit) {
                        return Ok((AstValue::Token(tok.clone()), pos + 1, BTreeMap::new()));
                    }
                }
                self.record_failure(pos, format!("'{lit}'"));
                Err(pos)
            }
            PegExpr::TokenKind(kind) => {
                if let Some(tok) = self.tokens.get(pos).cloned() {
                    if tok.kind == *kind {
                        let next_pos = if kind == "EOF" { pos } else { pos + 1 };
                        let val = if let Some(parts) = &tok.interp_parts {
                            self.build_fstring_node(&tok, parts)?
                        } else {
                            AstValue::Token(tok)
                        };
                        return Ok((val, next_pos, BTreeMap::new()));
                    }
                }
                self.record_failure(pos, kind.clone());
                Err(pos)
            }
            PegExpr::RuleRef(name) => {
                let (val, next_pos) = self.eval_rule(name, pos)?;
                Ok((val, next_pos, BTreeMap::new()))
            }
            PegExpr::And(inner) => {
                self.eval_peg(inner, pos)?;
                Ok((AstValue::Null, pos, BTreeMap::new()))
            }
            PegExpr::Not(inner) => {
                if self.eval_peg(inner, pos).is_ok() {
                    Err(pos)
                } else {
                    Ok((AstValue::Null, pos, BTreeMap::new()))
                }
            }
            PegExpr::Capture { name, expr: inner } => {
                let (val, next_pos, mut sub_caps) = self.eval_peg(inner, pos)?;
                sub_caps.insert(name.clone(), val.clone());
                Ok((val, next_pos, sub_caps))
            }
            PegExpr::Choice(alts) => {
                let mut furthest = pos;
                for alt in alts {
                    match self.eval_peg(alt, pos) {
                        Ok(ok) => return Ok(ok),
                        Err(e) => {
                            if e > furthest {
                                furthest = e;
                            }
                        }
                    }
                }
                Err(furthest)
            }
            PegExpr::Seq(items) => {
                let mut cur = pos;
                let mut merged_caps = BTreeMap::new();
                let mut non_trivial = Vec::new();
                let mut all_vals = Vec::new();

                for item in items {
                    let (val, next_pos, caps) = self.eval_peg(item, cur)?;
                    cur = next_pos;
                    for (k, v) in caps {
                        merged_caps.insert(k, v);
                    }
                    if !is_assertion_expr(item) {
                        all_vals.push(val.clone());
                        if !is_trivial_expr(item) {
                            non_trivial.push(val);
                        }
                    }
                }

                let chosen = if !non_trivial.is_empty() {
                    non_trivial
                } else {
                    all_vals
                };
                let ret_val = match chosen.len() {
                    0 => AstValue::Null,
                    1 => chosen.into_iter().next().unwrap(),
                    _ => AstValue::List(chosen),
                };
                Ok((ret_val, cur, merged_caps))
            }
            PegExpr::Repeat { expr: inner, min, max } => {
                let mut cur = pos;
                let mut items = Vec::new();
                let mut last_caps = BTreeMap::new();

                loop {
                    if let Some(m) = max {
                        if items.len() >= *m {
                            break;
                        }
                    }
                    match self.eval_peg(inner, cur) {
                        Ok((val, next_pos, caps)) => {
                            if next_pos == cur {
                                // Prevent infinite loop on nullable match
                                break;
                            }
                            cur = next_pos;
                            items.push(val);
                            if *max == Some(1) {
                                last_caps = caps;
                            }
                        }
                        Err(err_pos) => {
                            if items.len() < *min {
                                return Err(err_pos);
                            }
                            break;
                        }
                    }
                }

                if items.len() < *min {
                    return Err(cur);
                }

                if *max == Some(1) {
                    let val = items.into_iter().next().unwrap_or(AstValue::Null);
                    Ok((val, cur, last_caps))
                } else {
                    Ok((AstValue::List(items), cur, BTreeMap::new()))
                }
            }
            PegExpr::Sep {
                item,
                sep,
                min,
                allow_trailing,
            } => {
                let mut cur = pos;
                let mut items = Vec::new();

                match self.eval_peg(item, cur) {
                    Ok((first_val, next_pos, _)) => {
                        items.push(first_val);
                        cur = next_pos;
                        loop {
                            let sep_res = self.eval_peg(sep, cur);
                            match sep_res {
                                Ok((_, after_sep, _)) => {
                                    match self.eval_peg(item, after_sep) {
                                        Ok((next_val, after_item, _)) => {
                                            if after_item == cur {
                                                break;
                                            }
                                            items.push(next_val);
                                            cur = after_item;
                                        }
                                        Err(_) => {
                                            if *allow_trailing {
                                                cur = after_sep;
                                            }
                                            break;
                                        }
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                    }
                    Err(err_pos) => {
                        if *min > 0 {
                            return Err(err_pos);
                        }
                    }
                }

                if items.len() < *min {
                    return Err(cur);
                }
                Ok((AstValue::List(items), cur, BTreeMap::new()))
            }
        }
    }

    fn build_fstring_node(
        &self,
        tok: &Token,
        parts: &[InterpPart],
    ) -> Result<AstValue, usize> {
        let mut ast_parts = Vec::new();
        for part in parts {
            match part {
                InterpPart::Literal(s) => {
                    let mut fields = BTreeMap::new();
                    fields.insert("text".to_string(), AstValue::Str(s.clone()));
                    ast_parts.push(AstValue::Node {
                        kind: "FStringLit".to_string(),
                        fields,
                        span: tok.span,
                    });
                }
                InterpPart::Expr(code, offset, line, col) => {
                    let lexer = Lexer::new(self.lexer_spec).map_err(|_| 0usize)?;
                    let mut sub_tokens = lexer.tokenize(code).map_err(|_| 0usize)?;
                    for st in &mut sub_tokens {
                        st.span.start += offset;
                        st.span.end += offset;
                        if st.span.line == 1 {
                            st.span.col += col.saturating_sub(1);
                        }
                        st.span.line += line.saturating_sub(1);
                    }
                    let mut sub_parser = Parser::new(self.grammar, self.lexer_spec).map_err(|_| 0usize)?;
                    sub_parser.tokens = sub_tokens;
                    let expr_rule = self
                        .grammar
                        .expressions
                        .as_ref()
                        .map(|e| e.rule_name.as_str())
                        .unwrap_or("expr");
                    let (expr_ast, end_pos) = sub_parser.eval_rule(expr_rule, 0)?;
                    // Ensure entire interpolated expression was consumed (except optional trailing NEWLINE / EOF)
                    let rem = sub_parser.tokens.get(end_pos).map(|t| t.kind.as_str());
                    if !matches!(rem, Some("EOF") | Some("NEWLINE") | None) {
                        return Err(0);
                    }
                    let span = expr_ast.span();
                    let mut fields = BTreeMap::new();
                    fields.insert("expr".to_string(), expr_ast);
                    ast_parts.push(AstValue::Node {
                        kind: "FStringExpr".to_string(),
                        fields,
                        span,
                    });
                }
            }
        }
        let mut fields = BTreeMap::new();
        fields.insert("parts".to_string(), AstValue::List(ast_parts));
        Ok(AstValue::Node {
            kind: "FString".to_string(),
            fields,
            span: tok.span,
        })
    }
}

fn is_assertion_expr(expr: &PegExpr) -> bool {
    matches!(expr, PegExpr::And(_) | PegExpr::Not(_))
}

fn is_trivial_expr(expr: &PegExpr) -> bool {
    match expr {
        PegExpr::Literal(_) => true,
        PegExpr::TokenKind(k) => matches!(k.as_str(), "NEWLINE" | "INDENT" | "DEDENT" | "EOF"),
        _ => false,
    }
}
