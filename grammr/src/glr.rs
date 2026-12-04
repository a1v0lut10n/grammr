// SPDX-License-Identifier: Apache-2.0

//! The GLR driver: for grammars an LR table has conflicts on. It
//! follows every action of an entry, on a stack that is a graph, and
//! what it returns is a forest: every tree the input has, sharing what
//! the trees share.
//!
//! The algorithm is RNGLR (Scott and Johnstone, "Right nulled GLR
//! parsers", 2006), as in rustemo's GLR parser, from which the handling
//! of lookaheads per head is taken: right-nulled reductions in the
//! table make a reduction start only where an edge is new, so nothing
//! is reduced twice and nothing is missed, empty rules or not.
//!
//! Three things differ from the textbook, all because of the lexer:
//!
//! - There is no token stream. A head lexes its own lookahead, in the
//!   mode of its state, as the LR driver does; two heads at one
//!   position may see different tokens.
//! - So a level of the stack is a byte position, not a token count, and
//!   the levels still to do are kept ordered: tokens of different
//!   lengths lead to different levels.
//! - A reduction's lookahead is that of the head it starts from.
//!
//! Stack and forest are flat vectors of small records that refer to
//! each other by index. Nothing is reference counted.

use super::lexer::{Entry, Lexed, Token};
use super::parser::{ACCEPT, Actions, ERROR, ParseError, Tables, Tree, TreeBuilder};

const NONE: u32 = u32::MAX;

/// The tables of a grammar for the GLR driver.
///
/// `lr.rows` is laid out as for the LR driver, with one more kind of
/// action entry: a multiple of four above zero is `(index + 1) << 2`,
/// the place in `multiple` of an entry with more than one action,
/// stored as their number and then the actions.
#[derive(Debug, Clone, Copy)]
pub struct GlrTables<'a, E = u16> {
    pub lr: Tables<'a, E>,
    pub multiple: &'a [u32],
    /// The symbols of production `p` are those of `rhs` from
    /// `rhs_start[p]` up to `rhs_start[p + 1]`: a terminal is its kind,
    /// a nonterminal `terminals + 1` plus its number.
    pub rhs_start: &'a [u32],
    pub rhs: &'a [u16],
    /// The productions by which nonterminal `n` derives nothing are
    /// those of `nulled` from `nulled_start[n]` up to
    /// `nulled_start[n + 1]`. The first of them ends: following the
    /// first production of each of its symbols comes to no symbols.
    pub nulled_start: &'a [u32],
    pub nulled: &'a [u16],
    /// By nonterminal, in how many ways it derives nothing: 0 if it
    /// cannot, `u64::MAX` for endlessly many (`A: A | EMPTY`).
    pub nulled_count: &'a [u64],
}

/// A node of a [`Forest`]: a token, or a nonterminal over a span with
/// every way it derives that span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForestNode {
    /// The token's kind, or the nonterminal's number.
    pub symbol: u16,
    pub is_token: bool,
    pub start: u32,
    pub end: u32,
    first_family: u32,
}

/// One way a node derives its span: a production and its children. A
/// production's last symbols may be missing: they derive nothing.
#[derive(Debug, Clone, Copy)]
struct Family {
    production: u16,
    first_child: u32,
    children: u32,
    /// Where the symbols that are missing derive nothing: where the
    /// lookahead started when the parser reduced.
    nulled_at: u32,
    /// In how many ways they do.
    tail: usize,
    next: u32,
}

/// Every tree of an input.
#[derive(Debug, Clone, Default)]
pub struct Forest {
    pub nodes: Vec<ForestNode>,
    families: Vec<Family>,
    child_ids: Vec<u32>,
    /// The nodes of the start rule over the whole input. One, unless
    /// heads disagreed on where the input's last token ends.
    pub roots: Vec<u32>,
    /// How many trees each node has; filled when first asked.
    counts: Vec<usize>,
}

struct GssNode {
    /// The state: the offset of its row.
    state: u32,
    first_edge: u32,
    /// The lookahead, lexed in the state's mode when the node's level
    /// is reached. `kind` is `u16::MAX` where nothing could be lexed.
    token: Token,
}

struct Edge {
    to: u32,
    /// The forest node of the symbol the edge stands for.
    label: u32,
    next: u32,
}

struct Reduction {
    node: u32,
    /// The edge the reduction's path starts with; `NONE` for a
    /// reduction of length 0.
    edge: u32,
    production: u16,
    length: u32,
}

