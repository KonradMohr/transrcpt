use std::path::Path;
use transcrpt::spec::{discover_specs, resolve_spec_path, starter_spec_template, LangSpec};
use transcrpt::toolchain::{compile_output, run_target, TempWorkdir};
use transcrpt::transpile_str;

#[test]
fn resolve_spec_by_short_name_and_path() {
    let by_name = resolve_spec_path("py2rs").expect("py2rs should resolve by short name");
    assert!(by_name.ends_with("py2rs.toml"));

    let by_path = resolve_spec_path("specs/lisp2rs.toml").expect("explicit path should resolve");
    assert_eq!(by_path, Path::new("specs/lisp2rs.toml"));
}

#[test]
fn discover_specs_finds_bundled_specs() {
    let specs = discover_specs();
    let names: Vec<&str> = specs.iter().map(|(n, _, _)| n.as_str()).collect();
    assert!(names.contains(&"py2rs"), "missing py2rs in {names:?}");
    assert!(names.contains(&"py2js"), "missing py2js in {names:?}");
    assert!(names.contains(&"lisp2rs"), "missing lisp2rs in {names:?}");
    for (name, _, res) in specs {
        assert!(res.is_ok(), "spec '{name}' failed validation: {:?}", res.err());
    }
}

#[test]
fn starter_spec_template_is_valid_and_runs() {
    let work = TempWorkdir::new("transcrpt_starter_test").unwrap();
    let spec_path = work.dir.join("demo.toml");
    std::fs::write(&spec_path, starter_spec_template("demo")).unwrap();

    let spec = LangSpec::from_file(&spec_path).expect("starter template must be valid");
    let src = "let x = 2 + 3 * 4\nprint(\"x =\", x)\n";
    let emitted = transpile_str(&spec, src).unwrap();

    let rs_path = work.dir.join("out.rs");
    let bin_path = work.dir.join("prog");
    std::fs::write(&rs_path, emitted).unwrap();
    compile_output(&spec.toolchain, &rs_path, &bin_path).unwrap();
    let out = run_target(&spec.toolchain, &rs_path, &bin_path).unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout, "\"x =\" 14\n");
}

#[test]
fn cli_docs_command_serves_embedded_topics_and_html() {
    let bin = env!("CARGO_BIN_EXE_transcrpt");

    let topics = std::process::Command::new(bin)
        .args(["docs", "topics"])
        .output()
        .unwrap();
    assert!(topics.status.success());
    let topics_out = String::from_utf8(topics.stdout).unwrap();
    assert!(topics_out.contains("overview"));
    assert!(topics_out.contains("readable"));
    assert!(topics_out.contains("spec"));
    assert!(topics_out.contains("guide"));

    let overview = std::process::Command::new(bin)
        .args(["docs", "--plain"])
        .output()
        .unwrap();
    assert!(overview.status.success());
    let overview_out = String::from_utf8(overview.stdout).unwrap();
    assert!(overview_out.contains("# transcrpt"));
    assert!(overview_out.contains("transcrpt docs"));

    let readable_doc = std::process::Command::new(bin)
        .args(["docs", "--plain", "readable"])
        .output()
        .unwrap();
    assert!(readable_doc.status.success());
    assert!(String::from_utf8(readable_doc.stdout)
        .unwrap()
        .contains("# Readable TOML Guide"));

    let spec_doc = std::process::Command::new(bin)
        .args(["docs", "--plain", "spec"])
        .output()
        .unwrap();
    assert!(spec_doc.status.success());
    assert!(String::from_utf8(spec_doc.stdout)
        .unwrap()
        .contains("# TOML Language Spec Reference"));

    let guide_doc = std::process::Command::new(bin)
        .args(["docs", "--plain", "guide"])
        .output()
        .unwrap();
    assert!(guide_doc.status.success());
    assert!(String::from_utf8(guide_doc.stdout)
        .unwrap()
        .contains("# Creating a Custom Language"));

    let out_html = std::env::temp_dir().join(format!(
        "transcrpt_docs_test_{}.html",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&out_html);
    let write_res = std::process::Command::new(bin)
        .args(["docs", "--write", out_html.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        write_res.status.success(),
        "docs --write failed: {}",
        String::from_utf8_lossy(&write_res.stderr)
    );
    let html = std::fs::read_to_string(&out_html).unwrap();
    assert!(html.contains("<title>transcrpt Documentation</title>"));
    assert!(html.contains("Readable TOML Guide"));
    assert!(html.contains("id=\"search\""));
    let _ = std::fs::remove_file(&out_html);

    let bad = std::process::Command::new(bin)
        .args(["docs", "--plain", "nonexistent"])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8(bad.stderr)
        .unwrap()
        .contains("Unknown docs topic"));
}

#[test]
fn cli_emit_no_prelude_and_spec_inspect_and_edit_visual() {
    let bin = env!("CARGO_BIN_EXE_transcrpt");

    let emit_clean = std::process::Command::new(bin)
        .args(["emit", "--no-prelude", "py2rs_simple", "examples/hello.pyrs"])
        .output()
        .unwrap();
    assert!(emit_clean.status.success());
    let code = String::from_utf8(emit_clean.stdout).unwrap();
    assert!(code.contains("fn main()"));
    assert!(!code.contains("pub trait PyDisplay"));

    let inspect = std::process::Command::new(bin)
        .args(["spec", "inspect", "py2rs_simple"])
        .output()
        .unwrap();
    assert!(inspect.status.success());
    let inspected: serde_json::Value = serde_json::from_slice(&inspect.stdout).unwrap();
    assert_eq!(inspected["is_sugar"], true);
    assert!(!inspected["syntax"].as_array().unwrap().is_empty());
    assert!(!inspected["types"].as_array().unwrap().is_empty());
    assert!(!inspected["operators"].as_array().unwrap().is_empty());
}
