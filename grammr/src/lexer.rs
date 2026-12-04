// SPDX-License-Identifier: Apache-2.0

//! The lexer generator: terminals in, the tables of a lexer mode out.
//!
//! A mode's automaton is the product of one leftmost-first automaton per
//! terminal, so each pattern keeps the meaning the regex crate gives it,
//! lazy quantifiers and alternation order included
//! (`docs/analysis/2026-12-04-lexer-mode-automaton-spike.md`).
//!
//! Which terminal wins is compiled into the tables. The rule, from the
//! design record's decision 1:
//!
//! 1. the highest priority;
//! 2. within it, a string terminal over any regex, however long the
//!    regex match, and the longer string over the shorter;
//! 3. among regexes, the longest match;
//! 4. then the order of the terminals.
//!
//! For a GLR parser the rule ends at 3: terminals it does not choose
//! between match together, as a *tie*, and the parser tries each (see
//! [`Ties`]).
//!
//! Layout ranks below every terminal: it is what is recognised where no
//! terminal matches.
//!
//! This is one mode over all the terminals given. Choosing modes per
//! parser state needs the LR automaton and is not here yet.

use crate::runtime::lexer::{Mode, Nested};

/// In [`ModeTables::transitions`], the state every automaton ends in
/// when no terminal can match any more, and the one it starts in.
pub const DEAD: u16 = 0;
pub const START: u16 = 1;
use regex_automata::dfa::{Automaton, StartKind, dense};
use regex_automata::nfa::thompson;
use regex_automata::util::primitives::StateID;
use regex_automata::util::start;
use regex_automata::{Anchored, MatchKind};
use regex_syntax::hir::{Hir, HirKind, Look, Repetition};
use std::collections::HashMap;
use std::fmt::{self, Write as _};

/// How a terminal is recognised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recognizer {
    /// The exact text.
    Literal(String),
    /// A regular expression in the regex crate's syntax, matched at the
    /// current position. No lookaround, no backreferences; `\b` is the
    /// ASCII word boundary.
    Regex(String),
}

/// A terminal of the grammar, as far as lexing is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    pub name: String,
    pub recognizer: Recognizer,
    /// Higher wins. rustemo's default is 10.
    pub priority: u32,
}

impl Terminal {
    pub fn literal(name: &str, text: &str) -> Terminal {
        Terminal {
            name: name.into(),
            recognizer: Recognizer::Literal(text.into()),
            priority: 10,
        }
    }

    pub fn regex(name: &str, pattern: &str) -> Terminal {
        Terminal {
            name: name.into(),
            recognizer: Recognizer::Regex(pattern.into()),
            priority: 10,
        }
    }

    pub fn with_priority(mut self, priority: u32) -> Terminal {
        self.priority = priority;
        self
    }
}

/// What one lexer mode recognises.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModeSpec {
    /// A token's kind is its terminal's index here.
    pub terminals: Vec<Terminal>,
    /// Patterns of what is skipped between tokens: whitespace, comments.
    pub layout: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LexerError {
    /// The pattern is not a regular expression the automaton builder
    /// accepts (syntax error, lookaround).
    Pattern { terminal: String, message: String },
    /// The terminal can match the empty string, so it would match
    /// everywhere and consume nothing.
    MatchesEmpty { terminal: String },
    /// The mode needs more states than a `u16` can number.
    TooManyStates,
    /// More byte classes than a `u8` can number cannot happen (there are
    /// 256 bytes); more kinds than a `u16` can.
    TooManyTerminals,
}

impl fmt::Display for LexerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LexerError::Pattern { terminal, message } => {
                write!(f, "terminal `{terminal}`: {message}")
            }
            LexerError::MatchesEmpty { terminal } => {
                write!(f, "terminal `{terminal}` can match the empty string")
            }
            LexerError::TooManyStates => f.write_str("the lexer mode needs more than 65535 states"),
            LexerError::TooManyTerminals => f.write_str("more than 65534 terminals"),
        }
    }
}

impl std::error::Error for LexerError {}