struct Driver<'t, 'a, 'i, E> {
    tables: &'t GlrTables<'a, E>,
    input: &'i [u8],
    nodes: Vec<GssNode>,
    edges: Vec<Edge>,
    forest: Forest,
    /// The level being done: its position, its nodes, and the forest
    /// nodes of nonterminals that end here, by nonterminal and by the
    /// position of the stack node they start from.
    position: u32,
    level: Vec<u32>,
    ending: Vec<(u16, u32, u32)>,
    /// Tokens already lexed at this position, by mode.
    lexed: Vec<(u32, Token)>,
    reductions: Vec<Reduction>,
    shifts: Vec<(u32, u32)>,
    /// Levels still to do, by position.
    pending: std::collections::BTreeMap<u32, Vec<u32>>,
    /// The vectors of levels done, to be levels again.
    spare: Vec<Vec<u32>>,
    /// The forest nodes of the tokens shifted from this level.
    shifted: Vec<(Token, u32)>,
    /// Scratch for the paths of a reduction: where each ends, and its
    /// labels.
    path_ends: Vec<u32>,
    path_labels: Vec<u32>,
    walk: Vec<u32>,
}

const NO_TOKEN: u16 = u16::MAX;

impl<E: Entry> Driver<'_, '_, '_, E> {
    /// Each action of an entry.
    #[inline]
    fn actions(&self, entry: u32) -> &[u32] {
        match entry & 3 {
            0 if entry >= 4 => {
                let at = (entry >> 2) as usize - 1;
                &self.tables.multiple[at + 1..][..self.tables.multiple[at] as usize]
            }
            _ => &[],
        }
    }

    fn lex(&mut self, state: u32) -> Token {
        let tables = self.tables.lr;
        let mode = tables.rows[state as usize];
        if let Some(&(_, token)) = self.lexed.iter().find(|(m, _)| *m == mode) {
            return token;
        }
        let token = match tables.modes[mode as usize].next(self.input, self.position) {
            Lexed::Token(token) => token,
            Lexed::End => Token {
                kind: tables.terminals as u16,
                start: self.input.len() as u32,
                end: self.input.len() as u32,
            },
            Lexed::Error { at } => Token {
                kind: NO_TOKEN,
                start: at,
                end: at,
            },
        };
        self.lexed.push((mode, token));
        token
    }

    fn entry(&self, node: u32) -> u32 {
        let node = &self.nodes[node as usize];
        match node.token.kind {
            NO_TOKEN => ERROR,
            kind => self.tables.lr.rows[node.state as usize + 1 + kind as usize],
        }
    }

    /// A node of the current level starts: its lookahead, its shift,
    /// its reductions of length 0. Whether it accepts is the result.
    fn start(&mut self, node: u32) -> bool {
        let token = self.lex(self.nodes[node as usize].state);
        self.nodes[node as usize].token = token;
        let entry = self.entry(node);
        let mut accepts = false;
        let mut one = |driver: &mut Self, action: u32| match action & 3 {
            2 => driver.shifts.push((node, action >> 2)),
            3 if action >> 18 == 0 => driver.reductions.push(Reduction {
                node,
                edge: NONE,
                production: ((action >> 2) & 0xFFFF) as u16,
                length: 0,
            }),
            _ => accepts |= action == ACCEPT,
        };
        match self.actions(entry).len() {
            0 => one(self, entry),
            count => {
                for i in 0..count {
                    let action = self.actions(entry)[i];
                    one(self, action);
                }
            }
        }
        accepts
    }

    /// An edge of a node of the current level is new: the reductions
    /// whose paths start with it.
    fn reduce_over(&mut self, node: u32, edge: u32) {
        let entry = self.entry(node);
        let one = |driver: &mut Self, action: u32| {
            if action & 3 == 3 && action >> 18 != 0 {
                driver.reductions.push(Reduction {
                    node,
                    edge,
                    production: ((action >> 2) & 0xFFFF) as u16,
                    length: action >> 18,
                });
            }
        };
        match self.actions(entry).len() {
            0 => one(self, entry),
            count => {
                for i in 0..count {
                    let action = self.actions(entry)[i];
                    one(self, action);
                }
            }
        }
    }

    fn add_edge(&mut self, from: u32, to: u32, label: u32) -> u32 {
        let next = self.nodes[from as usize].first_edge;
        self.edges.push(Edge { to, label, next });
        let edge = self.edges.len() as u32 - 1;
        self.nodes[from as usize].first_edge = edge;
        edge
    }

    /// Every path of `remaining` edges from `from`: its end, and its
    /// labels from the far end to the near one.
    fn paths(&mut self, from: u32, remaining: u32) {
        if remaining == 0 {
            self.path_ends.push(from);
            self.path_labels.extend(self.walk.iter().rev());
            return;
        }
        let mut edge = self.nodes[from as usize].first_edge;
        while edge != NONE {
            let Edge { to, label, next } = self.edges[edge as usize];
            self.walk.push(label);
            self.paths(to, remaining - 1);
            self.walk.pop();
            edge = next;
        }
    }

    fn reduce(&mut self, reduction: Reduction, accepted: &mut Vec<u32>) {
        let tables = self.tables.lr;
        let length = reduction.length as usize;
        let lhs = tables.production_lhs[reduction.production as usize];
        let goto_base = 2 + tables.terminals + lhs as usize;
        self.path_ends.clear();
        self.path_labels.clear();
        self.walk.clear();
        if length == 0 {
            self.path_ends.push(reduction.node);
        } else {
            let Edge { to, label, .. } = self.edges[reduction.edge as usize];
            self.walk.push(label);
            self.paths(to, reduction.length - 1);
        }
        for path in 0..self.path_ends.len() {
            let under = self.path_ends[path];
            let to = self.tables.lr.rows[self.nodes[under as usize].state as usize + goto_base];
            if to == 0 {
                continue;
            }
            // The forest node of the nonterminal over this span.
            let children = path * length..(path + 1) * length;
            let ahead = self.nodes[reduction.node as usize].token.start;
            let production = reduction.production as usize;
            let full = (self.tables.rhs_start[production + 1] - self.tables.rhs_start[production])
                as usize;
            let key = (lhs, under);
            let found = self.ending.iter().find(|e| (e.0, e.1) == key);
            let label = match found {
                Some(&(_, _, label)) => label,
                None => {
                    // As the LR driver has it: what derives nothing
                    // is where the lookahead starts.
                    let nodes = &self.forest.nodes;
                    let start = match length {
                        0 => ahead,
                        _ => nodes[self.path_labels[children.start] as usize].start,
                    };
                    let end = match length == full && length != 0 {
                        true => nodes[self.path_labels[children.end - 1] as usize].end,
                        false => ahead,
                    };
                    self.forest.nodes.push(ForestNode {
                        symbol: lhs,
                        is_token: false,
                        start,
                        end,
                        first_family: NONE,
                    });
                    let label = self.forest.nodes.len() as u32 - 1;
                    self.ending.push((lhs, under, label));
                    label
                }
            };
            let tail = self.tables.rhs[self.tables.rhs_start[production] as usize..][length..full]
                .iter()
                .fold(1usize, |ways, &symbol| {
                    ways.saturating_mul(ways_of_nothing(self.tables, symbol))
                });
            self.add_family(label, reduction.production, children, (ahead, tail));

            // The node the reduction leads to, and the edge to it.
            let mut existing = self.level.iter().copied();
            let existing = existing.find(|&n| self.nodes[n as usize].state == to);
            match existing {
                Some(node) => {
                    let mut edge = self.nodes[node as usize].first_edge;
                    while edge != NONE && self.edges[edge as usize].to != under {
                        edge = self.edges[edge as usize].next;
                    }
                    if edge == NONE {
                        let edge = self.add_edge(node, under, label);
                        if length != 0 {
                            self.reduce_over(node, edge);
                        }
                    }
                }
                None => {
                    self.nodes.push(GssNode {
                        state: to,
                        first_edge: NONE,
                        token: Token {
                            kind: NO_TOKEN,
                            start: 0,
                            end: 0,
                        },
                    });
                    let node = self.nodes.len() as u32 - 1;
                    self.level.push(node);
                    let edge = self.add_edge(node, under, label);
                    if self.start(node) {
                        accepted.push(node);
                    }
                    if length != 0 {
                        self.reduce_over(node, edge);
                    }
                }
            }
        }
    }

    /// A way `node` derives its span, unless it has it already.
    fn add_family(
        &mut self,
        node: u32,
        production: u16,
        labels: std::ops::Range<usize>,
        (nulled_at, tail): (u32, usize),
    ) {
        let forest = &mut self.forest;
        let children = &self.path_labels[labels];
        let mut family = forest.nodes[node as usize].first_family;
        let mut last = NONE;
        while family != NONE {
            let f = forest.families[family as usize];
            let have = &forest.child_ids[f.first_child as usize..][..f.children as usize];
            if f.production == production && have == children {
                return;
            }
            last = family;
            family = f.next;
        }
        let first_child = forest.child_ids.len() as u32;
        forest.child_ids.extend_from_slice(children);
        forest.families.push(Family {
            production,
            first_child,
            children: children.len() as u32,
            nulled_at,
            tail,
            next: NONE,
        });
        // After the ones it has: the first found stays the first.
        let new = forest.families.len() as u32 - 1;
        match last {
            NONE => forest.nodes[node as usize].first_family = new,
            last => forest.families[last as usize].next = new,
        }
    }

    /// Every head that shifts does: into the level its token ends at.
    fn shift(&mut self) {
        self.shifted.clear();
        for i in 0..self.shifts.len() {
            let (from, state) = self.shifts[i];
            let token = self.nodes[from as usize].token;
            let label = match self.shifted.iter().find(|(t, _)| *t == token) {
                Some(&(_, label)) => label,
                None => {
                    self.forest.nodes.push(ForestNode {
                        symbol: token.kind,
                        is_token: true,
                        start: token.start,
                        end: token.end,
                        first_family: NONE,
                    });
                    let label = self.forest.nodes.len() as u32 - 1;
                    self.shifted.push((token, label));
                    label
                }
            };
            let spare = &mut self.spare;
            let level = self
                .pending
                .entry(token.end)
                .or_insert_with(|| spare.pop().unwrap_or_default());
            let mut existing = level.iter().copied();
            let existing = existing.find(|&n| self.nodes[n as usize].state == state);
            let node = match existing {
                Some(node) => node,
                None => {
                    self.nodes.push(GssNode {
                        state,
                        first_edge: NONE,
                        token: Token {
                            kind: NO_TOKEN,
                            start: 0,
                            end: 0,
                        },
                    });
                    let node = self.nodes.len() as u32 - 1;
                    level.push(node);
                    node
                }
            };
            self.add_edge(node, from, label);
        }
        self.shifts.clear();
    }
}

