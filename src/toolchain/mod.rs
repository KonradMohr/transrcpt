use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::diagnostic::TranspileError;
use crate::spec::{LangSpec, ProjectToolchainSpec, ToolchainSpec};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub name: String,
    pub spec: String,
}

pub struct CmdContext<'a> {
    pub out_path: &'a Path,
    pub bin_path: &'a Path,
    pub project_dir: &'a Path,
    pub source_dir: &'a Path,
    pub name: &'a str,
    pub dep_flags: &'a [String],
}

pub fn substitute_cmd(cmd: &[String], out_path: &Path, bin_path: &Path) -> Vec<String> {
    let out_str = out_path.to_string_lossy();
    let bin_str = bin_path.to_string_lossy();
    cmd.iter()
        .map(|part| {
            part.replace("{out}", &out_str)
                .replace("{bin}", &bin_str)
                .replace("{exe_ext}", std::env::consts::EXE_SUFFIX)
        })
        .collect()
}

pub fn substitute_cmd_with_ctx(cmd: &[String], ctx: &CmdContext<'_>) -> Vec<String> {
    let out_str = ctx.out_path.to_string_lossy();
    let bin_str = ctx.bin_path.to_string_lossy();
    let proj_str = ctx.project_dir.to_string_lossy();
    let src_dir_str = ctx.source_dir.to_string_lossy();
    let exe_ext = std::env::consts::EXE_SUFFIX;

    let mut result = Vec::with_capacity(cmd.len() + ctx.dep_flags.len());
    for part in cmd {
        if part == "{dep_flags}" {
            result.extend(ctx.dep_flags.iter().cloned());
            continue;
        }
        let expanded = part
            .replace("{out}", &out_str)
            .replace("{bin}", &bin_str)
            .replace("{project_dir}", &proj_str)
            .replace("{source_dir}", &src_dir_str)
            .replace("{name}", ctx.name)
            .replace("{exe_ext}", exe_ext)
            .replace("{dep_flags}", &ctx.dep_flags.join(" "));
        result.push(expanded);
    }
    result
}

pub fn run_command(args: &[String]) -> Result<std::process::Output, TranspileError> {
    run_command_in(args, None)
}

pub fn run_command_in(
    args: &[String],
    cwd: Option<&Path>,
) -> Result<std::process::Output, TranspileError> {
    if args.is_empty() {
        return Err(TranspileError::Toolchain(
            "Empty toolchain command".to_string(),
        ));
    }
    let mut cmd = Command::new(&args[0]);
    cmd.args(&args[1..]);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let output = cmd.output().map_err(|e| {
        TranspileError::Toolchain(format!("Failed to execute '{}': {e}", args[0]))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(TranspileError::Toolchain(format!(
            "Command `{}` failed (exit {:?}):\n{stdout}{stderr}",
            args.join(" "),
            output.status.code()
        )));
    }
    Ok(output)
}

pub fn format_output(
    tc: &ToolchainSpec,
    out_path: &Path,
    bin_path: &Path,
) -> Result<(), TranspileError> {
    if let Some(cmd) = &tc.format {
        if !cmd.is_empty() {
            let args = substitute_cmd(cmd, out_path, bin_path);
            run_command(&args)?;
        }
    }
    Ok(())
}

pub fn compile_output(
    tc: &ToolchainSpec,
    out_path: &Path,
    bin_path: &Path,
) -> Result<(), TranspileError> {
    if let Some(cmd) = &tc.compile {
        if !cmd.is_empty() {
            let args = substitute_cmd(cmd, out_path, bin_path);
            run_command(&args)?;
        }
    }
    Ok(())
}

pub fn run_target(
    tc: &ToolchainSpec,
    out_path: &Path,
    bin_path: &Path,
) -> Result<std::process::Output, TranspileError> {
    let cmd = tc.run.as_ref().ok_or_else(|| {
        TranspileError::Toolchain("No [toolchain].run command configured in spec".to_string())
    })?;
    let args = substitute_cmd(cmd, out_path, bin_path);
    run_command(&args)
}

pub fn workspaces_cache_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg).join("transcrpt").join("workspaces");
    }
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home)
            .join(".cache")
            .join("transcrpt")
            .join("workspaces");
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(local)
            .join("transcrpt")
            .join("workspaces");
    }
    std::env::temp_dir().join("transcrpt_workspaces")
}

