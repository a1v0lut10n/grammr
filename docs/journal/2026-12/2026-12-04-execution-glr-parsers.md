---
date: 2026-12-04
type: journal
components: []
aspects: []
design: docs/design/2026-12-04-glr-parsers.md
---

# GLR parsers: right-nulled tables, the RNGLR driver, forests (GRM-0013)

- **When:** 2026-12-04 19:04:04

## Context

With typed ASTs generated and the acceptance targets met (GRM-0012),
the other half of the project's scope was untouched: a grammar with a
conflict in its LR table was refused. The project owner chose GLR as
the next step.

## Details

Decided (design record, accepted): RNGLR on the LR automaton with
right-nulled reductions; asking for GLR is explicit (`generate_glr`);
a head lexes in the mode of its state, so stack levels are byte
positions; the result is a forest from which any `Actions` build tree
number `i`; flat index-based stack and forest. Left out on purpose:
running as an LR parser while there is one head.

Built:

- `grammr-compiler/src/table.rs`: `Options::glr()`, right-nulled
  reductions (`Action::ReduceNulled`).
- `grammr/src/glr.rs`: the driver and the forest (`solutions`,
  `ambiguities`, `build`, `tree`). Embedded in GLR parsers only.
- `grammr-compiler/src/generate.rs`: `Parser::glr`, the tables a GLR
  parser needs besides (entries of several actions, production
  right-hand sides, how each nonterminal derives nothing), and its
  functions. `ast::parse` and `ast::build` work on a GLR parser.
- Bench: the cola and JSON grammars also generated as GLR parsers.

Verified:

- Tree counts against a count made from the grammar alone (every split
  of the input for every production), for every string up to a length,
  on 13 grammars: ambiguous expressions, bracketings, palindromes,
  hidden left recursion, empty rules at the start, in the middle and at
  the end. All trees of a forest distinct.
- On JSON, cola and a calculator the one tree equals the LR driver's,
  node for node and span for span.
- rustemo's GLR test inputs, by hand: 14 of 16 the same count; the two
  cyclic grammars differ by intent (endlessly many, where rustemo says
  1). The comparison found a bug: a tail the parser reduced without
  visiting, deriving nothing in two ways, counted once. Fixed; the
  grammar is in the tests.
- GLR parsers for all 98 grammars of the sibling checkouts that get
  lexer modes compile, warnings denied (by hand); 21 had no parser
  before.
- A generated GLR parser compiled by `rustc` alone and run: two typed
  trees for `1 + 2! * 3`.

Measured (Apple M4 Pro, 10,000 claims, release, best of 25), on
grammars without conflicts:

| Ledger | LR syntax tree | GLR forest | LR AST | GLR AST |
|---|---|---|---|---|
| cola | 22.4 ms | 66.4 ms | 25.5 ms | 96.0 ms |
| JSON | 16.5 ms | 54.0 ms | 19.3 ms | 75.0 ms |

- The GLR driver is about 3 times slower than the LR driver where it
  is not needed; nearly 4 times for an AST.
- Reusing the vectors of levels took the forest from 73.9 to 64.7 ms
  (cola); nothing else was tried.

Not in this slice: the LR fast path for one head; lexical ambiguity
(two terminals on the same text); errors that gather what every head
expected.

## Links

- `docs/reference/benchmarks.md`, section "The GLR driver on grammars
  that do not need it"
- `docs/design/2026-12-04-lexer-and-runtime-contract.md`
- PR #15 (GRM-0012, merge commit `28a6747`)
