use std::collections::{BTreeMap, HashMap};

use crate::diagnostic::{Diagnostic, TranspileError};
use crate::emitter::SymbolInfo;
use crate::parser::ast::AstValue;
use crate::spec::EmitSpec;

pub struct EvalCtx<'a> {
    pub fields: &'a BTreeMap<String, AstValue>,
    pub emit_spec: &'a EmitSpec,
    pub scopes: &'a [HashMap<String, SymbolInfo>],
    pub contexts: &'a [String],
}

pub fn eval_guard(expr: &str, ctx: &EvalCtx<'_>) -> Result<bool, TranspileError> {
    let tokens = tokenize_guard(expr)?;
    let mut p = GuardParser {
        tokens: &tokens,
        pos: 0,
        ctx,
    };
    let val = p.parse_or()?;
    if p.pos < p.tokens.len() {
        return Err(TranspileError::Emit(Diagnostic::new(format!(
            "Unexpected token '{}' in `when` guard: \"{expr}\"",
            p.tokens[p.pos]
        ))));
    }
    Ok(val)
}

fn tokenize_guard(input: &str) -> Result<Vec<String>, TranspileError> {
    let mut out = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch == '(' || ch == ')' || ch == ',' {
            out.push(ch.to_string());
            i += 1;
            continue;
        }
        if i + 1 < chars.len() {
            let two: String = [chars[i], chars[i + 1]].iter().collect();
            if matches!(two.as_str(), "==" | "!=" | "<=" | ">=") {
                out.push(two);
                i += 2;
                continue;
            }
        }
        if ch == '<' || ch == '>' {
            out.push(ch.to_string());
            i += 1;
            continue;
        }
        if ch == '"' || ch == '\'' {
            let q = ch;
            i += 1;
            let mut s = String::from("\"");
            while i < chars.len() && chars[i] != q {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                }
                s.push(chars[i]);
                i += 1;
            }
            if i >= chars.len() {
                return Err(TranspileError::Spec(format!(
                    "Unterminated string in guard: {input}"
                )));
            }
            i += 1; // skip closing quote
            s.push('"');
            out.push(s);
            continue;
        }
        let start = i;
        while i < chars.len()
            && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '.')
        {
            i += 1;
        }
        if i == start {
            return Err(TranspileError::Spec(format!(
                "Unexpected character '{}' in guard: {input}",
                chars[i]
            )));
        }
        out.push(chars[start..i].iter().collect());
    }
    Ok(out)
}

struct GuardParser<'a, 'b> {
    tokens: &'a [String],
    pos: usize,
    ctx: &'a EvalCtx<'b>,
}

