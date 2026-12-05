// SPDX-License-Identifier: Apache-2.0

//! The LR table builder: a [`Grammar`] in, the LR automaton and its
//! action and goto tables out.
//!
//! The construction is LR(1) with states of the same core merged where
//! Pager's weak compatibility allows it, which keeps the power of LR(1)
//! at close to the size of LALR(1). rustemo does the same (its
//! `LALR_PAGER`, the default), so its tables are the yardstick.
//!
//! Conflicts are resolved by the grammar's priorities and associativity
//! with rustemo's rules, ported from `calculate_reductions` in
//! rustemo-compiler's `table/mod.rs` (Copyright 2022 Igor Dejanović,
//! Apache-2.0 OR MIT), except that a terminal's associativity means what
//! a production's does (see `reduce`). What stays unresolved is
//! reported, not decided: [`Table::conflicts`].
//!
//! Not here yet: emitting the tables, the runtime driver, and GLR
//! (right-nulled tables). Nor the lexer modes: each state's set of
//! terminals with an action is what a mode per state is built from
//! (design decision 1), and the one mode over all terminals that the
//! lexer generator has so far is a stage on the way there, not the plan.

use crate::constraints::Order;
use crate::grammar::{Associativity, DEFAULT_PRIORITY, Grammar, GrammarError, Symbol};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;

/// Which states with the same items but different lookaheads become one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Merge {
    /// None: canonical LR(1). The largest automaton.
    Canonical,
    /// Those that are weakly compatible (Pager's test in Menhir's
    /// variant): merging them cannot make a conflict that LR(1) does not
    /// have.
    #[default]
    Pager,
    /// All of them: LALR(1). Can add reduce/reduce conflicts.
    Lalr,
}

/// The defaults are rustemo's for LR parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub merge: Merge,
    /// On a shift/reduce conflict nothing else decides, shift, unless the
    /// production says `nops`. Off by default.
    pub prefer_shifts: bool,
    /// The same when the reduction is of an empty production (`nopse`
    /// opts out). On by default.
    pub prefer_shifts_over_empty: bool,
    /// On a reduce/reduce conflict priorities do not decide, drop the
    /// empty reductions. On by default; a GLR table would keep them.
    pub prefer_non_empty_reductions: bool,
    /// Right-nulled reductions, for GLR (RNGLR, Scott and Johnstone
    /// 2006): an item reduces as soon as what is left after the dot can
    /// derive nothing, by the symbols before the dot. A table with them
    /// has conflicts wherever a production ends in something nullable,
    /// so an LR driver cannot run it.
    pub right_nulled: bool,
}

