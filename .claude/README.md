# `.claude/` — agent scaffolding for Zenith Desklet

Everything here is instructions for Claude Code, not application code. The root
[CLAUDE.md](../CLAUDE.md) stays the law; these files break it into pieces that
load only when they are needed, so a session doesn't carry the whole rulebook
for a one-line fix.

The structure follows the sibling project OmniToaster, adapted to Zenith: the
same ledger, gate and branch flow, with Zenith's crates, milestones and specs.

[`docs/PROPOSAL.md`](../docs/PROPOSAL.md) is the product authority — goals,
non-goals, features, risks. [`docs/DESIGN.md`](../docs/DESIGN.md) is the
design, section by section, and [`docs/ROADMAP.md`](../docs/ROADMAP.md) the
six milestones M0–M5. These files turn those into rules a session can hold.

The work itself lives in [docs/TASKS.md](../docs/TASKS.md): `FEAT-`, `BUG-` and
`CR-` items, each under one **task version** heading, each with its own
checklist. `/dev-task v0.0.1` runs everything under that heading;
`/dev-task FEAT-0001` runs one item. A task version is the owner's batch label,
not the app's release number.

## Commands (type these)

| Command | Does |
|---|---|
| [`/dev-task`](commands/dev-task.md) | Run every `docs/TASKS.md` item under a task version, or one item by id |
| [`/task-new`](commands/task-new.md) | File a new `FEAT` / `BUG` / `CR` item with the next free id |
| [`/feat`](commands/feat.md) | Implement a feature item: spec first, branch, reuse, guards, gate, app check, docs |
| [`/bug`](commands/bug.md) | Fix a bug item: prior art first, reproducing test, smallest fix |
| [`/cr`](commands/cr.md) | Work a change request: spec edit first, then the change, then a test that the old behaviour is gone |
| [`/review`](commands/review.md) | Review the current change — three reviewers in parallel; `--file` files findings as items |
| [`/gate`](commands/gate.md) | Run the full gate and report, without fixing anything |
| [`/milestone`](commands/milestone.md) | Start, continue or finish a milestone (M0–M5) |
| [`/docsync`](commands/docsync.md) | Audit, or apply, the ledger and document updates a change owes |
| [`/gotcha`](commands/gotcha.md) | Record a mistake in `docs/GOTCHAS.md` under the right heading |

`CR` means **change request** throughout — the code review is `/review`.

## Agents (subagents, spawned by the commands or by name)

| Agent | Does | Writes code? | Model |
|---|---|---|---|
| [`rust-reviewer`](agents/rust-reviewer.md) | Reviews a diff against the project's rules — scope, crate boundaries, threads, redraw-on-change, portability, untrusted skins — most severe first | no | `opus` |
| [`ui-auditor`](agents/ui-auditor.md) | Audits widget rendering and the settings app: theme tokens, backgrounds, DPI and monitors, animation cost, preview fidelity, states, casing | no | `sonnet` |
| [`spec-guard`](agents/spec-guard.md) | Spec agreement plus the `TASKS` / `CHANGELOG` / `CHECKLIST` / README / `GOTCHAS` / ADR paperwork | no | `sonnet` |
| [`task-auditor`](agents/task-auditor.md) | Hunts unsupported ticks, id drift and version placement in `docs/TASKS.md` | no | `sonnet` |
| [`gate-runner`](agents/gate-runner.md) | Runs the gate and reports the failure with its output | no | `sonnet` |
| [`gotcha-scout`](agents/gotcha-scout.md) | Finds prior art for a symptom before the fix is written | no | `haiku` |
| [`Explore`](agents/Explore.md) (override) | Fast read-only repository and documentation search; the built-in agent, overridden to run on Haiku | no | `haiku` |

## Models

The session runs on Sonnet with Opus on call:

```bash
claude --model sonnet --advisor opus
```

Opus is consulted at three moments only: before a plan locks, when the same
error appears twice, and before calling it done — the wording is in
[workflow.md](rules/workflow.md#the-opus-advisor). `rust-reviewer` runs on Opus
as the deterministic "before done" review; the advisor adds the full-transcript
check.

Search goes to Haiku: `gotcha-scout` and the project `Explore` override.
`Grep` is a tool, not a model — a `Grep` call in the main session still runs on
Sonnet.

## Rules (read the one for the area you are touching)

[`rules/00-index.md`](rules/00-index.md) maps them and lists the
non-negotiables:
[rust](rules/rust.md) · [ui](rules/ui.md) ·
[threads-and-scheduling](rules/threads-and-scheduling.md) ·
[security](rules/security.md) · [testing](rules/testing.md) ·
[build-and-run](rules/build-and-run.md) ·
[docs-and-release](rules/docs-and-release.md) · [git](rules/git.md) ·
[workflow](rules/workflow.md).

## Templates (fill-in forms)

[area spec](templates/spec-area.md) · [ADR](templates/adr.md) ·
[bug report](templates/bug-report.md) ·
[feature request](templates/feature-request.md) ·
[milestone plan](templates/milestone-plan.md).

## The short version

- **Zenith is (from M0) a Cargo workspace.** The binary is `apps/zenith`
  (package `zenith`, exe `ZenithDesklet.exe`); the library crates are `zenith-core`,
  `zenith-render`, `zenith-skin`, `zenith-providers`, `zenith-platform-win`,
  `zenith-supervisor`, `zenith-log` and `zenith-settings` (DESIGN §15). One
  concern per crate, and **all** Windows-only code in `zenith-platform-win`.
- **The ledger is what is to be done.** `docs/TASKS.md` by id and task version;
  `docs/CHANGELOG.md` is what was done; `docs/CHECKLIST.md` is how far the
  milestones got. Ids are never reused; commits carry `Refs: <id>`; a box is
  ticked only after that check ran and passed.
- **Specs are requirements.** `docs/PROPOSAL.md`, `docs/DESIGN.md`,
  `docs/ROADMAP.md`, `docs/DECISIONS.md` and `docs/specs/*.md` are the
  contract. Implementation that forces a design change changes the document in
  the same commit.
- **The gate is the definition of done**: `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets --locked -- -D warnings`,
  `cargo test --workspace --locked -j 4`, `cargo deny check`,
  `cargo run -p zenith -- --self-test`, plus the feature exercised in the
  running app with `--data-dir ./tmp-data`. `-j 4` is mandatory on this
  machine.
- **Redraw only on change.** Providers publish values; the bus passes on only
  changes; a widget renders when a bound value changed or an animation runs.
  No game loop, no continuous repaint in the host.
- **No tokio.** Named threads and crossbeam channels; blocking `ureq` on worker
  threads; one `PostMessage` to the UI thread per batch of dirty widgets.
- **Portable.** All app data under `ZenithDeskletData/` beside the exe, no
  fallback location; the single HKCU `Run` value the one exception.
- **Imported skins are untrusted.** No native code, a Rhai sandbox with limits,
  declared permissions the user approves (DESIGN §6.5).
- **Read `docs/GOTCHAS.md`** for your area before fixing a bug, and add an
  entry for every new mistake you find.
- **Branch → push → CI green → merge to `main` → push.** Never merge red.

## Not included on purpose

No `settings.json` and no hooks: permissions and automation are the owner's
choice, and a committed allowlist would apply to everyone who clones the repo.
The model split is a launch flag (`--model sonnet --advisor opus`) or your
user-level settings; `gotcha-scout` and `Explore` carry `model: haiku` in their
frontmatter.
