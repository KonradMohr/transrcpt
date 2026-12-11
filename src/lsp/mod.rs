use std::collections::{BTreeSet, HashMap};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::{json, Value};

use crate::corrector::source_fix::correct_source;
use crate::corrector::spec_lint::{fix_spec_text, lint_spec};
use crate::corrector::Severity;
use crate::diagnostic::TranspileError;
use crate::lexer::Lexer;
use crate::spec::{discover_specs, resolve_spec_path, LangSpec};

struct ServerState {
    docs: HashMap<String, String>,
    shutdown_requested: bool,
}

enum DocKind {
    TomlSpec(PathBuf),
    Source(LangSpec),
    Unknown,
}

pub fn run_stdio_lsp() -> Result<(), TranspileError> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut state = ServerState {
        docs: HashMap::new(),
        shutdown_requested: false,
    };

    while let Some(msg) = read_lsp_message(&mut reader)
        .map_err(|e| TranspileError::Io(format!("LSP read error: {e}")))?
    {
        let method = msg.get("method").and_then(|m| m.as_str());
        let id = msg.get("id").cloned();

        match method {
            Some("initialize") => {
                let result = json!({
                    "capabilities": {
                        "textDocumentSync": 1,
                        "completionProvider": {
                            "triggerCharacters": [".", "|", "{", ":"],
                            "resolveProvider": false
                        },
                        "hoverProvider": true,
                        "codeActionProvider": {
                            "codeActionKinds": ["quickfix", "source.fixAll"]
                        },
                        "documentFormattingProvider": true
                    },
                    "serverInfo": {
                        "name": "transrcpt-lsp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                });
                if let Some(req_id) = id {
                    write_response(&mut writer, req_id, result)
                        .map_err(|e| TranspileError::Io(format!("LSP write error: {e}")))?;
                }
            }
            Some("initialized") => {}
            Some("shutdown") => {
                state.shutdown_requested = true;
                if let Some(req_id) = id {
                    write_response(&mut writer, req_id, Value::Null)
                        .map_err(|e| TranspileError::Io(format!("LSP write error: {e}")))?;
                }
            }
            Some("exit") => {
                break;
            }
            Some("textDocument/didOpen") => {
                if let Some(td) = msg.pointer("/params/textDocument") {
                    if let (Some(uri), Some(text)) = (
                        td.get("uri").and_then(|v| v.as_str()),
                        td.get("text").and_then(|v| v.as_str()),
                    ) {
                        state.docs.insert(uri.to_string(), text.to_string());
                        publish_diagnostics(&mut writer, uri, text)
                            .map_err(|e| TranspileError::Io(format!("LSP write error: {e}")))?;
                    }
                }
            }
            Some("textDocument/didChange") => {
                if let Some(uri) = msg.pointer("/params/textDocument/uri").and_then(|v| v.as_str()) {
                    if let Some(changes) = msg
                        .pointer("/params/contentChanges")
                        .and_then(|v| v.as_array())
                    {
                        if let Some(last_text) = changes
                            .last()
                            .and_then(|c| c.get("text"))
                            .and_then(|v| v.as_str())
                        {
                            state.docs.insert(uri.to_string(), last_text.to_string());
                            publish_diagnostics(&mut writer, uri, last_text)
                                .map_err(|e| TranspileError::Io(format!("LSP write error: {e}")))?;
                        }
                    }
                }
            }
            Some("textDocument/didSave") => {
                if let Some(uri) = msg.pointer("/params/textDocument/uri").and_then(|v| v.as_str()) {
                    let text = msg
                        .pointer("/params/text")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .or_else(|| state.docs.get(uri).cloned());
                    if let Some(t) = text {
                        state.docs.insert(uri.to_string(), t.clone());
                        publish_diagnostics(&mut writer, uri, &t)
                            .map_err(|e| TranspileError::Io(format!("LSP write error: {e}")))?;
                    }
                }
            }
            Some("textDocument/didClose") => {
                if let Some(uri) = msg.pointer("/params/textDocument/uri").and_then(|v| v.as_str()) {
                    state.docs.remove(uri);
                    let clear = json!({
                        "jsonrpc": "2.0",
                        "method": "textDocument/publishDiagnostics",
                        "params": { "uri": uri, "diagnostics": [] }
                    });
                    write_lsp_message(&mut writer, &clear)
                        .map_err(|e| TranspileError::Io(format!("LSP write error: {e}")))?;
                }
            }
            Some("textDocument/completion") => {
                let res = handle_completion(&state, &msg);
                if let Some(req_id) = id {
                    write_response(&mut writer, req_id, res)
                        .map_err(|e| TranspileError::Io(format!("LSP write error: {e}")))?;
                }
            }
            Some("textDocument/hover") => {
                let res = handle_hover(&state, &msg);
                if let Some(req_id) = id {
                    write_response(&mut writer, req_id, res)
                        .map_err(|e| TranspileError::Io(format!("LSP write error: {e}")))?;
                }
            }
            Some("textDocument/codeAction") => {
                let res = handle_code_action(&state, &msg);
                if let Some(req_id) = id {
                    write_response(&mut writer, req_id, res)
                        .map_err(|e| TranspileError::Io(format!("LSP write error: {e}")))?;
                }
            }
            Some("textDocument/formatting") => {
                let res = handle_formatting(&state, &msg);
                if let Some(req_id) = id {
                    write_response(&mut writer, req_id, res)
                        .map_err(|e| TranspileError::Io(format!("LSP write error: {e}")))?;
                }
            }
            Some(_) => {
                // Unknown request: reply null if it has an id
                if let Some(req_id) = id {
                    write_response(&mut writer, req_id, Value::Null)
                        .map_err(|e| TranspileError::Io(format!("LSP write error: {e}")))?;
                }
            }
            None => {}
        }
    }

    let _ = state.shutdown_requested;
    Ok(())
}

fn read_lsp_message<R: BufRead>(reader: &mut R) -> io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(len) = v.trim().parse::<usize>() {
                    content_length = Some(len);
                }
            }
        }
    }
    let Some(len) = content_length else {
        return Ok(None);
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let val: Value = serde_json::from_slice(&buf)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some(val))
}

