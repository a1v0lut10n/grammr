---
date: 2026-12-04
type: design
status: accepted
components: []
aspects: []
tags: [bootstrap, build, front-end, GRM-0018]
---

# The front end's parser is generated at build time, in two stages

## Context

Since GRM-0017 the generator reads grammars with a parser it generated
itself, checked in (the bootstrap record, decision 2: "that generated
parser is checked in ... so that building grammr does not need
grammr"). A test held the file to what the generator makes.

That made the checked-in file part of nearly every change. It holds a
copy of the runtime and all the tables, so a change to the grammar of
the language, to what the generator emits, or to the runtime's lexer
loop or driver meant running the `bootstrap` example and committing
484 KB again, or the test failed. The project owner asked for this to
be as seamless as it can be made, with a build script if that helps.

The obstacle: a build script cannot call the generator, which is the
crate being built.

## Decision

1. **The build script is the generator, at stage 0.** `build.rs`
   compiles the generator's own source files as its modules
   (`#[path]`), with the parser checked in standing where they look
   for the parser of the language (`crate::lang::parser`). It
   generates the parser from `src/lang/grammr.grammr` into `OUT_DIR`.
2. **The crate is stage 1**: the same source files, reading grammars
   with the parser stage 0 made.
3. **The parser checked in (`src/lang/stage0.rs`) only has to read
   the grammar of the language.** It need not be what the generator
   makes today. It is made again, by the `bootstrap` example, when
   that grammar is to use notation it does not read: the grammar is
   then kept readable by both for one step.
4. **The stages are held together by a test**: the generator, built
   with stage 1's parser, makes that same parser again (stage 2 equals
   stage 1). If the parser checked in read the grammar differently
   from the one generated, this is where it shows.
5. This amends decision 2 of the bootstrap record in one point: what
   is checked in is a parser that can read the language, not the
   current one. Its purpose stands: building grammr needs no grammr
   installed, and no other parser generator.

Grammar files get the extension `.grammr` with this change
(`grammr.grammr`). Nothing in grammr looks at the extension. The bench
grammars keep `.rustemo`: rustemo reads them too, for the baseline,
and it does.

## Alternatives considered

- **Leave the runtime out of this one parser** (link the runtime
  crate, do not embed it). Runtime changes would then need nothing,
  and the file would be smaller; changes to the grammar and to what
  the generator emits would still need the step by hand. It also adds
  a second way of emitting a parser for one user.
- **Make the step by hand lighter**: have the test rewrite the file
  when asked. Still a step, and still the file in every such commit.
- **A released grammr as the build dependency** (each version built
  with the one before, from a registry). The same idea as this
  decision with the stage 0 somewhere else; it needs releases, which
  grammr does not have yet.

## Consequences

- No step by hand after a change to the grammar of the language, the
  generator or the runtime. Tried: each of the three builds and passes
  its tests with the parser checked in left as it was.
- **The generator's source files are compiled twice**, and
  `regex-automata`, `regex-syntax` and the runtime crate are build
  dependencies as well. A clean build of the crate takes about 3 s
  here; after touching one source file, about 1 s.
- **The source files must compile as modules of the build script.**
  They refer to each other through `crate::`, and a new one is named
  in `build.rs` as well as in `lib.rs`; left out of the first, the
  build script does not compile.
- **A fault in the generator can stop the crate from building**, where
  before it failed a test: stage 0 has to generate a parser, and stage
  1 has to compile with it. The error is the generator's own
  (`src/lang/grammr.grammr: 50:17: syntax error: ...`).
- The parser checked in drifts from what the generator makes. That is
  intended; nobody should read it as the current output.

## Links

- `docs/design/2026-12-04-bootstrap-grammar-front-end-with-rustemo.md`
  (decision 2)
- `docs/design/2026-12-04-self-contained-generated-parsers.md`
- `grammr-compiler/build.rs`, `grammr-compiler/src/lang/mod.rs`
