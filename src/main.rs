use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use regex::Regex;
use serde_json::json;

use transcrpt::corrector::source_fix::correct_source;
use transcrpt::corrector::spec_lint::{fix_spec_text, lint_spec};
use transcrpt::corrector::Severity;
use transcrpt::diagnostic::{format_diagnostic, TranspileError};
use transcrpt::docs_site::{
    default_docs_path, open_docs_in_browser, plain_doc_text, serve_docs, topics_listing,
    write_docs_html,
};
use transcrpt::spec::manager::{
    add_spec, classify_origin, clear_default_spec, clone_spec, list_specs_with_metadata, new_spec,
    remove_spec, set_default_spec,
};
use transcrpt::spec::{
    data_specs_dir, resolve_default_spec_for_ext, resolve_spec_path, spec_search_dirs,
    starter_spec_template, user_config_path, user_specs_dir, LangSpec, UserConfig,
};
use transcrpt::toolchain::{build_source, clean_workspaces, run_source};
use transcrpt::{lex_source, parse_source, transpile_str};

fn print_usage() {
    eprintln!(
        "transcrpt - General-purpose TOML-configured transpiler\n\n\
         USAGE:\n\
           transcrpt run    [spec] <source>             Transpile, compile (if needed), and run\n\
           transcrpt build  <spec> <source> [-o <bin>]  Transpile and compile to a binary/file\n\
           transcrpt emit   <spec> <source> [-o <out>]  Emit target source code\n\
           transcrpt ast    <spec> <source>             Print parsed & transformed AST\n\
           transcrpt tokens <spec> <source>             Print lexer token stream\n\
           transcrpt check  <spec>                      Validate a TOML language spec\n\
           transcrpt lint   <spec> [source]             Lint a TOML spec or check source with repair hints\n\
           transcrpt fix    <spec> [source] [--dry-run|-o <out>]  Auto-fix a TOML spec or source file\n\
           transcrpt test   <spec>                      Run embedded [[tests]] defined inside a TOML spec\n\
           transcrpt spec   <action> ...                Manage TOML specs (list|add|new|clone|remove|use|default|info|path|edit)\n\
           transcrpt studio [spec]                      Launch the Transcrpt Studio desktop GUI\n\
           transcrpt doctor                             Check installation, specs, toolchains, and editor setup\n\
           transcrpt clean                              Clear cached dependency project workspaces\n\
           transcrpt lsp                                Start built-in LSP server over stdio\n\
           transcrpt specs  [--json]                    List discoverable language specs\n\
           transcrpt init   <name> [-o <path>|--global] Create a starter TOML language spec\n\
           transcrpt docs   [topic|--write|--plain|serve] Open offline HTML docs in browser or serve on localhost\n\
           transcrpt --version                          Show version\n\n\
         SPECS:\n\
           <spec> can be a file path (e.g. ./my.toml) or a spec short name (e.g. py2rs, py2js, lisp2rs).\n\
           Short names search: $TRANSCRPT_SPECS, ./specs, ~/.config/transcrpt/specs, ~/.local/share/transcrpt/specs."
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
        println!("transcrpt {}", env!("CARGO_PKG_VERSION"));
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
        "test" => handle_test_cmd(&args[1..]),
        "docs" | "doc" => handle_docs_cmd(&args[1..]),
        "doctor" => {
            if args.len() != 1 {
                return Err((
                    TranspileError::Spec("Usage: transcrpt doctor".to_string()),
                    None,
                ));
            }
            handle_doctor_cmd()
        }
        "studio" | "gui" => handle_studio_cmd(&args[1..]),
        "lsp" => transcrpt::lsp::run_stdio_lsp().map_err(|e| (e, None)),
        "clean" => {
            if args.len() != 1 {
                return Err((
                    TranspileError::Spec("Usage: transcrpt clean".to_string()),
                    None,
                ));
            }
            match clean_workspaces().map_err(|e| (e, None))? {
                Some(dir) => println!("Cleared workspace cache at {}", dir.display()),
                None => println!("Workspace cache is already empty."),
            }
            Ok(())
        }
        "specs" | "list" => {
            let as_json = args.get(1).is_some_and(|a| a == "--json");
            if args.len() > 2 || (args.len() == 2 && !as_json) {
                return Err((
                    TranspileError::Spec("Usage: transcrpt specs [--json]".to_string()),
                    None,
                ));
            }
            print_specs_list(as_json)
        }
        "spec" => handle_spec_cmd(&args[1..]),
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
            println!("Validate it with: transcrpt check {}", target_path.display());
            Ok(())
        }
        "check" => {
            if args.len() != 2 {
                return Err((
                    TranspileError::Spec("Usage: transcrpt check <spec>".to_string()),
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
                    TranspileError::Spec(format!("Usage: transcrpt {cmd} <spec> <source>")),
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
            let mut no_prelude = false;
            let filtered: Vec<String> = args[1..]
                .iter()
                .filter(|a| {
                    if a.as_str() == "--no-prelude" {
                        no_prelude = true;
                        false
                    } else {
                        true
                    }
                })
                .cloned()
                .collect();
            let (spec_arg, src_arg, out_arg) = parse_io_args(&filtered, "emit")?;
            let mut spec = load_spec(&spec_arg)?;
            if no_prelude {
                spec.emit.prelude = None;
            }
            let source = std::fs::read_to_string(&src_arg)
                .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
            let info = Some((src_arg.clone(), source.clone()));
            let mut emitted = transpile_str(&spec, &source).map_err(|e| (e, info))?;
            if no_prelude {
                emitted = emitted.trim_start_matches('\n').to_string();
            }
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
            let src_path = Path::new(&src_arg);
            let source = std::fs::read_to_string(src_path)
                .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
            let info = Some((src_arg.clone(), source.clone()));
            let emitted = transpile_str(&spec, &source).map_err(|e| (e, info))?;

            let bin_path = out_arg
                .map(PathBuf::from)
                .unwrap_or_else(|| src_path.with_extension("bin"));

            build_source(&spec, &source, src_path, &emitted, &bin_path).map_err(|e| (e, None))?;
            println!("Built {}", bin_path.display());
            Ok(())
        }
        "run" => {
            let (spec, src_arg, source) = if args.len() == 3 {
                let spec = load_spec(&args[1])?;
                let source = std::fs::read_to_string(&args[2])
                    .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
                (spec, args[2].clone(), source)
            } else if args.len() == 2 {
                let src_path = Path::new(&args[1]);
                let source = std::fs::read_to_string(src_path)
                    .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
                let spec = resolve_spec_for_source(src_path, &source)?;
                (spec, args[1].clone(), source)
            } else {
                return Err((
                    TranspileError::Spec("Usage: transcrpt run [spec] <source>".to_string()),
                    None,
                ));
            };
            let src_path = Path::new(&src_arg);
            let info = Some((src_arg.clone(), source.clone()));
            let emitted = transpile_str(&spec, &source).map_err(|e| (e, info))?;

            let output = run_source(&spec, &source, src_path, &emitted).map_err(|e| (e, None))?;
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
                        println!("  = note: auto-fixable with `transcrpt fix {}`", args[1]);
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
                        "Found issues in '{}' (run `transcrpt fix {} {}` to apply {} fix(es))",
                        args[2],
                        args[1],
                        args[2],
                        report.fixes.len()
                    )),
                    None,
                ))
            } else {
                Err((
                    TranspileError::Spec("Usage: transcrpt lint <spec> [source]".to_string()),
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
                                "{errs} remaining error(s) require manual review (run `transcrpt lint {}`).",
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
                        "Usage: transcrpt fix <spec> [source] [--dry-run | -o <out>]".to_string(),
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
                "Usage: transcrpt {cmd} <spec> <source> [-o <out>]"
            )),
            None,
        ))
    }
}

