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

- `grammr/` — the runtime crate generated parsers link against;
- `grammr-compiler/` — the generator.

Both are stubs: the project is at the analysis stage. Start from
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
```

## Ticket prefix

- This repo's ticket prefix is `GRM` (see "Branch naming & ticket numbers" in
  the universal directives; `docs/NEXT-TICKET` holds the next free number).

## Documentation

The cross-repo documentation workflow (taxonomy, schemas, mutation patterns)
is owned by aivolution-meta (`docs/README.md` there); this repo's
`docs/README.md` carries repo-specific additions only. Journal entries go in
`docs/journal/yyyy-mm/`, and are drafted and confirmed before writing.
