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
//! - Text that several terminals match, with nothing in the lexer's
//!   rule to choose between them, comes from the lexer as one token of
//!   a kind that stands for them all (a tie). The head does what it
//!   would for each: shifts the text as each terminal it can.
//!
//! Stack and forest are flat vectors of small records that refer to
//! each other by index. Nothing is reference counted.
//!
//! Most of a grammar that needs all this needs it in a few places.
//! While there is one head and its entry has one action, the driver is
//! an LR driver: the top of the stack is two plain vectors, no graph,
//! no levels, the token kept across reductions. It builds the graph
//! from those vectors when an entry has several actions, and goes back
//! to them when the heads are one again. (Elkhound's idea: McPeak and
//! Necula 2004.) The forest is built either way.
//!
//! Given actions ([`parse_with`]), the one head calls them as the LR
//! driver does and has their values on its stack, and no forest.
//! Where the graph takes over, the values become leaves of the forest
//! it builds; when the heads are one again, what the graph left on the
//! stack is built from that forest as the head comes to reduce it, if
//! it has one tree. From the first part that has several, the rest of
//! the input goes to the forest, and the caller chooses a tree.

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
    /// A kind above the end of input's is a tie: text that several
    /// terminals match, with nothing to choose between them. Those of
    /// tie `i` (kind `terminals + 1 + i`) are
    /// `ties[ties_start[i]..ties_start[i + 1]]`.
    pub ties_start: &'a [u32],
    pub ties: &'a [u16],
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
    /// Not a production: a value built while parsing, numbered
    /// `nulled_at`.
    built: bool,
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
    /// Some node derives its span in more than one way.
    ambiguous: bool,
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
    /// A node, the state it shifts to, and the terminal it shifts.
    shifts: Vec<(u32, u32, u16)>,
    /// The actions of a node on its lookahead, each with the terminal
    /// the lookahead is read as.
    acts: Vec<(u32, u16)>,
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
    /// The top of the stack while there is one head: the states above
    /// the stack node `base`, and the forest node of each.
    base: u32,
    states: Vec<u32>,
    labels: Vec<u32>,
    /// How many of them, at the top, are of reductions made since the
    /// last shift: they end where the head stands.
    fresh: usize,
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

    /// The actions of a node on its lookahead, into `self.acts`: of
    /// its one entry, or of an entry per terminal of a tie. A
    /// reduction that several terminals ask for is there once.
    fn node_actions(&mut self, node: u32) {
        let mut acts = std::mem::take(&mut self.acts);
        acts.clear();
        let node = &self.nodes[node as usize];
        let terminals = self.tables.lr.terminals;
        let one = [node.token.kind];
        let kinds: &[u16] = match node.token.kind {
            NO_TOKEN => &[],
            kind if kind as usize <= terminals => &one,
            tie => {
                let tie = tie as usize - terminals - 1;
                &self.tables.ties
                    [self.tables.ties_start[tie] as usize..self.tables.ties_start[tie + 1] as usize]
            }
        };
        for &kind in kinds {
            let entry = self.tables.lr.rows[node.state as usize + 1 + kind as usize];
            let several = self.actions(entry);
            let actions = match several.len() {
                0 => std::slice::from_ref(&entry),
                _ => several,
            };
            for &action in actions {
                let known = action & 3 != 2 && acts.iter().any(|&(a, _)| a == action);
                if action != ERROR && !known {
                    acts.push((action, kind));
                }
            }
        }
        self.acts = acts;
    }

    /// A node of the current level starts: its lookahead, its shifts,
    /// its reductions of length 0. Whether it accepts is the result.
    fn start(&mut self, node: u32) -> bool {
        let token = self.lex(self.nodes[node as usize].state);
        self.nodes[node as usize].token = token;
        self.node_actions(node);
        let mut accepts = false;
        for i in 0..self.acts.len() {
            let (action, kind) = self.acts[i];
            match action & 3 {
                2 => self.shifts.push((node, action >> 2, kind)),
                3 if action >> 18 == 0 => self.reductions.push(Reduction {
                    node,
                    edge: NONE,
                    production: ((action >> 2) & 0xFFFF) as u16,
                    length: 0,
                }),
                _ => accepts |= action == ACCEPT,
            }
        }
        accepts
    }

    /// An edge of a node of the current level is new: the reductions
    /// whose paths start with it.
    fn reduce_over(&mut self, node: u32, edge: u32) {
        self.node_actions(node);
        for i in 0..self.acts.len() {
            let (action, _) = self.acts[i];
            if action & 3 == 3 && action >> 18 != 0 {
                self.reductions.push(Reduction {
                    node,
                    edge,
                    production: ((action >> 2) & 0xFFFF) as u16,
                    length: action >> 18,
                });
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
            built: false,
        });
        // After the ones it has: the first found stays the first.
        forest.ambiguous |= last != NONE || tail > 1;
        let new = forest.families.len() as u32 - 1;
        match last {
            NONE => forest.nodes[node as usize].first_family = new,
            last => forest.families[last as usize].next = new,
        }
    }

    /// The LR driver, for as long as there is one head and one action:
    /// from `self.position`, on the stack above `self.base`. It returns
    /// when the input is accepted (`true`), or when it is the graph's
    /// turn: an entry of several actions or of none, or a reduction
    /// that would go below a stack node with more than one edge. The
    /// stack is then as it was before that entry.
    fn linear(&mut self) -> bool {
        let tables = self.tables.lr;
        let rows = tables.rows;
        let goto_base = 2 + tables.terminals;
        let mut kept: Option<Token> = None;
        loop {
            let state = match self.states.last() {
                Some(&state) => state,
                None => self.nodes[self.base as usize].state,
            };
            let token = match kept {
                Some(token) => token,
                None => {
                    let mode = &tables.modes[rows[state as usize] as usize];
                    match mode.next(self.input, self.position) {
                        Lexed::Token(token) => token,
                        Lexed::End => Token {
                            kind: tables.terminals as u16,
                            start: self.input.len() as u32,
                            end: self.input.len() as u32,
                        },
                        Lexed::Error { .. } => return false,
                    }
                }
            };
            if token.kind as usize > tables.terminals {
                // Several terminals at once: several heads.
                return false;
            }
            let action = rows[state as usize + 1 + token.kind as usize];
            match action & 3 {
                2 => {
                    self.forest.nodes.push(ForestNode {
                        symbol: token.kind,
                        is_token: true,
                        start: token.start,
                        end: token.end,
                        first_family: NONE,
                    });
                    self.states.push(action >> 2);
                    self.labels.push(self.forest.nodes.len() as u32 - 1);
                    self.position = token.end;
                    self.fresh = 0;
                    kept = None;
                }
                3 => {
                    let production = ((action >> 2) & 0xFFFF) as usize;
                    let length = (action >> 18) as usize;
                    // The children: from the vectors, and below them
                    // from the graph while it is a chain.
                    let above = length.min(self.labels.len());
                    let mut under = self.base;
                    self.path_labels.clear();
                    for _ in above..length {
                        let edge = self.nodes[under as usize].first_edge;
                        if edge == NONE || self.edges[edge as usize].next != NONE {
                            return false;
                        }
                        self.path_labels.push(self.edges[edge as usize].label);
                        under = self.edges[edge as usize].to;
                    }
                    self.path_labels.reverse();
                    let kept_above = self.labels.len() - above;
                    self.path_labels
                        .extend_from_slice(&self.labels[kept_above..]);
                    let below = match kept_above {
                        0 => self.nodes[under as usize].state,
                        _ => self.states[kept_above - 1],
                    };
                    let lhs = tables.production_lhs[production];
                    let to = rows[below as usize + goto_base + lhs as usize];
                    if to == 0 {
                        return false;
                    }
                    let symbols = &self.tables.rhs[self.tables.rhs_start[production] as usize
                        ..self.tables.rhs_start[production + 1] as usize];
                    let nodes = &self.forest.nodes;
                    let start = match length {
                        0 => token.start,
                        _ => nodes[self.path_labels[0] as usize].start,
                    };
                    let end = match length == symbols.len() && length != 0 {
                        true => nodes[self.path_labels[length - 1] as usize].end,
                        false => token.start,
                    };
                    let tail = symbols[length..].iter().fold(1usize, |ways, &symbol| {
                        ways.saturating_mul(ways_of_nothing(self.tables, symbol))
                    });
                    self.forest.nodes.push(ForestNode {
                        symbol: lhs,
                        is_token: false,
                        start,
                        end,
                        first_family: NONE,
                    });
                    let label = self.forest.nodes.len() as u32 - 1;
                    self.add_family(label, production as u16, 0..length, (token.start, tail));
                    self.base = under;
                    self.states.truncate(kept_above);
                    self.labels.truncate(kept_above);
                    self.states.push(to);
                    self.labels.push(label);
                    self.fresh = self.fresh.saturating_sub(length) + 1;
                    kept = Some(token);
                    if !tables.relex.is_empty() {
                        let entry = state as usize / tables.width() * (tables.terminals + 1);
                        if tables.relex[entry + token.kind as usize] {
                            kept = None;
                        }
                    }
                }
                _ => {
                    // Accepting needs the start rule's node at hand.
                    let Some(&root) = self.labels.last() else {
                        return false;
                    };
                    if action != ACCEPT {
                        return false;
                    }
                    self.forest.roots.push(root);
                    return true;
                }
            }
        }
    }

    /// The vectors of the one head become stack nodes: the graph's
    /// turn. The result is the top node, alone in its level.
    fn graph(&mut self) -> u32 {
        let mut top = self.base;
        // What the one head reduced where it stands ends in this
        // level: another way to derive the same is a family of the
        // same forest node.
        let reduced_from = self.labels.len() - self.fresh;
        self.fresh = 0;
        self.ending.clear();
        for i in 0..self.states.len() {
            if i >= reduced_from {
                let symbol = self.forest.nodes[self.labels[i] as usize].symbol;
                self.ending.push((symbol, top, self.labels[i]));
            }
            self.nodes.push(GssNode {
                state: self.states[i],
                first_edge: NONE,
                token: Token {
                    kind: NO_TOKEN,
                    start: 0,
                    end: 0,
                },
            });
            let node = self.nodes.len() as u32 - 1;
            self.add_edge(node, top, self.labels[i]);
            top = node;
        }
        self.states.clear();
        self.labels.clear();
        top
    }

    /// Every head that shifts does: into the level its token ends at.
    fn shift(&mut self) {
        self.shifted.clear();
        for i in 0..self.shifts.len() {
            let (from, state, kind) = self.shifts[i];
            // The text, as the terminal this shift reads it as.
            let token = Token {
                kind,
                ..self.nodes[from as usize].token
            };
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

/// What one head has built with the client's actions.
struct Direct<'x, 'i, A: Actions<'i>> {
    input: &'i str,
    actions: &'x mut A,
    /// The values above the stack node `base`, one per state of
    /// `states`, and what each is of.
    values: Vec<A::Value>,
    marks: Vec<Mark>,
    /// The values that became leaves of the forest, by their number.
    built: Vec<Option<A::Value>>,
    spare: Vec<A::Value>,
}

#[derive(Clone, Copy)]
struct Mark {
    symbol: u16,
    is_token: bool,
    start: u32,
    end: u32,
}

/// Why the one head stopped.
enum Turn {
    Accepted,
    /// The graph's turn.
    Graph,
    /// What is to be reduced has more than one tree: no more values.
    Forest,
}

impl<'i, E: Entry> Driver<'_, '_, 'i, E> {
    /// [`Driver::linear`] with the client's actions: values on the
    /// stack and no forest nodes. It stops as `linear` does, and where
    /// a reduction takes in something with several trees.
    fn direct<A: Actions<'i>>(&mut self, direct: &mut Direct<'_, 'i, A>) -> Turn {
        let tables = self.tables.lr;
        let rows = tables.rows;
        let goto_base = 2 + tables.terminals;
        let mut kept: Option<Token> = None;
        loop {
            let state = match self.states.last() {
                Some(&state) => state,
                None => self.nodes[self.base as usize].state,
            };
            let token = match kept {
                Some(token) => token,
                None => {
                    let mode = &tables.modes[rows[state as usize] as usize];
                    match mode.next(self.input, self.position) {
                        Lexed::Token(token) => token,
                        Lexed::End => Token {
                            kind: tables.terminals as u16,
                            start: self.input.len() as u32,
                            end: self.input.len() as u32,
                        },
                        Lexed::Error { .. } => return Turn::Graph,
                    }
                }
            };
            if token.kind as usize > tables.terminals {
                // Several terminals at once: several heads.
                return Turn::Graph;
            }
            let action = rows[state as usize + 1 + token.kind as usize];
            match action & 3 {
                2 => {
                    let text = &direct.input[token.start as usize..token.end as usize];
                    direct.values.push(direct.actions.token(token, text));
                    direct.marks.push(Mark {
                        symbol: token.kind,
                        is_token: true,
                        start: token.start,
                        end: token.end,
                    });
                    self.states.push(action >> 2);
                    self.position = token.end;
                    self.fresh = 0;
                    kept = None;
                }
                3 => {
                    let production = ((action >> 2) & 0xFFFF) as usize;
                    let length = (action >> 18) as usize;
                    // The children: from the vectors, and below them
                    // from the graph while it is a chain.
                    let above = length.min(direct.values.len());
                    let mut under = self.base;
                    self.path_labels.clear();
                    for _ in above..length {
                        let edge = self.nodes[under as usize].first_edge;
                        if edge == NONE || self.edges[edge as usize].next != NONE {
                            return Turn::Graph;
                        }
                        self.path_labels.push(self.edges[edge as usize].label);
                        under = self.edges[edge as usize].to;
                    }
                    let kept_above = direct.values.len() - above;
                    let below = match kept_above {
                        0 => self.nodes[under as usize].state,
                        _ => self.states[kept_above - 1],
                    };
                    let lhs = tables.production_lhs[production];
                    let to = rows[below as usize + goto_base + lhs as usize];
                    if to == 0 {
                        return Turn::Graph;
                    }
                    let symbols = &self.tables.rhs[self.tables.rhs_start[production] as usize
                        ..self.tables.rhs_start[production + 1] as usize];
                    let missing = &symbols[length..];
                    let one_way = missing
                        .iter()
                        .all(|&symbol| ways_of_nothing(self.tables, symbol) == 1);
                    if !one_way {
                        return Turn::Forest;
                    }
                    let start = match (length, self.path_labels.last()) {
                        (0, _) => token.start,
                        (_, Some(&first)) => self.forest.nodes[first as usize].start,
                        (_, None) => direct.marks[kept_above].start,
                    };
                    let last = match direct.marks.last() {
                        Some(mark) if above != 0 => mark.end,
                        _ => match self.path_labels.first() {
                            Some(&label) => self.forest.nodes[label as usize].end,
                            None => token.start,
                        },
                    };
                    let end = match length == symbols.len() && length != 0 {
                        true => last,
                        false => token.start,
                    };
                    if !self.path_labels.is_empty() {
                        // What the graph left on the stack: built now,
                        // if each has one tree. The values above them
                        // are all taken (`kept_above` is 0).
                        for i in 0..self.path_labels.len() {
                            if !self.forest.single(self.path_labels[i], &mut self.walk) {
                                return Turn::Forest;
                            }
                        }
                        std::mem::swap(&mut direct.values, &mut direct.spare);
                        for &label in self.path_labels.iter().rev() {
                            let built = &mut direct.built;
                            let mut take = |number: u32| {
                                let value = built[number as usize].take();
                                value.expect("a value is in one tree once")
                            };
                            let value = self.forest.build_node(
                                self.tables,
                                direct.input,
                                (label, None),
                                direct.actions,
                                &mut take,
                            );
                            direct.values.push(value.expect("a node has a tree"));
                        }
                        direct.values.append(&mut direct.spare);
                    }
                    if !missing.is_empty() {
                        let values = &mut direct.values;
                        nothing(self.tables, missing, 0, token.start, direct.actions, values);
                    }
                    let base = direct.values.len() - symbols.len();
                    let children = direct.values.drain(base..);
                    let value = direct
                        .actions
                        .reduce(production as u16, start, end, children);
                    direct.values.push(value);
                    direct.marks.truncate(kept_above);
                    direct.marks.push(Mark {
                        symbol: lhs,
                        is_token: false,
                        start,
                        end,
                    });
                    self.base = under;
                    self.states.truncate(kept_above);
                    self.states.push(to);
                    self.fresh = self.fresh.saturating_sub(length) + 1;
                    kept = Some(token);
                    if !tables.relex.is_empty() {
                        let entry = state as usize / tables.width() * (tables.terminals + 1);
                        if tables.relex[entry + token.kind as usize] {
                            kept = None;
                        }
                    }
                }
                _ => {
                    // Accepting needs the start rule's value at hand.
                    if direct.values.is_empty() || action != ACCEPT {
                        return Turn::Graph;
                    }
                    return Turn::Accepted;
                }
            }
        }
    }

    /// The values of the one head become leaves of the forest, for
    /// [`Driver::linear`] and [`Driver::graph`] to go on from.
    fn leaves<A: Actions<'i>>(&mut self, direct: &mut Direct<'_, 'i, A>) {
        let forest = &mut self.forest;
        for (value, mark) in direct.values.drain(..).zip(direct.marks.drain(..)) {
            forest.families.push(Family {
                production: 0,
                first_child: forest.child_ids.len() as u32,
                children: 0,
                nulled_at: direct.built.len() as u32,
                tail: 1,
                next: NONE,
                built: true,
            });
            direct.built.push(Some(value));
            forest.nodes.push(ForestNode {
                symbol: mark.symbol,
                is_token: mark.is_token,
                start: mark.start,
                end: mark.end,
                first_family: forest.families.len() as u32 - 1,
            });
            self.labels.push(forest.nodes.len() as u32 - 1);
        }
    }
}

