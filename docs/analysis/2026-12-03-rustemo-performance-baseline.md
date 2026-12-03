---
date: 2026-12-03
type: analysis
status: draft
related:
  - docs/analysis/2026-12-03-parser-performance-research-landscape.md
tags: [rustemo, performance, lr, glr, lexer]
---

# Where rustemo-generated parsers spend their time

**Question.** grammr starts from rustemo. Which parts of rustemo cause the
performance problems of its generated parsers, and which parts are worth
keeping?

**Short answer.** The cost is in the *runtime contract* between generated
code and the `rustemo` runtime crate, not in the grammar language or the
table algorithm. Every parser step allocates, the lexer runs again after
every reduction, tokens are recognised one regex at a time, layout is a
nested parser run, and the GLR graph is never reclaimed. None of this is
measured: rustemo has no benchmarks, and its README says "Not yet optimized
for speed so don't expect blazing performance" (`README.md:16-17`). The
grammar language, the grammar model with its desugaring, the AST type
inference and the actions-file merge are generation-time code where speed
does not matter, and they are the parts to keep.

**Read from.** Sibling checkout `rustemo` at commit `28d1360` (2026-08-14,
six commits after tag 0.9.1). All paths below are relative to it. Nothing
was built or timed; every finding is from reading code, and the ranking of
costs is a judgement until grammr has a benchmark harness. Line references
marked *(spot-checked)* were re-read directly for this analysis; the others
come from a single reading pass.

## The LR hot loop

One iteration of the driver (`rustemo/src/lr/parser.rs:342-417`) does the
following, on every shift and every reduce.

| # | What happens | Where | Cost |
|---|--------------|-------|------|
| 1 | `definition.actions(state, token)` returns `Vec<Action>`; the driver reads `[0]` | `lr/parser.rs:25,343` *(spot-checked)*; generated `Vec::from(&[...])` in `rustemo-compiler/src/generator/functions.rs:79-82` *(spot-checked)* | one heap allocation per parser step |
| 2 | `expected_token_kinds(state)` returns `Vec<(TK, bool)>` | `lr/parser.rs:27,216` | one allocation per lexer call |
| 3 | `Lexer::next_tokens` takes that `Vec` by value and returns `Box<dyn Iterator>` | `lexer.rs:40-45` *(spot-checked)*, `175-182` | two more allocations and a virtual call per candidate; the authors' TODO at `lexer.rs:29` says so |
| 4 | With `longest_match` (default on) all candidates are collected into a `Vec` | `lr/parser.rs:218-237` | another allocation; every expected regex terminal is tried |
| 5 | **The lexer runs again after every reduction** | `lr/parser.rs:391-398` *(spot-checked)*, with the TODO "This should be optimized to prevent repetitions of the same tokens recognitions" | a chain of *k* reductions before a shift costs *k*+1 full recognitions of the same token |
| 6 | `pop_states` uses `split_off` | `lr/parser.rs:95-112` | a new `Vec` per reduction to read two spans |
| 7 | Each stack item carries a full `SourceSpan` with line and column | `lr/parser.rs:41-44`, `position.rs:16-21,76-82` | wide stack entries; line/column computed eagerly, per *candidate* token (`input.rs:103-124`, `lexer.rs:140`) |

Item 5 exists for a sound reason: lexing is context-aware (only terminals
valid in the current LR state are tried), and a reduction changes the
state. The fix is to cache the recognised token per input position and
lexer context, not to drop context-awareness.

### Tables

Two styles, both behind the `Vec`-returning trait above.

- **Functions** (the default, `settings.rs:53`): one function per state
  containing a `match`, reached through a static array of function pointers
  (`generator/functions.rs:39-44,206-213`). Indirect call, no inlining, and
  an allocation for the result.
- **Arrays**: a dense three-dimensional array
  `[[[Action; MAX_ACTIONS]; TERMINAL_COUNT]; STATE_COUNT]`, padded with
  `Error`, with no row compression and no default reductions
  (`generator/arrays.rs:44-50,151-156`). `Action` carries a `usize`
  production length, so an entry is about 16 bytes.

The table algorithm itself is reasonable: LR(1) items with Pager-style
merging using Menhir's weak-compatibility test (`table/mod.rs:620-694`),
and right-nulled reductions for GLR. There is no canonical LR(1) and no
IELR(1) option.

### Lexer

- One `Lazy<Regex>` per regex terminal, each tried in turn at the current
  position (`generator/base.rs:528-530,564-577,613-615`). There is no
  combined automaton.
- Patterns are anchored by string concatenation, `concat!("^", r)`, so
  `A|B` silently becomes `^A|B`; the docs warn about it.
