use regex::Regex;
use std::path::{Path, PathBuf};

use crate::diagnostic::TranspileError;
use crate::spec::{
    data_specs_dir, discover_specs, normalize_ext, resolve_spec_path, starter_spec_template,
    user_specs_dir, LangSpec, UserConfig,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecOrigin {
    Local,
    User,
    Bundled,
    Other,
}

impl SpecOrigin {
    pub fn label(&self) -> &'static str {
        match self {
            SpecOrigin::Local => "local",
            SpecOrigin::User => "user",
            SpecOrigin::Bundled => "bundled",
            SpecOrigin::Other => "custom",
        }
    }
}

pub fn classify_origin(path: &Path) -> SpecOrigin {
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if let Some(u) = user_specs_dir() {
        let cu = u.canonicalize().unwrap_or(u);
        if canon.starts_with(&cu) {
            return SpecOrigin::User;
        }
    }
    if let Some(d) = data_specs_dir() {
        let cd = d.canonicalize().unwrap_or(d);
        if canon.starts_with(&cd) {
            return SpecOrigin::Bundled;
        }
    }
    let local = PathBuf::from("specs");
    if let Ok(cl) = local.canonicalize() {
        if canon.starts_with(&cl) {
            return SpecOrigin::Local;
        }
    }
    SpecOrigin::Other
}

fn require_user_specs_dir() -> Result<PathBuf, TranspileError> {
    let dir = user_specs_dir().ok_or_else(|| {
        TranspileError::Io("Could not determine user config/specs directory".to_string())
    })?;
    std::fs::create_dir_all(&dir).map_err(|e| {
        TranspileError::Io(format!(
            "Failed to create specs dir '{}': {e}",
            dir.display()
        ))
    })?;
    Ok(dir)
}

fn validate_spec_name(name: &str) -> Result<(), TranspileError> {
    let clean = name.trim();
    if clean.is_empty()
        || clean.contains('/')
        || clean.contains('\\')
        || clean == "."
        || clean == ".."
    {
        return Err(TranspileError::Spec(format!(
            "Invalid spec name '{name}'"
        )));
    }
    Ok(())
}

fn copy_prelude_if_needed(
    spec: &LangSpec,
    src_dir: &Path,
    dest_dir: &Path,
) -> Result<(), TranspileError> {
    if let Some(rel) = &spec.emit.prelude_file {
        if !rel.is_empty() {
            let src_prelude = src_dir.join(rel);
            if src_prelude.is_file() {
                let dest_prelude = dest_dir.join(rel);
                if let Some(parent) = dest_prelude.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        TranspileError::Io(format!("Failed to create prelude dir: {e}"))
                    })?;
                }
                std::fs::copy(&src_prelude, &dest_prelude).map_err(|e| {
                    TranspileError::Io(format!(
                        "Failed to copy prelude '{}' -> '{}': {e}",
                        src_prelude.display(),
                        dest_prelude.display()
                    ))
                })?;
            }
        }
    }
    Ok(())
}

pub fn add_spec(
    src_path: &Path,
    alias: Option<&str>,
    force: bool,
) -> Result<PathBuf, TranspileError> {
    let spec = LangSpec::from_file(src_path)?;
    let raw_name = alias.unwrap_or_else(|| {
        src_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("custom")
    });
    let stem = raw_name.strip_suffix(".toml").unwrap_or(raw_name);
    validate_spec_name(stem)?;

    let dest_dir = require_user_specs_dir()?;
    let dest_path = dest_dir.join(format!("{stem}.toml"));
    if dest_path.exists() && !force {
        return Err(TranspileError::Io(format!(
            "Spec '{}' already exists at '{}'. Pass --force to overwrite.",
            stem,
            dest_path.display()
        )));
    }

    let content = std::fs::read_to_string(src_path).map_err(|e| {
        TranspileError::Io(format!("Failed to read '{}': {e}", src_path.display()))
    })?;
    std::fs::write(&dest_path, content).map_err(|e| {
        TranspileError::Io(format!("Failed to write '{}': {e}", dest_path.display()))
    })?;

    let src_dir = src_path.parent().unwrap_or_else(|| Path::new("."));
    copy_prelude_if_needed(&spec, src_dir, &dest_dir)?;

    Ok(dest_path)
}

pub fn new_spec(
    name: &str,
    extends: Option<&str>,
    source_ext: Option<&str>,
    target_ext: Option<&str>,
    force: bool,
) -> Result<PathBuf, TranspileError> {
    let stem = name.strip_suffix(".toml").unwrap_or(name);
    validate_spec_name(stem)?;

    let dest_dir = require_user_specs_dir()?;
    let dest_path = dest_dir.join(format!("{stem}.toml"));
    if dest_path.exists() && !force {
        return Err(TranspileError::Io(format!(
            "Spec '{}' already exists at '{}'. Pass --force to overwrite.",
            stem,
            dest_path.display()
        )));
    }

    let content = if let Some(base_arg) = extends {
        let base_path = resolve_spec_path(base_arg)?;
        let base_spec = LangSpec::from_file(&base_path)?;
        let src_ext = source_ext
            .map(normalize_ext)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| base_spec.meta.source_ext.clone());
        let tgt_ext = target_ext
            .map(normalize_ext)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| base_spec.meta.target_ext.clone());
        let base_ref = base_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(base_arg);

        format!(
            r#"extends = "{base_ref}"

[meta]
name = "{stem}"
version = "0.1.0"
source_ext = "{src_ext}"
target_ext = "{tgt_ext}"
description = "Custom language '{stem}' extending '{base_arg}'"

# Override any [lexer], [grammar], [emit], or [toolchain] settings below.
"#
        )
    } else {
        let mut tpl = starter_spec_template(stem);
        if let Some(se) = source_ext.map(normalize_ext).filter(|s| !s.is_empty()) {
            tpl = tpl.replace(&format!("source_ext = \".{stem}\""), &format!("source_ext = \"{se}\""));
        }
        if let Some(te) = target_ext.map(normalize_ext).filter(|s| !s.is_empty()) {
            tpl = tpl.replace("target_ext = \".rs\"", &format!("target_ext = \"{te}\""));
        }
        tpl
    };

    std::fs::write(&dest_path, content).map_err(|e| {
        TranspileError::Io(format!("Failed to write '{}': {e}", dest_path.display()))
    })?;
    // Validate what we just wrote
    LangSpec::from_file(&dest_path)?;
    Ok(dest_path)
}

