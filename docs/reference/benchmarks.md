# Benchmarks

Recorded runs of the harness in `bench/` (how it measures: `bench/README.md`).
A run is only comparable with another run on the same machine; ratios
travel better than times, and not perfectly.

## Baseline before any grammr code (2026-12-04)

Apple M4 Pro, macOS 27.2.1, rustc 1.100.0, release profile, 15 rounds after
one warm-up, harness at GRM-0002. A second run of the 10,000-claim rows
agreed within 3%.

10,000 claims:

| Format | Parser | Builds | Bytes | Best ms | MB/s | µs/claim | × serde_json |
|---|---|---|---|---|---|---|---|
| cola | colap 0.5.0 (rustemo 0.9.1) | AST | 5,140,527 | 431.1 | 11.9 | 43.1 | 50.5 |
| cola | colap 0.5.0 (rustemo 0.9.1) | AST + model | 5,140,527 | 474.1 | 10.8 | 47.4 | 55.5 |
| JSON | serde_json | Value tree | 3,520,517 | 8.5 | 412.5 | 0.85 | 1.0 |
| JSON | rustemo 0.9.1 (its JSON example grammar) | AST | 3,520,517 | 149.4 | 23.6 | 14.9 | 17.5 |
| YAML | serde_yaml 0.9 | Value tree | 4,050,512 | 73.6 | 55.1 | 7.4 | 8.6 |
| TOML | toml | Table tree | 3,699,394 | 33.7 | 109.8 | 3.4 | 3.9 |

At 1,000 claims the per-claim costs of both rustemo parsers are the same
within 3% (cola AST 42.3 µs, rustemo JSON 14.6 µs), so they are linear
over this range. The others are within 5%, except toml, which is 12%
cheaper per claim at the smaller size.

What it says:

- **The generator's share.** On identical JSON text, the rustemo-generated
  parser takes 17.5 times as long as serde_json. Both build a tree with
  owned strings; that factor is rustemo's runtime, with no difference of
  format in it. It is the most direct statement of what grammr has to
  remove.
- **The rest of cola's gap.** cola on rustemo takes a further 2.9 times as
  long as JSON on rustemo for the same claims (431.1 against 149.4 ms).
  The next section takes that factor apart.
- **Where a colap user's time goes.** 91% of it is the generated lexer and
  parser (431.1 of 474.1 ms).
- **Against the other formats.** cola on rustemo takes about 5.9 times as
  long as YAML and 13 times as long as TOML. Even on JSON, a format with a
  trivial grammar, rustemo is twice as slow as serde_yaml is on YAML.
- **Targets on this machine.** For a grammr-generated JSON parser: 8.5 ms
  is parity with serde_json. For a grammr-generated cola parser: under
  74 ms for YAML parity, under 34 ms for TOML parity, under 9 ms for JSON
  parity.

## What cola costs on top of JSON, on rustemo (2026-12-04)

`grammr-bench --cola-factors`, harness at GRM-0003, same machine and
settings as above, 10,000 claims. A second run agreed within 4%.

colap's parser differs from the JSON baseline in three ways that can be
switched separately: its grammar has a `Layout` rule, for which rustemo
runs a nested parser, where the JSON grammar relies on rustemo's built-in
whitespace skipping; colap asks for a source span on every AST node; and
the cola ledger is indented where the JSON one is compact. The experiment
generates colap's grammar with and without the `Layout` rule, each with
and without spans, and reads an indented and a one-line cola text.

| Text | Layout | Spans | Bytes | Best ms | MB/s |
|---|---|---|---|---|---|
| indented | `Layout` rule | yes | 5,140,527 | 429.1 | 12.0 |
| indented | `Layout` rule | no | 5,140,527 | 385.3 | 13.3 |
| indented | built-in | yes | 5,140,527 | 250.0 | 20.6 |
| indented | built-in | no | 5,140,527 | 211.6 | 24.3 |
| compact | `Layout` rule | yes | 3,090,526 | 252.0 | 12.3 |
| compact | `Layout` rule | no | 3,090,526 | 218.5 | 14.1 |
| compact | built-in | yes | 3,090,526 | 249.8 | 12.4 |
| compact | built-in | no | 3,090,526 | 210.7 | 14.7 |

