<p align="center">
  <img src="https://raw.githubusercontent.com/a1v0lut10n/grammr/main/static/img/grammr-logo.svg" alt="Grammr logo" width="480">
</p>

# grammr — a performance-focused LR/GLR parser generator

grammr generates LR and GLR parsers in Rust from an EBNF-style grammar.
It is based on [Rustemo](https://github.com/igordejanovic/rustemo) and
starts from its grammar language, which it extends; the code it
generates and the runtime underneath are its own, designed for
parsing speed. The
generator is allowed to be slow. The parsers it emits are not.

> The name is on the wavelength of
> [claimr](https://github.com/a1v0lut10n/claimr): a grammar can end in
> a `constraints` section in claimr's language, and conflicts are then
> decided by what the constraints entail. Grammar files use the
> `.grammr` extension.

## Features

- **LR parsers**: LR(1) tables with Pager-style state merging;
  conflicts resolved by priorities and associativity in the grammar
- **Constraints in the grammar** (feature `constraints`): priorities
  as relations between productions, `{ prio(Mul) > prio(Add) }`, in
  [claimr](https://github.com/a1v0lut10n/claimr)'s language. A
  conflict is decided only if the constraints entail which production
  wins; one they do not order is reported with the two productions,
  where a default number would have decided in silence
  ([`docs/design/2026-12-05-constraints-section.md`](docs/design/2026-12-05-constraints-section.md))
- **GLR parsers** for grammars an LR table has conflicts on, ambiguous
  or not: a right-nulled GLR parser (RNGLR) that returns the one tree
  of the input or the forest of its trees
  ([`docs/design/2026-12-04-glr-parsers.md`](docs/design/2026-12-04-glr-parsers.md)).
  It runs as an LR parser wherever the grammar leaves it one way to
  go, and builds as it parses there
  ([`docs/design/2026-12-04-glr-actions-while-parsing.md`](docs/design/2026-12-04-glr-actions-while-parsing.md))
- **Self-contained output**: a parser is one Rust source file with no
  run-time dependency, not even on grammr
  ([`docs/design/2026-12-04-self-contained-generated-parsers.md`](docs/design/2026-12-04-self-contained-generated-parsers.md))
- **A typed AST inferred from the grammar**: enums and structs named
  after rules, productions and assignments, with text borrowed from
  the input (`&str`) and spans
  ([`docs/design/2026-12-04-typed-ast-inference.md`](docs/design/2026-12-04-typed-ast-inference.md));
  or a concrete syntax tree; or whatever your own actions build
- **A generated lexer with a mode per parser state**: one table-driven
  automaton recognises every terminal a state can accept at once, so
  the parser never tries terminals one by one, and the same text can
  be a keyword in one place and a name in another
  ([`docs/design/2026-12-04-lexer-and-runtime-contract.md`](docs/design/2026-12-04-lexer-and-runtime-contract.md))
- **Layout in the grammar**: whitespace and comments are a `Layout`
  rule, skipped by the lexer; comments that nest are skipped by
  counting
- **Lexical ambiguity in GLR**: text that several terminals match
  alike is read as each of them
- **Unicode**: terminals and input are UTF-8; `é` and `ö` work in
  both
- **Highlight tokens** (`grammr::highlight::line_tokens`):
  error-tolerant, line-based lexing of the grammar language in its
  own vocabulary, for editors and UIs; the grammar snippets below are
  fenced as `grammr` for them. With `default-features = false` the
  crate is only that, and depends on nothing
- **Syntax errors with positions**: the offset, what was found and
  the terminals expected there
- **Self-hosted**: grammr reads grammars with a parser it generates
  from [the grammar of its own language](grammr/src/lang/grammr.grammr)
  ([`docs/design/2026-12-04-two-stage-build-of-the-front-end.md`](docs/design/2026-12-04-two-stage-build-of-the-front-end.md))

Current status: **early** (0.2.0). The **generator**
and the **runtime** generated parsers embed, one crate (`grammr/`),
are implemented for LR and GLR, with a **command-line
tool** (`grammr`). Open: imports between grammar files, readings of different lengths of the
same text in GLR, and more of what constraints can say about a
grammar than its priorities
([the note the section started from](docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md)).

## Grammar

The grammar language started as Rustemo's and is growing from there:
a Rustemo grammar is a grammr grammar, with the two differences
noted below, and grammr adds a section of
[constraints](#constraints). The authoritative grammar of the
language is
[`grammr/src/lang/grammr.grammr`](grammr/src/lang/grammr.grammr),
written in the language itself. A grammar is rules, then the
terminals they use:

```grammr
// A calculator.
E: left=E '+' right=E {Add, 1, left}
 | left=E '-' right=E {Sub, 1, left}
 | left=E '*' right=E {Mul, 2, left}
 | left=E '/' right=E {Div, 2, left}
 | '(' E ')' {Paren}
 | Num;

terminals
Num: /\d+(\.\d+)?/;
Plus: '+';
Minus: '-';
Star: '*';
Slash: '/';
LParen: '(';
RParen: ')';
```

- A rule is alternatives separated by `|`. Items can repeat (`Item*`,
  `Item+`, `Item?`, with a separator as `Item+[Comma]`) and be
  grouped in parentheses.
- `name=Item` names a field of the AST; `name?=Item` makes it a
  `bool`.
- The braces after an alternative hold its name in the AST (`Add`),
  its priority (higher binds tighter) and its associativity (`left`,
  `right`).
- A terminal is a string or a `/regular expression/`. Where both
  match at the same place the string wins, however long the regular
  expression's match; among regular expressions the longest match
  wins. A parser only looks for the terminals its state can accept.
- Whitespace is skipped by default. A rule named `Layout` says what
  else is: comments, usually.
- `//` starts a comment to the end of the line; `/* ... */` comments
  nest.

Two differences from Rustemo in what a Rustemo grammar means here:

- Associativity written on a terminal (`left`, `right`) means what
  it means on a production. In Rustemo 0.9.1 the two work in
  opposite directions.
- Nothing can be defined by the name `constraints`: the word opens
  the section below.

### Constraints

A grammar can end in a third section, `constraints`: clauses and
constraints about the grammar, in
[claimr](https://github.com/a1v0lut10n/claimr)'s language, to the end
of the file. It needs grammr built with the feature `constraints`
(see [Installing](#installing)).

#### What they are for: the operator nobody ordered

A calculator, with priorities as numbers. Comparison is added later,
and its author remembers to say how it associates:

```grammr
Expr: left=Expr '+' right=Expr {Add, 1, left}
    | left=Expr '-' right=Expr {Sub, 1, left}
    | left=Expr '*' right=Expr {Mul, 2, left}
    | left=Expr '<' right=Expr {Lt, left}
    | Number;
```

The grammar has no conflicts and a parser is generated. This is what
it reads:

```text
1 < 2 + 3   =>   ((1 < 2) + 3)
1 + 2 < 3   =>   (1 + (2 < 3))
```

`Lt` states no priority, so it has the default, 10, and binds tighter
than multiplication. Nobody decided that, and nothing said so: a
number every production has orders every pair of them, the pairs the
author never thought of included.

Add the word `constraints` at the end of that grammar, with nothing
after it, and a priority that is not stated is no priority. The same
grammar is now refused, with the question that was never answered:

```text
state 7 on Less: shift to 6; reduce `Expr: Expr Plus Expr`; in ...;
  the constraints do not order `prio(Add)` and `prio(Lt)`
state 9 on Less: shift to 6; reduce `Expr: Expr Star Expr`; in ...;
  the constraints do not order `prio(Mul)` and `prio(Lt)`
...
```

Answered, and with the numbers written as what they meant, relations:

```grammr
Expr: left=Expr '+' right=Expr {Add}
    | left=Expr '-' right=Expr {Sub}
    | left=Expr '*' right=Expr {Mul}
    | left=Expr '<' right=Expr {Lt}
    | Number;

terminals
Plus: '+';
Minus: '-';
Star: '*';
Less: '<';
Number: /\d+/;

constraints
% Three levels, loosest first.
{ prio(Lt) < prio(Add), prio(Add) = prio(Sub), prio(Sub) < prio(Mul) }.

% Arithmetic groups to the left; a comparison of a comparison is an error.
assoc(Add, left). assoc(Sub, left). assoc(Mul, left).
assoc(Lt, none).

% Kept true as the grammar grows: every operator says how it associates.
binary(P) :- rhs(P, <Expr, _, Expr>).
?- \+ (binary(P), \+ assoc(P, _)).
```

```text
1 < 2 + 3       =>   (1 < (2 + 3))
1 + 2 < 3       =>   ((1 + 2) < 3)
1 + 2 * 3 - 4   =>   ((1 + (2 * 3)) - 4)
1 < 2 < 3       =>   syntax error at the second `<`
```

Three things the numbers could not do:

- **Say nothing, and be told.** A pair of productions the constraints
  do not order is a conflict with their names on it, not a decision.
  The relations are a partial order, and only what follows from them
  is used: `Mul` is above `Lt` because it is above `Sub`, which
  equals `Add`, which is above `Lt`.
- **Associate neither way.** `assoc(Lt, none)` makes `1 < 2 < 3` no
  sentence of the language. The braces have `left` and `right` only,
  and either of them reads it as something.
- **Hold the grammar to its own rules.** The last two lines are a
  rule about this grammar and a check of it, in three lines of
  claimr where a generator would need a feature. When `==` is added
  later and its associativity forgotten, the grammar is refused at
  the check, and claimr's account of the failure names the
  production:

  ```text
  calc.grammr:26:1: error: in the constraints: the check does not hold: ?- \+ (binary(P), \+ assoc(P, _)).
      \+ (binary(P), \+ assoc(P, _))  failed: has a solution
        binary('Eq')  rule 25:1  binary(P) :- rhs(P, <'Expr', _, 'Expr'>).
          rhs('Eq', <'Expr', 'Equals', 'Expr'>)  fact 1:1
        \+ assoc(P, _)  no-solution
  ```

#### An order that is partial on purpose

In C, `x & mask == 0` compares `mask` with 0 and masks `x` with the
result: `==` is above `&`, by a table few remember. With numbers
every two operators are ordered, so a grammar has to pick a reading;
the only other choice is which mistake to make legal.

With relations there is a third: say that the two do not mix.

```grammr
Expr: left=Expr '+' right=Expr  {Add}
    | left=Expr '&' right=Expr  {And}
    | left=Expr '==' right=Expr {Eq}
    | '(' inner=Expr ')'        {Paren}
    | Number;

terminals
Plus: '+';
Amp: '&';
Equals: '==';
Open: '(';
Close: ')';
Number: /\d+/;

constraints
% Arithmetic binds tighter than a mask and than a comparison.
{ prio(Add) > prio(And), prio(Add) > prio(Eq) }.
assoc(Add, left). assoc(And, left). assoc(Eq, none).

% A mask and a comparison do not mix: say which is meant.
apart(And, Eq).
```

```text
1 & 2 == 3       =>   syntax error at `==`
1 == 2 & 3       =>   syntax error at `&`
(1 & 2) == 3     =>   ((1 & 2) == 3)
1 & (2 == 3)     =>   (1 & (2 == 3))
1 + 2 == 3 + 4   =>   ((1 + 2) == (3 + 4))
1 + 2 & 3 + 4    =>   ((1 + 2) & (3 + 4))
1 & 2 & 3        =>   ((1 & 2) & 3)
```

Without the last line the grammar is refused, since nothing orders
`And` and `Eq`: leaving a pair out is a question, and `apart` is the
answer "neither". By a rule it covers families of operators at once:
`apart(P, Q) :- bitwise(P), comparison(Q).`

#### The section in full

```grammr
Expr: Expr '+' Expr {Add}
    | Expr '-' Expr {Sub}
    | Expr '*' Expr {Mul}
    | '-' Expr      {Neg}
    | Expr '<' Expr {Lt}
    | Number;

terminals
Plus: '+';
Minus: '-';
Star: '*';
Less: '<';
Number: /\d+/;

constraints
% Multiplication binds tighter than addition, negation tightest.
{ prio(Mul) > prio(Add), prio(Neg) > prio(Mul) }.
{ prio(Add) = prio(Sub) }.
assoc(P, left) :- production(P, Expr), { P != Neg }.
```

- **Priorities are relations, not numbers.** `prio(P)` is the
  priority of the production `P`, an unknown. A conflict between two
  productions is decided by priority only if the constraints *entail*
  the order: here `Neg` is above `Add` because it is above `Mul`,
  which is above `Add`. Nothing above relates `Lt` to the others, so
  `1 < 2 + 3` stays a conflict, and grammr says which relation is
  missing:

  ```text
  state 12 on Plus: shift to 5; reduce `Expr: Expr Less Expr`; in ...;
  the constraints do not order `prio(Lt)` and `prio(Add)`
  ```

  Add `{ prio(Add) > prio(Lt) }.` and all of them are decided. Without the
  section every production has a priority, 10 unless its braces say
  otherwise, and a conflict the author never thought about is decided
  by that number.
- **Associativity** is asked where two priorities are equal, a
  production against itself included: does `assoc(P, left)`,
  `assoc(P, right)` or `assoc(P, none)` follow from the clauses?
  Facts will do (`assoc(Add, left).`), and so will a rule over the
  grammar's own facts. `none` is neither: with `assoc(Lt, none).`,
  `1 < 2 < 3` is a syntax error at the second `<`. A terminal
  associates by the same clauses (`assoc(Plus, left)`), and is asked
  before the production.
- **The grammar's own facts** are there for the clauses to use:
  `rule(N)`, `terminal(T)`, `production(P, N)` (the production `P`
  is of the rule `N`) and `rhs(P, <A, B, C>)`, the symbols of its
  right-hand side.
- **Relations by rule**: every solution of `above(P, Q)` says
  `prio(P) > prio(Q)`, and every one of `level(P, Q)` that the two
  are equal. One clause then orders two rules:

  ```text
  above(P, Q) :- production(P, Product), production(Q, Sum).
  level(P, Q) :- production(P, R), production(Q, R).
  ```
- **Apart**: every solution of `apart(P, Q)` is a pair of
  productions that is not ordered on purpose. Where the two meet
  there is no action, so they do not mix without parentheses (see
  [below](#an-order-that-is-partial-on-purpose)). A pair cannot be
  apart and ordered.
- **A query is a check.** `?- \+ rhs(_, <>).` says that no production
  is empty. A check that has no solution refuses the grammar, at the
  check, with claimr's account of what it tried.
- **A production is called** by its kind (`Add`); by its rule's name,
  if it is the rule's only production; or else by its rule and place,
  quoted: `'Expr#6'`. A kind that two productions have names neither.
- **A capitalised name is a symbol of the grammar** if the grammar
  has a terminal, a rule or a production of that name, and a claimr
  variable otherwise. So that a misspelt symbol is not taken for a
  variable in silence, a variable has to occur twice in its clause
  (`_` is the one that need not), and a constraint outside a rule
  has none.
- **The braces go on meaning what they meant**: `{Add, 1, left}` says
  `{ prio(Add) = 1 }` and `assoc(Add, left)`. What changes under the
  section is that a production stating no priority has none, instead
  of 10.
- Constraints that cannot all hold are refused with the smallest set
  of them that cannot, as claimr finds it. A grammar with conflicts
  left is refused for an LR parser as before, or made a GLR parser
  (`--glr`), which follows both ways.

The word `constraints` is the section's wherever a rule or a terminal
could begin: nothing can be defined by that name.

## Example

From the grammar above grammr infers these types, and generates the
parser that builds them:

```rust
pub enum E<'i> {
    Add { span: Span, left: Box<E<'i>>, right: Box<E<'i>> },
    Sub { span: Span, left: Box<E<'i>>, right: Box<E<'i>> },
    Mul { span: Span, left: Box<E<'i>>, right: Box<E<'i>> },
    Div { span: Span, left: Box<E<'i>>, right: Box<E<'i>> },
    Paren(Box<E<'i>>),
    Num(&'i str),
}
```

With the generated file included as the module `calc`:

```rust
use calc::ast::E;

fn eval(e: &E) -> f64 {
    match e {
        E::Add { left, right, .. } => eval(left) + eval(right),
        E::Sub { left, right, .. } => eval(left) - eval(right),
        E::Mul { left, right, .. } => eval(left) * eval(right),
        E::Div { left, right, .. } => eval(left) / eval(right),
        E::Paren(inner) => eval(inner),
        E::Num(text) => text.parse().unwrap(),
    }
}

let e = calc::ast::parse("1 + 2 * (3 - 4)").unwrap();
assert_eq!(eval(&e), -1.0);

let error = calc::ast::parse("1 + * 2").unwrap_err();
assert_eq!(error.at, 4);
assert_eq!(calc::expected(&error), ["Num", "LParen"]);
```

### An ambiguous grammar

Without priorities the grammar is ambiguous, and a GLR parser returns
every reading:

```grammr
E: E '+' E | Num;

terminals
Num: /\d+/;
Plus: '+';
```

```rust
let mut forest = amb::parse_forest("1+2+3").unwrap();
assert_eq!(forest.solutions(), 2); // (1+2)+3 and 1+(2+3)

let second = amb::ast::build(&mut forest, "1+2+3", 1); // the AST of one reading
let first = amb::ast::parse("1+2+3").unwrap();         // or the first, without the forest
```

## Performance

The same generated ledger of 10,000 claims, read as
[cola](https://github.com/a1v0lut10n/colap) (5.1 MB) and as JSON
(3.5 MB). Apple M4 Pro, release profile, best of 25 rounds, one
session:

| Format | Parser | Builds | ms | MB/s |
|---|---|---|---|---|
| cola | colap 0.5.0 (generated by Rustemo 0.9.1) | AST | 438.6 | 11.7 |
| cola | **grammr**, LR | AST | 25.9 | 198.6 |
| cola | **grammr**, GLR | AST | 32.5 | 158.4 |
| JSON | Rustemo 0.9.1 (its JSON example grammar) | AST | 152.9 | 23.0 |
| JSON | **grammr**, LR | AST | 19.7 | 178.4 |
| JSON | **grammr**, GLR | AST | 22.6 | 156.1 |
| JSON | `serde_json` | `Value` | 7.4 | 475.9 |

How to read it:

- The grammars are the same files for both generators. grammr's
  parsers are about 17 times as fast on cola and about 8 times on
  JSON.
- The ASTs are not identical work: grammr's borrows its text from
  the input, Rustemo's default actions copy each piece into a
  `String`. Both carry spans.
- Neither grammar has a conflict, so the GLR rows show what the GLR
  driver costs where an LR parser would do.
- `serde_json` is a hand-written parser for one format and builds a
  different tree; it is there as the yardstick, 2.7 times ahead.

The harness is in [`bench/`](bench/README.md); every recorded run, and
what each change bought, is in
[`docs/reference/benchmarks.md`](docs/reference/benchmarks.md). Why
Rustemo's parsers are where they are is in
[`docs/analysis/2026-12-03-rustemo-performance-baseline.md`](docs/analysis/2026-12-03-rustemo-performance-baseline.md).

## Installation

### Prerequisites

- Rust 1.85 or newer (edition 2024) — install via [rustup](https://rustup.rs/)

### Installing

```bash
cargo install grammr                          # the `grammr` command
cargo install grammr --features constraints   # that reads a `constraints` section too
```

One crate, [`grammr`](https://crates.io/crates/grammr), is the
command, the generator as a library and the highlighter. A generated
parser does not depend on it.

The feature `constraints` is off by default: it brings in
[claimr](https://crates.io/crates/claimr), which a grammar without
the section has no use for. Without it a grammar that has the
section is refused, not read without it.

### Building from source

```bash
git clone https://github.com/a1v0lut10n/grammr.git
cd grammr
cargo build --release
cargo test
```

## Usage

### On the command line

```bash
grammr src/calc.grammr                 # writes src/calc.rs beside the grammar
grammr --glr src/amb.grammr            # a GLR parser, for a grammar with conflicts
grammr src/                            # every *.grammr file in src/ and below
grammr -o - src/calc.grammr            # to standard output
grammr --out-dir generated src/        # the parsers into one directory
grammr --check src/                    # generate nothing: report on each grammar
```

The generated file is a module: `mod calc;` and it is in use. It can
be checked in, and the crate then needs grammr neither to build nor
to run. A file that grammr did not generate is never overwritten.

A parser that is checked in can fall behind its grammar. It carries
the grammar's fingerprint, so a test in the crate can tell:

```rust
#[test]
fn the_parser_is_the_grammars() {
    // FNV-1a, 64 bits, carriage returns left out.
    let grammar = include_str!("calc.grammr").bytes().filter(|&b| b != b'\r');
    let fingerprint = grammar.fold(0xcbf2_9ce4_8422_2325, |hash: u64, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    assert_eq!(calc::GRAMMAR_FINGERPRINT, fingerprint, "run grammr again");
}
```

`--check` says what grammr makes of a grammar (the sizes of the lexer
and the table, conflicts, lexer modes):

```text
calc.grammr: 7 terminals, 1 nonterminals, 6 productions; lexer: 117 states, 78 classes, 18976 bytes; table: 14 states, 0 conflicts; modes: 3, 18770 bytes, relex after 0 of 32 reducing entries; GLR: 0 entries of several actions
```

Errors are GCC-style, `file:line:column: error: message`, and the
exit code is 1:

```text
calc.grammr:2:2: error: syntax error: `;`, expected Terminals, Name, Annotation or end of input
amb.grammr: error: 1 conflicts:
  state 4 on Plus: shift to 3; reduce `E: E Plus E`; in [E: E . Plus E] [E: E Plus E .]
  an LR parser cannot be made of this grammar as it is: resolve the conflicts in it, or generate a GLR parser (--glr)
```

### From a build script

The generator is also a library. Call it from the `build.rs` of the
crate that needs the parser, and the parser follows the grammar
without a step by hand:

```toml
[build-dependencies]
grammr = "0.2"
# For a grammar with a `constraints` section:
# grammr = { version = "0.2", features = ["constraints"] }
```

```rust
// build.rs
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=src/calc.grammr");
    let grammar = std::fs::read_to_string("src/calc.grammr").unwrap();
    // `generate_glr` for a grammar with conflicts.
    let parser = match grammr::generate::generate(&grammar) {
        Ok(parser) => parser,
        Err(error) => panic!("src/calc.grammr: {error}"),
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out.join("calc.rs"), parser).unwrap();
}
```

```rust
// src/main.rs
mod calc {
    include!(concat!(env!("OUT_DIR"), "/calc.rs"));
}
```

The crate itself gets no dependency: the generated file holds its
tables and a copy of the runtime that runs them.

### What a generated parser offers

| Function | |
|---|---|
| `ast::parse(input)` | the typed AST |
| `parse_tree(input)` | a concrete syntax tree: every token and rule, with spans |
| `parse(input, &mut actions)` | whatever your `Actions` build from tokens and reductions |
| `recognize(input)` | nothing: is the input in the language? |
| `expected(&error)` | the names of the terminals expected where a parse stopped |
| `GRAMMAR_FINGERPRINT` | which grammar text the parser was generated from |

A GLR parser has `parse_forest(input)` as well, with
`forest.solutions()`, `tree(&mut forest, input, index)` and
`ast::build(&mut forest, input, index)` for one reading of several;
its `ast::parse` returns the first.

## Project layout

```
grammr/
├── Cargo.toml               # the workspace
├── grammr/                  # the crate: generator, command-line tool, runtime
│   ├── build.rs             # generates the parser of the grammar language (stage 0)
│   ├── src/
│   │   ├── grammar.rs       # a grammar's text in, a Grammar out
│   │   ├── lexer.rs         # terminals to lexer tables
│   │   ├── table.rs         # LR(1) tables, conflict resolution
│   │   ├── constraints.rs   # the `constraints` section, decided by claimr (feature)
│   │   ├── constraints_off.rs   # the same without the feature: the section refused
│   │   ├── modes.rs         # the lexer mode of each parser state
│   │   ├── ast.rs           # the typed AST and the actions that build it
│   │   ├── generate.rs      # a parser as one source file
│   │   ├── main.rs          # the `grammr` command-line tool
│   │   ├── highlight.rs     # the grammar language's tokens, for editors
│   │   ├── runtime/         # what generated parsers embed a copy of
│   │   │   ├── lexer.rs     # the lexer loop
│   │   │   ├── parser.rs    # the LR driver and its tree builder
│   │   │   └── glr.rs       # the GLR driver and its forest
│   │   └── lang/
│   │       ├── grammr.grammr    # THE grammar of the language (authoritative)
│   │       └── stage0.rs        # a generated parser of it, checked in
│   ├── examples/            # bootstrap (makes stage0.rs again; seldom needed)
│   └── tests/
├── bench/                   # the benchmark harness (see bench/README.md)
└── docs/                    # documentation workflow (see docs/README.md)
    ├── reference/benchmarks.md
    └── analysis/  design/  journal/  incubation/
```

## Development

```bash
cargo build                                # also generates the parser of the grammar language
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
cargo test -p grammr --features constraints       # with the `constraints` section
cargo test -p grammr --no-default-features        # the highlighter and the runtime alone
cargo run --release -p grammr-bench -- --grammr   # grammr's generated parsers, timed
cargo run --release -p grammr-bench -- --tables   # what a parse reads of a parser's tables
```

To change the grammar language: edit
`grammr/src/lang/grammr.grammr` and the reader in
`grammr/src/grammar.rs`. The build generates the parser
again; nothing is done by hand.

A change that claims to make parsers faster comes with a measurement
from the benchmark harness.

Documentation, decision records, and the development journal follow the
aivolution documentation workflow — see [`docs/README.md`](docs/README.md).
Branches are named `<type>/GRM-NNNN-short-name`; `docs/NEXT-TICKET` holds
the next free ticket number.

## Acknowledgments

grammr is based on [Rustemo](https://github.com/igordejanovic/rustemo),
Copyright 2022 Igor Dejanović, licensed `Apache-2.0 OR MIT` and used here
under the Apache License 2.0.

## License

This project is licensed under the [Apache License 2.0](LICENSE).

Copyright 2026 Hans Van Wesenbeeck (hvw@aivolution.ch)

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this work by you, as defined in the Apache-2.0
license (Section 5), shall be licensed as above, without any additional
terms or conditions.

## Contributing

Contributions are welcome — open a Pull Request:

1. Fork the repository
2. Create your feature branch (`git checkout -b feature/GRM-NNNN-amazing-feature`)
3. Commit your changes
4. Push to the branch and open a Pull Request