pub fn clean_workspaces() -> Result<Option<PathBuf>, TranspileError> {
    let dir = workspaces_cache_dir();
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| {
            TranspileError::Io(format!(
                "Failed to remove workspace cache '{}': {e}",
                dir.display()
            ))
        })?;
        Ok(Some(dir))
    } else {
        Ok(None)
    }
}

pub fn parse_dependencies(
    spec: &LangSpec,
    source: &str,
    source_path: Option<&Path>,
) -> Result<Vec<Dependency>, TranspileError> {
    let mut merged: BTreeMap<String, String> = BTreeMap::new();

    // 1. Spec-level default dependencies
    if let Some(proj) = &spec.toolchain.project {
        for (name, dep_spec) in &proj.default_deps {
            merged.insert(name.clone(), dep_spec.clone());
        }
    }

    // 2. Optional sidecar `transcrpt.toml` (or legacy `transrcpt.toml`) in the source file's directory
    if let Some(src_dir) = source_path.and_then(|p| p.parent()) {
        let primary_cfg = src_dir.join("transcrpt.toml");
        let legacy_cfg = src_dir.join("transrcpt.toml");
        let project_cfg = if primary_cfg.is_file() {
            primary_cfg
        } else {
            legacy_cfg
        };
        if project_cfg.is_file() {
            let content = std::fs::read_to_string(&project_cfg).map_err(|e| {
                TranspileError::Io(format!(
                    "Failed to read '{}': {e}",
                    project_cfg.display()
                ))
            })?;
            let val: toml::Value = toml::from_str(&content).map_err(|e| {
                TranspileError::Spec(format!(
                    "Invalid TOML in '{}': {e}",
                    project_cfg.display()
                ))
            })?;
            if let Some(deps_tbl) = val.get("dependencies").and_then(|v| v.as_table()) {
                for (name, dep_val) in deps_tbl {
                    let spec_str = match dep_val {
                        toml::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    merged.insert(name.clone(), spec_str);
                }
            }
        }
    }

    // 3. Inline leading comment directives (e.g. `# dep: serde = "1.0"`)
    let directive = spec.toolchain.dep_directive_str();
    let comment_prefixes: Vec<&str> = if spec.lexer.line_comments.is_empty() {
        vec!["#"]
    } else {
        spec.lexer.line_comments.iter().map(|s| s.as_str()).collect()
    };

    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("#!") {
            continue;
        }
        let Some(after_comment) = comment_prefixes
            .iter()
            .find_map(|prefix| trimmed.strip_prefix(prefix))
        else {
            break;
        };
        let body = after_comment.trim_start();
        if let Some(rest) = body.strip_prefix(directive) {
            let entry = rest.trim();
            if entry.is_empty() {
                continue;
            }
            let (name, dep_spec) = if let Some((k, v)) = entry.split_once('=') {
                (k.trim(), v.trim())
            } else if let Some(ws) = entry.find(char::is_whitespace) {
                (entry[..ws].trim(), entry[ws..].trim())
            } else {
                (entry, "")
            };
            if !name.is_empty() {
                merged.insert(name.to_string(), dep_spec.to_string());
            }
        }
    }

    Ok(merged
        .into_iter()
        .map(|(name, spec)| Dependency { name, spec })
        .collect())
}

