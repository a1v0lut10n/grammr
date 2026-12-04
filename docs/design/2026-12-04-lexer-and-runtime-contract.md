---
date: 2026-12-04
type: design
status: accepted
components: []
aspects: []
tags: [lexer, runtime, performance, GRM-0004]
---

# The lexer and the runtime contract of generated parsers

## Context

grammr exists to generate fast parsers. The measurements of 2026-12-04
(`docs/reference/benchmarks.md`) say where a rustemo-generated parser
loses its time, and the reading of rustemo's source
(`docs/analysis/2026-12-03-rustemo-performance-baseline.md`) says why:

- On identical JSON text rustemo takes 17.5 times as long as serde_json.
  Per parser step it allocates (the action lookup and the expected-token
  list each return a `Vec`, the lexer returns a boxed iterator), tries
  the expected regex terminals one at a time, and recognises the
  lookahead again after every reduction.
- A `Layout` rule costs colap 42% of its parse time, because rustemo runs
  a nested parser for each run of whitespace. The same whitespace is free
  when the lexer skips it.
- Source spans cost colap 9%, because every stack entry carries two
  positions with line and column, computed eagerly per candidate token.

Two things rustemo does are worth keeping. Lexing is context-aware (only
the terminals the current LR state can accept are tried), which is what
lets claimr use `<`, `>` and `.` in two roles each without conflicts. And
semantic actions are plain functions in an actions file the user owns.

This record fixes the contract between generated code and the `grammr`
runtime crate: what a token is, how the lexer is driven, how layout is
handled, what a parser step may cost, and what is stored per stack entry.
It covers the LR driver and states what the GLR driver will need from the
same lexer. It does not cover the table-construction algorithm, the GLR
driver itself, error recovery, or the grammar notation.

## Decision

### 1. One deterministic automaton per lexer mode, built at generation time

For every LR state the generator computes the set of terminals the state
can accept. States with the same set share a *lexer mode*. For each mode
the generator builds one deterministic automaton over bytes that
recognises all of the mode's terminals at once, and emits it as static
tables: a 256-entry byte-class map, a transition table indexed by state
and class, and an accept table giving the terminal for each accepting
state.

The automaton for a mode is the product of one leftmost-first automaton
per terminal, so each pattern keeps the meaning the regex crate gives it
(lazy quantifiers and alternation order included). The spike of
2026-12-04 found this agrees with rustemo's lexer everywhere it was
compared (`docs/analysis/2026-12-04-lexer-mode-automaton-spike.md`).

Which terminal wins when several match follows rustemo's rule as it
actually is: the highest priority; within it a string terminal over any
regex, however long the regex match, and the longer string over the
shorter; among regexes the longest match; then grammar order. The rule
is compiled into the accept table, apart from one comparison the lexer
loop makes at accepting states. A tie the rule cannot break is a
generation-time error for LR and a multi-token accept state for GLR.

Whether to keep "a string terminal beats a longer regex match" is open
(question 5): it is what makes `trueish` lex as `true` then `ish` where
both a keyword and an identifier are expected.

The runtime's lexer is one loop over bytes. It has no regex engine and no
dependency on one; the regex crates are dependencies of the generator
only.

### 2. Layout is recognised by the lexer

Layout (whitespace, comments) is compiled into every mode's automaton as
a skip: on reaching a layout accept, the lexer notes the position and
continues from the start state. The parser never sees layout and no
nested parser runs.

This requires the layout language to be regular. The generator checks the
grammar's `Layout` rule: if it reduces to a regular expression (no
recursion other than repetition), it is compiled as above. If it does not
(nested block comments), the generator reports it and offers one
supported escape: a declared nesting-delimiter pair handled by a counter
in the lexer loop. A general non-regular layout grammar is not supported
in the first version.

### 3. A token is recognised once