fn write_response<W: Write>(writer: &mut W, id: Value, result: Value) -> io::Result<()> {
    let msg = json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    });
    write_lsp_message(writer, &msg)
}

fn write_lsp_message<W: Write>(writer: &mut W, msg: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(msg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file://")?;
    let mut decoded = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(byte) = u8::from_str_radix(hex, 16) {
                    decoded.push(byte as char);
                    i += 3;
                    continue;
                }
            }
        }
        decoded.push(bytes[i] as char);
        i += 1;
    }
    Some(PathBuf::from(decoded))
}

fn classify_document(uri: &str, text: &str) -> DocKind {
    let path = uri_to_path(uri).unwrap_or_else(|| PathBuf::from(uri));
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

    if ext == "toml" {
        let looks_like_spec = text.contains("[grammar]")
            || text.contains("[lexer]")
            || text.contains("[emit]")
            || path
                .parent()
                .and_then(|p| p.file_name())
                .is_some_and(|n| n == "specs");
        if looks_like_spec {
            return DocKind::TomlSpec(path);
        }
        return DocKind::Unknown;
    }

    // Check first line for `# transrcpt: <spec>` (or `// transrcpt: <spec>`, `; transrcpt: <spec>`)
    if let Some(first_line) = text.lines().next() {
        if let Ok(re) = Regex::new(r"transrcpt:\s*([A-Za-z0-9_.-]+)") {
            if let Some(caps) = re.captures(first_line) {
                if let Ok(spec_path) = resolve_spec_path(&caps[1]) {
                    if let Ok(spec) = LangSpec::from_file(&spec_path) {
                        return DocKind::Source(spec);
                    }
                }
            }
        }
    }

    if ext.is_empty() {
        return DocKind::Unknown;
    }
    let dot_ext = format!(".{ext}");
    let specs = discover_specs();
    // Prefer py2rs over py2js if both match `.pyrs`
    let mut matches: Vec<(String, LangSpec)> = Vec::new();
    for (name, _, res) in specs {
        if let Ok(spec) = res {
            if spec.meta.source_ext == dot_ext {
                matches.push((name, spec));
            }
        }
    }
    if let Some((_, py2rs)) = matches.iter().find(|(n, _)| n == "py2rs") {
        return DocKind::Source(py2rs.clone());
    }
    if let Some((_, first)) = matches.into_iter().next() {
        return DocKind::Source(first);
    }

    DocKind::Unknown
}