fn parse_init_args(
    args: &[String],
) -> Result<(String, PathBuf), (TranspileError, Option<(String, String)>)> {
    let usage = "Usage: transcrpt init <name> [-o <path> | --global]";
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

fn resolve_spec_for_source(
    src_path: &Path,
    source: &str,
) -> Result<LangSpec, (TranspileError, Option<(String, String)>)> {
    if let Some(first_line) = source.lines().next() {
        if let Ok(re) = Regex::new(r"(?:transcrpt|transrcpt):\s*([A-Za-z0-9_.-]+)") {
            if let Some(caps) = re.captures(first_line) {
                return load_spec(&caps[1]);
            }
        }
    }
    let ext = src_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    if !ext.is_empty() {
        let dot_ext = format!(".{ext}");
        if let Some((_, _, spec)) = resolve_default_spec_for_ext(&dot_ext) {
            return Ok(spec);
        }
    }
    Err((
        TranspileError::Spec(format!(
            "No spec specified and no matching spec found for '{}'. Specify one explicitly (`transcrpt run <spec> {}`) or set a default (`transcrpt spec use <spec>`).",
            src_path.display(),
            src_path.display()
        )),
        None,
    ))
}

fn print_specs_list(as_json: bool) -> Result<(), (TranspileError, Option<(String, String)>)> {
    let entries = list_specs_with_metadata();
    if as_json {
        let items: Vec<_> = entries
            .into_iter()
            .map(|(stem, path, origin, is_default, res)| match res {
                Ok(spec) => json!({
                    "name": stem,
                    "path": path.to_string_lossy(),
                    "origin": origin.label(),
                    "is_default": is_default,
                    "source_ext": spec.meta.source_ext,
                    "target_ext": spec.meta.target_ext,
                    "description": spec.meta.description,
                    "valid": true
                }),
                Err(err) => json!({
                    "name": stem,
                    "path": path.to_string_lossy(),
                    "origin": origin.label(),
                    "is_default": false,
                    "source_ext": "",
                    "target_ext": "",
                    "description": "",
                    "valid": false,
                    "error": err.to_string()
                }),
            })
            .collect();
        let out = serde_json::to_string_pretty(&items)
            .map_err(|e| (TranspileError::Spec(e.to_string()), None))?;
        println!("{out}");
        return Ok(());
    }

    if entries.is_empty() {
        println!("No specs found.");
    } else {
        println!("{:<16} {:<14} {:<9} {}", "NAME", "TARGET", "ORIGIN", "DESCRIPTION");
        println!("{}", "-".repeat(78));
        for (stem, path, origin, is_default, res) in &entries {
            let display_name = if *is_default {
                format!("{stem} *")
            } else {
                stem.clone()
            };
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
                    println!(
                        "{:<16} {:<14} {:<9} {}",
                        display_name,
                        ext_pair,
                        origin.label(),
                        spec.meta.description
                    );
                    println!("                 {}", path.display());
                }
                Err(err) => {
                    println!(
                        "{:<16} {:<14} {:<9} [invalid: {}]",
                        display_name,
                        "-",
                        origin.label(),
                        err
                    );
                    println!("                 {}", path.display());
                }
            }
        }
        println!("\n* = active default for its source extension (`transcrpt spec use <name>`)");
    }
    if let Some(dir) = user_specs_dir() {
        println!("User specs directory: {}", dir.display());
    }
    Ok(())
}