pub fn build_source(
    spec: &LangSpec,
    source: &str,
    source_path: &Path,
    emitted: &str,
    bin_path: &Path,
) -> Result<PathBuf, TranspileError> {
    let deps = parse_dependencies(spec, source, Some(source_path))?;
    let abs_source = absolutize_path(source_path)?;
    let source_dir = abs_source
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let abs_bin = absolutize_path(bin_path)?;
    let pkg_name = sanitize_package_name(&abs_source);
    let dep_flags = format_dep_flags(&spec.toolchain, &deps, &source_dir);

    if let Some(proj) = active_project_spec(&spec.toolchain, &deps) {
        let ws = prepare_project_workspace(
            spec,
            proj,
            &abs_source,
            &source_dir,
            &pkg_name,
            emitted,
            &deps,
            &dep_flags,
        )?;
        let ctx = CmdContext {
            out_path: &ws.out_file,
            bin_path: &abs_bin,
            project_dir: &ws.project_dir,
            source_dir: &source_dir,
            name: &pkg_name,
            dep_flags: &dep_flags,
        };
        run_opt_cmd(
            proj.format.as_ref().or(spec.toolchain.format.as_ref()),
            &ctx,
            Some(&ws.project_dir),
        )?;
        run_opt_cmd(proj.compile.as_ref(), &ctx, Some(&ws.project_dir))
            .map_err(|e| attach_source_map_hint(e, source_path, source, emitted))?;

        if let Some(out_bin_tpl) = &proj.output_bin {
            let expanded = substitute_cmd_with_ctx(&[out_bin_tpl.clone()], &ctx);
            let raw_produced = PathBuf::from(&expanded[0]);
            let produced = if raw_produced.is_absolute() {
                raw_produced
            } else {
                ws.project_dir.join(raw_produced)
            };
            copy_artifact(&produced, &abs_bin)?;
        } else if proj.compile.as_ref().is_none_or(|c| c.is_empty()) {
            copy_artifact(&ws.out_file, &abs_bin)?;
        }
        return Ok(abs_bin);
    }

    let work = TempWorkdir::new("transcrpt_build")?;
    let ext = if spec.meta.target_ext.is_empty() {
        ".out"
    } else {
        &spec.meta.target_ext
    };
    let out_file = work.dir.join(format!("output{ext}"));
    std::fs::write(&out_file, emitted)
        .map_err(|e| TranspileError::Io(format!("Failed to write '{}': {e}", out_file.display())))?;

    let ctx = CmdContext {
        out_path: &out_file,
        bin_path: &abs_bin,
        project_dir: &work.dir,
        source_dir: &source_dir,
        name: &pkg_name,
        dep_flags: &dep_flags,
    };
    run_opt_cmd(spec.toolchain.format.as_ref(), &ctx, None)?;
    run_opt_cmd(spec.toolchain.compile.as_ref(), &ctx, None)
        .map_err(|e| attach_source_map_hint(e, source_path, source, emitted))?;
    if spec.toolchain.compile.as_ref().is_none_or(|c| c.is_empty()) {
        copy_artifact(&out_file, &abs_bin)?;
    }
    Ok(abs_bin)
}

