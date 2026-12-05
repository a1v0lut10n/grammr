# Changelog

All notable changes to grammr are recorded here, newest first. The format
follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions
follow [Semantic Versioning](https://semver.org/) with the 0.x caveat that
minor versions may change the generator's interface and what a generated
parser offers. Each entry names the ticket (`GRM-NNNN`) whose journal entry
under `docs/journal/` carries the detail, and the design record under
`docs/design/` that decided it.

## [0.2.0] — 2026-12-05

Constraints in the grammar: a grammar can end in a `constraints`
section in [claimr](https://github.com/a1v0lut10n/claimr)'s language,
and conflicts are then decided by what the constraints entail.
Priorities become relations between productions, a pair nobody
ordered is reported and not decided by a default, and an order of
operators can be partial on purpose. The section needs the new
feature `constraints`, which is off by default; a grammar without
the section is read, and its parser generated, exactly as by 0.1.0.

### Added

- **A `constraints` section in the grammar language** (GRM-0023;
  `docs/design/2026-12-05-constraints-section.md`), behind the new
  feature `constraints`, off by default. A grammar may end in clauses
  and constraints about itself in
  [claimr](https://github.com/a1v0lut10n/claimr)'s language. A
  production's priority is then an unknown, `prio(P)`, and a conflict
  is decided by priority only if the constraints entail the order of
  the two productions; a pair they do not order stays a conflict and
  is named in its description. Associativity is `assoc(P, left)` or
  `assoc(P, right)`, as facts or by rules over `production(P, N)`. A
  capitalised name that is a symbol of the grammar is that symbol.
  Priorities and associativity in braces are read as constraints and
  facts, so they mean what they meant.
- **More in the `constraints` section** (GRM-0024;
  `docs/design/2026-12-05-constraints-associativity-relations-checks.md`):
  `assoc(P, none)`, by which a production associates neither way and
  `a < b < c` is a syntax error (`Associativity::NonAssociative`);
  associativity of a terminal by the clauses; relations by rule, the
  solutions of `above(P, Q)` and `level(P, Q)`; a query as a check
  the grammar has to pass; and the facts `rule/1`, `terminal/1` and
  `rhs/2`.
- **`apart(P, Q)` in the `constraints` section** (GRM-0025;
  `docs/design/2026-12-05-constraints-apart.md`): two productions
  that are not ordered on purpose. Where they meet the table has no
  action, so `a & b == c` is a syntax error and its author writes the
  parentheses: an order of operators that is partial, which
  priorities as numbers cannot say.
- `Grammar::constraints`, `Grammar::production_names`,
  `Production::priority_stated`, `Table::unordered`,
  `TableError::Constraints`, and the module `grammr::constraints`.
- The highlighter reads the section: `constraints` is a keyword, and
  what follows is named as claimr (`TokenKind::Atom` is new).

### Changed

- **Breaking**: nothing can be defined by the name `constraints` any
  more, as a rule or as a terminal: at the start of one the word opens
  the section. A grammar that used the name has to rename it.
- **Breaking** for code that builds or matches the generator's types
  exhaustively: the new fields and variants above.

## [0.1.0] — 2026-12-05

The first release: an LR and GLR parser generator based on
[Rustemo](https://github.com/igordejanovic/rustemo), reading its grammar
language, whose generated parsers are built for speed. On the ledger of
the benchmark, 10,000 claims, a generated parser builds its AST about
seventeen times as fast as the Rustemo-generated parser of the same cola
grammar and about eight times as fast for JSON
(`docs/reference/benchmarks.md`).

One crate, `grammr`: the generator, the `grammr` command
(`cargo install grammr`), the runtime generated parsers carry a copy
of, and the highlighter. The generator is the default feature
`generator`; without it the crate depends on nothing (GRM-0022;
`docs/design/2026-12-05-one-crate-generator-as-a-feature.md`).

### Added

- **The grammar front end** (GRM-0007): rustemo's grammar language read
  into a grammar, its notation sugar resolved; since GRM-0017 by a
  parser grammr generates of the language's own grammar, in two stages
  at build time (GRM-0018;
  `docs/design/2026-12-04-two-stage-build-of-the-front-end.md`).
- **A generated lexer with a mode per parser state** (GRM-0006,
  GRM-0009; `docs/design/2026-12-04-lexer-and-runtime-contract.md`):
  one table-driven automaton for all the terminals a state can accept,
  layout included. Layout that nests is skipped by counting (GRM-0017).
- **LR(1) tables** with Pager-style state merging and rustemo's conflict
  resolution by priority and associativity (GRM-0008). One correction:
  associativity on a terminal means what it means on a production.
- **Self-contained generated parsers** (GRM-0010;
  `docs/design/2026-12-04-self-contained-generated-parsers.md`): one
  source file, tables and a copy of the runtime, no dependency.
- **A typed AST inferred from the grammar** (GRM-0012;
  `docs/design/2026-12-04-typed-ast-inference.md`), text borrowed from
  the input; a concrete syntax tree; or the client's own actions.
- **GLR parsers** (GRM-0013; `docs/design/2026-12-04-glr-parsers.md`):
  right-nulled GLR over a forest, for grammars with conflicts. The
  driver runs as an LR parser while it has one way to go (GRM-0014) and
  calls the actions as it parses there (GRM-0015;
  `docs/design/2026-12-04-glr-actions-while-parsing.md`); text that
  several terminals match alike is read as each (GRM-0016).
- **The `grammr` command** (GRM-0019): a parser beside its grammar,
  `--glr`, `--check`; errors as `file:line:column: error: message`.
- **The fingerprint of its grammar in every parser** (GRM-0020), for a
  crate that checks its parser in.
- **Highlight tokens** (GRM-0021): `grammr::highlight::line_tokens`, an
  error-tolerant line lexer of the grammar language for editors.

### Not in this release

- Imports between grammar files; they are read and refused.
- Readings of different lengths of the same text in a GLR parser.
- Constraints in the grammar notation, solved by claimr
  (`docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`).
