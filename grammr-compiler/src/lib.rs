// SPDX-License-Identifier: Apache-2.0

//! The grammr parser generator.
//!
//! The generator itself is not performance-critical; the parsers it emits
//! are. So far it holds the grammar front end ([`grammar`]), the lexer
//! generator for a single mode ([`lexer`]) and the LR table builder
//! ([`table`]).

#![forbid(unsafe_code)]

pub mod ast;
pub mod generate;
pub mod grammar;
mod lang;
pub mod lexer;
pub mod modes;
pub mod table;
