---
date: 2026-12-04
type: analysis
status: final
related:
  - docs/design/2026-12-04-lexer-and-runtime-contract.md
  - docs/reference/benchmarks.md
tags: [runtime, driver, lexer, performance, GRM-0011]
---

# Where a generated parser spends its time

**Question.** The first generated parsers (GRM-0010) took 26.0 ms to
recognise the cola ledger and 18.9 ms the JSON one, where lexing alone
takes 16.0 and 11.0 ms. The driver seemed to cost about as much as the
lexer, for what should be a table lookup per token. Where does the time
go?

**Short answer.** Into chains of dependent memory loads, in the driver
and in the lexer alike, not into the amount of work. A reduction went
through four loads and two multiplications one after the other to get
from one state to the next; a lexer step through a multiplication and a
load per byte. Laying the tables out so that a state *is* the offset of
its row removes the multiplications and one load. That took the driver
from 7.9 to 4.9 ms and the lexer from 16.0 to 13.5 ms on cola; a whole
recognising parse from 26.0 to 20.3 ms (cola) and 18.9 to 14.9 ms
(JSON).

All figures: Apple M4 Pro, 10,000 claims, release build, best of 25.

## Method

1. **A sampling profile** (`sample`, 1 ms) of the cola parse: 63% of
   samples in the lexer's `scan`, 37% in the driver.
2. **Replay.** A normal parse recorded its tokens and the mode each was
   lexed in. Then lexing was timed alone, in the recorded modes, and
   the driver alone, on the recorded tokens, with its span stack and no
   values.
3. **Ablation**, by changing one thing in the driver and measuring.
4. **Prototypes** of other table layouts, timed in the same replay
   before anything was changed in the runtime.

## Findings

**The split.**

| | cola | JSON |
|---|---|---|
| whole parse, nothing built | 25.97 ms | 18.97 ms |
| lexing alone, in the recorded modes | 16.05 ms | 11.03 ms |
| driver alone, on the recorded tokens | 7.92 ms | 5.83 ms |
| the rest | 2.0 ms | 2.1 ms |

**Modes cost nothing.** Lexing in thirteen modes, switching as the
parser does, takes the time lexing in one mode takes (16.05 against
16.0 ms).

**The driver takes many steps.** cola needs 1.35 reductions per token,
JSON 0.80: 1.69 and 1.37 million steps for 720,006 and 760,006 tokens.
In cola 47% of the reductions are of productions with one symbol
(`FieldValue: Scalar`, `Scalar: Number`, ...). Per step the driver took
4.7 ns (cola) and 4.3 ns (JSON), about twenty cycles.

**What it is not.** Not the slice of the token's text made for the
actions (removing it: 25.96 against 25.97 ms). Not the call into the
actions for unit productions (skipping it: 25.89 ms). Not the number of
stacks: one stack of state and span together was slower than two (5.25
against 4.90 ms).

**What it is.** The next state depends on the last through loads that
cannot overlap. For a reduction: the action (`actions[state * width +
kind]`), the production's length, the state under the popped ones, the
goto (`gotos[that * nonterminals + lhs]`): four loads and two
multiplications in sequence. For a shift: one load and a multiplication.
In the lexer, per byte: `transitions[state * classes + class]`.

## What was changed

- **Parser tables.** One row per state, `[mode | actions | gotos]`, in
  one `u32` table. A state is its row's offset; a shift entry and a goto
  entry hold the offset to go to; a reduce entry holds the production
  and its length. From state to state: one load for a shift, three for
  a reduction, no multiplication.
- **Lexer tables.** One row per state, `[accept | accept at end |
  transitions]`. A state is its row's offset, and a transition holds
  the offset to go to.

| Replay | Before | After |
|---|---|---|
| driver, cola | 7.90 ms | 4.90 ms |
| driver, JSON | 5.72 ms | 3.60 ms |
| lexer, cola | 16.07 ms | 13.53 ms |
| lexer, JSON | 11.04 ms | 9.31 ms |

| Generated parser | Before | After |
|---|---|---|
| cola, nothing built | 26.0 ms | 20.3 ms |
| cola, syntax tree | 28.2 ms | 22.9 ms |
| JSON, nothing built | 19.0 ms | 14.9 ms |
| JSON, syntax tree | 20.5 ms | 16.8 ms |

## What it costs

- **Parser tables are twice the bytes per entry** (`u32` for `u16`):
  6.4 kB for cola where it was 3.1 kB.
- **Lexer tables grow by two columns**: cola's 13 modes 42 to 48 kB,
  claimr's 35 modes 97 to 112 kB.
- **A grammar with a mode too large for `u16` row offsets gets `u32`
  lexer tables, all of them.** In the sibling checkouts that is one
  grammar, rustemo's Unicode test (`\w+` in every script): one mode of
  66,054 entries, just over, and its tables go from 513 kB to 1,050 kB.
  The speed of `u16` and `u32` entries measured the same (13.53 and
  13.54 ms); the size is the cost. Choosing the width per mode, or
  compressing rows, would address it. Not done.

## What is left

- **The lexer is two thirds of a parse** (13.5 of 20.3 ms for cola) and
  still takes about 2.6 ns per byte. A token and the layout before it
  are two scans, each ending in a branch the processor cannot predict;
  with tokens of seven bytes that overhead is of the size of the scan
  itself. One scan for layout and token together, or a fast path for
  whitespace, is the next thing to try.
- **Unit reductions** are half of cola's reductions and do no work a
  tree needs doing step by step. Eliminating them in the tables is the
  textbook answer; it changes what the actions see.
- **The 2 ms that are neither lexer nor driver alone** were not
  explained.