/// Parse `input` into the forest of its trees.
///
/// The error, if no head gets to the end, is that of a head at the
/// last position any head reached.
pub fn parse<E: Entry>(tables: &GlrTables<'_, E>, input: &str) -> Result<Forest, ParseError> {
    let mut driver = Driver {
        tables,
        input: input.as_bytes(),
        nodes: Vec::new(),
        edges: Vec::new(),
        forest: Forest::default(),
        position: 0,
        level: Vec::new(),
        ending: Vec::new(),
        lexed: Vec::new(),
        reductions: Vec::new(),
        shifts: Vec::new(),
        pending: std::collections::BTreeMap::new(),
        spare: Vec::new(),
        shifted: Vec::new(),
        path_ends: Vec::new(),
        path_labels: Vec::new(),
        walk: Vec::new(),
    };
    driver.nodes.push(GssNode {
        state: 0,
        first_edge: NONE,
        token: Token {
            kind: NO_TOKEN,
            start: 0,
            end: 0,
        },
    });
    driver.pending.insert(0, vec![0]);
    let mut accepted = Vec::new();
    let mut error = None;
    while let Some((position, level)) = driver.pending.pop_first() {
        driver.position = position;
        let mut done = std::mem::replace(&mut driver.level, level);
        done.clear();
        driver.spare.push(done);
        driver.ending.clear();
        driver.lexed.clear();
        accepted.clear();
        // The nodes shifted into this level, with the edges they got.
        for i in 0..driver.level.len() {
            let node = driver.level[i];
            if driver.start(node) {
                accepted.push(node);
            }
            let mut edge = driver.nodes[node as usize].first_edge;
            while edge != NONE {
                driver.reduce_over(node, edge);
                edge = driver.edges[edge as usize].next;
            }
        }
        while let Some(reduction) = driver.reductions.pop() {
            driver.reduce(reduction, &mut accepted);
        }
        for &node in &accepted {
            let mut edge = driver.nodes[node as usize].first_edge;
            while edge != NONE {
                let Edge { label, next, .. } = driver.edges[edge as usize];
                if !driver.forest.roots.contains(&label) {
                    driver.forest.roots.push(label);
                }
                edge = next;
            }
        }
        // What to say if this is as far as it gets: a head that could
        // neither shift nor accept, the one that saw furthest.
        let stuck = driver.level.iter().copied().max_by_key(|&n| {
            let token = driver.nodes[n as usize].token;
            (token.start, token.kind != NO_TOKEN)
        });
        if let Some(node) = stuck {
            let node = &driver.nodes[node as usize];
            error = Some(ParseError {
                at: node.token.start,
                state: (node.state as usize / tables.lr.width()) as u16,
                found: match node.token.kind {
                    NO_TOKEN => None,
                    kind => Some(kind),
                },
            });
        }
        driver.shift();
    }
    match driver.forest.roots.is_empty() {
        false => Ok(driver.forest),
        true => Err(error.expect("the first level has a head")),
    }
}