- The workspace builds `regex` with `default-features = false`, which
  disables the DFA engines; they probably come back through `fancy-regex`'s
  default features by Cargo feature unification. That is an inference from
  the manifests, not a verified build fact, and grammr should not depend on
  it.
- Whitespace is skipped by decoding Unicode chars on every lexer call,
  including the repeated calls after reductions (`lexer.rs:81-96`).

### Layout

A grammar with a `Layout` rule turns implicit whitespace skipping off. For
every token preceded by layout, the main lexer first tries all expected
recognisers and fails, then a **complete nested LR parse** runs from the
layout start state with its own stack, then the main lexer runs again
(`lr/parser.rs:244-259,312-324`). claimr's grammar has a `Layout` rule (for
`%` comments), so claimr pays this on most tokens.

### Building the result

The default builder keeps a `Vec<Symbol>` where `Symbol` wraps per-terminal
and per-nonterminal enums. Each reduction calls `split_off` (a new `Vec`),
pattern-matches the children to recover their types, panics on mismatch,
calls the action, and wraps the result again
(`generator/base.rs:651-910`). Regex terminals become `String` (one
allocation per content token) and recursive references become `Box`.

## The GLR driver

RNGLR (Scott and Johnstone), in `rustemo/src/glr/`.

- The graph-structured stack is a `petgraph::Graph` whose edges hold
  `Rc<Parent>` with `RefCell<Vec<Rc<SPPFTree>>>` inside (`gss.rs:19-21`
  *(spot-checked)*, `286-307,436-451`). Every forest node is an `Rc`
  allocation.
- **Nothing is ever removed** from the graph (`parser.rs:954`,
  `gss.rs:43-45`), and `pending_reductions` keeps one map entry per input
  position for the whole parse (`parser.rs:991-992,1017-1019`). Memory
  grows with input length even where the parse is deterministic.
- **There is no deterministic fast path.** A stretch of input with a single
  active head still goes through frontier maps (`BTreeMap` rebuilt per
  token, `parser.rs:168,262-263,729`), path search and forest construction.
- Reduction path search clones the whole path at every step
  (`parser.rs:782-860`), which is quadratic in production length, and
  builds a fresh forest node per path.
- Tree extraction walks the forest without memoisation
  (`gss.rs:314-322,565-594,610-631`): roughly O(n·depth) for an unambiguous
  result and worse for shared sub-forests.
- Semantic actions do not run during a GLR parse; the default builder runs
  as a second pass over the extracted tree.

## Unfinished parts of the grammar language

Relevant because grammr inherits the notation.

- Parenthesised groups are accepted by the grammar and panic in the
  builder (`grammar/builder.rs:430-433`).
- Greedy repetitions `*!`, `+!`, `?!` hit `todo!()`
  (`grammar/builder.rs:479-481` *(spot-checked)*).
- `import` is parsed and stored but nothing uses it; grammar composition is
  on rustemo's 1.0 roadmap.
- `dynamic`, `prefer`, `finish`, `nofinish` and user metadata are parsed
  and unused.
- No error recovery in either driver.

## One correctness problem that is also a design lead

Conflict resolution by numeric priority is silent. claimr hit this
directly: a shift/reduce conflict was resolved by default priorities
(10 against 0) without a report, a grammar branch became unreachable, and
the journal's conclusion was that "once productions carry priorities, a
zero-conflict report from `rcomp` means little"
(claimr `docs/journal/2026-11/2026-11-09-execution-clm-0014-list-notation.md:36-50`).
This is the opening for the constraint-based notation explored in
`docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`.

## What this implies

1. **Replace the runtime, keep the front end.** The generation-time code in
   `rustemo-compiler` (grammar parsing, desugaring, type inference, actions
   merge) can be adapted. The `rustemo` runtime crate's trait surface is
   the problem and cannot be made fast without breaking it, so grammr's
   runtime is a new design.
2. **Most of the gain needs no research.** Allocation-free stepping,
   compact or direct-coded tables, one token recognition per position and
   context, a combined lexer automaton, layout handled by the lexer where
   it is regular, byte-offset positions with line/column on demand, and a
   typed value stack are standard engineering.
3. **Measure before optimising further.** Nothing above is timed by
   rustemo. The first piece of grammr infrastructure should be a benchmark
   harness with rustemo 0.9.1 as the baseline; the anchor workload is
   colap (next section), alongside JSON, the C grammar in rustemo's
   `examples/clang`, and claimr's own grammar.
