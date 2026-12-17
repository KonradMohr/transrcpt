use std::path::Path;
use std::process::Command;

use serde_json::Value;
use transcrpt::toolchain::TempWorkdir;

fn run_cli_isolated(cfg_dir: &Path, data_dir: &Path, args: &[&str]) -> std::process::Output {
    let bin = env!("CARGO_BIN_EXE_transcrpt");
    Command::new(bin)
        .args(args)
        .env("XDG_CONFIG_HOME", cfg_dir)
        .env("XDG_DATA_HOME", data_dir)
        .output()
        .unwrap()
}

#[test]
fn spec_manager_new_extends_clone_use_info_list_remove() {
    let work = TempWorkdir::new("transcrpt_spec_mgr").unwrap();
    let cfg_dir = work.dir.join("config");
    let data_dir = work.dir.join("data");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    std::fs::create_dir_all(&data_dir).unwrap();

    // 1. Create a brand new standalone spec
    let out = run_cli_isolated(
        &cfg_dir,
        &data_dir,
        &["spec", "new", "tiny", "--source-ext", ".tiny", "--target-ext", ".rs"],
    );
    assert!(
        out.status.success(),
        "spec new failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let user_tiny = cfg_dir.join("transcrpt/specs/tiny.toml");
    assert!(user_tiny.is_file());

    // 2. Create a child spec extending a bundled spec (`py2rs`) across directories!
    let out = run_cli_isolated(
        &cfg_dir,
        &data_dir,
        &["spec", "new", "my_py", "--extends", "py2rs"],
    );
    assert!(
        out.status.success(),
        "spec new --extends failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let check_child = run_cli_isolated(&cfg_dir, &data_dir, &["check", "my_py"]);
    assert!(
        check_child.status.success(),
        "check my_py failed: {}",
        String::from_utf8_lossy(&check_child.stderr)
    );

    // 3. Clone an existing spec
    let out = run_cli_isolated(
        &cfg_dir,
        &data_dir,
        &["spec", "clone", "lisp2rs", "my_lisp"],
    );
    assert!(
        out.status.success(),
        "spec clone failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(cfg_dir.join("transcrpt/specs/my_lisp.toml").is_file());

    // 4. `spec add` with a relative prelude_file
    let external_dir = work.dir.join("external");
    let external_prelude_dir = external_dir.join("preludes");
    std::fs::create_dir_all(&external_prelude_dir).unwrap();
    std::fs::write(external_prelude_dir.join("helper.rs"), "fn helper() -> i64 { 42 }\n").unwrap();
    let external_toml = external_dir.join("extlang.toml");
    std::fs::write(
        &external_toml,
        r#"[meta]
name = "extlang"
version = "0.1.0"
source_ext = ".ext"
target_ext = ".rs"
[lexer]
keywords = ["go"]
[grammar]
entry = "program"
[grammar.rules]
program = "'go' EOF"
[emit]
sections = ["main"]
default_section = "main"
prelude_file = "preludes/helper.rs"
file_template = "{{ prelude }}\nfn main() { println!(\"{}\", helper()); }\n"
[[emit.rules.program]]
template = ""
[toolchain]
compile = ["rustc", "--edition", "2021", "{out}", "-o", "{bin}"]
run = ["{bin}"]
"#,
    )
    .unwrap();
    let out = run_cli_isolated(
        &cfg_dir,
        &data_dir,
        &["spec", "add", external_toml.to_str().unwrap()],
    );
    assert!(
        out.status.success(),
        "spec add failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(cfg_dir.join("transcrpt/specs/extlang.toml").is_file());
    assert!(cfg_dir
        .join("transcrpt/specs/preludes/helper.rs")
        .is_file());

    // 5. `spec use` + `spec default` + `transcrpt run <source>` auto-spec selection
    let out = run_cli_isolated(&cfg_dir, &data_dir, &["spec", "use", "py2js"]);
    assert!(
        out.status.success(),
        "spec use failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let def_out = run_cli_isolated(&cfg_dir, &data_dir, &["spec", "default"]);
    let def_str = String::from_utf8(def_out.stdout).unwrap();
    assert!(def_str.contains(".pyrs -> py2js"), "got: {def_str}");

    let run_auto = run_cli_isolated(&cfg_dir, &data_dir, &["run", "examples/hello.pyrs"]);
    assert!(
        run_auto.status.success(),
        "auto-spec run failed: {}",
        String::from_utf8_lossy(&run_auto.stderr)
    );
    let run_stdout = String::from_utf8(run_auto.stdout).unwrap();
    assert!(run_stdout.contains("Hello, Rust! (x3)"));

    // 6. `spec list --json`, `spec info`, `spec path`
    let list_json = run_cli_isolated(&cfg_dir, &data_dir, &["spec", "list", "--json"]);
    assert!(list_json.status.success());
    let parsed: Vec<Value> = serde_json::from_slice(&list_json.stdout).unwrap();
    let py2js_entry = parsed.iter().find(|v| v["name"] == "py2js").unwrap();
    assert_eq!(py2js_entry["is_default"], true);
    assert!(parsed.iter().any(|v| v["name"] == "extlang" && v["origin"] == "user"));

    let info_out = run_cli_isolated(&cfg_dir, &data_dir, &["spec", "info", "tiny"]);
    assert!(info_out.status.success());
    let info_str = String::from_utf8(info_out.stdout).unwrap();
    assert!(info_str.contains("Origin:      user"));
    assert!(info_str.contains("Lint:        0 error(s)"));

    let path_out = run_cli_isolated(&cfg_dir, &data_dir, &["spec", "path", "tiny"]);
    assert!(path_out.status.success());
    assert!(String::from_utf8(path_out.stdout)
        .unwrap()
        .trim()
        .ends_with("tiny.toml"));

    // 7. `spec default --clear` & `spec remove`
    let clr = run_cli_isolated(&cfg_dir, &data_dir, &["spec", "default", "--clear", "pyrs"]);
    assert!(clr.status.success());

    let rm_user = run_cli_isolated(&cfg_dir, &data_dir, &["spec", "remove", "tiny"]);
    assert!(rm_user.status.success());
    assert!(!user_tiny.exists());

    // Bundled/local spec removal should be refused politely
    let rm_bundled = run_cli_isolated(&cfg_dir, &data_dir, &["spec", "remove", "py2rs"]);
    assert!(!rm_bundled.status.success());
}