impl Forest {
    fn families(&self, node: u32) -> impl Iterator<Item = Family> + '_ {
        let mut family = self.nodes[node as usize].first_family;
        std::iter::from_fn(move || {
            let f = *self.families.get(family as usize)?;
            family = f.next;
            Some(f)
        })
    }

    fn children(&self, family: Family) -> &[u32] {
        &self.child_ids[family.first_child as usize..][..family.children as usize]
    }

    /// The ways a node derives its span, each as its production and
    /// children. More than one is an ambiguity.
    pub fn alternatives(&self, node: u32) -> impl Iterator<Item = (u16, &[u32])> + '_ {
        self.families(node)
            .map(|f| (f.production, self.children(f)))
    }

    /// How many nodes of the input's trees derive their span in more
    /// than one way. (Nodes of readings that led nowhere do not count.)
    pub fn ambiguities(&self) -> usize {
        let mut seen = vec![false; self.nodes.len()];
        let mut todo = self.roots.clone();
        let mut ambiguous = 0;
        while let Some(node) = todo.pop() {
            if std::mem::replace(&mut seen[node as usize], true) {
                continue;
            }
            // More than one way, or one whose missing symbols derive
            // nothing in more than one.
            let ways = self
                .families(node)
                .fold(0usize, |ways, f| ways.saturating_add(f.tail));
            ambiguous += usize::from(ways > 1);
            for family in self.families(node) {
                todo.extend_from_slice(self.children(family));
            }
        }
        ambiguous
    }

    /// How many trees each node has, `usize::MAX` standing for more
    /// than fit, and for the endlessly many of a grammar with a cycle
    /// (`A: A | ...`).
    fn count(&mut self) {
        if !self.counts.is_empty() {
            return;
        }
        // 0: not seen; 1: being counted (on the walk's path); 2: done.
        let mut state = vec![0u8; self.nodes.len()];
        let mut counts = vec![1usize; self.nodes.len()];
        let mut todo: Vec<(u32, bool)> = self.roots.iter().map(|&r| (r, false)).collect();
        while let Some((node, children_done)) = todo.pop() {
            if !children_done {
                if state[node as usize] != 0 {
                    continue;
                }
                state[node as usize] = 1;
                todo.push((node, true));
                for family in self.families(node) {
                    let children = self.children(family).iter();
                    todo.extend(
                        children
                            .filter(|&&c| state[c as usize] == 0)
                            .map(|&c| (c, false)),
                    );
                }
                continue;
            }
            if !self.nodes[node as usize].is_token {
                let mut total = 0usize;
                for family in self.families(node) {
                    let mut product = family.tail;
                    for &child in self.children(family) {
                        let count = match state[child as usize] {
                            2 => counts[child as usize],
                            _ => usize::MAX,
                        };
                        product = product.saturating_mul(count);
                    }
                    total = total.saturating_add(product);
                }
                counts[node as usize] = total;
            }
            state[node as usize] = 2;
        }
        self.counts = counts;
    }

    /// How many trees the input has.
    pub fn solutions(&mut self) -> usize {
        self.count();
        let roots = self.roots.iter();
        roots.fold(0usize, |sum, &r| {
            sum.saturating_add(self.counts[r as usize])
        })
    }

    /// Build the tree numbered `index` (from 0, below
    /// [`Forest::solutions`]) with `actions`, as the LR driver would
    /// have, had the grammar been unambiguous and this its tree.
    pub fn build<'i, A: Actions<'i>, E>(
        &mut self,
        tables: &GlrTables<'_, E>,
        input: &'i str,
        index: usize,
        actions: &mut A,
    ) -> Option<A::Value> {
        self.count();
        let mut index = index;
        let mut root = None;
        for &candidate in &self.roots {
            let count = self.counts[candidate as usize];
            if index < count {
                root = Some(candidate);
                break;
            }
            index -= count;
        }
        enum Step {
            Enter(u32, usize),
            /// With the number of the way its missing symbols derive
            /// nothing.
            Leave(u32, Family, usize),
        }
        let mut steps = vec![Step::Enter(root?, index)];
        let mut values: Vec<A::Value> = Vec::new();
        while let Some(step) = steps.pop() {
            match step {
                Step::Enter(id, mut index) => {
                    let node = self.nodes[id as usize];
                    if node.is_token {
                        let token = Token {
                            kind: node.symbol,
                            start: node.start,
                            end: node.end,
                        };
                        let text = &input[node.start as usize..node.end as usize];
                        values.push(actions.token(token, text));
                        continue;
                    }
                    // The family the index falls in, then the index of
                    // each child: the digits of a number whose bases
                    // are the children's counts.
                    let count = |family: Family| {
                        let children = self.children(family).iter();
                        children.fold(family.tail, |p, &c| {
                            p.saturating_mul(self.counts[c as usize])
                        })
                    };
                    let mut chosen = None;
                    for family in self.families(id) {
                        let count = count(family);
                        if index < count {
                            chosen = Some(family);
                            break;
                        }
                        index -= count;
                    }
                    let family = chosen.or_else(|| self.families(id).next())?;
                    let tail = family.tail.max(1);
                    steps.push(Step::Leave(id, family, index % tail));
                    index /= tail;
                    for &child in self.children(family).iter().rev() {
                        let count = self.counts[child as usize].max(1);
                        steps.push(Step::Enter(child, index % count));
                        index /= count;
                    }
                }
                Step::Leave(id, family, tail) => {
                    let node = self.nodes[id as usize];
                    let production = family.production as usize;
                    let rhs = &tables.rhs[tables.rhs_start[production] as usize
                        ..tables.rhs_start[production + 1] as usize];
                    // What the parser did not visit derives nothing.
                    let missing = &rhs[family.children as usize..];
                    nothing(
                        tables,
                        missing,
                        tail,
                        family.nulled_at,
                        actions,
                        &mut values,
                    );
                    let base = values.len() - rhs.len();
                    let value = actions.reduce(
                        family.production,
                        node.start,
                        node.end,
                        values.drain(base..),
                    );
                    values.push(value);
                }
            }
        }
        values.pop()
    }

    /// The tree numbered `index` as a concrete syntax tree.
    pub fn tree<E>(
        &mut self,
        tables: &GlrTables<'_, E>,
        input: &str,
        index: usize,
    ) -> Option<Tree> {
        let mut builder = TreeBuilder::default();
        let root = self.build(tables, input, index, &mut builder)?;
        Some(builder.finish(root))
    }
}