impl Options {
    /// For a GLR parser: right-nulled reductions, and no preference
    /// where priority and associativity do not decide, since the
    /// parser follows every action. rustemo's GLR settings.
    pub fn glr() -> Self {
        Options {
            merge: Merge::Pager,
            prefer_shifts: false,
            prefer_shifts_over_empty: false,
            prefer_non_empty_reductions: false,
            right_nulled: true,
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Options {
            merge: Merge::Pager,
            prefer_shifts: false,
            prefer_shifts_over_empty: true,
            prefer_non_empty_reductions: true,
            right_nulled: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    /// Consume the token and go to the state.
    Shift(usize),
    /// Reduce by the production, an index into [`Grammar::productions`].
    Reduce(usize),
    /// Reduce by the production with only its first `length` symbols on
    /// the stack: the rest derive nothing. In right-nulled tables only.
    ReduceNulled {
        production: usize,
        length: usize,
    },
    Accept,
}

/// A production with a position in it: `(production, dot)`. The
/// production [`Table::augmented`] is the added `S': Start`.
pub type Item = (usize, usize);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// The items the state is made of, without those its closure adds.
    pub kernel: Vec<Item>,
    /// By terminal, the end of input ([`Table::end`]) last. More than
    /// one action is a conflict; none is a syntax error.
    pub actions: Vec<Vec<Action>>,
    /// By nonterminal.
    pub gotos: Vec<Option<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// State 0 is the start state.
    pub states: Vec<State>,
    /// The terminal index that stands for the end of input: one past the
    /// grammar's terminals.
    pub end: usize,
    /// The production index that stands for `S': Start`: one past the
    /// grammar's productions.
    pub augmented: usize,
    /// Under a `constraints` section: where two productions met whose
    /// priorities the constraints do not order. Whether a conflict is
    /// left there is for [`Table::conflicts`] to say.
    pub unordered: Vec<Unordered>,
}

/// Two productions the constraints do not order, and the entry of the
/// table that asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Unordered {
    pub state: usize,
    pub terminal: usize,
    /// The production to reduce by, and the one it met.
    pub productions: (usize, usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub state: usize,
    pub terminal: usize,
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableError {
    /// The grammar has terminals or layout only.
    NoStartRule,
    /// The `constraints` section cannot be decided by: it is not
    /// claimr, it contradicts itself, or this grammr was built without
    /// the feature `constraints`.
    Constraints(GrammarError),
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TableError::NoStartRule => f.write_str("the grammar has no start rule"),
            TableError::Constraints(error) => error.fmt(f),
        }
    }
}

/// How the priorities of two productions compare, and how a production
/// associates: by the numbers and words in the grammar's braces, or,
/// for a grammar with a `constraints` section, by what that section
/// entails. There a priority is known against another only if the
/// constraints say so: no number is assumed for a production that
/// states none.
enum Precedence<'g> {
    Numbers(&'g Grammar),
    Constraints(Box<Order>),
}

impl Precedence<'_> {
    /// `None`: not ordered.
    fn compare(&mut self, p: usize, q: usize) -> Option<Ordering> {
        match self {
            Precedence::Numbers(grammar) => {
                let priority = |p: usize| grammar.productions[p].priority;
                Some(priority(p).cmp(&priority(q)))
            }
            Precedence::Constraints(order) => order.compare(p, q),
        }
    }

    /// Against accepting, which has the priority of a production that
    /// states none.
    fn compare_unstated(&mut self, p: usize) -> Option<Ordering> {
        match self {
            Precedence::Numbers(grammar) => {
                Some(grammar.productions[p].priority.cmp(&DEFAULT_PRIORITY))
            }
            Precedence::Constraints(_) => None,
        }
    }

    fn associativity(&mut self, p: usize) -> Associativity {
        match self {
            Precedence::Numbers(grammar) => grammar.productions[p].associativity,
            Precedence::Constraints(order) => order.associativity(p),
        }
    }

    /// Whether the two productions are said not to mix: neither is
    /// above the other, on purpose. Under a `constraints` section only.
    fn apart(&mut self, p: usize, q: usize) -> bool {
        match self {
            Precedence::Numbers(_) => false,
            Precedence::Constraints(order) => order.apart(p, q),
        }
    }

    /// Of a terminal; the end of input has none.
    fn terminal_associativity(&mut self, grammar: &Grammar, t: usize) -> Associativity {
        if t >= grammar.terminals.len() {
            return Associativity::None;
        }
        match self {
            Precedence::Numbers(grammar) => grammar.terminals[t].associativity,
            Precedence::Constraints(order) => order.terminal_associativity(t),
        }
    }
}

impl std::error::Error for TableError {}

/// Why [`Table::recognize`] did not accept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejection {
    /// The token at index `at` (the end of input, if past the last) is
    /// none of `expected`.
    Unexpected { at: usize, expected: Vec<usize> },
    /// The table has a conflict here, and this is an LR recognizer.
    Conflict { state: usize, terminal: usize },
}

type Lookaheads = BTreeSet<usize>;
/// Items with their lookaheads: a state's kernel, or its closure.
type Items = BTreeMap<Item, Lookaheads>;

struct Builder<'g> {
    grammar: &'g Grammar,
    end: usize,
    augmented: usize,
    start: usize,
    nullable: Vec<bool>,
    first: Vec<Lookaheads>,
}