A token is `{ kind: u16, start: u32, end: u32 }`, twelve bytes, and is
recognised once per input position in the common case. Because lexing is
context-aware and a reduction changes the state, this needs an argument:
after reducing on lookahead *t*, the new state has its own mode, and that
mode might tokenise the same position differently.

The generator settles it statically. For every reduction on lookahead *t*
leading from a state in mode *m* to a state in mode *m'*, it checks that
*m'* recognises *t* at that position exactly as *m* did: no terminal that
is in *m'* and not in *m* can win over *t* on any input where *t* won.
That is a property of the two automata and is decidable from them.

- Where it holds, which is expected to be nearly everywhere, the
  lookahead is kept across the reduction.
- Where it does not hold, the generator emits a re-lex for that
  transition only, and reports the pair of terminals as a lexical
  context instability, since it is usually a grammar smell.

The driver therefore lexes when it shifts, and otherwise only on
transitions the generator marked.

### 4. Positions are byte offsets; line and column are computed on demand

Tokens and stack entries hold `u32` byte offsets, which limits an input
to 4 GiB. Every stack entry carries its span (`start`, `end`: eight
bytes), always: there is no location-info switch. Line and column are
not tracked during the parse. They come from a line index built from the
input the first time a location is asked for (an error, or an action
that wants one).

### 5. A parser step does no allocation and no dynamic dispatch

- An action is a packed `u16` (two tag bits for shift, reduce, accept,
  error; the rest a state or production number), looked up in static
  tables by `(state, terminal)`. Production length and left-hand side
  come from a static per-production table.
- The lookup is a plain inlinable function over statics. The driver is
  generic over a zero-sized grammar type whose associated constants are
  the tables, so each generated parser gets its own monomorphised loop.
  No trait objects, no function-pointer tables.
- The table *layout* (dense, row-displacement, default reductions) is
  not fixed here. It is chosen per grammar by the generator behind the
  lookup function, on measurement.
- States that can only reduce by one production do so without a
  lookahead, so no token is recognised for them.
- The stacks are three parallel vectors (states `u16`, spans, values),
  reused across parses of the same parser instance. A reduction pops in
  place; nothing is split off into a new vector.

### 6. Values: borrowed text, one enum per grammar, safe code first

- A terminal's value is the `&'i str` slice of the input. Generated
  default actions keep slices; converting to an owned `String` is the
  user's choice in the actions file.
- The value stack holds one generated enum per grammar, as rustemo's
  does. Reductions pop values in reverse and match them; the mismatch
  arm is unreachable by construction.
- The first version keeps `#![forbid(unsafe_code)]` in the runtime and
  in generated code. An untagged value stack and unchecked table access
  are possible later optimisations; each needs a benchmark that shows
  what the safe version costs before it is considered.

### 7. What the GLR driver gets from the same lexer

Recognition is a pure function of `(mode, position)`. The GLR driver,
whose heads at one position may be in different modes, keeps a small
per-position cache indexed by mode. Lexical ambiguity reaches it as the
multi-token accept states of decision 1. Nothing else about GLR is
decided here.

### 8. Scope of the first version

Input is one contiguous `&str`. No streaming, no incremental reparsing.
Errors report the byte offset and the terminals the state accepts,
computed when the error occurs; the input is never copied into an error.
Terminal patterns must be regular: no backreferences or lookaround, so
rustemo's `fancy_regex` option is not carried over. `\b` is read as the
ASCII word boundary.

## Acceptance

The design is judged on the harness, on the machine of the recorded
baseline, 10,000 claims, with spans on:

| Measure | Baseline (rustemo) | Target |
|---|---|---|
| JSON ledger, AST | 149.4 ms | at most 26 ms (3 times serde_json) |
| cola ledger, AST, colap's grammar | 431.1 ms | at most 74 ms (serde_yaml parity) |
| cola: indented against compact text | 1.7 times | within 5% |
| Heap allocations per token, excluding AST nodes | several | zero |

The stretch targets are toml parity for cola (34 ms) and serde_json
parity for JSON (8.5 ms). Missing a target is a finding to explain, not a
reason to drop a safety property silently.

