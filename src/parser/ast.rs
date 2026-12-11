use std::collections::BTreeMap;

use crate::diagnostic::Span;
use crate::lexer::Token;

#[derive(Debug, Clone, PartialEq)]
pub enum AstValue {
    Null,
    Token(Token),
    Str(String),
    List(Vec<AstValue>),
    Node {
        kind: String,
        fields: BTreeMap<String, AstValue>,
        span: Span,
    },
}

impl AstValue {
    pub fn span(&self) -> Span {
        match self {
            AstValue::Null | AstValue::Str(_) => Span::default(),
            AstValue::Token(t) => t.span,
            AstValue::List(items) => {
                let mut sp = Span::default();
                for item in items {
                    sp = sp.merge(item.span());
                }
                sp
            }
            AstValue::Node { span, .. } => *span,
        }
    }

    pub fn kind_name(&self) -> &str {
        match self {
            AstValue::Null => "Null",
            AstValue::Token(t) => &t.kind,
            AstValue::Str(_) => "Str",
            AstValue::List(_) => "List",
            AstValue::Node { kind, .. } => kind,
        }
    }

    pub fn raw_text(&self) -> Option<&str> {
        match self {
            AstValue::Token(t) => Some(&t.text),
            AstValue::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn is_truthy_non_empty(&self) -> bool {
        match self {
            AstValue::Null => false,
            AstValue::List(items) => !items.is_empty(),
            AstValue::Str(s) => !s.is_empty(),
            AstValue::Token(_) | AstValue::Node { .. } => true,
        }
    }

    pub fn pretty_print(&self) -> String {
        let mut out = String::new();
        self.fmt_pretty(&mut out, 0);
        out
    }

    fn fmt_pretty(&self, out: &mut String, indent: usize) {
        let pad = "  ".repeat(indent);
        match self {
            AstValue::Null => out.push_str("null"),
            AstValue::Str(s) => out.push_str(&format!("{s:?}")),
            AstValue::Token(t) => {
                out.push_str(&format!("{}({:?})", t.kind, t.text));
            }
            AstValue::List(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                } else {
                    out.push_str("[\n");
                    for item in items {
                        out.push_str(&"  ".repeat(indent + 1));
                        item.fmt_pretty(out, indent + 1);
                        out.push('\n');
                    }
                    out.push_str(&pad);
                    out.push(']');
                }
            }
            AstValue::Node { kind, fields, .. } => {
                out.push_str(kind);
                if fields.is_empty() {
                    out.push_str(" {}");
                } else {
                    out.push_str(" {\n");
                    for (k, v) in fields {
                        out.push_str(&"  ".repeat(indent + 1));
                        out.push_str(k);
                        out.push_str(": ");
                        v.fmt_pretty(out, indent + 1);
                        out.push('\n');
                    }
                    out.push_str(&pad);
                    out.push('}');
                }
            }
        }
    }
}
