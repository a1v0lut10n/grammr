# grammr — project directives

Project-specific guidance for this repo. Universal conventions live in the
workspace-level `CLAUDE.md` (aivolution-meta `workspace/CLAUDE.md`, inherited
via the workspace-root symlink).

## What is grammr

An LR/GLR parser generator in Rust, based on rustemo (sibling checkout
`../rustemo`, upstream <https://github.com/igordejanovic/rustemo>). The goal
is **fast generated parsers**: the generator may be slow, the code it emits
may not. Named on the same wavelength as `claimr` (sibling checkout
`../claimr`), whose constraint solving is being explored as part of the
grammar notation.

Cargo workspace:

- `grammr/` — the runtime crate generated parsers link against. So far
  the lexer loop (`src/lexer.rs`), which runs the tables of a lexer mode;
- `grammr-compiler/` — the generator. So far the lexer generator for a
  single mode (`src/lexer.rs`): terminals and layout patterns in, tables
  out, in memory or as Rust source. There is no grammar front end and no
  parser generator yet;
- `bench/` — the benchmark harness (`grammr-bench`): one generated ledger
  in cola, JSON, YAML and TOML, read by rustemo-generated parsers (colap
  for cola, rustemo's own JSON example grammar for JSON: the baseline) and
  by the standard parsers of each format. Recorded runs
  live in `docs/reference/benchmarks.md`.

The accepted design for the lexer and runtime is
`docs/design/2026-12-04-lexer-and-runtime-contract.md`. For background start from
`docs/analysis/` (what is slow in rustemo and why; the research landscape)
and `docs/incubation/` (claimr constraints in the grammar notation).

## Ground rules

- **Performance claims need a measurement.** No optimisation lands on the
  strength of an argument alone; the benchmark harness and its rustemo
  baseline come first.
- **Derived code is attributed.** A file adapted from rustemo says so at the
  top (after the SPDX line), and `NOTICE` carries rustemo's copyright.
  grammr is Apache-2.0; rustemo is `Apache-2.0 OR MIT`.
- Every source file starts with `// SPDX-License-Identifier: Apache-2.0`.

## Build & development commands

```bash
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
cargo run --release -p grammr-bench       # the benchmark table (see bench/README.md)
cargo run --release -p grammr-bench -- --cola-factors   # cola's cost factors on rustemo
cargo run --release -p grammr-bench -- --lexers         # grammr's generated lexers, tokens only
```

## Ticket prefix

- This repo's ticket prefix is `GRM` (see "Branch naming & ticket numbers" in
  the universal directives; `docs/NEXT-TICKET` holds the next free number).

## Documentation

The cross-repo documentation workflow (taxonomy, schemas, mutation patterns)
is owned by aivolution-meta (`docs/README.md` there); this repo's
`docs/README.md` carries repo-specific additions only. Journal entries go in
`docs/journal/yyyy-mm/`, and are drafted and confirmed before writing.
