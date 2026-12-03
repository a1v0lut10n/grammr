# Constraints in the grammar notation, solved by claimr

Pencilled 2026-12-03, at project start. Draws on the two analyses of the
same date and on a reading of claimr at `3048cdd` (v0.8.0). The claimr
snippets marked *ran* were executed with claimr's debug binary; everything
else is a proposal.

## The idea in one paragraph

rustemo attaches metadata to productions in braces: `E: E '+' E {1, left}`.
claimr writes constraints in braces: `{ X + Y = 10 }`. grammr can make the
first a special case of the second. A grammar then consists of EBNF rules
plus claimr clauses and constraints *about* those rules, and the generator
treats them as a contract: it resolves a conflict only when the constraints
entail the resolution, it rejects a grammar whose constraints it cannot
satisfy, and it uses the properties it has proven to emit faster code. The
generator may be as slow as it likes; the solving happens at generation
time and the generated parser contains none of it.

## Why claimr fits (and where it does not yet)

claimr's attribute terms are the key. A compound term used where a number
is expected becomes a numeric unknown, so `prio(mul)` is a variable of the
linear solver without any declaration. This program is valid claimr today
(*ran*):

```
{ prio(mul) > prio(add), prio(neg) > prio(mul) }.
?- { prio(neg) <= prio(add) }.
```

The query answers `false`, and with `--explain`:

```
{ prio(neg) <= prio(add) }  failed: unsatisfiable with
  { prio(mul) > prio(add), prio(neg) > prio(mul) }  fact 2:1
```

That is an entailment proof: the declarations force `neg` above `add`, and
the explanation names the declarations responsible. A cyclic set of
declarations is rejected when the program is compiled, with a minimal
conflicting set (*ran*). For a production the declarations say nothing
about, the same query succeeds with a residual constraint instead of
failing, which is how "not decided by what the author wrote" shows up.

What claimr lacks for the more ambitious uses below, as of 0.8.0: integer
or finite-domain propagation (an incubation note exists in claimr), any
optimisation (the simplex checks feasibility only), incremental addition of
clauses, and residual constraints as values (they come back as strings).
`Program` is not `Send`. None of that blocks the first two uses.

## Five uses, from solid to speculative

### 1. Disambiguation by entailment

Priorities become relations, not numbers:

```
Expr: Expr '+' Expr {Add}
    | Expr '*' Expr {Mul}
    | '-' Expr      {Neg}
    | Expr '<' Expr {Lt}
    | Number;

constraints
{ prio(Mul) > prio(Add), prio(Neg) > prio(Mul) }.
assoc(P, left) :- binary(P), { P != Lt }.
```

Rule for the table builder: a shift/reduce or reduce/reduce conflict
between productions P and Q is resolved in favour of P only if the
constraint store entails `prio(P) > prio(Q)` (posting the negation is
unsatisfiable). Otherwise it stays a conflict: an error for LR, a fork for
GLR. In the example nothing relates `Lt` to `Add`, so `a < b + c` is
reported with the two productions and the missing relation, instead of
being decided by a default number.

This removes the failure claimr itself ran into with rustemo, where a
default priority of 10 silently beat 0 and made a grammar branch
unreachable. `{1, left}` remains legal as sugar for
`{ prio = 1, assoc = left }`, so rustemo grammars port, and a lint can flag
resolutions that rest only on such absolute numbers.

The semantics to implement behind this should be the safe one from the
SDF3 work (priorities as subtree exclusion, including deep conflicts), not
rustemo's action-table patching; see the research analysis.

Effect on generated parsers: fewer GLR forks, and no states kept alive for
branches nobody can reach. Mostly this is a correctness feature.

### 2. Performance contracts

This is where constraints buy speed. The author states properties of the
generated parser; the generator proves them or fails, and proven properties
select specialised code.

```
deterministic(Expr).            % no fork may originate inside Expr
{ lookahead(Stmt) <= 1 }.
{ forks(Decl) <= 2 }.           % at most two live stacks inside Decl
sync(Semicolon, Stmt).          % after ';' closing a Stmt the state is known
regular(Layout).                % layout is recognisable by the lexer DFA
```

- `deterministic(N)` in a GLR grammar: the sub-automaton for N has no
  unresolved conflicts, so the driver can run the plain LR loop there with
  no stack graph, statically rather than by checking at run time.
- `forks(N) <= k`: bounded nondeterminism allows a fixed array of stacks in
  place of a general graph.