/// The tables of one lexer mode, as built. [`ModeTables::mode`] runs them;
/// [`ModeTables::emit`] writes them out as Rust source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeTables {
    pub classes: [u8; 256],
    pub class_count: usize,
    /// The automaton by state number: `transitions[state * class_count +
    /// class]` is the next state; for a state just entered on the byte
    /// at `i`, `accept[state]` is `kind + 1` if a terminal matched
    /// ending before that byte, and `accept_at_end[state]` the same
    /// when the input ends in the state.
    pub transitions: Vec<u16>,
    pub accept: Vec<u16>,
    pub accept_at_end: Vec<u16>,
    /// The same automaton as the runtime runs it: one row per state,
    /// states being row offsets (see `crate::runtime::lexer::Mode`).
    pub rows: Vec<u32>,
    pub first_layout_kind: u16,
    /// The terminals' names, by kind (layout not included).
    pub kind_names: Vec<String>,
    /// Layout that nests: the layout kind that opens it and the
    /// automaton of what is inside (`crate::runtime::lexer::Nested`). Set by
    /// whoever builds the modes of a grammar that has it.
    pub nested: Option<Box<(u16, ModeTables)>>,
}

/// The sets of terminals the modes of a GLR parser's lexer found
/// matching the same text with nothing to choose between them. A set
/// has a kind of its own, from `first_kind` up in the order found,
/// which is what the lexer reports: the kinds of a grammar's terminals
/// and of the end of input are below, those of layout above.
#[derive(Debug, Default)]
pub struct Ties {
    pub first_kind: u16,
    sets: std::cell::RefCell<Vec<Vec<u16>>>,
}

impl Ties {
    pub fn new(first_kind: u16) -> Ties {
        Ties {
            first_kind,
            sets: Default::default(),
        }
    }

    /// The kind of a set of terminals' kinds, ascending.
    fn kind(&self, set: Vec<u16>) -> u16 {
        let mut sets = self.sets.borrow_mut();
        let at = sets.iter().position(|s| *s == set).unwrap_or_else(|| {
            sets.push(set);
            sets.len() - 1
        });
        self.first_kind + at as u16
    }

    /// The sets, by kind less `first_kind`.
    pub fn into_sets(self) -> Vec<Vec<u16>> {
        self.sets.into_inner()
    }
}

/// One pattern of the mode: a terminal or a layout pattern.
struct Component {
    name: String,
    dfa: dense::DFA<Vec<u32>>,
    /// Higher wins; see the module documentation.
    rank: u32,
    /// What the accept tables say when it wins: its kind, plus one.
    accept: u16,
}

fn component(name: &str, pattern: &str, rank: u32, kind: u16) -> Result<Component, LexerError> {
    let error = |message: String| LexerError::Pattern {
        terminal: name.into(),
        message,
    };
    let hir = regex_syntax::parse(pattern).map_err(|e| error(e.to_string()))?;
    if hir.properties().minimum_len() == Some(0) {
        return Err(LexerError::MatchesEmpty {
            terminal: name.into(),
        });
    }
    let config = dense::Config::new()
        .match_kind(MatchKind::LeftmostFirst)
        .start_kind(StartKind::Anchored)
        .minimize(true);
    let nfa = thompson::Compiler::new()
        .build_from_hir(&ascii_word_boundaries(&hir))
        .map_err(|e| error(e.to_string()))?;
    let dfa = dense::Builder::new()
        .configure(config)
        .build_from_nfa(&nfa)
        .map_err(|e| error(e.to_string()))?;
    Ok(Component {
        name: name.into(),
        dfa,
        rank,
        accept: kind + 1,
    })
}

/// `\b` and `\B` as ASCII word boundaries (design decision 8): the
/// Unicode ones need the next whole character, which a byte automaton
/// cannot look at. Character classes stay Unicode.
fn ascii_word_boundaries(hir: &Hir) -> Hir {
    let each = |subs: &[Hir]| subs.iter().map(ascii_word_boundaries).collect();
    match hir.kind() {
        HirKind::Look(Look::WordUnicode) => Hir::look(Look::WordAscii),
        HirKind::Look(Look::WordUnicodeNegate) => Hir::look(Look::WordAsciiNegate),
        HirKind::Repetition(rep) => Hir::repetition(Repetition {
            sub: Box::new(ascii_word_boundaries(&rep.sub)),
            ..rep.clone()
        }),
        HirKind::Capture(capture) => ascii_word_boundaries(&capture.sub),
        HirKind::Concat(subs) => Hir::concat(each(subs)),
        HirKind::Alternation(subs) => Hir::alternation(each(subs)),
        _ => hir.clone(),
    }
}

