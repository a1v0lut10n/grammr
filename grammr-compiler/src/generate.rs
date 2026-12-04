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
use grammr::parser::{
    ACCEPT, ERROR, MAX_PRODUCTION_LENGTH, MAX_PRODUCTIONS, REDUCE, SHIFT, Tables,
};
use std::fmt::{self, Write as _};

/// A parser, generated: the lexer modes and the packed parser tables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parser {
    pub lexer: Lexer,
    pub terminals: usize,
    pub nonterminals: usize,
    /// One row per state: its lexer mode, its actions, its gotos, as
    /// the runtime's `Tables` lays them out.
    pub rows: Vec<u32>,
    pub production_lhs: Vec<u16>,
    pub production_len: Vec<u16>,
    /// Empty unless some reduction needs its lookahead lexed again.
    pub relex: Vec<bool>,
    pub terminal_names: Vec<String>,
    pub nonterminal_names: Vec<String>,
    /// Each production as text: `Expr: Expr Plus Term`.
    pub production_texts: Vec<String>,
    /// The module `ast`: the typed syntax tree and its actions.
    pub ast: String,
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
        // What a reduce entry and a shift entry have room for.
        let width = 2 + table.end + grammar.nonterminals.len();
        let longest = grammar.productions.iter().map(|p| p.rhs.len()).max();
        if grammar.productions.len() > MAX_PRODUCTIONS
            || longest.unwrap_or(0) >= MAX_PRODUCTION_LENGTH
            || table.states.len() * width >= 1 << 30
        {
            return Err(GenerateError::TooLarge);
        }
        let row = |state: usize| (state * width) as u32;
        let mut rows = Vec::with_capacity(table.states.len() * width);
        for (number, state) in table.states.iter().enumerate() {
            rows.push(lexer.mode_of_state[number] as u32);
            rows.extend(state.actions.iter().map(|entry| match entry[..] {
                [] => ERROR,
                [Action::Accept] => ACCEPT,
                [Action::Shift(to)] => SHIFT | row(to) << 2,
                [Action::Reduce(production)] => {
                    let len = grammar.productions[production].rhs.len() as u32;
                    REDUCE | (production as u32) << 2 | len << 18
                }
                _ => unreachable!("conflicts were refused above"),
            }));
            // State 0 has no way in, so row 0 can stand for "none".
            rows.extend(state.gotos.iter().map(|to| to.map_or(0, row)));
        }
        let any_relex = lexer.relexed_entries() > 0;
        Ok(Parser {
            terminals: table.end,
            nonterminals: grammar.nonterminals.len(),
            ast: crate::ast::Ast::infer(grammar).emit(grammar),
            rows,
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
    pub fn modes(&self) -> Vec<Mode<'_, u32>> {
        self.lexer.modes.iter().map(|m| m.tables.mode()).collect()
    }

    /// The tables in the form the runtime runs, to parse without
    /// generating source.
    pub fn tables<'a>(&'a self, modes: &'a [Mode<'a, u32>]) -> Tables<'a, u32> {
        Tables {
            modes,
            rows: &self.rows,
            terminals: self.terminals,
            nonterminals: self.nonterminals,
            production_lhs: &self.production_lhs,
            relex: &self.relex,
        }
    }

    /// Whether some lexer mode is too large for `u16` entries, so that
    /// all are emitted with `u32`.
    pub fn wide(&self) -> bool {
        !self.lexer.modes.iter().all(|m| m.tables.fits_u16())
    }

    /// The bytes of all tables as emitted, lexer and parser.
    pub fn table_bytes(&self) -> usize {
        let wide = self.wide();
        let lexer: usize = self.lexer.modes.iter().map(|m| m.tables.bytes(wide)).sum();
        lexer + 4 * self.rows.len() + 2 * self.production_lhs.len() + self.relex.len()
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

        let entry = if self.wide() { "u32" } else { "u16" };
        for (i, mode) in self.lexer.modes.iter().enumerate() {
            mode.tables
                .emit_statics(&mut out, &format!("MODE_{i}_"), entry);
        }
        let _ = writeln!(
            out,
            "\n/// The lexer modes.\npub static MODES: [runtime::lexer::Mode<'static, {entry}>; {}] = [",
            self.lexer.modes.len()
        );
        for (i, mode) in self.lexer.modes.iter().enumerate() {
            let literal = mode
                .tables
                .mode_literal(&format!("MODE_{i}_"), "runtime::lexer");
            let _ = writeln!(out, "    {literal},");
        }
        out.push_str("];\n");
        emit_table(&mut out, "ROWS", "u32", &self.rows);
        emit_table(&mut out, "PRODUCTION_LHS", "u16", &self.production_lhs);
        emit_table(&mut out, "RELEX", "bool", &self.relex);
        let _ = write!(
            out,
            "\n/// The grammar's tables.\n\
             pub static TABLES: runtime::parser::Tables<'static, {entry}> = runtime::parser::Tables {{\n    \
             modes: &MODES,\n    rows: &ROWS,\n    terminals: {},\n    nonterminals: {},\n    \
             production_lhs: &PRODUCTION_LHS,\n    relex: &RELEX,\n}};\n",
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
        out.push_str(&self.ast);
        out
    }
}
