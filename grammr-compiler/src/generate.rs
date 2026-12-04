// SPDX-License-Identifier: Apache-2.0

//! The parser generator proper: a grammar in, a parser out, as tables
//! to run in memory or as one self-contained Rust source file.
//!
//! The generated file holds the tables and a copy of the runtime
//! ([`grammr::SOURCES`]): it depends on nothing but `std`
//! (`docs/design/2026-12-04-self-contained-generated-parsers.md`).
//!
//! What a generated parser builds is up to the `Actions` it is given;
//! out of the box it builds a concrete syntax tree, or nothing. Typed
//! ASTs inferred from the grammar are not here yet.

use crate::grammar::{Grammar, GrammarError};
use crate::lexer::{constant_name, emit_table};
use crate::modes::{Lexer, ModesError};
use crate::table::{Action, Options, Table, TableError};
use grammr::lexer::Mode;
use grammr::parser::{ACCEPT, ERROR, FIRST_SHIFT, Tables};
use std::fmt::{self, Write as _};

/// A parser, generated: the lexer modes and the packed parser tables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parser {
    pub lexer: Lexer,
    pub terminals: usize,
    pub nonterminals: usize,
    pub actions: Vec<u16>,
    pub gotos: Vec<u16>,
    pub production_lhs: Vec<u16>,
    pub production_len: Vec<u16>,
    pub mode_of_state: Vec<u16>,
    /// Empty unless some reduction needs its lookahead lexed again.
    pub relex: Vec<bool>,
    pub terminal_names: Vec<String>,
    pub nonterminal_names: Vec<String>,
    /// Each production as text: `Expr: Expr Plus Term`.
    pub production_texts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerateError {
    Grammar(GrammarError),
    Table(TableError),
    /// The grammar is not LR(1) as written; each conflict in words.
    /// (There is no GLR driver yet.)
    Conflicts(Vec<String>),
    Modes(ModesError),
    /// More states or productions than the tables can number.
    TooLarge,
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GenerateError::Grammar(e) => e.fmt(f),
            GenerateError::Table(e) => e.fmt(f),
            GenerateError::Modes(e) => e.fmt(f),
            GenerateError::TooLarge => f.write_str("the grammar is too large for the tables"),
            GenerateError::Conflicts(conflicts) => {
                write!(f, "{} conflicts:", conflicts.len())?;
                conflicts.iter().try_for_each(|c| write!(f, "\n  {c}"))
            }
        }
    }
}

impl std::error::Error for GenerateError {}

/// A grammar's text in, the source of its parser out.
pub fn generate(grammar: &str) -> Result<String, GenerateError> {
    let grammar = Grammar::parse(grammar).map_err(GenerateError::Grammar)?;
    Ok(Parser::new(&grammar, &Options::default())?.emit())
}

