# grammr documentation

The shared documentation workflow (taxonomy, mutation patterns, filename
conventions, frontmatter schemas) is owned by **aivolution-meta** — see
`docs/README.md` in that repo. This file carries only grammr-specific
additions.

## Layout

```
docs/
├── NEXT-TICKET          # next free GRM ticket number (workspace convention)
├── journal/yyyy-mm/     # immutable, write-once event log
├── tasks/yyyy-mm/       # implementation plans, frozen at status: done
├── analysis/            # point-in-time assessments, flat and dated
├── design/              # ADR-style decision records, flat and dated
├── architecture/        # current-state description + controlled vocabulary
├── reference/           # durable topical knowledge
├── inbox/               # transient triage queue (trends toward empty)
├── incubation/          # idea pipeline, stage 1: raw ideas, no status, no ticket
└── catalyst/            # idea pipeline, stage 2: ideas being actively fed
```

## Repo-specific notes

- Analyses that read a sibling checkout (`rustemo`, `claimr`) name the
  commit they read.
- Performance numbers quoted anywhere in `docs/` say what was measured, on
  what input and machine, and against which baseline.

## Ticket numbers

`NEXT-TICKET` holds the next free `GRM-NNNN` number — claim protocol in the
workspace-level `CLAUDE.md`.
