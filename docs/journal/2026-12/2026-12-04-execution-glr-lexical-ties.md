---
date: 2026-12-04
type: journal
components: []
aspects: []
design: docs/design/2026-12-04-lexer-and-runtime-contract.md
---

# A GLR parser reads text that several terminals match as each (GRM-0016)

- **When:** 2026-12-04 20:47:01

## Context

The GLR record listed lexical ambiguity as not explored: a head got
the one token its mode selected. The lexer contract had said how it
was to come (decisions 1 and 7): a tie the lexer's rule cannot break
is a multi-token accept state for GLR. The project owner chose it as
the next step.

## Details

What was settled while building, within the contract:

- **Which ties.** For a GLR parser the rule ends before "grammar
  order": the highest priority, a string over a regex, the longest
  match still decide, as in rustemo's defaults for GLR. There is no
  switch.
- **How a tie reaches the parser.** As one token of a kind of its
  own, numbered after the end of input's and before layout's, with a
  table of each tie's terminals. The lexer loop and the LR driver are
  unchanged.

Built:

- `grammr-compiler/src/lexer.rs`: `Ties`; `build_with_kinds` takes
  it and gives tied terminals their set's kind.
- `grammr-compiler/src/modes.rs`: `Lexer::build_for(.., glr)` and
  `Lexer::ties`; an instability names a tie by its terminals.
- `grammr-compiler/src/generate.rs`: `TIES_START`, `TIES` in a GLR
  parser's tables.
- `grammr/src/glr.rs`: a head of the graph gathers its actions on
  every terminal of a tie (a reduction several ask for once) and
  shifts the text as each; the one head hands a tie to the graph.
- The `check` example lists a grammar's ties.

Verified:

- New tests: two and three terminals on the same text; a tie that
  what follows decides (one tree, built while parsing); ties that
  stay; priority, longest match and string over regex deciding.
- rustemo's three GLR tests of lexical disambiguation that run with
  its default settings, inlined and attributed: its counts.
- Every input also through `parse_with`, as since GRM-0015.
- The bench rows of the GLR parsers are within the spread of runs
  (cola forest 29.0 ms, AST 33.1; JSON 20.8, 22.9): asking of every
  token whether it is a tie costs nothing measurable.
- `check` over the grammars of the sibling checkouts: none of the 98
  that generate as GLR has a tie. What a tie costs was not measured.

Not built, and why it matters:

- **Readings of different lengths.** rustemo can switch off "most
  specific" and "longest match", so that each terminal's own match is
  tried; five of its eight GLR lexical tests need that. An example of
  what it is for, run on this branch: with `Int: /\d+/`,
  `Float: /\d+\.\d*/` and `Range: Int '..' Int`, the input `1..2`
  is an error at offset 2, because `Float` takes `1.`. It needs a
  scan that reports every terminal's match, on every token of a
  parser generated that way; left until a grammar needs it (this one
  is mended by `/\d+\.\d+/`).
- A kept lookahead that a reduction turns into a tie is lexed again by
  the lex-once check of GRM-0009, by construction; no grammar was found that
  shows it, so it has no test of its own.

## Links

- `docs/design/2026-12-04-lexer-and-runtime-contract.md` (decisions
  1 and 7; open question 5 on a string over a longer regex)
- `docs/design/2026-12-04-glr-parsers.md` (consequences: lexical
  ambiguity)
- `docs/reference/benchmarks.md`, section "Ties in a GLR parser's
  lexer"
- rustemo, `docs/src/lexers.md`, "Lexical disambiguation"
- PR #18 (GRM-0015, merge commit `12d34eb`)
