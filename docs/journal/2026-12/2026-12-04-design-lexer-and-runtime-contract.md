---
date: 2026-12-04
type: journal
components: []
aspects: []
design:
  - docs/design/2026-12-04-lexer-and-runtime-contract.md
---

# Lexer and runtime contract accepted

- **When:** 2026-12-04 14:50:07 local

## Context

The baseline measurements put rustemo's cost in its runtime contract:
17.5 times serde_json on identical JSON, 42% of colap's parse time in the
nested layout parser, 9% in source spans. grammr needed its own contract
between generated code and the runtime crate before any parser code.

## Details

Accepted: `docs/design/2026-12-04-lexer-and-runtime-contract.md`.

- One deterministic automaton per lexer mode, built at generation time
  as the product of one leftmost-first automaton per terminal. Lexing
  stays context-aware; the runtime has no regex engine.
- Layout is recognised by the lexer as a skip and must be regular.
- A token is recognised once; the generator checks statically where a
  reduction could change the lookahead's tokenisation and emits a re-lex
  only there.
- Byte-offset spans on every stack entry, always; line and column on
  demand.
- No allocation or dynamic dispatch per parser step.
- Borrowed token text; safe code first.

Acceptance targets at 10,000 claims with spans on: JSON at most 26 ms
(baseline 149.4 ms), cola at most 74 ms (baseline 431.1 ms), indented
cola within 5% of compact.

Alternatives rejected: patching rustemo's runtime, a context-free lexer,
scannerless parsing, a regex engine at parse time, keeping the nested
layout parser, tracking line and column during the parse.

What made it acceptable: the spike of the same day (GRM-0005) showed the
product automaton agrees with rustemo's lexer at about 24 million
positions over four grammars, lazy quantifiers included, with no state
blow-up, and lexes the cola ledger in 14 ms.

Accepted with these still open: how often the lex-once check fails on
real grammars; number of modes and table size for large grammars; AST
allocation; whether a string terminal should keep beating a longer regex
match; trailing context for grammars that use lookaround today.

## Links

- `docs/design/2026-12-04-lexer-and-runtime-contract.md`
- `docs/analysis/2026-12-04-lexer-mode-automaton-spike.md`
- `docs/reference/benchmarks.md`
- PRs #5 (GRM-0004) and #6 (GRM-0005)
