// SPDX-License-Identifier: Apache-2.0

//! The parser of grammr's grammar language: bootstrap stage 0.
//!
//! grammr cannot generate parsers yet, so rustemo generates this one, at
//! build time, from `grammr.rustemo` (rustemo's grammar of its own
//! language, unchanged). Nothing generated is checked in.
//!
//! The decision is recorded in
//! `docs/design/2026-12-04-bootstrap-grammar-front-end-with-rustemo.md`.
//! This is scaffolding with a planned end: once grammr generates parsers,
//! a released grammr generates the parser of the next one (v1 is built
//! with v0's generated parser), and this module, `build.rs` and the two
//! rustemo dependencies go. To keep that replacement small, nothing
//! outside [`crate::grammar`]'s reader may use the types in here: the
//! rest of the generator sees only [`crate::grammar::Grammar`].

/// rustemo's output, which is not held to this crate's lints.
#[allow(clippy::all)]
mod generated {
    rustemo::rustemo_mod!(pub(crate) grammr, "/src/lang");
    rustemo::rustemo_mod!(pub(crate) grammr_actions, "/src/lang");
}

pub(crate) use generated::{grammr, grammr_actions};
