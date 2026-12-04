---
date: 2026-12-04
type: design
status: accepted
components: []
aspects: []
tags: [glr, rnglr, runtime, forest, GRM-0013]
---

# GLR parsers: RNGLR over the LR tables, with a forest as the result

## Context

grammr is to generate LR and GLR parsers. Until now a grammar whose LR
table has a conflict was refused: 21 of the grammars in the sibling
checkouts that get as far as lexer modes, some ambiguous, some merely
not LR(1). The lexer and runtime contract left one thing settled for
GLR (decision 7: a head lexes in the mode of its state) and the rest
open.

The forces. rustemo's GLR parser is RNGLR and its users' grammars and
expectations follow from that. The research analysis found GLR the
fastest of the general algorithms and RNGLR within 15% of its
variants, so the algorithm is not where speed is to be had: the data
structures are, and the deterministic stretches. And grammr's lexer has
no token stream to hand a textbook GLR parser: what the next token is
depends on the state.

## Decision

1. **The algorithm is RNGLR** (Scott and Johnstone 2006). The table
   builder adds right-nulled reductions: an item reduces, by the
   symbols before its dot, as soon as what follows the dot can derive
   nothing. The automaton is the LR one; only the action entries
   differ, and an entry may hold several actions.
2. **Asking for GLR is explicit.** `generate` makes an LR parser and
   refuses a grammar with conflicts, listing them; `generate_glr` makes
   a GLR parser. A conflict nobody intended does not turn a parser
   into a GLR parser unnoticed.
3. **Priority and associativity still decide** conflicts in a GLR
   table; the preferences that only break ties for LR (shift over an
   empty reduction, a non-empty reduction over an empty one) are off.
   These are rustemo's GLR settings.
4. **A head lexes for itself**, in the mode of its state. So a level of
   the stack is a byte position, not a token count; levels still to do
   are kept in order of position, and a shift leads to the level where
   the head's token ends. Nothing is kept across a reduction: the node
   reduced into lexes in its own mode, which by the lex-once check of
   the modes is the same token wherever that check holds, and the
   right one where it does not.
5. **The result is a forest**: every tree, sharing what trees share. A
   node is a token or a nonterminal over a span with the ways it
   derives it. From a forest: how many trees, how many ambiguous
   nodes, and tree number `i` built by any `Actions`, which is how the
   concrete syntax tree and the typed AST come out of a GLR parse.
   Building walks the forest with an explicit stack: a list of twenty
   thousand items is twenty thousand deep.
6. **What the parser did not visit is still in the trees.** A
   right-nulled reduction leaves a production's last symbols
   unvisited. The tables say by which productions each nonterminal
   derives nothing and in how many ways; counting and building take
   every way into account.
7. **Spans are the LR driver's**: what derives nothing is where the
   lookahead starts. On a grammar without conflicts the GLR parser's
   one tree equals the LR parser's, node for node.
8. **Stack and forest are flat vectors** of records that refer to each
   other by index. No reference counting, no graph library. Safe code.
9. **Only GLR parsers carry the GLR driver.** It is a third module of
   the runtime (`glr`), embedded when the grammar is generated as GLR.

## Alternatives considered

- **Falling back to GLR automatically** when the LR table has
  conflicts. Convenient, and it hides the one message a grammar author
  most needs: that the grammar is not what they thought. Rejected.
- **Tomita's algorithm on plain LR tables with Rekers' repair**
  (re-reducing through new edges). Needs no change to the tables, at
  the price of searching for the reductions an edge reopens. RNGLR was
  kept because rustemo's grammars and tests are a ready check against
  it.
- **GLL or Earley.** Not LR: the tables, the lexer modes and the LR
  driver's fast path would not be shared.
- **A token stream first, GLR over it.** Would need one mode for all
  terminals, giving up the context-aware lexing the contract is built
  on.
- **Calling the client's actions while parsing**, with a merge callback
  for ambiguity (Elkhound, Bison). No forest to build and walk; but
  actions then run for readings that die, and a typed AST has no
  natural merge. Building from a chosen tree afterwards keeps `Actions`
  what it is for LR.
- **Elkhound's hybrid, LR while there is one head, from the start.**
  It is where the speed is (see Consequences) and was left out of this
  decision only to get a driver whose results could be checked first.
  The result being a forest in either mode is what keeps it open.

## Consequences

- Grammars with conflicts get a parser. In the sibling checkouts: 98
  generate as GLR, 21 of which could not be generated before.
- **The GLR driver is about three times slower than the LR driver
  where the grammar is deterministic** (cola: forest 66.4 ms against
  syntax tree 22.4 ms; JSON 54.0 against 16.5 ms; 10,000 claims, Apple
  M4 Pro), and nearly four times for an AST, built in a second pass.
  A grammar that needs GLR in one corner pays this everywhere. The fix
  is the hybrid above; it is the next piece of work, not a possibility.
- **Lexical ambiguity is not explored.** A head gets the one token its
  mode selects. Two terminals matching the same text at the same place
  are not both tried, which rustemo's GLR does. It needs the lexer's
  accept states to carry more than one terminal (contract, decision 1).
- **A grammar with a cycle** (`A: A | ...`) parses, and reports
  `usize::MAX` trees where rustemo reports a finite number.
- **An error is one head's**: the one that got furthest, with what
  that head's state expects. Other heads at the same place may have
  expected other things.
- A right-nulled table has entries with several actions wherever a
  production ends in something nullable, also in a grammar without
  conflicts (cola: 4). They are not ambiguities and cost only the
  bookkeeping.

## Links

- `docs/design/2026-12-04-lexer-and-runtime-contract.md` (decisions 1
  and 7)
- `docs/design/2026-12-04-typed-ast-inference.md`
- `docs/analysis/2026-12-03-parser-performance-research-landscape.md`
  (layer 3)
- `docs/reference/benchmarks.md`, section "The GLR driver on grammars
  that do not need it"
- Scott and Johnstone, "Right nulled GLR parsers", ACM TOPLAS 28(4),
  2006, <https://doi.org/10.1145/1146809.1146810>
- rustemo's GLR parser: `rustemo/src/glr/`
