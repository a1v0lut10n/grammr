---
date: 2026-12-05
type: journal
components: []
aspects: []
---

# Release 0.1.0 prepared (first release)

- **When:** 2026-12-05 01:07:27

## Context

With claimr running on a parser grammr generates (CLM-0039), the next
step agreed was grammr in public and on crates.io. The project owner
asked for the repository to be prepared for that, the version tagged,
and the crate published. The packaging was settled first (GRM-0022:
one crate).

## Details

Prepared, against the open-source release checklist
(`rules/open-source-release.md` of the workspace):

- **Version 0.1.0** in the workspace manifest; `publish = false`
  taken off `grammr`. The bench crate stays unpublished.
- **`LICENSE` was not the text of the licence.** Beside its
  indentation it lacked the words "reasonable and customary use in"
  in Section 6, and its appendix was worded differently. Replaced
  with <https://www.apache.org/licenses/LICENSE-2.0.txt>; the one
  difference is the appendix's line, `Copyright 2026 Hans Van
  Wesenbeeck`. claimr's `LICENSE` has the same deviations and is
  public already: to be corrected there, and looked at in colap.
- **`CHANGELOG.md`**, in claimr's form, with the entry for 0.1.0.
- **README**: installing with `cargo install grammr`, the build
  dependency as `grammr = "0.1"`, the logo by its absolute URL, for
  crates.io.

Checked:

- The history of all branches for keys, tokens and passwords: none.
  The personal data in it is the author's name and address, which
  `NOTICE`, the README and the manifest state too.
- `cargo publish -p grammr --dry-run`: 35 files, 146 KB compressed,
  `LICENSE`, `NOTICE` and the README among them; the package builds.
- The crate compiles with Rust 1.85, the version the manifest
  declares, with the generator and without.
- `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D
  warnings` (and without default features), `cargo test`.

What becomes public with the repository, noted for the decision: all
of `docs/` (analyses, design records, this journal), the session
links at the end of commit messages, and one mention of aicogito, a
private repository, in a journal entry.

Not done, each on the project owner's word after this is merged: the
repository made public, the tag `v0.1.0`, `cargo publish`.

## Links

- `CHANGELOG.md`, `LICENSE`
- `docs/design/2026-12-05-one-crate-generator-as-a-feature.md`
