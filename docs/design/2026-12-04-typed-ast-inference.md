---
date: 2026-12-04
type: design
status: accepted
components: []
aspects: []
tags: [ast, generated-code, inference, GRM-0012]
---

# The typed AST a grammar stands for

## Context

A generated parser should hand its client a tree of Rust types that
follow the grammar, without the client writing them. rustemo does this:
it infers types from the rules and generates an actions file the user
may edit. grammr's lexer and runtime contract (decision 6) already
fixed three things: a terminal's value is a `&'i str` slice of the
input, the value stack holds one generated enum per grammar, and the
code is safe. What remained open is which type each rule gets.

Two forces. Grammars written for rustemo should give trees a rustemo
user recognises. And the tree is built once per parse on the hot path,
so a type that costs an allocation or an indirection the grammar does
not ask for is a cost on every client.

## Decision

Types are inferred from the grammar by these rules, and emitted with
the actions that build them as the module `ast` of a generated parser.

1. **A terminal with a pattern is the text it matched**, `&'i str`. A
   terminal that is a fixed string is nothing: it has no field, no
   variant payload. A rule whose one production holds only such
   terminals is nothing too.
2. **`item+` and `item*` are `Vec<T>`**, empty for no items. `item*`
   is not an `Option` of a vector. A repetition of something that is
   nothing is nothing: how many there were is not kept.
3. **`item?` is `Option<T>`**, or `bool` where the item is nothing.
   `name?=Symbol` is a `bool`: whether it matched.
4. **A rule of one production that holds one unnamed thing is that
   thing.** A type alias of the rule's name is emitted for it.
5. **A rule of one production that holds more, or one named thing, is
   a struct**: a field per thing, named by `name=` or after the symbol
   (plural for a repetition), numbered where a name repeats.
6. **A rule of several productions is an enum**, a variant per
   production: a unit variant if it holds nothing, `Variant(T)` for one
   unnamed thing, a variant with fields otherwise. A variant is named
   by the production's `{Kind}`, else by its symbol if it has one
   symbol, else `C<n>` by position.
7. **A rule with an empty production is an `Option`** of what its other
   productions make it (a `bool` if they make it nothing).
8. **Spans.** A struct and a variant with fields carry `span: Span`,
   the bytes they cover. A token's span is where its slice lies in the
   input. Unit and one-thing variants carry none of their own.
9. **A `Box` goes where a type would hold itself and nowhere else.** A
   walk over the types from the start rule boxes the field at which it
   meets a type it is inside of. A `Vec` is a pointer already and is
   never boxed.
10. **A type has the lifetime `'i` only if it holds text.**
11. **Names never break the generated code.** A rule named like
    something the module uses (`Option`, `Vec`, `Box`, `Span`, ...) or
    a field named like a keyword gets a trailing underscore.
12. **The layout rule and anything else the start rule does not reach
    get no type.**

## Alternatives considered

- **rustemo's rules unchanged.** `item*` as `Option<Vec<T>>` makes
  every client unwrap an option that says nothing an empty vector does
  not; a boxed element in a vector (`Vec<Box<Value>>`, which rustemo
  emits for JSON arrays) is an allocation per element the grammar does
  not need. Compatibility of the trees was judged worth less than both.
- **Owned `String` for terminals**, as rustemo's default actions.
  Decided against in the runtime contract; a client that needs owned
  text converts where it needs it.
- **A span on every node**, enum variants and tokens included. A
  token's slice already locates it, and a span in every variant grows
  every enum for clients that mostly match on them.
- **An editable actions file** generated once and preserved, as
  rustemo's. It is what lets a rustemo user change one type by hand,
  and it is a second file whose upkeep the generator must manage. Not
  in this decision either way: the client's own `Actions` cover the
  case meanwhile.
- **Boxing by solving the types as rational trees in claimr** (the
  incubation note's use 4). The walk used here is enough to put a box
  on every cycle; whether it puts the fewest is not shown.

## Consequences

- A grammar written for rustemo gives a tree of the same shape with
  three visible differences: borrowed text, `Vec` for `item*`, fewer
  boxes. Actions written against rustemo's types need changing there.
- Changing a grammar changes the types: a rule that gains a second
  thing turns from an alias into a struct. That is rustemo's behaviour
  too; `name=` and `{Kind}` are the means to pin names.
- Hand-written list rules (`A: A B | B`) become recursive enums.
  rustemo reads `@vec` on such a rule; grammr does not yet.
- Counts of fixed text (`';'+`) and the span of a unit variant are not
  in the tree. A client that needs them names the element or uses the
  concrete syntax tree.
- Measured at acceptance (10,000 claims, Apple M4 Pro): cola AST
  26.2 ms, JSON AST 19.0 ms, against the contract's targets of 74 and
  26 ms.

## Links

- `docs/design/2026-12-04-lexer-and-runtime-contract.md` (decision 6,
  acceptance)
- `docs/design/2026-12-04-self-contained-generated-parsers.md`
- `docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`
  (use 4)
- `docs/reference/benchmarks.md`, section "grammr's typed ASTs"
- rustemo's inference: `rustemo-compiler/src/grammar/types/mod.rs`