impl Builder<'_> {
    fn rhs(&self, production: usize) -> Vec<Symbol> {
        if production == self.augmented {
            return vec![Symbol::NonTerminal(self.start)];
        }
        let production = &self.grammar.productions[production];
        production.rhs.iter().map(|e| e.symbol).collect()
    }

    fn sets(&mut self) {
        let grammar = self.grammar;
        loop {
            let mut changed = false;
            for production in &grammar.productions {
                let lhs = production.nonterminal;
                let mut all_nullable = true;
                for element in &production.rhs {
                    match element.symbol {
                        Symbol::Terminal(t) => {
                            changed |= self.first[lhs].insert(t);
                            all_nullable = false;
                        }
                        Symbol::NonTerminal(n) => {
                            let from = self.first[n].clone();
                            let before = self.first[lhs].len();
                            self.first[lhs].extend(from);
                            changed |= self.first[lhs].len() != before;
                            all_nullable = self.nullable[n];
                        }
                    }
                    if !all_nullable {
                        break;
                    }
                }
                if all_nullable && !self.nullable[lhs] {
                    self.nullable[lhs] = true;
                    changed = true;
                }
            }
            if !changed {
                return;
            }
        }
    }

    /// FIRST of `symbols` followed by any of `after`.
    fn first_of(&self, symbols: &[Symbol], after: &Lookaheads) -> Lookaheads {
        let mut out = Lookaheads::new();
        for symbol in symbols {
            match *symbol {
                Symbol::Terminal(t) => {
                    out.insert(t);
                    return out;
                }
                Symbol::NonTerminal(n) => {
                    out.extend(self.first[n].iter().copied());
                    if !self.nullable[n] {
                        return out;
                    }
                }
            }
        }
        out.extend(after.iter().copied());
        out
    }

    fn closure(&self, kernel: &Items) -> Items {
        let mut items = kernel.clone();
        let mut todo: VecDeque<Item> = kernel.keys().copied().collect();
        while let Some(item) = todo.pop_front() {
            let rhs = self.rhs(item.0);
            let Some(&Symbol::NonTerminal(next)) = rhs.get(item.1) else {
                continue;
            };
            let lookaheads = self.first_of(&rhs[item.1 + 1..], &items[&item]);
            for &production in &self.grammar.nonterminals[next].productions {
                let entry = items.entry((production, 0)).or_default();
                let before = entry.len();
                entry.extend(lookaheads.iter().copied());
                if entry.len() != before || before == 0 {
                    todo.push_back((production, 0));
                }
            }
        }
        items
    }

    /// The kernels a state's closure leads to, by the symbol moved over.
    fn successors(&self, closure: &Items) -> BTreeMap<Symbol, Items> {
        let mut out: BTreeMap<Symbol, Items> = BTreeMap::new();
        for (&(production, dot), lookaheads) in closure {
            if let Some(&symbol) = self.rhs(production).get(dot) {
                out.entry(symbol)
                    .or_default()
                    .entry((production, dot + 1))
                    .or_default()
                    .extend(lookaheads.iter().copied());
            }
        }
        out
    }
}

/// May a state with these lookaheads take those in (same items in both)?
fn compatible(merge: Merge, old: &Items, new: &Items) -> bool {
    match merge {
        Merge::Lalr => true,
        Merge::Canonical => old == new,
        // Pager's weak compatibility, tested per terminal as Menhir does
        // (Denny and Malloy 2010, definition 2.29): a terminal the merge
        // would bring from one item's lookaheads to another's must
        // already be shared by the two, on either side. Then whatever
        // conflict the merge makes on that terminal is one LR(1) has too.
        // Pager's own test asks only for some shared terminal, and can
        // add reduce/reduce conflicts on the others.
        Merge::Pager => {
            let pairs: Vec<(&Lookaheads, &Lookaheads)> = old.values().zip(new.values()).collect();
            pairs.iter().enumerate().all(|(i, (old_i, new_i))| {
                pairs[i + 1..].iter().all(|(old_j, new_j)| {
                    let crossing = old_i.intersection(new_j).chain(old_j.intersection(new_i));
                    crossing.into_iter().all(|t| {
                        (old_i.contains(t) && old_j.contains(t))
                            || (new_i.contains(t) && new_j.contains(t))
                    })
                })
            })
        }
    }
}

