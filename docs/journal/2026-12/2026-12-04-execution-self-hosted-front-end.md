---
date: 2026-12-04
type: journal
components: []
aspects: []
design: docs/design/2026-12-04-bootstrap-grammar-front-end-with-rustemo.md
---

# The grammar front end runs on a parser grammr generated (GRM-0017)

- **When:** 2026-12-04 21:20:41

## Context

The front end was bootstrapped on a rustemo-generated parser, as
scaffolding with a planned end (the bootstrap record, decision 2):
once grammr generates parsers, it generates the parser of its own
language, and that parser is checked in. With LR parsers, typed ASTs
and GLR in place, the project owner chose to take that step. The
record named the one precondition: the language's comments nest, so
its `Layout` rule is recursive, and grammr's lexer skips only regular
layout.

## Details

Built:

- **Layout that nests.** `grammr/src/lexer.rs`: `Nested`, a second
  automaton for what is inside, in which kind 0 opens another and
  kind 1 closes one; the lexer counts. A mode carries it as
  `Mode::nested`. `Grammar::layout` recognises it in the `Layout`
  rule: one recursive rule `C: Open Inside Close | ...`, `Open` and
  `Close` terminals, `Inside` a repetition of terminals or `C`, `C`
  an item of the layout, its other alternatives single terminals.
  Any other recursive shape is refused, with that description. What
  is inside is lexed by the grammar's own terminals under the usual
  rule, so that a line comment hides a `*/` as it does for rustemo.
- **The parser.** `grammr-compiler/src/lang/parser.rs`: what
  `generate` makes of `src/lang/grammr.rustemo`, with the licence
  line of this repository before it; made again by the `bootstrap`
  example.
- **The reader** in `src/grammar.rs`, on the typed AST of that
  parser. Names and constants are slices of the source; where one is
  comes from the slice.
- **Gone:** `grammr-compiler/build.rs`, and the generator's
  dependencies on `rustemo` and `rustemo-compiler`. The bench keeps
  rustemo, as the baseline.

Verified:

- The `Grammar` read from each of the 109 `.rustemo` files of the
  sibling checkouts, spans included, by the reader on rustemo's
  parser and by this one: no difference (by hand, dumps compared).
- 27 more texts against a checkout of `main`: comments nested, ending
  in `**/`, `/*/`, with a line comment hiding a `*/`, not closed,
  closed too often; every kind of error the reader reports. The same
  grammars, and every error at the same line and column.
- `tests/bootstrap.rs`: the parser checked in is what the generator,
  built on it, makes of the grammar (a fixed point); the grammar of
  the language reads itself; comments nest in a grammar; syntax
  errors; and layout that nests in a generated parser of another
  grammar.
- The bench: the LR rows as before (cola AST 26.1 ms, JSON 19.7 ms;
  10,000 claims, Apple M4 Pro). The GLR forest for cola read 31.4 to
  32.5 ms against 29.0 at GRM-0016 and 30.5 to 31.3 before that; taken
  as the spread of runs and not looked into.

What differs from before, and from what was planned:

- **A syntax error's message** is grammr's, no longer rustemo's: what
  was found, and the terminals expected by their names in the grammar
  (`Colon`, not `:`).
- **The lexer contract foresaw a declared pair of nesting delimiters**
  (decision 2). The shape is found in the `Layout` rule instead, so
  that rustemo's grammars are read unchanged; no notation was added.
- **A chore from now on:** the parser checked in holds a copy of the
  runtime, so a change to `grammr/src/lexer.rs` or `parser.rs`, like
  one to the grammar or to what the generator emits, needs the
  `bootstrap` example run; the fixed-point test says so until it is.
- The file is 484 KB, most of it tables.

## Links

- `docs/design/2026-12-04-bootstrap-grammar-front-end-with-rustemo.md`
  (decisions 2 and 3; consequences)
- `docs/design/2026-12-04-lexer-and-runtime-contract.md` (decision 2)
- `grammr-compiler/src/lang/mod.rs`
- PR #19 (GRM-0016, merge commit `4e78f67`)