fn publish_diagnostics<W: Write>(writer: &mut W, uri: &str, text: &str) -> io::Result<()> {
    let mut diags = Vec::new();
    match classify_document(uri, text) {
        DocKind::Source(spec) => {
            let report = correct_source(&spec, text);
            for fix in &report.fixes {
                let line0 = fix.line.saturating_sub(1) as u64;
                let col0 = fix.col.saturating_sub(1) as u64;
                let line_len = text
                    .lines()
                    .nth(line0 as usize)
                    .map(|l| l.chars().count() as u64)
                    .unwrap_or(col0 + 1);
                let end_col = (col0 + 1).max(line_len);
                diags.push(json!({
                    "range": {
                        "start": { "line": line0, "character": col0 },
                        "end":   { "line": line0, "character": end_col }
                    },
                    "severity": 1,
                    "source": "transrcpt",
                    "message": format!("{} (Quick Fix available)", fix.description)
                }));
            }
            if let Some(err) = report.remaining_error {
                let (line0, start_col0, end_col0) = match &err {
                    TranspileError::Lex(d) | TranspileError::Parse(d) | TranspileError::Emit(d) => {
                        if let Some(sp) = d.span {
                            let l = sp.line.saturating_sub(1) as u64;
                            let c = sp.col.saturating_sub(1) as u64;
                            let w = if sp.end > sp.start {
                                (sp.end - sp.start) as u64
                            } else {
                                1
                            };
                            (l, c, c + w)
                        } else {
                            (0, 0, 1)
                        }
                    }
                    _ => (0, 0, 1),
                };
                diags.push(json!({
                    "range": {
                        "start": { "line": line0, "character": start_col0 },
                        "end":   { "line": line0, "character": end_col0 }
                    },
                    "severity": 1,
                    "source": "transrcpt",
                    "message": err.to_string()
                }));
            }
        }
        DocKind::TomlSpec(path) => {
            let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
            match LangSpec::from_str_in_dir(text, base_dir) {
                Ok(spec) => {
                    for issue in lint_spec(&spec) {
                        let sev = match issue.severity {
                            Severity::Error => 1,
                            Severity::Warning => 2,
                        };
                        let line0 = find_issue_line(text, &issue.message) as u64;
                        let line_len = text
                            .lines()
                            .nth(line0 as usize)
                            .map(|l| l.chars().count() as u64)
                            .unwrap_or(1)
                            .max(1);
                        let mut msg = issue.message.clone();
                        if let Some(sug) = &issue.suggestion {
                            msg.push_str(&format!(" ({sug})"));
                        }
                        if issue.fix.is_some() {
                            msg.push_str(" [Quick Fix available]");
                        }
                        diags.push(json!({
                            "range": {
                                "start": { "line": line0, "character": 0 },
                                "end":   { "line": line0, "character": line_len }
                            },
                            "severity": sev,
                            "code": issue.code,
                            "source": "transrcpt",
                            "message": msg
                        }));
                    }
                }
                Err(err) => {
                    diags.push(json!({
                        "range": {
                            "start": { "line": 0, "character": 0 },
                            "end":   { "line": 0, "character": 1 }
                        },
                        "severity": 1,
                        "source": "transrcpt",
                        "message": err.to_string()
                    }));
                }
            }
        }
        DocKind::Unknown => {}
    }

    let notif = json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {
            "uri": uri,
            "diagnostics": diags
        }
    });
    write_lsp_message(writer, &notif)
}

fn find_issue_line(text: &str, message: &str) -> usize {
    // Extract quoted name from message like `'foo'` to jump to its line in the TOML
    if let Some(start) = message.find('\'') {
        if let Some(end_rel) = message[start + 1..].find('\'') {
            let needle = &message[start + 1..start + 1 + end_rel];
            if !needle.is_empty() {
                for (idx, line) in text.lines().enumerate() {
                    if line.contains(needle) {
                        return idx;
                    }
                }
            }
        }
    }
    0
}

