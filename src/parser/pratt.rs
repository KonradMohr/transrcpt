use crate::diagnostic::Span;
use crate::lexer::Token;
use crate::parser::ast::AstValue;
use crate::parser::Parser;
use crate::spec::{ExprSpec, PostfixOpSpec};

impl<'a> Parser<'a> {
    pub(crate) fn parse_pratt_expr(
        &mut self,
        expr_spec: &ExprSpec,
        pos: usize,
        min_bp: u8,
    ) -> Result<(AstValue, usize), usize> {
        let (mut lhs, mut cur_pos) = self.parse_pratt_prefix_or_atom(expr_spec, pos)?;

        loop {
            if cur_pos >= self.tokens.len() {
                break;
            }

            // 1. Try postfix operators
            if let Some((new_lhs, new_pos)) =
                self.try_postfix(expr_spec, &lhs, cur_pos, min_bp)?
            {
                lhs = new_lhs;
                cur_pos = new_pos;
                continue;
            }

            // 2. Try ternary operator
            if let Some(tern) = &expr_spec.ternary {
                if min_bp <= tern.prec && self.matches_op_words(cur_pos, &tern.op1).is_some() {
                    let op1_len = self.matches_op_words(cur_pos, &tern.op1).unwrap();
                    let saved = cur_pos;
                    let after_op1 = cur_pos + op1_len;
                    if tern.style == "python" {
                        if let Ok((cond, after_cond)) = self.parse_pratt_expr(expr_spec, after_op1, 0) {
                            if let Some(op2_len) = self.matches_op_words(after_cond, &tern.op2) {
                                let after_op2 = after_cond + op2_len;
                                if let Ok((else_expr, after_else)) =
                                    self.parse_pratt_expr(expr_spec, after_op2, tern.prec)
                                {
                                    let span = lhs.span().merge(else_expr.span());
                                    let mut fields = std::collections::BTreeMap::new();
                                    fields.insert("cond".to_string(), cond);
                                    fields.insert("then_expr".to_string(), lhs);
                                    fields.insert("else_expr".to_string(), else_expr);
                                    lhs = AstValue::Node {
                                        kind: tern.node.clone(),
                                        fields,
                                        span,
                                    };
                                    cur_pos = after_else;
                                    continue;
                                }
                            }
                        }
                    } else {
                        // C-style: cond ? then_expr : else_expr
                        if let Ok((then_expr, after_then)) =
                            self.parse_pratt_expr(expr_spec, after_op1, 0)
                        {
                            if let Some(op2_len) = self.matches_op_words(after_then, &tern.op2) {
                                let after_op2 = after_then + op2_len;
                                if let Ok((else_expr, after_else)) =
                                    self.parse_pratt_expr(expr_spec, after_op2, tern.prec)
                                {
                                    let span = lhs.span().merge(else_expr.span());
                                    let mut fields = std::collections::BTreeMap::new();
                                    fields.insert("cond".to_string(), lhs);
                                    fields.insert("then_expr".to_string(), then_expr);
                                    fields.insert("else_expr".to_string(), else_expr);
                                    lhs = AstValue::Node {
                                        kind: tern.node.clone(),
                                        fields,
                                        span,
                                    };
                                    cur_pos = after_else;
                                    continue;
                                }
                            }
                        }
                    }
                    let _ = saved;
                }
            }

            // 3. Try chained comparisons
            if let Some(cmp) = &expr_spec.chained_comparisons {
                if min_bp <= cmp.prec {
                    if let Some((first_op, op_len)) = self.match_longest_op(cur_pos, &cmp.ops) {
                        let mut ops = vec![AstValue::Str(first_op)];
                        let mut comparators = Vec::new();
                        let (first_rhs, mut next_pos) =
                            self.parse_pratt_expr(expr_spec, cur_pos + op_len, cmp.prec + 1)?;
                        comparators.push(first_rhs);

                        while let Some((next_op, next_op_len)) =
                            self.match_longest_op(next_pos, &cmp.ops)
                        {
                            let (next_rhs, after_rhs) = self.parse_pratt_expr(
                                expr_spec,
                                next_pos + next_op_len,
                                cmp.prec + 1,
                            )?;
                            ops.push(AstValue::Str(next_op));
                            comparators.push(next_rhs);
                            next_pos = after_rhs;
                        }

                        let end_span = comparators
                            .last()
                            .map(|c| c.span())
                            .unwrap_or_else(|| lhs.span());
                        let span = lhs.span().merge(end_span);
                        let mut fields = std::collections::BTreeMap::new();
                        fields.insert("left".to_string(), lhs);
                        fields.insert("ops".to_string(), AstValue::List(ops));
                        fields.insert("comparators".to_string(), AstValue::List(comparators));
                        lhs = AstValue::Node {
                            kind: cmp.node.clone(),
                            fields,
                            span,
                        };
                        cur_pos = next_pos;
                        continue;
                    }
                }
            }

            // 4. Try infix operators (pick longest multi-word match first)
            let mut best_infix: Option<(usize, &crate::spec::InfixOpSpec)> = None;
            for inf in &expr_spec.infix {
                if let Some(word_count) = self.matches_op_words(cur_pos, &inf.op) {
                    if min_bp <= inf.prec {
                        if best_infix
                            .as_ref()
                            .map_or(true, |(best_len, _)| word_count > *best_len)
                        {
                            best_infix = Some((word_count, inf));
                        }
                    }
                }
            }
            if let Some((word_count, inf)) = best_infix {
                let next_min_bp = if inf.assoc == "right" {
                    inf.prec
                } else {
                    inf.prec + 1
                };
                let (rhs, next_pos) =
                    self.parse_pratt_expr(expr_spec, cur_pos + word_count, next_min_bp)?;
                let span = lhs.span().merge(rhs.span());
                let mut fields = std::collections::BTreeMap::new();
                fields.insert("lhs".to_string(), lhs);
                fields.insert("op".to_string(), AstValue::Str(inf.op.clone()));
                fields.insert("rhs".to_string(), rhs);
                lhs = AstValue::Node {
                    kind: inf.node.clone(),
                    fields,
                    span,
                };
                cur_pos = next_pos;
                continue;
            }

            break;
        }

        Ok((lhs, cur_pos))
    }

