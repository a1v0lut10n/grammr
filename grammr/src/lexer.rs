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

/// The state every mode's automaton ends in when no terminal can match
/// any more.
pub const DEAD: u16 = 0;
/// The state every mode's automaton starts in.
pub const START: u16 = 1;

/// The tables of one lexer mode.
///
/// Generated code holds these as statics; `grammr-compiler` also builds
/// them in memory, which is why the slices are borrowed.
#[derive(Debug, Clone, Copy)]
pub struct Mode<'a> {
    /// The class of each byte. Bytes of one class behave alike in every
    /// state, so the transition table has a column per class, not per byte.
    pub classes: &'a [u8; 256],
    /// Number of byte classes: the width of a row of `transitions`.
    pub class_count: usize,
    /// `transitions[state * class_count + class]` is the next state.
    pub transitions: &'a [u16],
    /// For a state just entered on the byte at `i`: `kind + 1` if a
    /// terminal matched ending *before* that byte, at `i`; 0 otherwise.
    pub accept: &'a [u16],
    /// The same when the input ends in the state: a match ending at the
    /// end of input.
    pub accept_at_end: &'a [u16],
    /// Kinds from this one up are layout: recognised and skipped.
    pub first_layout_kind: u16,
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

impl Mode<'_> {
    /// The terminal that matches at `start`, layout included, and where it
    /// ends: `(kind, end)`.
    #[inline]
    pub fn scan(&self, input: &[u8], start: usize) -> Option<(u16, usize)> {
        let mut state = START as usize;
        let (mut accepted, mut end) = (0u16, start);
        for (at, &byte) in (start..).zip(&input[start..]) {
            state = self.transitions
                [state * self.class_count + self.classes[byte as usize] as usize]
                as usize;
            let accept = self.accept[state];
            if accept != 0 {
                (accepted, end) = (accept, at);
            }
            if state == DEAD as usize {
                return accepted.checked_sub(1).map(|kind| (kind, end));
            }
        }
        let accept = self.accept_at_end[state];
        if accept != 0 {
            (accepted, end) = (accept, input.len());
        }
        accepted.checked_sub(1).map(|kind| (kind, end))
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
                Some((kind, end)) if kind >= self.first_layout_kind => pos = end,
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