## Alternatives considered

- **Patch rustemo's runtime.** Its traits return `Vec` from the action
  and expected-token lookups and a boxed iterator from the lexer. Fixing
  that changes every signature generated code depends on, so it is a new
  contract either way, and upstream's design goals differ.
- **A context-free lexer** (one automaton for the whole grammar, as with
  a separate lexer generator). Simplest and fastest, and it removes the
  question decision 3 answers. Rejected because claimr's and colap's
  grammars rely on the state to tell token roles apart, and because one
  automaton per mode costs nothing at parse time. A grammar with a
  single mode gets exactly this.
- **Scannerless parsing.** Rejected: the literature reports its overhead
  dominating the gains of better GLR algorithms, and it moves lexical
  disambiguation into the parser, where it is expensive.
- **A regex engine at parse time** (deserialising automata built by a
  regex crate). Rejected: it puts a large dependency and an opaque inner
  loop into every generated parser, where the inner loop is the product.
- **Keeping the `Layout` rule as a grammar parsed by a nested parser.**
  Rejected on the measurement: 42% of colap's parse time.
- **Tracking line and column during the parse.** Rejected: it is paid
  per token for a value read on errors, and widens every stack entry.
- **An untagged value stack from the start.** Deferred, not rejected:
  there is no measurement yet of what the tag checks cost once the
  allocations are gone.

## Consequences

- The runtime crate becomes small: a lexer loop, a driver, the stacks, a
  line index and error types. Most of the work moves into the generator
  (mode computation, automaton construction, the stability check of
  decision 3, table layout).
- Generated parsers do not run on rustemo's runtime, and actions files
  written for rustemo need changes where they take `Context` or owned
  token values. Porting claimr and colap is a migration, not a rebuild.
- Grammars whose terminals or layout are not regular are rejected with a
  diagnostic where rustemo accepted them. Known cases to check: nested
  comments in a `Layout` rule (rustemo's own grammar has one), and
  the lookaround patterns of rustemo's C example grammar. Lazy
  quantifiers such as colap's block string `"""(?s:.*?)"""` are not a
  problem (open question 1).
- The generator gains a new class of diagnostics, lexical context
  instabilities, that no rustemo user has seen before.
- Inputs over 4 GiB are not supported.

## Open questions

1. **Lazy quantifiers and alternation order.** Answered by the spike of
   2026-12-04: the product of per-terminal leftmost-first automata
   reproduces rustemo's selection, lazy patterns included, with no
   blow-up in states on four grammars. See decision 1.
2. **How often decision 3's check fails** on real grammars (claimr,
   colap, rustemo's C grammar). If it fails often, the per-transition
   re-lex is still correct but the design loses some of its benefit.
3. **Number of modes and table size** for a large grammar. Modes could
   be merged where their automata are compatible; whether that is needed
   is a measurement.
4. **AST allocation.** `Box` per node as rustemo does, or an arena. Not
   part of the per-token contract, and likely the next cost once the
   contract is in place.
5. **Keywords against identifiers.** Keep rustemo's rule that a string
   terminal beats a longer regex match, or let the longest match win
   and give keywords their boundary some other way. Keeping it means
   ported grammars lex as before; changing it removes a known wart.
6. **Trailing context.** rustemo's C example grammar uses lookahead and
   lookbehind to end numeric literals at a word boundary. Those are
   excluded by decision 8. A one-character trailing context would cover
   the case and fits an automaton lexer; whether to offer it is open.

## Links

- `docs/reference/benchmarks.md`: the baseline and the cola cost factors
- `docs/analysis/2026-12-03-rustemo-performance-baseline.md`
- `docs/analysis/2026-12-03-parser-performance-research-landscape.md`
- `docs/analysis/2026-12-04-lexer-mode-automaton-spike.md`: the spike
  behind decision 1
- `docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`:
  the `regular(Layout)` contract proposed there is decision 2's check