- `sync(T, N)`: the generator checks on the automaton that the parser state
  after T is independent of what preceded N. Proven sync tokens are the cut
  points for chunk-parallel parsing without speculation.
- `regular(Layout)`: removes the nested layout parser.
- `lookahead(N) <= k`: lets the generator choose per conflict between
  splitting states, extending lookahead, or forking, within a stated bound.

The facts these are checked against (conflict sets, reachable-state sets,
fork origins) are computed by the generator in Rust and handed to claimr as
facts. claimr decides whether the author's constraints hold over them and
explains failures with its proof and failure trees. The first three need
only ground facts and linear comparisons, which claimr has.

### 3. The grammar as a fact base, with user rules

The generator exposes the grammar as claimr facts (`rule/1`,
`production/3`, `terminal/2`, `nullable/1`, `first/2`, `follow/2`,
`conflict/4`, …). Derived notions such as `binary(P)` in the example above
are ordinary clauses, shipped in a prelude or written by the grammar
author. Project-specific lint rules ("no production may start with an
optional", "every keyword terminal must be reserved against `Ident`")
become three-line clauses instead of generator features. Closure-style
analyses fit claimr's tabling, whose answers must be ground and are here.

Caution: this is for grammar-level reasoning, hundreds to a few thousand
facts. Building the LR automaton itself in claimr would be a misuse; its
engine is a depth-first resolver without propagation (eight queens, all
solutions, takes over a second).

### 4. AST type inference by rational-tree unification

rustemo infers AST types from the grammar and 0.9.1 had to fix an
exponential blow-up on recursive types. Recursive types are rational
trees, which claimr unifies natively (*ran*):

```
?- same(Expr, sum(add(Expr, Expr), num)), same(Args, opt(list(Expr))).
Expr = sum(add(Expr, Expr), num), Args = opt(list(Expr))
```

The cycle in the solved form is exactly the place where the generated Rust
type needs indirection. That decides where a `Box` or arena reference goes,
and it puts as few of them in as the grammar permits, which helps the
generated parser's allocation count.

### 5. Layout and numbering as optimisation (needs claimr to grow)

Table compression by row displacement, numbering terminals so that each
state's expected set is a contiguous range or one bitmask, assigning LR
states to a minimal number of lexer modes: these are integer optimisation
problems. claimr cannot express them today. They would make grammr the
first real consumer of the finite-domain work incubating in claimr, and of
an objective function on its simplex (branch and bound on top of what
exists). Until then these stay heuristics in Rust. Worth noting as a
cross-project lever, not as a grammr dependency.

## What this means for grammr's own grammar

grammr's meta-grammar is rustemo's plus a `constraints` section whose
content is claimr's clause syntax. Three consequences:

- The meta-grammar should *import* claimr's grammar for clauses,
  constraints and terms, not restate it. rustemo parses `import` and does
  nothing with it; grammar composition becomes an early grammr feature
  with a real first user.
- One lexical clash to settle: in claimr, lowercase names are constants and
  capitalised names are variables; grammar symbols are conventionally
  capitalised (`Expr`, `Mul`). The examples above gloss over this. Options
  are quoting (`prio('Mul')`), a sigil, or resolving capitalised names that
  match a grammar symbol to constants. The last reads best and is the least
  claimr-like; it needs a decision.
- claimr can check the meta-grammar while it is being designed: write the
  disambiguation of grammr's own notation as constraints from day one, so
  the first grammar to exercise the mechanism is grammr's.

## Dependency shape to watch

claimr is parsed by a rustemo-generated parser. If grammr's compiler
depends on claimr, and claimr later moves its parser to grammr (the obvious
first external user), a build-time cycle appears: grammr-compiler → claimr
→ grammr-compiler. The usual way out is the one rustemo uses for itself:
claimr checks in its generated parser and depends only on grammr's runtime
crate. Until then grammr-compiler transitively builds rustemo, which is
acceptable for a generator.

## Open questions

- Is the entailment rule too strict for everyday grammars? It may need a
  declared default (`{ prio(P) = 10 } unless stated`) that is visible and
  lintable.
- How are `sync` and `forks` properties computed on the automaton, and are
  they decidable cheaply enough for C-sized grammars?
- Does parse-time constraint checking (data-dependent grammars: indentation,
  length-prefixed fields such as `{ |Body| = Len }`) belong in scope at
  all? It adds expressiveness and costs speed unless every constraint
  compiles to a cheap guard.
- How much of this should work without claimr installed, i.e. is the
  constraint section optional and the Rust core complete on its own?
