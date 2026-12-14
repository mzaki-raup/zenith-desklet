# Template — milestone plan

Write this out before starting a milestone of
[docs/ROADMAP.md](../../docs/ROADMAP.md), and keep it in the session (not as a
committed file — no summary file exists in this repo and none should be created
unless asked).

```markdown
# M<n> — <name>

**Branch:** feat/m<n>-<slug>
**Spec(s):** docs/DESIGN.md §<…> · docs/specs/<area>.md
**Ledger:** docs/TASKS.md items <ids>, under `## v<x.y.z>` with `**Milestone:** M<n>`

## Checklist (verbatim from the roadmap)

<paste the milestone's checklist>

## Exit criteria (verbatim from the roadmap)

<paste them — verbatim, not paraphrased. This is what `docs/CHECKLIST.md`
moves on, and a paraphrase is how a milestone gets closed early. Where the
roadmap has none, propose them here and get them confirmed.>

## Open questions this depends on

<from the end of docs/ROADMAP.md — asked before work starts>

## Crates this touches

- `zenith-<name>` → what it already does, what this milestone adds. Prefer
  adding to an existing crate over creating one; a new crate is an ADR.
- Anything Windows-only goes in `zenith-platform-win` behind an interface, so
  clippy still passes on Linux.

## Steps, each with its check

1. <step> → verify: <the test, or the thing seen in the running app>
2. <step> → verify: <…>
3. <step> → verify: <…>

## Design changes this forces

Which DESIGN sections change, and whether an ADR in `docs/DECISIONS.md` is
needed — a new dependency, an endpoint, a format, a thread or process change,
a spike's finding.

## Threads and idle cost

- What the scheduler runs, and at what intervals; what is event-driven instead.
- What goes on a worker thread: fetches, decodes, scans, hashing.
- What crosses a bounded channel into the UI thread, and what happens when it
  is full.
- What runs when nothing changes (should be nothing), and how that was measured.

## Guards and permissions

Anything this milestone lets the user delete, overwrite or change
irreversibly, and anything that reads private data, reaches the network or
launches an app — and how each is confirmed or gated.

## What else could break

Other crates that call the changed code and the tests that cover them, plus the
earlier milestones' exit criteria that must stay true.

## Verification plan

- Unit / integration / golden-image tests: …
- Gate: the five commands in `.claude/rules/testing.md`.
- Running app (`--data-dir ./tmp-data`): what to click or look at, **on which
  background, at which DPI, on which monitor**, and idle CPU in Task Manager.
  A passing test suite never ticks this.
- **Not checkable on this machine:** <a second monitor, a 250% display,
  Windows 10, a battery> — each goes into the item's **Notes** and into
  `docs/CHECKLIST.md` as a check **not made**, never implied.

## Exit criteria, one by one

| Criterion (verbatim) | How it was demonstrated | Met? |
|---|---|---|
| … | … | yes / no / not checkable here |

## Paperwork at the end

docs/TASKS.md items ticked and Completed · DESIGN or the spec · README ·
docs/CHANGELOG.md (Unreleased) · the docs/CHECKLIST.md rows ·
docs/GOTCHAS.md entries · ADRs
```
