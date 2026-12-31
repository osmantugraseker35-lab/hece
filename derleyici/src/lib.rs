//! hece derleyicisi: çözümleme, tür denetimi, WebAssembly üretimi.

pub mod ast;
pub mod check;
mod coverage;
pub mod diagnostic;
pub mod emit;
pub mod hir;
pub mod lexer;
pub mod message;
pub mod number;
pub mod parser;

use diagnostic::{Diagnostic, PRELUDE_START};

pub const PRELUDE: &str = include_str!("hazir.hece");

/// Denetlenmiş program ve ana işlevi.
pub fn analyze(source: &str) -> Result<(hir::Program, hir::FunctionId), Vec<Diagnostic>> {
    let (prelude, prelude_errors) = parser::parse(PRELUDE, PRELUDE_START);
    let (user, errors) = parser::parse(source, 0);
    if !errors.is_empty() {
        return Err(errors);
    }
    let (program, main, errors) = check::check(&prelude, &user);
    let errors: Vec<Diagnostic> = prelude_errors.into_iter().chain(errors).collect();
    if errors.is_empty() { Ok((program, main)) } else { Err(errors) }
}

pub fn compile(source: &str) -> Result<Vec<u8>, Vec<Diagnostic>> {
    let (program, main) = analyze(source)?;
    Ok(emit::emit(&program, main))
}
