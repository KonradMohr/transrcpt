use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use transrcpt::corrector::source_fix::correct_source;
use transrcpt::corrector::spec_lint::{fix_spec_text, lint_spec};
use transrcpt::corrector::Severity;
use transrcpt::diagnostic::{format_diagnostic, TranspileError};
use transrcpt::spec::{
    discover_specs, resolve_spec_path, starter_spec_template, user_specs_dir, LangSpec,
};
use transrcpt::toolchain::{compile_output, format_output, run_target, TempWorkdir};
use transrcpt::{lex_source, parse_source, transpile_str};

const DOC_OVERVIEW: &str = include_str!("../README.md");
const DOC_SPEC: &str = include_str!("../docs/toml-spec-reference.md");
const DOC_GUIDE: &str = include_str!("../docs/creating-a-language.md");
const DOC_EDITOR: &str = include_str!("../docs/editor-integration.md");

fn print_usage() {
    eprintln!(
        "transrcpt - General-purpose TOML-configured transpiler\n\n\
         USAGE:\n\
           transrcpt run    <spec> <source>             Transpile, compile (if needed), and run\n\
           transrcpt build  <spec> <source> [-o <bin>]  Transpile and compile to a binary/file\n\
           transrcpt emit   <spec> <source> [-o <out>]  Emit target source code\n\
           transrcpt ast    <spec> <source>             Print parsed & transformed AST\n\
           transrcpt tokens <spec> <source>             Print lexer token stream\n\
           transrcpt check  <spec>                      Validate a TOML language spec\n\
           transrcpt lint   <spec> [source]             Lint a TOML spec or check source with repair hints\n\
           transrcpt fix    <spec> [source] [--dry-run|-o <out>]  Auto-fix a TOML spec or source file\n\
           transrcpt lsp                                Start built-in LSP server over stdio\n\
           transrcpt specs                              List discoverable language specs\n\
           transrcpt init   <name> [-o <path>|--global] Create a starter TOML language spec\n\
           transrcpt docs   [topic]                     Show built-in documentation (overview|spec|guide|editor|all|topics)\n\
           transrcpt --version                          Show version\n\n\
         SPECS:\n\
           <spec> can be a file path (e.g. ./my.toml) or a spec short name (e.g. py2rs, py2js, lisp2rs).\n\
           Short names search: $TRANSRCPT_SPECS, ./specs, ~/.config/transrcpt/specs, ~/.local/share/transrcpt/specs."
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print_usage();
        return if args.is_empty() {
            ExitCode::from(2)
        } else {
            ExitCode::SUCCESS
        };
    }
    if args[0] == "-V" || args[0] == "--version" {
        println!("transrcpt {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    match run_cli(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err((err, src_info)) => {
            if let Some((name, content)) = src_info {
                eprintln!("{}", format_diagnostic(&err, &name, &content));
            } else {
                eprintln!("{err}");
            }
            ExitCode::from(1)
        }
    }
}

fn load_spec(spec_arg: &str) -> Result<LangSpec, (TranspileError, Option<(String, String)>)> {
    let path = resolve_spec_path(spec_arg).map_err(|e| (e, None))?;
    LangSpec::from_file(&path).map_err(|e| (e, None))
}

