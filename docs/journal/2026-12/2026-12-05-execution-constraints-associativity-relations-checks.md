---
date: 2026-12-05
type: journal
components: []
aspects: []
design: docs/design/2026-12-05-constraints-associativity-relations-checks.md
meta-impact:
  note: "grammr's `constraints` section gained `assoc(S, none)` (non-associativity: no action on a tie), associativity of terminals by the clauses, relations by rule (`above(P, Q)`, `level(P, Q)`), queries as checks the grammar has to pass, and the facts `rule/1`, `terminal/1`, `rhs/2`. `grammr::grammar::Associativity` has a new variant, `NonAssociative`. Not released."
---

# Constraints: neither-associativity, terminals, relations by rule, checks (GRM-0024)

- **When:** 2026-12-05 12:17:31

## Context

With the `constraints` section merged (GRM-0023, PR #29), the project
owner asked to address what its design record left undecided. Of the
six items, four are additions the table builder as it is can carry
and were taken together; deep conflicts and performance contracts
were left, each for a ticket of its own, with the reasons.

## Details

Decided: `docs/design/2026-12-05-constraints-associativity-relations-checks.md`.

Built:

- **`assoc(S, none)`**: `Associativity::NonAssociative`. On a tie the
  table builder removes the shift and does not add the reduction
  (`reduce` in `table.rs`). Two of `left`, `right`, `none` for one
  symbol is an error.
- **Terminals**: `Precedence::terminal_associativity` asks
  `Order::terminal_associativity` under the section; a terminal's
  braces are read as an `assoc` fact.
- **Relations by rule**: when the section is read, all solutions of
  `above(P, Q)` and `level(P, Q)` are asked of claimr and added as
  constraints, one per pair.
- **Checks**: the section's queries are kept apart from its clauses
  and asked once, with explanations; one without a solution refuses
  the grammar with up to twelve lines of claimr's failure tree.
- **Facts**: `rule/1`, `terminal/1`, `rhs/2`.

Chosen without asking, and said so to the owner: the names `above`
and `level`, and the word `none`.

Verified:

- Tests: 84 by default, 98 with `constraints`, 8 with no features;
  clippy clean in each and for the workspace. New among them:
  `Number Less Number Less Number` is refused by the table's
  recognizer with `assoc(Lt, none)` and accepted with `left`, and the
  entry on `<` is empty; terminals that associate by a clause build
  the table their braces build; relations by rule build the table of
  the same relations spelt out; checks that hold change nothing, and
  one that does not is refused at its line.
- For grammars without the section the output is unchanged: the
  parsers of cola, claimr and JSON are byte for byte those of the
  released 0.1.0 tool.
- A failing check as the tool shows it:

  ```text
  check.grammr:6:1: error: in the constraints: the check does not hold: ?- binary('Expr#3').
      binary('Expr#3')  rule 5:1  binary(P) :- rhs(P, <'Expr', _, 'Expr'>).
        rhs('Expr#3', <'Expr', _1, 'Expr'>)  failed: no clause (the candidate does not unify)
  ```

Not done: deep conflicts, performance contracts, facts about the
table. No release.

## Links

- `docs/design/2026-12-05-constraints-associativity-relations-checks.md`
- `docs/design/2026-12-05-constraints-section.md`
- `grammr/src/constraints.rs`, `grammr/src/table.rs`, `grammr/tests/constraints.rs`