/// What [`parse_with`] made of an input.
#[derive(Debug)]
pub enum Parsed<V> {
    /// The input has one tree: its value.
    One(V),
    /// It has several.
    Many(Trees<V>),
}

/// The trees of an input that has several, with the values built
/// where it had one way to go.
#[derive(Debug)]
pub struct Trees<V> {
    forest: Forest,
    built: Vec<Option<V>>,
}

impl<V> Trees<V> {
    /// How many trees the input has.
    pub fn solutions(&mut self) -> usize {
        self.forest.solutions()
    }

    /// How many nodes of the trees derive their span in more than one
    /// way.
    pub fn ambiguities(&self) -> usize {
        self.forest.ambiguities()
    }

    /// The value of the tree numbered `index` (from 0, below
    /// [`Trees::solutions`]). `None` if there is no such tree. The
    /// values built while parsing are cloned into it; `actions` are to
    /// be the ones the input was parsed with, if they keep anything.
    pub fn build<'i, A: Actions<'i, Value = V>, E>(
        &mut self,
        tables: &GlrTables<'_, E>,
        input: &'i str,
        index: usize,
        actions: &mut A,
    ) -> Option<V>
    where
        V: Clone,
    {
        let (root, index) = self.forest.root(index)?;
        let built = &self.built;
        let mut copy = |number: u32| built[number as usize].clone().expect("not taken");
        self.forest
            .build_node(tables, input, (root, Some(index)), actions, &mut copy)
    }
}

