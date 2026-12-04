---
date: 2026-12-04
type: design
status: accepted
components: []
aspects: []
tags: [glr, runtime, actions, forest, GRM-0015]
---

# A GLR parser calls the actions while it has one head

## Context

The GLR record (`2026-12-04-glr-parsers.md`) made the forest the
result of a GLR parse and had values built from a chosen tree
afterwards (decision 5). It rejected calling the client's actions
while parsing in the form Elkhound and Bison have it, with a merge
callback for ambiguity: actions would run for readings that die, and a
typed AST has no natural merge.

Since GRM-0014 the driver is an LR driver while it has one head, and
measurement then showed where a GLR parser's AST spends its time: the
forest took 31 ms for the cola ledger and the walk that builds the AST
from it another 25 ms, against 26 ms for the LR parser's AST in all. A
grammar that needs GLR in one corner paid for a forest and a second
pass everywhere.

The forces: most of what a GLR parser reads can be read in one way,
and there the value could be built as an LR parser builds it; but a
caller of a GLR parser must still be able to get every tree where
there are several, and nothing should be asked of the client's actions
that LR does not ask.

## Decision

1. **While there is one head, it calls the actions** as the LR driver
   does and keeps their values on its stack. It makes no forest there.
2. **Where the graph takes over, the values become leaves of the
   forest**: a node that stands for a value already built, kept beside
   the forest by number. The graph builds its forest over them. No
   action is called while there are several heads, so none runs for a
   reading that dies there.
3. **When the heads are one again, values come back out of the
   forest, late and only if there is one way.** What the graph left on
   the stack is built when the head comes to reduce it, if everything
   under it derives its span in one way. Nodes below the current
   position can no longer gain a way, so that is known then.
4. **From the first part that has several trees, the rest of the
   input goes to the forest.** The input then has several trees (or is
   not a sentence), and which one is wanted is the caller's to say
   after the parse; no merge is asked of the actions.
5. **The result says which**: `Parsed::One(value)` if the input has
   exactly one tree, `Parsed::Many(trees)` if it has more, from which
   the tree numbered `i` is built. Values built while parsing are in
   every tree that holds them, so building from `Many` clones them
   (`Value: Clone`).
6. **This is beside the forest, not instead of it.** `parse` still
   returns the forest alone and `Forest::build` builds from it; that
   is decision 5 of the GLR record, which stands. `parse_with` is the
   new way in, and a generated GLR parser's `ast::parse` uses it,
   with the meaning it had: the first tree.
7. **What the actions may rely on is less than under LR**: children
   are built before their parents; the calls are otherwise not in the
   order of the input (what the graph left is built after what follows
   it). Actions that keep something are to be the same object for the
   parse and for building from `Many`.

## Alternatives considered

- **Try it as an LR parser, and start again with the forest at the
  first entry of several actions.** Simple, and the common case is as
  fast. An input that needs the graph once, anywhere, pays for two
  parses and gains nothing; the actions run twice.
- **Build a value from the forest as soon as the heads are one
  again**, not when the head reduces it. The same work when it is
  reduced; wasted when the head dies or the part is below a node of
  the stack that still has two edges. Late building needs no pass of
  its own.
- **A merge callback** (Elkhound, Bison): rejected in the GLR record,
  and still. Decision 4 gets the same speed for input with one tree
  without it.
- **Values in the forest by taking, not cloning, in `Many`.** A
  value built while parsing is shared by the trees that hold it; a
  tree could then be built once only. `Clone` on the value is the
  smaller demand: the generated AST has it.

## Consequences

- A GLR parser's AST costs 1.2 to 1.3 times the LR parser's on
  grammars without conflicts (cola 33.1 ms against 25.7; JSON 23.4
  against 19.2; 10,000 claims, Apple M4 Pro). It was 2.1 times.
- **Input that needs the graph all the time is slower than before**,
  8% in the one case measured: values go into the forest as leaves
  and are built out of it at every turn. Input that needs it now and
  then keeps most of the gain (18.1 ms against 24.7 with one statement
  in 98 not LR).
- An ambiguity early in the input gains nothing: everything after it
  is forest. One at the end loses nothing.
- The driver has two loops for one head, with and without actions.
  They are to be kept alike by hand.
- The generated AST's stack value (`Slot`) derives `Clone`.
- Actions run for input that turns out not to be a sentence, as with
  the LR driver.

## Links

- `docs/design/2026-12-04-glr-parsers.md` (decision 5, and the
  alternative "calling the client's actions while parsing")
- `docs/design/2026-12-04-typed-ast-inference.md`
- `docs/reference/benchmarks.md`, section "A GLR parser's AST, built
  while parsing"
- McPeak and Necula, "Elkhound: a fast, practical GLR parser
  generator", CC 2004