fn handle_completion(state: &ServerState, msg: &Value) -> Value {
    let Some(uri) = msg.pointer("/params/textDocument/uri").and_then(|v| v.as_str()) else {
        return json!([]);
    };
    let Some(text) = state.docs.get(uri) else {
        return json!([]);
    };
    let line0 = msg
        .pointer("/params/position/line")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    let char0 = msg
        .pointer("/params/position/character")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;

    let line_str = text.lines().nth(line0).unwrap_or("");
    let line_prefix: String = line_str.chars().take(char0).collect();

    let mut items = Vec::new();
    match classify_document(uri, text) {
        DocKind::Source(spec) => {
            let trimmed = line_prefix.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');
            if trimmed.ends_with('.') {
                // Dot completion: methods from spec.emit.methods + document methods/attrs
                let mut seen = BTreeSet::new();
                for (key, tpl) in &spec.emit.methods {
                    let (base, has_args) = match key.split_once('/') {
                        Some((b, arity)) => (b, arity != "0"),
                        None => (key.as_str(), true),
                    };
                    if seen.insert(base.to_string()) {
                        let insert_text = if has_args {
                            format!("{base}($1)")
                        } else {
                            format!("{base}()")
                        };
                        items.push(json!({
                            "label": base,
                            "kind": 2, // Method
                            "detail": format!("method -> {tpl}"),
                            "insertText": insert_text,
                            "insertTextFormat": 2
                        }));
                    }
                }
                for (label, kind_num, detail) in extract_doc_members(text) {
                    if seen.insert(label.clone()) {
                        items.push(json!({
                            "label": label,
                            "kind": kind_num,
                            "detail": detail
                        }));
                    }
                }
            } else if trimmed.ends_with(':') || trimmed.ends_with("->") {
                // Type completion
                let mut seen = BTreeSet::new();
                for (ty, target) in &spec.emit.types {
                    if seen.insert(ty.clone()) {
                        let insert = if target.contains("{{0}}") && target.contains("{{1}}") {
                            format!("{ty}[$1, $2]")
                        } else if target.contains("{{0}}") {
                            format!("{ty}[$1]")
                        } else {
                            ty.clone()
                        };
                        items.push(json!({
                            "label": ty,
                            "kind": 7, // Class/Type
                            "detail": format!("type -> {target}"),
                            "insertText": insert,
                            "insertTextFormat": 2
                        }));
                    }
                }
                for cls in extract_class_names(text) {
                    if seen.insert(cls.clone()) {
                        items.push(json!({
                            "label": cls,
                            "kind": 7,
                            "detail": "class in document"
                        }));
                    }
                }
            } else {
                // General completion: keywords, builtins, types, document identifiers
                let partial_word: String = line_prefix
                    .chars()
                    .rev()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();

                for kw in &spec.lexer.keywords {
                    items.push(json!({
                        "label": kw,
                        "kind": 14, // Keyword
                        "detail": "keyword"
                    }));
                }

                let mut seen_builtins = BTreeSet::new();
                for (key, tpl) in &spec.emit.builtins {
                    let (base, has_args) = match key.split_once('/') {
                        Some((b, arity)) => (b, arity != "0"),
                        None => (key.as_str(), true),
                    };
                    if seen_builtins.insert(base.to_string()) {
                        let insert_text = if has_args {
                            format!("{base}($1)")
                        } else {
                            format!("{base}()")
                        };
                        items.push(json!({
                            "label": base,
                            "kind": 3, // Function
                            "detail": format!("builtin -> {tpl}"),
                            "insertText": insert_text,
                            "insertTextFormat": 2
                        }));
                    }
                }

                for (ty, target) in &spec.emit.types {
                    items.push(json!({
                        "label": ty,
                        "kind": 7,
                        "detail": format!("type -> {target}")
                    }));
                }

                if let Ok(lexer) = Lexer::new(&spec.lexer) {
                    if let Ok(tokens) = lexer.tokenize(text) {
                        let mut seen_idents = BTreeSet::new();
                        for tok in tokens {
                            if tok.kind == "IDENT"
                                && tok.text != partial_word
                                && seen_idents.insert(tok.text.clone())
                            {
                                items.push(json!({
                                    "label": tok.text,
                                    "kind": 6, // Variable
                                    "detail": "identifier"
                                }));
                            }
                        }
                    }
                }
            }
        }
        DocKind::TomlSpec(_) => {
            if is_in_template_filter_context(&line_prefix) {
                for (label, insert, detail) in [
                    ("raw", "raw", "Raw token/string text without emit rules"),
                    ("trim", "trim", "Trim leading and trailing whitespace"),
                    ("indent", "indent($1)", "Indent each non-empty line by N spaces"),
                    ("join", "join(\"$1\")", "Emit list items and join with separator"),
                    ("map", "map(\"$1\")", "Transform each list item with $item template"),
                    ("default", "default(\"$1\")", "Fallback string when empty"),
                    ("map_type", "map_type", "Resolve type AST node via [emit.types]"),
                    ("emit_op", "emit_op($1, $2)", "Expand operator via [emit.operators]"),
                    ("builtin", "builtin($1)", "Expand built-in call via [emit.builtins]"),
                    ("method", "method($1, $2)", "Expand method call via [emit.methods]"),
                    ("escape_str", "escape_str", "Escape string literal characters"),
                    ("escape_js_template", "escape_js_template", "Escape JS template literal"),
                ] {
                    items.push(json!({
                        "label": label,
                        "kind": 3,
                        "detail": detail,
                        "insertText": insert,
                        "insertTextFormat": 2
                    }));
                }
            } else if line_prefix.contains("when") && line_prefix.contains('"') {
                for (label, insert, detail) in [
                    ("exists", "exists($1)", "True if field exists and is non-empty"),
                    ("is_empty", "is_empty($1)", "True if field is missing, null, or empty"),
                    ("is_null", "is_null($1)", "True if field is missing or null"),
                    ("len", "len($1) == ", "Compare list/string length"),
                    ("kind", "kind($1) == \"$2\"", "Check AST node kind of field"),
                    ("scope.is_defined", "scope.is_defined($1)", "True if identifier is in current scope"),
                    ("in_context", "in_context(\"$1\")", "True if innermost context matches"),
                    ("has_builtin", "has_builtin($1)", "True if callee exists in [emit.builtins]"),
                    ("has_method", "has_method($1)", "True if name exists in [emit.methods]"),
                ] {
                    items.push(json!({
                        "label": label,
                        "kind": 3,
                        "detail": detail,
                        "insertText": insert,
                        "insertTextFormat": 2
                    }));
                }
            } else if is_in_toml_section(text, line0, "grammar.rules") {
                for (label, insert, detail) in [
                    ("sep", "sep($1, ',')", "Zero or more separated items"),
                    ("sep1", "sep1($1, ',')", "One or more separated items"),
                    ("sep_trailing", "sep_trailing($1, ',')", "Separated items allowing trailing sep"),
                    ("IDENT", "IDENT", "Identifier token"),
                    ("INT", "INT", "Integer token"),
                    ("FLOAT", "FLOAT", "Float token"),
                    ("STRING", "STRING", "String token"),
                    ("FSTRING", "FSTRING", "Interpolated string token"),
                    ("NEWLINE", "NEWLINE", "Significant newline token"),
                    ("INDENT", "INDENT", "Indentation increase token"),
                    ("DEDENT", "DEDENT", "Indentation decrease token"),
                    ("EOF", "EOF", "End of file token"),
                ] {
                    items.push(json!({
                        "label": label,
                        "kind": 14,
                        "detail": detail,
                        "insertText": insert,
                        "insertTextFormat": 2
                    }));
                }
                for rule in extract_toml_rule_names(text) {
                    items.push(json!({
                        "label": rule,
                        "kind": 3,
                        "detail": "grammar rule"
                    }));
                }
            } else {
                for (label, detail) in [
                    ("[meta]", "Spec metadata"),
                    ("[lexer]", "Lexer configuration"),
                    ("[[lexer.strings]]", "String literal definition"),
                    ("[[lexer.numbers]]", "Number token regex"),
                    ("[grammar]", "Grammar entry and rules"),
                    ("[grammar.rules]", "PEG grammar rules"),
                    ("[grammar.expressions]", "Pratt expression parser config"),
                    ("[[transforms]]", "AST rewrite transform"),
                    ("[emit]", "Code emitter configuration"),
                    ("[emit.types]", "Type mapping table"),
                    ("[emit.operators]", "Operator mapping table"),
                    ("[emit.builtins]", "Built-in function mappings"),
                    ("[emit.methods]", "Method call mappings"),
                    ("[[emit.rules.", "AST node emission rule"),
                    ("[toolchain]", "External format/compile/run commands"),
                ] {
                    items.push(json!({
                        "label": label,
                        "kind": 14,
                        "detail": detail
                    }));
                }
            }
        }
        DocKind::Unknown => {}
    }

    json!(items)
}