pub fn run_source(
    spec: &LangSpec,
    source: &str,
    source_path: &Path,
    emitted: &str,
) -> Result<std::process::Output, TranspileError> {
    let deps = parse_dependencies(spec, source, Some(source_path))?;
    let abs_source = absolutize_path(source_path)?;
    let source_dir = abs_source
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let pkg_name = sanitize_package_name(&abs_source);
    let dep_flags = format_dep_flags(&spec.toolchain, &deps, &source_dir);

    if let Some(proj) = active_project_spec(&spec.toolchain, &deps) {
        let ws = prepare_project_workspace(
            spec,
            proj,
            &abs_source,
            &source_dir,
            &pkg_name,
            emitted,
            &deps,
            &dep_flags,
        )?;
        let bin_file = ws
            .project_dir
            .join(format!("{pkg_name}{}", std::env::consts::EXE_SUFFIX));
        let ctx = CmdContext {
            out_path: &ws.out_file,
            bin_path: &bin_file,
            project_dir: &ws.project_dir,
            source_dir: &source_dir,
            name: &pkg_name,
            dep_flags: &dep_flags,
        };
        run_opt_cmd(
            proj.format.as_ref().or(spec.toolchain.format.as_ref()),
            &ctx,
            Some(&ws.project_dir),
        )?;
        run_opt_cmd(proj.compile.as_ref(), &ctx, Some(&ws.project_dir))
            .map_err(|e| attach_source_map_hint(e, source_path, source, emitted))?;

        let run_cmd = proj
            .run
            .as_ref()
            .or(spec.toolchain.run.as_ref())
            .ok_or_else(|| {
                TranspileError::Toolchain(
                    "No [toolchain.project].run or [toolchain].run command configured in spec"
                        .to_string(),
                )
            })?;
        let args = substitute_cmd_with_ctx(run_cmd, &ctx);
        return run_command_in(&args, None)
            .map_err(|e| attach_source_map_hint(e, source_path, source, emitted));
    }

    let work = TempWorkdir::new("transcrpt_run")?;
    let ext = if spec.meta.target_ext.is_empty() {
        ".out"
    } else {
        &spec.meta.target_ext
    };
    let out_file = work.dir.join(format!("output{ext}"));
    let bin_file = work
        .dir
        .join(format!("program{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&out_file, emitted)
        .map_err(|e| TranspileError::Io(format!("Failed to write '{}': {e}", out_file.display())))?;

    let ctx = CmdContext {
        out_path: &out_file,
        bin_path: &bin_file,
        project_dir: &work.dir,
        source_dir: &source_dir,
        name: &pkg_name,
        dep_flags: &dep_flags,
    };
    run_opt_cmd(spec.toolchain.format.as_ref(), &ctx, None)?;
    run_opt_cmd(spec.toolchain.compile.as_ref(), &ctx, None)
        .map_err(|e| attach_source_map_hint(e, source_path, source, emitted))?;
    let run_cmd = spec.toolchain.run.as_ref().ok_or_else(|| {
        TranspileError::Toolchain("No [toolchain].run command configured in spec".to_string())
    })?;
    let args = substitute_cmd_with_ctx(run_cmd, &ctx);
    run_command_in(&args, None)
        .map_err(|e| attach_source_map_hint(e, source_path, source, emitted))
}

fn attach_source_map_hint(
    err: TranspileError,
    source_path: &Path,
    source: &str,
    emitted: &str,
) -> TranspileError {
    let TranspileError::Toolchain(mut msg) = err else {
        return err;
    };
    let Some(gen_line_num) = extract_error_line(&msg) else {
        return TranspileError::Toolchain(msg);
    };
    let emitted_lines: Vec<&str> = emitted.lines().collect();
    let Some(gen_line) = gen_line_num
        .checked_sub(1)
        .and_then(|idx| emitted_lines.get(idx))
        .map(|s| s.trim())
    else {
        return TranspileError::Toolchain(msg);
    };
    if gen_line.is_empty() {
        return TranspileError::Toolchain(msg);
    }

    let gen_tokens = extract_line_tokens(gen_line);
    if gen_tokens.is_empty() {
        return TranspileError::Toolchain(msg);
    }

    let mut best_line: Option<(usize, usize, &str)> = None;
    for (idx, src_line) in source.lines().enumerate() {
        let trimmed = src_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut score = 0usize;
        for tok in &gen_tokens {
            if trimmed.contains(tok.as_str()) {
                score += if tok.len() >= 4 { 2 } else { 1 };
            }
        }
        if score > 0
            && best_line
                .as_ref()
                .is_none_or(|(_, best_score, _)| score > *best_score)
        {
            best_line = Some((idx + 1, score, trimmed));
        }
    }

    if let Some((src_line_num, _, src_text)) = best_line {
        msg.push_str(&format!(
            "\nSource mapping hint: generated line {gen_line_num} likely came from {}:{src_line_num}: {src_text}",
            source_path.display()
        ));
    }
    TranspileError::Toolchain(msg)
}

fn extract_error_line(msg: &str) -> Option<usize> {
    let re = regex::Regex::new(r"(?::(\d+):|\bline\s+(\d+)\b)").ok()?;
    let caps = re.captures(msg)?;
    let m = caps.get(1).or_else(|| caps.get(2))?;
    m.as_str().parse::<usize>().ok()
}

fn extract_line_tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in line.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else if !cur.is_empty() {
            if cur.len() >= 2 && !is_common_target_kw(&cur) && !out.contains(&cur) {
                out.push(cur.clone());
            }
            cur.clear();
        }
    }
    if cur.len() >= 2 && !is_common_target_kw(&cur) && !out.contains(&cur) {
        out.push(cur);
    }
    out
}

fn is_common_target_kw(tok: &str) -> bool {
    matches!(
        tok,
        "let" | "mut" | "fn" | "return" | "if" | "else" | "for" | "in" | "while" | "pub" | "struct"
            | "impl" | "println" | "format" | "clone" | "to_string" | "String" | "i64" | "f64"
            | "bool" | "const" | "var" | "function" | "console" | "log"
    )
}

struct PreparedWorkspace {
    project_dir: PathBuf,
    out_file: PathBuf,
}

