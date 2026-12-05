---
date: 2026-12-05
type: journal
components: []
aspects: []
design: docs/design/2026-12-05-constraints-apart.md
meta-impact:
  note: "grammr's `constraints` section gained `apart(P, Q)`: two productions that are not ordered on purpose, with no action in the table where they meet, so they do not mix without parentheses. Not released."
---

# Constraints: productions that are apart (GRM-0025)

- **When:** 2026-12-05 12:44:58

## Context

The project owner asked for an example in the README where the
constraints show their value. Writing it ("the operator nobody
ordered", in PR #30) the natural third point was a partial order
enforced by the parser, mixing `&` and `==` needing parentheses, and
the section could not say it: a pair not ordered was a conflict that
refused the grammar. That was reported, and the owner asked for it.

## Details

Decided: `docs/design/2026-12-05-constraints-apart.md`.

Built:

- `apart(P, Q)` is solved when the section is read, as `above` and
  `level` are; its pairs are kept both ways (`Order::apart`) and add
  no constraint.
- The table builder (`reduce`) asks it where the constraints do not
  order a reduction and a production being shifted: apart, and not
  below another production being shifted, the entry loses the shift
  and does not get the reduction.
- Refused: apart and ordered, apart from itself, apart of what is no
  production.
- README: "An order that is partial on purpose", on C's
  `x & mask == 0`. CHANGELOG entry.

Verified:

- Tests: 84 by default, 100 with `constraints`, 8 with no features;
  clippy clean in each and for the workspace. The new test builds the
  same table for `apart(And, Eq)`, `apart(Eq, And)` and a rule that
  yields the pair, and holds the recognizer to which sequences of
  terminals are sentences.
- The README's outputs are those of a parser generated from the
  grammar shown:

  ```text
  1 & 2 == 3       =>   syntax error at `==`
  1 == 2 & 3       =>   syntax error at `&`
  (1 & 2) == 3     =>   ((1 & 2) == 3)
  1 & (2 == 3)     =>   (1 & (2 == 3))
  1 + 2 == 3 + 4   =>   ((1 + 2) == (3 + 4))
  1 + 2 & 3 + 4    =>   ((1 + 2) & (3 + 4))
  1 & 2 & 3        =>   ((1 & 2) & 3)
  ```

- For grammars without the section the output is unchanged: the
  parsers of cola and claimr are byte for byte those of the released
  0.1.0 tool.

The work was done on a branch from PR #30's and moved, uncommitted,
onto `main` once that was merged. No release.

## Links

- `docs/design/2026-12-05-constraints-apart.md`
- `docs/journal/2026-12/2026-12-05-execution-constraints-associativity-relations-checks.md`
- `grammr/src/table.rs`, `grammr/src/constraints.rs`, `grammr/tests/constraints.rs`
