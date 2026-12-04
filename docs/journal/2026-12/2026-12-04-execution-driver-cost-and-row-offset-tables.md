---
date: 2026-12-04
type: journal
components: []
aspects: []
---

# Where a parse spends its time, and tables as row offsets (GRM-0011)

- **When:** 2026-12-04 18:02:45

## Context

The first generated parsers (GRM-0010) recognised the cola ledger in
26.0 ms and the JSON one in 18.9 ms, where lexing alone takes 16.0 and
11.0 ms: the driver seemed to cost about as much as the lexer. The
project owner asked to find where the driver's time goes, before typed
ASTs are started.

## Details

Investigated (Apple M4 Pro, 10,000 claims, release, best of 25):

- A sampling profile: 63% of a cola parse in the lexer's scan, 37% in
  the driver.
- Replay of a recorded parse, lexer and driver timed apart: cola 16.05 +
  7.92 ms of 25.97; JSON 11.03 + 5.83 ms of 18.97. About 2 ms in each
  is in neither alone and is not explained.
- Lexing in the parser's modes costs what lexing in one mode costs.
- cola takes 1.35 reductions per token, JSON 0.80; 47% of cola's
  reductions are of one-symbol productions.
- Ruled out by measurement: the slice of the token's text, the call
  into the actions for unit productions, the number of stacks (one
  stack was slower than two).
- The cause: the next state depends on the last through loads that
  cannot overlap. A reduction took four loads and two multiplications
  in sequence, a lexer step a multiplication and a load per byte.

Changed, after timing prototypes in the same replay:

- Parser tables: one `u32` row per state, mode, actions and gotos
  together; a state is its row's offset; a reduce entry holds the
  production and its length.
- Lexer tables: one row per state, accept entries and transitions
  together; a state is its row's offset. Entries are `u16`, or `u32`
  for a grammar with a mode too large for `u16` offsets (generic
  `Entry` in the runtime).

| Generated parser | Before | After |
|---|---|---|
| cola, nothing built | 26.0 ms | 20.3 ms |
| cola, syntax tree | 28.2 ms | 22.9 ms |
| JSON, nothing built | 19.0 ms | 14.9 ms |
| JSON, syntax tree | 20.5 ms | 16.8 ms |
| cola, lexer only | 16.0 ms | 13.5 ms |
| JSON, lexer only | 11.0 ms | 9.3 ms |

Cost: parser tables twice the bytes (cola 3.1 to 6.4 kB); lexer tables
two columns wider (cola 42 to 48 kB, claimr 97 to 112 kB); rustemo's
Unicode test grammar, the one grammar that needs `u32` lexer entries,
513 to 1,050 kB. `u16` and `u32` entries measured the same speed.

Verified: the whole test suite on the new layout; the standalone
compile test now also generates, compiles and runs a parser with `u32`
lexer tables on Cyrillic and accented text.

Departs from the text of the self-contained parsers design record,
which describes packed `u16` actions; its decision (parsers carry
their runtime) is untouched, and the record is left as accepted.

Left: the lexer is two thirds of a parse (layout and token are two
scans per token); unit reductions; the unexplained 2 ms.

## Links

- `docs/analysis/2026-12-04-where-a-parse-spends-its-time.md`
- `docs/reference/benchmarks.md`, section "tables as row offsets"
- `docs/design/2026-12-04-self-contained-generated-parsers.md`
- PR #13 (GRM-0010, merge commit `8d20fbd`)
