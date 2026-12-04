# Benchmarks

Recorded runs of the harness in `bench/` (how it measures: `bench/README.md`).
A run is only comparable with another run on the same machine; ratios
travel better than times, and not perfectly.

## Baseline before any grammr code (2026-12-04)

Apple M4 Pro, macOS 27.2.1, rustc 1.100.0, release profile, 15 rounds after
one warm-up, harness at GRM-0001. Two consecutive runs agreed within 2%.

10,000 claims:

| Format | Parser | Builds | Bytes | Best ms | MB/s | µs/claim | × JSON |
|---|---|---|---|---|---|---|---|
| cola | colap 0.5.0 (rustemo 0.9.1) | AST | 5,140,527 | 456.6 | 11.3 | 45.7 | 51.7 |
| cola | colap 0.5.0 (rustemo 0.9.1) | AST + model | 5,140,527 | 491.3 | 10.5 | 49.1 | 55.6 |
| JSON | serde_json | Value tree | 3,520,517 | 8.8 | 398.8 | 0.88 | 1.0 |
| YAML | serde_yaml 0.9 | Value tree | 4,050,512 | 77.1 | 52.6 | 7.7 | 8.7 |
| TOML | toml | Table tree | 3,699,394 | 35.2 | 105.1 | 3.5 | 4.0 |

At 1,000 claims the per-claim costs are the same within 3% (cola AST
44.7 µs), so every reader is linear over this range.

What it says:

- The rustemo-generated parser reads cola at about 11 MB/s. Of the time a
  colap user pays, 93% is the generated lexer and parser (456.6 of
  491.3 ms).
- cola on rustemo takes about 5.9 times as long as YAML, 13 times as long
  as TOML and 52 times as long as JSON for the same data.
- The targets for a grammr-generated cola parser on this machine: under
  77 ms for YAML parity, under 35 ms for TOML parity, under 9 ms for JSON
  parity.

Against the earlier comparison (draft deck of 2026-11-18, quoted in
`docs/analysis/2026-12-03-rustemo-performance-baseline.md`): the order is
the same and the gaps here are wider (the deck had 4.2–5.1× YAML, 6.5–8×
TOML, 24–27× JSON). The setups differ in machine (WSL2 there), in the cola
text (markdown with fenced blocks of 100 claims there, one plain cola
document here), possibly in the types the serde parsers built (the deck
does not say), and in what was timed for cola (model included there). The
differences were not investigated.
