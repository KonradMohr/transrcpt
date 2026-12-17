use std::path::Path;
use std::process::Command;

use transcrpt::spec::LangSpec;
use transcrpt::toolchain::{compile_output, run_target, TempWorkdir};
use transcrpt::transpile_str;

fn run_with_transcrpt(spec_path: &str, src_path: &str) -> String {
    let spec = LangSpec::from_file(Path::new(spec_path)).unwrap();
    let source = std::fs::read_to_string(src_path).unwrap();
    let emitted = transpile_str(&spec, &source).unwrap();

    let work = TempWorkdir::new("transcrpt_e2e").unwrap();
    let out_file = work.dir.join(format!("output{}", spec.meta.target_ext));
    let bin_file = work.dir.join("program");
    std::fs::write(&out_file, &emitted).unwrap();

    compile_output(&spec.toolchain, &out_file, &bin_file).unwrap();
    let output = run_target(&spec.toolchain, &out_file, &bin_file).unwrap();
    String::from_utf8(output.stdout).unwrap()
}

fn run_with_python3(src_path: &str) -> String {
    let output = Command::new("python3")
        .arg(src_path)
        .output()
        .expect("python3 must be available");
    assert!(
        output.status.success(),
        "python3 failed on {src_path}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn e2e_py2rs_matches_python3_stdout() {
    for path in [
        "examples/hello.pyrs",
        "examples/algorithms.pyrs",
        "examples/classes.pyrs",
    ] {
        let py_out = run_with_python3(path);
        let rs_out = run_with_transcrpt("specs/py2rs.toml", path);
        assert_eq!(rs_out, py_out, "py2rs mismatch on {path}");
    }
}

#[test]
fn e2e_py2js_matches_python3_stdout() {
    for path in [
        "examples/hello.pyrs",
        "examples/algorithms.pyrs",
        "examples/classes.pyrs",
    ] {
        let py_out = run_with_python3(path);
        let js_out = run_with_transcrpt("specs/py2js.toml", path);
        assert_eq!(js_out, py_out, "py2js mismatch on {path}");
    }
}

#[test]
fn e2e_lisp2rs_compiles_and_runs() {
    let out = run_with_transcrpt("specs/lisp2rs.toml", "examples/math.lisp");
    assert_eq!(out, "fact(6) = 720 fib(10) = 55\ncheck: true\n");
}