The first row is colap's configuration, generated here, and it reproduces
colap's own time (429.1 against 430.8 ms in the same session).

What it says:

- **The `Layout` rule is the largest single cost: 179 ms, 42% of colap's
  parse time** (429.1 to 250.0 ms with spans; 173.7 ms without). It is
  paid per run of whitespace, not per byte or per token: on the compact
  text, which has one space per claim, the rule costs 2 to 8 ms.
- **Whitespace itself is free.** With built-in skipping, two more
  megabytes of indentation change nothing (211.6 against 210.7 ms). The
  bytes do not matter; how layout is recognised does.
- **Spans cost 34 to 44 ms**, about 9% of colap's parse time, in every
  combination.
- **A remainder of about 62 ms is neither.** With all three switches at
  the JSON baseline's settings, cola still takes 210.7 ms against JSON's
  149.3 ms, a factor of 1.4. The token counts are close (about 72 per
  claim for cola and 76 for JSON, counted from the ledger's shape), so it
  is a cost per token. Not investigated. Candidates from the grammars:
  cola tries more regex terminals in value position (seven against two),
  and its productions chain more reductions per field, each of which
  makes rustemo recognise the next token again.

So of colap's 429 ms: about 180 ms is the nested layout parser, about
40 ms is spans, about 60 ms is cola's grammar against JSON's, and about
150 ms is what rustemo costs on the simplest grammar, which is itself
17 times serde_json.

For grammr this orders the runtime work: layout recognised by the lexer
removes the largest cola-specific cost outright, and the general
per-token cost (the 17 times) is the larger prize behind it. It also says
position tracking should be cheap enough to leave on: colap's users want
spans and pay a tenth of their parse time for them today.

## What a parse reads of the tables (2026-12-05)

`grammr-bench --tables`, harness at GRM-0026. Apple M4 Pro (first-level
data cache of 128 KiB on a performance core, 64 KiB on an efficiency
core, lines of 128 bytes), macOS 27.2.1, rustc 1.100.0, release
profile, 10,000 claims, best of 25 after one warm-up. The question was
whether a smaller or denser layout of the tables (rows by displacement,
fewer lexer modes) has anything to gain.

The third column is not a ledger: claimr 0.9.0's grammar, the largest
tables at hand with texts to read, on its nineteen example programs one
after the other, repeated to 2 MB (`--grammar`, `--text`).

| | cola ledger | JSON ledger | claimr examples |
|---|---:|---:|---:|
| Bytes of text | 5,140,527 | 3,520,517 | 2,007,322 |
| Tokens | 720,005 | 760,005 | 503,076 |
| Tables as they lie, KiB | 53.0 | 89.6 | 136.9 |
| Lexer modes, of which used | 13, 7 | 11, 5 | 35, 14 |
| Table reads per token | 36.6 | 24.3 | 27.9 |
| Read at all, KiB | 15.1 | 8.6 | 48.5 |
| 90% of the reads in, KiB | 4.9 | 3.6 | 12.2 |
| 99% of the reads in, KiB | 9.2 | 7.4 | 27.2 |
| 99.9% of the reads in, KiB | 10.8 | 8.5 | 41.0 |
| Misses per token, cache of 4 KiB | 9.5142 | 2.1849 | 8.8057 |
| 8 KiB | 1.0112 | 0.3337 | 5.5936 |
| 16 KiB | 0.0002 | 0.0001 | 1.2073 |
| 32 KiB | 0.0002 | 0.0001 | 0.1057 |
| 64 KiB | 0.0002 | 0.0001 | 0.0008 |
| Recognising, ns/token | 27.4 | 18.7 | 24.5 |
| With lexer rows in twice the bytes | +1.9%, +2.9% | +1.1%, +0.8% | +2.3%, −0.0% |

The misses are of a model: a cache that holds only lines of the tables
and gives up the one read longest ago. The last row is two runs of the
real driver.

- **A parse reads a small part of the tables.** A sixth to a third of
  them at all, and 99% of its reads fall in 7 to 27 KiB. The tables
  that are not read cost nothing: the JSON parser's are the larger and
  its working set the smaller.
- **On the ledgers the tables are in the cache.** Past 16 KiB the model
  misses only on the first read of each line.
- **Twice the bytes cost between nothing and 3%**, which is within what
  two runs differ by. An earlier run of the same measurement outside
  the harness gave +8.7% for claimr; it did not come again in two runs
  here and is taken for noise.
- **Nothing here says a denser layout would be faster** on this
  machine. Of the three ideas the incubation note on constraints lists
  as integer optimisation, rows by displacement adds a test to every
  read to save bytes that are in the cache already; numbering terminals
  for ranges or bitmasks speeds a test the driver does not make; and
  fewer modes would shrink a working set that fits.
- **Not measured:** a core with a first-level cache of 32 to 48 KiB,
  where claimr's 48 KiB would not fit beside the input; a grammar
  several times claimr's size; and parses that build a tree or an AST,
  which bring their own traffic to the cache.

## Ties in a GLR parser's lexer: no cost where there are none (2026-12-04)

`grammr-bench --grammr`, harness at GRM-0016, same machine and
settings, 10,000 claims, best of 25, two runs. A GLR parser's one head
now asks of every token whether it is a tie (text several terminals
match alike). Neither grammar has one.

| Ledger | Builds | Best ms | Before (GRM-0015) |
|---|---|---|---|
| cola | forest | 29.0 | 30.6 |
| cola | AST | 33.1 | 33.1 |
| JSON | forest | 20.8 | 21.8 |
| JSON | AST | 22.9 | 23.4 |

- Within the spread of runs: the question costs nothing measurable.
- What a tie costs where there is one was not measured: none of the
  98 grammars of the sibling checkouts that generate as GLR has one.

## A GLR parser's AST, built while parsing (2026-12-04)

`grammr-bench --grammr`, harness at GRM-0015, same machine and
settings, 10,000 claims, best of 25, two runs within 2%. A GLR
parser's `ast::parse` now has the one head call the actions as it
parses (`glr::parse_with`); the row was the forest and then a walk of
it. The forest rows are unchanged.

| Ledger | Driver | Builds | Best ms | Before (GRM-0014) | MB/s | ns/token |
|---|---|---|---|---|---|---|
| cola | LR | AST | 25.7 | | 200 | 35.7 |
| cola | GLR | AST | 33.1 | 56.0 | 155 | 46.0 |
| JSON | LR | AST | 19.2 | | 183 | 25.2 |
| JSON | GLR | AST | 23.4 | 39.6 | 151 | 30.8 |

What it says:

- **A GLR parser's AST costs 1.2 to 1.3 times the LR parser's** where
  the grammar has no conflicts (it was 2.1 times). The second pass is
  gone; what is left was not looked into. The loop keeps more per
  stack entry than the LR driver's (the symbol, for when the graph
  takes over), and cola's right-nulled table has four entries of
  several actions that send it to the graph.

