pub mod eval;
pub mod template;

use std::collections::{BTreeMap, HashMap};

use crate::diagnostic::{Diagnostic, TranspileError};
use crate::emitter::eval::{eval_guard, EvalCtx};
use crate::parser::ast::AstValue;
use crate::spec::EmitSpec;

#[derive(Debug, Clone, Default)]
pub struct SymbolInfo {
    pub ty: Option<String>,
}

impl EmitSpec {
    pub(crate) fn emit_type_simple(&self, name: &str) -> String {
        self.types
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_string())
    }
}

pub struct Emitter<'a> {
    pub spec: &'a EmitSpec,
    pub sections: BTreeMap<String, Vec<String>>,
    pub scopes: Vec<HashMap<String, SymbolInfo>>,
    pub contexts: Vec<String>,
}

impl<'a> Emitter<'a> {
    pub fn new(spec: &'a EmitSpec) -> Self {
        let mut sections = BTreeMap::new();
        for sec in &spec.sections {
            sections.insert(sec.clone(), Vec::new());
        }
        Self {
            spec,
            sections,
            scopes: vec![HashMap::new()],
            contexts: Vec::new(),
        }
    }

    pub fn emit(mut self, root: &AstValue) -> Result<String, TranspileError> {
        let root_out = self.emit_value(root)?;
        if !root_out.is_empty() {
            let default_sec = self.spec.default_section.clone();
            if let Some(sec) = self.sections.get_mut(&default_sec) {
                if sec.is_empty() {
                    sec.push(root_out);
                }
            }
        }

        let empty_fields = BTreeMap::new();
        let tpl = self.spec.file_template.clone();
        self.render_template(&tpl, &empty_fields)
    }

    pub(crate) fn emit_value(&mut self, val: &AstValue) -> Result<String, TranspileError> {
        match val {
            AstValue::Null => Ok(String::new()),
            AstValue::Str(s) => Ok(s.clone()),
            AstValue::Token(tok) => {
                // Allow rules targeting token kind (e.g. STRING, INT, IDENT, BOOL)
                if self.spec.rules.contains_key(&tok.kind) {
                    let mut fields = BTreeMap::new();
                    fields.insert("text".to_string(), AstValue::Str(tok.text.clone()));
                    fields.insert("kind".to_string(), AstValue::Str(tok.kind.clone()));
                    return self.emit_node(&tok.kind, &fields, Some(tok.span));
                }
                Ok(tok.text.clone())
            }
            AstValue::List(items) => {
                let mut parts = Vec::new();
                for item in items {
                    let s = self.emit_value(item)?;
                    if !s.is_empty() {
                        parts.push(s);
                    }
                }
                Ok(parts.join("\n"))
            }
            AstValue::Node { kind, fields, span } => self.emit_node(kind, fields, Some(*span)),
        }
    }

    fn emit_node(
        &mut self,
        kind: &str,
        fields: &BTreeMap<String, AstValue>,
        span: Option<crate::diagnostic::Span>,
    ) -> Result<String, TranspileError> {
        let rules = self.spec.rules.get(kind).ok_or_else(|| {
            let mut d = Diagnostic::new(format!("No [emit.rules.{kind}] defined for AST node '{kind}'"));
            if let Some(sp) = span {
                d = d.with_span(sp);
            }
            TranspileError::Emit(d)
        })?;

        let mut matched_rule = None;
        for rule in rules {
            let ok = match &rule.when {
                None => true,
                Some(guard) => {
                    let ctx = EvalCtx {
                        fields,
                        emit_spec: self.spec,
                        scopes: &self.scopes,
                        contexts: &self.contexts,
                    };
                    eval_guard(guard, &ctx)?
                }
            };
            if ok {
                matched_rule = Some(rule.clone());
                break;
            }
        }

        let rule = matched_rule.ok_or_else(|| {
            let mut d = Diagnostic::new(format!(
                "No emit rule guard matched for AST node '{kind}'"
            ));
            if let Some(sp) = span {
                d = d.with_span(sp);
            }
            TranspileError::Emit(d)
        })?;

        // Scope management: define in current scope BEFORE pushing new scope if not pushing,
        // wait: for `fn_def` (`scope = "function"`, `define_list = "params"`), we want params defined
        // INSIDE the pushed scope, whereas `fn_def` itself has no `define` (or defines in parent).
        // Let's handle `define` in current scope (for variable assignments) and `define_list` inside
        // the newly pushed scope (for function parameters / loop variables)!
        if let Some(def_field) = &rule.define {
            if rule.scope.is_none() {
                if let Some(name) = fields.get(def_field).and_then(|v| v.raw_text()) {
                    let ty_field = rule.define_type.as_deref().unwrap_or("ty");
                    let ty = fields.get(ty_field).and_then(extract_type_name);
                    if let Some(top) = self.scopes.last_mut() {
                        top.insert(name.to_string(), SymbolInfo { ty });
                    }
                }
            }
        }

        let pushed_scope = if matches!(rule.scope.as_deref(), Some("push") | Some("function")) {
            self.scopes.push(HashMap::new());
            true
        } else {
            false
        };

        if pushed_scope {
            if let Some(def_field) = &rule.define {
                if let Some(name) = fields.get(def_field).and_then(|v| v.raw_text()) {
                    let ty_field = rule.define_type.as_deref().unwrap_or("ty");
                    let ty = fields.get(ty_field).and_then(extract_type_name);
                    if let Some(top) = self.scopes.last_mut() {
                        top.insert(name.to_string(), SymbolInfo { ty });
                    }
                }
            }
        }

        if let Some(list_field) = &rule.define_list {
            if let Some(AstValue::List(items)) = fields.get(list_field) {
                if let Some(top) = self.scopes.last_mut() {
                    for item in items {
                        if let AstValue::Node { fields: pf, .. } = item {
                            if let Some(pname) = pf.get("name").and_then(|v| v.raw_text()) {
                                let ty = pf.get("ty").and_then(extract_type_name);
                                top.insert(pname.to_string(), SymbolInfo { ty });
                            }
                        } else if let Some(pname) = item.raw_text() {
                            top.insert(pname.to_string(), SymbolInfo { ty: None });
                        }
                    }
                }
            }
        }

        let pushed_ctx = if let Some(ctx_name) = &rule.context {
            self.contexts.push(ctx_name.clone());
            true
        } else {
            false
        };

        let rendered_res = self.render_template(&rule.template, fields);

        if pushed_ctx {
            self.contexts.pop();
        }
        if pushed_scope {
            self.scopes.pop();
        }

        let rendered = rendered_res?;

        if let Some(sec_name) = &rule.section {
            if !rendered.is_empty() {
                self.sections
                    .entry(sec_name.clone())
                    .or_default()
                    .push(rendered);
            }
            Ok(String::new())
        } else {
            Ok(rendered)
        }
    }
}

fn extract_type_name(val: &AstValue) -> Option<String> {
    if let Some(t) = val.raw_text() {
        return Some(t.to_string());
    }
    if let AstValue::Node { fields, .. } = val {
        if let Some(n) = fields.get("name").and_then(|v| v.raw_text()) {
            return Some(n.to_string());
        }
    }
    None
}