fn active_project_spec<'a>(
    tc: &'a ToolchainSpec,
    deps: &[Dependency],
) -> Option<&'a ProjectToolchainSpec> {
    let proj = tc.project.as_ref()?;
    if !proj.when_deps_only || !deps.is_empty() {
        Some(proj)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn prepare_project_workspace(
    spec: &LangSpec,
    proj: &ProjectToolchainSpec,
    abs_source: &Path,
    source_dir: &Path,
    pkg_name: &str,
    emitted: &str,
    deps: &[Dependency],
    dep_flags: &[String],
) -> Result<PreparedWorkspace, TranspileError> {
    let spec_slug = sanitize_slug(if spec.meta.name.is_empty() {
        "default"
    } else {
        &spec.meta.name
    });
    let key_hash = fnv1a_64(abs_source.to_string_lossy().as_bytes());
    let project_dir = workspaces_cache_dir()
        .join(spec_slug)
        .join(format!("{pkg_name}_{key_hash:016x}"));
    std::fs::create_dir_all(&project_dir).map_err(|e| {
        TranspileError::Io(format!(
            "Failed to create workspace dir '{}': {e}",
            project_dir.display()
        ))
    })?;

    let out_file = project_dir.join(&proj.source_file);
    if let Some(parent) = out_file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            TranspileError::Io(format!(
                "Failed to create source dir '{}': {e}",
                parent.display()
            ))
        })?;
    }

    if let (Some(manifest_rel), Some(manifest_tpl)) = (&proj.manifest_file, &proj.manifest_template)
    {
        let rendered_manifest = render_manifest(
            manifest_tpl,
            proj.dep_template.as_deref(),
            &proj.dep_sep,
            pkg_name,
            &proj.source_file,
            source_dir,
            deps,
        );
        let manifest_path = project_dir.join(manifest_rel);
        let hash_path = project_dir.join(".manifest.hash");
        let new_hash = format!("{:016x}", fnv1a_64(rendered_manifest.as_bytes()));
        let existing_hash = std::fs::read_to_string(&hash_path).ok();
        let manifest_changed = !manifest_path.exists()
            || existing_hash.as_deref().map(str::trim) != Some(new_hash.as_str());

        if manifest_changed {
            if let Some(parent) = manifest_path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    TranspileError::Io(format!(
                        "Failed to create manifest dir '{}': {e}",
                        parent.display()
                    ))
                })?;
            }
            std::fs::write(&manifest_path, &rendered_manifest).map_err(|e| {
                TranspileError::Io(format!(
                    "Failed to write manifest '{}': {e}",
                    manifest_path.display()
                ))
            })?;

            // Ensure target source exists before running install tools like `go mod tidy`
            write_if_changed(&out_file, emitted)?;

            let bin_stub = project_dir.join(format!("{pkg_name}{}", std::env::consts::EXE_SUFFIX));
            let ctx = CmdContext {
                out_path: &out_file,
                bin_path: &bin_stub,
                project_dir: &project_dir,
                source_dir,
                name: pkg_name,
                dep_flags,
            };
            run_opt_cmd(proj.install.as_ref(), &ctx, Some(&project_dir))?;

            std::fs::write(&hash_path, &new_hash).map_err(|e| {
                TranspileError::Io(format!(
                    "Failed to write manifest hash '{}': {e}",
                    hash_path.display()
                ))
            })?;
        }
    }

    write_if_changed(&out_file, emitted)?;
    Ok(PreparedWorkspace {
        project_dir,
        out_file,
    })
}

fn run_opt_cmd(
    cmd: Option<&Vec<String>>,
    ctx: &CmdContext<'_>,
    cwd: Option<&Path>,
) -> Result<(), TranspileError> {
    if let Some(parts) = cmd {
        if !parts.is_empty() {
            let args = substitute_cmd_with_ctx(parts, ctx);
            if !args.is_empty() {
                run_command_in(&args, cwd)?;
            }
        }
    }
    Ok(())
}

fn render_manifest(
    manifest_tpl: &str,
    dep_tpl: Option<&str>,
    dep_sep: &str,
    pkg_name: &str,
    source_file: &str,
    source_dir: &Path,
    deps: &[Dependency],
) -> String {
    let source_dir_str = source_dir.to_string_lossy();
    let mut rendered_deps = Vec::with_capacity(deps.len());
    for dep in deps {
        let expanded_spec = dep.spec.replace("{source_dir}", &source_dir_str);
        let toml_spec = format_toml_spec(&expanded_spec);
        let unquoted = unquote_spec(&expanded_spec);
        let line = if let Some(tpl) = dep_tpl {
            render_placeholders(
                tpl,
                &[
                    ("name", &dep.name),
                    ("spec", &expanded_spec),
                    ("toml_spec", &toml_spec),
                    ("unquoted_spec", &unquoted),
                    ("source_dir", &source_dir_str),
                ],
            )
        } else if expanded_spec.is_empty() {
            dep.name.clone()
        } else {
            format!("{} = {}", dep.name, expanded_spec)
        };
        rendered_deps.push(line);
    }
    let deps_block = rendered_deps.join(dep_sep);
    render_placeholders(
        manifest_tpl,
        &[
            ("name", pkg_name),
            ("source_file", source_file),
            ("deps", &deps_block),
            ("source_dir", &source_dir_str),
        ],
    )
}

