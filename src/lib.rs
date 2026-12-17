pub mod corrector;
pub mod diagnostic;
pub mod docs_site;
pub mod emitter;
pub mod lexer;
pub mod lsp;
pub mod parser;
pub mod spec;
pub mod toolchain;
pub mod transform;

use std::path::Path;

use diagnostic::TranspileError;
use emitter::Emitter;
use lexer::{Lexer, Token};
use parser::ast::AstValue;
use parser::Parser;
use spec::LangSpec;
use transform::apply_transforms;

pub fn lex_source(spec: &LangSpec, source: &str) -> Result<Vec<Token>, TranspileError> {
    let lexer = Lexer::new(&spec.lexer)?;
    lexer.tokenize(source)
}

pub fn parse_source(spec: &LangSpec, source: &str) -> Result<AstValue, TranspileError> {
    let tokens = lex_source(spec, source)?;
    let parser = Parser::new(&spec.grammar, &spec.lexer)?;
    let ast = parser.parse(&tokens)?;
    apply_transforms(ast, &spec.transforms)
}

pub fn transpile_str(spec: &LangSpec, source: &str) -> Result<String, TranspileError> {
    let ast = parse_source(spec, source)?;
    let emitter = Emitter::new(&spec.emit);
    emitter.emit(&ast)
}

pub fn transpile_file(spec_path: &Path, source_path: &Path) -> Result<(LangSpec, String), TranspileError> {
    let spec = LangSpec::from_file(spec_path)?;
    let source = std::fs::read_to_string(source_path)
        .map_err(|e| TranspileError::Io(format!("Failed to read '{}': {e}", source_path.display())))?;
    let emitted = transpile_str(&spec, &source)?;
    Ok((spec, emitted))
}
