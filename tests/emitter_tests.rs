use std::path::Path;
use transrcpt::spec::LangSpec;
use transrcpt::transpile_str;

#[test]
fn emit_scope_tracks_first_assignment_vs_reassignment() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let src = "x: int = 1\nx = 2\ny = 3\ny = 4\n";
    let out = transpile_str(&spec, src).unwrap();
    assert!(out.contains("let mut x: i64 = (1i64).clone();"), "{out}");
    assert!(out.contains("\n    x = (2i64).clone();"), "{out}");
    assert!(out.contains("let mut y = (3i64).clone();"), "{out}");
    assert!(out.contains("\n    y = (4i64).clone();"), "{out}");
}

#[test]
fn emit_hoists_functions_to_declarations_and_maps_generic_types() {
    let spec = LangSpec::from_file(Path::new("specs/py2rs.toml")).unwrap();
    let src = "def collect(m: dict[str, list[int]]) -> Optional[int]:\n    return None\n";
    let out = transpile_str(&spec, src).unwrap();
    let decl_pos = out
        .find("fn collect(mut m: HashMap<String, Vec<i64>>) -> Option<i64>")
        .expect("expected mapped signature in declarations");
    let main_pos = out.find("fn main()").expect("expected fn main()");
    assert!(decl_pos < main_pos, "function must be hoisted before main");
}

#[test]
fn emit_supports_extends_override_to_js() {
    let spec = LangSpec::from_file(Path::new("specs/py2js.toml")).unwrap();
    let src = "def add(a: int, b: int) -> int:\n    return a + b\nprint(add(2, 3))\n";
    let out = transpile_str(&spec, src).unwrap();
    assert!(out.contains("function add(a, b)"), "{out}");
    assert!(out.contains("__py_print(add(2, 3));"), "{out}");
    assert!(!out.contains("fn main()"), "JS output must not contain Rust main");
}
