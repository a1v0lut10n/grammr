// SPDX-License-Identifier: Apache-2.0

//! Lexer modes per parser state, and where a token must be lexed again.
//!
//! Lexing is context-aware: in an LR state only the terminals the state
//! has an action for are tried. States with the same set of terminals
//! share a *mode*, one automaton (design decision 1).
//!
//! A reduction changes the state, and so maybe the mode, while the
//! lookahead it was decided on stays. Decision 3 has the generator settle
//! statically whether the new mode would recognise that same token at
//! that position; where it would, the token is kept, and only where it
//! might not is it lexed again. [`Lexer::relex`] is that marking, and
//! [`Lexer::instabilities`] says what it is about.
//!
//! For the tables built here nothing is ever marked, and there is a
//! reason. A terminal the state reduced into has an action for is a
//! lookahead the reduction is valid on, so the state that reduces has an
//! action for it too: the new mode's terminals are a subset of the old
//! one's. And the lexer's choice is the best candidate in one order
//! (priority, string before regex, length, grammar order), so the best
//! of a set, if it is in a subset, is the best of the subset. The check
//! is made all the same, from the automata and not from this argument:
//! it is what will notice when something breaks the argument (`prefer`
//! and `finish`, which are not one order; modes merged to save tables;
//! GLR tables).

use crate::grammar::{Grammar, GrammarError, Layout};
use crate::lexer::{DEAD, LexerError, ModeTables, Recognizer, START, Ties};
use crate::runtime::lexer::Lexed;
use crate::table::{Action, Table};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexerMode {
    /// The grammar's terminals tried in this mode, ascending. A token's
    /// kind is its terminal's index in the grammar, in every mode.
    pub terminals: Vec<usize>,
    pub tables: ModeTables,
}

