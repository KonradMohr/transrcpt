use std::path::Path;
use std::process::Command;

use transcrpt::corrector::spec_lint::lint_spec;
use transcrpt::corrector::Severity;
use transcrpt::spec::LangSpec;
use transcrpt::toolchain::{run_source, TempWorkdir};
use transcrpt::transpile_str;

#[test]
fn logic2v_spec_lints_cleanly_and_passes_embedded_tests() {
    let spec = LangSpec::from_file(Path::new("specs/logic2v.toml")).unwrap();
    let issues = lint_spec(&spec);
    let errs_or_warns: Vec<_> = issues
        .iter()
        .filter(|i| matches!(i.severity, Severity::Error | Severity::Warning))
        .collect();
    assert!(
        errs_or_warns.is_empty(),
        "logic2v lint issues: {errs_or_warns:#?}"
    );

    let bin = env!("CARGO_BIN_EXE_transcrpt");
    let out = Command::new(bin).args(["test", "logic2v"]).output().unwrap();
    assert!(
        out.status.success(),
        "transcrpt test logic2v failed:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("[PASS] half_adder_truth_table"));
    assert!(stdout.contains("[PASS] alu_and_counter"));
    assert!(stdout.contains("[PASS] traffic_fsm"));
}

#[test]
fn logic_demo_simulates_end_to_end_with_iverilog() {
    let spec = LangSpec::from_file(Path::new("specs/logic2v.toml")).unwrap();
    let demo_path = Path::new("examples/logic_demo.lv");
    let source = std::fs::read_to_string(demo_path).unwrap();
    let emitted = transpile_str(&spec, &source).unwrap();

    let output = run_source(&spec, &source, demo_path, &emitted).unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("LOGIC_DEMO_OK add_cout=1 alu_res=0x0c cnt=3"),
        "unexpected simulation stdout:\n{stdout}"
    );
}

#[test]
fn logic2v_rtl_lints_with_verilator_and_synthesizes_with_yosys() {
    let spec = LangSpec::from_file(Path::new("specs/logic2v.toml")).unwrap();
    let rtl_src = r#"
bundle Frame:
    valid
    payload: bits(8)

circuit PriorityEnc(req: bits(4)) -> (code: bits(2), any_req):
    table req -> code:
        4'b1??? -> 3
        4'b01?? -> 2
        4'b001? -> 1
        4'b0001 -> 0
        default -> 0
    any_req = ANY(req)

circuit ResetModes[W = 4](clk, rst, rst_n, oe, din: bits(W)) -> (q_sync: bits(W), q_low: bits(W), inout io_bus: bits(W), par):
    const ZERO_VAL = 0
    memory lut_mem: bits(W)[4]
    wire all_ones = ALL(din)
    wire masked = NAND(din[1], all_ones)

    reg q_sync: bits(W) on clk, sync_reset rst = ZERO_VAL <- din + 1
    reg q_low: bits(W) on neg clk, reset_low rst_n = 0 <- REPEAT(2, din[1:0])

    fn mix(v: bits(W)) -> bit:
        return PARITY(v)

    par = mix(din) XOR masked
    io_bus = oe ? din : lut_mem[0]

fsm LinkFsm(clk, rst, rx_valid) -> (active):
    states: IDLE, ACTIVE
    reset -> IDLE
    IDLE   -> ACTIVE when rx_valid
    ACTIVE -> IDLE   when NOT rx_valid
    output:
        active = state == ACTIVE
"#;

    let emitted = transpile_str(&spec, rtl_src).unwrap();
    let work = TempWorkdir::new("transcrpt_hdl_verify").unwrap();
    let sv_path = work.dir.join("rtl_check.sv");
    std::fs::write(&sv_path, &emitted).unwrap();

    if Command::new("verilator").arg("--version").output().is_ok() {
        let v_out = Command::new("verilator")
            .args([
                "--lint-only",
                "-Wall",
                "-Wno-DECLFILENAME",
                "-Wno-UNUSED",
                "-Wno-UNDRIVEN",
                "-Wno-WIDTHEXPAND",
                "-Wno-WIDTHTRUNC",
                "--top-module",
                "ResetModes",
                sv_path.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            v_out.status.success(),
            "verilator --lint-only failed:\n{}\nSV:\n{}",
            String::from_utf8_lossy(&v_out.stderr),
            emitted
        );
    }

    if Command::new("yosys").arg("-V").output().is_ok() {
        let script = format!(
            "read_verilog -sv {}; proc; opt; check",
            sv_path.display()
        );
        let y_out = Command::new("yosys")
            .args(["-q", "-p", &script])
            .output()
            .unwrap();
        assert!(
            y_out.status.success(),
            "yosys synthesis check failed:\n{}\n{}\nSV:\n{}",
            String::from_utf8_lossy(&y_out.stdout),
            String::from_utf8_lossy(&y_out.stderr),
            emitted
        );
    }
}
