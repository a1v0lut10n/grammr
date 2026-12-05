---
date: 2026-12-05
type: design
status: accepted
components: []
aspects: []
tags: [constraints, claimr, disambiguation, priorities, features, GRM-0023]
---

# A `constraints` section, decided by claimr

## Context

grammr reads rustemo's grammar language, in which a conflict of the
LR table is resolved by numbers and words in braces:
`E: E '+' E {1, left}`. Every production has a priority, 10 unless
its braces say otherwise, so a conflict the author never thought
about is decided all the same, by a number nobody wrote. claimr met
that with rustemo: a default 10 beat a stated 0 and made a branch of
its grammar unreachable, in silence.

The project's name is on the wavelength of claimr, a constraint logic
language, and the note the project started with
(`docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`)
proposed making the braces a special case of claimr's: a grammar
states constraints *about* its rules, and the generator resolves a
conflict only when they entail the resolution. The solving happens
when the parser is generated; the parser contains none of it.

With grammr released, and claimr and colap reading their languages
with it, the note was taken up. It lists five uses, from
disambiguation to table layout as optimisation, and left three things
open that are the project owner's to decide. They were decided on
2026-12-05:

1. **Which use first**: disambiguation by entailment, over
   performance contracts (`deterministic(Expr)`, proved on the
   automaton) and over the grammar as a fact base with lint rules
   alone. It is the smallest complete slice, and the other two need
   the same groundwork.
2. **How the generator depends on claimr**: a cargo feature of its
   own, off by default, over one that is on by default and over no
   feature at all.
3. **How the section names the grammar's symbols**, which are
   capitalised, as claimr's variables are: a capitalised name that is
   a symbol of the grammar is that symbol, over quoted atoms
   (`prio('Mul')`) and over a sigil.

## Decision

### The section

A grammar may end in a third section, after its rules and its
terminals: the word `constraints`, and then clauses and constraints
in claimr's language to the end of the file.

```grammr
Expr: Expr '+' Expr {Add}
    | Expr '*' Expr {Mul}
    | '-' Expr      {Neg}
    | Number;

terminals
Plus: '+'; Star: '*'; Minus: '-'; Number: /\d+/;

constraints
{ prio(Mul) > prio(Add), prio(Neg) > prio(Mul) }.
assoc(P, left) :- production(P, Expr), { P != Neg }.
```

grammr reads none of that text itself. In the grammar of the language
the section is one terminal that matches whatever is left
(`ClaimrText: /(?s).+/`), which the lexer looks for only in the state
after the keyword: a mode per parser state is what makes that
possible. The reader keeps the text (`Grammar::constraints`) with all
of the grammar that comes before it blanked, byte for byte but for
the line ends, so that a line, a column or an offset claimr reports
is the grammar's and no position has to be translated.

### Priorities are relations

With the section, a production's priority is an unknown of claimr's
linear constraints, `prio(P)`, about which only what the constraints
entail is known. The table builder asks how two productions compare
and gets one of four answers where the numbers gave three:

- **above**, if the constraints have no solution with
  `prio(P) <= prio(Q)`;
- **below**, if none with `prio(P) >= prio(Q)`;
- **equal**, if none with `<` and none with `>`;
- **not ordered** otherwise.

Each is a query of the section's constraint facts: entailment as the
unsatisfiability of the negation, as the note proposed. A production
is equal to itself without asking.

rustemo's rules of resolution stay as they are, with "not ordered"
added: nothing is then higher and nothing is a tie, so associativity
is not asked, and the options decide (`prefer_shifts_over_empty` and
the others) or the conflict stays. A terminal shifted has the
priority of the highest production it is shifted in, as before: the
reduction is below it if below one of them, above it if above all of
them.

A conflict that stays is described with the pair that was not ordered
(`the constraints do not order prio(Lt) and prio(Add)`), from
`Table::unordered`.

### No priority that is not stated