impl Table {
    pub fn build(grammar: &Grammar, options: &Options) -> Result<Table, TableError> {
        let start = grammar.start.ok_or(TableError::NoStartRule)?;
        let mut builder = Builder {
            grammar,
            end: grammar.terminals.len(),
            augmented: grammar.productions.len(),
            start,
            nullable: vec![false; grammar.nonterminals.len()],
            first: vec![Lookaheads::new(); grammar.nonterminals.len()],
        };
        builder.sets();
        let builder = builder;
        let mut precedence = match &grammar.constraints {
            None => Precedence::Numbers(grammar),
            Some(_) => Precedence::Constraints(Box::new(
                Order::new(grammar).map_err(TableError::Constraints)?,
            )),
        };
        let mut unordered = BTreeSet::new();

        // The automaton. A state's lookaheads can grow after it is made,
        // when another kernel merges into it; it is then done again, and
        // what it leads to takes the new lookaheads in or is replaced.
        let mut kernels: Vec<Items> = vec![Items::from([(
            (builder.augmented, 0),
            Lookaheads::from([builder.end]),
        )])];
        let mut transitions: Vec<BTreeMap<Symbol, usize>> = vec![BTreeMap::new()];
        let mut same_core: HashMap<Vec<Item>, Vec<usize>> = HashMap::new();
        same_core.insert(kernels[0].keys().copied().collect(), vec![0]);
        let mut todo = VecDeque::from([0]);
        while let Some(state) = todo.pop_front() {
            let closure = builder.closure(&kernels[state]);
            for (symbol, kernel) in builder.successors(&closure) {
                let covers = |old: &Items| kernel.iter().all(|(item, la)| la.is_subset(&old[item]));
                let current = transitions[state].get(&symbol).copied();
                if current.is_some_and(|target| covers(&kernels[target])) {
                    continue;
                }
                let core: Vec<Item> = kernel.keys().copied().collect();
                let candidates = same_core.entry(core).or_default();
                let found = current
                    .into_iter()
                    .chain(candidates.iter().copied())
                    .find(|&c| compatible(options.merge, &kernels[c], &kernel));
                let target = match found {
                    Some(target) => {
                        if !covers(&kernels[target]) {
                            for (item, lookaheads) in &kernel {
                                let old = kernels[target].get_mut(item).expect("same core");
                                old.extend(lookaheads.iter().copied());
                            }
                            if !todo.contains(&target) {
                                todo.push_back(target);
                            }
                        }
                        target
                    }
                    None => {
                        let target = kernels.len();
                        candidates.push(target);
                        kernels.push(kernel);
                        transitions.push(BTreeMap::new());
                        todo.push_back(target);
                        target
                    }
                };
                transitions[state].insert(symbol, target);
            }
        }

        // Replacing a transition can leave a state unreachable. Keep the
        // reachable ones, numbered breadth first from the start state.
        let mut number = vec![usize::MAX; kernels.len()];
        let mut order = vec![0];
        number[0] = 0;
        let mut next = 0;
        while next < order.len() {
            for &target in transitions[order[next]].values() {
                if number[target] == usize::MAX {
                    number[target] = order.len();
                    order.push(target);
                }
            }
            next += 1;
        }

        let mut states = Vec::new();
        for &old in &order {
            let closure = builder.closure(&kernels[old]);
            let mut actions: Vec<Vec<Action>> = vec![Vec::new(); builder.end + 1];
            let mut gotos = vec![None; grammar.nonterminals.len()];
            for (&symbol, &target) in &transitions[old] {
                match symbol {
                    Symbol::Terminal(t) => actions[t].push(Action::Shift(number[target])),
                    Symbol::NonTerminal(n) => gotos[n] = Some(number[target]),
                }
            }
            // The productions a terminal would be shifted in here: its
            // priority when shifted is the highest of theirs.
            let mut shifting: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
            for &(production, dot) in closure.keys() {
                if let Some(&Symbol::Terminal(t)) = builder.rhs(production).get(dot) {
                    shifting.entry(t).or_default().insert(production);
                }
            }
            let none = BTreeSet::new();
            for (&(production, dot), lookaheads) in &closure {
                let rhs = builder.rhs(production);
                let complete = dot == rhs.len();
                if production == builder.augmented {
                    // Accepting is never right-nulled: a start rule
                    // that derives nothing is reduced first.
                    if complete {
                        actions[builder.end].push(Action::Accept);
                    }
                    continue;
                }
                let nulled = |symbol: &Symbol| match *symbol {
                    Symbol::NonTerminal(n) => builder.nullable[n],
                    Symbol::Terminal(_) => false,
                };
                let new = if complete {
                    Action::Reduce(production)
                } else if options.right_nulled && rhs[dot..].iter().all(nulled) {
                    Action::ReduceNulled {
                        production,
                        length: dot,
                    }
                } else {
                    continue;
                };
                for &terminal in lookaheads {
                    let mut not_ordered = Vec::new();
                    reduce(
                        grammar,
                        options,
                        &mut precedence,
                        &mut actions[terminal],
                        (new, production),
                        terminal,
                        shifting.get(&terminal).unwrap_or(&none),
                        &mut not_ordered,
                    );
                    unordered.extend(not_ordered.into_iter().map(|other| Unordered {
                        state: states.len(),
                        terminal,
                        productions: (production, other),
                    }));
                }
            }
            states.push(State {
                kernel: kernels[old].keys().copied().collect(),
                actions,
                gotos,
            });
        }
        if let Precedence::Constraints(order) = precedence {
            order.finish().map_err(TableError::Constraints)?;
        }
        Ok(Table {
            states,
            end: builder.end,
            augmented: builder.augmented,
            unordered: unordered.into_iter().collect(),
        })
    }

