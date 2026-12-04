---
date: 2026-12-04
type: journal
components: []
aspects: []
---

# A command-line tool: `grammr` (GRM-0019)

- **When:** 2026-12-04 22:24:25

## Context

The generator was a library, called from a build script, with an
example (`check`) to report on a grammar. Grammar files had got the
extension `.grammr` (GRM-0018), but nothing read a grammar by its
file name, so nothing could expect it. The project owner chose the
command-line tool as the next step.

## Details

Built: the binary `grammr`, a target of the `grammr-compiler` crate
(`src/main.rs`).

- `grammr FILE.grammr` writes `FILE.rs` beside the grammar; `--glr`
  for a GLR parser; `-o FILE` (or `-`, standard output) for one
  grammar, `--out-dir DIR` for several.
- A directory is searched for `*.grammr` files, below it too, passing
  over directories named `target` or starting with `.`. A file that
  is named is read whatever its name.
- `--check` generates nothing and reports on each grammar: what the
  `check` example did, which is removed. `--instabilities` goes with
  it, as before.
- Errors go to standard error as `file:line:column: error: message`;
  the exit code is 1, and 2 for arguments it cannot use. A grammar
  that fails does not keep the others from being generated.
- A grammar with conflicts is refused with the conflicts and a
  pointer to `--glr`. The tool does not turn to GLR by itself: which
  parser a grammar gets stays said.
- A file is overwritten only if grammr generated it (it starts with
  the generator's line, after a licence line at most), and never the
  grammar itself. A parser that has not changed is not written again.
- Nothing is printed when all went well.

The arguments are taken apart by hand: the generator gains no
dependency for it.

Verified: `tests/cli.rs` runs the binary, seven tests: where the
parser goes, what is not overwritten, the search of a directory, the
form of errors, conflicts and `--glr`, `--check`, and the arguments.
`cargo install --path grammr-compiler`, as the README has it, was not
run.

Open, and the project owner's to decide: a named file with another
extension is read without a word.

## Links

- `grammr-compiler/src/main.rs`, `grammr-compiler/tests/cli.rs`
- `docs/journal/2026-12/2026-12-04-execution-two-stage-build-of-the-front-end.md`
  (the extension)
