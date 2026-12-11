use std::io::{BufRead, BufReader, Read, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

fn send_msg(stdin: &mut ChildStdin, msg: &Value) {
    let body = serde_json::to_vec(msg).unwrap();
    write!(stdin, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
    stdin.write_all(&body).unwrap();
    stdin.flush().unwrap();
}

fn read_msg(reader: &mut BufReader<ChildStdout>) -> Value {
    let mut len: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        assert!(n > 0, "unexpected EOF from LSP server");
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                len = Some(v.trim().parse().unwrap());
            }
        }
    }
    let size = len.expect("missing Content-Length header");
    let mut buf = vec![0u8; size];
    reader.read_exact(&mut buf).unwrap();
    serde_json::from_slice(&buf).unwrap()
}

fn read_response_for_id(reader: &mut BufReader<ChildStdout>, target_id: i64) -> Value {
    loop {
        let msg = read_msg(reader);
        if msg.get("id").and_then(|v| v.as_i64()) == Some(target_id) {
            return msg;
        }
    }
}

fn read_diagnostics_for_uri(reader: &mut BufReader<ChildStdout>, uri: &str) -> Value {
    loop {
        let msg = read_msg(reader);
        if msg.get("method").and_then(|v| v.as_str()) == Some("textDocument/publishDiagnostics")
            && msg.pointer("/params/uri").and_then(|v| v.as_str()) == Some(uri)
        {
            return msg;
        }
    }
}

#[test]
fn lsp_supports_pyrs_completion_hover_diagnostics_and_autofix() {
    let bin = env!("CARGO_BIN_EXE_transrcpt");
    let mut child = Command::new(bin)
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    // 1. Initialize
    send_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "processId": null, "rootUri": null, "capabilities": {} }
        }),
    );
    let init_resp = read_response_for_id(&mut reader, 1);
    assert!(init_resp.pointer("/result/capabilities/completionProvider").is_some());
    assert_eq!(
        init_resp.pointer("/result/capabilities/hoverProvider"),
        Some(&json!(true))
    );
    send_msg(
        &mut stdin,
        &json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
    );

    // 2. didOpen broken .pyrs -> publishDiagnostics
    let pyrs_uri = "file:///tmp/test_lsp_demo.pyrs";
    let broken_pyrs = "dfe add(a: int, b: int) -> int\nreturn a + b\nnums: list[int] = [1, 2]\nnums.";
    send_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": pyrs_uri,
                    "languageId": "pyrs",
                    "version": 1,
                    "text": broken_pyrs
                }
            }
        }),
    );
    let diag_msg = read_diagnostics_for_uri(&mut reader, pyrs_uri);
    let diags = diag_msg.pointer("/params/diagnostics").unwrap().as_array().unwrap();
    assert!(!diags.is_empty(), "expected diagnostics for broken pyrs");

    // 3. Dot completion at `nums.` (line 3, col 5)
    send_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": pyrs_uri },
                "position": { "line": 3, "character": 5 }
            }
        }),
    );
    let comp_resp = read_response_for_id(&mut reader, 2);
    let comp_items = comp_resp["result"].as_array().unwrap();
    assert!(
        comp_items.iter().any(|it| it["label"] == "append"),
        "expected 'append' method completion: {comp_items:?}"
    );

    // 4. Hover on `list` (line 2, col 7)
    send_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": pyrs_uri },
                "position": { "line": 2, "character": 7 }
            }
        }),
    );
    let hover_resp = read_response_for_id(&mut reader, 3);
    let hover_val = hover_resp
        .pointer("/result/contents/value")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    assert!(hover_val.contains("Vec<"), "expected Vec<...> hover, got: {hover_val}");

    // 5. Fixable .pyrs -> codeAction + formatting
    let fixable_uri = "file:///tmp/test_lsp_fixable.pyrs";
    let fixable_src = "dfe add(a: int, b: int) -> int\nreturn a + b\n";
    send_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": fixable_uri,
                    "languageId": "pyrs",
                    "version": 1,
                    "text": fixable_src
                }
            }
        }),
    );
    let _ = read_diagnostics_for_uri(&mut reader, fixable_uri);

    send_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/codeAction",
            "params": {
                "textDocument": { "uri": fixable_uri },
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 1 } },
                "context": { "diagnostics": [] }
            }
        }),
    );
    let ca_resp = read_response_for_id(&mut reader, 4);
    let actions = ca_resp["result"].as_array().unwrap();
    assert!(!actions.is_empty(), "expected quickfix code actions");
    let new_text = actions[0]["edit"]["changes"][fixable_uri][0]["newText"]
        .as_str()
        .unwrap();
    assert!(new_text.contains("def add(a: int, b: int) -> int:"));
    assert!(new_text.contains("    return a + b"));

    send_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/formatting",
            "params": {
                "textDocument": { "uri": fixable_uri },
                "options": { "tabSize": 4, "insertSpaces": true }
            }
        }),
    );
    let fmt_resp = read_response_for_id(&mut reader, 5);
    let fmt_text = fmt_resp["result"][0]["newText"].as_str().unwrap();
    assert_eq!(fmt_text, new_text);

    // 6. TOML spec completion & quick-fix
    let spec_uri = "file:///tmp/test_lsp_spec.toml";
    let spec_text = r#"[meta]
