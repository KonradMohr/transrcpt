use regex::Regex;
use std::collections::HashSet;

use crate::diagnostic::{Diagnostic, Span, TranspileError};
use crate::spec::{BlockCommentSpec, BlockStyle, LexerSpec, StringSpec};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterpPart {
    Literal(String),
    Expr(String, usize, usize, usize), // (code, byte_offset, line, col)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: String,
    pub text: String,
    pub span: Span,
    pub interp_parts: Option<Vec<InterpPart>>,
}

pub struct Lexer {
    spec: LexerSpec,
    ident_re: Regex,
    number_res: Vec<(String, Regex)>,
    extra_res: Vec<(String, Regex)>,
    keywords: HashSet<String>,
    sorted_strings: Vec<StringSpec>,
    sorted_symbols: Vec<String>,
}

impl Lexer {
    pub fn new(spec: &LexerSpec) -> Result<Self, TranspileError> {
        let ident_re = Regex::new(&format!("^(?:{})", spec.ident_pattern))
            .map_err(|e| TranspileError::Spec(format!("Invalid ident_pattern: {e}")))?;

        let mut number_res = Vec::new();
        for n in &spec.numbers {
            let re = Regex::new(&format!("^(?:{})", n.pattern)).map_err(|e| {
                TranspileError::Spec(format!("Invalid number pattern '{}': {e}", n.kind))
            })?;
            number_res.push((n.kind.clone(), re));
        }

        let mut extra_res = Vec::new();
        for ex in &spec.extra_tokens {
            let re = Regex::new(&format!("^(?:{})", ex.pattern)).map_err(|e| {
                TranspileError::Spec(format!("Invalid extra_token pattern '{}': {e}", ex.kind))
            })?;
            extra_res.push((ex.kind.clone(), re));
        }

        let keywords: HashSet<String> = spec.keywords.iter().cloned().collect();

        let mut sorted_strings = spec.strings.clone();
        sorted_strings.sort_by(|a, b| b.open.len().cmp(&a.open.len()));

        let mut sorted_symbols = spec.symbols.clone();
        sorted_symbols.sort_by(|a, b| b.len().cmp(&a.len()));

        Ok(Self {
            spec: spec.clone(),
            ident_re,
            number_res,
            extra_res,
            keywords,
            sorted_strings,
            sorted_symbols,
        })
    }

