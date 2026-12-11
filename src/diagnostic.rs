use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub col: usize,
}

impl Span {
    pub fn merge(self, other: Span) -> Span {
        if self.line == 0 {
            return other;
        }
        if other.line == 0 {
            return self;
        }
        let (start, line, col) = if self.start <= other.start {
            (self.start, self.line, self.col)
        } else {
            (other.start, other.line, other.col)
        };
        let end = self.end.max(other.end);
        Span {
            start,
            end,
            line,
            col,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub message: String,
    pub span: Option<Span>,
    pub hint: Option<String>,
}

impl Diagnostic {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            span: None,
            hint: None,
        }
    }

    pub fn with_span(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

#[derive(Debug)]
pub enum TranspileError {
    Io(String),
    Spec(String),
    Lex(Diagnostic),
    Parse(Diagnostic),
    Transform(String),
    Emit(Diagnostic),
    Toolchain(String),
}

impl fmt::Display for TranspileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TranspileError::Io(m) => write!(f, "I/O error: {m}"),
            TranspileError::Spec(m) => write!(f, "Spec error: {m}"),
            TranspileError::Lex(d) => write!(f, "Lex error: {}", d.message),
            TranspileError::Parse(d) => write!(f, "Parse error: {}", d.message),
            TranspileError::Transform(m) => write!(f, "Transform error: {m}"),
            TranspileError::Emit(d) => write!(f, "Emit error: {}", d.message),
            TranspileError::Toolchain(m) => write!(f, "Toolchain error: {m}"),
        }
    }
}

impl std::error::Error for TranspileError {}

pub fn format_diagnostic(err: &TranspileError, source_name: &str, source: &str) -> String {
    let (kind, diag) = match err {
        TranspileError::Lex(d) => ("Lex error", d),
        TranspileError::Parse(d) => ("Parse error", d),
        TranspileError::Emit(d) => ("Emit error", d),
        other => return other.to_string(),
    };

    let mut out = format!("{kind}: {}\n", diag.message);
    if let Some(span) = diag.span {
        if span.line > 0 {
            out.push_str(&format!("  --> {source_name}:{}:{}\n", span.line, span.col));
            if let Some(line_str) = source.lines().nth(span.line - 1) {
                let line_num = span.line.to_string();
                let pad = " ".repeat(line_num.len());
                let caret_offset = span.col.saturating_sub(1);
                let caret_len = if span.end > span.start {
                    (span.end - span.start).min(line_str.len().saturating_sub(caret_offset)).max(1)
                } else {
                    1
                };
                out.push_str(&format!("{pad} |\n"));
                out.push_str(&format!("{line_num} | {line_str}\n"));
                out.push_str(&format!(
                    "{pad} | {}{}\n",
                    " ".repeat(caret_offset),
                    "^".repeat(caret_len)
                ));
            }
        }
    }
    if let Some(hint) = &diag.hint {
        out.push_str(&format!("  = hint: {hint}\n"));
    }
    out
}
