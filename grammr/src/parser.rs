// SPDX-License-Identifier: Apache-2.0

//! The LR driver: one loop over tokens, driven by a grammar's tables.
//!
//! Each token is lexed in the mode of the state that needs it and kept
//! across reductions. A step is a table lookup and a push or a pop on
//! three stacks that grow once and are reused: states, spans, values.
//! The time of a step is the chain of loads from one state to the next,
//! which is what the layout of [`Tables`] keeps short.
//! What the values are is up to the [`Actions`] the driver is given.

use super::lexer::{Entry, Lexed, Mode, Token};

/// An entry of a row's actions: no action, a syntax error.
pub const ERROR: u32 = 0;
/// The input is a sentence of the grammar.
pub const ACCEPT: u32 = 1;
/// `SHIFT | row << 2`: consume the token and go to the state whose row
/// that is.
pub const SHIFT: u32 = 2;
/// `REDUCE | production << 2 | length << 18`: reduce by the production,
/// which pops that many symbols.
pub const REDUCE: u32 = 3;
/// A production's index has sixteen bits in a reduce entry, its length
/// fourteen.
pub const MAX_PRODUCTIONS: usize = 1 << 16;
pub const MAX_PRODUCTION_LENGTH: usize = 1 << 14;

/// The tables of a grammar. Generated code holds them as statics.
///
/// A parser state is the offset of its row in `rows`, and what one step
/// needs is in the row or in the entry found there, so that the way
/// from one state to the next is as few loads as it can be: one for a
/// shift, three for a reduction. A row is:
///
/// - `[0]`: the state's lexer mode;
/// - `[1 + kind]`: the action on a token of the kind, the end of input
///   being the kind `terminals`;
/// - `[2 + terminals + nonterminal]`: the row to go to after a
///   reduction to the nonterminal (0 for none: nothing goes to row 0).
#[derive(Debug, Clone, Copy)]
pub struct Tables<'a, E = u16> {
    pub modes: &'a [Mode<'a, E>],
    pub rows: &'a [u32],
    /// The number of terminals, which is also the kind that stands for
    /// the end of input.
    pub terminals: usize,
    pub nonterminals: usize,
    /// The nonterminal each production reduces to.
    pub production_lhs: &'a [u16],
    /// By state and kind (`state * (terminals + 1) + kind`): after the
    /// reduction at this entry, lex the lookahead again in the new
    /// state. Empty when no entry needs it, which is the usual case.
    pub relex: &'a [bool],
}

impl<E> Tables<'_, E> {
    /// The length of a row.
    #[inline]
    pub fn width(&self) -> usize {
        2 + self.terminals + self.nonterminals
    }
}

/// A syntax error: where, in which state, and what was found there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseError {
    /// Byte offset of the token that was not expected.
    pub at: u32,
    pub state: u16,
    /// The kind found (the number of terminals for the end of input);
    /// `None` if nothing the state expects is there.
    pub found: Option<u16>,
}

impl ParseError {
    /// The kinds that would have been accepted, the end of input
    /// included.
    pub fn expected<'t, E>(&self, tables: &'t Tables<'_, E>) -> impl Iterator<Item = u16> + 't {
        let row = &tables.rows[self.state as usize * tables.width() + 1..][..tables.terminals + 1];
        (0..row.len() as u16).filter(move |&kind| row[kind as usize] != ERROR)
    }
}

/// What to build while parsing.
pub trait Actions<'i> {
    type Value;

    /// A token was shifted; `text` is what it covers.
    fn token(&mut self, token: Token, text: &'i str) -> Self::Value;

    /// A production was reduced. `children` are the values of its
    /// symbols, in order; `start..end` is what they cover (empty, at the
    /// next token, for an empty production).
    fn reduce(
        &mut self,
        production: u16,
        start: u32,
        end: u32,
        children: std::vec::Drain<'_, Self::Value>,
    ) -> Self::Value;
}

/// Builds nothing: parsing with it only says whether the input is a
/// sentence.
impl<'i> Actions<'i> for () {
    type Value = ();