    pub fn tokenize(&self, source: &str) -> Result<Vec<Token>, TranspileError> {
        let mut tokens = Vec::new();
        let mut pos = 0usize;
        let mut line = 1usize;
        let mut col = 1usize;

        let indent_mode = self.spec.block_style == BlockStyle::Indent;
        let sig_newlines = self.spec.has_significant_newlines();
        let mut indent_stack: Vec<usize> = vec![0];
        let mut paren_depth: usize = 0;
        let mut at_line_start = true;
        let mut line_has_tokens = false;

        let open_delims: HashSet<&str> = self
            .spec
            .indent_suppress_delimiters
            .iter()
            .map(|pair| pair[0].as_str())
            .collect();
        let close_delims: HashSet<&str> = self
            .spec
            .indent_suppress_delimiters
            .iter()
            .map(|pair| pair[1].as_str())
            .collect();

        let bytes = source.as_bytes();
        let len = bytes.len();

        while pos < len {
            // Handle indentation at start of physical line when in indent mode and not inside delimiters
            if indent_mode && at_line_start && paren_depth == 0 {
                // Measure spaces/tabs
                let line_start_pos = pos;
                let mut indent_cols = 0usize;
                let mut scan = pos;
                while scan < len {
                    match bytes[scan] {
                        b' ' => {
                            indent_cols += 1;
                            scan += 1;
                        }
                        b'\t' => {
                            indent_cols += 4;
                            scan += 1;
                        }
                        _ => break,
                    }
                }

                // Check if this line is blank or comment-only
                if scan >= len {
                    break;
                }
                if bytes[scan] == b'\n' || (bytes[scan] == b'\r' && bytes.get(scan + 1) == Some(&b'\n'))
                {
                    let nl_len = if bytes[scan] == b'\r' { 2 } else { 1 };
                    pos = scan + nl_len;
                    line += 1;
                    col = 1;
                    at_line_start = true;
                    line_has_tokens = false;
                    continue;
                }
                if self.starts_line_comment(&source[scan..]).is_some() {
                    // Skip to end of line
                    pos = scan;
                    while pos < len && bytes[pos] != b'\n' {
                        pos += 1;
                    }
                    if pos < len && bytes[pos] == b'\n' {
                        pos += 1;
                        line += 1;
                    }
                    col = 1;
                    at_line_start = true;
                    line_has_tokens = false;
                    continue;
                }
                if let Some(bc) = self.starts_block_comment(&source[scan..]) {
                    let after_ws_pos = scan;
                    let (new_pos, new_line, new_col) =
                        self.skip_block_comment(source, after_ws_pos, line, 1 + (scan - line_start_pos), bc)?;
                    pos = new_pos;
                    line = new_line;
                    col = new_col;
                    // If the rest of the line after the block comment is empty/newline, treat as blank
                    let mut check = pos;
                    while check < len && (bytes[check] == b' ' || bytes[check] == b'\t') {
                        check += 1;
                    }
                    if check >= len || bytes[check] == b'\n' || bytes[check] == b'\r' {
                        at_line_start = false; // newline handler below will reset
                    }
                    continue;
                }

                // Real non-empty line: emit INDENT / DEDENT if indent_cols changed
                pos = scan;
                col += scan - line_start_pos;
                at_line_start = false;

                let current_indent = *indent_stack.last().unwrap_or(&0);
                if indent_cols > current_indent {
                    indent_stack.push(indent_cols);
                    tokens.push(Token {
                        kind: "INDENT".to_string(),
                        text: String::new(),
                        span: Span {
                            start: line_start_pos,
                            end: pos,
                            line,
                            col,
                        },
                        interp_parts: None,
                    });
                } else if indent_cols < current_indent {
                    while let Some(&top) = indent_stack.last() {
                        if top > indent_cols {
                            indent_stack.pop();
                            tokens.push(Token {
                                kind: "DEDENT".to_string(),
                                text: String::new(),
                                span: Span {
                                    start: line_start_pos,
                                    end: pos,
                                    line,
                                    col,
                                },
                                interp_parts: None,
                            });
                        } else {
                            break;
                        }
                    }
                    if *indent_stack.last().unwrap_or(&0) != indent_cols {
                        return Err(TranspileError::Lex(
                            Diagnostic::new(format!(
                                "Inconsistent unindent to column {indent_cols} (expected one of {:?})",
                                indent_stack
                            ))
                            .with_span(Span {
                                start: line_start_pos,
                                end: pos,
                                line,
                                col,
                            }),
                        ));
                    }
                }
                continue;
            }

            // Skip horizontal whitespace
            if bytes[pos] == b' ' || bytes[pos] == b'\t' {
                pos += 1;
                col += 1;
                continue;
            }

            // Handle newlines
            if bytes[pos] == b'\n' || (bytes[pos] == b'\r' && bytes.get(pos + 1) == Some(&b'\n')) {
                let start = pos;
                let start_col = col;
                let nl_len = if bytes[pos] == b'\r' { 2 } else { 1 };
                pos += nl_len;
                if sig_newlines && paren_depth == 0 && line_has_tokens {
                    tokens.push(Token {
                        kind: "NEWLINE".to_string(),
                        text: "\n".to_string(),
                        span: Span {
                            start,
                            end: pos,
                            line,
                            col: start_col,
                        },
                        interp_parts: None,
                    });
                }
                line += 1;
                col = 1;
                at_line_start = true;
                line_has_tokens = false;
                continue;
            }

            // Line comments
            if let Some(lc) = self.starts_line_comment(&source[pos..]) {
                let _ = lc;
                while pos < len && bytes[pos] != b'\n' {
                    pos += 1;
                    col += 1;
                }
                continue;
            }

            // Block comments
            if let Some(bc) = self.starts_block_comment(&source[pos..]) {
                let (new_pos, new_line, new_col) =
                    self.skip_block_comment(source, pos, line, col, bc)?;
                pos = new_pos;
                line = new_line;
                col = new_col;
                continue;
            }

            at_line_start = false;
            let rest = &source[pos..];

            // Strings (sorted longest-open first)
            if let Some(str_spec) = self.sorted_strings.iter().find(|s| rest.starts_with(&s.open)) {
                let (tok, new_pos, new_line, new_col) =
                    self.lex_string(source, pos, line, col, str_spec)?;
                tokens.push(tok);
                pos = new_pos;
                line = new_line;
                col = new_col;
                line_has_tokens = true;
                continue;
            }

            // Numbers
            let mut matched_num = None;
            for (kind, re) in &self.number_res {
                if let Some(m) = re.find(rest) {
                    matched_num = Some((kind.clone(), m.as_str()));
                    break;
                }
            }
            if let Some((kind, lexeme)) = matched_num {
                let start = pos;
                let char_len = lexeme.chars().count();
                pos += lexeme.len();
                let end = pos;
                tokens.push(Token {
                    kind,
                    text: lexeme.to_string(),
                    span: Span {
                        start,
                        end,
                        line,
                        col,
                    },
                    interp_parts: None,
                });
                col += char_len;
                line_has_tokens = true;
                continue;
            }

            // Extra token patterns
            let mut matched_extra = None;
            for (kind, re) in &self.extra_res {
                if let Some(m) = re.find(rest) {
                    matched_extra = Some((kind.clone(), m.as_str()));
                    break;
                }
            }
            if let Some((kind, lexeme)) = matched_extra {
                let start = pos;
                let char_len = lexeme.chars().count();
                pos += lexeme.len();
                let end = pos;
                tokens.push(Token {
                    kind,
                    text: lexeme.to_string(),
                    span: Span {
                        start,
                        end,
                        line,
                        col,
                    },
                    interp_parts: None,
                });
                col += char_len;
                line_has_tokens = true;
                continue;
            }

            // Identifiers & Keywords
            if let Some(m) = self.ident_re.find(rest) {
                let lexeme = m.as_str();
                let start = pos;
                let char_len = lexeme.chars().count();
                pos += lexeme.len();
                let end = pos;
                let kind = if self.keywords.contains(lexeme) {
                    "KEYWORD".to_string()
                } else {
                    "IDENT".to_string()
                };
                if open_delims.contains(lexeme) {
                    paren_depth += 1;
                } else if close_delims.contains(lexeme) {
                    paren_depth = paren_depth.saturating_sub(1);
                }
                tokens.push(Token {
                    kind,
                    text: lexeme.to_string(),
                    span: Span {
                        start,
                        end,
                        line,
                        col,
                    },
                    interp_parts: None,
                });
                col += char_len;
                line_has_tokens = true;
                continue;
            }

            // Symbols (maximal munch)
            if let Some(sym) = self.sorted_symbols.iter().find(|s| rest.starts_with(s.as_str())) {
                let start = pos;
                let char_len = sym.chars().count();
                pos += sym.len();
                let end = pos;
                if open_delims.contains(sym.as_str()) {
                    paren_depth += 1;
                } else if close_delims.contains(sym.as_str()) {
                    paren_depth = paren_depth.saturating_sub(1);
                }
                tokens.push(Token {
                    kind: "SYMBOL".to_string(),
                    text: sym.clone(),
                    span: Span {
                        start,
                        end,
                        line,
                        col,
                    },
                    interp_parts: None,
                });
                col += char_len;
                line_has_tokens = true;
                continue;
            }

            let bad_ch = rest.chars().next().unwrap_or('?');
            return Err(TranspileError::Lex(
                Diagnostic::new(format!("Unexpected character '{bad_ch}'"))
                    .with_span(Span {
                        start: pos,
                        end: pos + bad_ch.len_utf8(),
                        line,
                        col,
                    }),
            ));
        }

        // Flush trailing NEWLINE and DEDENTs
        if sig_newlines && line_has_tokens {
            tokens.push(Token {
                kind: "NEWLINE".to_string(),
                text: "\n".to_string(),
                span: Span {
                    start: len,
                    end: len,
                    line,
                    col,
                },
                interp_parts: None,
            });
        }

        if indent_mode {
            while indent_stack.len() > 1 {
                indent_stack.pop();
                tokens.push(Token {
                    kind: "DEDENT".to_string(),
                    text: String::new(),
                    span: Span {
                        start: len,
                        end: len,
                        line,
                        col,
                    },
                    interp_parts: None,
                });
            }
        }

        tokens.push(Token {
            kind: "EOF".to_string(),
            text: String::new(),
            span: Span {
                start: len,
                end: len,
                line,
                col,
            },
            interp_parts: None,
        });

        Ok(tokens)
    }