fn run_cli(args: &[String]) -> Result<(), (TranspileError, Option<(String, String)>)> {
    let cmd = args[0].as_str();
    match cmd {
        "docs" | "doc" => {
            if args.len() > 2 {
                return Err((
                    TranspileError::Spec(
                        "Usage: transrcpt docs [overview|spec|guide|editor|all|topics]".to_string(),
                    ),
                    None,
                ));
            }
            let topic = args.get(1).map(|s| s.as_str()).unwrap_or("overview");
            let text = match topic {
                "overview" | "readme" => format!(
                    "{DOC_OVERVIEW}\n---\nMore topics: `transrcpt docs spec` | `transrcpt docs guide` | `transrcpt docs editor` | `transrcpt docs all` | `transrcpt docs topics`\n"
                ),
                "spec" | "reference" | "toml" => DOC_SPEC.to_string(),
                "guide" | "tutorial" | "create" => DOC_GUIDE.to_string(),
                "editor" | "lsp" | "vscode" => DOC_EDITOR.to_string(),
                "all" => format!(
                    "{DOC_OVERVIEW}\n---\n\n{DOC_SPEC}\n---\n\n{DOC_GUIDE}\n---\n\n{DOC_EDITOR}"
                ),
                "topics" | "list" => [
                    "Available documentation topics:",
                    "  overview  Project overview, installation, and CLI reference (default)",
                    "  spec      Complete TOML spec schema ([lexer], [grammar], [[transforms]], [emit], [toolchain])",
                    "  guide     Step-by-step tutorial for creating a custom language",
                    "  editor    Built-in LSP server and VS Code / VSCodium extension setup",
                    "  all       Print all documentation sections combined",
                    "",
                    "Usage: transrcpt docs <topic>",
                    "",
                ]
                .join("\n"),
                other => {
                    return Err((
                        TranspileError::Spec(format!(
                            "Unknown docs topic '{other}'. Valid topics: overview, spec, guide, editor, all, topics"
                        )),
                        None,
                    ));
                }
            };
            let _ = std::io::stdout().write_all(text.as_bytes());
            Ok(())
        }
        "lsp" => {
            transrcpt::lsp::run_stdio_lsp().map_err(|e| (e, None))
        }
        "specs" | "list" => {
            let specs = discover_specs();
            if specs.is_empty() {
                println!("No specs found.");
            } else {
                println!("{:<14} {:<16} {}", "NAME", "TARGET", "DESCRIPTION");
                println!("{}", "-".repeat(72));
                for (stem, path, res) in &specs {
                    match res {
                        Ok(spec) => {
                            let ext_pair = format!(
                                "{} -> {}",
                                if spec.meta.source_ext.is_empty() {
                                    "?"
                                } else {
                                    &spec.meta.source_ext
                                },
                                if spec.meta.target_ext.is_empty() {
                                    "?"
                                } else {
                                    &spec.meta.target_ext
                                }
                            );
                            println!("{:<14} {:<16} {}", stem, ext_pair, spec.meta.description);
                            println!("               {}", path.display());
                        }
                        Err(err) => {
                            println!("{:<14} {:<16} [invalid: {}]", stem, "-", err);
                            println!("               {}", path.display());
                        }
                    }
                }
            }
            if let Some(dir) = user_specs_dir() {
                println!("\nAdd custom specs to: {}", dir.display());
            }
            Ok(())
        }
        "init" => {
            let (name, target_path) = parse_init_args(&args[1..])?;
            if target_path.exists() {
                return Err((
                    TranspileError::Io(format!(
                        "Refusing to overwrite existing file '{}'",
                        target_path.display()
                    )),
                    None,
                ));
            }
            if let Some(parent) = target_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)
                    .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
            }
            std::fs::write(&target_path, starter_spec_template(&name))
                .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
            println!("Created starter spec at {}", target_path.display());
            println!("Validate it with: transrcpt check {}", target_path.display());
            Ok(())
        }
        "check" => {
            if args.len() != 2 {
                return Err((
                    TranspileError::Spec("Usage: transrcpt check <spec>".to_string()),
                    None,
                ));
            }
            let spec = load_spec(&args[1])?;
            println!(
                "Spec '{}' ({}) is valid: {} lexer keywords, {} grammar rules, {} emit rule groups",
                spec.meta.name,
                spec.meta.version,
                spec.lexer.keywords.len(),
                spec.grammar.rules.len(),
                spec.emit.rules.len()
            );
            Ok(())
        }
        "tokens" | "ast" => {
            if args.len() != 3 {
                return Err((
                    TranspileError::Spec(format!("Usage: transrcpt {cmd} <spec> <source>")),
                    None,
                ));
            }
            let spec = load_spec(&args[1])?;
            let src_path = Path::new(&args[2]);
            let source = std::fs::read_to_string(src_path)
                .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
            let info = Some((args[2].clone(), source.clone()));
            if cmd == "tokens" {
                let tokens = lex_source(&spec, &source).map_err(|e| (e, info.clone()))?;
                for tok in tokens {
                    println!(
                        "{:10} {:20?} @{}:{}",
                        tok.kind, tok.text, tok.span.line, tok.span.col
                    );
                }
            } else {
                let ast = parse_source(&spec, &source).map_err(|e| (e, info.clone()))?;
                println!("{}", ast.pretty_print());
            }
            Ok(())
        }
        "emit" => {
            let (spec_arg, src_arg, out_arg) = parse_io_args(&args[1..], "emit")?;
            let spec = load_spec(&spec_arg)?;
            let source = std::fs::read_to_string(&src_arg)
                .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
            let info = Some((src_arg.clone(), source.clone()));
            let emitted = transpile_str(&spec, &source).map_err(|e| (e, info))?;
            if let Some(out_path) = out_arg {
                std::fs::write(&out_path, &emitted)
                    .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
            } else {
                print!("{emitted}");
            }
            Ok(())
        }
        "build" => {
            let (spec_arg, src_arg, out_arg) = parse_io_args(&args[1..], "build")?;
            let spec = load_spec(&spec_arg)?;
            let source = std::fs::read_to_string(&src_arg)
                .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
            let info = Some((src_arg.clone(), source.clone()));
            let emitted = transpile_str(&spec, &source).map_err(|e| (e, info))?;

            let work = TempWorkdir::new("transrcpt_build").map_err(|e| (e, None))?;
            let ext = if spec.meta.target_ext.is_empty() {
                ".out"
            } else {
                &spec.meta.target_ext
            };
            let out_file = work.dir.join(format!("output{ext}"));
            std::fs::write(&out_file, &emitted)
                .map_err(|e| (TranspileError::Io(e.to_string()), None))?;

            let bin_path = out_arg
                .map(PathBuf::from)
                .unwrap_or_else(|| Path::new(&src_arg).with_extension("bin"));

            format_output(&spec.toolchain, &out_file, &bin_path).map_err(|e| (e, None))?;
            compile_output(&spec.toolchain, &out_file, &bin_path).map_err(|e| (e, None))?;
            if spec.toolchain.compile.as_ref().is_none_or(|c| c.is_empty()) {
                std::fs::copy(&out_file, &bin_path)
                    .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
            }
            println!("Built {}", bin_path.display());
            Ok(())
        }
        "run" => {
            if args.len() != 3 {
                return Err((
                    TranspileError::Spec("Usage: transrcpt run <spec> <source>".to_string()),
                    None,
                ));
            }
            let spec = load_spec(&args[1])?;
            let source = std::fs::read_to_string(&args[2])
                .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
            let info = Some((args[2].clone(), source.clone()));
            let emitted = transpile_str(&spec, &source).map_err(|e| (e, info))?;

            let work = TempWorkdir::new("transrcpt_run").map_err(|e| (e, None))?;
            let ext = if spec.meta.target_ext.is_empty() {
                ".out"
            } else {
                &spec.meta.target_ext
            };
            let out_file = work.dir.join(format!("output{ext}"));
            let bin_file = work.dir.join("program");
            std::fs::write(&out_file, &emitted)
                .map_err(|e| (TranspileError::Io(e.to_string()), None))?;

            format_output(&spec.toolchain, &out_file, &bin_file).map_err(|e| (e, None))?;
            compile_output(&spec.toolchain, &out_file, &bin_file).map_err(|e| (e, None))?;
            let output = run_target(&spec.toolchain, &out_file, &bin_file).map_err(|e| (e, None))?;
            std::io::stdout().write_all(&output.stdout).ok();
            std::io::stderr().write_all(&output.stderr).ok();
            Ok(())
        }
        "lint" => {
            if args.len() == 2 {
                let spec_path = resolve_spec_path(&args[1]).map_err(|e| (e, None))?;
                let spec = LangSpec::from_file(&spec_path).map_err(|e| (e, None))?;
                let issues = lint_spec(&spec);
                let mut err_count = 0usize;
                let mut warn_count = 0usize;
                for issue in &issues {
                    let sev = match issue.severity {
                        Severity::Error => {
                            err_count += 1;
                            "error"
                        }
                        Severity::Warning => {
                            warn_count += 1;
                            "warning"
                        }
                    };
                    println!("{sev}[{}]: {}", issue.code, issue.message);
                    if let Some(sug) = &issue.suggestion {
                        println!("  = help: {sug}");
                    }
                    if issue.fix.is_some() {
                        println!("  = note: auto-fixable with `transrcpt fix {}`", args[1]);
                    }
                }
                if issues.is_empty() {
                    println!("OK: '{}' passed lint with 0 issues.", spec.meta.name);
                } else {
                    println!(
                        "\nSummary: {err_count} error(s), {warn_count} warning(s) in '{}'.",
                        spec_path.display()
                    );
                }
                if err_count > 0 {
                    return Err((
                        TranspileError::Spec(format!("Lint failed with {err_count} error(s)")),
                        None,
                    ));
                }
                Ok(())
            } else if args.len() == 3 {
                let spec = load_spec(&args[1])?;
                let source = std::fs::read_to_string(&args[2])
                    .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
                let report = correct_source(&spec, &source);
                if report.fixes.is_empty() && report.remaining_error.is_none() {
                    println!("OK: '{}' has no syntax issues.", args[2]);
                    return Ok(());
                }
                for fix in &report.fixes {
                    println!(
                        "suggestion @{}:{}: {}",
                        fix.line, fix.col, fix.description
                    );
                }
                if let Some(err) = report.remaining_error {
                    eprintln!(
                        "{}",
                        format_diagnostic(&err, &args[2], &report.corrected)
                    );
                }
                Err((
                    TranspileError::Spec(format!(
                        "Found issues in '{}' (run `transrcpt fix {} {}` to apply {} fix(es))",
                        args[2],
                        args[1],
                        args[2],
                        report.fixes.len()
                    )),
                    None,
                ))
            } else {
                Err((
                    TranspileError::Spec("Usage: transrcpt lint <spec> [source]".to_string()),
                    None,
                ))
            }
        }
        "fix" => {
            let (pos_args, dry_run, out_path) = parse_fix_args(&args[1..])?;
            if pos_args.len() == 1 {
                let spec_path = resolve_spec_path(&pos_args[0]).map_err(|e| (e, None))?;
                let raw_toml = std::fs::read_to_string(&spec_path)
                    .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
                let spec = LangSpec::from_file(&spec_path).map_err(|e| (e, None))?;
                let (fixed, applied) = fix_spec_text(&raw_toml, &spec);
                if applied.is_empty() {
                    println!("No auto-fixes needed for '{}'.", spec_path.display());
                    return Ok(());
                }
                for desc in &applied {
                    println!("  fix: {desc}");
                }
                if dry_run {
                    println!("\n(dry-run: no files modified)");
                } else {
                    let dest = out_path.unwrap_or_else(|| spec_path.clone());
                    std::fs::write(&dest, &fixed)
                        .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
                    println!("Updated '{}'", dest.display());
                    if let Ok(reloaded) = LangSpec::from_file(&dest) {
                        let remaining = lint_spec(&reloaded);
                        let errs = remaining
                            .iter()
                            .filter(|i| i.severity == Severity::Error)
                            .count();
                        if errs > 0 {
                            println!(
                                "{errs} remaining error(s) require manual review (run `transrcpt lint {}`).",
                                dest.display()
                            );
                        }
                    }
                }
                Ok(())
            } else if pos_args.len() == 2 {
                let spec = load_spec(&pos_args[0])?;
                let src_path = PathBuf::from(&pos_args[1]);
                let source = std::fs::read_to_string(&src_path)
                    .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
                let report = correct_source(&spec, &source);
                if report.fixes.is_empty() && report.remaining_error.is_none() {
                    println!("No fixes needed for '{}'.", src_path.display());
                    return Ok(());
                }
                for fix in &report.fixes {
                    println!("  fix @{}:{}: {}", fix.line, fix.col, fix.description);
                }
                if dry_run {
                    println!("\n--- Corrected preview ---\n{}", report.corrected);
                } else if !report.fixes.is_empty() || out_path.is_some() {
                    let dest = out_path.unwrap_or_else(|| src_path.clone());
                    std::fs::write(&dest, &report.corrected)
                        .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
                    println!("Updated '{}'", dest.display());
                }
                if let Some(err) = report.remaining_error {
                    return Err((err, Some((pos_args[1].clone(), report.corrected))));
                }
                Ok(())
            } else {
                Err((
                    TranspileError::Spec(
                        "Usage: transrcpt fix <spec> [source] [--dry-run | -o <out>]".to_string(),
                    ),
                    None,
                ))
            }
        }
        other => Err((
            TranspileError::Spec(format!("Unknown subcommand '{other}'")),
            None,
        )),
    }
}