fn handle_spec_cmd(args: &[String]) -> Result<(), (TranspileError, Option<(String, String)>)> {
    let usage = "Usage: transcrpt spec <list|add|new|clone|remove|use|default|path|info|edit> ...";
    let Some(sub) = args.first().map(|s| s.as_str()) else {
        return Err((TranspileError::Spec(usage.to_string()), None));
    };
    match sub {
        "list" | "ls" => {
            let as_json = args.get(1).is_some_and(|a| a == "--json");
            if args.len() > 2 || (args.len() == 2 && !as_json) {
                return Err((
                    TranspileError::Spec("Usage: transcrpt spec list [--json]".to_string()),
                    None,
                ));
            }
            print_specs_list(as_json)
        }
        "add" => {
            let rest = &args[1..];
            if rest.is_empty() {
                return Err((
                    TranspileError::Spec(
                        "Usage: transcrpt spec add <file.toml> [--name <alias>] [--force]"
                            .to_string(),
                    ),
                    None,
                ));
            }
            let file_arg = &rest[0];
            let mut alias: Option<String> = None;
            let mut force = false;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--force" | "-f" => force = true,
                    "--name" | "-n" => {
                        i += 1;
                        if i >= rest.len() {
                            return Err((
                                TranspileError::Spec("Expected name after --name".to_string()),
                                None,
                            ));
                        }
                        alias = Some(rest[i].clone());
                    }
                    other => {
                        return Err((
                            TranspileError::Spec(format!("Unknown flag '{other}' for spec add")),
                            None,
                        ));
                    }
                }
                i += 1;
            }
            let dest = add_spec(Path::new(file_arg), alias.as_deref(), force)
                .map_err(|e| (e, None))?;
            println!("Added spec to {}", dest.display());
            Ok(())
        }
        "new" | "create" => {
            let rest = &args[1..];
            if rest.is_empty() {
                return Err((
                    TranspileError::Spec(
                        "Usage: transcrpt spec new <name> [--extends <base>] [--source-ext <.ext>] [--target-ext <.ext>] [--force]".to_string(),
                    ),
                    None,
                ));
            }
            let name = &rest[0];
            let mut extends: Option<String> = None;
            let mut source_ext: Option<String> = None;
            let mut target_ext: Option<String> = None;
            let mut force = false;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--force" | "-f" => force = true,
                    "--extends" => {
                        i += 1;
                        if i >= rest.len() {
                            return Err((
                                TranspileError::Spec("Expected base spec after --extends".to_string()),
                                None,
                            ));
                        }
                        extends = Some(rest[i].clone());
                    }
                    "--source-ext" => {
                        i += 1;
                        if i >= rest.len() {
                            return Err((
                                TranspileError::Spec(
                                    "Expected extension after --source-ext".to_string(),
                                ),
                                None,
                            ));
                        }
                        source_ext = Some(rest[i].clone());
                    }
                    "--target-ext" => {
                        i += 1;
                        if i >= rest.len() {
                            return Err((
                                TranspileError::Spec(
                                    "Expected extension after --target-ext".to_string(),
                                ),
                                None,
                            ));
                        }
                        target_ext = Some(rest[i].clone());
                    }
                    other => {
                        return Err((
                            TranspileError::Spec(format!("Unknown flag '{other}' for spec new")),
                            None,
                        ));
                    }
                }
                i += 1;
            }
            let dest = new_spec(
                name,
                extends.as_deref(),
                source_ext.as_deref(),
                target_ext.as_deref(),
                force,
            )
            .map_err(|e| (e, None))?;
            println!("Created spec at {}", dest.display());
            Ok(())
        }
        "clone" | "copy" => {
            let rest = &args[1..];
            if rest.len() < 2 {
                return Err((
                    TranspileError::Spec(
                        "Usage: transcrpt spec clone <existing> <new_name> [--force]".to_string(),
                    ),
                    None,
                ));
            }
            let force = rest[2..].iter().any(|a| a == "--force" || a == "-f");
            if rest.len() > 3 || (rest.len() == 3 && !force) {
                return Err((
                    TranspileError::Spec(
                        "Usage: transcrpt spec clone <existing> <new_name> [--force]".to_string(),
                    ),
                    None,
                ));
            }
            let dest = clone_spec(&rest[0], &rest[1], force).map_err(|e| (e, None))?;
            println!("Cloned '{}' -> {}", rest[0], dest.display());
            Ok(())
        }
        "remove" | "rm" | "delete" => {
            if args.len() != 2 {
                return Err((
                    TranspileError::Spec("Usage: transcrpt spec remove <name>".to_string()),
                    None,
                ));
            }
            let removed = remove_spec(&args[1]).map_err(|e| (e, None))?;
            println!("Removed {}", removed.display());
            Ok(())
        }
        "use" => {
            if args.len() != 2 {
                return Err((
                    TranspileError::Spec("Usage: transcrpt spec use <name>".to_string()),
                    None,
                ));
            }
            let (ext, stem) = set_default_spec(&args[1]).map_err(|e| (e, None))?;
            println!("Default spec for '{ext}' set to '{stem}'.");
            Ok(())
        }
        "default" => {
            if args.len() == 1 {
                let cfg = UserConfig::load();
                if cfg.defaults.is_empty() {
                    println!("No custom extension defaults set (using automatic discovery).");
                } else {
                    for (ext, spec_name) in &cfg.defaults {
                        println!("{ext} -> {spec_name}");
                    }
                }
                Ok(())
            } else if args.len() == 3 && args[1] == "--clear" {
                let cleared = clear_default_spec(&args[2]).map_err(|e| (e, None))?;
                if cleared {
                    println!("Cleared default for '{}'.", args[2]);
                } else {
                    println!("No custom default was set for '{}'.", args[2]);
                }
                Ok(())
            } else {
                Err((
                    TranspileError::Spec(
                        "Usage: transcrpt spec default [--clear <ext>]".to_string(),
                    ),
                    None,
                ))
            }
        }
        "path" => {
            if args.len() != 2 {
                return Err((
                    TranspileError::Spec("Usage: transcrpt spec path <name>".to_string()),
                    None,
                ));
            }
            let path = resolve_spec_path(&args[1]).map_err(|e| (e, None))?;
            println!("{}", path.display());
            Ok(())
        }
        "info" => {
            if args.len() != 2 {
                return Err((
                    TranspileError::Spec("Usage: transcrpt spec info <name>".to_string()),
                    None,
                ));
            }
            let path = resolve_spec_path(&args[1]).map_err(|e| (e, None))?;
            let spec = LangSpec::from_file(&path).map_err(|e| (e, None))?;
            let origin = classify_origin(&path);
            let issues = lint_spec(&spec);
            let errs = issues
                .iter()
                .filter(|i| i.severity == Severity::Error)
                .count();
            let warns = issues
                .iter()
                .filter(|i| i.severity == Severity::Warning)
                .count();

            println!("Name:        {} ({})", spec.meta.name, spec.meta.version);
            println!("Origin:      {}", origin.label());
            println!("Path:        {}", path.display());
            println!(
                "Extensions:  {} -> {}",
                spec.meta.source_ext, spec.meta.target_ext
            );
            if !spec.meta.description.is_empty() {
                println!("Description: {}", spec.meta.description);
            }
            println!("Block style: {:?}", spec.lexer.block_style);
            println!(
                "Rules:       {} keywords, {} grammar rules, {} transforms, {} emit rule groups",
                spec.lexer.keywords.len(),
                spec.grammar.rules.len(),
                spec.transforms.len(),
                spec.emit.rules.len()
            );
            if let Some(cmd) = &spec.toolchain.compile {
                println!("Compile:     {}", cmd.join(" "));
            }
            if let Some(cmd) = &spec.toolchain.run {
                println!("Run:         {}", cmd.join(" "));
            }
            if spec.toolchain.project.is_some() {
                println!(
                    "Project:     enabled (directive: '{}')",
                    spec.toolchain.dep_directive_str()
                );
            }
            println!("Lint:        {errs} error(s), {warns} warning(s)");
            Ok(())
        }
        "edit" => {
            if args.len() != 2 {
                return Err((
                    TranspileError::Spec("Usage: transcrpt spec edit <name>".to_string()),
                    None,
                ));
            }
            let path = resolve_spec_path(&args[1]).map_err(|e| (e, None))?;
            if classify_origin(&path) == transcrpt::spec::manager::SpecOrigin::Bundled {
                eprintln!(
                    "Note: '{}' is a bundled spec (reinstalling may overwrite it). Consider `transcrpt spec clone {} <my_name>`.",
                    path.display(),
                    args[1]
                );
            }
            let editor = std::env::var("VISUAL")
                .or_else(|_| std::env::var("EDITOR"))
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "codium".to_string());
            let status = std::process::Command::new(&editor)
                .arg(&path)
                .status()
                .map_err(|e| {
                    (
                        TranspileError::Io(format!("Failed to launch editor '{editor}': {e}")),
                        None,
                    )
                })?;
            if !status.success() {
                return Err((
                    TranspileError::Toolchain(format!(
                        "Editor '{editor}' exited with status {:?}",
                        status.code()
                    )),
                    None,
                ));
            }
            Ok(())
        }
        "inspect" => {
            if args.len() != 2 {
                return Err((
                    TranspileError::Spec("Usage: transcrpt spec inspect <spec>".to_string()),
                    None,
                ));
            }
            handle_spec_inspect(&args[1])
        }
        "edit-visual" => {
            if args.len() != 1 {
                return Err((
                    TranspileError::Spec("Usage: transcrpt spec edit-visual".to_string()),
                    None,
                ));
            }
            handle_spec_edit_visual()
        }
        other => Err((
            TranspileError::Spec(format!("Unknown spec subcommand '{other}'. {usage}")),
            None,
        )),
    }
}