impl Parser {
    pub fn new(grammar: &Grammar, options: &Options) -> Result<Parser, GenerateError> {
        let table = Table::build(grammar, options).map_err(GenerateError::Table)?;
        let conflicts = table.conflicts();
        if !conflicts.is_empty() {
            let describe = |c| table.describe(grammar, c);
            return Err(GenerateError::Conflicts(
                conflicts.iter().map(describe).collect(),
            ));
        }
        let lexer = Lexer::build(grammar, &table).map_err(GenerateError::Modes)?;
        // An action is `2 + 2 * state` or `3 + 2 * production` in a u16.
        let limit = ((u16::MAX - FIRST_SHIFT) / 2) as usize;
        if table.states.len() > limit || grammar.productions.len() > limit {
            return Err(GenerateError::TooLarge);
        }
        let mut actions = Vec::new();
        let mut gotos = Vec::new();
        for state in &table.states {
            actions.extend(state.actions.iter().map(|entry| match entry[..] {
                [] => ERROR,
                [Action::Accept] => ACCEPT,
                [Action::Shift(to)] => FIRST_SHIFT + 2 * to as u16,
                [Action::Reduce(production)] => FIRST_SHIFT + 2 * production as u16 + 1,
                _ => unreachable!("conflicts were refused above"),
            }));
            // State 0 has no way in, so 0 can stand for "none".
            gotos.extend(state.gotos.iter().map(|to| to.unwrap_or(0) as u16));
        }
        let any_relex = lexer.relexed_entries() > 0;
        Ok(Parser {
            terminals: table.end,
            nonterminals: grammar.nonterminals.len(),
            actions,
            gotos,
            production_lhs: grammar
                .productions
                .iter()
                .map(|p| p.nonterminal as u16)
                .collect(),
            production_len: grammar
                .productions
                .iter()
                .map(|p| p.rhs.len() as u16)
                .collect(),
            mode_of_state: lexer.mode_of_state.iter().map(|&m| m as u16).collect(),
            relex: match any_relex {
                true => lexer.relex.iter().flatten().copied().collect(),
                false => Vec::new(),
            },
            terminal_names: grammar.terminals.iter().map(|t| t.name.clone()).collect(),
            nonterminal_names: grammar
                .nonterminals
                .iter()
                .map(|n| n.name.clone())
                .collect(),
            production_texts: (0..grammar.productions.len())
                .map(|p| grammar.production_text(p))
                .collect(),
            lexer,
        })
    }

