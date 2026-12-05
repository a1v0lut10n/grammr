---
date: 2026-12-05
type: journal
components: []
aspects: []
design: docs/design/2026-12-05-constraints-section.md
meta-impact:
  note: "grammr's grammar language has a third section, `constraints`: claimr's language to the end of the file, by which LR conflicts are decided (priorities as relations, `{ prio(Mul) > prio(Add) }`). It is behind the cargo feature `constraints`, off by default, which makes grammr's generator depend on claimr 0.9 as a library; without it a grammar with the section is refused. Nothing can be defined by the name `constraints` in a grammar any more. `grammr::highlight` has a new `TokenKind::Atom` and names the section's tokens (of interest to aicogito's colouring). Not released: the next release is 0.2.0."
---

# The `constraints` section, decided by claimr (GRM-0023)

- **When:** 2026-12-05 11:55:30

## Context

With grammr 0.1.0, colap 0.6.0 and claimr 0.9.0 released, the project
owner took up the idea the project is named for: claimr's constraints
in the grammar notation, pencilled at the project's start
(`docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`).
Three questions the note left open were put to the owner and decided:
disambiguation by entailment as the first use; claimr behind a cargo
feature that is off by default; a capitalised name that is a symbol
of the grammar is that symbol.

## Details

Decided: `docs/design/2026-12-05-constraints-section.md`.

Built:

- **The language**: `File` ends in an optional `ConstraintSection`,
  the keyword and one terminal that takes the rest of the file
  (`grammr/src/lang/grammr.grammr`). The reader's types changed with
  it, so the parser checked in (`stage0.rs`) was made again: the
  parser the build had just generated, which the `bootstrap` example
  then reproduced without a difference.
- **The reader** keeps the section as text with what precedes it
  blanked (`Grammar::constraints`), notes whether a priority is
  stated (`Production::priority_stated`), and names productions for
  the section (`Grammar::production_names`).
- **The table builder** compares priorities through `Precedence`: the
  grammar's numbers, or `constraints::Order`. A comparison may answer
  "not ordered"; what was not is kept in `Table::unordered` and ends
  the description of a conflict that stays.
- **`constraints.rs`** (feature `constraints`): parses the section
  with claimr, makes the grammar's symbols constants in the clauses,
  adds the grammar's facts, and answers comparisons by queries, each
  remembered. **`constraints_off.rs`** is the module without the
  feature and in the build script: the section refused.
- **The highlighter**: `constraints` a keyword, the rest named as
  claimr; `TokenKind::Atom` is new.
- CI runs clippy and the tests with the feature too. README,
  CHANGELOG, CLAUDE.md and `grammr --help` describe the section.

Found on the way:

- claimr reads `{ prio(Add) = prio(Sub) }` as equality of the two
  terms, which nothing satisfies. grammr rewrites `=` and `!=`
  between two priorities as arithmetic (`prio(Add) - prio(Sub) = 0`).
- The keyword cannot also be a name. The text after it can be
  anything, so `constraints: 'x';` is a section: nothing can be
  defined by that name any more. `terminals` has had the same place
  in the language since rustemo.
- A terminal that matches everything is found only where the parser
  expects it, with a lexer mode per state; it needed nothing new in
  the generator.

Verified:

- Tests: 84 by default, 93 with `constraints`, 8 with no features;
  clippy clean in each, and for the workspace. Among them: relations
  build the same table as the numbers they stand for, as constraints,
  with an equality, and as facts; an empty section over a grammar
  whose productions all state numbers builds the same table as none;
  each refusal with its text and its place.
- For grammars without the section the generator's output is
  unchanged: the parsers of colap's `cola.grammr`, claimr's
  `claimr.grammr`, the bench's `json.rustemo` and two small grammars
  (one of them GLR) are byte for byte those the released 0.1.0 tool
  makes.
- The README's example was run through the tool as it stands there:
  seven conflicts, each with its pair, and none once the relation the
  text suggests is added.
- No claim about speed is made. `grammr --check` on the language's
  own grammar with an empty section added takes 0.3 s, as without.

Not done, and listed in the design record: non-associativity, the
safe semantics for deep conflicts, terminals in the constraints,
relations by rule, queries as checks, performance contracts. The
incubation note stays where it is: one of its five uses is built.
No release: the next is 0.2.0, the generator's public types having
gained fields and variants.

## Links

- `docs/design/2026-12-05-constraints-section.md`
- `docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`
- `grammr/src/constraints.rs`, `grammr/tests/constraints.rs`
