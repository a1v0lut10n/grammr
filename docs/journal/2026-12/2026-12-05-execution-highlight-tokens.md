---
date: 2026-12-05
type: journal
components: []
aspects: []
meta-impact:
  note: "grammr exposes the tokens of its grammar language for editors: `grammr::highlight::line_tokens(line, LineState) -> (Vec<Token>, LineState)`, in the runtime crate (std only), after the pattern of `claimr::highlight` and `colap::highlight`. aicogito can map its `TokenKind`s onto editor styles for `.grammr` files and for markdown fences tagged `grammr`; grammr is not on crates.io yet, so that needs a path or git dependency until it is."
---

# The grammar language's tokens, for editors (GRM-0021)

- **When:** 2026-12-05 00:20:47

## Context

colap and claimr each expose an error-tolerant lexer of their language
(`highlight::line_tokens`), which aicogito maps onto its editor
styles. The project owner asked for the same in grammr, to show in
the grammar snippets of the README.

## Details

Built: `grammr/src/highlight.rs`.

- `line_tokens(line, state)` gives the tokens of one line, as byte
  ranges with a kind, and the state the next line starts in. The
  state holds what lines before left open: how many `/* */` comments
  (they nest), whether inside the braces of a rule or an alternative,
  whether inside a rule.
- The kinds: `Comment`, `Keyword`, `Definition`, `Name`, `Field`,
  `String`, `Regex`, `Annotation`, `Modifier`, `Kind`, `Number`,
  `Boolean`, `Operator`, `Punctuation`.
- It never fails: what is not of the language is passed over.
- It is in the runtime crate, which uses nothing but `std`, so an
  editor does not build the generator for it. It is not among the
  sources a generated parser embeds.
- Inside a block comment it follows the language's own lexing: a `//`
  where a word starts hides the rest of the line, and inside a word it
  is no comment.

The README's two grammar snippets are fenced as `grammr`. GitHub does
not know the tag and shows them plain, as it does claimr's.

Verified: unit tests per construct; and
`grammr-compiler/tests/highlight.rs`, on the language's own grammar
and the cola and JSON grammars of the bench: every character that is
not white space is of a token, nothing is left open at the end, and
what the lexer calls a definition is the generator's list of rules
and terminals, in order.

Not done: the aicogito side (the mapping onto its styles, for
`.grammr` files and `grammr` fences, and a dependency on the crate,
which is not published).

## Links

- `grammr/src/highlight.rs`, `grammr-compiler/tests/highlight.rs`
- claimr `src/highlight.rs` (CLM-0009), colap `src/highlight.rs`
- aicogito `crates/aicogito-editor-core/src/syntax.rs` (`mod lexical`)