One measurement outside the harness (a scratch test, not kept): a
grammar of statements, some not LR (`P: 'n' P 'n' | 'n'`, one tree)
and some ambiguous (`E: E '+' E | N`), 600,000 tokens, best of 15,
building a concrete syntax tree.

| Input | Forest, then its tree | While parsing |
|---|---|---|
| no statement needs the graph | 22.7 | 15.1 |
| one statement in 98 is not LR | 24.7 | 18.1 |
| every other statement is not LR | 73.8 | 80.0 |
| one ambiguous statement, the last | 26.8 | 15.0 |
| one ambiguous statement, the first | 26.5 | 27.4 |

- Where the graph is needed now and then, building while parsing
  keeps most of its gain.
- **Where it is needed all the time it is 8% slower** than the forest
  and a walk: values go into the forest as leaves and are built out of
  it again at every turn.
- From the first part with several trees the rest of the input goes
  to the forest, so an ambiguity at the start gains nothing and one at
  the end loses nothing.

## The GLR driver with one head (2026-12-04)

`grammr-bench --grammr`, harness at GRM-0014, same machine and
settings, 10,000 claims, best of 25, two runs within 2%. As in the
section below, which this one supersedes: grammars without conflicts,
generated as GLR parsers. The GLR driver now runs as an LR driver while
it has one head and one action.

