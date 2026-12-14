---
description: Review the current change against the project's rules, specs and UI language
argument-hint: "[path, crate, version or 'branch'] [--file] (default: uncommitted + branch diff)"
---

# /review — change review

Target: $ARGUMENTS (empty means the uncommitted changes plus
`git diff main...HEAD`). A task version (`v0.0.1`) means: review what the items
under that heading in [docs/TASKS.md](../../docs/TASKS.md) produced, and check
the diff against those items' checklists.

Run the three reviews **in parallel**, as one message with three Agent calls:

1. `rust-reviewer` — correctness, scope, crate boundaries, threads and
   redraw-on-change, portability, untrusted skins and inputs, performance.
2. `ui-auditor` — only if the diff touches `crates/zenith-render/`,
   `crates/zenith-settings/`, a built-in skin or widget, or the dock.
3. `spec-guard` — spec agreement and the paperwork (`docs/TASKS.md`,
   `docs/CHANGELOG.md`, `docs/CHECKLIST.md`, README, DESIGN or the spec, ADRs,
   `docs/GOTCHAS.md`).

Give each agent the target, the files in the diff, and the DESIGN sections and
ledger items that apply. Don't hand them your own conclusions.

Then, in one report:

- **Must fix** — defects, rule breaches, missing guards, missing tests. Each
  with file, line and the concrete failure.
- **Should fix** — reuse, simplification, redraw and per-frame cost,
  consistency.
- **Ledger** — boxes ticked for checks that didn't run, items marked
  `Completed` with unticked boxes, work in the diff with no id.
- **Paperwork** — the exact document edits still owed.
- **Not verified here** — what only the running app can confirm (backgrounds
  over real wallpapers, DPI above 100%, a second monitor, idle CPU, glyphs,
  the dock's magnification), and any test whose network service was
  unreachable on this machine.

Report only. Don't apply fixes unless I ask — then re-run the gate afterwards.

If the three reports disagree, or the change is high-risk, consult the advisor
with the reports and the diff before the final verdict. Otherwise the
`rust-reviewer` Opus pass is the "before done" check.

## With `--file`

File the findings as ledger items so they can be scheduled: a defect becomes a
`BUG`, a deliberate change to documented behaviour becomes a `CR`, each through
`/task-new` with the finding's file and line in **Notes** and `**From:** review
of <target>`. A pure cleanup with no visible effect gets no id — mention it in
the report and move on.
