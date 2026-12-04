// SPDX-License-Identifier: Apache-2.0

//! The lexer: one loop over bytes, driven by the tables of a lexer mode.
//!
//! A [`Mode`] is one deterministic automaton that recognises every
//! terminal of the mode at once, and its layout. Which terminal wins when
//! several match is already decided in the tables; the loop only follows
//! transitions and remembers the last accepting position.

/// A recognised token: its kind and the byte range it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub kind: u16,
    pub start: u32,
    pub end: u32,
}

/// An entry of a mode's table: `u16` where every mode of a grammar is
/// small enough for it, `u32` otherwise. The speed is the same; the
/// size is not.
pub trait Entry: Copy {
    fn get(self) -> usize;
}

impl Entry for u16 {
    #[inline(always)]
    fn get(self) -> usize {
        self as usize
    }
}

impl Entry for u32 {
    #[inline(always)]
    fn get(self) -> usize {
        self as usize
    }
}

/// The row every mode's automaton ends in when no terminal can match
/// any more.
pub const DEAD: usize = 0;

/// The tables of one lexer mode.
///
/// A state is the offset of its row in `rows`, so that following a
/// transition is one addition and one load, with no multiplication on
/// the way from one byte to the next. A row is:
///
/// - `[0]`: for a state just entered on the byte at `i`, `kind + 1` if
///   a terminal matched ending *before* that byte, at `i`; 0 otherwise;
/// - `[1]`: the same when the input ends in the state: a match ending
///   at the end of input;
/// - `[2 + class]`: the row to go to on a byte of the class.
///
/// Generated code holds these as statics; `grammr-compiler` also builds
/// them in memory, which is why the slices are borrowed.
#[derive(Debug, Clone, Copy)]
pub struct Mode<'a, E = u16> {
    /// The class of each byte. Bytes of one class behave alike in every
    /// state, so a row has a column per class, not per byte.
    pub classes: &'a [u8; 256],
    pub rows: &'a [E],
    /// The row the automaton starts in.
    pub start: usize,
    /// Kinds from this one up are layout: recognised and skipped.
    pub first_layout_kind: u16,
    /// Layout that nests, if the grammar has it.
    pub nested: Option<Nested<'a, E>>,
}

/// Layout that nests (`/* a /* b */ c */`), which no automaton skips:
/// the layout kind that opens it, and the automaton of what is inside,
/// where kind 0 opens another, kind 1 closes one, and every other kind
/// is skipped. The lexer counts.
#[derive(Debug, Clone, Copy)]
pub struct Nested<'a, E = u16> {
    pub kind: u16,
    pub classes: &'a [u8; 256],
    pub rows: &'a [E],
    pub start: usize,
}

/// What matches at `start` in an automaton, and where it ends:
/// `(kind, end)`.
#[inline]
fn scan<E: Entry>(
    classes: &[u8; 256],
    rows: &[E],
    first: usize,
    input: &[u8],
    start: usize,
) -> Option<(u16, usize)> {
    let mut state = first;
    let (mut accepted, mut end) = (0u16, start);
    for (at, &byte) in (start..).zip(&input[start..]) {
        state = rows[state + 2 + classes[byte as usize] as usize].get();
        let accept = rows[state].get() as u16;
        if accept != 0 {
            (accepted, end) = (accept, at);
        }
        if state == DEAD {
            return accepted.checked_sub(1).map(|kind| (kind, end));
        }
    }
    let accept = rows[state + 1].get() as u16;
    if accept != 0 {
        (accepted, end) = (accept, input.len());
    }
    accepted.checked_sub(1).map(|kind| (kind, end))
}

impl<E: Entry> Nested<'_, E> {
    /// From just after what opened it: where the layout ends, or where
    /// nothing that may be inside it matches (the end of the input, if
    /// it is not closed).
    fn skip(&self, input: &[u8], start: usize) -> Result<usize, usize> {
        let (mut pos, mut depth) = (start, 1usize);
        loop {
            match scan(self.classes, self.rows, self.start, input, pos) {
                Some((0, end)) => (pos, depth) = (end, depth + 1),
                Some((1, end)) if depth == 1 => return Ok(end),
                Some((1, end)) => (pos, depth) = (end, depth - 1),
                Some((_, end)) => pos = end,
                None => return Err(pos),
            }
        }
    }
}

/// What [`Mode::next`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lexed {
    Token(Token),
    /// Nothing but layout up to the end of the input.
    End,
    /// No terminal of the mode matches at this offset.
    Error {
        at: u32,
    },
}

impl<E: Entry> Mode<'_, E> {
    /// The terminal that matches at `start`, layout included, and where it
    /// ends: `(kind, end)`.
    #[inline]
    pub fn scan(&self, input: &[u8], start: usize) -> Option<(u16, usize)> {
        scan(self.classes, self.rows, self.start, input, start)
    }

    /// The next token at or after `pos`, skipping layout.
    ///
    /// Offsets are `u32`: inputs are limited to 4 GiB.
    #[inline]
    pub fn next(&self, input: &[u8], pos: u32) -> Lexed {
        let mut pos = pos as usize;
        loop {
            if pos >= input.len() {
                return Lexed::End;
            }
            match self.scan(input, pos) {
                Some((kind, end)) if kind >= self.first_layout_kind => {
                    pos = end;
                    if let Some(nested) = &self.nested {
                        if kind == nested.kind {
                            match nested.skip(input, pos) {
                                Ok(end) => pos = end,
                                Err(at) => return Lexed::Error { at: at as u32 },
                            }
                        }
                    }
                }
                Some((kind, end)) => {
                    return Lexed::Token(Token {
                        kind,
                        start: pos as u32,
                        end: end as u32,
                    });
                }
                None => return Lexed::Error { at: pos as u32 },
            }
        }
    }
}