fn split_pattern_rule(rule: &str) -> (String, String) {
    if let Some((left, right)) = rule.split_once("=>") {
        (left.trim().to_string(), right.trim().to_string())
    } else {
        (rule.trim().to_string(), String::new())
    }
}

fn toml_val_as_string(v: &toml::Value) -> String {
    match v {
        toml::Value::String(s) => s.clone(),
        toml::Value::Array(arr) => arr
            .iter()
            .map(toml_val_as_string)
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    }
}

fn extract_table_pairs(
    root: &toml::Value,
    section: &str,
    key_name: &str,
    val_name: &str,
) -> Vec<serde_json::Value> {
    let Some(tbl) = root.get(section).and_then(|v| v.as_table()) else {
        return Vec::new();
    };
    tbl.iter()
        .map(|(k, v)| {
            serde_json::json!({
                key_name: k,
                val_name: toml_val_as_string(v),
            })
        })
        .collect()
}

fn handle_spec_inspect(
    spec_arg: &str,
) -> Result<(), (TranspileError, Option<(String, String)>)> {
    let path = resolve_spec_path(spec_arg).map_err(|e| (e, None))?;
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
    let val: toml::Value = toml::from_str(&raw)
        .map_err(|e| (TranspileError::Spec(format!("Invalid TOML: {e}")), None))?;

    let is_sugar = transcrpt::spec::sugar::is_sugar_spec(&val);
    let lang = val.get("language").and_then(|v| v.as_table());
    let meta = val.get("meta").and_then(|v| v.as_table());
    let lexer = val.get("lexer").and_then(|v| v.as_table());
    let emit = val.get("emit").and_then(|v| v.as_table());

    let pick_str = |tbl: Option<&toml::map::Map<String, toml::Value>>, key: &str| -> String {
        tbl.and_then(|t| t.get(key))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let pick_lang_or = |lk: &str, mtbl: Option<&toml::map::Map<String, toml::Value>>, mk: &str| -> String {
        let from_lang = pick_str(lang, lk);
        if !from_lang.is_empty() {
            from_lang
        } else {
            pick_str(mtbl, mk)
        }
    };

    let comments = lang
        .and_then(|t| t.get("comments"))
        .map(|v| match v {
            toml::Value::String(s) => s.clone(),
            toml::Value::Array(a) => a
                .first()
                .and_then(|x| x.as_str())
                .unwrap_or("#")
                .to_string(),
            _ => "#".to_string(),
        })
        .or_else(|| {
            lexer
                .and_then(|t| t.get("line_comments"))
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "#".to_string());

    let syntax_rows = extract_syntax_style_section(&val, "syntax");
    let expression_rows = extract_syntax_style_section(&val, "expressions");

    let payload = json!({
        "is_sugar": is_sugar,
        "language": {
            "name": pick_lang_or("name", meta, "name"),
            "version": pick_lang_or("version", meta, "version"),
            "from": pick_lang_or("from", meta, "source_ext"),
            "to": pick_lang_or("to", meta, "target_ext"),
            "blocks": pick_lang_or("blocks", lexer, "block_style"),
            "comments": comments,
            "target": pick_str(lang, "target"),
            "prelude": pick_lang_or("prelude", emit, "prelude"),
            "description": pick_lang_or("description", meta, "description"),
        },
        "types": extract_table_pairs(&val, "types", "source", "target"),
        "operators": extract_table_pairs(&val, "operators", "symbol", "template"),
        "builtins": extract_table_pairs(&val, "builtins", "name", "template"),
        "methods": extract_table_pairs(&val, "methods", "name", "template"),
        "syntax": syntax_rows,
        "expressions": expression_rows,
    });
    let out = serde_json::to_string_pretty(&payload)
        .map_err(|e| (TranspileError::Spec(e.to_string()), None))?;
    println!("{out}");
    Ok(())
}

fn extract_syntax_style_section(val: &toml::Value, section: &str) -> Vec<serde_json::Value> {
    let mut rows = Vec::new();
    let Some(tbl) = val.get(section).and_then(|v| v.as_table()) else {
        return rows;
    };
    for (name, entry) in tbl {
        match entry {
            toml::Value::String(rule) => {
                let (src, tgt) = split_pattern_rule(rule);
                rows.push(json!({
                    "name": name,
                    "source": src,
                    "target": tgt,
                    "helper": false,
                    "hoist": false,
                    "is_multi": false,
                    "raw": rule,
                }));
            }
            toml::Value::Table(sub) => {
                let rule = sub.get("rule").and_then(|v| v.as_str()).unwrap_or("");
                let (src, tgt) = split_pattern_rule(rule);
                rows.push(json!({
                    "name": name,
                    "source": src,
                    "target": tgt,
                    "helper": sub.get("helper").and_then(|v| v.as_bool()).unwrap_or(false),
                    "hoist": sub.get("hoist").and_then(|v| v.as_bool()).unwrap_or(false),
                    "is_multi": false,
                    "raw": rule,
                }));
            }
            toml::Value::Array(arr) => {
                let first_rule = arr
                    .first()
                    .and_then(|v| {
                        v.as_str()
                            .or_else(|| v.as_table().and_then(|t| t.get("rule")?.as_str()))
                    })
                    .unwrap_or("");
                let (src, tgt) = split_pattern_rule(first_rule);
                rows.push(json!({
                    "name": name,
                    "source": src,
                    "target": tgt,
                    "helper": false,
                    "hoist": false,
                    "is_multi": true,
                    "raw": toml_val_as_string(entry),
                }));
            }
            _ => {}
        }
    }
    rows
}

fn ensure_toml_section<'a>(
    root: &'a mut toml::map::Map<String, toml::Value>,
    section: &str,
) -> &'a mut toml::map::Map<String, toml::Value> {
    if !root.get(section).is_some_and(|v| v.is_table()) {
        root.insert(section.to_string(), toml::Value::Table(toml::map::Map::new()));
    }
    root.get_mut(section)
        .and_then(|v| v.as_table_mut())
        .expect("section table just inserted")
}

