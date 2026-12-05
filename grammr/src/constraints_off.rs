// SPDX-License-Identifier: Apache-2.0

//! The `constraints` section of a grammar, where there is nothing to
//! decide by it: grammr built without the feature `constraints`. A
//! grammar with the section is refused, with the feature's name.
//!
//! The same items as `constraints.rs`, which the feature builds in
//! this module's place.

use crate::grammar::{Associativity, Grammar, GrammarError};
use std::cmp::Ordering;

/// The order of a grammar's productions by its `constraints` section.
/// There is none here: [`Order::new`] fails.
pub struct Order(());

impl Order {
    pub fn new(grammar: &Grammar) -> Result<Order, GrammarError> {
        Err(GrammarError {
            message: "the grammar has a `constraints` section, and this grammr was built \
                      without the feature `constraints` that decides by one"
                .to_string(),
            span: grammar.constraints.as_ref().map(|section| section.span),
            line_column: None,
        })
    }

    pub fn compare(&mut self, _: usize, _: usize) -> Option<Ordering> {
        None
    }

    pub fn associativity(&mut self, _: usize) -> Associativity {
        Associativity::None
    }

    pub fn apart(&mut self, _: usize, _: usize) -> bool {
        false
    }

    pub fn terminal_associativity(&mut self, _: usize) -> Associativity {
        Associativity::None
    }

    pub fn finish(self) -> Result<(), GrammarError> {
        Ok(())
    }
}
