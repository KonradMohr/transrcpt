use std::collections::BTreeMap;

use crate::diagnostic::{Diagnostic, TranspileError};
use crate::emitter::eval::{eval_guard, EvalCtx};
use crate::emitter::Emitter;
use crate::parser::ast::AstValue;

enum TemplateVal {
    Str(String),
    List(Vec<AstValue>),
    RawList(Vec<String>),
}

impl<'a> Emitter<'a> {
    pub(crate) fn render_template(
        &mut self,
        template: &str,
        fields: &BTreeMap<String, AstValue>,
    ) -> Result<String, TranspileError> {
        let mut out = String::new();
        let mut pos = 0usize;
        while pos < template.len() {
            let next_expr = template[pos..].find("{{");
            let next_tag = template[pos..].find("{%");
            match (next_expr, next_tag) {
                (None, None) => {
                    out.push_str(&template[pos..]);
                    break;
                }
                (Some(e), None) => {
                    out.push_str(&template[pos..pos + e]);
                    pos = self.render_next_expr_at(template, pos + e, fields, &mut out)?;
                }
                (None, Some(t)) => {
                    out.push_str(&template[pos..pos + t]);
                    pos = self.render_next_tag(template, pos + t, fields, &mut out)?;
                }
                (Some(e), Some(t)) if e < t => {
                    out.push_str(&template[pos..pos + e]);
                    pos = self.render_next_expr_at(template, pos + e, fields, &mut out)?;
                }
                (Some(_), Some(t)) => {
                    out.push_str(&template[pos..pos + t]);
                    pos = self.render_next_tag(template, pos + t, fields, &mut out)?;
                }
            }
        }
        Ok(out)
    }

    fn render_next_expr_at(
        &mut self,
        template: &str,
        start: usize,
        fields: &BTreeMap<String, AstValue>,
        out: &mut String,
    ) -> Result<usize, TranspileError> {
        let after_open = start + 2;
        let rel_end = template[after_open..].find("}}").ok_or_else(|| {
            TranspileError::Emit(Diagnostic::new(format!(
                "Unclosed '{{{{' in template: {template}"
            )))
        })?;
        let end = after_open + rel_end;
        let expr = template[after_open..end].trim();
        let rendered = self.eval_template_expr(expr, fields)?;
        out.push_str(&rendered);
        Ok(end + 2)
    }

    fn render_next_tag(
        &mut self,
        template: &str,
        start: usize,
        fields: &BTreeMap<String, AstValue>,
        out: &mut String,
    ) -> Result<usize, TranspileError> {
        let after_open = start + 2;
        let rel_end = template[after_open..].find("%}").ok_or_else(|| {
            TranspileError::Emit(Diagnostic::new(format!(
                "Unclosed '{{%' in template: {template}"
            )))
        })?;
        let tag_end = after_open + rel_end;
        let tag = template[after_open..tag_end].trim();
        let first_cond = tag.strip_prefix("if ").ok_or_else(|| {
            TranspileError::Emit(Diagnostic::new(format!(
                "Unexpected template tag '{{% {tag} %}}' (expected '{{% if ... %}}')"
            )))
        })?;

        let mut branches: Vec<(Option<String>, &str)> = Vec::new();
        let mut cur_cond: Option<String> = Some(first_cond.trim().to_string());
        let mut branch_start = tag_end + 2;
        let mut scan = branch_start;
        let mut depth = 0usize;
        let mut endif_end = None;

        while let Some(rel) = template[scan..].find("{%") {
            let t_start = scan + rel;
            let t_after = t_start + 2;
            let t_rel_end = template[t_after..].find("%}").ok_or_else(|| {
                TranspileError::Emit(Diagnostic::new(format!(
                    "Unclosed '{{%' in template: {template}"
                )))
            })?;
            let t_end = t_after + t_rel_end;
            let inner = template[t_after..t_end].trim();
            if inner.starts_with("if ") {
                depth += 1;
            } else if inner == "endif" {
                if depth == 0 {
                    branches.push((cur_cond.take(), &template[branch_start..t_start]));
                    endif_end = Some(t_end + 2);
                    break;
                }
                depth -= 1;
            } else if depth == 0 && inner.starts_with("elif ") {
                branches.push((cur_cond.take(), &template[branch_start..t_start]));
                cur_cond = Some(inner.strip_prefix("elif ").unwrap().trim().to_string());
                branch_start = t_end + 2;
            } else if depth == 0 && inner == "else" {
                branches.push((cur_cond.take(), &template[branch_start..t_start]));
                cur_cond = None;
                branch_start = t_end + 2;
            }
            scan = t_end + 2;
        }

        let next_pos = endif_end.ok_or_else(|| {
            TranspileError::Emit(Diagnostic::new(format!(
                "Missing '{{% endif %}}' in template: {template}"
            )))
        })?;

        for (cond_opt, body) in branches {
            let matched = match cond_opt {
                None => true,
                Some(guard) => {
                    let ctx = EvalCtx {
                        fields,
                        emit_spec: self.spec,
                        scopes: &self.scopes,
                        contexts: &self.contexts,
                    };
                    eval_guard(&guard, &ctx)?
                }
            };
            if matched {
                let rendered = self.render_template(body, fields)?;
                out.push_str(&rendered);
                break;
            }
        }

        Ok(next_pos)
    }