4. **Licensing.** rustemo is `Apache-2.0 OR MIT`, copyright 2022 Igor
   Dejanović (`LICENSE-APACHE:189`, `LICENSE-MIT:3`), with no `NOTICE`
   file. grammr takes it under Apache-2.0, keeps the copyright notice, and
   marks adapted files.

## The anchor workload: colap

The one measurement that exists comes from a sibling project. colap
(checkout `colap` at `93f6fda`, rustemo 0.9.1) parses the cola data
language, and its scale benchmark (`benches/scale.rs`, journal
`docs/journal/2026-10/2026-10-29-scale-benchmark.md`) reports, for a
generated ledger of 10,000 entries of fifteen fields (5.1 MB), release
build on Apple Silicon, best of five:

- total read 400 ms, of which **rustemo parsing 94%**, fence scanning 1%,
  model building 6%;
- about 37 µs per entry, which works out to roughly 14 MB/s of parsing
  (derived here: 5.1 MB over 94% of 400 ms).

Why cola is the right first workload:

- **The grammar is small and plainly LR(1)** (`src/grammar/cola.rustemo`,
  57 lines, 15 terminals, default settings plus `builder_loc_info`). Any
  slowness is the runtime's, not the grammar's.
- **It exercises the findings above directly.** It has a `Layout` rule, so
  the nested layout parser runs between every two tokens; its grammar
  comment says as much and folds comments into one regex to limit the
  damage. Seven of its terminals are regexes tried one by one. It uses the
  default builder with `String` values.
- **It has an external yardstick.** cola documents are records, lists and
  scalars, so the same generated ledger can be written as JSON and as YAML
  and read by mature hand-written parsers. That turns "faster than
  rustemo" into "how far from a hand-tuned parser for equivalent data",
  which is the comparison that matters for a data format.

Harness shape this suggests: one generator producing the same ledger in
cola, JSON and YAML at several sizes; parse-only timings for
colap-on-rustemo (baseline), colap-on-grammr, a JSON parser and a YAML
parser; reported as MB/s and ns per token, with model building excluded.

### The comparison against YAML, JSON and TOML

A draft slide deck, "Data formats for Compass-brain: benchmark results"
(18 Nov 2026, work in progress; read on 2026-12-03 from a local download,
not held in any repo), ran exactly this comparison with colap's own ledger
generator. Setup as the deck states it: the same ledger of 1,000 to 10,000
claims (15 fields plus one nested entity each) in each format, text
generated before the clock starts, parse only, in memory, release build,
best of 45 rounds, every parse checked for claim and key counts, one
machine (WSL2, 14 cores). Parsers: colap 0.5.0, `serde_yaml` 0.9,
`serde_json` 1.0, `toml` 1.x.

| At 10,000 claims | cola | YAML | TOML | JSON |
|---|---|---|---|---|
| Parse time per claim | 52 µs | 12 µs | 8 µs | 2 µs |
| cola's time as a multiple | 1× | 4.2–5.1× | 6.5–8× | 24–27× |
| Bytes per claim | 515 | 405 | not stated | 352 |

- The ratios held across runs and across four ledger sizes; the deck rates
  them "solid". Every format is linear in the number of claims.
- Whole-ledger read: 523 ms best of 45 for 10,000 claims (5.1 MB). In a
  single breakdown run of 595 ms, the parse step was 87%, model building
  12%, fence scanning 1%, and releasing the model 14 ms.
- With one claim per file the order is unchanged: cola is about 5.6× YAML
  and 38× JSON.
- The deck names the regex-based lexer, "tried for every token and again
  between tokens", as the likely cause and marks it untested. That is the
  re-lexing and one-regex-at-a-time behaviour documented above, plus the
  nested layout parse the deck does not mention.

Reading these numbers for grammr:

- **The target is concrete.** Parity with YAML needs about 5× on this
  workload and parity with JSON about 25×. The second is a comparison with
  one of the most optimised parsers in the Rust ecosystem, reading a
  slightly smaller file, so it is the stretch goal and YAML or TOML parity
  is the first milestone.
- **The cola text is larger** (27% over YAML, 46% over JSON), so per-byte
  throughput flatters cola slightly relative to per-claim time. The
  harness should report both.
- **The two cola measurements differ** (37 µs per entry in colap's journal
  on Apple Silicon, 52 µs per claim here on WSL2 with colap 0.5.0).
  Different machines and colap versions; grammr's harness must run all
  parsers on one machine in one session.
- **The comparison is not parser against parser.** colap builds its own
  model and the serde parsers build theirs; the deck does not say into
  which types. The harness should pin that down (same target shape, or a
  tokens-and-tree-only mode) before the ratio is treated as a grammr
  metric.
