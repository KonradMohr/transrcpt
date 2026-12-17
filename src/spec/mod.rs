pub mod manager;
pub mod sugar;

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use crate::diagnostic::TranspileError;

#[derive(Debug, Clone, Deserialize, Default)]
pub struct LangSpec {
    #[serde(default)]
    pub extends: Option<String>,
    #[serde(default)]
    pub meta: MetaSpec,
    #[serde(default)]
    pub lexer: LexerSpec,
    #[serde(default)]
    pub grammar: GrammarSpec,
    #[serde(default)]
    pub transforms: Vec<TransformSpec>,
    #[serde(default)]
    pub emit: EmitSpec,
    #[serde(default)]
    pub toolchain: ToolchainSpec,
    #[serde(default)]
    pub tests: Vec<SpecTest>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct SpecTest {
    pub name: String,
    pub input: String,
    #[serde(default)]
    pub expect_emit: Option<String>,
    #[serde(default)]
    pub expect_stdout: Option<String>,
    #[serde(default)]
    pub expect_error: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct MetaSpec {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub source_ext: String,
    #[serde(default)]
    pub target_ext: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlockStyle {
    Indent,
    Braces,
    Keywords,
    #[default]
    None,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BlockCommentSpec {
    pub open: String,
    pub close: String,
    #[serde(default)]
    pub nested: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StringSpec {
    pub kind: String,
    pub open: String,
    pub close: String,
    #[serde(default)]
    pub escape: Option<String>,
    #[serde(default)]
    pub multiline: bool,
    #[serde(default)]
    pub raw: bool,
    #[serde(default)]
    pub interpolated: bool,
    #[serde(default)]
    pub interp_open: Option<String>,
    #[serde(default)]
    pub interp_close: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TokenPattern {
    pub kind: String,
    pub pattern: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LexerSpec {
    #[serde(default)]
    pub block_style: BlockStyle,
    #[serde(default)]
    pub indent_suppress_delimiters: Vec<[String; 2]>,
    #[serde(default)]
    pub significant_newlines: Option<bool>,
    #[serde(default)]
    pub line_comments: Vec<String>,
    #[serde(default)]
    pub block_comments: Vec<BlockCommentSpec>,
    #[serde(default)]
    pub strings: Vec<StringSpec>,
    #[serde(default)]
    pub numbers: Vec<TokenPattern>,
    #[serde(default = "default_ident_pattern")]
    pub ident_pattern: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub symbols: Vec<String>,
    #[serde(default)]
    pub extra_tokens: Vec<TokenPattern>,
}

fn default_ident_pattern() -> String {
    "[A-Za-z_][A-Za-z0-9_]*".to_string()
}

impl Default for LexerSpec {
    fn default() -> Self {
        Self {
            block_style: BlockStyle::None,
            indent_suppress_delimiters: Vec::new(),
            significant_newlines: None,
            line_comments: Vec::new(),
            block_comments: Vec::new(),
            strings: Vec::new(),
            numbers: Vec::new(),
            ident_pattern: default_ident_pattern(),
            keywords: Vec::new(),
            symbols: Vec::new(),
            extra_tokens: Vec::new(),
        }
    }
}

impl LexerSpec {
    pub fn has_significant_newlines(&self) -> bool {
        self.significant_newlines
            .unwrap_or(self.block_style == BlockStyle::Indent)
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct GrammarSpec {
    #[serde(default = "default_entry")]
    pub entry: String,
    #[serde(default)]
    pub rules: BTreeMap<String, RuleDef>,
    #[serde(default)]
    pub expressions: Option<ExprSpec>,
}

fn default_entry() -> String {
    "program".to_string()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum RuleDef {
    Inline(String),
    Detailed {
        pattern: String,
        #[serde(default)]
        node: Option<String>,
        #[serde(default)]
        transparent: bool,
        #[serde(default)]
        label: Option<String>,
    },
}

impl RuleDef {
    pub fn pattern(&self) -> &str {
        match self {
            RuleDef::Inline(p) => p,
            RuleDef::Detailed { pattern, .. } => pattern,
        }
    }

    pub fn node_name<'a>(&'a self, rule_name: &'a str) -> &'a str {
        match self {
            RuleDef::Inline(_) => rule_name,
            RuleDef::Detailed { node, .. } => node.as_deref().unwrap_or(rule_name),
        }
    }

    pub fn is_transparent(&self) -> bool {
        match self {
            RuleDef::Inline(_) => false,
            RuleDef::Detailed { transparent, .. } => *transparent,
        }
    }

    pub fn label(&self) -> Option<&str> {
        match self {
            RuleDef::Inline(_) => None,
            RuleDef::Detailed { label, .. } => label.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ExprSpec {
    #[serde(default = "default_expr_rule_name")]
    pub rule_name: String,
    #[serde(default)]
    pub atoms: Vec<String>,
    #[serde(default)]
    pub prefix: Vec<PrefixOpSpec>,
    #[serde(default)]
    pub infix: Vec<InfixOpSpec>,
    #[serde(default)]
    pub chained_comparisons: Option<ChainedCmpSpec>,
    #[serde(default)]
    pub postfix: Vec<PostfixOpSpec>,
    #[serde(default)]
    pub ternary: Option<TernarySpec>,
}

fn default_expr_rule_name() -> String {
    "expr".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct PrefixOpSpec {
    pub op: String,
    pub prec: u8,
    #[serde(default = "default_unary_node")]
    pub node: String,
}

fn default_unary_node() -> String {
    "UnaryOp".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct InfixOpSpec {
    pub op: String,
    pub prec: u8,
    #[serde(default = "default_assoc")]
    pub assoc: String,
    #[serde(default = "default_bin_node")]
    pub node: String,
}

fn default_assoc() -> String {
    "left".to_string()
}

fn default_bin_node() -> String {
    "BinOp".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChainedCmpSpec {
    pub ops: Vec<String>,
    pub prec: u8,
    #[serde(default = "default_chain_node")]
    pub node: String,
}

fn default_chain_node() -> String {
    "CompareChain".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct PostfixOpSpec {
    pub kind: String, // "call" | "index" | "slice" | "attr" | "method_call"
    pub prec: u8,
    #[serde(default)]
    pub open: String,
    #[serde(default)]
    pub close: String,
    #[serde(default)]
    pub sep: String,
    #[serde(default)]
    pub op: String,
    pub node: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TernarySpec {
    pub style: String, // "python" | "c"
    pub op1: String,
    pub op2: String,
    pub prec: u8,
    #[serde(default = "default_ternary_node")]
    pub node: String,
}

fn default_ternary_node() -> String {
    "Ternary".to_string()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TransformSpec {
    DesugarChain {
        target_node: String,
        combine_op: String,
        #[serde(default = "default_bin_node")]
        bin_node: String,
    },
    RewriteIdentInNode {
        target_node: String,
        #[serde(default)]
        when_field_eq: Option<(String, String)>,
        from: String,
        to: String,
    },
    StripFirstParam {
        target_node: String,
        param_field: String,
        name_field: String,
        param_name: String,
    },
    RenameNode {
        from_kind: String,
        to_kind: String,
        #[serde(default)]
        when_field_eq: Option<(String, String)>,
    },
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ScopeMode {
    #[default]
    Block,
    Function,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EmitSpec {
    #[serde(default)]
    pub scope_mode: ScopeMode,
    #[serde(default = "default_sections")]
    pub sections: Vec<String>,
    #[serde(default = "default_main_section")]
    pub default_section: String,
    #[serde(default)]
    pub prelude: Option<String>,
    #[serde(default)]
    pub prelude_file: Option<String>,
    #[serde(default)]
    pub prelude_files: Vec<String>,
    #[serde(default = "default_file_template")]
    pub file_template: String,
    #[serde(default)]
    pub types: BTreeMap<String, String>,
    #[serde(default)]
    pub operators: BTreeMap<String, String>,
    #[serde(default)]
    pub builtins: BTreeMap<String, String>,
    #[serde(default)]
    pub methods: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "deserialize_emit_rules")]
    pub rules: BTreeMap<String, Vec<EmitRule>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum EmitRuleEntry {
    Shorthand(String),
    Single(EmitRule),
    Multi(Vec<EmitRule>),
}

fn deserialize_emit_rules<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, Vec<EmitRule>>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = BTreeMap::<String, EmitRuleEntry>::deserialize(deserializer)?;
    let mut out = BTreeMap::new();
    for (k, entry) in raw {
        let list = match entry {
            EmitRuleEntry::Shorthand(tpl) => vec![EmitRule {
                when: None,
                section: None,
                scope: None,
                define: None,
                define_type: None,
                define_list: None,
                context: None,
                template: tpl,
            }],
            EmitRuleEntry::Single(r) => vec![r],
            EmitRuleEntry::Multi(v) => v,
        };
        out.insert(k, list);
    }
    Ok(out)
}

fn default_sections() -> Vec<String> {
    vec!["main".to_string()]
}

fn default_main_section() -> String {
    "main".to_string()
}

fn default_file_template() -> String {
    "{{ sections.main }}".to_string()
}

impl Default for EmitSpec {
    fn default() -> Self {
        Self {
            scope_mode: ScopeMode::Block,
            sections: default_sections(),
            default_section: default_main_section(),
            prelude: None,
            prelude_file: None,
            prelude_files: Vec::new(),
            file_template: default_file_template(),
            types: BTreeMap::new(),
            operators: BTreeMap::new(),
            builtins: BTreeMap::new(),
            methods: BTreeMap::new(),
            rules: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct EmitRule {
    #[serde(default)]
    pub when: Option<String>,
    #[serde(default)]
    pub section: Option<String>,
    #[serde(default)]
    pub scope: Option<String>, // "push" | "function"
    #[serde(default)]
    pub define: Option<String>,
    #[serde(default)]
    pub define_type: Option<String>,
    #[serde(default)]
    pub define_list: Option<String>,
    #[serde(default)]
    pub context: Option<String>,
    pub template: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ToolchainSpec {
    #[serde(default)]
    pub format: Option<Vec<String>>,
    #[serde(default)]
    pub compile: Option<Vec<String>>,
    #[serde(default)]
    pub run: Option<Vec<String>>,
    #[serde(default)]
    pub dep_directive: Option<String>,
    #[serde(default)]
    pub dep_flag_template: Option<String>,
    #[serde(default)]
    pub project: Option<ProjectToolchainSpec>,
}

impl ToolchainSpec {
    pub fn dep_directive_str(&self) -> &str {
        self.dep_directive
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("dep:")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProjectToolchainSpec {
    #[serde(default = "default_true")]
    pub when_deps_only: bool,
    pub source_file: String,
    #[serde(default)]
    pub manifest_file: Option<String>,
    #[serde(default)]
    pub manifest_template: Option<String>,
    #[serde(default)]
    pub dep_template: Option<String>,
    #[serde(default = "default_dep_sep")]
    pub dep_sep: String,
    #[serde(default)]
    pub default_deps: BTreeMap<String, String>,
    #[serde(default)]
    pub install: Option<Vec<String>>,
    #[serde(default)]
    pub format: Option<Vec<String>>,
    #[serde(default)]
    pub compile: Option<Vec<String>>,
    #[serde(default)]
    pub run: Option<Vec<String>>,
    #[serde(default)]
    pub output_bin: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_dep_sep() -> String {
    "\n".to_string()
}

impl LangSpec {
    pub fn from_file(path: &Path) -> Result<Self, TranspileError> {
        let mut visited = HashSet::new();
        Self::from_file_inner(path, &mut visited)
    }

    pub fn from_str_in_dir(content: &str, base_dir: &Path) -> Result<Self, TranspileError> {
        let mut visited = HashSet::new();
        Self::from_str_inner(content, "<buffer>", base_dir, &mut visited)
    }

    fn from_file_inner(
        path: &Path,
        visited: &mut HashSet<std::path::PathBuf>,
    ) -> Result<Self, TranspileError> {
        let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        if !visited.insert(canon) {
            return Err(TranspileError::Spec(format!(
                "Cyclic `extends` detected involving '{}'",
                path.display()
            )));
        }

        let content = std::fs::read_to_string(path).map_err(|e| {
            TranspileError::Io(format!("Failed to read spec '{}': {e}", path.display()))
        })?;
        let spec_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let label = path.display().to_string();
        Self::from_str_inner(&content, &label, spec_dir, visited)
    }

    fn from_str_inner(
        content: &str,
        label: &str,
        spec_dir: &Path,
        visited: &mut HashSet<std::path::PathBuf>,
    ) -> Result<Self, TranspileError> {
        let mut raw_val: toml::Value = toml::from_str(content).map_err(|e| {
            TranspileError::Spec(format!("Invalid TOML in '{label}': {e}"))
        })?;

        // Process optional `include = ["part1.toml", ...]` (base parts merged under this file)
        if let Some(includes) = raw_val
            .get("include")
            .and_then(|v| v.as_array())
            .cloned()
        {
            let mut base = toml::Value::Table(toml::map::Map::new());
            for inc_val in includes {
                if let Some(inc_rel) = inc_val.as_str() {
                    let inc_path = spec_dir.join(inc_rel);
                    let inc_text = std::fs::read_to_string(&inc_path).map_err(|e| {
                        TranspileError::Io(format!(
                            "Failed to read include '{}': {e}",
                            inc_path.display()
                        ))
                    })?;
                    let inc_toml: toml::Value = toml::from_str(&inc_text).map_err(|e| {
                        TranspileError::Spec(format!(
                            "Invalid TOML in '{}': {e}",
                            inc_path.display()
                        ))
                    })?;
                    base = merge_toml_values(base, inc_toml);
                }
            }
            if let Some(tbl) = raw_val.as_table_mut() {
                tbl.remove("include");
            }
            raw_val = merge_toml_values(base, raw_val);
        }

        // If `extends` is present, merge parent raw TOML value with child raw TOML value
        let mut parent_dir: Option<PathBuf> = None;
        let mut merged_val = if let Some(ext_rel) = raw_val.get("extends").and_then(|v| v.as_str()) {
            let local_candidate = spec_dir.join(ext_rel);
            let parent_path = if local_candidate.is_file() {
                local_candidate
            } else {
                resolve_spec_path(ext_rel)?
            };
            parent_dir = parent_path.parent().map(|p| p.to_path_buf());
            let parent_spec = Self::from_file_inner(&parent_path, visited)?;
            // Re-read parent raw TOML to perform deep table merge cleanly
            let parent_content = std::fs::read_to_string(&parent_path).map_err(|e| {
                TranspileError::Io(format!(
                    "Failed to read parent spec '{}': {e}",
                    parent_path.display()
                ))
            })?;
            let parent_val: toml::Value = toml::from_str(&parent_content).map_err(|e| {
                TranspileError::Spec(format!(
                    "Invalid TOML in '{}': {e}",
                    parent_path.display()
                ))
            })?;
            let mut merged = merge_toml_values(parent_val, raw_val);
            if let Some(tbl) = merged.as_table_mut() {
                tbl.remove("extends");
            }
            let _ = parent_spec; // validated parent
            merged
        } else {
            raw_val
        };

        if sugar::is_sugar_spec(&merged_val) {
            merged_val = sugar::desugar_toml(merged_val, spec_dir)?;
        }

        let mut spec: LangSpec = merged_val.try_into().map_err(|e: toml::de::Error| {
            TranspileError::Spec(format!("Spec schema error in '{label}': {e}"))
        })?;

        // Resolve prelude_file and prelude_files relative to spec_dir (falling back to parent/search dirs)
        let mut prelude_rels: Vec<String> = Vec::new();
        if let Some(rel) = &spec.emit.prelude_file {
            if !rel.is_empty() {
                prelude_rels.push(rel.clone());
            }
        }
        for rel in &spec.emit.prelude_files {
            if !rel.is_empty() {
                prelude_rels.push(rel.clone());
            }
        }
        for rel in prelude_rels {
            let prelude_path = {
                let direct = spec_dir.join(&rel);
                if direct.is_file() {
                    direct
                } else if let Some(pd) = parent_dir.as_ref().filter(|p| p.join(&rel).is_file()) {
                    pd.join(&rel)
                } else if let Some(found) = spec_search_dirs()
                    .into_iter()
                    .map(|d| d.join(&rel))
                    .find(|p| p.is_file())
                {
                    found
                } else {
                    direct
                }
            };
            let prelude_text = std::fs::read_to_string(&prelude_path).map_err(|e| {
                TranspileError::Io(format!(
                    "Failed to read prelude_file '{}': {e}",
                    prelude_path.display()
                ))
            })?;
            match &mut spec.emit.prelude {
                Some(existing) => {
                    existing.push('\n');
                    existing.push_str(&prelude_text);
                }
                None => {
                    spec.emit.prelude = Some(prelude_text);
                }
            }
        }

        spec.validate()?;
        Ok(spec)
    }

    pub fn validate(&self) -> Result<(), TranspileError> {
        if !self.grammar.rules.contains_key(&self.grammar.entry) {
            return Err(TranspileError::Spec(format!(
                "Grammar entry rule '{}' is not defined in [grammar.rules]",
                self.grammar.entry
            )));
        }
        if !self.emit.sections.contains(&self.emit.default_section) {
            return Err(TranspileError::Spec(format!(
                "emit.default_section '{}' is not listed in emit.sections",
                self.emit.default_section
            )));
        }
        if let Some(proj) = &self.toolchain.project {
            if proj.source_file.trim().is_empty() {
                return Err(TranspileError::Spec(
                    "toolchain.project.source_file must not be empty".to_string(),
                ));
            }
            if proj.manifest_template.is_some()
                && proj
                    .manifest_file
                    .as_deref()
                    .is_none_or(|s| s.trim().is_empty())
            {
                return Err(TranspileError::Spec(
                    "toolchain.project.manifest_template requires toolchain.project.manifest_file"
                        .to_string(),
                ));
            }
        }
        // Validate regexes in lexer
        regex::Regex::new(&self.lexer.ident_pattern).map_err(|e| {
            TranspileError::Spec(format!("Invalid lexer.ident_pattern regex: {e}"))
        })?;
        for n in &self.lexer.numbers {
            regex::Regex::new(&n.pattern).map_err(|e| {
                TranspileError::Spec(format!(
                    "Invalid lexer.numbers pattern for '{}': {e}",
                    n.kind
                ))
            })?;
        }
        for e in &self.lexer.extra_tokens {
            regex::Regex::new(&e.pattern).map_err(|err| {
                TranspileError::Spec(format!(
                    "Invalid lexer.extra_tokens pattern for '{}': {err}",
                    e.kind
                ))
            })?;
        }
        Ok(())
    }
}

fn merge_toml_values(base: toml::Value, overlay: toml::Value) -> toml::Value {
    match (base, overlay) {
        (toml::Value::Table(mut base_tbl), toml::Value::Table(overlay_tbl)) => {
            for (k, v) in overlay_tbl {
                match base_tbl.remove(&k) {
                    Some(existing) => {
                        base_tbl.insert(k, merge_toml_values(existing, v));
                    }
                    None => {
                        base_tbl.insert(k, v);
                    }
                }
            }
            toml::Value::Table(base_tbl)
        }
        (_, overlay) => overlay,
    }
}

pub fn user_config_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("transcrpt").join("config.toml"));
    }
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|h| PathBuf::from(h).join(".config").join("transcrpt").join("config.toml"))
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct UserConfig {
    #[serde(default)]
    pub defaults: BTreeMap<String, String>,
}

impl UserConfig {
    pub fn load() -> Self {
        let Some(path) = user_config_path() else {
            return Self::default();
        };
        let Ok(content) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        toml::from_str(&content).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), TranspileError> {
        let path = user_config_path().ok_or_else(|| {
            TranspileError::Io("Could not determine config directory".to_string())
        })?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| TranspileError::Io(format!("Failed to create config dir: {e}")))?;
        }
        let body = toml::to_string_pretty(self)
            .map_err(|e| TranspileError::Spec(format!("Failed to serialize config: {e}")))?;
        std::fs::write(&path, body)
            .map_err(|e| TranspileError::Io(format!("Failed to write '{}': {e}", path.display())))
    }
}

pub fn normalize_ext(ext: &str) -> String {
    let trimmed = ext.trim();
    if trimmed.is_empty() {
        String::new()
    } else if trimmed.starts_with('.') {
        trimmed.to_string()
    } else {
        format!(".{trimmed}")
    }
}

pub fn resolve_default_spec_for_ext(dot_ext: &str) -> Option<(String, PathBuf, LangSpec)> {
    let norm = normalize_ext(dot_ext);
    if norm.is_empty() {
        return None;
    }

    let cfg = UserConfig::load();
    if let Some(preferred_name) = cfg.defaults.get(&norm) {
        if let Ok(path) = resolve_spec_path(preferred_name) {
            if let Ok(spec) = LangSpec::from_file(&path) {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(preferred_name)
                    .to_string();
                return Some((stem, path, spec));
            }
        }
    }

    let specs = discover_specs();
    let mut matches: Vec<(String, PathBuf, LangSpec)> = Vec::new();
    for (name, path, res) in specs {
        if let Ok(spec) = res {
            if spec.meta.source_ext == norm {
                matches.push((name, path, spec));
            }
        }
    }
    if let Some(idx) = matches.iter().position(|(n, _, _)| n == "py2rs") {
        return Some(matches.remove(idx));
    }
    matches.into_iter().next()
}

pub fn user_specs_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("transcrpt").join("specs"));
    }
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|h| PathBuf::from(h).join(".config").join("transcrpt").join("specs"))
}

pub fn data_specs_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("transcrpt").join("specs"));
    }
    std::env::var_os("HOME").filter(|v| !v.is_empty()).map(|h| {
        PathBuf::from(h)
            .join(".local")
            .join("share")
            .join("transcrpt")
            .join("specs")
    })
}

pub fn spec_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    let mut push_dir = |p: PathBuf| {
        let key = p.canonicalize().unwrap_or_else(|_| p.clone());
        if seen.insert(key) {
            dirs.push(p);
        }
    };

    for env_key in ["TRANSCRPT_SPECS", "TRANSRCPT_SPECS"] {
        if let Some(env_paths) = std::env::var_os(env_key) {
            for part in std::env::split_paths(&env_paths) {
                if !part.as_os_str().is_empty() {
                    push_dir(part);
                }
            }
        }
    }

    push_dir(PathBuf::from("specs"));

    if let Some(cfg) = user_specs_dir() {
        push_dir(cfg);
    }
    if let Some(data) = data_specs_dir() {
        push_dir(data);
    }
    if let Some(manifest_dir) = option_env!("CARGO_MANIFEST_DIR") {
        push_dir(PathBuf::from(manifest_dir).join("specs"));
    }
    // Legacy fallback if older `~/.config/transrcpt/specs` still exists
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        let legacy = PathBuf::from(home).join(".config").join("transrcpt").join("specs");
        if legacy.is_dir() {
            push_dir(legacy);
        }
    }

    dirs
}

pub fn resolve_spec_path(spec_arg: &str) -> Result<PathBuf, TranspileError> {
    let direct = Path::new(spec_arg);
    if direct.is_file() {
        return Ok(direct.to_path_buf());
    }

    let dirs = spec_search_dirs();
    for dir in &dirs {
        let exact = dir.join(spec_arg);
        if exact.is_file() {
            return Ok(exact);
        }
        if !spec_arg.ends_with(".toml") {
            let with_ext = dir.join(format!("{spec_arg}.toml"));
            if with_ext.is_file() {
                return Ok(with_ext);
            }
        }
    }

    let searched: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
    Err(TranspileError::Spec(format!(
        "Could not find spec '{spec_arg}'. Searched: {}. Run `transcrpt specs` to list available specs.",
        searched.join(", ")
    )))
}

pub fn discover_specs() -> Vec<(String, PathBuf, Result<LangSpec, TranspileError>)> {
    let mut found = Vec::new();
    let mut seen_names = HashSet::new();

    for dir in spec_search_dirs() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("toml") {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                if stem.is_empty() || !seen_names.insert(stem.clone()) {
                    continue;
                }
                let loaded = LangSpec::from_file(&path);
                found.push((stem, path, loaded));
            }
        }
    }

    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

pub fn starter_spec_template(name: &str) -> String {
    format!(
        r##"[language]
name = "{name}"
version = "0.1.0"
from = ".{name}"
to = ".rs"
blocks = "indent"
comments = "#"
target = "rust"
description = "Custom language '{name}' transpiled to Rust"

[precedence]
1 = "== !="
2 = "+ -"
3 = "* /"

[operators]
"+"  = "($a + $b)"
"-"  = "($a - $b)"
"*"  = "($a * $b)"
"/"  = "($a / $b)"
"==" = "($a == $b)"
"!=" = "($a != $b)"

[syntax]
print_stmt = 'print($args:expr,*) => println!("${{args | map("{{:?}}") | join(" ")}}", $args);'
let_stmt = [
  {{ when = "new $name", define = "name", rule = "let $name:ident = $value => let mut $name = $value;" }},
  {{ rule = "let $name:ident = $value => $name = $value;" }},
]
"##
    )
}