impl<'a, 'b> GuardParser<'a, 'b> {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.pos).map(|s| s.as_str())
    }

    fn consume(&mut self) -> Option<&str> {
        let s = self.tokens.get(self.pos).map(|s| s.as_str());
        if s.is_some() {
            self.pos += 1;
        }
        s
    }

    fn parse_or(&mut self) -> Result<bool, TranspileError> {
        let mut lhs = self.parse_and()?;
        while self.peek() == Some("or") {
            self.consume();
            let rhs = self.parse_and()?;
            lhs = lhs || rhs;
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<bool, TranspileError> {
        let mut lhs = self.parse_not()?;
        while self.peek() == Some("and") {
            self.consume();
            let rhs = self.parse_not()?;
            lhs = lhs && rhs;
        }
        Ok(lhs)
    }

    fn parse_not(&mut self) -> Result<bool, TranspileError> {
        if self.peek() == Some("not") {
            self.consume();
            return Ok(!self.parse_not()?);
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<bool, TranspileError> {
        if self.peek() == Some("(") {
            self.consume();
            let val = self.parse_or()?;
            if self.consume() != Some(")") {
                return Err(TranspileError::Spec("Expected ')' in guard".to_string()));
            }
            return Ok(val);
        }

        // Check numeric comparison: len(field) OP N
        if self.peek() == Some("len") {
            self.consume();
            let arg = self.parse_single_arg()?;
            let actual = match self.ctx.fields.get(&arg) {
                Some(AstValue::List(items)) => items.len() as i64,
                Some(AstValue::Str(s)) => s.len() as i64,
                Some(AstValue::Null) | None => 0,
                _ => 1,
            };
            let op = self
                .consume()
                .ok_or_else(|| TranspileError::Spec("Expected comparison operator after len(...)".to_string()))?
                .to_string();
            let rhs_tok = self
                .consume()
                .ok_or_else(|| TranspileError::Spec("Expected integer after comparison operator".to_string()))?;
            let rhs: i64 = rhs_tok.parse().map_err(|_| {
                TranspileError::Spec(format!("Expected integer in guard, got '{rhs_tok}'"))
            })?;
            return Ok(match op.as_str() {
                "==" => actual == rhs,
                "!=" => actual != rhs,
                "<" => actual < rhs,
                "<=" => actual <= rhs,
                ">" => actual > rhs,
                ">=" => actual >= rhs,
                _ => {
                    return Err(TranspileError::Spec(format!(
                        "Unsupported operator '{op}' in guard"
                    )))
                }
            });
        }

        let ident = self
            .consume()
            .ok_or_else(|| TranspileError::Spec("Unexpected end of guard".to_string()))?
            .to_string();

        match ident.as_str() {
            "exists" => {
                let arg = self.parse_single_arg()?;
                Ok(self
                    .ctx
                    .fields
                    .get(&arg)
                    .is_some_and(|v| v.is_truthy_non_empty()))
            }
            "is_empty" | "is_null" => {
                let arg = self.parse_single_arg()?;
                Ok(!self
                    .ctx
                    .fields
                    .get(&arg)
                    .is_some_and(|v| v.is_truthy_non_empty()))
            }
            "scope.is_defined" => {
                let arg = self.parse_single_arg()?;
                let name = self
                    .ctx
                    .fields
                    .get(&arg)
                    .and_then(|v| v.raw_text());
                Ok(name.is_some_and(|n| self.ctx.scopes.iter().rev().any(|s| s.contains_key(n))))
            }
            "scope.has_type" => {
                let arg = self.parse_single_arg()?;
                let name = self
                    .ctx
                    .fields
                    .get(&arg)
                    .and_then(|v| v.raw_text());
                Ok(name.is_some_and(|n| {
                    self.ctx
                        .scopes
                        .iter()
                        .rev()
                        .find_map(|s| s.get(n))
                        .is_some_and(|info| info.ty.is_some())
                }))
            }
            "scope.type_of" => {
                let arg = self.parse_single_arg()?;
                let name = self
                    .ctx
                    .fields
                    .get(&arg)
                    .and_then(|v| v.raw_text());
                let actual = name
                    .and_then(|n| {
                        self.ctx
                            .scopes
                            .iter()
                            .rev()
                            .find_map(|s| s.get(n))
                            .and_then(|info| info.ty.as_deref())
                    })
                    .unwrap_or("");
                let op = self
                    .consume()
                    .ok_or_else(|| {
                        TranspileError::Spec("Expected == or != after scope.type_of(...)".to_string())
                    })?
                    .to_string();
                let rhs = self
                    .consume()
                    .ok_or_else(|| {
                        TranspileError::Spec("Expected string after scope.type_of(...) op".to_string())
                    })?
                    .to_string();
                let expected = strip_quotes(&rhs);
                match op.as_str() {
                    "==" => Ok(actual == expected),
                    "!=" => Ok(actual != expected),
                    _ => Err(TranspileError::Spec(format!(
                        "Unsupported operator '{op}' after scope.type_of(...)"
                    ))),
                }
            }
            "in_context" => {
                let arg = self.parse_single_arg()?;
                let name = strip_quotes(&arg);
                Ok(self.ctx.contexts.last().is_some_and(|c| c == name))
            }
            "has_context" => {
                let arg = self.parse_single_arg()?;
                let name = strip_quotes(&arg);
                Ok(self.ctx.contexts.iter().any(|c| c == name))
            }
            "has_builtin" => {
                let arg = self.parse_single_arg()?;
                let name = self.ctx.fields.get(&arg).and_then(|v| v.raw_text());
                let Some(n) = name else {
                    return Ok(false);
                };
                if let Some(AstValue::List(args)) = self.ctx.fields.get("args") {
                    let arity_key = format!("{n}/{}", args.len());
                    if self.ctx.emit_spec.builtins.contains_key(&arity_key) {
                        return Ok(true);
                    }
                }
                Ok(self.ctx.emit_spec.builtins.contains_key(n))
            }
            "has_method" => {
                let arg = self.parse_single_arg()?;
                let name = self.ctx.fields.get(&arg).and_then(|v| v.raw_text());
                let Some(n) = name else {
                    return Ok(false);
                };
                if let Some(AstValue::List(args)) = self.ctx.fields.get("args") {
                    let arity_key = format!("{n}/{}", args.len());
                    if self.ctx.emit_spec.methods.contains_key(&arity_key) {
                        return Ok(true);
                    }
                }
                Ok(self.ctx.emit_spec.methods.contains_key(n))
            }
            "kind" => {
                let arg = self.parse_single_arg()?;
                let actual = self
                    .ctx
                    .fields
                    .get(&arg)
                    .map(|v| v.kind_name())
                    .unwrap_or("Null");
                let op = self
                    .consume()
                    .ok_or_else(|| TranspileError::Spec("Expected == or != after kind(...)".to_string()))?
                    .to_string();
                let rhs = self
                    .consume()
                    .ok_or_else(|| TranspileError::Spec("Expected string after kind(...) op".to_string()))?
                    .to_string();
                let expected = strip_quotes(&rhs);
                match op.as_str() {
                    "==" => Ok(actual == expected),
                    "!=" => Ok(actual != expected),
                    _ => Err(TranspileError::Spec(format!(
                        "Unsupported operator '{op}' after kind(...)"
                    ))),
                }
            }
            _ => {
                // field == "val" or field != "val"
                let op = self
                    .consume()
                    .ok_or_else(|| {
                        TranspileError::Spec(format!("Expected operator after '{ident}' in guard"))
                    })?
                    .to_string();
                let rhs = self
                    .consume()
                    .ok_or_else(|| {
                        TranspileError::Spec(format!("Expected value after '{ident} {op}' in guard"))
                    })?
                    .to_string();
                let actual = self
                    .ctx
                    .fields
                    .get(&ident)
                    .and_then(|v| v.raw_text())
                    .unwrap_or("");
                let expected = strip_quotes(&rhs);
                match op.as_str() {
                    "==" => Ok(actual == expected),
                    "!=" => Ok(actual != expected),
                    _ => Err(TranspileError::Spec(format!(
                        "Unsupported operator '{op}' in guard"
                    ))),
                }
            }
        }
    }

    fn parse_single_arg(&mut self) -> Result<String, TranspileError> {
        if self.consume() != Some("(") {
            return Err(TranspileError::Spec("Expected '(' in guard call".to_string()));
        }
        let arg = self
            .consume()
            .ok_or_else(|| TranspileError::Spec("Expected argument in guard call".to_string()))?
            .to_string();
        if self.consume() != Some(")") {
            return Err(TranspileError::Spec("Expected ')' in guard call".to_string()));
        }
        Ok(arg)
    }
}

fn strip_quotes(s: &str) -> &str {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        &s[1..s.len() - 1]
    } else {
        s
    }
}