    fn parse_pratt_prefix_or_atom(
        &mut self,
        expr_spec: &ExprSpec,
        pos: usize,
    ) -> Result<(AstValue, usize), usize> {
        // Try prefix operators (longest match first)
        let mut best_prefix: Option<(usize, &crate::spec::PrefixOpSpec)> = None;
        for pref in &expr_spec.prefix {
            if let Some(word_count) = self.matches_op_words(pos, &pref.op) {
                if best_prefix
                    .as_ref()
                    .map_or(true, |(best_len, _)| word_count > *best_len)
                {
                    best_prefix = Some((word_count, pref));
                }
            }
        }
        if let Some((word_count, pref)) = best_prefix {
            let op_span = self.tokens[pos].span;
            let (operand, next_pos) =
                self.parse_pratt_expr(expr_spec, pos + word_count, pref.prec)?;
            let span = op_span.merge(operand.span());
            let mut fields = std::collections::BTreeMap::new();
            fields.insert("op".to_string(), AstValue::Str(pref.op.clone()));
            fields.insert("operand".to_string(), operand);
            return Ok((
                AstValue::Node {
                    kind: pref.node.clone(),
                    fields,
                    span,
                },
                next_pos,
            ));
        }

        // Try atoms in order
        let mut furthest_err = pos;
        for atom_rule in &expr_spec.atoms {
            match self.eval_rule(atom_rule, pos) {
                Ok((val, next_pos)) => return Ok((val, next_pos)),
                Err(err_pos) => {
                    if err_pos > furthest_err {
                        furthest_err = err_pos;
                    }
                }
            }
        }

        self.record_failure(furthest_err, format!("Expected expression ({})", expr_spec.rule_name));
        Err(furthest_err)
    }

