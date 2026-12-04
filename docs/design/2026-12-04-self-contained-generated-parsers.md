---
date: 2026-12-04
type: design
status: accepted
components: []
aspects: []
tags: [runtime, generated-code, dependencies, GRM-0010]
---

# Generated parsers are self-contained

## Context

The lexer and runtime contract
(`docs/design/2026-12-04-lexer-and-runtime-contract.md`, decision 5) has
the driver in a runtime crate that generated parsers link against, as
rustemo does. That makes every client of a generated parser depend on
that crate at run time, and at exactly the version the parser was
generated for: tables and driver are two halves of one thing. The
benchmark harness shows the cost in miniature: it pins `rustemo =
"=0.9.1"` next to `rustemo-compiler = "=0.9.1"`.

The runtime is small: the lexer loop is about fifty lines, and the LR
driver is of the same order.

## Decision

This amends the packaging in decision 5 of the lexer and runtime
contract; everything else in that record stands.

1. **A generated parser carries its runtime.** The generator writes the
   lexer loop and the driver into the generated file, as a private
   module next to the tables. The generated file uses nothing outside
   `core`, `alloc` and `std`. A client application has no run-time
   dependency on grammr.

2. **One source.** The runtime remains ordinary Rust in the `grammr`
   crate, where it is tested and benchmarked. The crate exports the text
   of its own source files, and the generator embeds that text. The
   runtime's files therefore refer to nothing outside themselves and
   each other.

3. **The driver is not generic over a grammar type.** It is compiled
   together with one grammar's tables, which serves the purpose the
   zero-sized grammar type had: the tables are statics the compiler sees
   through. It is generic over the semantic actions only.

## Alternatives considered

- **Link the runtime crate** (the earlier decision). Shared types across
  parsers and fixes by `cargo update`, at the price of a dependency and
  of version coupling on every client. Kept as a possible generator
  option for later; not the default.
- **A separate copy of the runtime kept in the generator.** Two sources
  for the same code, one of them untested.

## Consequences

- No version skew: a parser cannot be paired with the wrong runtime.
- With the generated file checked in, a client needs no grammr
  dependency at all; generated in a build script, a build-time
  dependency on `grammr-compiler` only. Self-hosting (the bootstrap
  record) gets the first for grammr's own front end.
- Each generated parser has its own token, span and error types.
  Nothing can be written once for "any grammr parser" without an
  option to generate against the shared crate.
- A program with several generated parsers holds one copy of the driver
  per parser. Expected to be small beside the tables; not measured.
- A runtime fix reaches clients by regenerating.
- The runtime's source is constrained: no dependencies, no paths out of
  its own modules, and it must compile as a nested module as well as a
  crate.
- The `grammr` crate must ship its sources as text, so publishing it
  needs those files in the package (they are its own `src/`).

## Links

- `docs/design/2026-12-04-lexer-and-runtime-contract.md` (decision 5)
- `docs/design/2026-12-04-bootstrap-grammar-front-end-with-rustemo.md`