| Ledger | Driver | Builds | Best ms | Before (GRM-0013) | MB/s | ns/token |
|---|---|---|---|---|---|---|
| cola | LR | syntax tree | 23.5 | | 219 | 32.7 |
| cola | LR | AST | 26.0 | | 198 | 36.1 |
| cola | GLR | forest | 31.1 | 66.4 | 165 | 43.2 |
| cola | GLR | AST, by way of the forest | 56.0 | 96.0 | 92 | 77.7 |
| JSON | LR | syntax tree | 17.2 | | 205 | 22.6 |
| JSON | LR | AST | 19.3 | | 182 | 25.5 |
| JSON | GLR | forest | 22.1 | 54.0 | 159 | 29.1 |
| JSON | GLR | AST, by way of the forest | 39.6 | 75.0 | 89 | 52.1 |

What it says:

- **A forest costs 1.3 times a syntax tree from the LR driver** (it
  was 3.0 to 3.3 times). What is left is the forest itself: a family
  per reduction beside the node, and children copied to it.
- **An AST costs 2.1 times the LR driver's** (it was 3.8 to 3.9
  times): the parse is now cheap and the second pass over the forest
  is not, about 25 ms of the 56 for cola. Not walking a forest that
  has one tree by index took 1% off, no more. Building the AST while
  parsing, where there is one head, is what would remove it.

One measurement outside the harness (a scratch test, not kept), for
what the bench cannot show, an input that needs the graph in places:
the grammar `S: Stmt+; Stmt: 'b' E ';' | 'c' N ';'; E: E '+' E | N;`,
600,000 tokens, best of 15.

| Input | Best ms |
|---|---|
| `c 12;` only: one head throughout | 15.7 |
| one statement in 98 is `b 1+2+3+4;` (5 trees) | 16.9 |
| every other statement is | 41.9 |

- The driver goes back to one head after each ambiguous statement: 1%
  of the statements (3% of the tokens) ambiguous costs 8%.

## The GLR driver on grammars that do not need it (2026-12-04)

`grammr-bench --grammr`, harness at GRM-0013, same machine and
settings, 10,000 claims, best of 25, two runs within 1%. The cola and
JSON grammars have no conflicts; generated as GLR parsers all the same,
they say what the GLR driver costs against the LR driver on the same
input.

| Ledger | Driver | Builds | Best ms | MB/s | ns/token |
|---|---|---|---|---|---|
| cola | LR | syntax tree | 22.4 | 230 | 31.1 |
| cola | LR | AST | 25.5 | 202 | 35.3 |
| cola | GLR | forest | 66.4 | 77 | 92.2 |
| cola | GLR | AST, by way of the forest | 96.0 | 54 | 133.3 |
| JSON | LR | syntax tree | 16.5 | 214 | 21.7 |
| JSON | LR | AST | 19.3 | 182 | 25.4 |
| JSON | GLR | forest | 54.0 | 65 | 71.1 |
| JSON | GLR | AST, by way of the forest | 75.0 | 47 | 98.6 |

What it says:

- **The GLR driver is 3.0 to 3.3 times slower than the LR driver where
  no entry has two actions** (forest against syntax tree), and 3.8 to
  3.9 times for an AST, which it builds in a second pass over the
  forest. It does nothing yet to notice that it has one head: every
  token is a level with its stack node, edge and forest nodes.
- It is still several times faster than rustemo's LR parsers on the
  same grammars (453.5 and 159.1 ms); rustemo's GLR parser was not
  measured.