name = "demo"
version = "0.1.0"
source_ext = ".dm"
target_ext = ".rs"
[lexer]
symbols = ["("]
[grammar]
entry = "program"
[grammar.rules]
program = "stmts:stmt* EOF"
stmt = "'(' ')'"
[emit]
sections = ["main"]
default_section = "main"
file_template = "{{ sections.main | indnt(4) }}"
[[emit.rules.program]]
template = "{{ stmts | "
"#;
    send_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": spec_uri,
                    "languageId": "toml",
                    "version": 1,
                    "text": spec_text
                }
            }
        }),
    );
    let spec_diags = read_diagnostics_for_uri(&mut reader, spec_uri);
    assert!(!spec_diags["params"]["diagnostics"].as_array().unwrap().is_empty());

    send_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": spec_uri },
                "position": { "line": 17, "character": 22 }
            }
        }),
    );
    let spec_comp = read_response_for_id(&mut reader, 6);
    assert!(
        spec_comp["result"]
            .as_array()
            .unwrap()
            .iter()
            .any(|it| it["label"] == "indent"),
        "expected 'indent' filter completion"
    );

    // Close the placeholder via didChange and request codeAction for missing symbol / filter typo / missing emit rule
    let spec_text_closed = spec_text.replace("template = \"{{ stmts | \"", "template = \"{{ stmts }}\"");
    send_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": spec_uri, "version": 2 },
                "contentChanges": [{ "text": spec_text_closed }]
            }
        }),
    );
    let _ = read_diagnostics_for_uri(&mut reader, spec_uri);

    send_msg(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "textDocument/codeAction",
            "params": {
                "textDocument": { "uri": spec_uri },
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 1 } },
                "context": { "diagnostics": [] }
            }
        }),
    );
    let spec_ca = read_response_for_id(&mut reader, 7);
    let fixed_spec_text = spec_ca["result"][0]["edit"]["changes"][spec_uri][0]["newText"]
        .as_str()
        .unwrap();
    assert!(fixed_spec_text.contains("| indent(4)"));
    assert!(fixed_spec_text.contains("[[emit.rules.stmt]]"));

    // Clean shutdown
    send_msg(
        &mut stdin,
        &json!({ "jsonrpc": "2.0", "id": 99, "method": "shutdown", "params": null }),
    );
    let _ = read_response_for_id(&mut reader, 99);
    send_msg(
        &mut stdin,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    let status = child.wait().unwrap();
    assert!(status.success());
}