fn handle_spec_edit_visual() -> Result<(), (TranspileError, Option<(String, String)>)> {
    let input = std::io::read_to_string(std::io::stdin())
        .map_err(|e| (TranspileError::Io(e.to_string()), None))?;
    let req: serde_json::Value = serde_json::from_str(&input)
        .map_err(|e| (TranspileError::Spec(format!("Invalid request JSON: {e}")), None))?;

    let raw_toml = req
        .get("toml")
        .and_then(|v| v.as_str())
        .ok_or_else(|| (TranspileError::Spec("Missing 'toml' string".to_string()), None))?;
    let op = req
        .get("op")
        .and_then(|v| v.as_str())
        .ok_or_else(|| (TranspileError::Spec("Missing 'op' string".to_string()), None))?;

    let mut val: toml::Value = toml::from_str(raw_toml)
        .map_err(|e| (TranspileError::Spec(format!("Invalid TOML: {e}")), None))?;
    let root = val
        .as_table_mut()
        .ok_or_else(|| (TranspileError::Spec("TOML root must be a table".to_string()), None))?;

    let req_str = |k: &str| -> String {
        req.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };

    match op {
        "set_language" => {
            let tbl = ensure_toml_section(root, "language");
            for (json_k, toml_k, optional) in [
                ("name", "name", false),
                ("from", "from", false),
                ("to", "to", false),
                ("blocks", "blocks", false),
                ("comments", "comments", true),
                ("target", "target", true),
                ("description", "description", true),
            ] {
                let s = req_str(json_k);
                if s.is_empty() && optional {
                    tbl.remove(toml_k);
                } else if !s.is_empty() {
                    tbl.insert(toml_k.to_string(), toml::Value::String(s));
                }
            }
        }
        "upsert_type" => {
            let src = req_str("source");
            let tgt = req_str("target");
            if !src.is_empty() && !tgt.is_empty() {
                ensure_toml_section(root, "types").insert(src, toml::Value::String(tgt));
            }
        }
        "remove_type" => {
            let src = req_str("source");
            if let Some(tbl) = root.get_mut("types").and_then(|v| v.as_table_mut()) {
                tbl.remove(&src);
            }
        }
        "upsert_operator" => {
            let sym = req_str("symbol");
            let tpl = req_str("template");
            if !sym.is_empty() && !tpl.is_empty() {
                ensure_toml_section(root, "operators").insert(sym, toml::Value::String(tpl));
            }
        }
        "remove_operator" => {
            let sym = req_str("symbol");
            if let Some(tbl) = root.get_mut("operators").and_then(|v| v.as_table_mut()) {
                tbl.remove(&sym);
            }
        }
        "upsert_builtin" => {
            let name = req_str("name");
            let tpl = req_str("template");
            if !name.is_empty() && !tpl.is_empty() {
                ensure_toml_section(root, "builtins").insert(name, toml::Value::String(tpl));
            }
        }
        "remove_builtin" => {
            let name = req_str("name");
            if let Some(tbl) = root.get_mut("builtins").and_then(|v| v.as_table_mut()) {
                tbl.remove(&name);
            }
        }
        "upsert_method" => {
            let name = req_str("name");
            let tpl = req_str("template");
            if !name.is_empty() && !tpl.is_empty() {
                ensure_toml_section(root, "methods").insert(name, toml::Value::String(tpl));
            }
        }
        "remove_method" => {
            let name = req_str("name");
            if let Some(tbl) = root.get_mut("methods").and_then(|v| v.as_table_mut()) {
                tbl.remove(&name);
            }
        }
        "upsert_syntax" => {
            let name = req_str("name");
            let source = req
                .get("source")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim_matches('\n')
                .to_string();
            let target = req
                .get("target")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim_matches('\n')
                .to_string();
            let helper = req.get("helper").and_then(|v| v.as_bool()).unwrap_or(false);
            let hoist = req.get("hoist").and_then(|v| v.as_bool()).unwrap_or(false);
            if !name.is_empty() && !source.trim().is_empty() {
                let rule_str = if source.contains('\n') || target.contains('\n') {
                    format!("{source}\n=>\n{target}")
                } else {
                    format!("{} => {}", source.trim(), target.trim())
                };
                let entry = if helper || hoist {
                    let mut tbl = toml::map::Map::new();
                    if helper {
                        tbl.insert("helper".to_string(), toml::Value::Boolean(true));
                    }
                    if hoist {
                        tbl.insert("hoist".to_string(), toml::Value::Boolean(true));
                    }
                    tbl.insert("rule".to_string(), toml::Value::String(rule_str));
                    toml::Value::Table(tbl)
                } else {
                    toml::Value::String(rule_str)
                };
                ensure_toml_section(root, "syntax").insert(name, entry);
            }
        }
        "remove_syntax" => {
            let name = req_str("name");
            if let Some(tbl) = root.get_mut("syntax").and_then(|v| v.as_table_mut()) {
                tbl.remove(&name);
            }
        }
        "move_syntax" => {
            let name = req_str("name");
            let dir = req_str("direction");
            if let Some(tbl) = root.get_mut("syntax").and_then(|v| v.as_table_mut()) {
                let mut entries: Vec<(String, toml::Value)> =
                    tbl.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                if let Some(idx) = entries.iter().position(|(k, _)| k == &name) {
                    if dir == "up" && idx > 0 {
                        entries.swap(idx, idx - 1);
                    } else if dir == "down" && idx + 1 < entries.len() {
                        entries.swap(idx, idx + 1);
                    }
                    tbl.clear();
                    for (k, v) in entries {
                        tbl.insert(k, v);
                    }
                }
            }
        }
        "upsert_expression" => {
            let name = req_str("name");
            let source = req
                .get("source")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim_matches('\n')
                .to_string();
            let target = req
                .get("target")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim_matches('\n')
                .to_string();
            if !name.is_empty() && !source.trim().is_empty() {
                let rule_str = if source.contains('\n') || target.contains('\n') {
                    format!("{source}\n=>\n{target}")
                } else {
                    format!("{} => {}", source.trim(), target.trim())
                };
                ensure_toml_section(root, "expressions").insert(name, toml::Value::String(rule_str));
            }
        }
        "remove_expression" => {
            let name = req_str("name");
            if let Some(tbl) = root.get_mut("expressions").and_then(|v| v.as_table_mut()) {
                tbl.remove(&name);
            }
        }
        other => {
            return Err((
                TranspileError::Spec(format!("Unknown visual edit op '{other}'")),
                None,
            ));
        }
    }

    let rendered = toml::to_string_pretty(&val)
        .map_err(|e| (TranspileError::Spec(format!("Failed to serialize TOML: {e}")), None))?;
    print!("{rendered}");
    Ok(())
}