impl ModeTables {
    /// Build the automaton of a mode.
    pub fn build(spec: &ModeSpec) -> Result<ModeTables, LexerError> {
        if spec.terminals.len() + spec.layout.len() >= u16::MAX as usize {
            return Err(LexerError::TooManyTerminals);
        }
        let terminals: Vec<(u16, &Terminal)> = (0..).zip(&spec.terminals).collect();
        let names = spec.terminals.iter().map(|t| t.name.clone()).collect();
        let end = spec.terminals.len() as u16;
        ModeTables::build_with_kinds(&terminals, &spec.layout, end, names, None)
    }

    /// Build the automaton of a mode whose terminals have the kinds
    /// given: a mode of some of a grammar's terminals, each keeping the
    /// kind it has in the grammar. Layout patterns get the kinds from
    /// `first_layout_kind` up; `kind_names` are the names of all kinds
    /// below it. The terminals' order breaks ties, as in [`ModeSpec`];
    /// with `ties`, it does not, and terminals that tie are reported
    /// together, as the kind `ties` gives their set.
    pub fn build_with_kinds(
        terminals: &[(u16, &Terminal)],
        layout: &[String],
        first_layout_kind: u16,
        kind_names: Vec<String>,
        ties: Option<&Ties>,
    ) -> Result<ModeTables, LexerError> {
        if first_layout_kind as usize + layout.len() >= u16::MAX as usize {
            return Err(LexerError::TooManyTerminals);
        }
        // Ranks: layout is 0; a terminal's is its priority, doubled, plus
        // one for a string terminal, plus one so that it is above layout.
        let mut components = Vec::new();
        for &(kind, t) in terminals {
            let (pattern, literal) = match &t.recognizer {
                Recognizer::Literal(text) => (regex_syntax::escape(text), 1),
                Recognizer::Regex(pattern) => (pattern.clone(), 0),
            };
            let rank = t.priority * 2 + literal + 1;
            components.push(component(&t.name, &pattern, rank, kind)?);
        }
        for (i, pattern) in layout.iter().enumerate() {
            let kind = first_layout_kind + i as u16;
            components.push(component(&format!("layout {i}"), pattern, 0, kind)?);
        }

        // A product state: where each component's automaton is, and the
        // highest rank that has matched so far. A component that can no
        // longer win (its rank is below that) is held in its dead state,
        // which is what lets the automaton stop early and keeps "the
        // highest rank wins" out of the lexer loop.
        type Key = (Vec<StateID>, u32);
        let dead_id = StateID::ZERO;
        for c in &components {
            debug_assert!(
                c.dfa.is_dead_state(dead_id),
                "{}: dead state is not 0",
                c.name
            );
        }
        // The best component in a match state, by rank and then by order,
        // as (rank, kind + 1). All of them match at the same position.
        let best = |tuple: &[StateID]| -> Option<(u32, u16)> {
            let matching =
                || (0..tuple.len()).filter(|&i| components[i].dfa.is_match_state(tuple[i]));
            let first = matching().max_by_key(|&i| (components[i].rank, std::cmp::Reverse(i)))?;
            let rank = components[first].rank;
            // Layout patterns (rank 0) never tie: which one it was
            // does not matter.
            if let (Some(ties), true) = (ties, rank > 0) {
                let tied = matching().filter(|&i| components[i].rank == rank);
                let mut tied: Vec<u16> = tied.map(|i| components[i].accept - 1).collect();
                if tied.len() > 1 {
                    tied.sort_unstable();
                    return Some((rank, ties.kind(tied) + 1));
                }
            }
            Some((rank, components[first].accept))
        };
        // Normalise a tuple reached with `seen` as the best rank so far:
        // its accept entry, and its key.
        let settle = |mut tuple: Vec<StateID>, seen: u32| -> (u16, Key) {
            let (accept, seen) = match best(&tuple) {
                Some((rank, accept)) if rank >= seen => (accept, rank),
                _ => (0, seen),
            };
            for (i, state) in tuple.iter_mut().enumerate() {
                if components[i].rank < seen {
                    *state = dead_id;
                }
            }
            (accept, (tuple, seen))
        };
        let all_dead =
            |tuple: &[StateID]| (0..tuple.len()).all(|i| components[i].dfa.is_dead_state(tuple[i]));

        let anchored = start::Config::new().anchored(Anchored::Yes);
        let mut start_tuple = Vec::new();
        for c in &components {
            let state = c
                .dfa
                .start_state(&anchored)
                .map_err(|e| LexerError::Pattern {
                    terminal: c.name.clone(),
                    message: e.to_string(),
                })?;
            start_tuple.push(state);
        }
        let dead_key: Key = (vec![dead_id; components.len()], 0);
        let start_key: Key = (start_tuple, 0);
        let mut ids: HashMap<Key, u16> = HashMap::new();
        ids.insert(dead_key.clone(), DEAD);
        ids.insert(start_key.clone(), START);
        let mut keys = vec![dead_key, start_key];
        // Indexed by state; `rows[state][byte]`.
        let mut rows: Vec<[u16; 256]> = Vec::new();
        let mut accept = vec![0u16, 0];
        let mut accept_at_end = Vec::new();

        let mut next = 0;
        while next < keys.len() {
            let (tuple, seen) = keys[next].clone();
            next += 1;
            let at_end: Vec<StateID> = (0..tuple.len())
                .map(|i| components[i].dfa.next_eoi_state(tuple[i]))
                .collect();
            accept_at_end.push(settle(at_end, seen).0);
            let mut row = [DEAD; 256];
            for byte in 0..=255u8 {
                let to: Vec<StateID> = (0..tuple.len())
                    .map(|i| components[i].dfa.next_state(tuple[i], byte))
                    .collect();
                let (accepted, mut key) = settle(to, seen);
                if accepted == 0 && all_dead(&key.0) {
                    key.1 = 0; // every way of dying is the one dead state
                }
                let id = match ids.get(&key) {
                    Some(&id) => id,
                    None => {
                        let id =
                            u16::try_from(keys.len()).map_err(|_| LexerError::TooManyStates)?;
                        ids.insert(key.clone(), id);
                        keys.push(key);
                        accept.push(accepted);
                        id
                    }
                };
                debug_assert_eq!(accept[id as usize], accepted, "accept depends on the path");
                row[byte as usize] = id;
            }
            rows.push(row);
        }

        // Bytes with the same column in every state form one class.
        let mut class_of_column: HashMap<Vec<u16>, u8> = HashMap::new();
        let mut classes = [0u8; 256];
        for byte in 0..256 {
            let column: Vec<u16> = rows.iter().map(|row| row[byte]).collect();
            let count = class_of_column.len() as u8;
            classes[byte] = *class_of_column.entry(column).or_insert(count);
        }
        let class_count = class_of_column.len();
        let mut representative = vec![0usize; class_count];
        for byte in (0..256).rev() {
            representative[classes[byte] as usize] = byte;
        }
        let transitions: Vec<u16> = rows
            .iter()
            .flat_map(|row| representative.iter().map(|&byte| row[byte]))
            .collect();
        let width = class_count + 2;
        let mut packed = Vec::with_capacity(accept.len() * width);
        for state in 0..accept.len() {
            packed.push(accept[state] as u32);
            packed.push(accept_at_end[state] as u32);
            let row = &transitions[state * class_count..][..class_count];
            packed.extend(row.iter().map(|&to| (to as usize * width) as u32));
        }

        Ok(ModeTables {
            classes,
            class_count,
            transitions,
            accept,
            accept_at_end,
            rows: packed,
            first_layout_kind,
            kind_names,
            nested: None,
        })
    }

