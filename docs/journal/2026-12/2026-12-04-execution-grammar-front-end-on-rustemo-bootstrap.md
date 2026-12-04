---
date: 2026-12-04
type: journal
components: []
aspects: []
design: docs/design/2026-12-04-bootstrap-grammar-front-end-with-rustemo.md
---

# The grammar front end, bootstrapped on a rustemo-generated parser (GRM-0007)

- **When:** 2026-12-04 16:01:53

## Context

After the lexer generator, everything further (real terminals for the
lexer, the LR table builder) needs grammars read into a model. grammr
cannot generate the parser for its own grammar language yet. The decision
was to bootstrap on rustemo's parser, on the understanding that grammr
becomes self-bootstrapping and supersedes it: v1 built with the parser v0
generated.

## Details

Decided (design record, accepted):

- Stage 0: rustemo 0.9.1 generates the grammar-language parser at build
  time from `grammr-compiler/src/lang/grammr.rustemo`, which is rustemo's
  grammar of its own language, unchanged and attributed.
- At self-hosting each version is built with the previous one's generated
  parser, checked in; the rustemo dependencies then go.
- Only the reader in `grammr-compiler/src/grammar.rs` uses the generated
  parser's types.
- Rejected: a hand-written parser (thrown away at self-hosting); adapting
  `rustemo-compiler`'s front end (private, and bound to rustemo's table
  construction and type inference); designing grammr's own notation first
  (loses rustemo's grammars as test material).

Built:

- `grammar::Grammar`: terminals, nonterminals, plain productions with
  priority, associativity, kind and user metadata; `*`, `+`, `?`,
  separators, groups and inline strings resolved; errors with line and
  column.
- `Grammar::lexer_mode()`: the terminals the start rule reaches, and the
  `Layout` rule turned into a lexer pattern with the empty match removed
  (whitespace when there is no `Layout` rule).
- `\b` in the lexer generator is the ASCII word boundary (lexer design,
  decision 8); such patterns were rejected before.
- The bench reads its grammar files through the front end; lexer timings
  unchanged (cola 16.1 ms, JSON 11.2 ms).
- `examples/check` reports what grammr makes of a grammar file.

Verified: of the 112 `.rustemo` files in the rustemo, claimr and colap
checkouts and this repository, 109 read (the other 3 are rustemo's
deliberate error tests) and 101 get a lexer, claimr and colap among them.

Found along the way:

- grammr cannot lex its own grammar language: its comments nest, so its
  `Layout` rule is recursive, and the nested-comment counter of the lexer
  design is not built. A precondition of self-hosting.
- Deliberate differences from rustemo 0.9.1: `A+[Comma]` is `A1Comma`
  (rustemo names it and `A+` both `A1`); groups work; greedy operators
  and `import` are errors; layout is skipped repeatedly, where rustemo
  skips one match.
- `prefer`, `finish` and `nofinish` are read but not acted on.

## Links

- PR #9
- `docs/design/2026-12-04-lexer-and-runtime-contract.md`