fn handle_test_cmd(args: &[String]) -> Result<(), (TranspileError, Option<(String, String)>)> {
    if args.len() != 1 {
        return Err((
            TranspileError::Spec("Usage: transcrpt test <spec>".to_string()),
            None,
        ));
    }
    let spec = load_spec(&args[0])?;
    if spec.tests.is_empty() {
        println!(
            "No [[tests]] entries defined in spec '{}'.",
            spec.meta.name
        );
        return Ok(());
    }

    println!(
        "Running {} spec test(s) for '{}':",
        spec.tests.len(),
        spec.meta.name
    );
    let mut passed = 0usize;
    let mut failed = 0usize;
    let fake_src = Path::new("spec_test");

    for t in &spec.tests {
        let transpile_res = transpile_str(&spec, &t.input);
        let err_msg: Option<String> = match (&t.expect_error, transpile_res) {
            (Some(expected_err), Ok(_)) => Some(format!(
                "expected error containing '{expected_err}', but transpiled cleanly"
            )),
            (Some(expected_err), Err(actual_err)) => {
                let actual_str = actual_err.to_string();
                if actual_str.contains(expected_err) {
                    None
                } else {
                    Some(format!(
                        "expected error containing '{expected_err}', got: {actual_str}"
                    ))
                }
            }
            (None, Err(e)) => Some(format!("transpilation failed: {e}")),
            (None, Ok(emitted)) => {
                if let Some(sub) = &t.expect_emit {
                    if !emitted.contains(sub) {
                        Some(format!("emitted code did not contain '{sub}'"))
                    } else if let Some(exp_out) = &t.expect_stdout {
                        match run_source(&spec, &t.input, fake_src, &emitted) {
                            Ok(out) => {
                                let actual = String::from_utf8_lossy(&out.stdout)
                                    .replace("\r\n", "\n")
                                    .trim()
                                    .to_string();
                                let want = exp_out.replace("\r\n", "\n").trim().to_string();
                                if actual == want {
                                    None
                                } else {
                                    Some(format!("expected stdout:\n{want}\ngot:\n{actual}"))
                                }
                            }
                            Err(e) => Some(format!("execution failed: {e}")),
                        }
                    } else {
                        None
                    }
                } else if let Some(exp_out) = &t.expect_stdout {
                    match run_source(&spec, &t.input, fake_src, &emitted) {
                        Ok(out) => {
                            let actual = String::from_utf8_lossy(&out.stdout)
                                .replace("\r\n", "\n")
                                .trim()
                                .to_string();
                            let want = exp_out.replace("\r\n", "\n").trim().to_string();
                            if actual == want {
                                None
                            } else {
                                Some(format!("expected stdout:\n{want}\ngot:\n{actual}"))
                            }
                        }
                        Err(e) => Some(format!("execution failed: {e}")),
                    }
                } else {
                    None
                }
            }
        };

        if let Some(reason) = err_msg {
            failed += 1;
            println!("  [FAIL] {}: {}", t.name, reason);
        } else {
            passed += 1;
            println!("  [PASS] {}", t.name);
        }
    }

    println!("Result: {passed} passed, {failed} failed.");
    if failed > 0 {
        return Err((
            TranspileError::Spec(format!("{failed} spec test(s) failed")),
            None,
        ));
    }
    Ok(())
}

