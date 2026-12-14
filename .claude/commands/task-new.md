---
description: File a new FEAT, BUG or CR item in TASKS.md with the next free id
argument-hint: "<feat|bug|cr> <title> [--version <task version>] [--milestone M1]"
---

# /task-new

Request: $ARGUMENTS

Read the `## Format` section of [docs/TASKS.md](../../docs/TASKS.md) and keep to it.
You are writing a ledger entry, not code — don't start implementing.

## 1. Pick the prefix

`FEAT` new visible capability · `BUG` behaviour that contradicts its spec or
crashes · `CR` a deliberate change to existing behaviour (changed default,
renamed label, tightened guard, dropped option). If the request is really two
items, file two and link them with **Depends on**.

## 2. Allocate the id

Highest existing number for that prefix, plus one, four digits. Never reuse,
never renumber. Then update the **Latest Vacant/Free Task** block in the Format
section.

```bash
grep -oE '^### (FEAT|BUG|CR)-[0-9]{4}' docs/TASKS.md | sort
```

## 3. Work out what the item actually needs

Read the DESIGN section (or `docs/specs/<area>.md`) for the area and, for a
`BUG`, grep `docs/GOTCHAS.md` for the symptom first — a known trap changes the
steps. If the request is ambiguous or admits two readings, **ask me** instead
of writing a vague item; a vague item is worse than no item.

## 4. Write the block

Under the `--version` heading, or `## Backlog` if none was given. `--version`
is a **task version** — my batch label, not the app's release number; if the
heading doesn't exist yet, create it as `## <label> — Planned` in the file's
existing style. Keep the file's shape exactly:

```markdown
### FEAT-0012 · <title: what the user can then do>
- **State:** Pending · **Spec:** docs/DESIGN.md §<n> · **Milestone:** <M0–M5, if any>
- **Depends on:** <ids, if any>
- [ ] <concrete step>
- [ ] <concrete step>
- [ ] Test: <what it asserts>
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — <what to click or look at>
- [ ] Docs: DESIGN/spec · README · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** <who asked, what it replaces, what is out of scope>
```

The steps must be things someone can do and check, not restatements of the
title. The **App** box says what to click or look at, and on which background,
DPI or monitor where that matters. For a `BUG`, the first step is the
reproducing test. For a `CR`, the first step is the spec edit.

## 5. Report

The id, where you filed it, and one line on anything you had to assume. Don't
touch `docs/CHANGELOG.md` or `docs/CHECKLIST.md` — those move when the work
lands.