    /// The entries with more than one action left.
    pub fn conflicts(&self) -> Vec<Conflict> {
        let mut out = Vec::new();
        for (state, entry) in self.states.iter().enumerate() {
            for (terminal, actions) in entry.actions.iter().enumerate() {
                if actions.len() > 1 {
                    out.push(Conflict {
                        state,
                        terminal,
                        actions: actions.clone(),
                    });
                }
            }
        }
        out
    }

    /// A conflict in words: the state's items, the terminal, the actions.
    pub fn describe(&self, grammar: &Grammar, conflict: &Conflict) -> String {
        let terminal = |t: usize| grammar.terminals.get(t).map_or("end of input", |t| &t.name);
        let mut out = format!(
            "state {} on {}:",
            conflict.state,
            terminal(conflict.terminal)
        );
        for action in &conflict.actions {
            out.push_str(&match *action {
                Action::Shift(state) => format!(" shift to {state};"),
                Action::Reduce(p) => format!(" reduce `{}`;", grammar.production_text(p)),
                Action::ReduceNulled { production, length } => format!(
                    " reduce `{}` after {length};",
                    grammar.production_text(production)
                ),
                Action::Accept => " accept;".to_string(),
            });
        }
        out.push_str(" in");
        for &(production, dot) in &self.states[conflict.state].kernel {
            if production == self.augmented {
                out.push_str(" [start]");
                continue;
            }
            let p = &grammar.productions[production];
            out.push_str(&format!(" [{}:", grammar.nonterminals[p.nonterminal].name));
            for (i, element) in p.rhs.iter().enumerate() {
                out.push_str(if i == dot { " ." } else { "" });
                out.push(' ');
                out.push_str(grammar.symbol_name(element.symbol));
            }
            out.push_str(if dot == p.rhs.len() { " .]" } else { "]" });
        }
        let here = |u: &&Unordered| u.state == conflict.state && u.terminal == conflict.terminal;
        // As the section would write them: quoted, if not a plain name.
        let quoted = |name: String| match name.contains('#') {
            true => format!("'{name}'"),
            false => name,
        };
        let names: Vec<String> = grammar.production_names().into_iter().map(quoted).collect();
        let mut pairs: Vec<String> = Vec::new();
        for &Unordered { productions, .. } in self.unordered.iter().filter(here) {
            let (p, q) = (&names[productions.0], &names[productions.1]);
            let pair = format!("`prio({p})` and `prio({q})`");
            if !pairs.contains(&pair) {
                pairs.push(pair);
            }
        }
        if !pairs.is_empty() {
            out.push_str("; the constraints do not order ");
            out.push_str(&pairs.join(", "));
        }
        out
    }