    /// The lexer modes in the form the runtime runs; [`Parser::tables`]
    /// borrows them.
    pub fn modes(&self) -> Vec<Mode<'_>> {
        self.lexer.modes.iter().map(|m| m.tables.mode()).collect()
    }

    /// The tables in the form the runtime runs, to parse without
    /// generating source.
    pub fn tables<'a>(&'a self, modes: &'a [Mode<'a>]) -> Tables<'a> {
        Tables {
            modes,
            mode_of_state: &self.mode_of_state,
            terminals: self.terminals,
            actions: &self.actions,
            nonterminals: self.nonterminals,
            gotos: &self.gotos,
            production_lhs: &self.production_lhs,
            production_len: &self.production_len,
            relex: &self.relex,
        }
    }

    /// The bytes of all tables, lexer and parser.
    pub fn table_bytes(&self) -> usize {
        let lexer: usize = self
            .lexer
            .modes
            .iter()
            .map(|m| {
                let t = &m.tables;
                256 + 2 * (t.transitions.len() + t.accept.len() + t.accept_at_end.len())
            })
            .sum();
        let parser = self.actions.len() + self.gotos.len() + self.mode_of_state.len();
        lexer
            + 2 * (parser + self.production_lhs.len() + self.production_len.len())
            + self.relex.len()
    }

    /// The parser as one Rust source file, to be a module of its own
    /// (a file, or `include!`d in a `mod`). It uses nothing but `std`.
    pub fn emit(&self) -> String {
        let mut out = String::from(
            "// Generated by grammr-compiler. Do not edit.\n\
             //\n\
             // Self-contained: the tables of one grammar, and in `runtime` a copy\n\
             // of the lexer loop and the LR driver that run them. The runtime is\n\
             // part of grammr (Apache-2.0).\n\n\
             #[allow(dead_code, clippy::all)]\n\
             pub mod runtime {\n",
        );
        for (name, source) in grammr::SOURCES {
            let _ = writeln!(out, "pub mod {name} {{\n{source}}}");
        }
        out.push_str("}\n\n");

        for (i, mode) in self.lexer.modes.iter().enumerate() {
            mode.tables.emit_statics(&mut out, &format!("MODE_{i}_"));
        }
        let _ = writeln!(
            out,
            "\n/// The lexer modes.\npub static MODES: [runtime::lexer::Mode<'static>; {}] = [",
            self.lexer.modes.len()
        );
        for (i, mode) in self.lexer.modes.iter().enumerate() {
            let literal = mode
                .tables
                .mode_literal(&format!("MODE_{i}_"), "runtime::lexer");
            let _ = writeln!(out, "    {literal},");
        }
        out.push_str("];\n");
        emit_table(&mut out, "MODE_OF_STATE", "u16", &self.mode_of_state);
        emit_table(&mut out, "ACTIONS", "u16", &self.actions);
        emit_table(&mut out, "GOTOS", "u16", &self.gotos);
        emit_table(&mut out, "PRODUCTION_LHS", "u16", &self.production_lhs);
        emit_table(&mut out, "PRODUCTION_LEN", "u16", &self.production_len);
        emit_table(&mut out, "RELEX", "bool", &self.relex);
        let _ = write!(
            out,
            "\n/// The grammar's tables.\n\
             pub static TABLES: runtime::parser::Tables<'static> = runtime::parser::Tables {{\n    \
             modes: &MODES,\n    mode_of_state: &MODE_OF_STATE,\n    terminals: {},\n    \
             actions: &ACTIONS,\n    nonterminals: {},\n    gotos: &GOTOS,\n    \
             production_lhs: &PRODUCTION_LHS,\n    production_len: &PRODUCTION_LEN,\n    \
             relex: &RELEX,\n}};\n",
            self.terminals, self.nonterminals,
        );

        out.push_str("\n/// Token kinds, by terminal.\n#[allow(dead_code)]\npub mod kind {\n");
        for (kind, name) in self.terminal_names.iter().enumerate() {
            let _ = writeln!(out, "    pub const {}: u16 = {kind};", constant_name(name));
        }
        let _ = writeln!(
            out,
            "    /// The end of input, where an error reports it as found or expected.\n    \
             pub const END_OF_INPUT: u16 = {};\n}}",
            self.terminals
        );
        let names = |out: &mut String, doc: &str, name: &str, items: &[String]| {
            let _ = writeln!(
                out,
                "\n/// {doc}\n#[allow(dead_code)]\npub static {name}: [&str; {}] = [",
                items.len()
            );
            for item in items {
                let _ = writeln!(out, "    {item:?},");
            }
            out.push_str("];\n");
        };
        names(
            &mut out,
            "Terminal names, by kind.",
            "TERMINAL_NAMES",
            &self.terminal_names,
        );
        names(
            &mut out,
            "Nonterminal names.",
            "NONTERMINAL_NAMES",
            &self.nonterminal_names,
        );
        names(
            &mut out,
            "Productions as text, by the index a tree node or a reduction carries.",
            "PRODUCTIONS",
            &self.production_texts,
        );
        out.push_str(
            r#"
#[allow(unused_imports)]
pub use runtime::lexer::Token;
#[allow(unused_imports)]
pub use runtime::parser::{Actions, Node, ParseError, Tree};

/// Parse `input`, building what `actions` builds.
#[allow(dead_code)]
pub fn parse<'i, A: Actions<'i>>(input: &'i str, actions: &mut A) -> Result<A::Value, ParseError> {
    runtime::parser::parse(&TABLES, input, actions)
}

/// Parse `input` into its concrete syntax tree.
#[allow(dead_code)]
pub fn parse_tree(input: &str) -> Result<Tree, ParseError> {
    runtime::parser::parse_tree(&TABLES, input)
}

/// Is `input` a sentence of the grammar? Builds nothing.
#[allow(dead_code)]
pub fn recognize(input: &str) -> Result<(), ParseError> {
    runtime::parser::parse(&TABLES, input, &mut ())
}

/// The names of the terminals that would have been accepted where the
/// error is.
#[allow(dead_code)]
pub fn expected(error: &ParseError) -> Vec<&'static str> {
    let name = |kind: u16| TERMINAL_NAMES.get(kind as usize).copied().unwrap_or("end of input");
    error.expected(&TABLES).map(name).collect()
}
"#,
        );
        out
    }
}
