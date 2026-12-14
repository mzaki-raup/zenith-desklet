---
description: Implement a feature — ledger item, spec first, branch, reuse, guards, gate, app check, docs
argument-hint: "<FEAT-0012 | a feature description | a milestone M0–M5>"
---

# /feat — implement a feature

Request: $ARGUMENTS

## 0. The ledger item

- An id (`FEAT-0012`) → read that block in
  [docs/TASKS.md](../../docs/TASKS.md), and work **its** checklist. The ledger is
  the requirement, not this conversation's paraphrase of it.
- A description → file it first with `/task-new feat <title>`, then work it.
  Nothing gets implemented without an id to tick.
- A milestone (`M0`–`M5`) of [docs/ROADMAP.md](../../docs/ROADMAP.md) → use
  `/milestone <M>` instead; it is the fuller procedure, and it files the
  milestone's items as it goes.

Set the item's **State** to `In-Progress` before you start.

## 1. Read, then restate

The DESIGN section for the area (or `docs/specs/<area>.md`), the feature in
`docs/PROPOSAL.md`, any ADR in `docs/DECISIONS.md` that governs it, the crate
and its tests, the callers, and the matching `docs/GOTCHAS.md` section. Then
restate in one or two sentences, list the files to change and the existing
functions to reuse, and name what else could break.

**Stop and ask** if the requirement is unclear, admits two readings, or depends
on an unanswered open question in `docs/ROADMAP.md`. State assumptions instead
of inventing requirements. If a simpler approach exists, say so.

Before the plan is final, consult the advisor with the restated plan, the files
to change and the specs you read — see
[workflow.md](../rules/workflow.md#the-opus-advisor).

## 2. Spec before code where design moves

The spec is the requirement. If this feature changes a design, change
`docs/DESIGN.md` (or `docs/specs/<area>.md`) in the same commit; use
[templates/spec-area.md](../templates/spec-area.md) for a new area and add an
ADR to `docs/DECISIONS.md` for a new dependency, endpoint, format or process
change.

## 3. Branch

The item's **Branch** field, or `feat/<area>-<slug>` — and write it back into
the item. Never implement on `main`.

## 4. Build it

- Reuse before writing: the bus, scheduler and config model in `zenith-core`,
  the elements and theme tokens in `zenith-render`, the schema and sandbox in
  `zenith-skin`, the platform calls in `zenith-platform-win`. One concern per
  crate; Windows-only code lives in `zenith-platform-win` and nowhere else.
- A new data source is a **provider**; a new look is **elements** bound to
  keys. Providers never draw, widgets never call providers.
- Redraw only on change: diff values, merge dirty marks, cache the static
  layer, run the frame clock only while an animation is active.
- No tokio. Blocking work on a worker thread; results back over **bounded**
  channels; never block the UI thread — see
  [rules/threads-and-scheduling.md](../rules/threads-and-scheduling.md).
- Colours from theme tokens only. Every background mode readable. DPI 100–250%.
- Anything that reads a user file, runs a script, reaches the network or
  launches an app follows [rules/security.md](../rules/security.md): declared,
  approved, sandboxed, validated.
- Unit tests for the feature, an integration test for cross-crate behaviour,
  and a golden image for anything `zenith-render` draws.

Tick each of the item's steps as it genuinely passes.

## 5. Close the four boxes, in order

1. **Test** — what the item says it asserts.
2. **Gate** — the gate in [.claude/rules/testing.md](../rules/testing.md), in
   full (or `/gate`).
3. **App** — `cargo run -p zenith -- --data-dir ./tmp-data`, doing what the
   **App** box says, with the checks in [rules/ui.md](../rules/ui.md) for
   anything visible, and Task Manager's CPU column for idle cost.
4. **Docs** — DESIGN or spec, README, one `docs/CHANGELOG.md` line per
   add/change/delete/fix, the `docs/CHECKLIST.md` row, and `docs/GOTCHAS.md`
   for anything you tripped over.

Never tick a box for a check that didn't run. A check impossible on this
machine stays unticked, with the reason in the item's **Notes**.

Before you mark the item `Completed`, consult the advisor with the diff, the
gate result and what the app check showed — or rely on `/review`'s
`rust-reviewer` pass if you ran it.

## 6. Ship

Commit with the id in the footer (`Refs: FEAT-0012`), Conventional Commits.
Then the branch flow in [.claude/rules/git.md](../rules/git.md). Set the item's
**State** to `Completed` only when every box is ticked.

## 7. Report

What changed, why, which boxes are green, which are not and why, side effects
and follow-ups.
