---
date: 2026-12-05
type: journal
components: []
aspects: []
---

# Release 0.2.0 prepared

- **When:** 2026-12-05 12:56:20

## Context

With the `constraints` section on `main` (GRM-0023, GRM-0024,
GRM-0025; PRs #29, #30, #31), the project owner asked for the release
that carries it. It is a minor version: the grammar language reserves
a word, and the generator's public types gained fields and variants.

## Details

Prepared on `release/0.2.0`:

- **Version 0.2.0** in the workspace manifest.
- **`CHANGELOG.md`**: what was unreleased is the entry for 0.2.0,
  with a summary at its head.
- **`README.md`**: the status line; the build dependency as
  `grammr = "0.2"`, with the `constraints` feature beside it; the
  note that the feature had to be installed from the repository is
  gone.
- **The grammar language as a starting point.** On the owner's
  remark that the README still called the language rustemo's while
  grammr has begun to change it: the README and CLAUDE.md now say the
  language started as rustemo's and is growing from there, that a
  rustemo grammar is a grammr grammar, and list the two differences
  in what one means here (a terminal's associativity; the word
  `constraints`). The acknowledgment of rustemo and the attribution
  at the head of `grammr.grammr` stay as they are.

Checked:

- Tests: 93 for the workspace, 100 for grammr with `constraints`;
  clippy and fmt clean.
- `cargo publish --dry-run` packages and builds 0.2.0 by default,
  with `constraints` and with no features. The package carries
  `LICENSE`, `NOTICE` and `README.md`; `LICENSE` differs from the
  text at apache.org in its copyright line only.

Not done, and each for the owner to say: the tag `v0.2.0`,
`cargo publish`, the release on GitHub.

## Links

- `CHANGELOG.md`, the entry for 0.2.0
- `docs/design/2026-12-05-constraints-section.md`,
  `docs/design/2026-12-05-constraints-associativity-relations-checks.md`,
  `docs/design/2026-12-05-constraints-apart.md`