    /// Run the table over a sequence of terminals: does the grammar
    /// derive it? A plain LR recognizer for checking tables, not the
    /// runtime: it builds nothing and is not meant to be fast.
    pub fn recognize(&self, grammar: &Grammar, tokens: &[usize]) -> Result<(), Rejection> {
        let mut stack = vec![0];
        let mut at = 0;
        loop {
            let state = *stack.last().expect("the start state stays");
            let terminal = tokens.get(at).copied().unwrap_or(self.end);
            let actions = &self.states[state].actions;
            match actions[terminal][..] {
                [] => {
                    let expected = (0..=self.end).filter(|&t| !actions[t].is_empty());
                    return Err(Rejection::Unexpected {
                        at,
                        expected: expected.collect(),
                    });
                }
                [Action::Shift(to)] => {
                    stack.push(to);
                    at += 1;
                }
                [Action::Reduce(production)] => {
                    let production = &grammar.productions[production];
                    stack.truncate(stack.len() - production.rhs.len());
                    let from = *stack.last().expect("the start state stays");
                    let to = self.states[from].gotos[production.nonterminal];
                    stack.push(to.expect("a goto for every reduction the table allows"));
                }
                [Action::Accept] => return Ok(()),
                _ => return Err(Rejection::Conflict { state, terminal }),
            }
        }
    }
}

