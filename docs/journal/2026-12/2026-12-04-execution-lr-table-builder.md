---
date: 2026-12-04
type: journal
components: []
aspects: []
---

# The LR table builder (GRM-0008)

- **When:** 2026-12-04 16:35:19

## Context

With the grammar front end in place, the table builder was the next
dependency: per-state lexer modes, the lex-once check and the runtime
driver all need the LR automaton.

## Details

Built:

- `grammr-compiler/src/table.rs`: LR(1) with states of the same core
  merged where they are weakly compatible; `Merge::Lalr` and
  `Merge::Canonical` as options.
- Conflict resolution ported from rustemo and attributed: priority, then
  associativity, then the prefer-shift options (rustemo's LR defaults).
  Unresolved conflicts are reported with the state's items.
- `Table::recognize`, a plain LR recognizer for checking tables. Not the
  runtime, not measured.

Decided along the way:

- The merge test is the per-terminal variant (Menhir, rustemo; Denny and
  Malloy 2010, definition 2.29). Pager's test as he stated it was tried
  first and added a reduce/reduce conflict to the grammar of the IELR
  paper's figure 4 (rustemo's `denny.rustemo`): 2 conflicts where
  canonical LR(1) has 1.
- The test covers every pair of items, where rustemo tests completed
  items only. No grammar in the sweep got more states for it.
- A terminal's associativity means what a production's does
  (`left`/`reduce` reduces, `right`/`shift` shifts). rustemo 0.9.1 has
  it the other way round for terminals, against its own documentation
  example (`Else: 'else' {shift}`). Decided by the project owner: fix,
  not port.
- Per-state lexer modes stay the plan even though the ledgers parse
  with one mode. Decided by the project owner.

Verified:

- State counts equal rustemo's generated parsers: JSON 26; cola without
  its `Layout` rule 46 (rustemo's 51 with it includes 5 layout states,
  which grammr leaves to the lexer); the grammar language 126 against
  rustemo's 145 with layout.
- Of the 112 `.rustemo` files in the sibling checkouts, 106 get a table
  and 83 have no conflicts; the rest are GLR grammars, deliberately
  ambiguous ones, or built by rustemo with `prefer_shifts`.
- End to end: the generated lexers' tokens for the cola and JSON ledgers
  are accepted by the tables.

Not in this slice: emitting the tables, the runtime driver, GLR tables,
per-state lexer modes.

## Links

- PR #11 (merge commit `1ddf16b`)
- `docs/design/2026-12-04-lexer-and-runtime-contract.md` (decision 1:
  modes)