fn handle_docs_cmd(args: &[String]) -> Result<(), (TranspileError, Option<(String, String)>)> {
    let usage = "Usage: transcrpt docs [topic | topics | --write [path] | --plain [topic] | serve [--port <port>]]";
    if args.is_empty() {
        open_docs_in_browser(None).map_err(|e| (e, None))?;
        return Ok(());
    }

    match args[0].as_str() {
        "topics" | "list" => {
            if args.len() != 1 {
                return Err((TranspileError::Spec(usage.to_string()), None));
            }
            let _ = std::io::stdout().write_all(topics_listing().as_bytes());
            Ok(())
        }
        "--plain" | "plain" => {
            if args.len() > 2 {
                return Err((TranspileError::Spec(usage.to_string()), None));
            }
            let topic = args.get(1).map(|s| s.as_str()).unwrap_or("overview");
            let text = plain_doc_text(topic).map_err(|e| (e, None))?;
            let _ = std::io::stdout().write_all(text.as_bytes());
            Ok(())
        }
        "--write" | "write" => {
            if args.len() > 2 {
                return Err((TranspileError::Spec(usage.to_string()), None));
            }
            let dest = match args.get(1) {
                Some(p) => PathBuf::from(p),
                None => default_docs_path().map_err(|e| (e, None))?,
            };
            let written = write_docs_html(&dest).map_err(|e| (e, None))?;
            println!("Wrote documentation HTML to {}", written.display());
            Ok(())
        }
        "serve" | "--serve" => {
            let mut port: u16 = 7878;
            if args.len() == 3 && (args[1] == "--port" || args[1] == "-p") {
                port = args[2].parse::<u16>().map_err(|_| {
                    (
                        TranspileError::Spec(format!("Invalid port '{}'", args[2])),
                        None,
                    )
                })?;
            } else if args.len() != 1 {
                return Err((TranspileError::Spec(usage.to_string()), None));
            }
            serve_docs(port).map_err(|e| (e, None))
        }
        other => {
            if args.len() != 1 {
                return Err((TranspileError::Spec(usage.to_string()), None));
            }
            open_docs_in_browser(Some(other)).map_err(|e| (e, None))?;
            Ok(())
        }
    }
}

fn find_on_path(bin: &str) -> Vec<PathBuf> {
    let mut hits = Vec::new();
    let Some(path_var) = std::env::var_os("PATH") else {
        return hits;
    };
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(bin);
        if cand.is_file() {
            hits.push(cand);
        }
    }
    hits
}

fn check_tool_version(bin: &str, version_arg: &str) -> Option<String> {
    let out = std::process::Command::new(bin).arg(version_arg).output().ok()?;
    let text = if !out.stdout.is_empty() {
        String::from_utf8_lossy(&out.stdout).to_string()
    } else {
        String::from_utf8_lossy(&out.stderr).to_string()
    };
    Some(text.lines().next().unwrap_or("installed").trim().to_string())
}