- Reusing the vectors of levels took the forest rows from 73.9 to
  64.7 ms (cola) and 64.4 to 53.3 ms (JSON); nothing else was tried.

## grammr's typed ASTs (2026-12-04)

`grammr-bench --grammr`, harness at GRM-0012, same machine and
settings, 10,000 claims, best of 25, two runs within 1%. The main table
was run in the same session (best of 15) for the baselines.

| Ledger | Parser | Builds | Best ms | MB/s | ns/token |
|---|---|---|---|---|---|
| cola | grammr (generated) | nothing | 20.4 | 252 | 28.3 |
| cola | grammr (generated) | syntax tree | 22.9 | 225 | 31.8 |
| cola | grammr (generated) | AST | 26.2 | 196 | 36.4 |
| cola | colap 0.5.0 (rustemo 0.9.1) | AST | 453.5 | 11.3 | |
| JSON | grammr (generated) | nothing | 15.0 | 234 | 19.8 |
| JSON | grammr (generated) | syntax tree | 17.1 | 206 | 22.5 |
| JSON | grammr (generated) | AST | 19.0 | 185 | 25.1 |
| JSON | rustemo 0.9.1 (JSON example) | AST | 159.1 | 22.1 | |
| JSON | serde_json | Value tree | 8.5 | 416 | |

What it says:

- **The acceptance targets of the lexer and runtime design are met.**
  cola AST 26.2 ms against at most 74 ms; JSON AST 19.0 ms against at
  most 26 ms. Against rustemo on the same grammars: 17 times faster for
  cola, 8 times for JSON.
- **The ASTs are not the same thing.** grammr's holds `&str` slices of
  the input, rustemo's default actions an owned `String` per token with
  content. The design decided on borrowed text, so this is what a
  grammr user gets by default; what copying every string would add was
  not measured. Both ASTs are read back and checked against the ledger.
- **An AST costs 6 ms over recognising for cola, 4 ms for JSON**: 8 and
  5 ns per token, for a `Vec` per list, a struct per field or member,
  and the moves through the value stack.
- serde_json is 2.2 times faster than grammr's JSON AST. It builds a
  different tree (keys in a map, strings unescaped and owned, numbers
  parsed).

## grammr's generated parsers, tables as row offsets (2026-12-04)

`grammr-bench --grammr` and `--lexers`, harness at GRM-0011, same
machine and settings, 10,000 claims, best of 25, two runs within 2%.
The change from the section below: parser and lexer tables are laid out
so that a state is the offset of its row
(`docs/analysis/2026-12-04-where-a-parse-spends-its-time.md`).

| Ledger | Builds | Before | Now | MB/s now |
|---|---|---|---|---|
| cola | nothing | 26.0 ms | 20.3 ms | 253 |
| cola | syntax tree | 28.2 ms | 22.9 ms | 224 |
| JSON | nothing | 19.0 ms | 14.9 ms | 237 |
| JSON | syntax tree | 20.5 ms | 16.8 ms | 210 |
| cola | lexer only, one mode | 16.0 ms | 13.5 ms | 380 |
| JSON | lexer only, one mode | 11.0 ms | 9.3 ms | 378 |

The caveat of the section below stands: the tree is not the typed AST
the baselines build. Against the design's targets the tree now leaves
51 ms for cola and 9 ms for JSON.

## grammr's generated parsers (2026-12-04) (superseded figures)

`grammr-bench --grammr`, harness at GRM-0010, same machine and settings,
10,000 claims, best of 15; a second run agreed within 3%. The parsers
are generated by grammr from colap's grammar and rustemo's JSON example
grammar, the files the rustemo baselines are generated from. Each is
self-contained (its tables and a copy of the runtime), lexes with a mode
per parser state, and is run two ways.

| Ledger | Builds | Best ms | MB/s | ns/token |
|---|---|---|---|---|
| cola | nothing | 26.0 | 197.6 | 36.1 |
| cola | syntax tree | 28.4 | 180.8 | 39.5 |
| JSON | nothing | 18.9 | 185.8 | 24.9 |
| JSON | syntax tree | 21.7 | 162.4 | 28.5 |