    fn starts_line_comment<'a>(&'a self, rest: &str) -> Option<&'a str> {
        self.spec
            .line_comments
            .iter()
            .find(|c| rest.starts_with(c.as_str()))
            .map(|s| s.as_str())
    }

    fn starts_block_comment<'a>(&'a self, rest: &str) -> Option<&'a BlockCommentSpec> {
        self.spec
            .block_comments
            .iter()
            .find(|bc| rest.starts_with(&bc.open))
    }

    fn skip_block_comment(
        &self,
        source: &str,
        start_pos: usize,
        mut line: usize,
        mut col: usize,
        bc: &BlockCommentSpec,
    ) -> Result<(usize, usize, usize), TranspileError> {
        let mut pos = start_pos + bc.open.len();
        col += bc.open.chars().count();
        let mut depth = 1usize;
        let len = source.len();

        while pos < len && depth > 0 {
            let rest = &source[pos..];
            if bc.nested && rest.starts_with(&bc.open) {
                depth += 1;
                pos += bc.open.len();
                col += bc.open.chars().count();
            } else if rest.starts_with(&bc.close) {
                depth -= 1;
                pos += bc.close.len();
                col += bc.close.chars().count();
            } else {
                let ch = rest.chars().next().unwrap();
                pos += ch.len_utf8();
                if ch == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
            }
        }

        if depth > 0 {
            return Err(TranspileError::Lex(
                Diagnostic::new("Unterminated block comment").with_span(Span {
                    start: start_pos,
                    end: start_pos + bc.open.len(),
                    line,
                    col,
                }),
            ));
        }

        Ok((pos, line, col))
    }

    fn lex_string(
        &self,
        source: &str,
        start_pos: usize,
        start_line: usize,
        start_col: usize,
        spec: &StringSpec,
    ) -> Result<(Token, usize, usize, usize), TranspileError> {
        let mut pos = start_pos + spec.open.len();
        let mut line = start_line;
        let mut col = start_col + spec.open.chars().count();
        let len = source.len();

        let escape_str = if spec.raw {
            None
        } else {
            spec.escape.as_deref().or(Some("\\"))
        };

        let mut content = String::new();
        let mut closed = false;

        if spec.interpolated {
            let interp_open = spec.interp_open.as_deref().unwrap_or("{");
            let interp_close = spec.interp_close.as_deref().unwrap_or("}");
            let mut parts: Vec<InterpPart> = Vec::new();
            let mut cur_lit = String::new();

            while pos < len {
                let rest = &source[pos..];
                if rest.starts_with(&spec.close) {
                    pos += spec.close.len();
                    col += spec.close.chars().count();
                    closed = true;
                    break;
                }

                // Escaped interp open/close like {{ or }}
                let double_open = format!("{interp_open}{interp_open}");
                let double_close = format!("{interp_close}{interp_close}");
                if rest.starts_with(&double_open) {
                    cur_lit.push_str(interp_open);
                    content.push_str(&double_open);
                    pos += double_open.len();
                    col += double_open.chars().count();
                    continue;
                }
                if rest.starts_with(&double_close) {
                    cur_lit.push_str(interp_close);
                    content.push_str(&double_close);
                    pos += double_close.len();
                    col += double_close.chars().count();
                    continue;
                }

                if rest.starts_with(interp_open) {
                    if !cur_lit.is_empty() {
                        parts.push(InterpPart::Literal(std::mem::take(&mut cur_lit)));
                    }
                    pos += interp_open.len();
                    col += interp_open.chars().count();
                    let expr_start_pos = pos;
                    let expr_start_line = line;
                    let expr_start_col = col;
                    let mut depth = 1usize;
                    let mut expr_text = String::new();
                    let mut in_quote: Option<char> = None;

                    while pos < len && depth > 0 {
                        let r = &source[pos..];
                        if let Some(q) = in_quote {
                            let ch = r.chars().next().unwrap();
                            expr_text.push(ch);
                            pos += ch.len_utf8();
                            if ch == '\n' {
                                line += 1;
                                col = 1;
                            } else {
                                col += 1;
                            }
                            if ch == '\\' && pos < len {
                                let next_ch = source[pos..].chars().next().unwrap();
                                expr_text.push(next_ch);
                                pos += next_ch.len_utf8();
                                col += 1;
                            } else if ch == q {
                                in_quote = None;
                            }
                            continue;
                        }

                        if r.starts_with(interp_open) {
                            depth += 1;
                            expr_text.push_str(interp_open);
                            pos += interp_open.len();
                            col += interp_open.chars().count();
                        } else if r.starts_with(interp_close) {
                            depth -= 1;
                            if depth > 0 {
                                expr_text.push_str(interp_close);
                            }
                            pos += interp_close.len();
                            col += interp_close.chars().count();
                        } else {
                            let ch = r.chars().next().unwrap();
                            if ch == '\'' || ch == '"' {
                                in_quote = Some(ch);
                            }
                            if ch == '\n' && !spec.multiline {
                                return Err(TranspileError::Lex(
                                    Diagnostic::new("Unterminated interpolated string")
                                        .with_span(Span {
                                            start: start_pos,
                                            end: pos,
                                            line: start_line,
                                            col: start_col,
                                        }),
                                ));
                            }
                            expr_text.push(ch);
                            pos += ch.len_utf8();
                            if ch == '\n' {
                                line += 1;
                                col = 1;
                            } else {
                                col += 1;
                            }
                        }
                    }

                    if depth > 0 {
                        return Err(TranspileError::Lex(
                            Diagnostic::new("Unterminated interpolation expression in string")
                                .with_span(Span {
                                    start: expr_start_pos,
                                    end: pos,
                                    line: expr_start_line,
                                    col: expr_start_col,
                                }),
                        ));
                    }

                    content.push_str(interp_open);
                    content.push_str(&expr_text);
                    content.push_str(interp_close);
                    parts.push(InterpPart::Expr(
                        expr_text,
                        expr_start_pos,
                        expr_start_line,
                        expr_start_col,
                    ));
                    continue;
                }

                if let Some(esc) = escape_str {
                    if rest.starts_with(esc) {
                        pos += esc.len();
                        col += esc.chars().count();
                        if pos >= len {
                            return Err(TranspileError::Lex(
                                Diagnostic::new("Unterminated escape in string").with_span(Span {
                                    start: start_pos,
                                    end: pos,
                                    line: start_line,
                                    col: start_col,
                                }),
                            ));
                        }
                        let next_ch = source[pos..].chars().next().unwrap();
                        pos += next_ch.len_utf8();
                        col += 1;
                        let unescaped = decode_escape(next_ch);
                        cur_lit.push(unescaped);
                        content.push(unescaped);
                        continue;
                    }
                }

                let ch = rest.chars().next().unwrap();
                if ch == '\n' && !spec.multiline {
                    return Err(TranspileError::Lex(
                        Diagnostic::new("Unterminated string literal").with_span(Span {
                            start: start_pos,
                            end: pos,
                            line: start_line,
                            col: start_col,
                        }),
                    ));
                }
                pos += ch.len_utf8();
                if ch == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                cur_lit.push(ch);
                content.push(ch);
            }

            if !closed {
                return Err(TranspileError::Lex(
                    Diagnostic::new("Unterminated string literal").with_span(Span {
                        start: start_pos,
                        end: pos,
                        line: start_line,
                        col: start_col,
                    }),
                ));
            }
            if !cur_lit.is_empty() {
                parts.push(InterpPart::Literal(cur_lit));
            }

            return Ok((
                Token {
                    kind: spec.kind.clone(),
                    text: content,
                    span: Span {
                        start: start_pos,
                        end: pos,
                        line: start_line,
                        col: start_col,
                    },
                    interp_parts: Some(parts),
                },
                pos,
                line,
                col,
            ));
        }

        // Standard string
        while pos < len {
            let rest = &source[pos..];
            if rest.starts_with(&spec.close) {
                pos += spec.close.len();
                col += spec.close.chars().count();
                closed = true;
                break;
            }
            if let Some(esc) = escape_str {
                if rest.starts_with(esc) {
                    pos += esc.len();
                    col += esc.chars().count();
                    if pos >= len {
                        return Err(TranspileError::Lex(
                            Diagnostic::new("Unterminated escape in string").with_span(Span {
                                start: start_pos,
                                end: pos,
                                line: start_line,
                                col: start_col,
                            }),
                        ));
                    }
                    let next_ch = source[pos..].chars().next().unwrap();
                    pos += next_ch.len_utf8();
                    col += 1;
                    content.push(decode_escape(next_ch));
                    continue;
                }
            }
            let ch = rest.chars().next().unwrap();
            if ch == '\n' && !spec.multiline {
                return Err(TranspileError::Lex(
                    Diagnostic::new("Unterminated string literal").with_span(Span {
                        start: start_pos,
                        end: pos,
                        line: start_line,
                        col: start_col,
                    }),
                ));
            }
            pos += ch.len_utf8();
            if ch == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
            content.push(ch);
        }

        if !closed {
            return Err(TranspileError::Lex(
                Diagnostic::new("Unterminated string literal").with_span(Span {
                    start: start_pos,
                    end: pos,
                    line: start_line,
                    col: start_col,
                }),
            ));
        }

        Ok((
            Token {
                kind: spec.kind.clone(),
                text: content,
                span: Span {
                    start: start_pos,
                    end: pos,
                    line: start_line,
                    col: start_col,
                },
                interp_parts: None,
            },
            pos,
            line,
            col,
        ))
    }
}

fn decode_escape(ch: char) -> char {
    match ch {
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        '0' => '\0',
        '\\' => '\\',
        '\'' => '\'',
        '"' => '"',
        other => other,
    }
}
