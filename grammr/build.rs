// SPDX-License-Identifier: Apache-2.0

//! Generates the parser of grammr's grammar language, with grammr.
//!
//! The generator reads grammars with a parser it generates itself, so
//! building it takes two stages, in the manner of a compiler that
//! compiles itself:
//!
//! - **stage 0** is this build script: the generator's own source
//!   files, compiled here as modules, reading grammars with the parser
//!   that is checked in (`src/lang/stage0.rs`);
//! - **stage 1** is the crate: the same source files, reading grammars
//!   with the parser stage 0 makes of `src/lang/grammr.grammr`, written
//!   to `OUT_DIR`.
//!
//! Without the feature `generator` there is no generator to build, and
//! this script does nothing.
//!
//! So a change to the grammar of the language, to what the generator
//! emits or to the runtime it embeds needs nothing done by hand. The
//! parser checked in only has to read the grammar of the language; it
//! is made again (the `bootstrap` example) when that grammar comes to
//! use notation an older parser does not read.

// The generator is a library: most of it is not used from here.
#![allow(dead_code)]

#[cfg(feature = "generator")]
#[path = "src/ast.rs"]
mod ast;
// The grammar of the language has no `constraints` section, so stage 0
// is built without what decides by one, whatever the features.
#[cfg(feature = "generator")]
#[path = "src/constraints_off.rs"]
mod constraints;
#[cfg(feature = "generator")]
#[path = "src/generate.rs"]
mod generate;
#[cfg(feature = "generator")]
#[path = "src/grammar.rs"]
mod grammar;
#[cfg(feature = "generator")]
#[path = "src/lexer.rs"]
mod lexer;
#[cfg(feature = "generator")]
#[path = "src/modes.rs"]
mod modes;
#[cfg(feature = "generator")]
#[path = "src/table.rs"]
mod table;

/// The runtime a generated parser carries a copy of.
#[cfg(feature = "generator")]
#[path = "src/runtime/mod.rs"]
mod runtime;

/// The generator's output, as it was checked in: not formatted, and
/// not held to this crate's lints.
#[cfg(feature = "generator")]
#[rustfmt::skip]
#[allow(clippy::all, missing_docs)]
#[path = "src/lang/stage0.rs"]
mod stage0;

/// Where the generator's source files look for the parser of the
/// language (`crate::lang::parser`): here, the one checked in.
#[cfg(feature = "generator")]
mod lang {
    pub(crate) use crate::stage0 as parser;
}

#[cfg(not(feature = "generator"))]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
}

#[cfg(feature = "generator")]
fn main() {
    use std::path::PathBuf;

    let grammar = "src/lang/grammr.grammr";
    // The source files above are tracked by cargo as parts of this
    // script.
    println!("cargo:rerun-if-changed={grammar}");
    println!("cargo:rerun-if-changed=build.rs");
    let text = match std::fs::read_to_string(grammar) {
        Ok(text) => text,
        Err(error) => fail(grammar, &error.to_string()),
    };
    let parser = match generate::generate(&text) {
        Ok(parser) => parser,
        Err(error) => fail(grammar, &error.to_string()),
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));
    if let Err(error) = std::fs::write(out.join("parser.rs"), parser) {
        fail("the parser of the grammar language", &error.to_string());
    }
}

#[cfg(feature = "generator")]
fn fail(what: &str, message: &str) -> ! {
    eprintln!("{what}: {message}");
    std::process::exit(1)
}
