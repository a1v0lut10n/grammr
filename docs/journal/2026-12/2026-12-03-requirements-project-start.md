---
date: 2026-12-03
type: journal
components: []
aspects: []
---

# grammr started: scope, founding analyses and the first benchmark target

- **When:** 2026-12-03 10:40:28 local

## Context

rustemo generates the parsers of claimr and colap, and its generated
parsers are slow, the LR ones included. grammr is a new LR/GLR parser
generator based on rustemo, named alongside claimr, to fix that.

## Details

Scope as captured at the start:

- **In:** fast generated parsers, LR and GLR, drawing on research into GLR
  optimisation and parallel parsing. Exploring claimr's constraint solving
  as part of the grammar notation, including for grammr's own grammar.
- **Out:** speed of the generator itself. grammr may be slow; the parsers
  it emits may not.

What was established on the first day:

- A reading of rustemo at `28d1360` puts the cost in the contract between
  generated code and the runtime crate: an allocation per parser step,
  the lexer re-run after every reduction, regex terminals tried one at a
  time, a nested parser run for layout, and a GLR stack graph that is
  never reclaimed. The grammar language and generation-time front end are
  the parts worth keeping. Nothing was timed; rustemo has no benchmarks.
- colap is the anchor benchmark workload. A draft benchmark of
  2026-11-18 measured cola parsing on rustemo at about 5 times slower than
  YAML and about 25 times slower than JSON for the same ledger, with 87%
  of the time in the generated lexer and parser. YAML or TOML parity is
  the first milestone and JSON parity the stretch goal.
- A literature survey ordered the work in four layers: an allocation-free
  runtime, better automata and code shape, a GLR driver that is an LR
  driver until the grammar forces a fork, and chunk-parallel parsing at
  statically verified cut points. The survey has gaps (parallel lexing,
  incremental parsing) and is marked draft.
- The claimr idea is pencilled in incubation: production metadata in
  braces becomes a special case of claimr constraints, conflicts are
  resolved only when the declared relations entail the resolution, and
  stated performance properties are proven by the generator and used to
  select specialised code. The entailment mechanism was run in claimr
  0.8.0 and works today; table-layout optimisation would need integer
  domains and an objective, which claimr lacks.

Decisions taken: Apache-2.0 with attribution to rustemo; ticket prefix
`GRM`; crates `grammr` (runtime) and `grammr-compiler`; repository private
for now. No design decision has been taken on the runtime, the table
algorithm or the notation.

Open: where rustemo's front end is adapted versus rewritten; the syntax
clash between claimr variables and capitalised grammar symbols; the
build-time cycle that appears if claimr later moves its parser to grammr.

## Links

- `docs/analysis/2026-12-03-rustemo-performance-baseline.md`
- `docs/analysis/2026-12-03-parser-performance-research-landscape.md`
- `docs/incubation/2026-12-03-claimr-constraints-in-grammar-notation.md`
- Commit `2ede5f6` (bootstrap); repository
  <https://github.com/a1v0lut10n/grammr>
- aivolution-meta `AIM-0027`: grammr registered in `repos.yaml`