Under the section a production that states no priority has none: the
default 10 is not assumed. This is the point of the feature, and it
is why the section, even an empty one, changes how a grammar is read:
one that mixes stated numbers with defaults gets conflicts where the
default decided.

What the braces state goes on meaning what it meant, as constraints
and facts read with the section:

- `{ prio(P) = n }` for a production whose braces, or whose rule's,
  state a priority (`Production::priority_stated` is new, to tell a
  stated 10 from the default);
- `assoc(P, left)` or `assoc(P, right)` for one that states an
  associativity;
- `production(P, N)` for every production: `P` is of the rule `N`.

A grammar in which every production in a conflict states its number
builds the same table with an empty section as without one; the
tests hold it to that.

### Associativity

Where two priorities are equal, the builder asks whether
`assoc(P, left)` or `assoc(P, right)` follows from the clauses:
facts, or rules over `production/2`. Both is an error. A terminal's
associativity is still what its braces say and still comes first.

### Names

A production is called by its kind (`{Add}`), if no other production
states the same one; by its rule's name, if it is the rule's only
production; or else by its rule and its place in it, `'Expr#2'`,
quoted as claimr wants a name that is not a plain one
(`Grammar::production_names`). A name two productions could claim is
neither's, and using it is an error that says so.

A capitalised name in the section that is a terminal, a rule or a
production of the grammar is that symbol, a constant; any other is a
variable. grammr does this on claimr's parsed clauses, so claimr is
unchanged. The trap is a misspelt symbol becoming a variable in
silence, and two rules close it:

- a constraint outside a rule has no variables;
- a variable occurs at least twice in its clause; `_` is the one that
  need not.

Both are errors at the clause, with what the name is not.

### `=` between priorities

In claimr `=` and `!=` between two compound terms are of the terms:
`{ prio(Add) = prio(Sub) }` asks whether the term `prio(Add)` is the
term `prio(Sub)`, and has no solution. In a grammar they can only be
meant of the numbers. grammr rewrites a constraint with `=` or `!=`
between two priorities as `prio(Add) - prio(Sub) = 0`, which claimr
reads as arithmetic.

### What is refused

- text that is not claimr, at its line and column;
- constraints that cannot all hold, with the smallest set of them
  that cannot, as claimr computes it, a number in the braces included
  if it is one of them;
- a call to a predicate nothing defines;
- a query (`?-`): it has no meaning in a grammar yet;
- a query of grammr's own that does not end: a limit of 100,000
  resolution steps stands in for patience.

### The dependency

A cargo feature, `constraints`, off by default, which implies
`generator` and adds claimr as a library
(`claimr = { version = "0.9", default-features = false }`: 11 crates,
the `num` family and `thiserror`).

Without the feature the generator is what it was. The module
`crate::constraints` is then `constraints_off.rs`, with the same
items, whose `Order::new` fails: a grammar with the section is
refused with the feature's name, not read as if the section were not
there. The build script, which is the generator at stage 0, always
takes that file, so building grammr with the feature needs no claimr
as a build dependency. The price is that the grammar of grammr's own
language cannot have a `constraints` section.

## Alternatives

