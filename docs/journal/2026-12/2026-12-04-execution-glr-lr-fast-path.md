---
date: 2026-12-04
type: journal
components: []
aspects: []
design: docs/design/2026-12-04-glr-parsers.md
---

# The GLR driver runs as an LR driver while it has one head (GRM-0014)

- **When:** 2026-12-04 19:22:57

## Context

The GLR design record (GRM-0013) left one thing out on purpose and
named it as the next piece of work: the driver did nothing to notice
that it had one head, and was about 3 times slower than the LR driver
on input without ambiguity. A grammar that needs GLR in one corner
paid for it everywhere.

## Details

Built:

- `grammr/src/glr.rs`: while there is one head and its entry has one
  action, the top of the stack is two plain vectors (states, forest
  nodes) above a stack node, and the token is kept across reductions
  as in the LR driver. An entry of several actions or of none, or a
  reduction that would go below a stack node with more than one edge,
  turns the vectors into stack nodes and hands over to the levels; one
  head left in the one pending level hands back. The forest is built
  either way.
- `grammr-compiler/src/modes.rs`, `generate.rs`: the table that says
  where a kept token must be lexed again is now made for GLR tables
  too (right-nulled reductions included).
- The forest records whether any node has more than one way, so that
  counting and building a tree skip their arithmetic when none has.

Verified:

- The tests of GRM-0013 unchanged: tree counts against the count made
  from the grammar alone on 13 grammars, the LR driver's tree node for
  node on JSON, cola and a calculator.
- A new test goes between the two modes many times in one input:
  counts (4,096 trees over 12 ambiguous statements, 12 ambiguous
  nodes) and an error's position.
- rustemo's GLR test inputs, by hand: 17 of 19 the same count, the two
  cyclic grammars differing by intent. The comparison found a bug in
  the handover: what the one head had reduced where it stood was not
  known to the levels, so a second derivation of the same nonterminal
  from the same stack node made a second forest node and was lost
  (Nozohoor-Farshi's G1 reported 1 tree). Fixed by counting the
  entries reduced since the last shift and handing them over; G1 is in
  the tests.
- Not repeated: compiling GLR parsers for all 98 grammars of the
  sibling checkouts. The generated code changed in the embedded driver
  and one table only; the standalone compile-and-run test passes.

Measured (Apple M4 Pro, 10,000 claims, release, best of 25), grammars
without conflicts:

| Ledger | LR syntax tree | GLR forest | before | LR AST | GLR AST | before |
|---|---|---|---|---|---|---|
| cola | 23.5 ms | 31.1 ms | 66.4 ms | 26.0 ms | 56.0 ms | 96.0 ms |
| JSON | 17.2 ms | 22.1 ms | 54.0 ms | 19.3 ms | 39.6 ms | 75.0 ms |

- A forest costs 1.3 times the LR driver's syntax tree (was 3.0 to
  3.3).
- An AST costs 2.1 times the LR driver's (was 3.8 to 3.9): the second
  pass over the forest is now most of the difference. Not choosing by
  index in a forest of one tree took 1% off.
- By hand, outside the harness (600,000 tokens, a grammar with an
  ambiguous expression in some statements): none ambiguous 15.7 ms,
  one statement in 98 ambiguous 16.9 ms, every other one 41.9 ms.

Still open: calling the actions while parsing where there is one head,
which would spare a GLR AST its second pass; lexical ambiguity.

## Links

- `docs/reference/benchmarks.md`, section "The GLR driver with one
  head"
- McPeak and Necula, "Elkhound: a fast, practical GLR parser
  generator", CC 2004
- PR #16 (GRM-0013, merge commit `547e83d`)
