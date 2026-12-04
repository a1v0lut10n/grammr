// SPDX-License-Identifier: Apache-2.0

//! The grammr parser generator.
//!
//! The generator itself is not performance-critical; the parsers it emits
//! are. So far it holds the grammar front end ([`grammar`]) and the lexer
//! generator for a single mode ([`lexer`]).

#![forbid(unsafe_code)]

pub mod grammar;
mod lang;
pub mod lexer;