/// A token one mode recognises that another, entered by a reduction
/// with that token as lookahead, might recognise differently.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Instability {
    /// The mode the token was recognised in, and the one reduced into.
    pub from: usize,
    pub to: usize,
    /// The terminal recognised in `from`; `None` for layout.
    pub token: Option<usize>,
    /// What `to` can find at the same place in its stead: a terminal,
    /// or `None` for layout or nothing. The same terminal as `token`
    /// means the same terminal with another end.
    pub instead: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lexer {
    pub modes: Vec<LexerMode>,
    /// By LR state.
    pub mode_of_state: Vec<usize>,
    /// By LR state and terminal (the end of input last): after a
    /// reduction in the state on this lookahead, lex the lookahead again.
    pub relex: Vec<Vec<bool>>,
    /// The table entries that reduce: what `relex` is a subset of.
    pub reductions: usize,
    /// Why, for every entry marked.
    pub instabilities: Vec<Instability>,
    /// For a GLR parser: the sets of terminals that match the same
    /// text with nothing to choose between them. Set `i` is the kind
    /// `terminals + 1 + i` in the modes' tables.
    pub ties: Vec<Vec<u16>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModesError {
    Grammar(GrammarError),
    Lexer(LexerError),
}

impl fmt::Display for ModesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModesError::Grammar(e) => e.fmt(f),
            ModesError::Lexer(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ModesError {}

/// What [`Lexer::recognize`] counted on an accepted text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recognized {
    /// Tokens shifted.
    pub tokens: usize,
    /// Tokens lexed again after a reduction.
    pub relexed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejected {
    /// At byte `at`, none of the `expected` terminals is there, or one
    /// is that the state has no action for (the end of input).
    Unexpected { at: usize, expected: Vec<usize> },
    /// The table has a conflict here.
    Conflict { state: usize, terminal: usize },
    /// A token kept across a reduction is not what the new state's mode
    /// finds: the static check is wrong. Never expected.
    LexOnceViolated { at: usize, state: usize },
}

/// The kinds a pair of modes disagrees on: `(found by the first, found
/// by the second in its stead)`, with layout and nothing as `None`.
pub type Disagreements = BTreeSet<(Option<usize>, Option<usize>)>;

/// What can `from` find at a position where `to` finds something else,
/// or the same with another end? Walks the two automata side by side
/// over every byte string, remembering for each what it last accepted
/// and whether the two did so at the same place. (Every byte string:
/// that some are not UTF-8 can only add disagreements.)
pub fn disagreements(from: &ModeTables, to: &ModeTables) -> Disagreements {
    // A kind as the tables have it (kind + 1, 0 for none), with every
    // layout kind as one: which layout pattern matched does not matter.
    let class = |accept: u16, tables: &ModeTables| -> Option<Option<usize>> {
        match accept {
            0 => None,
            a if a > tables.first_layout_kind => Some(None),
            a => Some(Some(a as usize - 1)),
        }
    };
    let step = |tables: &ModeTables, state: u16, byte: usize| -> u16 {
        if state == DEAD {
            return DEAD;
        }
        tables.transitions[state as usize * tables.class_count + tables.classes[byte] as usize]
    };
    let mut out = Disagreements::new();
    // (state of `from`, of `to`, last accept of each, at the same place)
    type Pair = (u16, u16, u16, u16, bool);
    let start: Pair = (START, START, 0, 0, true);
    let mut seen: HashSet<Pair> = HashSet::from([start]);
    let mut todo = vec![start];
    let accepted = |last: (u16, u16, bool), a: u16, b: u16| match (a != 0, b != 0) {
        (true, true) => (a, b, true),
        (true, false) => (a, last.1, false),
        (false, true) => (last.0, b, false),
        (false, false) => last,
    };
    while let Some((a, b, last_a, last_b, same)) = todo.pop() {
        // The input may end here.
        let (end_a, end_b, end_same) = accepted(
            (last_a, last_b, same),
            from.accept_at_end[a as usize],
            to.accept_at_end[b as usize],
        );
        if let Some(found) = class(end_a, from) {
            let instead = class(end_b, to);
            if !(end_same && instead == Some(found)) {
                out.insert((found, instead.flatten()));
            }
        }
        if a == DEAD && b == DEAD {
            continue;
        }
        for byte in 0..256 {
            let (next_a, next_b) = (step(from, a, byte), step(to, b, byte));
            let (last_a, last_b, same) = accepted(
                (last_a, last_b, same),
                from.accept[next_a as usize],
                to.accept[next_b as usize],
            );
            let pair = (next_a, next_b, last_a, last_b, same);
            if seen.insert(pair) {
                todo.push(pair);
            }
        }
    }
    out
}

impl Lexer {
    /// The modes of the table's states, and the reductions after which
    /// the lookahead must be lexed again.
    pub fn build(grammar: &Grammar, table: &Table) -> Result<Lexer, ModesError> {
        Lexer::build_for(grammar, table, false)
    }

    /// [`Lexer::build`]; with `glr`, terminals that match the same
    /// text are not chosen between by their order in the grammar: they
    /// are found together (`ties`), for the parser to try each.
    pub fn build_for(grammar: &Grammar, table: &Table, glr: bool) -> Result<Lexer, ModesError> {
        // The kinds: terminals, the end of input, ties, then layout,
        // which with ties starts as high as it can.
        let ties = glr.then(|| Ties::new(table.end as u16 + 1));
        let first_layout_kind = match glr {
            // (One more than the patterns: what opens nested layout.)
            true => u16::MAX - 3 - grammar.layout().map_or(0, |l| l.patterns.len() as u16),
            false => table.end as u16,
        };
        let Layout {
            patterns: mut layout,
            nested,
        } = grammar.layout().map_err(ModesError::Grammar)?;
        // Layout that nests: what opens it is one more pattern to skip,
        // and what is inside has an automaton of its own, where what
        // opens is kind 0 and what closes kind 1.
        let nested = match nested {
            None => None,
            Some(nested) => {
                let mut inside = Vec::new();
                for &t in [nested.open, nested.close].iter().chain(&nested.inside) {
                    inside.push(grammar.lexer_terminal(t).map_err(ModesError::Grammar)?);
                }
                let names = inside.iter().map(|t| t.name.clone()).collect();
                let kinds: Vec<_> = (0u16..).zip(&inside).collect();
                let tables =
                    ModeTables::build_with_kinds(&kinds, &[], kinds.len() as u16, names, None)
                        .map_err(ModesError::Lexer)?;
                let kind = first_layout_kind + layout.len() as u16;
                layout.push(match &inside[0].recognizer {
                    Recognizer::Literal(text) => regex_syntax::escape(text),
                    Recognizer::Regex(pattern) => pattern.clone(),
                });
                Some(Box::new((kind, tables)))
            }
        };
        let names: Vec<String> = grammar.terminals.iter().map(|t| t.name.clone()).collect();
        let mut modes: Vec<LexerMode> = Vec::new();
        let mut mode_of: HashMap<Vec<usize>, usize> = HashMap::new();
        let mut mode_of_state = Vec::new();
        for state in &table.states {
            let terminals: Vec<usize> = (0..table.end)
                .filter(|&t| !state.actions[t].is_empty())
                .collect();
            if let Some(&mode) = mode_of.get(&terminals) {
                mode_of_state.push(mode);
                continue;
            }
            let mut with_kinds = Vec::new();
            for &t in &terminals {
                with_kinds.push(grammar.lexer_terminal(t).map_err(ModesError::Grammar)?);
            }
            let with_kinds: Vec<_> = terminals
                .iter()
                .map(|&t| t as u16)
                .zip(&with_kinds)
                .collect();
            let mut tables = ModeTables::build_with_kinds(
                &with_kinds,
                &layout,
                first_layout_kind,
                names.clone(),
                ties.as_ref(),
            )
            .map_err(ModesError::Lexer)?;
            mode_of.insert(terminals.clone(), modes.len());
            mode_of_state.push(modes.len());
            tables.nested = nested.clone();
            modes.push(LexerMode { terminals, tables });
        }

        // After a reduction by a production of length n in state s, the
        // parser is in the goto of a state n transitions back from s.
        let mut predecessors: Vec<Vec<usize>> = vec![Vec::new(); table.states.len()];
        for (from, state) in table.states.iter().enumerate() {
            let shifts = state.actions.iter().flatten().filter_map(|a| match a {
                Action::Shift(to) => Some(*to),
                _ => None,
            });
            for to in shifts.chain(state.gotos.iter().flatten().copied()) {
                predecessors[to].push(from);
            }
        }
        let mut compared: HashMap<(usize, usize), Disagreements> = HashMap::new();
        let mut relex = vec![vec![false; table.end + 1]; table.states.len()];
        let mut instabilities = BTreeSet::new();
        let mut reductions = 0;
        for (state, entry) in table.states.iter().enumerate() {
            for (terminal, actions) in entry.actions.iter().enumerate() {
                // A reduction, and how many states it goes back.
                let reduced: Vec<(usize, usize)> = actions
                    .iter()
                    .filter_map(|a| match *a {
                        Action::Reduce(production) => {
                            Some((production, grammar.productions[production].rhs.len()))
                        }
                        Action::ReduceNulled { production, length } => Some((production, length)),
                        _ => None,
                    })
                    .collect();
                reductions += usize::from(!reduced.is_empty());
                for (production, length) in reduced {
                    let production = &grammar.productions[production];
                    let mut origins = BTreeSet::from([state]);
                    for _ in 0..length {
                        origins = origins
                            .iter()
                            .flat_map(|&s| predecessors[s].iter().copied())
                            .collect();
                    }
                    for origin in origins {
                        let Some(target) = table.states[origin].gotos[production.nonterminal]
                        else {
                            continue;
                        };
                        // No action there: a syntax error whatever is lexed.
                        if table.states[target].actions[terminal].is_empty() {
                            continue;
                        }
                        let (from, to) = (mode_of_state[state], mode_of_state[target]);
                        if from == to {
                            continue;
                        }
                        let disagreements = compared.entry((from, to)).or_insert_with(|| {
                            disagreements(&modes[from].tables, &modes[to].tables)
                        });
                        // The lookahead is layout, then the token (or
                        // the end of input: layout only).
                        let token = (terminal < table.end).then_some(terminal);
                        for &(found, instead) in disagreements.iter() {
                            if found.is_none() || found == token {
                                relex[state][terminal] = true;
                                instabilities.insert(Instability {
                                    from,
                                    to,
                                    token: found,
                                    instead,
                                });
                            }
                        }
                    }
                }
            }
        }
        Ok(Lexer {
            modes,
            mode_of_state,
            relex,
            reductions,
            instabilities: instabilities.into_iter().collect(),
            ties: {
                let ties = ties.map_or_else(Vec::new, Ties::into_sets);
                if glr && table.end + 1 + ties.len() >= first_layout_kind as usize {
                    return Err(ModesError::Lexer(LexerError::TooManyTerminals));
                }
                ties
            },
        })
    }

    /// The table entries after whose reduction the lookahead is lexed
    /// again.
    pub fn relexed_entries(&self) -> usize {
        self.relex.iter().flatten().filter(|&&r| r).count()
    }

    /// An instability in words.
    pub fn describe(&self, grammar: &Grammar, instability: &Instability) -> String {
        // A kind above the terminals' is a tie: its terminals' names.
        let name = |t: Option<usize>, none: &'static str| -> String {
            let terminal = |t: usize| grammar.terminals[t].name.as_str();
            match t {
                None => none.to_string(),
                Some(t) if t < grammar.terminals.len() => terminal(t).to_string(),
                Some(t) => {
                    let tied = self.ties[t - grammar.terminals.len() - 1].iter();
                    let names: Vec<&str> = tied.map(|&t| terminal(t as usize)).collect();
                    format!("any of {}", names.join(", "))
                }
            }
        };
        let names = |mode: usize| -> BTreeMap<usize, &str> {
            let terminals = self.modes[mode].terminals.iter();
            terminals
                .map(|&t| (t, grammar.terminals[t].name.as_str()))
                .collect()
        };
        let (from, to) = (names(instability.from), names(instability.to));
        let added: Vec<&str> = to
            .iter()
            .filter(|(t, _)| !from.contains_key(t))
            .map(|(_, n)| *n)
            .collect();
        format!(
            "{} may be {} where a reduction adds {} to what is expected",
            name(instability.token, "layout"),
            match instability.instead {
                same if same == instability.token && same.is_some() =>
                    "longer or shorter".to_string(),
                other => name(other, "layout or nothing"),
            },
            added.join(", "),
        )
    }

    /// Lex and parse `text` as the generated parser will: each token in
    /// the mode of the state it is needed in, kept across reductions
    /// except where marked. A recognizer for checking modes and tables,
    /// not the runtime: it also lexes every kept token again, to check
    /// that it was right to keep it.
    pub fn recognize(
        &self,
        grammar: &Grammar,
        table: &Table,
        text: &str,
    ) -> Result<Recognized, Rejected> {
        let input = text.as_bytes();
        // (terminal, start, end), the end of input being a terminal.
        let lex = |state: usize, pos: usize| -> Result<(usize, usize, usize), Rejected> {
            let mode = &self.modes[self.mode_of_state[state]];
            match mode.tables.mode().next(input, pos as u32) {
                Lexed::Token(t) => Ok((t.kind as usize, t.start as usize, t.end as usize)),
                Lexed::End => Ok((table.end, input.len(), input.len())),
                Lexed::Error { at } => Err(Rejected::Unexpected {
                    at: at as usize,
                    expected: mode.terminals.clone(),
                }),
            }
        };
        let mut stack = vec![0];
        let mut pos = 0;
        let mut token = None;
        let mut counted = Recognized {
            tokens: 0,
            relexed: 0,
        };
        loop {
            let state = *stack.last().expect("the start state stays");
            let (terminal, start, end) = match token {
                Some(token) => token,
                None => lex(state, pos)?,
            };
            token = Some((terminal, start, end));
            let actions = &table.states[state].actions;
            match actions[terminal][..] {
                [] => {
                    let expected = (0..=table.end).filter(|&t| !actions[t].is_empty());
                    return Err(Rejected::Unexpected {
                        at: start,
                        expected: expected.collect(),
                    });
                }
                [Action::Shift(to)] => {
                    stack.push(to);
                    pos = end;
                    token = None;
                    counted.tokens += 1;
                }
                [Action::Reduce(production)] => {
                    let production = &grammar.productions[production];
                    stack.truncate(stack.len() - production.rhs.len());
                    let from = *stack.last().expect("the start state stays");
                    let to = table.states[from].gotos[production.nonterminal];
                    let to = to.expect("a goto for every reduction the table allows");
                    stack.push(to);
                    if self.relex[state][terminal] {
                        token = None;
                        counted.relexed += 1;
                    } else if !table.states[to].actions[terminal].is_empty()
                        && lex(to, pos) != Ok((terminal, start, end))
                    {
                        return Err(Rejected::LexOnceViolated {
                            at: start,
                            state: to,
                        });
                    }
                }
                [Action::Accept] => return Ok(counted),
                _ => return Err(Rejected::Conflict { state, terminal }),
            }
        }
    }
}