fn handle_hover(state: &ServerState, msg: &Value) -> Value {
    let Some(uri) = msg.pointer("/params/textDocument/uri").and_then(|v| v.as_str()) else {
        return Value::Null;
    };
    let Some(text) = state.docs.get(uri) else {
        return Value::Null;
    };
    let line0 = msg
        .pointer("/params/position/line")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    let char0 = msg
        .pointer("/params/position/character")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;

    let Some(word) = word_at_position(text, line0, char0) else {
        return Value::Null;
    };

    let markdown = match classify_document(uri, text) {
        DocKind::Source(spec) => {
            if let Some(target) = spec.emit.types.get(&word) {
                Some(format!("**type `{word}`** → `{target}`"))
            } else if let Some(tpl) = find_table_matches(&spec.emit.builtins, &word) {
                Some(format!("**builtin `{word}`**\n```text\n{tpl}\n```"))
            } else if let Some(tpl) = find_table_matches(&spec.emit.methods, &word) {
                Some(format!("**method `.{word}`**\n```text\n{tpl}\n```"))
            } else if spec.lexer.keywords.contains(&word) {
                Some(format!("**keyword `{word}`** ({})", spec.meta.name))
            } else {
                None
            }
        }
        DocKind::TomlSpec(_) => toml_hover_doc(&word).map(|d| d.to_string()),
        DocKind::Unknown => None,
    };

    match markdown {
        Some(md) => json!({
            "contents": {
                "kind": "markdown",
                "value": md
            }
        }),
        None => Value::Null,
    }
}

