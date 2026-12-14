# CLAUDE.md

Behavioral guidelines to reduce common LLM coding mistakes. Merge with project-specific instructions as needed.

**Tradeoff:** These guidelines bias toward caution over speed. For trivial tasks, use judgment.

## 1. Think Before Coding

**Don't assume. Don't hide confusion. Surface tradeoffs.**

Before implementing:
- State your assumptions explicitly. If uncertain, ask.
- If multiple interpretations exist, present them - don't pick silently.
- If a simpler approach exists, say so. Push back when warranted.
- If something is unclear, stop. Name what's confusing. Ask.

## 2. Simplicity First

**Minimum code that solves the problem. Nothing speculative.**

- No features beyond what was asked.
- No abstractions for single-use code.
- No "flexibility" or "configurability" that wasn't requested.
- No error handling for impossible scenarios.
- If you write 200 lines and it could be 50, rewrite it.

Ask yourself: "Would a senior engineer say this is overcomplicated?" If yes, simplify.

## 3. Surgical Changes

**Touch only what you must. Clean up only your own mess.**

When editing existing code:
- Don't "improve" adjacent code, comments, or formatting.
- Don't refactor things that aren't broken.
- Match existing style, even if you'd do it differently.
- If you notice unrelated dead code, mention it - don't delete it.

When your changes create orphans:
- Remove imports/variables/functions that YOUR changes made unused.
- Don't remove pre-existing dead code unless asked.

The test: Every changed line should trace directly to the user's request.

## 4. Goal-Driven Execution

**Define success criteria. Loop until verified.**

Transform tasks into verifiable goals:
- "Add validation" → "Write tests for invalid inputs, then make them pass"
- "Fix the bug" → "Write a test that reproduces it, then make it pass"
- "Refactor X" → "Ensure tests pass before and after"

For multi-step tasks, state a brief plan:
```
1. [Step] → verify: [check]
2. [Step] → verify: [check]
3. [Step] → verify: [check]
```

Strong success criteria let you loop independently. Weak criteria ("make it work") require constant clarification.

---

**These guidelines are working if:** fewer unnecessary changes in diffs, fewer rewrites due to overcomplication, and clarifying questions come before implementation rather than after mistakes.

---

## Project-specific instructions: Zenith Desklet

Zenith Desklet is a portable, lightweight desktop-widget engine for Windows,
written in Rust: skins and widgets on the desktop (system monitor, clock,
weather, prayer times, log scrollers, a macOS-style dock and more), a tray
icon, a settings app with a live desktop preview, and a supervisor that
restarts it after a crash. All of its data lives in `ZenithDeskletData/`
beside the exe.

**Status: design only.** There is no code yet. The Cargo workspace and crates
arrive in milestone M0 ([docs/ROADMAP.md](docs/ROADMAP.md)); the CI workflows
exist on both forges and skip their Rust checks until then
([docs/specs/ci-cd-and-releases.md](docs/specs/ci-cd-and-releases.md)). Until then,
the commands below describe the gate the project *will* have; say so rather
than pretending to run them.

The guidelines above are general. Zenith's own rules live in `.claude/rules/`,
split by area so a session loads only what it needs. **Read the ones your task
touches before you start** — they are requirements, not suggestions.

| Where | What |
|---|---|
| [.claude/README.md](.claude/README.md) | How the scaffolding fits together: commands, subagents, rules, templates |
| [.claude/rules/00-index.md](.claude/rules/00-index.md) | The non-negotiables in one page, and which rules file covers which area: `rust.md`, `ui.md`, `threads-and-scheduling.md`, `security.md`, `testing.md`, `build-and-run.md`, `docs-and-release.md`, `git.md`, `workflow.md` |
| [docs/TASKS.md](docs/TASKS.md) | The work ledger: `FEAT-`/`BUG-`/`CR-` ids under task versions, each with its checklist |
| [docs/GOTCHAS.md](docs/GOTCHAS.md) | Every known mistake and its fix. Read your area's section **before** fixing a bug; add an entry for every new one |
| [docs/PROPOSAL.md](docs/PROPOSAL.md) | The product authority: goals, non-goals, features, risks |

The specs:

| Document | Covers |
|---|---|
| [docs/PROPOSAL.md](docs/PROPOSAL.md) | Summary, goals with measurable targets, non-goals, users, features, risks |
| [docs/DESIGN.md](docs/DESIGN.md) | Architecture (§1–§3), data model and widget instances (§4), Windows platform layer (§5), skins, plugins, packs and the security model (§6), widget catalogue, dock and log scroller (§7), data folder and config (§8), settings app (§9), updater (§10), startup, session restore and supervisor (§11), logging (§12), visual design (§13), performance budget (§14), workspace layout (§15), testing (§16) |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Milestones M0–M5 with their exit criteria, and the open questions |
| [docs/DECISIONS.md](docs/DECISIONS.md) | The ADR log |
| [docs/specs/](docs/specs/) | One spec per area, written from `.claude/templates/spec-area.md` when an area is about to be built |

The four that bite hardest if you skip them:

- **The gate is the definition of done** (from M0 on): `cargo fmt --all
  --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`,
  `cargo test --workspace --locked -j 4`, `cargo deny check`, `cargo run -p
  zenith -- --self-test`, **and** the feature exercised in the running app with
  `--data-dir ./tmp-data`.
- **Branch → push → CI green → merge to `main` → push.** Never merge red.
- **Specs are requirements**, and a design change updates its document in the
  same commit.
- **Redraw only on change.** No game loop, no continuous repaint in the host:
  a widget renders when a value it is bound to changes or while an animation
  runs, and the performance budget in DESIGN §14 is a test, not a hope.

**Model split:** the session runs on Sonnet with Opus on call as advisor
(`claude --model sonnet --advisor opus`). Consult the advisor only before a
plan locks, when the same error appears twice, and before calling it done —
[.claude/rules/workflow.md](.claude/rules/workflow.md#the-opus-advisor).
Repository search goes to Haiku subagents; code edits stay in the session.