    /// The number of states of the automaton.
    pub fn states(&self) -> usize {
        self.accept.len()
    }

    /// The tables in the form the runtime runs.
    pub fn mode(&self) -> Mode<'_, u32> {
        Mode {
            classes: &self.classes,
            rows: &self.rows,
            start: START as usize * (self.class_count + 2),
            first_layout_kind: self.first_layout_kind,
            nested: self.nested.as_deref().map(|(kind, inside)| Nested {
                kind: *kind,
                classes: &inside.classes,
                rows: &inside.rows,
                start: START as usize * (inside.class_count + 2),
            }),
        }
    }

    /// Do the rows fit `u16` entries? (A state is a row offset.)
    pub fn fits_u16(&self) -> bool {
        let inside = self.nested.as_deref();
        self.rows.len() <= u16::MAX as usize + 1
            && inside.is_none_or(|(_, inside)| inside.fits_u16())
    }

    /// The bytes of the tables as emitted, with `u16` or `u32` rows.
    pub fn bytes(&self, wide: bool) -> usize {
        256 + self.rows.len() * if wide { 4 } else { 2 }
    }

    /// The tables as Rust source: statics, a `MODE` to lex with, and a
    /// constant per terminal kind. Meant to be `include!`d in a module.
    pub fn emit(&self) -> String {
        let mut out = String::from("// Generated by grammr. Do not edit.\n\n");
        let entry = if self.fits_u16() { "u16" } else { "u32" };
        self.emit_statics(&mut out, "", entry);
        let _ = writeln!(
            out,
            "\npub static MODE: ::grammr::runtime::lexer::Mode<'static, {entry}> = {};",
            self.mode_literal("", "::grammr::runtime::lexer")
        );
        out.push_str("\n/// Token kinds, by terminal.\n#[allow(dead_code)]\npub mod kind {\n");
        for (kind, name) in self.kind_names.iter().enumerate() {
            let _ = writeln!(out, "    pub const {}: u16 = {kind};", constant_name(name));
        }
        out.push_str("}\n\n/// Terminal names, by kind.\n");
        let _ = writeln!(
            out,
            "#[allow(dead_code)]\npub static KIND_NAMES: [&str; {}] = [",
            self.kind_names.len()
        );
        for name in &self.kind_names {
            let _ = writeln!(out, "    {name:?},");
        }
        out.push_str("];\n");
        out
    }
}

