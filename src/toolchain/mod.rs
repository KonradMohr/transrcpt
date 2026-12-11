use std::path::{Path, PathBuf};
use std::process::Command;

use crate::diagnostic::TranspileError;
use crate::spec::ToolchainSpec;

pub fn substitute_cmd(cmd: &[String], out_path: &Path, bin_path: &Path) -> Vec<String> {
    let out_str = out_path.to_string_lossy();
    let bin_str = bin_path.to_string_lossy();
    cmd.iter()
        .map(|part| part.replace("{out}", &out_str).replace("{bin}", &bin_str))
        .collect()
}

pub fn run_command(args: &[String]) -> Result<std::process::Output, TranspileError> {
    if args.is_empty() {
        return Err(TranspileError::Toolchain("Empty toolchain command".to_string()));
    }
    let output = Command::new(&args[0])
        .args(&args[1..])
        .output()
        .map_err(|e| {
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

pub fn format_output(tc: &ToolchainSpec, out_path: &Path, bin_path: &Path) -> Result<(), TranspileError> {
    if let Some(cmd) = &tc.format {
        if !cmd.is_empty() {
            let args = substitute_cmd(cmd, out_path, bin_path);
            run_command(&args)?;
        }
    }
    Ok(())
}

pub fn compile_output(tc: &ToolchainSpec, out_path: &Path, bin_path: &Path) -> Result<(), TranspileError> {
    if let Some(cmd) = &tc.compile {
        if !cmd.is_empty() {
            let args = substitute_cmd(cmd, out_path, bin_path);
            run_command(&args)?;
        }
    }
    Ok(())
}

pub fn run_target(tc: &ToolchainSpec, out_path: &Path, bin_path: &Path) -> Result<std::process::Output, TranspileError> {
    let cmd = tc.run.as_ref().ok_or_else(|| {
        TranspileError::Toolchain("No [toolchain].run command configured in spec".to_string())
    })?;
    let args = substitute_cmd(cmd, out_path, bin_path);
    run_command(&args)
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
