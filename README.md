# grammr — a performance-focused LR/GLR parser generator

grammr generates LR and GLR parsers in Rust from an EBNF-style grammar. It
is based on [Rustemo](https://github.com/igordejanovic/rustemo) and keeps
its grammar notation as a starting point; what changes is the generated
code and the runtime underneath it, which are designed for parsing speed.

**Status: early.** grammr reads a grammar (in rustemo's grammar
language) and generates an LR parser for it as one self-contained Rust
source file, with no run-time dependency. The parser builds a typed
AST inferred from the grammar (text borrowed from the input), a concrete
syntax tree, or whatever the client's own actions build. For a grammar
an LR table has conflicts on, ambiguous or not, it generates a GLR
parser (RNGLR), which runs as an LR parser wherever the grammar leaves
it one way to go, building as it parses there, and returns the one
tree of the input or the forest of its trees. Text that several
terminals match alike is read as each of them. grammr reads grammars (`.grammr` files) with a parser it generates
itself, from the grammar of its language written in that language. The
repository also holds the analyses and the
[design](docs/design/2026-12-04-lexer-and-runtime-contract.md) the work
follows, and the benchmark harness that judges it; the baseline to beat
and the first lexer measurements are in
[docs/reference/benchmarks.md](docs/reference/benchmarks.md).

## Direction

- **Fast generated parsers.** The generator is allowed to be slow; the
  parsers it emits are not. See
  [where Rustemo-generated parsers spend their time](docs/analysis/2026-12-03-rustemo-performance-baseline.md)
  and the
  [research landscape](docs/analysis/2026-12-03-parser-performance-research-landscape.md)
  for LR/GLR optimisation and parallel parsing.
- **Constraints in the grammar.** An exploration of using
  [claimr](https://github.com/a1v0lut10n/claimr), a constraint logic
  programming language, to state disambiguation and performance properties
  of a grammar and have the generator prove them:
  [idea note](docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md).

## Project layout

```
grammr/            the runtime (lexer loop, LR driver), which generated parsers embed a copy of
grammr-compiler/   the generator (grammar front end, lexer modes, LR tables, parser emission)
bench/             benchmark harness: cola on rustemo against JSON, YAML, TOML
docs/              analyses, design records, journal (see docs/README.md)
```

## Development

```bash
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
```

## Acknowledgments

grammr is based on [Rustemo](https://github.com/igordejanovic/rustemo),
Copyright 2022 Igor Dejanović, licensed `Apache-2.0 OR MIT` and used here
under the Apache License 2.0.

## License

This project is licensed under the [Apache License 2.0](LICENSE).

Copyright 2026 Hans Van Wesenbeeck (hvw@aivolution.ch)

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this work by you, as defined in the Apache-2.0
license (Section 5), shall be licensed as above, without any additional
terms or conditions.
