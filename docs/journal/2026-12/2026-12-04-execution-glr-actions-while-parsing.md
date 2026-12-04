---
date: 2026-12-04
type: journal
components: []
aspects: []
design: docs/design/2026-12-04-glr-actions-while-parsing.md
---

# A GLR parser builds while it parses, where it has one head (GRM-0015)

- **When:** 2026-12-04 19:50:01

## Context

After GRM-0014 a GLR parser's forest cost 1.3 times the LR driver's
syntax tree, but its AST still 2.1 times the LR parser's: it was built
in a second pass over the forest. The project owner chose to have the
actions called during the parse while there is one head.

## Details

Decided (design record, accepted): the one head calls the actions and
keeps values on its stack; where the graph takes over the values
become leaves of the forest; what the graph leaves on the stack is
built when the head reduces it, if it has one tree; from the first
part with several trees the rest goes to the forest. The result is
`Parsed::One(value)` or `Parsed::Many(trees)`. The forest-only
`parse` stays.

Built:

- `grammr/src/glr.rs`: `parse_with`, `Parsed`, `Trees`; the loop
  of one head with actions (`Driver::direct`), values to leaves
  (`Driver::leaves`), a family that stands for a built value, and
  one routine that builds a node's tree for all callers.
- `grammr-compiler/src/generate.rs`: a GLR parser's `parse_with`
  and `build_from`. `src/ast.rs`: `ast::parse` of a GLR parser
  uses them; `Slot` derives `Clone`.

Verified:

- Every input of the GLR tests also goes through `parse_with` and
  must give the trees, counts and errors of the forest; every node's
  span is checked against the text of its tokens.
- On JSON, cola and a calculator the tree built while parsing equals
  the LR driver's, spans included.
- A new test sends values through the graph and back 120 times on an
  input with one tree, and builds the 10 trees of an ambiguous one.
- A trace of the test run, taken once and removed, showed each new
  path reached (values built out of the forest 520 times; the parse
  ending in a forest with one tree and with several).
- A generated GLR parser compiled by `rustc` alone uses the new
  functions.
- Not repeated: rustemo's GLR test inputs and the compile sweep over
  the 98 grammars of the sibling checkouts.

Measured (Apple M4 Pro, 10,000 claims, release, best of 25), grammars
without conflicts:

| Ledger | LR AST | GLR AST | before |
|---|---|---|---|
| cola | 25.7 ms | 33.1 ms | 56.0 ms |
| JSON | 19.2 ms | 23.4 ms | 39.6 ms |

By hand, outside the harness (600,000 tokens, a concrete syntax tree,
forest-then-tree against while parsing): no statement needing the
graph 22.7 / 15.1 ms; one in 98 not LR 24.7 / 18.1; every other one
not LR 73.8 / 80.0 (slower); one ambiguous statement at the end 26.8 /
15.0, at the start 26.5 / 27.4.

Still open: what is left between a GLR parser's AST and an LR
parser's was not looked into; lexical ambiguity.

## Links

- `docs/reference/benchmarks.md`, section "A GLR parser's AST, built
  while parsing"
- `docs/design/2026-12-04-glr-parsers.md`
- PR #17 (GRM-0014, merge commit `df1a153`)