/// Parse `input`, building with `actions` as far as there is one way
/// to go: the value of its one tree, or its trees to choose from.
///
/// Children are built before their parents. Other than that the order
/// of the calls is not that of the input, and a call may be for a
/// reading that comes to nothing if the input is not a sentence.
pub fn parse_with<'i, A: Actions<'i>, E: Entry>(
    tables: &GlrTables<'_, E>,
    input: &'i str,
    actions: &mut A,
) -> Result<Parsed<A::Value>, ParseError> {
    let mut direct = Direct {
        input,
        actions,
        values: Vec::with_capacity(64),
        marks: Vec::with_capacity(64),
        built: Vec::new(),
        spare: Vec::new(),
    };
    let mut forest = run(tables, input, Some(&mut direct))?;
    if let Some(value) = direct.values.pop() {
        return Ok(Parsed::One(value));
    }
    let mut built = direct.built;
    if forest.solutions() != 1 {
        return Ok(Parsed::Many(Trees { forest, built }));
    }
    let (root, index) = forest.root(0).expect("a forest has a tree");
    let mut take = |number: u32| {
        let value = built[number as usize].take();
        value.expect("a value is in one tree once")
    };
    let value = forest.build_node(
        tables,
        input,
        (root, Some(index)),
        direct.actions,
        &mut take,
    );
    Ok(Parsed::One(value.expect("a forest has a tree")))
}