fn find_table_matches(table: &std::collections::BTreeMap<String, String>, name: &str) -> Option<String> {
    let mut entries: Vec<String> = Vec::new();
    for (k, v) in table {
        let base = k.split('/').next().unwrap_or(k);
        if base == name {
            entries.push(format!("{k} = {v}"));
        }
    }
    if entries.is_empty() {
        None
    } else {
        Some(entries.join("\n"))
    }
}

fn toml_hover_doc(word: &str) -> Option<&'static str> {
    match word {
        "block_style" => Some("`block_style`: `\"indent\"` | `\"braces\"` | `\"keywords\"` | `\"none\"`"),
        "transparent" => Some("`transparent = true`: unwraps single-capture/single-value sequence instead of wrapping in an AST node."),
        "scope_mode" => Some("`scope_mode`: `\"block\"` or `\"function\"`."),
        "prelude_file" => Some("`prelude_file`: path relative to the spec file whose contents become `{{ prelude }}`."),
        "file_template" => Some("`file_template`: outer output template using `{{ sections.<name> }}` and `{{ prelude }}`."),
        "extends" => Some("`extends`: relative path to a parent TOML spec whose tables are merged beneath this spec."),
        "map_type" => Some("Filter `| map_type`: recursively resolves a type AST node through `[emit.types]`."),
        "emit_op" => Some("Filter `| emit_op(lhs, rhs)`: expands a binary/unary operator through `[emit.operators]`."),
        "desugar_chain" => Some("Transform `desugar_chain`: converts chained comparisons (`a < b < c`) into nested `bin_node`s."),
        "strip_first_param" => Some("Transform `strip_first_param`: removes leading `self` parameter from methods."),
        "rewrite_ident_in_node" => Some("Transform `rewrite_ident_in_node`: rewrites matching `IDENT` tokens inside a node."),
        "rename_node" => Some("Transform `rename_node`: renames AST node kind from `from_kind` to `to_kind`."),
        _ => None,
    }
}

fn handle_code_action(state: &ServerState, msg: &Value) -> Value {
    let Some(uri) = msg.pointer("/params/textDocument/uri").and_then(|v| v.as_str()) else {
        return json!([]);
    };
    let Some(text) = state.docs.get(uri) else {
        return json!([]);
    };

    let Some((title, corrected)) = compute_full_fix(uri, text) else {
        return json!([]);
    };

    let edit = full_doc_text_edit(text, &corrected);
    json!([
        {
            "title": title,
            "kind": "quickfix",
            "isPreferred": true,
            "edit": {
                "changes": {
                    (uri): [edit]
                }
            }
        },
        {
            "title": "transrcpt: Auto-fix all issues in file",
            "kind": "source.fixAll",
            "edit": {
                "changes": {
                    (uri): [full_doc_text_edit(text, &corrected)]
                }
            }
        }
    ])
}

