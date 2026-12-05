---
date: 2026-12-05
type: design
status: accepted
components: []
aspects: []
tags: [constraints, claimr, partial-order, disambiguation, GRM-0025]
---

# Constraints: productions that are apart

## Context

Under a `constraints` section priorities are relations
(`2026-12-05-constraints-section.md`), so the order of a grammar's
productions can be partial: what the constraints do not order is not
ordered. But so far a pair that is not ordered and meets in a
conflict is a question the author has not answered, and the grammar
is refused until it is. There was no way to answer "neither".

That answer is wanted. In C, `x & mask == 0` compares `mask` with 0
and masks `x` with the result, by a table of fifteen levels few
remember. Languages since have declined to order such pairs and ask
for the parentheses. With priorities as numbers a grammar cannot say
that: every two operators are ordered, and the only choice is which
reading to make legal.

Writing the README's worked example (GRM-0024) the gap showed: a
partial order was the natural third thing to demonstrate, and the
section could not express it. The project owner asked for it.

## Decision

A third predicate of the author's, beside `above` and `level`
(`2026-12-05-constraints-associativity-relations-checks.md`): every
solution of **`apart(P, Q)`** is a pair of productions that is not
ordered on purpose.

```text
{ prio(Add) > prio(And), prio(Add) > prio(Eq) }.
assoc(Add, left). assoc(And, left). assoc(Eq, none).
apart(And, Eq).
```

Where a reduction by one meets a shift in the other and the
constraints do not order the two, the table builder takes neither:
the entry is left without the shift and without the reduction, as
with `assoc(S, none)`. `1 & 2 == 3` is a syntax error at `==`, and
`(1 & 2) == 3` and `1 & (2 == 3)` are what can be written.

- **It is symmetric.** `apart(And, Eq)` and `apart(Eq, And)` say the
  same; grammr keeps each pair both ways.
- **It is no constraint.** It adds nothing to what entailment is
  asked of. It is what the builder is told where the constraints
  order nothing, and is looked at only then.
- **A shift in several productions**: the reduction is still below
  the shift if it is below one of them. Otherwise, apart from one of
  them, neither is taken.
- **By rule** it covers families:
  `apart(P, Q) :- bitwise(P), comparison(Q).`
- **Refused**: a pair that is apart and that the constraints order,
  when the two meet; a production apart from itself, with the hint
  that `assoc(P, none)` says that; a solution that is not a pair of
  productions.

A pair that is not ordered and not said to be apart is still a
conflict that refuses the grammar. Leaving a pair out stays a
question; `apart` is an answer.

## Alternatives

**Not ordered means apart**, with no predicate: every pair the
constraints do not order would be a syntax error where it meets.
That turns the section's first purpose round. A forgotten relation
would again be decided in silence, by making sentences illegal
instead of by a default number, and the author would learn of it
from users.

**A constraint**, such as `{ prio(And) != prio(Eq) }` or a new
relation in claimr. "Not equal" is not "not ordered": of two numbers
that differ one is the greater. Incomparability is not something a
linear order of numbers can hold, so it is said beside the
constraints, not in them.

**`level` and `assoc(…, none)` together**: the two on one level, and
neither associating. Associativity is of one production, not of a
pair: `And` would then not follow itself either, and `a & b & c`
would be an error.

**Other names** (`unordered`, `parens`, `incomparable`). `apart`
reads as what is said of two productions and goes with `above` and
`level`. It is the project owner's to change before a release.

## Consequences

- A grammar can state a partial order of its operators and have the
  parser enforce it: something yacc's precedence declarations and
  rustemo's numbers cannot say.
- It is the second resolution, after `assoc(S, none)`, that makes a
  sentence of the grammar no sentence of the parser. It happens only
  where the author says so, pair by pair.
- **It reaches as far as the table's conflicts do.** `apart` acts
  where the two productions meet in one entry of the table: a mask
  directly beside a comparison, as in `1 & 2 == 3`, and equally
  `1 & 2 + 3 == 4`, where the sum is reduced first. A pair that
  never meets in a conflict is not kept apart by it.
- **Between two reductions it does nothing.** Two productions that
  are apart and meet in a reduce/reduce conflict are a conflict as
  before.
- For a grammar without the section, and for one that says nothing
  is apart, nothing changes.

## Links

- `docs/design/2026-12-05-constraints-section.md`
- `docs/design/2026-12-05-constraints-associativity-relations-checks.md`:
  `above`, `level` and `assoc(S, none)`, which this is built beside.
- `grammr/src/table.rs` (`reduce`, `Precedence::apart`),
  `grammr/src/constraints.rs` (`Order::apart`),
  `grammr/tests/constraints.rs`.
- README, "An order that is partial on purpose".