/// Parse `input` into the forest of its trees.
///
/// The error, if no head gets to the end, is that of a head at the
/// last position any head reached.
pub fn parse<E: Entry>(tables: &GlrTables<'_, E>, input: &str) -> Result<Forest, ParseError> {
    run::<(), E>(tables, input, None)
}

/// The driver. With `direct`, the one head builds values: if it is
/// the one to accept, the forest has no root and the value is the
/// last of `direct.values`.
fn run<'i, A: Actions<'i>, E: Entry>(
    tables: &GlrTables<'_, E>,
    input: &'i str,
    mut direct: Option<&mut Direct<'_, 'i, A>>,
) -> Result<Forest, ParseError> {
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
        acts: Vec::new(),
        pending: std::collections::BTreeMap::new(),
        spare: Vec::new(),
        shifted: Vec::new(),
        path_ends: Vec::new(),
        path_labels: Vec::new(),
        walk: Vec::new(),
        base: 0,
        states: Vec::new(),
        labels: Vec::new(),
        fresh: 0,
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
    let mut accepted = Vec::new();
    let mut error = None;
    loop {
        // One head: an LR parser, until it is not.
        let turn = match direct.as_deref_mut() {
            Some(direct) => driver.direct(direct),
            None if driver.linear() => Turn::Accepted,
            None => Turn::Graph,
        };
        if let Turn::Accepted = turn {
            return Ok(driver.forest);
        }
        if let Some(values) = direct.as_deref_mut() {
            driver.leaves(values);
            if let Turn::Forest = turn {
                direct = None;
                continue;
            }
        }
        let top = driver.graph();
        let mut level = driver.spare.pop().unwrap_or_default();
        level.push(top);
        driver.pending.insert(driver.position, level);
        // Several heads: levels, until they are one again.
        let mut one = None;
        while let Some((position, level)) = driver.pending.pop_first() {
            driver.position = position;
            // One head left, and not the one the vectors just became,
            // which has its entry of several actions still to do.
            if driver.pending.is_empty() && level.len() == 1 && level[0] != top {
                one = Some(level[0]);
                let mut level = level;
                level.clear();
                driver.spare.push(level);
                break;
            }
            let mut done = std::mem::replace(&mut driver.level, level);
            done.clear();
            driver.spare.push(done);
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
                        kind if kind as usize <= tables.lr.terminals => Some(kind),
                        // Of a tie, the first terminal.
                        tie => {
                            let tie = tie as usize - tables.lr.terminals - 1;
                            Some(tables.ties[tables.ties_start[tie] as usize])
                        }
                    },
                });
            }
            driver.shift();
            driver.ending.clear();
        }
        match one {
            Some(node) => driver.base = node,
            None => break,
        }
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
        if !self.ambiguous {
            // One way everywhere: one tree, and nothing to walk for.
            self.counts = vec![1; self.nodes.len()];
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
        let (root, index) = self.root(index)?;
        let index = self.ambiguous.then_some(index);
        let mut built = |_| unreachable!("a forest of `parse` has no values");
        self.build_node(tables, input, (root, index), actions, &mut built)
    }

    /// The root the tree numbered `index` is of, and its number there.
    fn root(&mut self, index: usize) -> Option<(u32, usize)> {
        self.count();
        let mut index = index;
        for &root in &self.roots {
            let count = self.counts[root as usize];
            if index < count {
                return Some((root, index));
            }
            index -= count;
        }
        None
    }

    /// Does everything under a node derive its span in one way?
    fn single(&self, node: u32, walk: &mut Vec<u32>) -> bool {
        if !self.ambiguous {
            return true;
        }
        walk.clear();
        walk.push(node);
        while let Some(node) = walk.pop() {
            // A walk that came back to a node would have met one with
            // two ways first: one into the cycle and one out of it.
            if let Some(&family) = self
                .families
                .get(self.nodes[node as usize].first_family as usize)
            {
                if family.next != NONE || family.tail > 1 {
                    return false;
                }
                walk.extend_from_slice(self.children(family));
            }
        }
        true
    }

    /// The value of a node's tree numbered `index`; without a number,
    /// of its one tree (the trees are then not counted). `built` gives
    /// the values built while parsing.
    fn build_node<'i, A: Actions<'i>, E>(
        &self,
        tables: &GlrTables<'_, E>,
        input: &'i str,
        (root, index): (u32, Option<usize>),
        actions: &mut A,
        built: &mut dyn FnMut(u32) -> A::Value,
    ) -> Option<A::Value> {
        let choose = index.is_some();
        struct Step {
            node: u32,
            family: u32,
            index: usize,
        }
        let enter = |node: u32, index: usize| Step {
            node,
            family: NONE,
            index,
        };
        let mut steps = vec![enter(root, index.unwrap_or(0))];
        let mut values: Vec<A::Value> = Vec::new();
        while let Some(step) = steps.pop() {
            let id = step.node;
            let node = self.nodes[id as usize];
            match step.family {
                NONE if node.is_token => {
                    if let Some(family) = self.families.get(node.first_family as usize) {
                        values.push(built(family.nulled_at));
                        continue;
                    }
                    let token = Token {
                        kind: node.symbol,
                        start: node.start,
                        end: node.end,
                    };
                    let text = &input[node.start as usize..node.end as usize];
                    values.push(actions.token(token, text));
                }
                NONE if !choose => {
                    // One way everywhere: nothing to choose.
                    let family = node.first_family;
                    steps.push(Step {
                        node: id,
                        family,
                        index: 0,
                    });
                    let children = self.children(self.families[family as usize]);
                    steps.extend(children.iter().rev().map(|&child| enter(child, 0)));
                }
                NONE => {
                    // The family the index falls in, then the index of
                    // each child: the digits of a number whose bases
                    // are the children's counts.
                    let mut index = step.index;
                    let mut family = node.first_family;
                    loop {
                        let f = *self.families.get(family as usize)?;
                        let children = self.children(f).iter();
                        let count = children
                            .fold(f.tail, |p, &c| p.saturating_mul(self.counts[c as usize]));
                        if index < count {
                            break;
                        }
                        index -= count;
                        family = f.next;
                    }
                    let f = self.families[family as usize];
                    let tail = f.tail.max(1);
                    steps.push(Step {
                        node: id,
                        family,
                        index: index % tail,
                    });
                    index /= tail;
                    for &child in self.children(f).iter().rev() {
                        let count = self.counts[child as usize].max(1);
                        steps.push(enter(child, index % count));
                        index /= count;
                    }
                }
                family => {
                    let family = self.families[family as usize];
                    if family.built {
                        values.push(built(family.nulled_at));
                        continue;
                    }
                    let production = family.production as usize;
                    let rhs = &tables.rhs[tables.rhs_start[production] as usize
                        ..tables.rhs_start[production + 1] as usize];
                    // What the parser did not visit derives nothing.
                    let missing = &rhs[family.children as usize..];
                    if !missing.is_empty() {
                        let at = family.nulled_at;
                        nothing(tables, missing, step.index, at, actions, &mut values);
                    }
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
