// SPDX-License-Identifier: Apache-2.0

//! The LR driver: one loop over tokens, driven by a grammar's tables.
//!
//! Each token is lexed in the mode of the state that needs it and kept
//! across reductions. A step is a table lookup and a push or a pop on
//! three stacks that grow once and are reused: states, spans, values.
//! What the values are is up to the [`Actions`] the driver is given.

use super::lexer::{Lexed, Mode, Token};

/// An entry of [`Tables::actions`]: no action, a syntax error.
pub const ERROR: u16 = 0;
/// The input is a sentence of the grammar.
pub const ACCEPT: u16 = 1;
/// Entries from here up are `2 + 2 * state` to shift and go to the
/// state, and `3 + 2 * production` to reduce by the production.
pub const FIRST_SHIFT: u16 = 2;

/// The tables of a grammar. Generated code holds them as statics.
#[derive(Debug, Clone, Copy)]
pub struct Tables<'a> {
    pub modes: &'a [Mode<'a>],
    /// The lexer mode of each parser state.
    pub mode_of_state: &'a [u16],
    /// The number of terminals, which is also the kind that stands for
    /// the end of input. A row of `actions` is one longer.
    pub terminals: usize,
    /// `actions[state * (terminals + 1) + kind]`.
    pub actions: &'a [u16],
    pub nonterminals: usize,
    /// `gotos[state * nonterminals + nonterminal]`: the state to go to
    /// after a reduction to the nonterminal.
    pub gotos: &'a [u16],
    /// The nonterminal each production reduces to, and how many symbols
    /// it pops.
    pub production_lhs: &'a [u16],
    pub production_len: &'a [u16],
    /// Laid out as `actions`: after the reduction at this entry, lex the
    /// lookahead again in the new state. Empty when no entry needs it,
    /// which is the usual case.
    pub relex: &'a [bool],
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
    pub fn expected<'t>(&self, tables: &'t Tables<'_>) -> impl Iterator<Item = u16> + 't {
        let width = tables.terminals + 1;
        let row = &tables.actions[self.state as usize * width..][..width];
        (0..width as u16).filter(move |&kind| row[kind as usize] != ERROR)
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
pub fn parse<'i, A: Actions<'i>>(
    tables: &Tables<'_>,
    input: &'i str,
    actions: &mut A,
) -> Result<A::Value, ParseError> {
    let bytes = input.as_bytes();
    let width = tables.terminals + 1;
    let mut states: Vec<u16> = Vec::with_capacity(64);
    let mut spans: Vec<(u32, u32)> = Vec::with_capacity(64);
    let mut values: Vec<A::Value> = Vec::with_capacity(64);
    states.push(0);
    let mut state = 0usize;
    let mut pos = 0u32;
    loop {
        let mode = &tables.modes[tables.mode_of_state[state] as usize];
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
                    state: state as u16,
                    found: None,
                });
            }
        };
        // Reduce while the token says so, then shift it.
        loop {
            let entry = state * width + token.kind as usize;
            let action = tables.actions[entry];
            if action < FIRST_SHIFT {
                if action == ACCEPT {
                    return Ok(values.pop().expect("the start symbol's value"));
                }
                return Err(ParseError {
                    at: token.start,
                    state: state as u16,
                    found: Some(token.kind),
                });
            }
            let index = (action - FIRST_SHIFT) >> 1;
            if action & 1 == 0 {
                state = index as usize;
                states.push(index);
                spans.push((token.start, token.end));
                let text = &input[token.start as usize..token.end as usize];
                values.push(actions.token(token, text));
                pos = token.end;
                break;
            }
            let len = tables.production_len[index as usize] as usize;
            let base = values.len() - len;
            let (start, end) = match len {
                0 => (token.start, token.start),
                _ => (spans[base].0, spans[spans.len() - 1].1),
            };
            let value = actions.reduce(index, start, end, values.drain(base..));
            values.push(value);
            spans.truncate(base);
            spans.push((start, end));
            states.truncate(base + 1);
            let lhs = tables.production_lhs[index as usize] as usize;
            let next = tables.gotos[states[base] as usize * tables.nonterminals + lhs];
            states.push(next);
            state = next as usize;
            if !tables.relex.is_empty() && tables.relex[entry] {
                break;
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
pub fn parse_tree(tables: &Tables<'_>, input: &str) -> Result<Tree, ParseError> {
    let mut builder = TreeBuilder::default();
    let root = parse(tables, input, &mut builder)?;
    builder.tree.root = root;
    Ok(builder.tree)
}
