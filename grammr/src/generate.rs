// SPDX-License-Identifier: Apache-2.0

//! The parser generator proper: a grammar in, a parser out, as tables
//! to run in memory or as one self-contained Rust source file.
//!
//! The generated file holds the tables and a copy of the runtime
//! ([`crate::runtime::SOURCES`]): it depends on nothing but `std`
//! (`docs/design/2026-12-04-self-contained-generated-parsers.md`).
//!
//! What a generated parser builds is up to the `Actions` it is given;
//! out of the box it builds a concrete syntax tree, or nothing. Typed
//! ASTs inferred from the grammar are not here yet.

use crate::grammar::{Grammar, GrammarError, Symbol};
use crate::lexer::{constant_name, emit_table};
use crate::modes::{Lexer, ModesError};
use crate::runtime::glr::GlrTables;
use crate::runtime::lexer::Mode;
use crate::runtime::parser::{
    ACCEPT, ERROR, MAX_PRODUCTION_LENGTH, MAX_PRODUCTIONS, REDUCE, SHIFT, Tables,
};
use crate::table::{Action, Options, Table, TableError};
use std::fmt::{self, Write as _};

/// The parts of a GLR parser's tables an LR parser has no use for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glr {
    /// The entries with more than one action: their number, then they.
    pub multiple: Vec<u32>,
    pub rhs_start: Vec<u32>,
    pub rhs: Vec<u16>,
    /// By nonterminal, the productions by which it derives nothing
    /// (`nulled[nulled_start[n]..nulled_start[n + 1]]`), one that ends
    /// first; and in how many ways it does (`u64::MAX`: endlessly many).
    pub nulled_start: Vec<u32>,
    pub nulled: Vec<u16>,
    pub nulled_count: Vec<u64>,
    /// The terminals of each tie, a kind the lexer gives to text that
    /// several terminals match: those of tie `i` (kind `terminals + 1
    /// + i`) are `ties[ties_start[i]..ties_start[i + 1]]`.
    pub ties_start: Vec<u32>,
    pub ties: Vec<u16>,
    /// How many entries have more than one action.
    pub conflicts: usize,
}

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
    /// What the GLR driver needs besides; `None` for an LR parser.
    pub glr: Option<Glr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerateError {
    Grammar(GrammarError),
    Table(TableError),
    /// The grammar is not LR(1) as written; each conflict in words.
    /// [`generate_glr`] takes such a grammar.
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

/// A grammar's text in, the source of its LR parser out. A grammar
/// with conflicts is refused: see [`generate_glr`].
pub fn generate(grammar: &str) -> Result<String, GenerateError> {
    let text = grammar;
    let grammar = Grammar::parse(grammar).map_err(GenerateError::Grammar)?;
    Ok(signed(
        Parser::new(&grammar, &Options::default())?.emit(),
        text,
    ))
}

/// A grammar's text in, the source of its GLR parser out: for a
/// grammar an LR table has conflicts on, ambiguous or not.
pub fn generate_glr(grammar: &str) -> Result<String, GenerateError> {
    let text = grammar;
    let grammar = Grammar::parse(grammar).map_err(GenerateError::Grammar)?;
    Ok(signed(Parser::glr(&grammar)?.emit(), text))
}

/// A number that stands for a grammar's text: FNV-1a, 64 bits, over its
/// bytes, carriage returns left out (so that a checkout with other line
/// endings is the same grammar). A generated parser carries the
/// fingerprint of the grammar it was made from as
/// `GRAMMAR_FINGERPRINT`: where the parser is checked in, a test of a
/// few lines can tell that the grammar has changed since.
pub fn fingerprint(grammar: &str) -> u64 {
    let bytes = grammar.bytes().filter(|&byte| byte != b'\r');
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// A parser's source with the fingerprint of its grammar.
fn signed(mut parser: String, grammar: &str) -> String {
    let _ = write!(
        parser,
        "\n/// The fingerprint of the grammar this parser was generated from:\n\
         /// FNV-1a (64 bits) over the bytes of its text, carriage returns left\n\
         /// out. If the grammar's is another, the parser is not that grammar's.\n\
         #[allow(dead_code)]\n\
         pub const GRAMMAR_FINGERPRINT: u64 = 0x{:016x};\n",
        fingerprint(grammar)
    );
    parser
}

impl Parser {
    /// An LR parser. The grammar's table must have no conflicts.
    pub fn new(grammar: &Grammar, options: &Options) -> Result<Parser, GenerateError> {
        let table = Table::build(grammar, options).map_err(GenerateError::Table)?;
        let conflicts = table.conflicts();
        if !conflicts.is_empty() {
            let describe = |c| table.describe(grammar, c);
            return Err(GenerateError::Conflicts(
                conflicts.iter().map(describe).collect(),
            ));
        }
        Parser::pack(grammar, &table, false)
    }

    /// A GLR parser: a right-nulled table, conflicts and all.
    pub fn glr(grammar: &Grammar) -> Result<Parser, GenerateError> {
        let table = Table::build(grammar, &Options::glr()).map_err(GenerateError::Table)?;
        Parser::pack(grammar, &table, true)
    }

    fn pack(grammar: &Grammar, table: &Table, glr: bool) -> Result<Parser, GenerateError> {
        let lexer = Lexer::build_for(grammar, table, glr).map_err(GenerateError::Modes)?;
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
        let length = |production: usize| grammar.productions[production].rhs.len() as u32;
        let pack = |action: &Action| match *action {
            Action::Accept => ACCEPT,
            Action::Shift(to) => SHIFT | row(to) << 2,
            Action::Reduce(production) => {
                REDUCE | (production as u32) << 2 | length(production) << 18
            }
            Action::ReduceNulled { production, length } => {
                REDUCE | (production as u32) << 2 | (length as u32) << 18
            }
        };
        let mut multiple: Vec<u32> = Vec::new();
        let mut places: std::collections::HashMap<Vec<u32>, usize> = Default::default();
        let mut conflicts = 0;
        let mut rows = Vec::with_capacity(table.states.len() * width);
        for (number, state) in table.states.iter().enumerate() {
            rows.push(lexer.mode_of_state[number] as u32);
            for entry in &state.actions {
                rows.push(match &entry[..] {
                    [] => ERROR,
                    [action] => pack(action),
                    actions => {
                        // An entry of several actions is a place in
                        // `multiple`; the same actions share one.
                        let mut list = vec![actions.len() as u32];
                        list.extend(actions.iter().map(pack));
                        conflicts += 1;
                        let at = *places.entry(list.clone()).or_insert_with(|| {
                            multiple.extend(&list);
                            multiple.len() - list.len()
                        });
                        (at as u32 + 1) << 2
                    }
                });
            }
            // State 0 has no way in, so row 0 can stand for "none".
            rows.extend(state.gotos.iter().map(|to| to.map_or(0, row)));
        }
        if multiple.len() >= 1 << 29 {
            return Err(GenerateError::TooLarge);
        }
        let glr = glr.then(|| {
            let mut rhs_start = vec![0u32];
            let mut rhs = Vec::new();
            for production in &grammar.productions {
                rhs.extend(production.rhs.iter().map(|e| match e.symbol {
                    Symbol::Terminal(t) => t as u16,
                    Symbol::NonTerminal(n) => (table.end + 1 + n) as u16,
                }));
                rhs_start.push(rhs.len() as u32);
            }
            // The production each nullable nonterminal derives nothing
            // by first: one whose symbols were all found nullable
            // before it, so that following first productions ends.
            let count = grammar.nonterminals.len();
            let mut first = vec![usize::MAX; count];
            let derives_nothing = |first: &[usize], production: usize| {
                let rhs = grammar.productions[production].rhs.iter();
                rhs.map(|e| e.symbol).all(|symbol| match symbol {
                    Symbol::Terminal(_) => false,
                    Symbol::NonTerminal(n) => first[n] != usize::MAX,
                })
            };
            loop {
                let mut changed = false;
                for (p, production) in grammar.productions.iter().enumerate() {
                    if first[production.nonterminal] == usize::MAX && derives_nothing(&first, p) {
                        first[production.nonterminal] = p;
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
            let mut nulled_start = vec![0u32];
            let mut nulled: Vec<u16> = Vec::new();
            for (n, nonterminal) in grammar.nonterminals.iter().enumerate() {
                if first[n] != usize::MAX {
                    nulled.push(first[n] as u16);
                    let others = nonterminal.productions.iter().copied();
                    let others = others.filter(|&p| p != first[n] && derives_nothing(&first, p));
                    nulled.extend(others.map(|p| p as u16));
                }
                nulled_start.push(nulled.len() as u32);
            }
            // In how many ways: the sum over those productions of the
            // product over their symbols. A nonterminal met again
            // while being counted has endlessly many.
            fn ways(
                n: usize,
                grammar: &Grammar,
                productions: &dyn Fn(usize) -> Vec<u16>,
                state: &mut [u8],
                counts: &mut [u64],
            ) -> u64 {
                match state[n] {
                    2 => return counts[n],
                    1 => return u64::MAX,
                    _ => state[n] = 1,
                }
                let mut total = 0u64;
                for production in productions(n) {
                    let mut product = 1u64;
                    for element in &grammar.productions[production as usize].rhs {
                        let Symbol::NonTerminal(m) = element.symbol else {
                            unreachable!("a terminal derives something")
                        };
                        let of = ways(m, grammar, productions, state, counts);
                        product = product.saturating_mul(of);
                    }
                    total = total.saturating_add(product);
                }
                state[n] = 2;
                counts[n] = total;
                total
            }
            let productions =
                |n: usize| nulled[nulled_start[n] as usize..nulled_start[n + 1] as usize].to_vec();
            let mut nulled_count = vec![0u64; count];
            let mut state = vec![0u8; count];
            for n in 0..count {
                ways(n, grammar, &productions, &mut state, &mut nulled_count);
            }
            Glr {
                multiple,
                rhs_start,
                rhs,
                nulled_start,
                nulled,
                nulled_count,
                ties_start: {
                    let mut at = 0u32;
                    let ends = lexer.ties.iter().map(|tie| {
                        at += tie.len() as u32;
                        at
                    });
                    std::iter::once(0).chain(ends).collect()
                },
                ties: lexer.ties.concat(),
                conflicts,
            }
        });
        let any_relex = lexer.relexed_entries() > 0;
        Ok(Parser {
            terminals: table.end,
            nonterminals: grammar.nonterminals.len(),
            ast: crate::ast::Ast::infer(grammar).emit(grammar, glr.is_some()),
            glr,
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

    /// The tables in the form the GLR driver runs. `None` for an LR
    /// parser.
    pub fn glr_tables<'a>(&'a self, modes: &'a [Mode<'a, u32>]) -> Option<GlrTables<'a, u32>> {
        let glr = self.glr.as_ref()?;
        Some(GlrTables {
            lr: self.tables(modes),
            multiple: &glr.multiple,
            rhs_start: &glr.rhs_start,
            rhs: &glr.rhs,
            nulled_start: &glr.nulled_start,
            nulled: &glr.nulled,
            nulled_count: &glr.nulled_count,
            ties_start: &glr.ties_start,
            ties: &glr.ties,
        })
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
            "// Generated by grammr. Do not edit.\n\
             //\n\
             // Self-contained: the tables of one grammar, and in `runtime` a copy\n\
             // of the lexer loop and the LR driver that run them. The runtime is\n\
             // part of grammr (Apache-2.0).\n\n\
             #[allow(dead_code, clippy::all)]\n\
             pub mod runtime {\n",
        );
        let glr_source = self.glr.as_ref().map(|_| crate::runtime::GLR_SOURCE);
        for (name, source) in crate::runtime::SOURCES.into_iter().chain(glr_source) {
            let _ = writeln!(out, "pub mod {name} {{\n{source}}}");
        }
        out.push_str("}\n\n");

        let entry = if self.wide() { "u32" } else { "u16" };
        for (i, mode) in self.lexer.modes.iter().enumerate() {
            mode.tables
                .emit_statics(&mut out, &format!("MODE_{i}_"), entry);
        }
        let nested = self
            .lexer
            .modes
            .iter()
            .find_map(|m| m.tables.nested.as_deref());
        if let Some((_, inside)) = nested {
            inside.emit_statics(&mut out, "NESTED_", entry);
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
        if let Some(glr) = &self.glr {
            emit_table(&mut out, "MULTIPLE", "u32", &glr.multiple);
            emit_table(&mut out, "RHS_START", "u32", &glr.rhs_start);
            emit_table(&mut out, "RHS", "u16", &glr.rhs);
            emit_table(&mut out, "NULLED_START", "u32", &glr.nulled_start);
            emit_table(&mut out, "NULLED", "u16", &glr.nulled);
            emit_table(&mut out, "NULLED_COUNT", "u64", &glr.nulled_count);
            emit_table(&mut out, "TIES_START", "u32", &glr.ties_start);
            emit_table(&mut out, "TIES", "u16", &glr.ties);
            let _ = write!(
                out,
                "\n/// The grammar's tables for the GLR driver.\n\
                 pub static GLR_TABLES: runtime::glr::GlrTables<'static, {entry}> = runtime::glr::GlrTables {{\n    \
                 lr: TABLES,\n    multiple: &MULTIPLE,\n    rhs_start: &RHS_START,\n    rhs: &RHS,\n    \
                 nulled_start: &NULLED_START,\n    nulled: &NULLED,\n    \
                 nulled_count: &NULLED_COUNT,\n    ties_start: &TIES_START,\n    \
                 ties: &TIES,\n}};\n",
            );
            out.push_str(GLR_API);
        } else {
            out.push_str(LR_API);
        }
        out.push_str(&self.ast);
        out
    }
}

/// What a generated LR parser offers.
const LR_API: &str = r#"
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
"#;

/// What a generated GLR parser offers.
const GLR_API: &str = r#"
#[allow(unused_imports)]
pub use runtime::glr::{Forest, ForestNode, Parsed, Trees};
#[allow(unused_imports)]
pub use runtime::lexer::Token;
#[allow(unused_imports)]
pub use runtime::parser::{Actions, Node, ParseError, Tree};

/// Parse `input` into the forest of its trees: one tree if the input
/// is unambiguous, all of them if not.
#[allow(dead_code)]
pub fn parse_forest(input: &str) -> Result<Forest, ParseError> {
    runtime::glr::parse(&GLR_TABLES, input)
}

/// Build the tree numbered `index` of a forest (from 0, below
/// `Forest::solutions`) with `actions`. `None` if there is no such tree.
#[allow(dead_code)]
pub fn build<'i, A: Actions<'i>>(
    forest: &mut Forest,
    input: &'i str,
    index: usize,
    actions: &mut A,
) -> Option<A::Value> {
    forest.build(&GLR_TABLES, input, index, actions)
}

/// Parse `input`, building with `actions` wherever it can be read in
/// one way: the value of its one tree, or its trees to choose from.
/// Nothing is built twice where the grammar is deterministic, and no
/// forest is made there.
#[allow(dead_code)]
pub fn parse_with<'i, A: Actions<'i>>(
    input: &'i str,
    actions: &mut A,
) -> Result<Parsed<A::Value>, ParseError> {
    runtime::glr::parse_with(&GLR_TABLES, input, actions)
}

/// Build the tree numbered `index` (from 0, below `Trees::solutions`)
/// of an input that has several. `None` if there is no such tree.
#[allow(dead_code)]
pub fn build_from<'i, A: Actions<'i>>(
    trees: &mut Trees<A::Value>,
    input: &'i str,
    index: usize,
    actions: &mut A,
) -> Option<A::Value>
where
    A::Value: Clone,
{
    trees.build(&GLR_TABLES, input, index, actions)
}

/// The tree numbered `index` of a forest as a concrete syntax tree.
#[allow(dead_code)]
pub fn tree(forest: &mut Forest, input: &str, index: usize) -> Option<Tree> {
    forest.tree(&GLR_TABLES, input, index)
}

/// Parse `input` into the concrete syntax tree of its first tree.
#[allow(dead_code)]
pub fn parse_tree(input: &str) -> Result<Tree, ParseError> {
    let mut forest = parse_forest(input)?;
    Ok(tree(&mut forest, input, 0).expect("a forest has a tree"))
}

/// Is `input` a sentence of the grammar?
#[allow(dead_code)]
pub fn recognize(input: &str) -> Result<(), ParseError> {
    parse_forest(input).map(|_| ())
}

/// The names of the terminals that would have been accepted where the
/// error is, by the head the error is of.
#[allow(dead_code)]
pub fn expected(error: &ParseError) -> Vec<&'static str> {
    let name = |kind: u16| TERMINAL_NAMES.get(kind as usize).copied().unwrap_or("end of input");
    error.expected(&TABLES).map(name).collect()
}
"#;