impl ModeTables {
    /// The tables as statics named `<prefix>CLASSES` and `<prefix>ROWS`,
    /// the rows with entries of the type named.
    pub(crate) fn emit_statics(&self, out: &mut String, prefix: &str, entry: &str) {
        emit_table(out, &format!("{prefix}CLASSES"), "u8", &self.classes);
        emit_table(out, &format!("{prefix}ROWS"), entry, &self.rows);
    }

    /// A `Mode` value over those statics; `lexer` is the path of the
    /// runtime's lexer module.
    pub(crate) fn mode_literal(&self, prefix: &str, lexer: &str) -> String {
        format!(
            "{lexer}::Mode {{ classes: &{prefix}CLASSES, rows: &{prefix}ROWS, start: {}, \
             first_layout_kind: {}, nested: {} }}",
            START as usize * (self.class_count + 2),
            self.first_layout_kind,
            // What is inside is the same for every mode: emitted once,
            // as `NESTED_CLASSES` and `NESTED_ROWS`.
            match self.nested.as_deref() {
                None => "None".to_string(),
                Some((kind, inside)) => format!(
                    "Some({lexer}::Nested {{ kind: {kind}, classes: &NESTED_CLASSES, \
                     rows: &NESTED_ROWS, start: {} }})",
                    START as usize * (inside.class_count + 2)
                ),
            },
        )
    }
}

/// A static array, sixteen items to a line.
pub(crate) fn emit_table<T: fmt::Display>(out: &mut String, name: &str, ty: &str, items: &[T]) {
    let _ = writeln!(out, "pub static {name}: [{ty}; {}] = [", items.len());
    for line in items.chunks(16) {
        out.push_str("   ");
        for item in line {
            let _ = write!(out, " {item},");
        }
        out.push('\n');
    }
    out.push_str("];\n");
}

/// `QuotedStringDouble` and `quoted_string` both become
/// `QUOTED_STRING_DOUBLE`-style constant names.
pub(crate) fn constant_name(name: &str) -> String {
    let mut out = String::new();
    let mut previous_lower = false;
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() {
            out.push('_');
            previous_lower = false;
            continue;
        }
        if c.is_ascii_uppercase() && previous_lower {
            out.push('_');
        }
        previous_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        out.push(c.to_ascii_uppercase());
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}