    fn eval_template_expr(
        &mut self,
        expr: &str,
        fields: &BTreeMap<String, AstValue>,
    ) -> Result<String, TranspileError> {
        let stages = split_pipeline(expr);
        if stages.is_empty() {
            return Ok(String::new());
        }

        let target = stages[0].trim();
        let filters = &stages[1..];

        // Resolve initial value
        let mut cur: Option<TemplateVal> = None;
        let has_raw = filters.iter().any(|f| f.trim() == "raw");

        if target == "prelude" {
            cur = Some(TemplateVal::Str(
                self.spec.prelude.clone().unwrap_or_default(),
            ));
        } else if let Some(sec_name) = target.strip_prefix("sections.") {
            let joined = self
                .sections
                .get(sec_name)
                .map(|items| items.join("\n"))
                .unwrap_or_default();
            cur = Some(TemplateVal::Str(joined));
        } else {
            let val = resolve_field_path(fields, target).ok_or_else(|| {
                TranspileError::Emit(Diagnostic::new(format!(
                    "Template referenced missing field '{target}'"
                )))
            })?;

            // Check if the very first filter handles the raw AstValue directly
            if let Some(first_f) = filters.first() {
                let first_trimmed = first_f.trim();
                if first_trimmed == "map_type" {
                    let mapped = self.map_type_ast(val)?;
                    cur = Some(TemplateVal::Str(mapped));
                    return self.apply_remaining_filters(cur.unwrap(), &filters[1..]);
                }
                if first_trimmed == "raw" {
                    let s = match val {
                        AstValue::Null => String::new(),
                        AstValue::Token(t) => t.text.clone(),
                        AstValue::Str(s) => s.clone(),
                        AstValue::List(items) => {
                            let raws: Vec<String> = items
                                .iter()
                                .filter_map(|i| i.raw_text().map(|s| s.to_string()))
                                .collect();
                            raws.join("\n")
                        }
                        AstValue::Node { .. } => self.emit_value(val)?,
                    };
                    cur = Some(TemplateVal::Str(s));
                    return self.apply_remaining_filters(cur.unwrap(), &filters[1..]);
                }
                if first_trimmed.starts_with("emit_op(")
                    || first_trimmed.starts_with("builtin(")
                    || first_trimmed.starts_with("method(")
                    || first_trimmed.starts_with("map(")
                    || first_trimmed.starts_with("join(")
                {
                    if let AstValue::List(items) = val {
                        cur = Some(TemplateVal::List(items.clone()));
                    } else {
                        let s = val.raw_text().map(|s| s.to_string()).unwrap_or_default();
                        cur = Some(TemplateVal::Str(s));
                    }
                    // Let the filter loop handle it with access to `fields`
                    return self.apply_filters_with_fields(cur.unwrap(), val, filters, fields, has_raw);
                }
            }

            if cur.is_none() {
                cur = Some(match val {
                    AstValue::List(items) => TemplateVal::List(items.clone()),
                    other => TemplateVal::Str(self.emit_value(other)?),
                });
            }
        }

        self.apply_filters_with_fields(
            cur.unwrap(),
            resolve_field_path(fields, target).unwrap_or(&AstValue::Null),
            filters,
            fields,
            has_raw,
        )
    }