    #[inline]
    fn token(&mut self, _: Token, _: &'i str) {}

    #[inline]
    fn reduce(&mut self, _: u16, _: u32, _: u32, _: std::vec::Drain<'_, ()>) {}
}

/// Parse `input`; the value is that of the start symbol.
///
/// Offsets are `u32`: inputs are limited to 4 GiB.
pub fn parse<'i, A: Actions<'i>, E: Entry>(
    tables: &Tables<'_, E>,
    input: &'i str,
    actions: &mut A,
) -> Result<A::Value, ParseError> {
    let bytes = input.as_bytes();
    let rows = tables.rows;
    let goto_base = 2 + tables.terminals;
    let mut states: Vec<u32> = Vec::with_capacity(64);
    let mut spans: Vec<(u32, u32)> = Vec::with_capacity(64);
    let mut values: Vec<A::Value> = Vec::with_capacity(64);
    states.push(0);
    let mut state = 0usize;
    let mut pos = 0u32;
    let number = |state: usize| (state / tables.width()) as u16;
    loop {
        let mode = &tables.modes[rows[state] as usize];
        let token = match mode.next(bytes, pos) {
            Lexed::Token(token) => token,
            Lexed::End => Token {
                kind: tables.terminals as u16,
                start: bytes.len() as u32,
                end: bytes.len() as u32,
            },
            Lexed::Error { at } => {
                return Err(ParseError {
                    at,
                    state: number(state),
                    found: None,
                });
            }
        };
        // Reduce while the token says so, then shift it.
        loop {
            let action = rows[state + 1 + token.kind as usize];
            if action < SHIFT {
                if action == ACCEPT {
                    return Ok(values.pop().expect("the start symbol's value"));
                }
                return Err(ParseError {
                    at: token.start,
                    state: number(state),
                    found: Some(token.kind),
                });
            }
            if action & 1 == 0 {
                state = (action >> 2) as usize;
                states.push(state as u32);
                spans.push((token.start, token.end));
                let text = &input[token.start as usize..token.end as usize];
                values.push(actions.token(token, text));
                pos = token.end;
                break;
            }
            let production = ((action >> 2) & 0xFFFF) as u16;
            let len = (action >> 18) as usize;
            let base = values.len() - len;
            let (start, end) = match len {
                0 => (token.start, token.start),
                _ => (spans[base].0, spans[spans.len() - 1].1),
            };
            let value = actions.reduce(production, start, end, values.drain(base..));
            values.push(value);
            spans.truncate(base);
            spans.push((start, end));
            states.truncate(base + 1);
            let lhs = tables.production_lhs[production as usize] as usize;
            let reduced_in = state;
            state = rows[states[base] as usize + goto_base + lhs] as usize;
            states.push(state as u32);
            if !tables.relex.is_empty() {
                let entry = number(reduced_in) as usize * (tables.terminals + 1);
                if tables.relex[entry + token.kind as usize] {
                    break;
                }
            }
        }
    }
}

/// A node of a [`Tree`]: a token, or a production with its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Node {
    /// A token's kind, or a production's index.
    pub symbol: u16,
    pub is_token: bool,
    pub start: u32,
    pub end: u32,
    first_child: u32,
    children: u32,
}

/// The concrete syntax tree of an input: every token and every
/// reduction, in two flat vectors. Nodes are numbered in the order they
/// were made, children before parents.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tree {
    pub nodes: Vec<Node>,
    child_ids: Vec<u32>,
    pub root: u32,
}

impl Tree {
    pub fn node(&self, id: u32) -> &Node {
        &self.nodes[id as usize]
    }

    pub fn children(&self, id: u32) -> &[u32] {
        let node = self.node(id);
        &self.child_ids[node.first_child as usize..][..node.children as usize]
    }

    /// The text a node covers.
    pub fn text<'i>(&self, id: u32, input: &'i str) -> &'i str {
        let node = self.node(id);
        &input[node.start as usize..node.end as usize]
    }
}

/// The [`Actions`] that build a [`Tree`]; a value is a node's number.
#[derive(Debug, Default)]
pub struct TreeBuilder {
    tree: Tree,
}

impl TreeBuilder {
    /// The tree built, given the value of its root.
    pub fn finish(mut self, root: u32) -> Tree {
        self.tree.root = root;
        self.tree
    }
}

impl<'i> Actions<'i> for TreeBuilder {
    type Value = u32;

    #[inline]
    fn token(&mut self, token: Token, _: &'i str) -> u32 {
        self.tree.nodes.push(Node {
            symbol: token.kind,
            is_token: true,
            start: token.start,
            end: token.end,
            first_child: 0,
            children: 0,
        });
        self.tree.nodes.len() as u32 - 1
    }

    #[inline]
    fn reduce(
        &mut self,
        production: u16,
        start: u32,
        end: u32,
        children: std::vec::Drain<'_, u32>,
    ) -> u32 {
        let first_child = self.tree.child_ids.len() as u32;
        self.tree.child_ids.extend(children);
        self.tree.nodes.push(Node {
            symbol: production,
            is_token: false,
            start,
            end,
            first_child,
            children: self.tree.child_ids.len() as u32 - first_child,
        });
        self.tree.nodes.len() as u32 - 1
    }
}

/// Parse `input` into its concrete syntax tree.
pub fn parse_tree<E: Entry>(tables: &Tables<'_, E>, input: &str) -> Result<Tree, ParseError> {
    let mut builder = TreeBuilder::default();
    let root = parse(tables, input, &mut builder)?;
    Ok(builder.finish(root))
}
