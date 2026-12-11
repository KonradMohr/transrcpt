use std::collections::HashSet;

use crate::corrector::closest_match;
use crate::diagnostic::{Diagnostic, Span, TranspileError};
use crate::emitter::Emitter;
use crate::lexer::{Lexer, Token};
use crate::parser::{ParseErrorDetail, Parser};
use crate::spec::{BlockStyle, LangSpec};
use crate::transform::apply_transforms;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedSourceFix {
    pub line: usize,
    pub col: usize,
    pub description: String,
}

#[derive(Debug)]
pub struct SourceFixReport {
    pub corrected: String,
    pub fixes: Vec<AppliedSourceFix>,
    pub remaining_error: Option<TranspileError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Progress {
    succeeded: bool,
    byte_pos: usize,
}

enum CheckResult {
    Ok,
    LexErr(Diagnostic),
    ParseErr(ParseErrorDetail, Vec<Token>),
    OtherErr(TranspileError),
}

pub fn correct_source(spec: &LangSpec, source: &str) -> SourceFixReport {
    let mut current = source.to_string();
    let mut fixes = Vec::new();
    const MAX_PASSES: usize = 16;

    for _ in 0..MAX_PASSES {
        match check_source(spec, &current) {
            CheckResult::Ok => {
                return SourceFixReport {
                    corrected: current,
                    fixes,
                    remaining_error: None,
                };
            }
            CheckResult::OtherErr(err) => {
                return SourceFixReport {
                    corrected: current,
                    fixes,
                    remaining_error: Some(err),
                };
            }
            CheckResult::LexErr(diag) => {
                if let Some((next_src, fix)) = try_fix_lex_error(spec, &current, &diag) {
                    current = next_src;
                    fixes.push(fix);
                } else {
                    return SourceFixReport {
                        corrected: current,
                        fixes,
                        remaining_error: Some(TranspileError::Lex(diag)),
                    };
                }
            }
            CheckResult::ParseErr(detail, tokens) => {
                if let Some((next_src, fix)) =
                    try_fix_parse_error(spec, &current, &detail, &tokens)
                {
                    current = next_src;
                    fixes.push(fix);
                } else {
                    return SourceFixReport {
                        corrected: current,
                        fixes,
                        remaining_error: Some(TranspileError::Parse(detail.diagnostic)),
                    };
                }
            }
        }
    }

    let remaining = match check_source(spec, &current) {
        CheckResult::Ok => None,
        CheckResult::LexErr(d) => Some(TranspileError::Lex(d)),
        CheckResult::ParseErr(d, _) => Some(TranspileError::Parse(d.diagnostic)),
        CheckResult::OtherErr(e) => Some(e),
    };

    SourceFixReport {
        corrected: current,
        fixes,
        remaining_error: remaining,
    }
}

fn check_source(spec: &LangSpec, source: &str) -> CheckResult {
    let lexer = match Lexer::new(&spec.lexer) {
        Ok(l) => l,
        Err(e) => return CheckResult::OtherErr(e),
    };
    let tokens = match lexer.tokenize(source) {
        Ok(t) => t,
        Err(TranspileError::Lex(d)) => return CheckResult::LexErr(d),
        Err(e) => return CheckResult::OtherErr(e),
    };
    let parser = match Parser::new(&spec.grammar, &spec.lexer) {
        Ok(p) => p,
        Err(e) => return CheckResult::OtherErr(e),
    };
    let ast = match parser.parse_detailed(&tokens) {
        Ok(a) => a,
        Err(detail) => return CheckResult::ParseErr(detail, tokens),
    };
    let ast = match apply_transforms(ast, &spec.transforms) {
        Ok(a) => a,
        Err(e) => return CheckResult::OtherErr(e),
    };
    let emitter = Emitter::new(&spec.emit);
    match emitter.emit(&ast) {
        Ok(_) => CheckResult::Ok,
        Err(e) => CheckResult::OtherErr(e),
    }
}

fn eval_progress(spec: &LangSpec, source: &str) -> Progress {
    match check_source(spec, source) {
        CheckResult::Ok => Progress {
            succeeded: true,
            byte_pos: usize::MAX,
        },
        CheckResult::LexErr(d) => Progress {
            succeeded: false,
            byte_pos: d.span.map_or(0, |s| s.start),
        },
        CheckResult::ParseErr(d, tokens) => {
            let pos = tokens
                .get(d.token_index)
                .map(|t| t.span.start)
                .unwrap_or(0);
            Progress {
                succeeded: false,
                byte_pos: pos,
            }
        }
        CheckResult::OtherErr(_) => Progress {
            succeeded: false,
            byte_pos: source.len(),
        },
    }
}

fn try_fix_lex_error(
    spec: &LangSpec,
    source: &str,
    diag: &Diagnostic,
) -> Option<(String, AppliedSourceFix)> {
    let span = diag.span?;

    // 1. Smart quotes -> ASCII quotes
    if let Some(ch) = source.get(span.start..)?.chars().next() {
        let replacement = match ch {
            '“' | '”' if spec.lexer.strings.iter().any(|s| s.open == "\"") => Some("\""),
            '‘' | '’' if spec.lexer.strings.iter().any(|s| s.open == "'") => Some("'"),
            _ => None,
        };
        if let Some(rep) = replacement {
            let mut next = String::with_capacity(source.len());
            next.push_str(&source[..span.start]);
            next.push_str(rep);
            next.push_str(&source[span.start + ch.len_utf8()..]);
            return Some((
                next,
                AppliedSourceFix {
                    line: span.line,
                    col: span.col,
                    description: format!("Replaced smart quote '{ch}' with '{rep}'"),
                },
            ));
        }
    }

    // 2. Inconsistent unindent -> snap to nearest valid indent level from prior lines
    if diag.message.contains("Inconsistent unindent") && spec.lexer.block_style == BlockStyle::Indent
    {
        if let Some((next, target_indent)) = fix_inconsistent_unindent(source, span.line) {
            return Some((
                next,
                AppliedSourceFix {
                    line: span.line,
                    col: 1,
                    description: format!("Adjusted inconsistent indentation to {target_indent} spaces"),
                },
            ));
        }
    }

    // 3. Unterminated string literal -> append closing quote before newline/EOF
    if diag.message.contains("Unterminated") && diag.message.contains("string") {
        let rest = source.get(span.start..)?;
        let mut sorted_strings = spec.lexer.strings.clone();
        sorted_strings.sort_by(|a, b| b.open.len().cmp(&a.open.len()));
        if let Some(str_spec) = sorted_strings.iter().find(|s| rest.starts_with(&s.open)) {
            let line_end_rel = rest.find('\n').unwrap_or(rest.len());
            let mut insert_pos = span.start + line_end_rel;
            if insert_pos > span.start && source.as_bytes()[insert_pos - 1] == b'\r' {
                insert_pos -= 1;
            }
            let mut next = String::with_capacity(source.len() + str_spec.close.len());
            next.push_str(&source[..insert_pos]);
            next.push_str(&str_spec.close);
            next.push_str(&source[insert_pos..]);
            return Some((
                next,
                AppliedSourceFix {
                    line: span.line,
                    col: span.col,
                    description: format!("Closed unterminated string with '{}'", str_spec.close),
                },
            ));
        }
    }

    None
}

fn fix_inconsistent_unindent(source: &str, target_line_1based: usize) -> Option<(String, usize)> {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    if target_line_1based == 0 || target_line_1based > lines.len() {
        return None;
    }

    let mut stack = vec![0usize];
    for line in &lines[..target_line_1based - 1] {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.trim().is_empty() {
            continue;
        }
        let indent = trimmed
            .bytes()
            .take_while(|b| *b == b' ' || *b == b'\t')
            .fold(0usize, |acc, b| acc + if b == b'\t' { 4 } else { 1 });
        let top = *stack.last().unwrap_or(&0);
        if indent > top {
            stack.push(indent);
        } else if indent < top {
            while stack.last().is_some_and(|&v| v > indent) {
                stack.pop();
            }
        }
    }

    let cur_line = lines[target_line_1based - 1];
    let cur_ws_bytes = cur_line
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();
    let cur_indent = cur_line[..cur_ws_bytes]
        .bytes()
        .fold(0usize, |acc, b| acc + if b == b'\t' { 4 } else { 1 });

    // Pick closest level from stack
    let best_level = *stack
        .iter()
        .min_by_key(|&&lvl| lvl.abs_diff(cur_indent))?;

    let mut out = String::with_capacity(source.len() + 8);
    for (idx, line) in lines.iter().enumerate() {
        if idx + 1 == target_line_1based {
            out.push_str(&" ".repeat(best_level));
            out.push_str(&line[cur_ws_bytes..]);
        } else {
            out.push_str(line);
        }
    }
    Some((out, best_level))
}

fn try_fix_parse_error(
    spec: &LangSpec,
    source: &str,
    detail: &ParseErrorDetail,
    tokens: &[Token],
) -> Option<(String, AppliedSourceFix)> {
    let cur_pos = tokens
        .get(detail.token_index)
        .map(|t| t.span.start)
        .unwrap_or(0);
    let cur_prog = Progress {
        succeeded: false,
        byte_pos: cur_pos,
    };

    let mut best: Option<(Progress, String, AppliedSourceFix)> = None;

    // 1. Keyword typo near failure point (token at index, previous token, or line-start token)
    let mut candidate_ident_indices = Vec::new();
    if detail.token_index < tokens.len() {
        candidate_ident_indices.push(detail.token_index);
    }
    if detail.token_index > 0 {
        candidate_ident_indices.push(detail.token_index - 1);
    }
    if let Some(fail_tok) = tokens.get(detail.token_index) {
        if let Some(first_on_line) = tokens
            .iter()
            .position(|t| t.span.line == fail_tok.span.line && t.kind == "IDENT")
        {
            if !candidate_ident_indices.contains(&first_on_line) {
                candidate_ident_indices.push(first_on_line);
            }
        }
    }

    let kw_refs: Vec<&str> = spec.lexer.keywords.iter().map(|s| s.as_str()).collect();
    for idx in candidate_ident_indices {
        let Some(tok) = tokens.get(idx) else {
            continue;
        };
        if tok.kind != "IDENT" || tok.text.len() < 2 {
            continue;
        }
        let max_d = if tok.text.len() <= 4 { 1 } else { 2 };
        if let Some(kw) = closest_match(&tok.text, kw_refs.iter().copied(), max_d) {
            if let Some(cand_src) = replace_span(source, tok.span, kw) {
                consider_candidate(
                    spec,
                    cur_prog,
                    &mut best,
                    cand_src,
                    AppliedSourceFix {
                        line: tok.span.line,
                        col: tok.span.col,
                        description: format!("Replaced typo '{}' with keyword '{kw}'", tok.text),
                    },
                );
            }
        }
    }

    // If a keyword fix already resolves the parse completely, return it immediately
    if let Some((prog, src, fix)) = &best {
        if prog.succeeded {
            return Some((src.clone(), fix.clone()));
        }
    }

    // 2. Missing expected literal token (e.g., ':', ';', ')', ']', '}', ',')
    if let Some(fail_tok) = tokens.get(detail.token_index) {
        let mut expected_lits: Vec<String> = detail
            .expected
            .iter()
            .filter_map(|e| {
                e.strip_prefix('\'')
                    .and_then(|s| s.strip_suffix('\''))
                    .map(|s| s.to_string())
            })
            .collect();
        // Prioritize common structural punctuation first
        expected_lits.sort_by_key(|lit| match lit.as_str() {
            ":" | ";" | ")" | "]" | "}" | "," => 0,
            "=" => 1,
            _ => 2,
        });
        expected_lits.dedup();

        let (insert_pos, line, col) = if matches!(
            fail_tok.kind.as_str(),
            "NEWLINE" | "DEDENT" | "EOF"
        ) && detail.token_index > 0
        {
            let prev = find_prev_non_layout_token(tokens, detail.token_index);
            (prev.span.end, prev.span.line, prev.span.col + prev.text.chars().count())
        } else {
            (fail_tok.span.start, fail_tok.span.line, fail_tok.span.col)
        };

        for lit in &expected_lits {
            if insert_pos > source.len() {
                continue;
            }
            let mut cand_src = String::with_capacity(source.len() + lit.len() + 2);
            cand_src.push_str(&source[..insert_pos]);
            let needs_space_before = lit.chars().all(|c| c.is_alphanumeric() || c == '_')
                && source[..insert_pos]
                    .chars()
                    .last()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_');
            let needs_space_after = lit.chars().all(|c| c.is_alphanumeric() || c == '_')
                && source[insert_pos..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_');
            if needs_space_before {
                cand_src.push(' ');
            }
            cand_src.push_str(lit);
            if needs_space_after {
                cand_src.push(' ');
            }
            cand_src.push_str(&source[insert_pos..]);

            consider_candidate(
                spec,
                cur_prog,
                &mut best,
                cand_src,
                AppliedSourceFix {
                    line,
                    col,
                    description: format!("Inserted missing '{lit}'"),
                },
            );
        }

        // 3. `=` vs `==` confusion
        let symbol_set: HashSet<&str> = spec.lexer.symbols.iter().map(|s| s.as_str()).collect();
        if fail_tok.text == "=" && symbol_set.contains("==") {
            if let Some(cand_src) = replace_span(source, fail_tok.span, "==") {
                consider_candidate(
                    spec,
                    cur_prog,
                    &mut best,
                    cand_src,
                    AppliedSourceFix {
                        line: fail_tok.span.line,
                        col: fail_tok.span.col,
                        description: "Replaced '=' with '==' in comparison".to_string(),
                    },
                );
            }
        } else if fail_tok.text == "==" && symbol_set.contains("=") {
            if let Some(cand_src) = replace_span(source, fail_tok.span, "=") {
                consider_candidate(
                    spec,
                    cur_prog,
                    &mut best,
                    cand_src,
                    AppliedSourceFix {
                        line: fail_tok.span.line,
                        col: fail_tok.span.col,
                        description: "Replaced '==' with '=' in assignment".to_string(),
                    },
                );
            }
        }

        // 4. Missing block indentation when INDENT is expected
        if spec.lexer.block_style == BlockStyle::Indent
            && detail.expected.iter().any(|e| e == "INDENT")
        {
            if let Some(cand_src) = indent_line_by_four(source, fail_tok.span.line) {
                consider_candidate(
                    spec,
                    cur_prog,
                    &mut best,
                    cand_src,
                    AppliedSourceFix {
                        line: fail_tok.span.line,
                        col: 1,
                        description: "Indented block body by 4 spaces".to_string(),
                    },
                );
            }
        }

        // 5. Stray closing delimiter
        if matches!(fail_tok.text.as_str(), ")" | "]" | "}") {
            if let Some(cand_src) = replace_span(source, fail_tok.span, "") {
                consider_candidate(
                    spec,
                    cur_prog,
                    &mut best,
                    cand_src,
                    AppliedSourceFix {
                        line: fail_tok.span.line,
                        col: fail_tok.span.col,
                        description: format!("Removed stray '{}'", fail_tok.text),
                    },
                );
            }
        }
    }

    best.map(|(_, src, fix)| (src, fix))
}

fn consider_candidate(
    spec: &LangSpec,
    cur_prog: Progress,
    best: &mut Option<(Progress, String, AppliedSourceFix)>,
    cand_src: String,
    fix: AppliedSourceFix,
) {
    let prog = eval_progress(spec, &cand_src);
    if prog > cur_prog {
        let take = match best {
            None => true,
            Some((b_prog, _, _)) => prog > *b_prog,
        };
        if take {
            *best = Some((prog, cand_src, fix));
        }
    }
}

fn find_prev_non_layout_token(tokens: &[Token], mut idx: usize) -> &Token {
    while idx > 0 {
        idx -= 1;
        let t = &tokens[idx];
        if !matches!(t.kind.as_str(), "NEWLINE" | "INDENT" | "DEDENT" | "EOF") {
            return t;
        }
    }
    &tokens[0]
}

fn replace_span(source: &str, span: Span, replacement: &str) -> Option<String> {
    if span.start > span.end || span.end > source.len() {
        return None;
    }
    let mut out = String::with_capacity(source.len() + replacement.len());
    out.push_str(&source[..span.start]);
    out.push_str(replacement);
    out.push_str(&source[span.end..]);
    Some(out)
}

fn indent_line_by_four(source: &str, line_1based: usize) -> Option<String> {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    if line_1based == 0 || line_1based > lines.len() {
        return None;
    }
    let mut out = String::with_capacity(source.len() + 4);
    for (idx, line) in lines.iter().enumerate() {
        if idx + 1 == line_1based {
            out.push_str("    ");
        }
        out.push_str(line);
    }
    Some(out)
}