pub fn clone_spec(
    existing: &str,
    new_name: &str,
    force: bool,
) -> Result<PathBuf, TranspileError> {
    let stem = new_name.strip_suffix(".toml").unwrap_or(new_name);
    validate_spec_name(stem)?;

    let src_path = resolve_spec_path(existing)?;
    let spec = LangSpec::from_file(&src_path)?;
    let dest_dir = require_user_specs_dir()?;
    let dest_path = dest_dir.join(format!("{stem}.toml"));
    if dest_path.exists() && !force {
        return Err(TranspileError::Io(format!(
            "Spec '{}' already exists at '{}'. Pass --force to overwrite.",
            stem,
            dest_path.display()
        )));
    }

    let raw = std::fs::read_to_string(&src_path).map_err(|e| {
        TranspileError::Io(format!("Failed to read '{}': {e}", src_path.display()))
    })?;
    let name_re = Regex::new(r#"(?m)^(\s*name\s*=\s*")[^"]*(")"#).unwrap();
    let updated = name_re.replace(&raw, format!("${{1}}{stem}${{2}}")).to_string();

    std::fs::write(&dest_path, updated).map_err(|e| {
        TranspileError::Io(format!("Failed to write '{}': {e}", dest_path.display()))
    })?;

    let src_dir = src_path.parent().unwrap_or_else(|| Path::new("."));
    copy_prelude_if_needed(&spec, src_dir, &dest_dir)?;
    LangSpec::from_file(&dest_path)?;
    Ok(dest_path)
}

pub fn remove_spec(name: &str) -> Result<PathBuf, TranspileError> {
    let stem = name.strip_suffix(".toml").unwrap_or(name);
    validate_spec_name(stem)?;

    let user_dir = user_specs_dir().ok_or_else(|| {
        TranspileError::Io("Could not determine user specs directory".to_string())
    })?;
    let user_path = user_dir.join(format!("{stem}.toml"));
    if user_path.is_file() {
        std::fs::remove_file(&user_path).map_err(|e| {
            TranspileError::Io(format!("Failed to remove '{}': {e}", user_path.display()))
        })?;
        // Clean up any default pointing to this spec
        let mut cfg = UserConfig::load();
        let before = cfg.defaults.len();
        cfg.defaults.retain(|_, v| v != stem);
        if cfg.defaults.len() != before {
            let _ = cfg.save();
        }
        return Ok(user_path);
    }

    if let Ok(other_path) = resolve_spec_path(stem) {
        return Err(TranspileError::Spec(format!(
            "Spec '{stem}' is at '{}' (not in your user specs folder '{}' and cannot be removed here). Use `transcrpt spec clone {stem} <new_name>` to customize it.",
            other_path.display(),
            user_dir.display()
        )));
    }

    Err(TranspileError::Spec(format!(
        "No user spec named '{stem}' found in '{}'",
        user_dir.display()
    )))
}

pub fn set_default_spec(spec_arg: &str) -> Result<(String, String), TranspileError> {
    let path = resolve_spec_path(spec_arg)?;
    let spec = LangSpec::from_file(&path)?;
    let ext = normalize_ext(&spec.meta.source_ext);
    if ext.is_empty() {
        return Err(TranspileError::Spec(format!(
            "Spec '{}' has no [meta].source_ext defined",
            path.display()
        )));
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(spec_arg)
        .to_string();

    let mut cfg = UserConfig::load();
    cfg.defaults.insert(ext.clone(), stem.clone());
    cfg.save()?;
    Ok((ext, stem))
}

pub fn clear_default_spec(ext: &str) -> Result<bool, TranspileError> {
    let norm = normalize_ext(ext);
    let mut cfg = UserConfig::load();
    let existed = cfg.defaults.remove(&norm).is_some();
    if existed {
        cfg.save()?;
    }
    Ok(existed)
}

pub fn list_specs_with_metadata() -> Vec<(String, PathBuf, SpecOrigin, bool, Result<LangSpec, TranspileError>)> {
    let cfg = UserConfig::load();
    discover_specs()
        .into_iter()
        .map(|(stem, path, res)| {
            let origin = classify_origin(&path);
            let is_default = match &res {
                Ok(spec) => {
                    let norm_ext = normalize_ext(&spec.meta.source_ext);
                    if let Some(def_name) = cfg.defaults.get(&norm_ext) {
                        def_name == &stem
                    } else {
                        false
                    }
                }
                Err(_) => false,
            };
            (stem, path, origin, is_default, res)
        })
        .collect()
}