/// In how many ways a symbol derives nothing.
fn ways_of_nothing<E>(tables: &GlrTables<'_, E>, symbol: u16) -> usize {
    let nonterminal = symbol as usize - tables.lr.terminals - 1;
    usize::try_from(tables.nulled_count[nonterminal]).unwrap_or(usize::MAX)
}

/// The values of symbols that derive nothing at `at`, in the way
/// numbered `index`: its digits, in bases that are the symbols' numbers
/// of ways, say which way each takes.
fn nothing<'i, A: Actions<'i>, E>(
    tables: &GlrTables<'_, E>,
    symbols: &[u16],
    index: usize,
    at: u32,
    actions: &mut A,
    values: &mut Vec<A::Value>,
) {
    let mut index = index;
    let mut ways = vec![0; symbols.len()];
    for (way, &symbol) in ways.iter_mut().zip(symbols).rev() {
        let count = ways_of_nothing(tables, symbol).max(1);
        *way = index % count;
        index /= count;
    }
    for (&symbol, mut way) in symbols.iter().zip(ways) {
        // The production the number falls in, and the number within it.
        let nonterminal = symbol as usize - tables.lr.terminals - 1;
        let productions = &tables.nulled[tables.nulled_start[nonterminal] as usize
            ..tables.nulled_start[nonterminal + 1] as usize];
        let rhs = |production: u16| {
            let production = production as usize;
            &tables.rhs
                [tables.rhs_start[production] as usize..tables.rhs_start[production + 1] as usize]
        };
        let mut chosen = productions[0];
        for &production in productions {
            let count = rhs(production).iter().fold(1usize, |ways, &symbol| {
                ways.saturating_mul(ways_of_nothing(tables, symbol))
            });
            if way < count {
                chosen = production;
                break;
            }
            way -= count;
        }
        let base = values.len();
        nothing(tables, rhs(chosen), way, at, actions, values);
        let value = actions.reduce(chosen, at, at, values.drain(base..));
        values.push(value);
    }
}
