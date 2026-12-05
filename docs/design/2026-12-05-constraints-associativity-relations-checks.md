---
date: 2026-12-05
type: design
status: accepted
components: []
aspects: []
tags: [constraints, claimr, associativity, checks, GRM-0024]
---

# Constraints: neither-associativity, terminals, relations by rule, checks

## Context

The `constraints` section (`2026-12-05-constraints-section.md`,
GRM-0023) decides conflicts by what claimr says the section entails
about the priorities of productions. Its record listed what it left
undecided. Four of those are additions to the section that the table
builder as it is can carry, and are decided here:

- a production with no associativity keeps its conflict with itself,
  so `a < b < c` cannot be made a syntax error;
- a terminal's associativity is its braces' alone, though the
  builder asks it before the production's;
- only constraints outside rules are what entailment is asked of, and
  they name productions one by one: "every production of `Product`
  is above every one of `Sum`" takes as many constraints as there are
  pairs;
- a query in the section is refused, having no meaning.

The other two, the safe semantics for deep conflicts and performance
contracts, change how tables are built or what is generated, and are
not additions of this kind (below).

## Decision

### `assoc(S, none)`

Associativity has a third answer, neither
(`Associativity::NonAssociative`). Where a reduction and a shift tie
in priority and the terminal or the production associates neither
way, both go: the entry of the table is left without the shift and
without the reduction, and the terminal is a syntax error in that
state. With `assoc(Lt, none)`, `1 < 2 < 3` stops at the second `<`.

It is said in the constraints only. The braces of the grammar
language keep rustemo's words, `left` and `right` and their
synonyms.

Of `left`, `right` and `none` at most one may follow from the clauses
for a symbol; two is an error that names both.

### Terminals associate by the clauses

Under the section a terminal's associativity is asked as a
production's is: which of `assoc(T, left)`, `assoc(T, right)`,
`assoc(T, none)` follows. What its braces state is read as such a
fact. The builder's order is unchanged: the terminal's answer first,
then the production's.

A production and a terminal of the same name are the same constant
in claimr, and so have one answer between them. Kinds and terminals
are rarely called alike (`Add`, `Plus`), and telling them apart would
take a second predicate for no other gain.

A terminal's priority stays out of the constraints. It orders
terminals in the lexer, which needs a total order of numbers, not
entailment.

### Relations by rule

Two predicates of the author's say of many productions what a
constraint says of two:

- every solution of `above(P, Q)` is `prio(P) > prio(Q)`;
- every solution of `level(P, Q)` is `prio(P) = prio(Q)`.

```text
above(P, Q) :- production(P, Product), production(Q, Sum).
level(P, Q) :- production(P, R), production(Q, R).
```

When the section is read, grammr asks claimr for all solutions of
each and adds one constraint per pair to those entailment is asked
of. A solution that binds `P` or `Q` to anything but a production is
an error, and so is one that leaves either unbound. The constraints
that result have to be satisfiable together with the rest, as
before.

### A query is a check

A `?-` in the section has to have a solution. If it has none the
grammar is refused at the query, with the first lines of claimr's
failure tree: what it tried and where each attempt stopped.

```text
binary(P) :- rhs(P, <Expr, _, Expr>).
?- binary(Add), binary(Mul).
?- \+ rhs(_, <>).           % no production is empty
?- { prio(Mul) > prio(Add) }.
```

Checks are asked once, when the section is read, after the relations
by rule are added: a check may ask what the constraints entail. They
are held to the grammar's names as every clause is: a variable
occurs twice.

### More facts

For clauses and checks to have something to be about: `rule(N)` for
each rule of the grammar, `terminal(T)` for each terminal, and
`rhs(P, <A, B, C>)`, the symbols of a production's right-hand side
as a claimr list, beside `production(P, N)`. The symbols are the
grammar's once its notation is resolved, so `Item*` appears as the
nonterminal made for it.

## Alternatives

**A word in the braces for neither** (`{nonassoc}`). It would be the
first word grammr adds to rustemo's braces, for something the section
now says; the braces stay rustemo's.

**Leaving the reduction where a production associates neither way**,
and removing only the shift, or the reverse. Either parses
`a < b < c` one way. The point is that it is not a sentence: yacc's
`%nonassoc` removes both, and so does this.

**Quantified constraints in claimr itself**, in place of `above` and
`level`: a constraint in a rule's head, or claimr's implication.
claimr's store of constraint facts is ground, and what entailment is
asked of is that store. Solving a predicate and adding one constraint
per solution needs nothing of claimr and leaves the entailment rule
as it is.

**Other names** for the two predicates (`tighter`, `prio_above`).
`above` and `level` read as what they say of two priorities and are
unlikely names for an author's own predicates. They are the project
owner's to change before a release.

**A check that fails as a warning.** The tool has no warnings: what
it reports is an error at a place, and a grammar's author who writes
a check means it.

**Checks asked after the table is built**, so that they could be
about conflicts and states. That is the fact base of the incubation
note's third use (`conflict/4`, `first/2`), and the way to
performance contracts; it needs those facts first. Nothing here
stands in its way: a check about the table would be asked later than
one about the grammar.

## Consequences

- A grammar can now say all that yacc's precedence declarations say
  (`%left`, `%right`, `%nonassoc`, levels), as relations, and say
  less than a total order where it means less.
- `Associativity` has a third variant other than `None`: code that
  matches it exhaustively has to take it in. The table builder is
  the only place in grammr that does.
- The removal of both actions is the first resolution that can make
  a sentence of the grammar no sentence of the parser. That is its
  purpose, and it happens only where the author says `none`.
- Reading the section now runs the author's clauses: all solutions
  of `above` and `level`, and each check. The limit of 100,000
  resolution steps per query applies to them as to grammr's own
  queries.
- For a grammar without the section nothing changes; the generated
  parsers of cola, claimr and JSON are still byte for byte those of
  0.1.0.

## Not decided here

- **Deep conflicts.** Priorities as the exclusion of subtrees, after
  SDF3, in place of rustemo's patching of the action table. It
  replaces how the builder resolves, and changes the tables of
  grammars that work today; it wants an analysis first, of where the
  patching goes wrong on real grammars.
- **Performance contracts** (`deterministic(N)` and the others). A
  contract that is proved and changes no generated code is a check;
  one that changes code needs a measurement first. Both need facts
  about the table, and a definition of a conflict "inside" a rule.
- **The grammar's facts beyond these**: `nullable/1`, `first/2`,
  `follow/2`, `conflict/4`.

## Links

- `docs/design/2026-12-05-constraints-section.md`: the section, and
  the list this takes four items from.
- `docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`
- `grammr/src/constraints.rs`, `grammr/src/table.rs` (`reduce`),
  `grammr/tests/constraints.rs`.
