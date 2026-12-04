---
date: 2026-12-04
type: journal
components: []
aspects: []
design: docs/design/2026-12-04-lexer-and-runtime-contract.md
---

# The single-mode lexer generator and the runtime lexer loop (GRM-0006)

- **When:** 2026-12-04 16:01:53

## Context

The lexer and runtime contract was accepted earlier the same day, and the
spike had shown that one automaton per lexer mode, built as the product of
one leftmost-first automaton per terminal, reproduces rustemo's token
selection. This is the first implementation slice of that design, and the
first grammr code the benchmark harness can measure.

## Details

Built:

- `grammr/src/lexer.rs`: `Mode`, the tables of one lexer mode, with `scan`
  (one match, layout included) and `next` (next token, layout skipped).
  One table lookup per byte, safe code, no allocation.
- `grammr-compiler/src/lexer.rs`: `ModeTables::build` from terminals and
  layout patterns; byte-class compression; `emit()` writes the tables as
  Rust source.
- The whole selection rule is compiled into the tables: a component that
  can no longer win is held in its dead state, so the loop compares no
  ranks. The spike compared one rank per accepting state.
- Rejected at generation time: a terminal that can match the empty
  string, and lookaround.

Verified: the automaton against the rule stated independently (one regex
at a time, then the selection rule) at every position of 60,000 random
texts per case: cola including its lazy block-string pattern, JSON, and a
contrived set with priorities, prefix strings and tying regexes. The
priority half of the rule was untested in the spike. In the harness each
pass must find exactly the tokens the ledger holds.

Measured (Apple M4 Pro, 10,000 claims, release, best of 15, tokens only):

| Ledger | Tokens | Best ms | MB/s | ns/token |
|---|---|---|---|---|
| cola | 720,005 | 16.0 | 320.8 | 22.3 |
| JSON | 760,005 | 11.2 | 313.3 | 14.8 |

- Layout costs what its bytes cost; under rustemo it was 42% of colap's
  parse time.
- Room under the design's targets: 16 of 74 ms for cola, 11 of 26 ms for
  JSON.
- Lexing JSON alone takes longer than serde_json's whole parse (9.1 ms
  in the same session). The loop is the plain first one; what tuning
  buys is not measured.

Not in this slice: per-state modes and the lex-once check (both need the
LR automaton), minimisation of the product automaton.

## Links

- PR #8 (merge commit `0c3250f`)
- `docs/reference/benchmarks.md`, section "grammr's lexer, tokens only"
- `docs/analysis/2026-12-04-lexer-mode-automaton-spike.md`