    fn apply_remaining_filters(
        &mut self,
        initial: TemplateVal,
        filters: &[String],
    ) -> Result<String, TranspileError> {
        let empty = BTreeMap::new();
        self.apply_filters_with_fields(initial, &AstValue::Null, filters, &empty, false)
    }

    fn apply_filters_with_fields(
        &mut self,
        mut cur: TemplateVal,
        target_ast: &AstValue,
        filters: &[String],
        fields: &BTreeMap<String, AstValue>,
        _has_raw: bool,
    ) -> Result<String, TranspileError> {
        for f_raw in filters {
            let f = f_raw.trim();
            if f == "raw" {
                cur = TemplateVal::Str(match target_ast {
                    AstValue::Null => String::new(),
                    AstValue::Token(t) => t.text.clone(),
                    AstValue::Str(s) => s.clone(),
                    _ => self.val_to_string(cur)?,
                });
            } else if f == "trim" {
                let s = self.val_to_string(cur)?;
                cur = TemplateVal::Str(s.trim().to_string());
            } else if f == "escape_str" {
                let s = self.val_to_string(cur)?;
                cur = TemplateVal::Str(escape_string_literal(&s));
            } else if f == "escape_js_template" {
                let s = self.val_to_string(cur)?;
                cur = TemplateVal::Str(escape_js_template_literal(&s));
            } else if let Some(arg) = parse_filter_call(f, "indent") {
                let n: usize = arg.trim().parse().map_err(|_| {
                    TranspileError::Spec(format!("Invalid indent amount '{arg}'"))
                })?;
                let s = self.val_to_string(cur)?;
                cur = TemplateVal::Str(indent_lines(&s, n));
            } else if let Some(arg) = parse_filter_call(f, "join") {
                let sep = unquote_arg(&arg);
                let joined = match cur {
                    TemplateVal::List(items) => {
                        let mut parts = Vec::new();
                        for item in &items {
                            let emitted = self.emit_value(item)?;
                            if !emitted.is_empty() {
                                parts.push(emitted);
                            }
                        }
                        parts.join(&sep)
                    }
                    TemplateVal::RawList(items) => items.join(&sep),
                    TemplateVal::Str(s) => s,
                };
                cur = TemplateVal::Str(joined);
            } else if let Some(arg) = parse_filter_call(f, "map") {
                let mini_tpl = unquote_arg(&arg);
                let items = match cur {
                    TemplateVal::List(items) => items,
                    _ => {
                        return Err(TranspileError::Emit(Diagnostic::new(
                            "`map(...)` filter requires a list field",
                        )))
                    }
                };
                let mut rendered_items = Vec::with_capacity(items.len());
                for item in &items {
                    rendered_items.push(self.render_item_template(&mini_tpl, item)?);
                }
                cur = TemplateVal::RawList(rendered_items);
            } else if let Some(arg) = parse_filter_call(f, "default") {
                let fallback = unquote_arg(&arg);
                let s = self.val_to_string(cur)?;
                cur = TemplateVal::Str(if s.is_empty() { fallback } else { s });
            } else if let Some(arg) = parse_filter_call(f, "wrap") {
                let wrap_args = split_call_args(&arg);
                if wrap_args.len() < 2 || wrap_args.len() > 3 {
                    return Err(TranspileError::Spec(format!(
                        "wrap(...) expects 2 or 3 arguments, got '{arg}'"
                    )));
                }
                let prefix = unquote_arg(&wrap_args[0]);
                let suffix = unquote_arg(&wrap_args[1]);
                let empty_val = wrap_args
                    .get(2)
                    .map(|a| unquote_arg(a))
                    .unwrap_or_default();
                let s = self.val_to_string(cur)?;
                cur = TemplateVal::Str(if s.is_empty() {
                    empty_val
                } else {
                    format!("{prefix}{s}{suffix}")
                });
            } else if let Some(arg) = parse_filter_call(f, "replace") {
                let rep_args = split_call_args(&arg);
                if rep_args.len() != 2 {
                    return Err(TranspileError::Spec(format!(
                        "replace(...) expects 2 arguments, got '{arg}'"
                    )));
                }
                let from = unquote_arg(&rep_args[0]);
                let raw_to_arg = rep_args[1].trim();
                let to = if (raw_to_arg.starts_with('"') && raw_to_arg.ends_with('"'))
                    || (raw_to_arg.starts_with('\'') && raw_to_arg.ends_with('\''))
                {
                    unquote_arg(raw_to_arg)
                } else if let Some(val_ast) = resolve_field_path(fields, raw_to_arg) {
                    self.emit_value(val_ast)?
                } else {
                    raw_to_arg.to_string()
                };
                let s = self.val_to_string(cur)?;
                cur = TemplateVal::Str(s.replace(&from, &to));
            } else if let Some(arg) = parse_filter_call(f, "emit_op") {
                let arg_names: Vec<&str> = arg.split(',').map(|s| s.trim()).collect();
                let op_str = target_ast.raw_text().unwrap_or("");
                let tpl = self.spec.operators.get(op_str).cloned();
                let rendered = if arg_names.len() == 2 {
                    let lhs_ast = fields.get(arg_names[0]).ok_or_else(|| {
                        TranspileError::Emit(Diagnostic::new(format!(
                            "emit_op missing field '{}'",
                            arg_names[0]
                        )))
                    })?;
                    let rhs_ast = fields.get(arg_names[1]).ok_or_else(|| {
                        TranspileError::Emit(Diagnostic::new(format!(
                            "emit_op missing field '{}'",
                            arg_names[1]
                        )))
                    })?;
                    let lhs = self.emit_value(lhs_ast)?;
                    let rhs = self.emit_value(rhs_ast)?;
                    if let Some(t) = tpl {
                        t.replace("{{lhs}}", &lhs)
                            .replace("{{rhs}}", &rhs)
                            .replace("{{op}}", op_str)
                    } else {
                        format!("({lhs} {op_str} {rhs})")
                    }
                } else if arg_names.len() == 1 && !arg_names[0].is_empty() {
                    let op_ast = fields.get(arg_names[0]).ok_or_else(|| {
                        TranspileError::Emit(Diagnostic::new(format!(
                            "emit_op missing field '{}'",
                            arg_names[0]
                        )))
                    })?;
                    let operand = self.emit_value(op_ast)?;
                    if let Some(t) = tpl {
                        t.replace("{{operand}}", &operand).replace("{{op}}", op_str)
                    } else {
                        format!("({op_str}{operand})")
                    }
                } else {
                    return Err(TranspileError::Spec(format!(
                        "emit_op(...) expects 1 or 2 field names, got '{arg}'"
                    )));
                };
                cur = TemplateVal::Str(rendered);
            } else if let Some(arg) = parse_filter_call(f, "builtin") {
                let args_field = arg.trim();
                let name = target_ast.raw_text().unwrap_or("");
                let args_list = match fields.get(args_field) {
                    Some(AstValue::List(items)) => items.as_slice(),
                    _ => &[],
                };
                let arity_key = format!("{name}/{}", args_list.len());
                let tpl = self
                    .spec
                    .builtins
                    .get(&arity_key)
                    .or_else(|| self.spec.builtins.get(name))
                    .cloned()
                    .ok_or_else(|| {
                        TranspileError::Emit(Diagnostic::new(format!(
                            "No builtin mapping found for '{name}'"
                        )))
                    })?;
                let mut emitted_args = Vec::with_capacity(args_list.len());
                for a in args_list {
                    emitted_args.push(self.emit_value(a)?);
                }
                let mut res = tpl.replace("{{args}}", &emitted_args.join(", "));
                for (i, a) in emitted_args.iter().enumerate() {
                    res = res.replace(&format!("{{{{{i}}}}}"), a);
                }
                cur = TemplateVal::Str(res);
            } else if let Some(arg) = parse_filter_call(f, "method") {
                let parts: Vec<&str> = arg.split(',').map(|s| s.trim()).collect();
                if parts.len() != 2 {
                    return Err(TranspileError::Spec(format!(
                        "method(...) filter expects (receiver_field, args_field), got '{arg}'"
                    )));
                }
                let recv_ast = fields.get(parts[0]).ok_or_else(|| {
                    TranspileError::Emit(Diagnostic::new(format!(
                        "method filter missing receiver field '{}'",
                        parts[0]
                    )))
                })?;
                let recv = self.emit_value(recv_ast)?;
                let mname = target_ast.raw_text().unwrap_or("");
                let args_list = match fields.get(parts[1]) {
                    Some(AstValue::List(items)) => items.as_slice(),
                    _ => &[],
                };
                let arity_key = format!("{mname}/{}", args_list.len());
                let tpl = self
                    .spec
                    .methods
                    .get(&arity_key)
                    .or_else(|| self.spec.methods.get(mname))
                    .cloned()
                    .ok_or_else(|| {
                        TranspileError::Emit(Diagnostic::new(format!(
                            "No method mapping found for '{mname}'"
                        )))
                    })?;
                let mut emitted_args = Vec::with_capacity(args_list.len());
                for a in args_list {
                    emitted_args.push(self.emit_value(a)?);
                }
                let mut res = tpl
                    .replace("{{receiver}}", &recv)
                    .replace("{{args}}", &emitted_args.join(", "));
                for (i, a) in emitted_args.iter().enumerate() {
                    res = res.replace(&format!("{{{{{i}}}}}"), a);
                }
                cur = TemplateVal::Str(res);
            } else if f == "map_type" {
                let mapped = self.map_type_ast(target_ast)?;
                cur = TemplateVal::Str(mapped);
            } else {
                return Err(TranspileError::Spec(format!(
                    "Unknown template filter '{f}'"
                )));
            }
        }
        self.val_to_string(cur)
    }