fn handle_formatting(state: &ServerState, msg: &Value) -> Value {
    let Some(uri) = msg.pointer("/params/textDocument/uri").and_then(|v| v.as_str()) else {
        return json!([]);
    };
    let Some(text) = state.docs.get(uri) else {
        return json!([]);
    };
    let Some((_, corrected)) = compute_full_fix(uri, text) else {
        return json!([]);
    };
    json!([full_doc_text_edit(text, &corrected)])
}

fn compute_full_fix(uri: &str, text: &str) -> Option<(String, String)> {
    match classify_document(uri, text) {
        DocKind::Source(spec) => {
            let report = correct_source(&spec, text);
            if report.fixes.is_empty() || report.corrected == text {
                return None;
            }
            let title = if report.fixes.len() == 1 {
                format!("transrcpt: {}", report.fixes[0].description)
            } else {
                format!("transrcpt: Fix {} issue(s)", report.fixes.len())
            };
            Some((title, report.corrected))
        }
        DocKind::TomlSpec(path) => {
            let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
            let spec = LangSpec::from_str_in_dir(text, base_dir).ok()?;
            let (fixed, applied) = fix_spec_text(text, &spec);
            if applied.is_empty() || fixed == text {
                return None;
            }
            let title = if applied.len() == 1 {
                format!("transrcpt: {}", applied[0])
            } else {
                format!("transrcpt: Fix {} spec issue(s)", applied.len())
            };
            Some((title, fixed))
        }
        DocKind::Unknown => None,
    }
}

fn full_doc_text_edit(old_text: &str, new_text: &str) -> Value {
    let mut end_line = 0usize;
    let mut end_char = 0usize;
    for ch in old_text.chars() {
        if ch == '\n' {
            end_line += 1;
            end_char = 0;
        } else {
            end_char += ch.len_utf16();
        }
    }
    json!({
        "range": {
            "start": { "line": 0, "character": 0 },
            "end":   { "line": end_line, "character": end_char }
        },
        "newText": new_text
    })
}

fn word_at_position(text: &str, line0: usize, char0: usize) -> Option<String> {
    let line = text.lines().nth(line0)?;
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let idx = char0.min(chars.len().saturating_sub(1));
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let probe = if is_word(chars[idx]) {
        idx
    } else if idx > 0 && is_word(chars[idx - 1]) {
        idx - 1
    } else {
        return None;
    };
    let mut start = probe;
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = probe + 1;
    while end < chars.len() && is_word(chars[end]) {
        end += 1;
    }
    Some(chars[start..end].iter().collect())
}

fn is_in_template_filter_context(line_prefix: &str) -> bool {
    if let Some(last_open) = line_prefix.rfind("{{") {
        let after = &line_prefix[last_open + 2..];
        return !after.contains("}}") && after.contains('|');
    }
    false
}

fn is_in_toml_section(text: &str, line0: usize, target_sec: &str) -> bool {
    let mut current = String::new();
    for (idx, line) in text.lines().enumerate() {
        if idx > line0 {
            break;
        }
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') && !t.starts_with("[[") {
            current = t[1..t.len() - 1].trim().to_string();
        }
    }
    current == target_sec
}

fn extract_toml_rule_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_rules = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_rules = t == "[grammar.rules]";
            continue;
        }
        if in_rules && !t.starts_with('#') {
            if let Some((k, _)) = t.split_once('=') {
                let name = k.trim().to_string();
                if !name.is_empty() {
                    out.push(name);
                }
            }
        }
    }
    out
}

fn extract_class_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(re) = Regex::new(r"(?m)^\s*(?:class|struct)\s+([A-Za-z_][A-Za-z0-9_]*)") {
        for cap in re.captures_iter(text) {
            out.push(cap[1].to_string());
        }
    }
    out
}

fn extract_doc_members(text: &str) -> Vec<(String, u64, &'static str)> {
    let mut out = Vec::new();
    if let Ok(re) = Regex::new(r"(?m)^\s*def\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(\s*self\b") {
        for cap in re.captures_iter(text) {
            let name = cap[1].to_string();
            if name != "__init__" {
                out.push((name, 2, "class method in document"));
            }
        }
    }
    if let Ok(re) = Regex::new(r"\bself\.([A-Za-z_][A-Za-z0-9_]*)") {
        for cap in re.captures_iter(text) {
            out.push((cap[1].to_string(), 5, "attribute in document"));
        }
    }
    out
}
