---
date: 2026-12-05
type: journal
components: []
aspects: []
---

# What a parse reads of the tables: a bench mode (GRM-0026)

- **When:** 2026-12-05 21:37:20

## Context

The incubation note on constraints
(`docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`,
use 5) lists three layouts of the tables as integer optimisation that
would need finite domains in claimr: rows by displacement, terminals
numbered so that a state's expected set is a range or a bitmask, and
LR states assigned to as few lexer modes as possible. The project
owner asked whether these would make generated parsers faster, and
then to measure the cache misses on the bench ledgers before anything
else. The ground rule applies: no optimisation on the strength of an
argument.

## Details

Built, in the bench crate:

- `bench/src/tables.rs` and the mode `grammr-bench --tables`. It runs
  the LR driver and the lexer loop once more on the tables in memory
  (a copy that builds nothing), and notes every read of a table by the
  line of the cache it falls in. It reports how much of the tables a
  parse reads, the misses of a model cache of 4 to 64 KiB holding only
  lines of the tables, and the time of the real driver with the
  lexer's rows as emitted (`u16`) and in twice the bytes (`u32`).
- `--tables --grammar FILE --text FILE` for a grammar that is not one
  of the ledgers'.
- Two tests: the trace finds the ledgers' tokens and its counts are
  consistent; a text that does not parse is refused.

No counter of the processor is read: macOS wants root for that, and
neither `perf` nor valgrind is to be had here. The misses are of a
model and a floor; the two times are the measurement on the machine.

Found (the record is `docs/reference/benchmarks.md`, "What a parse
reads of the tables"):

- A parse of a ledger reads 9 to 15 KiB of tables of 53 and 90 KiB;
  99% of its reads fall in 7 to 9 KiB. claimr's grammar on its example
  programs, the largest tables at hand, reads 48.5 KiB of 137.
- Twice the bytes of lexer rows cost between nothing and 3% in all
  three cases, within what two runs differ by.
- So none of the three layouts has anything to gain on this machine
  for grammars of this size, and they give grammr no reason to ask
  claimr for finite domains.

A correction made on the way: the first run of the measurement,
outside the harness, gave +8.7% for claimr with the rows doubled, and
that was reported to the project owner as a sign that a grammar of
claimr's size feels its footprint. Two runs in the harness gave +2.3%
and −0.0%. The figure is taken for noise and the record says so.

Not measured, and so not concluded: a core with a first-level cache
of 32 to 48 KiB; a grammar several times claimr's size; parses that
build a tree or an AST. The mode does not trace layout that nests,
and the harness builds grammr without `constraints`, so grammr's own
grammar and phenotyper's are outside it.

Verified: `cargo clippy --all-targets -- -D warnings`, `cargo fmt
--all -- --check`, `cargo test -p grammr-bench`.

## Links

- `bench/src/tables.rs`, `bench/README.md` ("What a parse reads of the
  tables")
- `docs/reference/benchmarks.md` ("What a parse reads of the tables
  (2026-12-05)")
- `docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`
- claimr: `docs/incubation/2026-11-11-integer-domains-and-propagation.md`
