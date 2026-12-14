---
description: Start, continue or finish a milestone (M0–M5) end to end
argument-hint: "<M0–M5> [start|continue|finish]"
---

# /milestone

Milestone: $ARGUMENTS

Delivery is the six milestones of [docs/ROADMAP.md](../../docs/ROADMAP.md):

| | | |
|---|---|---|
| **M0** Platform spikes | **M1** Engine core, system widgets, session restore and supervisor | **M2** Settings app |
| **M3** Skin format, scripting, import/export, dock | **M4** Network and location widgets + updater | **M5** Polish → v1.0 |

Before anything else, print a short plan from the milestone's own section in
the roadmap:

1. The milestone's **checklist**, verbatim from the roadmap.
2. Its **exit criteria**, verbatim where the roadmap states them. These are the
   things that must be true before `docs/CHECKLIST.md` moves, so quote them
   rather than paraphrasing — the paraphrase is how a milestone gets closed
   early. Where the roadmap gives none, propose them and ask me to confirm.
3. What it builds on: the crates that already exist and what each needs added,
   rather than new crates nobody asked for.
4. The files you expect to change, and the DESIGN sections (or
   `docs/specs/<area>.md`) that govern them.
5. What else could break, including the earlier milestones' exit criteria that
   must stay true.
6. What is already done: the ledger items for this milestone
   (`grep -n 'Milestone:\*\* M<n>' docs/TASKS.md`), the branch, the rows in
   `docs/CHECKLIST.md`, and anything uncommitted.
7. Any open question in `docs/ROADMAP.md` this milestone depends on. Ask it
   now.

Before the plan is final, consult the advisor with this plan and the exit
criteria — see [workflow.md](../rules/workflow.md#the-opus-advisor).

**M0 is spikes.** Each spike in DESIGN §5.2 ends with its finding recorded as
an ADR in `docs/DECISIONS.md` — what was tried, what was measured, what was
chosen — before anything is built on it. Spike code that survives is cleaned
up into the real crate, not left as an experiment.

Use [templates/milestone-plan.md](../templates/milestone-plan.md) for the
plan's shape.

## The ledger

A milestone is several items, not one. Split its checklist into `FEAT` (and
`CR` where it changes documented behaviour) items with `/task-new`, each with a
real checklist and an **App** box saying what to click or look at, all under
one task version heading in [docs/TASKS.md](../../docs/TASKS.md) with
`**Milestone:** M<n>`. Then the milestone is just `/dev-task <that task
version>`.

## Modes

- `start` — create the branch `feat/m<n>-<slug>` (for example
  `feat/m1-engine-core`), write or update the spec first, file the items, and
  begin.
- `continue` — pick up from the plan above; re-read the spec and the exit
  criteria before coding.
- `finish` — every item `Completed`, the gate green
  ([rules/testing.md](../rules/testing.md), all five commands), **and the exit
  criteria demonstrably met in the running app** on a scratch `--data-dir`.
  Then DESIGN or the spec, README, `docs/CHANGELOG.md`, the
  `docs/CHECKLIST.md` rows and `docs/GOTCHAS.md`. Then the branch flow in
  [rules/git.md](../rules/git.md).

`docs/CHECKLIST.md` moves only when the exit criteria are met — not when the
code compiles and not when the tests pass. Say, criterion by criterion, which
you demonstrated and how.

Milestone order is the roadmap's order. Don't begin a later milestone while an
earlier one is open unless I say so. A check that cannot be made on this
machine — a second monitor, a 250% display, Windows 10 for the degraded
effects, a laptop battery — goes into the item's **Notes** and into
`docs/CHECKLIST.md` as a check **not made**, never claimed.
