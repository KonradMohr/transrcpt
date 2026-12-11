use std::collections::BTreeMap;

use crate::diagnostic::TranspileError;
use crate::parser::ast::AstValue;
use crate::spec::TransformSpec;

pub fn apply_transforms(
    mut ast: AstValue,
    transforms: &[TransformSpec],
) -> Result<AstValue, TranspileError> {
    for tr in transforms {
        ast = apply_one(ast, tr)?;
    }
    Ok(ast)
}

fn apply_one(ast: AstValue, tr: &TransformSpec) -> Result<AstValue, TranspileError> {
    match ast {
        AstValue::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(apply_one(item, tr)?);
            }
            Ok(AstValue::List(out))
        }
        AstValue::Node {
            mut kind,
            mut fields,
            span,
        } => {
            // First transform children
            let keys: Vec<String> = fields.keys().cloned().collect();
            for k in keys {
                let v = fields.remove(&k).unwrap();
                fields.insert(k, apply_one(v, tr)?);
            }

            match tr {
                TransformSpec::DesugarChain {
                    target_node,
                    combine_op,
                    bin_node,
                } if kind == *target_node => {
                    if let (
                        Some(left),
                        Some(AstValue::List(ops)),
                        Some(AstValue::List(comps)),
                    ) = (
                        fields.get("left").cloned(),
                        fields.get("ops"),
                        fields.get("comparators"),
                    ) {
                        if ops.len() == comps.len() && !ops.is_empty() {
                            let mut pairs = Vec::with_capacity(ops.len());
                            let mut prev = left;
                            for (op, comp) in ops.iter().zip(comps.iter()) {
                                let pair_span = prev.span().merge(comp.span());
                                let mut pf = BTreeMap::new();
                                pf.insert("lhs".to_string(), prev);
                                pf.insert("op".to_string(), op.clone());
                                pf.insert("rhs".to_string(), comp.clone());
                                pairs.push(AstValue::Node {
                                    kind: bin_node.clone(),
                                    fields: pf,
                                    span: pair_span,
                                });
                                prev = comp.clone();
                            }
                            let mut iter = pairs.into_iter();
                            let mut acc = iter.next().unwrap();
                            for next in iter {
                                let combined_span = acc.span().merge(next.span());
                                let mut cf = BTreeMap::new();
                                cf.insert("lhs".to_string(), acc);
                                cf.insert("op".to_string(), AstValue::Str(combine_op.clone()));
                                cf.insert("rhs".to_string(), next);
                                acc = AstValue::Node {
                                    kind: bin_node.clone(),
                                    fields: cf,
                                    span: combined_span,
                                };
                            }
                            return Ok(acc);
                        }
                    }
                    Ok(AstValue::Node { kind, fields, span })
                }
                TransformSpec::RewriteIdentInNode {
                    target_node,
                    when_field_eq,
                    from,
                    to,
                } if kind == *target_node => {
                    if check_field_eq(&fields, when_field_eq) {
                        for v in fields.values_mut() {
                            rewrite_ident(v, from, to);
                        }
                    }
                    Ok(AstValue::Node { kind, fields, span })
                }
                TransformSpec::StripFirstParam {
                    target_node,
                    param_field,
                    name_field,
                    param_name,
                } if kind == *target_node => {
                    if let Some(AstValue::List(params)) = fields.get_mut(param_field) {
                        if let Some(AstValue::Node { fields: pf, .. }) = params.first() {
                            if pf.get(name_field).and_then(|v| v.raw_text()) == Some(param_name) {
                                params.remove(0);
                            }
                        }
                    }
                    Ok(AstValue::Node { kind, fields, span })
                }
                TransformSpec::RenameNode {
                    from_kind,
                    to_kind,
                    when_field_eq,
                } if kind == *from_kind => {
                    if check_field_eq(&fields, when_field_eq) {
                        kind = to_kind.clone();
                    }
                    Ok(AstValue::Node { kind, fields, span })
                }
                _ => Ok(AstValue::Node { kind, fields, span }),
            }
        }
        other => Ok(other),
    }
}

fn check_field_eq(
    fields: &BTreeMap<String, AstValue>,
    cond: &Option<(String, String)>,
) -> bool {
    match cond {
        None => true,
        Some((field, expected)) => fields
            .get(field)
            .and_then(|v| v.raw_text())
            .is_some_and(|t| t == expected),
    }
}

fn rewrite_ident(ast: &mut AstValue, from: &str, to: &str) {
    match ast {
        AstValue::Token(tok) => {
            if tok.kind == "IDENT" && tok.text == from {
                tok.text = to.to_string();
            }
        }
        AstValue::List(items) => {
            for item in items {
                rewrite_ident(item, from, to);
            }
        }
        AstValue::Node { fields, .. } => {
            for v in fields.values_mut() {
                rewrite_ident(v, from, to);
            }
        }
        _ => {}
    }
}
