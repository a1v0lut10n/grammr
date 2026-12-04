---
date: 2026-12-04
type: journal
components: []
aspects: []
---

# A generated parser carries the fingerprint of its grammar (GRM-0020)

- **When:** 2026-12-04 23:20:25

## Context

claimr is the first project outside grammr to take a grammr-generated
parser (CLM-0039). It checks the parser in, so that it depends on no
parser generator; its CI has no grammr to make the parser again. A
parser that is checked in can fall behind its grammar, and nothing
said so: grammr's own front end had a test for that for one ticket
(GRM-0017), which worked only because the generator was at hand.

## Details

Built:

- `generate` and `generate_glr` end the parser with
  `pub const GRAMMAR_FINGERPRINT: u64`: FNV-1a, 64 bits, over the bytes
  of the grammar's text, carriage returns left out, so that a checkout
  with other line endings is the same grammar.
- `grammr_compiler::generate::fingerprint` computes it.
- The README shows the test a crate writes: six lines, no dependency.

It tells that the grammar changed. It does not tell that the generator
did: a parser made by an older grammr of the same grammar passes.

Found on the way: the test that compiles a generated parser alone,
with warnings denied, refused the constant as unused, so it carries
`#[allow(dead_code)]`.

Verified: FNV-1a's published test vectors; both kinds of parser end
with the constant; another grammar gives another fingerprint, other
line endings the same.

This was added without the project owner asking for it, as what the
checked-in parser in claimr rests on; reported with that work.

## Links

- `grammr-compiler/src/generate.rs`, `grammr-compiler/tests/generate.rs`
- claimr CLM-0039 (`tests/grammar_fingerprint.rs` there)
