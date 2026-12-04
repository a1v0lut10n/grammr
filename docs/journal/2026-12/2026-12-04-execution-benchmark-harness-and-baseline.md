---
date: 2026-12-04
type: journal
components: []
aspects: []
---

# Benchmark harness built, and the baseline grammr has to beat

- **When:** 2026-12-04 12:50:47 local

## Context

The founding analysis put rustemo's cost in its runtime but timed nothing.
Before any runtime design, grammr needed a harness and a baseline, with
colap as the anchor workload (GRM-0001), a way to tell the generator's
cost from the format's (GRM-0002), and an account of why cola is slower
than JSON under the same generator (GRM-0003).

## Details

`bench/` (`grammr-bench`) writes one generated ledger of claims as cola,
JSON, YAML and TOML and reads it with colap 0.5.0 (rustemo 0.9.1),
parsers generated here by rustemo 0.9.1, serde_json, serde_yaml 0.9 and
toml. Only the parse is timed; every timed reading is verified (claims,
fields, sum of one numeric field), and tests check the texts carry the
same values. rustemo and colap are pinned so the baseline cannot move.

Baseline at 10,000 claims on an Apple M4 Pro, best of 15:

- serde_json 8.5 ms; rustemo on the same JSON text 149.4 ms. The
  generator alone costs a factor of 17.5.
- cola on rustemo (colap's parser, AST only) 431.1 ms, 50 times
  serde_json, 5.9 times serde_yaml, 13 times toml. The generated parser
  is 91% of what a colap user pays.

The cost-factor experiment split colap's 429 ms: about 180 ms is the
nested parser rustemo runs for a `Layout` rule (paid per run of
whitespace; the same indentation is free with built-in skipping), about
40 ms is source spans on AST nodes, about 60 ms is unexplained
grammar-specific cost per token, and about 150 ms is rustemo's cost on
the simplest grammar.

Consequences for the design: layout recognised by the lexer comes first
among cola-specific costs; the per-token cost is the larger prize;
position tracking has to be cheap enough to leave on.

Verified by: `cargo test` (data equivalence and full readings for every
parser and variant), CI on PRs #2 and #3, and repeated release runs
agreeing within 2 to 4%.

Not done: the C grammar and claimr's grammar as workloads; ns per token;
the cause of the 60 ms remainder. The gaps measured here are wider than
in the draft comparison of 2026-11-18 (about 5 times YAML, 25 times
JSON); the setups differ and the difference was not investigated.

## Links

- `docs/reference/benchmarks.md`: the recorded runs
- `bench/README.md`: what the harness measures and how
- `docs/analysis/2026-12-03-rustemo-performance-baseline.md`
- PRs #2 (GRM-0001), #3 (GRM-0002) and #4 (GRM-0003, which carries this
  entry)