**Performance contracts first.** They are where constraints would buy
speed, and the project's goal is speed. But a contract that is proved
and changes no generated code is only a check, and one that changes
code needs a measurement first; neither is a small first slice.
Disambiguation exercises the whole path (the section, claimr in the
generator, the grammar's facts, errors at their place) and is of use
on its own.

**The feature on by default**, so that the installed tool reads every
grammar. Then every crate with `grammr = "0.x"` among its build
dependencies, as colap has, builds claimr for nothing on the next
minor; colap's build is 15 crates today. Off by default costs one
flag at `cargo install`, and an error that names the flag.

**No feature: the generator depends on claimr.** The simplest code,
and grammr's own grammar could then use constraints. But every build
script pays, and claimr could never generate its own parser at build
time: claimr → grammr → claimr. With the feature, claimr can depend
on grammr without it.

**Quoted atoms** (`prio('Mul')`): claimr as it is, and text that can
be pasted into claimr. Noisier, and forgetting the quotes makes a
variable in silence, the same trap with nothing to close it.
**A sigil** (`prio(#Mul)`): unambiguous, and new syntax in claimr's
language or a preprocessing of its text.

**Importing claimr's grammar into grammr's**, which the note
proposed, so that the section is parsed by grammr. Imports between
grammars do not exist yet, and the generator would still need claimr
to decide by what it parsed. Handing claimr the text needs neither,
and claimr's parser stays the one reading of its language.

**Relations beside the default numbers**, the section adding to the
numeric scheme and not replacing it. Then every production is still
ordered with every other, by 10, and what the constraints do not say
is decided as before: the silence the section is there to end.

**Asking every pair of productions when the section is read.** A
hundred productions are ten thousand pairs, and the builder needs
those that meet in a conflict. It asks as it goes and remembers, and
does not ask at all about a production no constraint names the
priority of.

## Consequences

- A grammar can say less and be told more: what is not ordered is
  reported, with the two productions.
- **Breaking: nothing can be defined by the name `constraints`.** At
  the start of a rule or a terminal the word opens the section, since
  the text after it can be anything. A grammar that has a rule of
  that name has to rename it. rustemo grammars are otherwise still
  read as they are.
- **Breaking for code that uses the generator's types**:
  `Production::priority_stated`, `Grammar::constraints`,
  `Table::unordered`, `TableError::Constraints` and
  `TokenKind::Atom` are new fields and variants. The release after
  0.1.0 is 0.2.0.
- Three configurations to keep building, where there were two; CI
  runs clippy and the tests in each.
- The highlighter knows the section: `constraints` is a keyword, and
  what follows is named in the grammar language's vocabulary as far
  as a line lexer can. A capitalised name there is a `Name`, a symbol
  or a variable: telling them apart needs the grammar.
- For a grammar without the section nothing changes: the parsers
  generated for cola, claimr, JSON and two small grammars are byte
  for byte those of the released 0.1.0.
- Each comparison compiles the section's clauses again with its
  queries, since claimr compiles a query with its program. That is
  cheap at the size of a grammar's constraints (the language's own
  grammar with an empty section, 106 productions: 0.3 s for
  `--check`, as without), and a way to ask a compiled program would
  make it cheaper; a wish for claimr, not a need.

## Not decided here

- **Non-associativity.** A production with no `assoc` keeps its
  conflict with itself, as in rustemo: `a < b < c` cannot be made a
  syntax error by the section yet.
- **Deep conflicts.** The resolution is rustemo's patching of the
  action table. The note asks for the safe semantics of SDF3,
  priorities as the exclusion of subtrees; that is a change to the
  table builder, apart from who orders the productions.
- **Terminals in the constraints.** A terminal's priority and
  associativity are still its braces' alone.
- **Relations by rule.** Only constraints outside rules enter what
  entailment is asked of, so "every production of `Unary` is above
  every one of `Binary`" cannot be said in one clause.
- **Queries as checks**, the note's third use: a `?-` in the section
  that must hold, or the grammar is refused.
- **Performance contracts** and the note's other uses.
- **claimr generating its parser at build time**, which this
  dependency shape leaves possible.

## Links

- `docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`:
  the note this takes its first use from; the others stay there.
- `docs/design/2026-12-05-one-crate-generator-as-a-feature.md`: the
  features of the crate, which this adds one to.
- `docs/design/2026-12-04-lexer-and-runtime-contract.md`: a lexer
  mode per parser state, by which the section is one terminal.
- `grammr/src/constraints.rs`, `grammr/src/constraints_off.rs`,
  `grammr/src/table.rs` (`Precedence`), `grammr/tests/constraints.rs`.
