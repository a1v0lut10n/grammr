# Grammar rules in claimr, or in EBNF?

Pencilled 2026-12-04. Follows
`2026-12-03-claimr-constraints-in-grammar-notation.md`, which kept
rustemo's EBNF for the rules and added claimr for constraints *about*
them. The question here is the stronger one: should the rules themselves
be claimr clauses?

## What it would look like

A grammar rule becomes a clause over token lists, using claimr's
concatenation constraint. This ran in claimr 0.8.0:

```
% Expr: Term | Term '+' Expr;   Term: num | '(' Expr ')';
expr(L) :- term(L).
expr(L) :- { L = A . <plus> . B, |A| >= 1, |B| >= 1 }, term(A), expr(B).
term(<num>).
term(L) :- { L = <lp> . M . <rp>, |M| >= 1 }, expr(M).

?- expr(<num, plus, lp, num, plus, num, rp>).   % true
?- expr(<num, plus, plus>).                     % false
?- { |L| = 5 }, expr(L).                        % all five sentences of length 5
```

The same clauses recognise a sentence and enumerate the sentences of a
given length. EBNF cannot be run at all.

## What claimr rules would give

- **Parameterised rules.** `list(X, Sep)` as a rule taking rules, where
  EBNF has only the fixed sugar `X+[Sep]`. This is a real gain in
  expressiveness and the one most grammar authors would notice.
- **Attributes and context conditions in the rule itself.** A
  length-prefixed field is `{ |Body| = Len }`; an indentation rule is an
  inequality between two attributes.
- **One language.** Rules, disambiguation and contracts in the same
  syntax, and the grammar is its own fact base with no export step.
- **An executable meaning**, as above.

## What it would cost

- **The generator needs a context-free skeleton.** LR tables are built
  from context-free rules. Arbitrary clauses are not that, so grammr
  would have to carve out a fragment of claimr it accepts as grammar:
  clauses of exactly the concatenation shape, parameters only where they
  can be expanded away at generation time. That fragment is EBNF in
  different punctuation, and less readable: compare the four clauses
  above with the one-line comment over them.
- **Whatever falls outside the fragment is solved at parse time**, which
  is the opposite of the project's goal.
- **Compatibility.** claimr's, colap's and phenotyper's grammars are
  rustemo EBNF today.
- **claimr is not shaped for it.** There is no grammar-rule notation, so
  every rule spells out its list plumbing; the `|A| >= 1` bounds above
  are there to keep the search finite, which is knowledge of the solver
  that a grammar author should not need.

## Where this lands

Keep EBNF as what the author writes, and make claimr what the grammar
*means*: the generator translates every EBNF rule into clauses like the
ones above. That gives the gains without the costs.

- **Parameterised rules** come in as an extension of the EBNF surface
  (`List(X, Sep): X (Sep X)*;`), expanded at generation time. Their
  definition is the claimr translation.
- **A reference parser for free.** The translated clauses recognise
  sentences independently of the generated tables, so they are an oracle
  for differential testing of generated parsers.
- **Sentence generation for free.** Enumerating sentences by length
  gives a grammar-derived test corpus, and for a GLR grammar the
  sentences with more than one proof are its ambiguities, found without
  building a table.
- **Data-dependent constraints** stay possible later, attached to EBNF
  rules, with the rule that each must compile to a cheap guard.

Unknowns: how far enumeration scales (claimr is a depth-first resolver;
the example is tiny), whether left recursion needs tabling and whether
tabling's ground-answer restriction gets in the way, and how terminals
with regex patterns appear on the claimr side (as token kinds, losing the
text, is the obvious first answer).