    fn try_postfix(
        &mut self,
        expr_spec: &ExprSpec,
        lhs: &AstValue,
        pos: usize,
        min_bp: u8,
    ) -> Result<Option<(AstValue, usize)>, usize> {
        for pf in &expr_spec.postfix {
            if min_bp > pf.prec {
                continue;
            }
            match pf.kind.as_str() {
                "method_call" => {
                    if let Some(res) = self.try_postfix_method_call(expr_spec, pf, lhs, pos)? {
                        return Ok(Some(res));
                    }
                }
                "attr" => {
                    if let Some(res) = self.try_postfix_attr(pf, lhs, pos) {
                        return Ok(Some(res));
                    }
                }
                "call" => {
                    if let Some(res) = self.try_postfix_call(expr_spec, pf, lhs, pos)? {
                        return Ok(Some(res));
                    }
                }
                "slice" => {
                    if let Some(res) = self.try_postfix_slice(expr_spec, pf, lhs, pos) {
                        return Ok(Some(res));
                    }
                }
                "index" => {
                    if let Some(res) = self.try_postfix_index(expr_spec, pf, lhs, pos)? {
                        return Ok(Some(res));
                    }
                }
                "suffix" => {
                    if let Some(op_len) = self.matches_op_words(pos, &pf.op) {
                        let op_end_span = self.tokens[pos + op_len - 1].span;
                        let span = lhs.span().merge(op_end_span);
                        let lhs_key = if pf.sep.is_empty() { "lhs" } else { pf.sep.as_str() };
                        let mut fields = std::collections::BTreeMap::new();
                        fields.insert(lhs_key.to_string(), lhs.clone());
                        return Ok(Some((
                            AstValue::Node {
                                kind: pf.node.clone(),
                                fields,
                                span,
                            },
                            pos + op_len,
                        )));
                    }
                }
                "cast" => {
                    if let Some(op_len) = self.matches_op_words(pos, &pf.op) {
                        if let Ok((ty_val, next_pos)) = self.eval_rule("type_expr", pos + op_len) {
                            let span = lhs.span().merge(ty_val.span());
                            let lhs_key = if pf.sep.is_empty() { "lhs" } else { pf.sep.as_str() };
                            let ty_key = if pf.close.is_empty() { "ty" } else { pf.close.as_str() };
                            let mut fields = std::collections::BTreeMap::new();
                            fields.insert(lhs_key.to_string(), lhs.clone());
                            fields.insert(ty_key.to_string(), ty_val);
                            return Ok(Some((
                                AstValue::Node {
                                    kind: pf.node.clone(),
                                    fields,
                                    span,
                                },
                                next_pos,
                            )));
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(None)
    }

    fn try_postfix_method_call(
        &mut self,
        expr_spec: &ExprSpec,
        pf: &PostfixOpSpec,
        lhs: &AstValue,
        pos: usize,
    ) -> Result<Option<(AstValue, usize)>, usize> {
        let op_tok = match self.tokens.get(pos) {
            Some(t) if self.is_literal_token(t, &pf.op) => t,
            _ => return Ok(None),
        };
        let _ = op_tok;
        let name_tok = match self.tokens.get(pos + 1) {
            Some(t) if t.kind == "IDENT" => t.clone(),
            _ => return Ok(None),
        };
        match self.tokens.get(pos + 2) {
            Some(t) if self.is_literal_token(t, &pf.open) => {}
            _ => return Ok(None),
        }

        let (args, close_span, next_pos) =
            self.parse_arg_list(expr_spec, pos + 3, &pf.sep, &pf.close)?;
        let span = lhs.span().merge(close_span);
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("receiver".to_string(), lhs.clone());
        fields.insert("name".to_string(), AstValue::Token(name_tok));
        fields.insert("args".to_string(), AstValue::List(args));
        Ok(Some((
            AstValue::Node {
                kind: pf.node.clone(),
                fields,
                span,
            },
            next_pos,
        )))
    }

    fn try_postfix_attr(
        &self,
        pf: &PostfixOpSpec,
        lhs: &AstValue,
        pos: usize,
    ) -> Option<(AstValue, usize)> {
        if !self
            .tokens
            .get(pos)
            .is_some_and(|t| self.is_literal_token(t, &pf.op))
        {
            return None;
        }
        let attr_tok = self.tokens.get(pos + 1).filter(|t| t.kind == "IDENT")?.clone();
        let span = lhs.span().merge(attr_tok.span);
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("object".to_string(), lhs.clone());
        fields.insert("attr".to_string(), AstValue::Token(attr_tok));
        Some((
            AstValue::Node {
                kind: pf.node.clone(),
                fields,
                span,
            },
            pos + 2,
        ))
    }

    fn try_postfix_call(
        &mut self,
        expr_spec: &ExprSpec,
        pf: &PostfixOpSpec,
        lhs: &AstValue,
        pos: usize,
    ) -> Result<Option<(AstValue, usize)>, usize> {
        if !self
            .tokens
            .get(pos)
            .is_some_and(|t| self.is_literal_token(t, &pf.open))
        {
            return Ok(None);
        }
        let (args, close_span, next_pos) =
            self.parse_arg_list(expr_spec, pos + 1, &pf.sep, &pf.close)?;
        let span = lhs.span().merge(close_span);
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("callee".to_string(), lhs.clone());
        fields.insert("args".to_string(), AstValue::List(args));
        Ok(Some((
            AstValue::Node {
                kind: pf.node.clone(),
                fields,
                span,
            },
            next_pos,
        )))
    }

    fn try_postfix_slice(
        &mut self,
        expr_spec: &ExprSpec,
        pf: &PostfixOpSpec,
        lhs: &AstValue,
        pos: usize,
    ) -> Option<(AstValue, usize)> {
        if !self
            .tokens
            .get(pos)
            .is_some_and(|t| self.is_literal_token(t, &pf.open))
        {
            return None;
        }
        let mut cur = pos + 1;
        let sep = if pf.sep.is_empty() { ":" } else { &pf.sep };

        // Optional start expr
        let start = if self
            .tokens
            .get(cur)
            .is_some_and(|t| self.is_literal_token(t, sep))
        {
            AstValue::Null
        } else {
            let (e, next) = self.parse_pratt_expr(expr_spec, cur, 0).ok()?;
            cur = next;
            e
        };

        // Must see ':' for it to be a slice (otherwise backtrack for index!)
        if !self
            .tokens
            .get(cur)
            .is_some_and(|t| self.is_literal_token(t, sep))
        {
            return None;
        }
        cur += 1;

        // Optional stop expr
        let stop = if self
            .tokens
            .get(cur)
            .is_some_and(|t| self.is_literal_token(t, sep) || self.is_literal_token(t, &pf.close))
        {
            AstValue::Null
        } else {
            let (e, next) = self.parse_pratt_expr(expr_spec, cur, 0).ok()?;
            cur = next;
            e
        };

        // Optional second ':' and step expr
        let step = if self
            .tokens
            .get(cur)
            .is_some_and(|t| self.is_literal_token(t, sep))
        {
            cur += 1;
            if self
                .tokens
                .get(cur)
                .is_some_and(|t| self.is_literal_token(t, &pf.close))
            {
                AstValue::Null
            } else {
                let (e, next) = self.parse_pratt_expr(expr_spec, cur, 0).ok()?;
                cur = next;
                e
            }
        } else {
            AstValue::Null
        };

        let close_tok = self
            .tokens
            .get(cur)
            .filter(|t| self.is_literal_token(t, &pf.close))?;
        let span = lhs.span().merge(close_tok.span);
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("target".to_string(), lhs.clone());
        fields.insert("start".to_string(), start);
        fields.insert("stop".to_string(), stop);
        fields.insert("step".to_string(), step);
        Some((
            AstValue::Node {
                kind: pf.node.clone(),
                fields,
                span,
            },
            cur + 1,
        ))
    }

    fn try_postfix_index(
        &mut self,
        expr_spec: &ExprSpec,
        pf: &PostfixOpSpec,
        lhs: &AstValue,
        pos: usize,
    ) -> Result<Option<(AstValue, usize)>, usize> {
        if !self
            .tokens
            .get(pos)
            .is_some_and(|t| self.is_literal_token(t, &pf.open))
        {
            return Ok(None);
        }
        let (idx, after_idx) = self.parse_pratt_expr(expr_spec, pos + 1, 0)?;
        let close_tok = match self
            .tokens
            .get(after_idx)
            .filter(|t| self.is_literal_token(t, &pf.close))
        {
            Some(t) => t.clone(),
            None => {
                self.record_failure(after_idx, format!("Expected '{}'", pf.close));
                return Err(after_idx);
            }
        };
        let span = lhs.span().merge(close_tok.span);
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("target".to_string(), lhs.clone());
        fields.insert("index".to_string(), idx);
        Ok(Some((
            AstValue::Node {
                kind: pf.node.clone(),
                fields,
                span,
            },
            after_idx + 1,
        )))
    }

    fn parse_arg_list(
        &mut self,
        expr_spec: &ExprSpec,
        mut pos: usize,
        sep: &str,
        close: &str,
    ) -> Result<(Vec<AstValue>, Span, usize), usize> {
        let mut args = Vec::new();
        if let Some(t) = self.tokens.get(pos).filter(|t| self.is_literal_token(t, close)) {
            return Ok((args, t.span, pos + 1));
        }

        loop {
            let (arg, next_pos) = self.parse_pratt_expr(expr_spec, pos, 0)?;
            args.push(arg);
            pos = next_pos;
            if let Some(t) = self.tokens.get(pos).filter(|t| self.is_literal_token(t, close)) {
                return Ok((args, t.span, pos + 1));
            }
            if !sep.is_empty()
                && self
                    .tokens
                    .get(pos)
                    .is_some_and(|t| self.is_literal_token(t, sep))
            {
                pos += 1;
                // Allow trailing comma
                if let Some(t) = self.tokens.get(pos).filter(|t| self.is_literal_token(t, close)) {
                    return Ok((args, t.span, pos + 1));
                }
            } else {
                self.record_failure(pos, format!("Expected '{sep}' or '{close}'"));
                return Err(pos);
            }
        }
    }

    fn match_longest_op(&self, pos: usize, ops: &[String]) -> Option<(String, usize)> {
        let mut best: Option<(String, usize)> = None;
        for op in ops {
            if let Some(count) = self.matches_op_words(pos, op) {
                if best.as_ref().map_or(true, |(_, b_count)| count > *b_count) {
                    best = Some((op.clone(), count));
                }
            }
        }
        best
    }

    fn matches_op_words(&self, pos: usize, op: &str) -> Option<usize> {
        let words: Vec<&str> = op.split_whitespace().collect();
        if words.is_empty() {
            return None;
        }
        for (i, w) in words.iter().enumerate() {
            let tok = self.tokens.get(pos + i)?;
            if !self.is_literal_token(tok, w) {
                return None;
            }
        }
        Some(words.len())
    }

    pub(crate) fn is_literal_token(&self, tok: &Token, expected: &str) -> bool {
        (tok.kind == "KEYWORD" || tok.kind == "SYMBOL" || tok.kind == "IDENT")
            && tok.text == expected
    }
}