    fn val_to_string(&mut self, val: TemplateVal) -> Result<String, TranspileError> {
        match val {
            TemplateVal::Str(s) => Ok(s),
            TemplateVal::RawList(items) => Ok(items.join("\n")),
            TemplateVal::List(items) => {
                let mut parts = Vec::new();
                for item in &items {
                    let s = self.emit_value(item)?;
                    if !s.is_empty() {
                        parts.push(s);
                    }
                }
                Ok(parts.join("\n"))
            }
        }
    }

    fn render_item_template(
        &mut self,
        tpl: &str,
        item: &AstValue,
    ) -> Result<String, TranspileError> {
        // Supports $item.<field>|map_type, $item.<field>|raw, $item.<field>, and $item
        let mut out = String::new();
        let mut i = 0;
        let bytes = tpl.as_bytes();
        while i < bytes.len() {
            if tpl[i..].starts_with("$item") {
                i += 5;
                if tpl[i..].starts_with('.') {
                    i += 1;
                    let start = i;
                    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_')
                    {
                        i += 1;
                    }
                    let field_name = &tpl[start..i];
                    let mut filter_name = None;
                    if tpl[i..].starts_with('|') {
                        i += 1;
                        let fstart = i;
                        while i < bytes.len()
                            && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_')
                        {
                            i += 1;
                        }
                        filter_name = Some(&tpl[fstart..i]);
                    }
                    let sub_val = match item {
                        AstValue::Node { fields, .. } => {
                            fields.get(field_name).unwrap_or(&AstValue::Null)
                        }
                        _ => &AstValue::Null,
                    };
                    let rendered = match filter_name {
                        Some("map_type") => self.map_type_ast(sub_val)?,
                        Some("raw") => sub_val.raw_text().unwrap_or("").to_string(),
                        None => self.emit_value(sub_val)?,
                        Some(other) => {
                            return Err(TranspileError::Spec(format!(
                                "Unsupported item filter '{other}' in map(...)"
                            )))
                        }
                    };
                    out.push_str(&rendered);
                } else {
                    out.push_str(&self.emit_value(item)?);
                }
            } else {
                let ch = tpl[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
        }
        Ok(out)
    }

    pub(crate) fn map_type_ast(&self, ast: &AstValue) -> Result<String, TranspileError> {
        match ast {
            AstValue::Null => Ok(String::new()),
            AstValue::Str(s) => Ok(self
                .spec
                .emit_type_simple(s)),
            AstValue::Token(t) => Ok(self.spec.emit_type_simple(&t.text)),
            AstValue::Node { fields, .. } => {
                let name = fields
                    .get("name")
                    .and_then(|v| v.raw_text())
                    .unwrap_or("");
                if let Some(AstValue::List(args)) = fields.get("args") {
                    if !args.is_empty() {
                        let mut mapped_args = Vec::with_capacity(args.len());
                        for a in args {
                            mapped_args.push(self.map_type_ast(a)?);
                        }
                        if let Some(tpl) = self.spec.types.get(name) {
                            let mut res = tpl.replace("{{args}}", &mapped_args.join(", "));
                            for (i, a) in mapped_args.iter().enumerate() {
                                res = res.replace(&format!("{{{{{i}}}}}"), a);
                            }
                            return Ok(res);
                        }
                        return Ok(format!("{name}<{}>", mapped_args.join(", ")));
                    }
                }
                Ok(self.spec.emit_type_simple(name))
            }
            AstValue::List(items) => {
                let mut mapped = Vec::with_capacity(items.len());
                for item in items {
                    mapped.push(self.map_type_ast(item)?);
                }
                Ok(mapped.join(", "))
            }
        }
    }
}

fn split_pipeline(expr: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_quote: Option<char> = None;
    let mut paren_depth = 0usize;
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
                paren_depth += 1;
                cur.push(ch);
            }
            ')' => {
                paren_depth = paren_depth.saturating_sub(1);
                cur.push(ch);
            }
            '|' if paren_depth == 0 => {
                parts.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
        i += 1;
    }
    if !cur.trim().is_empty() || !parts.is_empty() {
        parts.push(cur);
    }
    parts
}

fn parse_filter_call(f: &str, name: &str) -> Option<String> {
    let rest = f.strip_prefix(name)?;
    let rest = rest.trim_start();
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?;
    Some(inner.to_string())
}

fn unquote_arg(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        let inner = &t[1..t.len() - 1];
        inner
            .replace("\\n", "\n")
            .replace("\\t", "\t")
            .replace("\\\"", "\"")
            .replace("\\'", "'")
            .replace("\\\\", "\\")
    } else {
        t.to_string()
    }
}

fn indent_lines(s: &str, spaces: usize) -> String {
    let pad = " ".repeat(spaces);
    let mut out = Vec::new();
    for line in s.split('\n') {
        if line.is_empty() {
            out.push(String::new());
        } else {
            out.push(format!("{pad}{line}"));
        }
    }
    out.join("\n")
}

fn escape_string_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            other => out.push(other),
        }
    }
    out
}

fn escape_js_template_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '`' => out.push_str("\\`"),
            '$' => out.push_str("\\$"),
            other => out.push(other),
        }
    }
    out
}

fn resolve_field_path<'a>(
    fields: &'a BTreeMap<String, AstValue>,
    path: &str,
) -> Option<&'a AstValue> {
    let mut parts = path.split('.');
    let first = parts.next()?;
    let mut cur = fields.get(first)?;
    for part in parts {
        match cur {
            AstValue::Node { fields: sub, .. } => {
                cur = sub.get(part)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

fn split_call_args(input: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_quote: Option<char> = None;
    let chars: Vec<char> = input.chars().collect();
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
        if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
            cur.push(ch);
        } else if ch == ',' {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
        i += 1;
    }
    if !cur.trim().is_empty() || !parts.is_empty() {
        parts.push(cur);
    }
    parts
}
