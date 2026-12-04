---
date: 2026-12-04
type: journal
components: []
aspects: []
design: docs/design/2026-12-04-self-contained-generated-parsers.md
---

# The runtime driver and self-contained generated parsers (GRM-0010)

- **When:** 2026-12-04 17:34:55

## Context

With grammar front end, LR tables and lexer modes per state in place
(GRM-0007 to GRM-0009), the missing piece for a first grammr parser was
the driver and the emission of the tables. Before starting, the project
owner asked whether generated parsers could be self-contained, so that
client applications have no run-time dependency on grammr.

## Details

Decided (design record, accepted): generated parsers carry their
runtime. The generator writes the lexer loop and the driver into the
generated file next to the tables; the `grammr` crate stays the one
source, exporting its own source text (`grammr::SOURCES`). This amends
only the packaging in decision 5 of the lexer and runtime contract.
Rejected: linking the runtime crate (dependency and version coupling on
every client; kept as a possible option), and a second copy of the
runtime in the generator.

Also recorded from GRM-0009, merged as PR #12 without an entry of its
own: lexer modes per parser state, and the finding that no token needs
lexing twice (0 of 1,985 reducing entries over 98 grammars), because the
state reduced into expects a subset of what the reducing state expected.

Built:

- `grammr/src/parser.rs`: the LR driver over packed `u16` tables, three
  reused stacks (states, spans, values), each token lexed in the mode of
  the state that needs it, spans always on, safe code. An `Actions`
  trait decides what is built; built in are nothing and a concrete
  syntax tree in two flat vectors.
- `grammr-compiler/src/generate.rs`: packs the tables and emits one
  self-contained source file. Grammars with conflicts are refused with
  the conflicts listed.
- Bench: `--grammr` runs the generated cola and JSON parsers.

Verified:

- Generated parsers compiled by `rustc` alone, linking only `std`, under
  `#![forbid(unsafe_code)]` and `#![deny(warnings)]`, and run: a client
  evaluator on the calculator, JSON with accented text.
- Tree shapes follow priority and associativity; spans; error offsets
  with what was found and expected; agreement with the generator's
  checking recognizer.
- In the bench a tree must hold exactly the ledger's tokens.

Measured (Apple M4 Pro, 10,000 claims, release, best of 15):

| Ledger | Nothing built | Syntax tree | rustemo (AST) | serde_json |
|---|---|---|---|---|
| cola | 26.0 ms | 28.4 ms | 447.6 ms | |
| JSON | 18.9 ms | 21.7 ms | 155.4 ms | 8.4 ms |

- The tree is not the typed AST the baselines build, so this is not the
  design's acceptance measurement.
- The tree is under both targets (74 ms cola, 26 ms JSON); JSON leaves
  about 4 ms for what an AST costs over the tree.
- The driver costs about as much as the lexer (10 ms over lexing alone
  for cola, 8 ms for JSON); where is not measured.

Not in this slice: typed ASTs, GLR, table compression (the generated
JSON parser is about 185 kB of source, mostly lexer tables).

## Links

- `docs/reference/benchmarks.md`, section "grammr's generated parsers"
- `docs/design/2026-12-04-lexer-and-runtime-contract.md`
- PR #12 (GRM-0009, merge commit `d643cd4`)
