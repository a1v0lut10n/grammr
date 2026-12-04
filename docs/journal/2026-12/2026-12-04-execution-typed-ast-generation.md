---
date: 2026-12-04
type: journal
components: []
aspects: []
design: docs/design/2026-12-04-typed-ast-inference.md
---

# Typed AST generation, and the acceptance targets met (GRM-0012)

- **When:** 2026-12-04 18:23:52

## Context

After GRM-0011 a generated parser recognised the ledgers in 20.3 ms
(cola) and 14.9 ms (JSON), but built only a concrete syntax tree, which
is not what the rustemo baselines build. The project owner chose typed
AST generation as the next step: it makes the rows comparable and
settles the acceptance targets of the lexer and runtime contract.

## Details

Decided (design record, accepted): the rules by which a grammar's rules
become Rust types. Following rustemo where a user would notice, except:
text is borrowed (`&'i str`, already decided in the runtime contract),
`item*` is a `Vec` and not an `Option` of one, and a `Box` goes only
where a type would hold itself. Structs and variants with fields carry
their span. Not decided: an editable actions file.

Built:

- `grammr-compiler/src/ast.rs`: the inference (`Ast::infer`) and the
  emitter of the module `ast` of a generated parser: the types, a
  `Slot` enum for the value stack with a variant per type, the actions
  (`Builder`), and `ast::parse`. Safe code; the mismatch arm of a
  reduction is `unreachable!`.
- Bench: `--grammr` gains an AST row per ledger. The AST is read back
  and must hold the ledger's claims, fields and sum of weights.

Verified:

- All 77 grammars of the sibling checkouts that grammr generates a
  parser for compile with their `ast` module, warnings denied (run by
  hand; 75 at the first attempt, the other two needed an `allow` for
  an unused macro).
- A grammar with rules named `Option`, `Box`, `Vec`, `Self` and
  fields named like keywords compiles.
- The standalone compile test builds and prints typed trees: the
  calculator, JSON with accented text, and a grammar with every shape
  of the notation.
- Eight tests of the inference itself.

Measured (Apple M4 Pro, 10,000 claims, release; grammr best of 25,
baselines best of 15, one session):

| Ledger | grammr AST | Target | rustemo AST | serde_json |
|---|---|---|---|---|
| cola | 26.2 ms | 74 ms | 453.5 ms | |
| JSON | 19.0 ms | 26 ms | 159.1 ms | 8.5 ms |

- Both acceptance targets are met.
- The ASTs differ: grammr's borrows text, rustemo's default actions
  copy it. What copying would add was not measured.
- An AST costs 6 ms (cola) and 4 ms (JSON) over recognising.

Not in this slice: an actions file the client can edit, `@vec` on
hand-written list rules, better names for groups (`item_g1`).

## Links

- `docs/reference/benchmarks.md`, section "grammr's typed ASTs"
- `docs/design/2026-12-04-lexer-and-runtime-contract.md`
- PR #14 (GRM-0011, merge commit `32cebf5`)