fn handle_doctor_cmd() -> Result<(), (TranspileError, Option<(String, String)>)> {
    println!("transcrpt doctor (v{})", env!("CARGO_PKG_VERSION"));
    println!("========================================");

    // 1. Binary & PATH check
    if let Ok(exe) = std::env::current_exe() {
        println!("[OK]   Running binary: {}", exe.display());
    }
    let path_hits = find_on_path("transcrpt");
    if path_hits.is_empty() {
        println!("[WARN] 'transcrpt' not found in PATH");
    } else {
        println!("[OK]   PATH resolves 'transcrpt' -> {}", path_hits[0].display());
        if path_hits.len() > 1 {
            println!(
                "[WARN] Multiple 'transcrpt' binaries on PATH: {}",
                path_hits
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }

    let legacy_hits = find_on_path("transrcpt");
    if !legacy_hits.is_empty() {
        println!(
            "[WARN] Legacy 'transrcpt' binary still on PATH: {}",
            legacy_hits[0].display()
        );
    }

    // 2. Directories & config
    if let Some(user_dir) = user_specs_dir() {
        let status = if user_dir.is_dir() { "exists" } else { "not created yet" };
        println!("[INFO] User specs dir:    {} ({status})", user_dir.display());
    }
    if let Some(data_dir) = data_specs_dir() {
        let status = if data_dir.is_dir() { "exists" } else { "missing" };
        let tag = if data_dir.is_dir() { "OK" } else { "WARN" };
        println!("[{tag}] Bundled specs dir: {} ({status})", data_dir.display());
    }
    if let Some(cfg_path) = user_config_path() {
        let cfg = UserConfig::load();
        let status = if cfg_path.is_file() {
            "loaded"
        } else {
            "default/not created yet"
        };
        println!(
            "[OK]   Config file:       {} ({status}, {} extension default(s))",
            cfg_path.display(),
            cfg.defaults.len()
        );
    }
    if let Ok(docs_path) = default_docs_path() {
        if docs_path.is_file() {
            println!("[OK]   Offline HTML docs: {}", docs_path.display());
        } else {
            println!(
                "[INFO] Offline HTML docs not generated yet (run `transcrpt docs --write`)"
            );
        }
    }

    // 3. Discovered specs & lint check
    let search_dirs: Vec<String> = spec_search_dirs()
        .iter()
        .map(|d| d.display().to_string())
        .collect();
    println!("[INFO] Spec search order: {}", search_dirs.join(" -> "));

    let mut parse_errors = 0usize;
    let specs = list_specs_with_metadata();
    println!("[INFO] Discovered {} spec(s):", specs.len());
    for (name, _path, origin, is_default, res) in &specs {
        let origin_tag = origin.label();
        let def_badge = if *is_default { ", default" } else { "" };
        match res {
            Ok(spec) => {
                let issues = lint_spec(spec);
                let errs = issues
                    .iter()
                    .filter(|i| i.severity == Severity::Error)
                    .count();
                let warns = issues
                    .iter()
                    .filter(|i| i.severity == Severity::Warning)
                    .count();
                if errs > 0 {
                    parse_errors += 1;
                }
                let tag = if errs > 0 { "ERR" } else { "OK" };
                println!(
                    "  [{tag}] {name} ({origin_tag}{def_badge}, {} -> {}) — {errs} error(s), {warns} warning(s)",
                    spec.meta.source_ext, spec.meta.target_ext
                );
            }
            Err(e) => {
                parse_errors += 1;
                println!("  [ERR]  {name} ({origin_tag}): {e}");
            }
        }
    }

    // 4. Toolchains
    println!("[INFO] Target toolchains:");
    for (bin, flag) in [
        ("rustc", "--version"),
        ("cargo", "--version"),
        ("node", "--version"),
        ("python3", "--version"),
        ("bash", "--version"),
        ("gcc", "--version"),
    ] {
        match check_tool_version(bin, flag) {
            Some(ver) => println!("  [OK]   {bin}: {ver}"),
            None => println!("  [MISS] {bin}: not found on PATH"),
        }
    }
    for (bin, flag) in [
        ("iverilog", "-V"),
        ("vvp", "-V"),
        ("verilator", "--version"),
        ("yosys", "-V"),
    ] {
        if let Some(ver) = check_tool_version(bin, flag) {
            println!("  [OK]   {bin}: {ver} (HDL)");
        }
    }

    // 5. Editor extension & desktop app
    println!("[INFO] Editor & Desktop Studio:");
    for ed in ["codium", "code"] {
        if let Ok(out) = std::process::Command::new(ed)
            .arg("--list-extensions")
            .output()
        {
            if out.status.success() {
                let list = String::from_utf8_lossy(&out.stdout);
                let has_new = list.lines().any(|l| l.trim() == "transcrpt.transcrpt-vscode");
                let has_old = list.lines().any(|l| l.trim() == "transrcpt.transrcpt-vscode");
                if has_new {
                    println!("  [OK]   {ed}: transcrpt.transcrpt-vscode installed");
                } else if has_old {
                    println!(
                        "  [WARN] {ed}: legacy transrcpt.transrcpt-vscode installed (re-run ./install.sh)"
                    );
                } else {
                    println!("  [MISS] {ed}: transcrpt.transcrpt-vscode not installed");
                }
            }
        }
    }
    if let Some(studio_bin) = find_studio_binary() {
        println!("  [OK]   transcrpt-studio: {}", studio_bin.display());
    } else {
        println!("  [INFO] transcrpt-studio: not installed (run ./install.sh to build & install)");
    }

    if parse_errors > 0 {
        return Err((
            TranspileError::Spec(format!(
                "Doctor detected {parse_errors} spec error(s)."
            )),
            None,
        ));
    }
    Ok(())
}

fn find_studio_binary() -> Option<PathBuf> {
    let mut hits = find_on_path("transcrpt-studio");
    if let Some(first) = hits.drain(..).next() {
        return Some(first);
    }
    if let Some(home) = std::env::var_os("HOME") {
        let local_bin = PathBuf::from(home).join(".local/bin/transcrpt-studio");
        if local_bin.is_file() {
            return Some(local_bin);
        }
    }
    None
}

fn handle_studio_cmd(args: &[String]) -> Result<(), (TranspileError, Option<(String, String)>)> {
    if args.len() > 1 {
        return Err((
            TranspileError::Spec("Usage: transcrpt studio [spec]".to_string()),
            None,
        ));
    }
    let bin = find_studio_binary().ok_or_else(|| {
        (
            TranspileError::Toolchain(
                "Could not find 'transcrpt-studio' on PATH or in ~/.local/bin. Run ./install.sh from the repo to build and install Transcrpt Studio."
                    .to_string(),
            ),
            None,
        )
    })?;
    let mut cmd = std::process::Command::new(&bin);
    if let Some(spec) = args.first() {
        cmd.arg(spec);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut child = cmd.spawn().map_err(|e| {
        (
            TranspileError::Toolchain(format!(
                "Failed to launch {}: {e}",
                bin.display()
            )),
            None,
        )
    })?;
    let _ = child.try_wait();
    println!("Launched Transcrpt Studio ({})", bin.display());
    Ok(())
}