/// Add the reduction by `production` on `terminal` to the entry, or
/// resolve the conflict it makes with what is there. `shifting` are the
/// productions the terminal would be shifted in, if the state shifts
/// it: its priority when shifted is the highest of theirs.
///
/// rustemo's rules, in its order, with one correction (below):
///
/// - against a shift (or accept): the higher priority wins; on a tie the
///   terminal's associativity decides before the production's, `left`
///   (or `reduce`) meaning reduce and `right` (or `shift`) meaning
///   shift; with no associativity the options decide, and otherwise
///   both stay;
/// - against other reductions: a priority above all of them replaces
///   them, one below all of them is dropped; otherwise non-empty
///   reductions are preferred, if the options say so.
///
/// The correction: in rustemo 0.9.1 a terminal's associativity works the
/// other way round from a production's (a terminal marked `right` or
/// `shift` makes the reduction win). Here the words mean the same on
/// both.
///
/// Under a `constraints` section priorities may not be ordered
/// ([`Precedence`]). Then nothing is higher and nothing is a tie:
/// associativity is not asked, and the options decide or both stay.
/// What was not ordered goes to `unordered`. There a production or a
/// terminal may also associate neither way, and two productions may
/// be apart, not to mix: in both cases the shift and the reduction
/// both go, and the terminal is a syntax error in the state.
#[allow(clippy::too_many_arguments)]
fn reduce(
    grammar: &Grammar,
    options: &Options,
    precedence: &mut Precedence,
    actions: &mut Vec<Action>,
    (new, production): (Action, usize),
    terminal: usize,
    shifting: &BTreeSet<usize>,
    unordered: &mut Vec<usize>,
) {
    let reduction = |a: &Action| match *a {
        Action::Reduce(production) | Action::ReduceNulled { production, .. } => Some(production),
        _ => Option::None,
    };
    if actions.is_empty() {
        actions.push(new);
        return;
    }
    let p = &grammar.productions[production];
    let is_shift = |a: &Action| matches!(a, Action::Shift(_) | Action::Accept);
    let mut reduces = true;
    if let Some(shift) = actions.iter().copied().find(is_shift) {
        // Against the highest of the productions shifting: below it if
        // below one of them, above it if above them all.
        let mut apart = false;
        let against_shift = match shift {
            Action::Accept => precedence.compare_unstated(production),
            _ => {
                let mut against = Some(Ordering::Greater);
                for &other in shifting {
                    match precedence.compare(production, other) {
                        Some(Ordering::Less) => {
                            against = Some(Ordering::Less);
                            break;
                        }
                        Some(Ordering::Equal) if against.is_some() => {
                            against = Some(Ordering::Equal)
                        }
                        Some(_) => {}
                        // Not ordered because they are not to mix
                        // is an answer, not a question left open.
                        Option::None if precedence.apart(production, other) => apart = true,
                        Option::None => {
                            unordered.push(other);
                            against = Option::None;
                        }
                    }
                }
                against
            }
        };
        // Below one of them is still below. Otherwise, apart from one
        // of them, neither the shift nor the reduction is right.
        let apart = apart && against_shift != Some(Ordering::Less);
        use Associativity::{Left, NonAssociative, None, Right};
        let associativity = match against_shift {
            Some(Ordering::Equal) => (
                precedence.associativity(production),
                precedence.terminal_associativity(grammar, terminal),
            ),
            _ => (None, None),
        };
        // `Some(true)`: the reduction wins; `Some(false)`: the shift.
        let mut neither = apart;
        let reduce_wins = match against_shift {
            _ if apart => Some(false),
            Some(Ordering::Less) => Some(false),
            Some(Ordering::Greater) => Some(true),
            Some(Ordering::Equal) | Option::None => match associativity {
                (_, Left) | (Left, None) => Some(true),
                (_, Right) | (Right, None) => Some(false),
                // Neither is right: the entry is left without both,
                // and the terminal is a syntax error here.
                (_, NonAssociative) | (NonAssociative, None) => {
                    neither = true;
                    Some(false)
                }
                (None, None) => {
                    let prefer_shift = if p.rhs.is_empty() {
                        options.prefer_shifts_over_empty && !p.nopse
                    } else {
                        options.prefer_shifts && !p.nops
                    };
                    if prefer_shift {
                        Some(false)
                    } else {
                        Option::None
                    }
                }
            },
        };
        if neither {
            actions.retain(|a| !is_shift(a));
        }
        match reduce_wins {
            Some(true) => actions.retain(|a| !is_shift(a)),
            Some(false) => reduces = false,
            Option::None => {}
        }
    }
    if !reduces {
        return;
    }
    let others: Vec<usize> = actions.iter().filter_map(reduction).collect();
    let against: Vec<Option<Ordering>> = others
        .iter()
        .map(|&other| {
            let against = precedence.compare(production, other);
            if against.is_none() {
                unordered.push(other);
            }
            against
        })
        .collect();
    if others.is_empty() {
        actions.push(new);
    } else if against.iter().all(|&a| a == Some(Ordering::Less)) {
        // Below every reduction that is there: dropped.
    } else if against.iter().all(|&a| a == Some(Ordering::Greater)) {
        actions.retain(|a| reduction(a).is_none());
        actions.push(new);
    } else if options.prefer_non_empty_reductions {
        actions.retain(
            |a| !matches!(a, Action::Reduce(other) if grammar.productions[*other].rhs.is_empty()),
        );
        if !p.rhs.is_empty() || actions.is_empty() {
            actions.push(new);
        }
    } else {
        actions.push(new);
    }
}
