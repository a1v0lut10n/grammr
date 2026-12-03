---
date: 2026-12-03
type: analysis
status: draft
related:
  - docs/analysis/2026-12-03-rustemo-performance-baseline.md
tags: [performance, lr, glr, parallel-parsing, research]
---

# Research on fast LR and GLR parsing, and what grammr should take from it

**Question.** Which published techniques for LR/GLR speed and
parallelisation are worth building into grammr's generated parsers, and in
what order?

**Short answer.** Four layers, in order of certainty of payoff: (1) a
runtime that does no per-step work beyond the table lookup; (2) better
automata and direct-coded states; (3) a GLR driver that is an LR driver
until the grammar forces otherwise, with a compact, reclaimed stack graph;
(4) parallelism, where chunk-level parallel parsing at statically verified
synchronisation points is the promising direction and parallelising
individual GLR heads is not. The first layer alone probably accounts for
most of the gap to rustemo; that claim needs the benchmark harness to
confirm.

**Scope and confidence.** This is a literature survey from a short search
on 2026-12-03 plus general knowledge of the field. Claims with a source
link were checked against a search result; I did not read the full papers,
and where I rely on memory rather than a source it says so. Treat numbers
as the papers' own, on their own workloads.

## Layer 1: the runtime contract

Covered by the baseline analysis. No citations needed: do not allocate per
step, recognise each token once, and keep the stack entries small.

## Layer 2: automata and code shape

- **Table algorithm.** Pager's minimal LR(1) (what rustemo approximates)
  does not always reach canonical LR(1) power once conflicts are resolved
  by precedence; IELR(1) (Denny and Malloy) was designed to close that gap
  with tables of nearly LALR size
  ([paper](https://dx.doi.org/10.1145/1363686.1363747),
  [summary](https://rljacobson.github.io/posts/2018-10-10-what-is-the-ielr1-parsing-algorithm/)).
  For grammr this matters more for *correctness under declared
  disambiguation* than for speed.
- **Direct-coded parsers (recursive ascent).** Pennello's "Very fast LR
  parsing" (1986) reported a 6 to 10 times speedup of hard-coded over
  table-driven parsers; Horspool and Whitney added decision-sequence
  optimisations (as reported in
  [the MULE paper](https://cs.arizona.edu/sites/default/files/TR95-09.pdf)).
  Those figures predate modern branch predictors and caches, so the factor
  today will be smaller and code size is the price. A sensible position is
  compact tables by default and direct code as a generator option,
  decided by measurement.
- **Skipping the lexer.** From memory, not sourced: a state whose only
  action is a single reduction (an LR(0) reduce state) needs no lookahead,
  and default reductions extend that to more states. Together with the
  per-position token cache this removes rustemo's re-lexing after
  reductions.
- **Lexer.** One deterministic automaton per *lexer mode*, where a mode is
  a set of LR states with the same expected terminals, built at generation
  time. Context-aware lexing is kept; trying regexes one by one is not.

## Layer 3: GLR

- **Which algorithm.** A 2026 comparison implemented CYK, Valiant, Earley,
  GLL, RNGLR and BRNGLR in one Rust framework over 22 grammars and found
  GLR "the clear performance winner among generalized parsers"; a
  secondary summary of it says RNGLR and BRNGLR differ by under 15% in
  time, with RNGLR simpler
  ([arXiv:2606.08465](https://arxiv.org/abs/2606.08465)). rustemo is
  already RNGLR, so the algorithm stays and the data structures change.
- **Hybrid LR/GLR.** Elkhound (McPeak and Necula) runs plain LR while the
  stack graph is locally linear and argues GLR can then approach LALR(1)
  speed in practice (via
  [the GLR overview](https://en.wikipedia.org/wiki/GLR_parser); I did not
  retrieve the paper's figures). This is the single most valuable GLR
  optimisation for programming-language grammars, which are deterministic
  almost everywhere.
- **Reduction-incorporated parsing.** RIGLR (Scott and Johnstone, building
  on Aycock and Horspool's
  ["Faster Generalized LR Parsing"](https://webhome.cs.uvic.ca/~nigelh/Publications/cc99-paper.pdf))
  moves stack activity into a larger automaton and gives an order of
  magnitude smaller parse-time structures, but the automaton can become
  impractically large
  ([Scott and Johnstone](https://link.springer.com/doi/10.1007/978-3-540-24723-4_7),
  [thesis conclusions](https://xrtero.github.io/glr_book/_sources/11%20Concluding%20remarks.md.txt)).
  Candidate for selective use on hot sub-grammars, not as the default.
- **Disambiguation that costs nothing at parse time.** Safe and complete
  semantics for priority and associativity declarations, including deep
  priority conflicts, exists for SDF3
  ([Souza Amorim and Visser](https://link.springer.com/doi/10.1007/978-3-030-58768-0_1));
  a data-dependent LR/GLR implementation of it was up to 1.73 times faster
  than grammar rewriting on programs with deep conflicts
  ([paper](https://eelcovisser.org/publications/2018/AmorimSV18.pdf)).
  This is the direct precedent for constraints in the grammar notation.
- **Engineering, unsourced.** Index-based arena for the stack graph with
  reclamation of dead generations, shared forest nodes, and memoised tree
  extraction address the specific rustemo findings.

## Layer 4: parallelism

- **Chunk-parallel parsing.** PAPAGENO generates parallel parsers for
  Floyd's operator-precedence grammars: the input is cut anywhere, chunks
  are parsed independently and the partial stacks are recombined, with
  near-linear multicore speedup and sequential speed on par with Bison
  ([SLE 2012](https://link.springer.com/10.1007/978-3-642-36089-3_15),
  [CC 2014](https://link.springer.com/10.1007/978-3-642-54807-9_11),
  [project](https://github.com/PAPAGENO-devels/papageno/blob/master/README.md)).
  It works because operator-precedence languages are locally parsable; LR
  languages are not, which is why LR displaced that class in the first
  place. The same group notes that the choice of cut points dominates
  performance and distinguishes speculative approaches from pre-scanning
  ones ([paper](https://re.public.polimi.it/bitstream/11311/709734/1/main.pdf)).
- **What that suggests for LR/GLR.** Find, at generation time, tokens after
  which the parser's state is independent of the left context (or one of a
  small known set). Cut the input there and no speculation is needed. This
  is a property of the automaton that can be computed and, with constraint
  declarations, *asserted by the grammar author and verified*; see the
  incubation note. GLR helps here: a chunk started in several candidate
  states is exactly a multi-head GLR parse.
- **Parallel lexing.** Speculative data-parallel automaton execution and
  SIMD classification are well established outside parser generators. My
  search did not return sources for them, so this stays a direction to
  survey properly before design.
- **What probably does not pay.** Running the heads of one GLR frontier on
  separate threads: the work per head per token is tens of nanoseconds and
  the heads share the graph. A parallel Earley parser reported poor
  scaling on unambiguous grammars
  ([LATE](https://arxiv.org/pdf/1807.05642)), which is the same effect.

## What this implies

1. Build the benchmark harness first, then layer 1, and re-measure before
   committing to anything in layers 2 to 4.
2. Design the GLR driver as "LR with an escape hatch" from the start; it is
   a structural decision that is hard to retrofit.
3. Treat parallel parsing as a research track with its own analysis. The
   open gaps in this survey are parallel lexing, speculative parallel LR,
   and incremental parsing (not searched at all); they need a proper
   reading before a design record.
