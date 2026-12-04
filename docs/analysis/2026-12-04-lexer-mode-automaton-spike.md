---
date: 2026-12-04
type: analysis
status: final
related:
  - docs/design/2026-12-04-lexer-and-runtime-contract.md
  - docs/reference/benchmarks.md
tags: [lexer, spike, GRM-0005]
---

# Spike: one automaton per lexer mode, lazy quantifiers included

**Question.** The proposed lexer design
(`docs/design/2026-12-04-lexer-and-runtime-contract.md`, open question 1)
replaces rustemo's one-regex-at-a-time lexer with one deterministic
automaton per lexer mode. rustemo's terminals have the regex crate's
leftmost-first meaning *within* a pattern, which is what makes a lazy
quantifier such as colap's `"""(?s:.*?)"""` stop at the first closing
delimiter, and a selection rule *across* patterns. Can one automaton
reproduce both?

**Short answer.** Yes. The product of one leftmost-first automaton per
terminal chose the same terminal and the same length as a faithful
reimplementation of rustemo's lexer at every one of about 24 million
compared positions over four grammars, including 6,604 positions won by
the lazy block-string pattern. A control built without leftmost-first
semantics was caught 2,034 times on the same inputs, so the comparison
can see the difference. Lexing the benchmark's cola ledger with the
product automaton took 14 ms against 119 ms for one regex at a time.
Open question 1 is closed; two smaller things turned up and are listed
at the end.

**Code.** `spikes/lexer-modes/` (a standalone crate, outside the
workspace). Run from that directory:
`cargo run --release -- GRAMMAR.rustemo [TEXT...] [--ledger cola|json] [--control]`.

## Method

- **Terminals** are read from a grammar's `terminals` section.
- **Reference.** What rustemo's lexer does at one position, reimplemented
  from its source (`sort_terminals` in the table builder; `TokenIterator`
  and the longest-match step in the LR driver): try the terminals in
  rustemo's order with the regex crate, collect matches until one with
  the `finish` flag matched, take the longest, the earliest on a tie.
- **Candidate.** One anchored, minimised, leftmost-first DFA per terminal
  (built with `regex-automata`), and their product: a product state is
  the tuple of the terminals' states. Stepping it runs all terminals at
  once. A terminal's answer is its last match before its automaton dies,
  which is how a leftmost-first DFA reports a match.
- **Selection in the candidate.** Each terminal has a rank, (priority,
  is-a-string-terminal). The winner is the terminal of the highest rank
  that matched at all, at its last match; within a rank the longest; on
  a tie rustemo's order. The lexer loop keeps one "best so far" and
  updates it at accepting states.
- **Comparison** at every character position of: real files of the
  language, 200,000 random strings over the characters the patterns use,
  200,000 over a handful of delimiter characters (dense in quoted and
  block constructs, closed and unclosed), and 200,000 made of the
  grammar's string terminals run together with identifier fragments
  (`trueish`, `plural_x`).
- **Mode.** All of a grammar's terminals in one mode. A real mode is a
  subset of this, built the same way, so this is the largest automaton a
  grammar can need.

## Results

| Grammar | Terminals (strings + regexes) | Product states | Byte classes | Table, `u16` | Mismatches |
|---|---|---|---|---|---|
| cola (colap 0.5.0) | 8 + 7 | 116 | 52 | 12 kB | 0 |
| claimr 0.8.0 | 22 + 8 | 113 | 52 | 12 kB | 0 |
| JSON (rustemo's example) | 9 + 2 | 160 | 92 | 29 kB | 0 |
| rustemo's own grammar | 33 + 10 | 961 | 119 | 229 kB | 0 |

Positions compared per grammar: 5.4 to 6.2 million random ones, plus real
files (cola: 41 files and the first 300 kB of the benchmark ledger,
313,878 positions; claimr: 19 example programs; JSON: rustemo's five
examples and the ledger; rustemo: 60 grammar files).

- **The lazy pattern.** cola's `BlockString` is the only terminal with a
  lazy quantifier in these grammars. It won at 6,604 positions of the
  delimiter-heavy texts; the product agreed on all of them.
- **The control.** Building the same automata with `MatchKind::All` (no
  leftmost-first preference) produced 2,034 mismatches on the
  delimiter-heavy texts for cola, all on block strings running past
  their first closing delimiter.
- **Strings against regexes.** A string terminal won at 300,000 to
  620,000 positions of the keyword-adjacent texts per grammar, with no
  mismatch.
- **Size.** Product states stayed close to the sum of the parts; there
  was no blow-up. rustemo's own grammar is the largest at 229 kB for all
  43 terminals in one mode, mostly from Unicode classes; its real modes
  are subsets.
- **Build time.** 3 to 38 ms per grammar.

Speed, lexing only, the whole 10,000-claim ledger from start to end with
all terminals in one mode, best of five on the benchmark machine:

| Ledger | Tokens (layout included) | One regex at a time | Product automaton |
|---|---|---|---|
| cola, 5.1 MB | 1,100,009 | 119 ms, 43 MB/s, 108 ns/token | 14 ms, 364 MB/s, 13 ns/token |
| JSON, 3.5 MB | 760,005 | 65 ms, 54 MB/s, 85 ns/token | 10 ms, 363 MB/s, 13 ns/token |

The one-regex-at-a-time figure is not rustemo's lexer: it has none of
rustemo's per-call allocations and it lexes each token once. It is the
cost of the approach alone. The product figure is a plain safe loop over
a 256-column table, with no byte classes and no tuning.

## What it implies

1. **Open question 1 of the design record is answered.** One automaton
   per mode reproduces rustemo's token selection, lazy quantifiers
   included, provided the per-terminal automata are built leftmost-first
   and combined as a product. No pattern has to be rejected or rewritten
   for being lazy.
2. **The lexer fits the budget.** The design's target for the cola
   ledger is 74 ms for the whole parse; lexing it takes 14 ms here
   before any tuning.
3. **The design record misstated rustemo's rule.** It said "priority,
   then longest match, then most specific". In rustemo a matching string
   terminal ends the search before any regex is tried, so a string
   terminal beats a longer regex match of the same priority: `trueish`
   lexes as `true` followed by `ish` wherever both `true` and an
   identifier are expected. The spike reproduces that rule. Whether
   grammr keeps it is a decision; the record now states the rule as it
   is and leaves the choice open.
4. **Lookaround is used in the wild.** rustemo's C example grammar does
   not build: it uses `\b`, which a DFA supports only in its ASCII form,
   and lookbehind and lookahead (`(?<=[\w\.])(?![\w\.])`), which need
   rustemo's `fancy_regex` option and are not regular. The design record
   already excludes these; the C grammar is the concrete case that a
   port would have to rewrite. A one-character trailing context, which
   is what those lookaheads express, is within reach of an automaton
   lexer and worth considering later.

## Not covered

- **Priorities.** All four grammars use the default priority for every
  terminal, so the rank mechanism was exercised only on its
  string-against-regex half. rustemo also has a quirk at priority
  boundaries (the `finish` flag is set on the last terminal of a
  priority class only) that the reference reproduces and no input here
  reached.
- **Real modes.** Per-state modes were not computed; that needs the LR
  automaton. Nor was the stability check of the design's decision 3.
- **Start-of-token context.** A `\b` at the start of a pattern depends on
  the previous byte; the spike ignores that. None of the patterns that
  built have one.
- **Generated output.** The spike interprets its table. Emitting static
  tables, byte classes and the layout skip is implementation work.
