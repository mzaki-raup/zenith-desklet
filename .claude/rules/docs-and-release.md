# Documentation and release rules

Specs are requirements. If the implementation forces a design change, change
the document **in the same commit**.

## After every change, update what it touches

1. [`docs/TASKS.md`](../../docs/TASKS.md) — the item's boxes, ticked only for
   checks that actually ran, and its **State** (`Completed` only when every box
   is ticked). Work with no item gets one filed; see [the ledger](#the-ledger).
2. [`docs/CHANGELOG.md`](../../docs/CHANGELOG.md) — one line under
   **Unreleased** for every add, change, delete or fix, in code, docs or
   deployment.
3. `README.md` — when features, requirements, build commands or restrictions
   change. Screenshots too, once there are screens: a change to what a widget
   or a settings page looks like retakes its screenshot (`docs/screenshots/`,
   from M1).
4. The affected section of `docs/DESIGN.md`, `docs/PROPOSAL.md`,
   `docs/ROADMAP.md`, or `docs/specs/<area>.md`.
5. [`docs/CHECKLIST.md`](../../docs/CHECKLIST.md) — only after the work is
   verified. States are exactly `Completed`, `In-Progress`, `Pending`.
6. [`docs/GOTCHAS.md`](../../docs/GOTCHAS.md) — an entry under the matching
   heading for every new mistake you found and fixed.
7. [`docs/DECISIONS.md`](../../docs/DECISIONS.md) — an ADR for a new
   dependency, an external endpoint, a storage or pack format, a thread or
   process change, or a platform restriction.

No summary file exists. Don't create one unless asked.

## The ledger

[`docs/TASKS.md`](../../docs/TASKS.md) holds the work itself: `FEAT-`, `BUG-`
and `CR-` items, each under one task version heading, each with its own
checklist. It is **what is to be done**; `docs/CHANGELOG.md` is what was done
and `docs/CHECKLIST.md` is how far the milestones got. Keep all three in step
and don't restate one inside another.

- Ids are allocated once and never reused or renumbered — commits, branches and
  changelog lines point at them. Commit footer: `Refs: FEAT-0001`.
- A box is ticked only after that check ran and passed. One that cannot be made
  on this machine stays unticked with the reason in **Notes**.
- `docs/TASKS.md`'s own `## Format` section is authoritative for the shape of an
  item; read it before filing one.

## Where things are

| Topic | File |
|---|---|
| The product authority: goals, non-goals, features, risks | `docs/PROPOSAL.md` |
| The design, by section (§1–§16) | `docs/DESIGN.md` |
| Milestones M0–M5 with exit criteria, and the open questions | `docs/ROADMAP.md` |
| Decisions (the ADR log) | `docs/DECISIONS.md` |
| Work items by id and task version, with checklists | `docs/TASKS.md` |
| What was done, per release and under Unreleased | `docs/CHANGELOG.md` |
| How far the milestones got (`Completed` / `In-Progress` / `Pending`) | `docs/CHECKLIST.md` |
| Every known mistake and its fix | `docs/GOTCHAS.md` |
| One spec per area, written when the area is about to be built | `docs/specs/<area>.md` |
| The original idea notes | `Ideas.md` |
| Agent-facing rules (these files) | `.claude/rules/` |

DESIGN sections most often needed:

| Area | DESIGN § |
|---|---|
| Architecture, process and thread model, command line | §1, §3 |
| Values, providers, widgets, theme tokens, instances | §4 |
| Windows windows, backgrounds, spikes, interaction | §5 |
| Skins, Rhai, security model, `.zdpack` | §6 |
| Widget catalogue, dock, log scroller | §7 (§7.2, §7.3) |
| Data folder, `config.toml` | §8 |
| Settings app | §9 |
| Updater | §10 |
| Autostart, session restore, supervisor, safe mode | §11 |
| Logging | §12 |
| Visual design (Zenith Nova) | §13 |
| Performance budget | §14 |
| Workspace layout | §15 |
| Testing | §16 |

## Release mechanics (from M5)

Nothing is released yet. The pipeline is written (OmniToaster's shape,
ADR-017) and switched off until the owner sets `ZENITH_RELEASES = on` on
Forgejo; [docs/specs/ci-cd-and-releases.md](../../docs/specs/ci-cd-and-releases.md)
is the spec, including when it is safe to switch on. The rules:

- The version lives once, in `[workspace.package] version` in the root
  `Cargo.toml`, moved only by a script — never by hand.
- Releases publish automatically from `main`, numbered from the Conventional
  Commit types. Don't tag or publish by hand.
- Release assets are a **contract** the in-app updater depends on (DESIGN §10):
  `ZenithDesklet.exe`, `ZenithDesklet-<version>-windows-x64.zip`, `latest.json`,
  `latest.json.minisig`, `SHA256SUMS.txt` and `CHANGELOG-<version>.md`.
  Renaming one breaks every installed copy.
- `THIRD_PARTY_NOTICES.md` is generated (cargo-about), never hand-edited.