In the same session: cola on rustemo (colap, AST) 447.6 ms, JSON on
rustemo (AST) 155.4 ms, serde_json (`Value`) 8.4 ms, grammr's one-mode
lexer alone 16.0 ms for cola and 11.0 ms for JSON.

**The rows do not build what the baselines build.** grammr's tree is
every token and every reduction as nodes holding spans, in two vectors;
rustemo's parsers build a typed AST with owned strings, and serde_json
a `Value`. grammr does not generate typed ASTs yet. A tree row has spans
on every node and a parse checked to hold exactly the ledger's tokens,
but it is not the design's acceptance measurement, which is for an AST.

What it says:

- **Lexer and driver together are 17 times faster than rustemo's parse
  for cola and 8 times for JSON**, before anything is built on either
  side being compared like for like: rustemo's figure includes its AST.
- **The design's targets are met for the tree, with room for an AST:**
  cola 28.4 ms against 74 ms, JSON 21.7 ms against 26 ms. JSON has
  little room: an AST that costs more than about 4 ms over the tree
  misses it.
- **The tree is cheap:** 2.4 ms for cola, 2.8 ms for JSON, about 3.5 ns
  per token and reduction.
- **The driver costs about as much as the lexer:** recognising takes
  10 ms more than lexing alone for cola and 8 ms more for JSON, 10 to
  14 ns per token. That includes the mode lookup per token; where it
  goes is not measured.
- **cola is still 3 times serde_json's JSON** and grammr's JSON more
  than twice it, recognising only.

## grammr's lexer, tokens only (2026-12-04)

`grammr-bench --lexers`, harness at GRM-0006, same machine and settings,
10,000 claims, best of 15; a second run agreed within 2%. The lexers are
generated by grammr from the terminals of colap's grammar and of
rustemo's JSON example grammar, all of a grammar's terminals in one mode,
layout skipped by the lexer. Each pass must find exactly the tokens the
ledger holds (72 per claim plus 5 for cola, 76 plus 5 for JSON).

| Ledger | Bytes | Tokens | Best ms | MB/s | ns/token |
|---|---|---|---|---|---|
| cola | 5,140,527 | 720,005 | 16.0 | 320.8 | 22.3 |
| JSON | 3,520,517 | 760,005 | 11.2 | 313.3 | 14.8 |

These rows produce tokens, not a tree, so they are not comparable with
the tables above; they say what the lexer costs, which is a floor under
any grammr parser. In the same session the baselines were: cola on
rustemo 453.0 ms, JSON on rustemo 157.7 ms, serde_json 9.1 ms.

What it says:

- **Layout costs what its bytes cost.** The cola ledger is 40% layout by
  bytes and lexes at the same bytes per second as compact JSON. Under
  rustemo the same layout was 42% of the parse time.
- **The lexer leaves room under the design's targets:** 16 ms of the
  74 ms allowed for cola, 11 ms of the 26 ms allowed for JSON.
- **serde_json parity for JSON is out of reach as the lexer stands.**
  Lexing alone takes 11.2 ms where serde_json parses and builds its tree
  in 9.1 ms. The loop is the plain safe one of the first implementation,
  one table lookup per byte with no fast path inside strings or
  whitespace; what tuning buys is not measured.

Earlier run, harness at GRM-0001, same machine and day: cola AST 456.6 ms,
YAML 77.1, TOML 35.2, JSON 8.8. Every row was 3 to 6% slower in that
session; the ratios were the same.

Against the earlier comparison (draft deck of 2026-11-18, quoted in
`docs/analysis/2026-12-03-rustemo-performance-baseline.md`): the order is
the same and the gaps here are wider (the deck had 4.2–5.1× YAML, 6.5–8×
TOML, 24–27× JSON). The setups differ in machine (WSL2 there), in the cola
text (markdown with fenced blocks of 100 claims there, one plain cola
document here), possibly in the types the serde parsers built (the deck
does not say), and in what was timed for cola (model included there). The
differences were not investigated.
