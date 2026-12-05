// SPDX-License-Identifier: Apache-2.0

//! grammr, an LR and GLR parser generator whose generated parsers are
//! built for speed.
//!
//! The generator is not performance-critical; the parsers it emits
//! are. A grammar's text goes in and one self-contained Rust source
//! file comes out ([`generate::generate`], or [`generate::generate_glr`]
//! for a grammar with conflicts). The binary `grammr` does the same
//! from the command line.
//!
//! ```
//! # #[cfg(feature = "generator")] {
//! let grammar = "S: A S | B; terminals A: 'a'; B: 'b';";
//! let parser = grammr::generate::generate(grammar).unwrap();
//! assert!(parser.contains("pub fn parse"));
//! # }
//! ```
//!
//! # Features
//!
//! - **`generator`** (default): the generator ([`grammar`], [`lexer`],
//!   [`table`], [`modes`], [`ast`], [`generate`]) and the command-line
//!   tool, with the regex crates terminal patterns are compiled with.
//!
//! - **`constraints`**: a grammar's `constraints` section, decided by
//!   [claimr](https://crates.io/crates/claimr) (`constraints`). Off
//!   by default; without it a grammar that has the section is
//!   refused.
//!
//! Without `generator` (`default-features = false`) the crate
//! depends on nothing: what is left is [`highlight`], the tokens of the grammar
//! language for editors, and [`runtime`], the code generated parsers
//! carry a copy of. A generated parser depends on no crate, this one
//! included.

#![forbid(unsafe_code)]

pub mod highlight;
pub mod runtime;

#[cfg(feature = "generator")]
pub mod ast;
#[cfg(feature = "constraints")]
pub mod constraints;
#[cfg(all(feature = "generator", not(feature = "constraints")))]
#[path = "constraints_off.rs"]
pub mod constraints;
#[cfg(feature = "generator")]
pub mod generate;
#[cfg(feature = "generator")]
pub mod grammar;
#[cfg(feature = "generator")]
mod lang;
#[cfg(feature = "generator")]
pub mod lexer;
#[cfg(feature = "generator")]
pub mod modes;
#[cfg(feature = "generator")]
pub mod table;