fn format_dep_flags(tc: &ToolchainSpec, deps: &[Dependency], source_dir: &Path) -> Vec<String> {
    let Some(tpl) = &tc.dep_flag_template else {
        return Vec::new();
    };
    let source_dir_str = source_dir.to_string_lossy();
    deps.iter()
        .map(|dep| {
            let expanded_spec = dep.spec.replace("{source_dir}", &source_dir_str);
            let unquoted = unquote_spec(&expanded_spec);
            render_placeholders(
                tpl,
                &[
                    ("name", &dep.name),
                    ("spec", &expanded_spec),
                    ("unquoted_spec", &unquoted),
                    ("source_dir", &source_dir_str),
                ],
            )
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn render_placeholders(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut pos = 0usize;
    while let Some(rel_start) = template[pos..].find("{{") {
        let start = pos + rel_start;
        out.push_str(&template[pos..start]);
        let after_open = start + 2;
        let Some(rel_end) = template[after_open..].find("}}") else {
            out.push_str(&template[start..]);
            return out;
        };
        let end = after_open + rel_end;
        let key = template[after_open..end].trim();
        if let Some((_, val)) = vars.iter().find(|(k, _)| *k == key) {
            out.push_str(val);
        } else {
            out.push_str(&template[start..end + 2]);
        }
        pos = end + 2;
    }
    out.push_str(&template[pos..]);
    out
}

fn format_toml_spec(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return "\"*\"".to_string();
    }
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
        || (t.starts_with('{') && t.ends_with('}'))
        || (t.starts_with('[') && t.ends_with(']'))
    {
        t.to_string()
    } else {
        format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn unquote_spec(raw: &str) -> String {
    let t = raw.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

fn write_if_changed(path: &Path, content: &str) -> Result<(), TranspileError> {
    if std::fs::read_to_string(path).ok().as_deref() == Some(content) {
        return Ok(());
    }
    std::fs::write(path, content)
        .map_err(|e| TranspileError::Io(format!("Failed to write '{}': {e}", path.display())))
}

fn copy_artifact(src: &Path, dst: &Path) -> Result<(), TranspileError> {
    if let Some(parent) = dst.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| {
            TranspileError::Io(format!(
                "Failed to create output dir '{}': {e}",
                parent.display()
            ))
        })?;
    }
    std::fs::copy(src, dst).map_err(|e| {
        TranspileError::Io(format!(
            "Failed to copy artifact '{}' to '{}': {e}",
            src.display(),
            dst.display()
        ))
    })?;
    Ok(())
}

fn absolutize_path(path: &Path) -> Result<PathBuf, TranspileError> {
    if let Ok(canon) = path.canonicalize() {
        return Ok(canon);
    }
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    let cwd = std::env::current_dir()
        .map_err(|e| TranspileError::Io(format!("Failed to get current directory: {e}")))?;
    Ok(cwd.join(path))
}

fn sanitize_package_name(source_path: &Path) -> String {
    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("app");
    let mut cleaned = sanitize_slug(stem);
    if cleaned.is_empty() {
        cleaned = "app".to_string();
    }
    if cleaned.as_bytes()[0].is_ascii_digit() {
        cleaned.insert_str(0, "p_");
    }
    cleaned
}

fn sanitize_slug(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub struct TempWorkdir {
    pub dir: PathBuf,
}

impl TempWorkdir {
    pub fn new(prefix: &str) -> Result<Self, TranspileError> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| {
            TranspileError::Io(format!(
                "Failed to create temp dir '{}': {e}",
                dir.display()
            ))
        })?;
        Ok(Self { dir })
    }
}

impl Drop for TempWorkdir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}