fn parse_io_args(
    args: &[String],
    cmd: &str,
) -> Result<(String, String, Option<String>), (TranspileError, Option<(String, String)>)> {
    if args.len() == 2 {
        Ok((args[0].clone(), args[1].clone(), None))
    } else if args.len() == 4 && args[2] == "-o" {
        Ok((args[0].clone(), args[1].clone(), Some(args[3].clone())))
    } else {
        Err((
            TranspileError::Spec(format!(
                "Usage: transrcpt {cmd} <spec> <source> [-o <out>]"
            )),
            None,
        ))
    }
}

fn parse_init_args(
    args: &[String],
) -> Result<(String, PathBuf), (TranspileError, Option<(String, String)>)> {
    let usage = "Usage: transrcpt init <name> [-o <path> | --global]";
    if args.is_empty() {
        return Err((TranspileError::Spec(usage.to_string()), None));
    }
    let name = args[0].clone();
    if args.len() == 1 {
        return Ok((name.clone(), PathBuf::from(format!("{name}.toml"))));
    }
    if args.len() == 2 && args[1] == "--global" {
        let dir = user_specs_dir().ok_or_else(|| {
            (
                TranspileError::Io("Could not determine home/config directory".to_string()),
                None,
            )
        })?;
        return Ok((name.clone(), dir.join(format!("{name}.toml"))));
    }
    if args.len() == 3 && args[1] == "-o" {
        return Ok((name, PathBuf::from(&args[2])));
    }
    Err((TranspileError::Spec(usage.to_string()), None))
}

fn parse_fix_args(
    args: &[String],
) -> Result<(Vec<String>, bool, Option<PathBuf>), (TranspileError, Option<(String, String)>)> {
    let mut pos = Vec::new();
    let mut dry_run = false;
    let mut out = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dry-run" => dry_run = true,
            "-o" => {
                i += 1;
                if i >= args.len() {
                    return Err((
                        TranspileError::Spec("Expected path after -o".to_string()),
                        None,
                    ));
                }
                out = Some(PathBuf::from(&args[i]));
            }
            arg => pos.push(arg.to_string()),
        }
        i += 1;
    }
    Ok((pos, dry_run, out))
}
