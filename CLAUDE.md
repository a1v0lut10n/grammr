# grammr — project directives

Project-specific guidance for this repo. Universal conventions live in the
workspace-level `CLAUDE.md` (aivolution-meta `workspace/CLAUDE.md`, inherited
via the workspace-root symlink).

## What is grammr

An LR/GLR parser generator in Rust, based on rustemo (sibling checkout
`../rustemo`, upstream <https://github.com/igordejanovic/rustemo>). The goal
is **fast generated parsers**: the generator may be slow, the code it emits
may not. Named on the same wavelength as `claimr` (sibling checkout
`../claimr`): a grammar can end in a `constraints` section in claimr's
language, by which conflicts are decided (GRM-0023).

Grammar files have the extension `.grammr`: the command-line tool
finds them by it in a directory, and reads a file that is named
whatever its name. The language started as rustemo's and still reads
rustemo grammars (but for the word `constraints`, which opens
grammr's own section); the bench grammars keep `.rustemo` because
rustemo, which reads them too, insists on it.

Cargo workspace. **One crate, `grammr/`**, holds the generator, the
command-line tool, the runtime and the highlighter (GRM-0022). The
generator is the default feature `generator`; without it the crate
depends on nothing and is the highlighter and the runtime's source, so
`src/highlight.rs` and `src/runtime/` may use only `std`, and what
belongs to the generator in `lib.rs`, `build.rs` and `tests/` is
under `cfg(feature = "generator")`. A third configuration is the
feature `constraints`, off by default, which adds claimr to the
generator. Check all three:
`cargo clippy -p grammr --no-default-features --all-targets -- -D warnings`
and `cargo clippy -p grammr --features constraints --all-targets -- -D warnings`
(and `cargo test` likewise).

- `grammr/src/runtime/` — the runtime of generated parsers: the lexer loop
  (`lexer.rs`), the LR driver with its tree builder
  (`parser.rs`) and the GLR driver with its forest (`glr.rs`). **Generated parsers do not link it: they embed a
  copy of these files** (`grammr::runtime::SOURCES`), so the files use only
  `std` and refer to each other through `super`, never `crate`.
  Beside it, not embedded: `src/highlight.rs`, an error-tolerant
  line lexer of the grammar language for editors
  (`highlight::line_tokens`, with a `LineState` carried from line to
  line), as claimr and colap have for their languages; a change to
  the language's terminals is made there too
  (`grammr/tests/highlight.rs` holds it to the generator's
  reading). Markdown fences of grammar text are tagged `grammr`;
- `grammr/src/` — the generator. So far the grammar front end
  (`src/grammar.rs`: a grammar's text in rustemo's language in, a
  `Grammar` out, notation sugar resolved) and the lexer generator for a
  single mode (`src/lexer.rs`: terminals and layout patterns in, tables
  out, in memory or as Rust source) and the LR table builder
  (`src/table.rs`: LR(1) with Pager-style state merging, rustemo's
  conflict resolution, and a plain recognizer for checking tables).
  A grammar's last section, `constraints`, is claimr's language and
  is kept as text (`Grammar::constraints`); the table builder then
  compares priorities through `crate::constraints::Order`, which asks
  claimr what the section entails (`src/constraints.rs`, feature
  `constraints`). Without the feature the module is
  `src/constraints_off.rs`, which refuses such a grammar; the two
  files offer the same items, and `build.rs` always takes the second,
  so stage 0 needs no claimr and the language's own grammar may have
  no `constraints` section.
  From the table come the lexer modes per parser state
  (`src/modes.rs`), with the check that a token kept across a reduction
  is the one the new state's mode would find. `src/generate.rs` packs
  it all and emits a parser as one self-contained source file.
  `src/ast.rs` infers a typed AST from the grammar and emits its types
  and the actions that build them (module `ast` of a generated parser).
  `src/main.rs` is the command-line tool, the binary `grammr`
  (`grammr --help`); it takes its arguments apart itself, so that the
  generator depends on nothing generating does not need. It is run as
  a program by `tests/cli.rs`.
  A parser builds that AST, a concrete syntax tree, or the client's own
  actions. For a grammar with conflicts `generate_glr` emits a GLR
  parser: a right-nulled table (`Options::glr()`) run by the RNGLR
  driver in `src/runtime/glr.rs`, which only GLR parsers carry
  (`grammr::runtime::GLR_SOURCE`) and which returns a forest. That driver is an
  LR driver on plain vectors while it has one head and one action, and
  builds its stack graph only from an entry of several actions until
  the heads are one again. With actions (`glr::parse_with`, which a
  GLR parser's `ast::parse` uses) the one head calls them as it
  parses; its values become leaves of the forest where the graph takes
  over. A GLR parser's lexer modes do not choose between terminals by
  their order in the grammar (`Lexer::build_for`): terminals that
  match the same text are one token of a kind of its own, a *tie*,
  and the driver shifts it as each.
  The grammar text is parsed by **a parser grammr generates itself,
  in two stages** (`build.rs`): the build script is the generator's
  own source files (stage 0), reading `src/lang/grammr.grammr` with
  the parser checked in (`src/lang/stage0.rs`) and writing the parser
  the crate is built with to `OUT_DIR`. Changes to the grammar, the
  generator or the runtime need nothing done by hand. So the
  generator's source files must compile as modules of the build
  script too: they refer to each other through `crate::`, and a new
  one is added to `build.rs` as well as `lib.rs`. Never edit
  `stage0.rs` by hand; the `bootstrap` example makes it again, which
  is needed only when the grammar is to use notation it does not
  read. Nothing outside the reader in `src/grammar.rs` may use the
  parser's types. The language's comments nest, which the lexer skips by
  counting (`grammr::runtime::lexer::Nested`, `Grammar::layout`);
- `bench/` — the benchmark harness (`grammr-bench`): one generated ledger
  in cola, JSON, YAML and TOML, read by rustemo-generated parsers (colap
  for cola, rustemo's own JSON example grammar for JSON: the baseline) and
  by the standard parsers of each format. Recorded runs
  live in `docs/reference/benchmarks.md`.

The accepted designs are in `docs/design/`: the lexer and runtime
contract, the rustemo bootstrap of the front end (ended by GRM-0017:
the front end is self-hosted), and self-contained
generated parsers. For background start from
`docs/analysis/` (what is slow in rustemo and why; the research landscape)
and `docs/incubation/` (claimr constraints in the grammar notation:
what the `constraints` section started from, and what of it is open).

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
cargo run --release -p grammr-bench -- --grammr         # grammr's generated parsers
cargo run --release -p grammr-bench -- --tables         # what a parse reads of a parser's tables
cargo run -p grammr -- FILE.grammr...           # the command-line tool: FILE.rs beside each grammar
cargo run -p grammr -- --check FILE.grammr...   # what grammr makes of a grammar, generating nothing
cargo run -p grammr --example bootstrap        # make the checked-in parser again (seldom needed)
```

## Ticket prefix

- This repo's ticket prefix is `GRM` (see "Branch naming & ticket numbers" in
  the universal directives; `docs/NEXT-TICKET` holds the next free number).

## Documentation

The cross-repo documentation workflow (taxonomy, schemas, mutation patterns)
is owned by aivolution-meta (`docs/README.md` there); this repo's
`docs/README.md` carries repo-specific additions only. Journal entries go in
`docs/journal/yyyy-mm/`, and are drafted and confirmed before writing.
