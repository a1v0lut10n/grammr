---
date: 2026-12-04
type: journal
components: []
aspects: []
design: docs/design/2026-12-04-two-stage-build-of-the-front-end.md
---

# The front end's parser is generated when grammr is built (GRM-0018)

- **When:** 2026-12-04 21:41:57

## Context

After GRM-0017 the parser of the grammar language was a checked-in
file that had to be made again, by hand, after any change to the
grammar, to what the generator emits or to the runtime. The project
owner asked whether a build script could make that seamless, and
chose the two-stage build of the three ways put forward; and asked
for a file extension of grammr's own in place of `.rustemo`.

## Details

Decided (design record, accepted): the build script is the generator
at stage 0, its own source files compiled as modules, reading with
the parser checked in; the crate is stage 1, reading with the parser
stage 0 generates into `OUT_DIR`. The parser checked in only has to
read the grammar of the language.

Built:

- `grammr-compiler/build.rs`: the six source files by `#[path]`,
  `src/lang/stage0.rs` as `crate::lang::parser`, and `generate` on
  `src/lang/grammr.grammr`.
- `src/lang/mod.rs` includes the parser from `OUT_DIR`.
- `src/lang/parser.rs` is now `stage0.rs`; the `bootstrap` example
  makes it again and is seldom needed.
- `tests/bootstrap.rs`: the generator makes the parser it was built
  with (stage 2 equals stage 1), in place of "the file checked in is
  current".
- The grammar of the language is `grammr.grammr`. Nothing in grammr
  looked at the extension; the usage of the `check` example and the
  documents now say `.grammr`. The bench grammars keep `.rustemo`,
  which rustemo, reading them for the baseline, requires.

Verified, each with the parser checked in left as it was:

- a line added to `grammr/src/lexer.rs`: builds, tests pass;
- a rule added to the grammar of the language: builds, tests pass;
- a syntax error put into that grammar: the build fails with
  `src/lang/grammr.grammr: 50:17: syntax error: ...`.

Build times here: about 3 s for the crate from clean, about 1 s after
touching one of its source files.

Not built: anything that reads a grammar by file name. The API takes
text, so there is nowhere yet for grammr to expect `.grammr`; a
command-line tool would be that place.

## Links

- `docs/design/2026-12-04-bootstrap-grammar-front-end-with-rustemo.md`
- PR #20 (GRM-0017, merge commit `f878d22`)
