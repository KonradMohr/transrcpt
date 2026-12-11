use crate::diagnostic::TranspileError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PegExpr {
    Empty,
    Literal(String),
    TokenKind(String),
    RuleRef(String),
    Seq(Vec<PegExpr>),
    Choice(Vec<PegExpr>),
    Repeat {
        expr: Box<PegExpr>,
        min: usize,
        max: Option<usize>, // None = unbounded
    },
    Sep {
        item: Box<PegExpr>,
        sep: Box<PegExpr>,
        min: usize,
        allow_trailing: bool,
    },
    Capture {
        name: String,
        expr: Box<PegExpr>,
    },
    And(Box<PegExpr>),
    Not(Box<PegExpr>),
}

pub fn parse_peg_rule(input: &str) -> Result<PegExpr, TranspileError> {
    let mut p = RuleParser {
        src: input,
        pos: 0,
    };
    let expr = p.parse_choice()?;
    p.skip_ws();
    if p.pos < p.src.len() {
        return Err(TranspileError::Spec(format!(
            "Unexpected trailing rule text at '{}': in rule \"{input}\"",
            &p.src[p.pos..]
        )));
    }
    Ok(expr)
}

struct RuleParser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> RuleParser<'a> {
    fn skip_ws(&mut self) {
        while let Some(ch) = self.peek_char() {
            if ch.is_whitespace() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn peek_char(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn starts_with(&self, s: &str) -> bool {
        self.src[self.pos..].starts_with(s)
    }

    fn parse_choice(&mut self) -> Result<PegExpr, TranspileError> {
        let mut alts = vec![self.parse_seq()?];
        loop {
            self.skip_ws();
            if self.starts_with("|") {
                self.pos += 1;
                alts.push(self.parse_seq()?);
            } else {
                break;
            }
        }
        if alts.len() == 1 {
            Ok(alts.pop().unwrap())
        } else {
            Ok(PegExpr::Choice(alts))
        }
    }

    fn parse_seq(&mut self) -> Result<PegExpr, TranspileError> {
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            match self.peek_char() {
                None | Some('|') | Some(')') | Some(',') => break,
                _ => {
                    items.push(self.parse_item()?);
                }
            }
        }
        match items.len() {
            0 => Ok(PegExpr::Empty),
            1 => Ok(items.pop().unwrap()),
            _ => Ok(PegExpr::Seq(items)),
        }
    }

    fn parse_item(&mut self) -> Result<PegExpr, TranspileError> {
        self.skip_ws();
        if self.starts_with("&") {
            self.pos += 1;
            let inner = self.parse_postfix()?;
            return Ok(PegExpr::And(Box::new(inner)));
        }
        if self.starts_with("!") {
            self.pos += 1;
            let inner = self.parse_postfix()?;
            return Ok(PegExpr::Not(Box::new(inner)));
        }

        // Check for capture: `ident:`
        let saved = self.pos;
        if let Some(name) = self.try_read_ident() {
            if self.starts_with(":") {
                self.pos += 1;
                let expr = self.parse_postfix()?;
                return Ok(PegExpr::Capture {
                    name,
                    expr: Box::new(expr),
                });
            }
            self.pos = saved;
        }

        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Result<PegExpr, TranspileError> {
        let mut expr = self.parse_atom()?;
        loop {
            self.skip_ws();
            match self.peek_char() {
                Some('*') => {
                    self.pos += 1;
                    expr = PegExpr::Repeat {
                        expr: Box::new(expr),
                        min: 0,
                        max: None,
                    };
                }
                Some('+') => {
                    self.pos += 1;
                    expr = PegExpr::Repeat {
                        expr: Box::new(expr),
                        min: 1,
                        max: None,
                    };
                }
                Some('?') => {
                    self.pos += 1;
                    expr = PegExpr::Repeat {
                        expr: Box::new(expr),
                        min: 0,
                        max: Some(1),
                    };
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_atom(&mut self) -> Result<PegExpr, TranspileError> {
        self.skip_ws();
        if self.starts_with("(") {
            self.pos += 1;
            let inner = self.parse_choice()?;
            self.skip_ws();
            if !self.starts_with(")") {
                return Err(TranspileError::Spec(format!(
                    "Expected ')' in PEG rule \"{}\"",
                    self.src
                )));
            }
            self.pos += 1;
            return Ok(inner);
        }

        if let Some(q) = self.peek_char().filter(|&c| c == '\'' || c == '"') {
            self.pos += 1;
            let mut lit = String::new();
            let mut closed = false;
            while let Some(ch) = self.peek_char() {
                self.pos += ch.len_utf8();
                if ch == '\\' {
                    if let Some(next_ch) = self.peek_char() {
                        self.pos += next_ch.len_utf8();
                        lit.push(match next_ch {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            other => other,
                        });
                        continue;
                    }
                }
                if ch == q {
                    closed = true;
                    break;
                }
                lit.push(ch);
            }
            if !closed {
                return Err(TranspileError::Spec(format!(
                    "Unterminated string literal in PEG rule \"{}\"",
                    self.src
                )));
            }
            return Ok(PegExpr::Literal(lit));
        }

        if let Some(ident) = self.try_read_ident() {
            self.skip_ws();
            if (ident == "sep" || ident == "sep1" || ident == "sep_trailing" || ident == "sep_trailing1")
                && self.starts_with("(")
            {
                self.pos += 1;
                let item = self.parse_choice()?;
                self.skip_ws();
                if !self.starts_with(",") {
                    return Err(TranspileError::Spec(format!(
                        "Expected ',' inside {ident}(...) in PEG rule \"{}\"",
                        self.src
                    )));
                }
                self.pos += 1;
                let sep = self.parse_choice()?;
                self.skip_ws();
                if !self.starts_with(")") {
                    return Err(TranspileError::Spec(format!(
                        "Expected ')' closing {ident}(...) in PEG rule \"{}\"",
                        self.src
                    )));
                }
                self.pos += 1;
                let min = if ident.ends_with('1') { 1 } else { 0 };
                let allow_trailing = ident.contains("trailing");
                return Ok(PegExpr::Sep {
                    item: Box::new(item),
                    sep: Box::new(sep),
                    min,
                    allow_trailing,
                });
            }

            // Uppercase identifiers (containing no lowercase ASCII letters) represent TokenKind
            let is_token_kind = ident
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
            if is_token_kind {
                return Ok(PegExpr::TokenKind(ident));
            }
            return Ok(PegExpr::RuleRef(ident));
        }

        Err(TranspileError::Spec(format!(
            "Unexpected syntax at '{}' in PEG rule \"{}\"",
            &self.src[self.pos..],
            self.src
        )))
    }

    fn try_read_ident(&mut self) -> Option<String> {
        let start = self.pos;
        let mut chars = self.src[start..].chars();
        let first = chars.next()?;
        if !(first.is_ascii_alphabetic() || first == '_') {
            return None;
        }
        let mut end = start + first.len_utf8();
        for ch in chars {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                end += ch.len_utf8();
            } else {
                break;
            }
        }
        self.pos = end;
        Some(self.src[start..end].to_string())
    }
}
