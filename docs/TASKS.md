# Zenith Desklet — work ledger

Every unit of work has an **id**, lives under exactly one **task version**, and
carries its own **checklist**.

```
/dev-task v0.0.1       every item under that task version
/dev-task FEAT-0001    that one item, and nothing else
```

## Task versions are not app versions

A heading here is **the owner's batch label** — a bag of work to be done
together. It is not the application's release number, it does not have to
match it, and nothing in this file moves `[workspace.package] version`. The
app's number is decided by the release pipeline from the Conventional Commit
types, whatever this file is called.

So `## v0.0.1` here means "task batch v0.0.1". A batch may ship across two app
releases, or three batches may ship in one. Where it is worth recording which
release carried a batch, the heading gets a `> **Shipped in:**` note after the
fact.

Companion files, and what each is for:

| File | Holds |
|---|---|
| **TASKS.md** (this file) | what is to be done, by id and by task version, with its checklist |
| `CHANGELOG.md` | what was done, one line per change, under Unreleased until the app releases |
| `CHECKLIST.md` | how far the roadmap milestones have got |

---

## Format

### Ids

`FEAT-0001` · `BUG-0001` · `CR-0001` — four digits, allocated once, **never
reused and never renumbered**, because commits, branches and `CHANGELOG` lines
point at them.

| Prefix | Means |
|---|---|
| `FEAT` | new capability the user can see |
| `BUG` | behaviour that contradicts its spec or crashes |
| `CR` | change request: a deliberate change to existing behaviour that is neither new capability nor a defect (a changed default, a renamed label, a tightened guard, a dropped option) |

The next free number per prefix:

```bash
grep -oE '^### (FEAT|BUG|CR)-[0-9]{4}' docs/TASKS.md | sort | tail -5
```

### Task version headings

```
  ## v0.0.1 — Planned
  > **Shipped in:** app v0.1.0, 2027-01-15
```

(Indented here only so this example isn't itself matched as a heading — real
headings start at column 0.)

- The label is the owner's to choose: `v0.0.1`, `v3`, `sprint-11`, `2027-01`.
  One token, no spaces. Keep one style across the file so sorting stays sane.
- Status is `Planned`, `In-Progress`, or `Done <YYYY-MM-DD>` — "done" meaning
  every item in the batch is `Completed`, not that the app released.
- The optional `> **Shipped in:**` line records which app release carried the
  batch, filled in afterwards. The task version is **never** renamed to match
  the app's number, and `[workspace.package] version` is never edited by hand.
- Unscheduled work sits under `## Backlog`. An item belongs to exactly one
  heading; moving it means moving the whole `###` block.

### An item

```markdown
  ### FEAT-0012 · Acrylic and Mica backgrounds on widget windows
  - **State:** Pending · **Spec:** docs/DESIGN.md §5.1 · **Milestone:** M1
  - **Branch:** feat/m1-backdrops
  - **Depends on:** FEAT-0006
  - [ ] <step>
  - [ ] <step>
  - [ ] Test: <what it asserts>
  - [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
  - [ ] App: `--data-dir ./tmp-data` — <what to click or look at>
  - [ ] Docs: DESIGN/spec · README · CHANGELOG · CHECKLIST · GOTCHAS
  - **Notes:** <anything that would otherwise be lost>
```

Rules that keep the file honest:

- **State** is `Pending`, `In-Progress`, `Completed` or `Blocked` — the same
  vocabulary as `CHECKLIST.md`, plus `Blocked`. `Completed` only once every box
  is ticked, with one exception: when the owner closes something with boxes
  still open, the boxes **stay open** and the item's **Notes** says so and what
  went unchecked. The State is the owner's call; the boxes are the record of
  what was actually verified, and nothing may tick them on anyone's say-so.
- The last four boxes (**Test**, **Gate**, **App**, **Docs**) are on every item
  **that is still to be done**. A box is ticked only when that check actually
  ran and passed. A check that cannot be made on this machine (no second
  monitor, no Windows 10) is left unticked with the reason in **Notes** — never
  ticked optimistically.
- `Blocked` always has a reason in **Notes**.
- **Depends on** names ids. A batch runs dependencies first.
- `BUG` items get a reproducing test before the fix, so their **Test** box is
  the first thing that goes green.
- Optional fields: **Spec** (the DESIGN section or `docs/specs/<area>.md` the
  item must match), **Milestone** (`M0`–`M5`, from `docs/ROADMAP.md`),
  **Branch**, **Depends on**, **Source** (where the request came from) and
  **Verified** (what the `Completed` claim rests on).
- **Spike** items (M0) end in an ADR in `docs/DECISIONS.md`, not in a feature;
  their **Test** box is the measurement the ADR records.

### Commits

Reference the id in the footer so history maps back to the ledger:

```
feat(zenith-platform-win): per-pixel transparent widget window

Refs: FEAT-0005
```

### Latest Vacant/Free Task

```
Version : v0.0.1
Features : FEAT-0015
Bugs : BUG-0001
Change Request : CR-0002
```

---

## v0.0.1 — Done 2026-12-16

Milestone M0 — platform spikes and the foundation
([ROADMAP.md](ROADMAP.md#m0--platform-spikes--12-weeks)). Nothing here may
start until the owner says yes to M0, except FEAT-0010 (CI/CD), which the
owner asked for ahead of it on 2026-12-14.

### FEAT-0001 · The Cargo workspace builds and the gate runs on it
- **State:** Completed · **Spec:** docs/DESIGN.md §15 · **Milestone:** M0
- **Branch:** feat/m0-platform-spikes
- [x] Root `Cargo.toml` with `[workspace.package]` (version, edition 2024, MIT licence) and `[workspace.lints]`; members `apps/zenith`, `crates/zenith-core`, `crates/zenith-render`, `crates/zenith-platform-win`, `crates/zenith-log` (the rest join in the milestone that needs them)
- [x] `apps/zenith` builds `ZenithDesklet.exe`; release builds use the GUI subsystem, debug builds keep the console
- [x] `rust-toolchain.toml`, `.cargo/config.toml` (`+crt-static`) and `deny.toml` used as committed
- [x] Test: a manifest test fails on any `path` dependency that also carries a `version`
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `cargo build --release -p zenith`; the exe runs from a copied folder on a machine without the VC++ redistributable (or say it could not be checked)
- [x] Docs: DESIGN §15 · README build section · CHANGELOG · CHECKLIST · ADR-001 status
- **Notes:** Checked 2026-12-14: fmt, clippy -D warnings, test --workspace --locked -j 4 (manifest tests 3 of 3) and deny check pass; the full gate with `--self-test` passed once FEAT-0004 landed. `dumpbin /dependents target\release\ZenithDesklet.exe` lists only KERNEL32.dll, ntdll.dll and api-ms-win-core-synch-l1-2-0.dll (no VCRUNTIME140, no api-ms-win-crt-*), so the static CRT is in; not yet run on a clean machine without the redistributable, so the App box stays open. DESIGN §15 needed no change. Hosting is decided (ADR-017: Forgejo `origin`, GitHub mirror, CI on this machine); the CI workflows exist (FEAT-0010) and start running the Rust checks once this item adds `Cargo.toml`. Closed by the owner on 2026-12-16 with the App box still open: the exe was never run on a machine without the VC++ redistributable, and the `dumpbin` list above is the evidence it needs none.

### FEAT-0002 · The portable data folder is found, proven writable, or refused
- **State:** Completed · **Spec:** docs/DESIGN.md §8.1 · **Milestone:** M0
- **Branch:** feat/m0-platform-spikes
- **Depends on:** FEAT-0001
- [x] Resolve `ZenithDeskletData/` beside the exe, or `--data-dir <path>`
- [x] Prove writability with a uniquely named probe file (`.zenith-write-probe-<pid>-<counter>`), deleted on success
- [x] Not writable → a clear message naming the folder, exit non-zero, nothing created; no fallback location
- [x] Strip the `\\?\` prefix from stored and shown paths (keep it past 260 characters), on both sides of every `starts_with`
- [x] Test: resolution, the refusal, eight threads resolving the same folder at once, and the existing-path case of containment
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: run with `--data-dir ./tmp-data` and see the subtree created; run against a folder denied by ACL and see the message and no folder contents
- [x] Docs: DESIGN §8.1 · CHANGELOG · CHECKLIST · GOTCHAS if anything bites
- **Notes:** Checked 2026-12-14. Tests: 10 in `zenith-core` (resolution, refusal with nothing created, eight threads at once, containment for existing, missing and `..` paths, `\\?\` both sides). App: `--data-dir ./tmp-data` creates the folder and `logs/`; a folder denied write by ACL (icacls) is refused by name in both cases, "can't create" (missing) and "can't write" (existing), exit 1, nothing inside. A plain run shows the same message in a dialog; the dialog itself was not looked at.

### FEAT-0003 · Logging by category, and a crash report on panic
- **State:** Completed · **Spec:** docs/DESIGN.md §12, §11.3 · **Milestone:** M0
- **Branch:** feat/m0-platform-spikes
- **Depends on:** FEAT-0002
- [x] `zenith-log`: `tracing` with one rolling file per category (start with activity, error, render, config, supervisor, perf), levels from `config.toml` or defaults
- [x] Background log thread through a bounded channel; dropped-lines note when it can't keep up
- [x] Panic hook writes `crash/<date>-<time>.txt`: version, Windows build, message, backtrace, last 200 log lines, with `<data>` and `<app>` redacted
- [x] Test: category routing, rotation, redaction of the data folder and the exe folder, and a flush that waits for the line rather than relying on dropping the guard
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: run, see the category files appear; force a panic in a debug-only path and read the crash report
- [x] Docs: DESIGN §12 · CHANGELOG · CHECKLIST
- **Notes:** Checked 2026-12-14. Tests: 14 in `zenith-log` plus the panic test through the exe. App: a host run writes `logs/activity.log` with local times (+08:00); `--debug-panic` (debug builds only) writes `crash/2026-12-14-201500.txt` with the version, `Windows 10.0.26300`, the message, location, backtrace and the last log line, the data folder shown as `<data>`. Levels come from defaults until `config.toml` is read (M1); the newest-20 limit on crash reports and the active skin, widget and provider in the report arrive with the supervisor and providers (M1). Own writer thread instead of `tracing-appender`: ADR-012 amended.

### FEAT-0004 · The command line, including `--self-test`
- **State:** Completed · **Spec:** docs/DESIGN.md §3 (command line) · **Milestone:** M0
- **Branch:** feat/m0-platform-spikes
- **Depends on:** FEAT-0002, FEAT-0003
- [x] `--data-dir`, `--host`, `--version`, `--help`; an unknown flag is named, not ignored
- [x] `--self-test`: one flushed line per check, the check's name printed before its verdict; exit non-zero on any failure; no window, no tray icon
- [x] Release exe attaches to the parent console for `--version`, `--help` and `--self-test` output
- [x] Test: each flag through the real exe; no test opens a window
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `ZenithDesklet.exe --version` and `--self-test` from a terminal, against the release build
- [x] Docs: DESIGN §3 · README · CHANGELOG · CHECKLIST
- **Notes:** Checked 2026-12-14: 6 parser tests and 6 tests through the real exe (`apps/zenith/tests/cli.rs`); `scripts/smoke-test.ps1` passes on the release build; in a real terminal the release exe prints `--version`, `--help` and `--self-test` output, and piped output is still captured. Until the supervisor arrives in M1, a plain run (no flags) starts the host in the same process, as `--host` does (owner, 2026-12-14). No stub supervisor. `--self-test`, `--version` and `--help` never take the single-instance mutex, open a window or add a tray icon, so a gate run works while a dev copy is open.

### FEAT-0005 · Spike: the present path for per-pixel transparent widget windows
- **State:** Completed · **Spec:** docs/DESIGN.md §5.2 (spike 1) · **Milestone:** M0
- **Branch:** feat/m0-platform-spikes
- **Depends on:** FEAT-0001
- [x] `WS_EX_LAYERED` + `UpdateLayeredWindow` from a `tiny-skia` buffer
- [x] `WS_EX_NOREDIRECTIONBITMAP` + DirectComposition from the same buffer
- [x] Measure both for a 180×180 widget redrawn once a second: private working set, CPU, GPU, visual quality at 100% and 150%
- [x] Test: the measurements, recorded in the ADR
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: both windows on the desktop over a light and a dark wallpaper
- [x] Docs: ADR in DECISIONS (amends ADR-008) · DESIGN §5.2 · CHANGELOG · CHECKLIST
- **Notes:** Checked 2026-12-15 with release builds of `spike_layered` and `spike_dcomp` (examples in `zenith-platform-win`). Measured: 1.4 MB vs 16.7 MB private working set, CPU 0.005 % vs 0.002 %, GPU 0 vs 3.7 MB shared. Seen: identical over dark and light wallpaper, no edge fringe; both drag, survive Win+D and Win+M, and redraw sharp at 150 % and back at 100 % while running. Not checked: Windows 10, a second monitor. "Test" is the measurement script run, recorded in ADR-020; the spikes have no unit tests.

### FEAT-0006 · Spike: acrylic and Mica on a small borderless, non-activated window
- **State:** Completed · **Spec:** docs/DESIGN.md §5.1, §5.2 (spike 2) · **Milestone:** M0
- **Branch:** feat/m0-platform-spikes
- **Depends on:** FEAT-0005
- [x] `DWMWA_SYSTEMBACKDROP_TYPE` with `DWMSBT_TRANSIENTWINDOW` and `DWMSBT_MAINWINDOW` on a captionless, never-activated popup
- [x] Check whether the backdrop shows while inactive; try the fallbacks (translucent solid, a cached blurred wallpaper crop)
- [x] Test: what rendered on which Windows build, recorded in the ADR
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: each backdrop seen on screen, active and inactive
- [x] Docs: ADR in DECISIONS · DESIGN §5.1 · CHANGELOG · CHECKLIST
- **Notes:** Windows 10 is supported (ADR-018), so its behaviour is part of this spike; it is checked only if a Windows 10 machine or VM is available, otherwise recorded as not checked. Checked 2026-12-15 on Windows 11 26300 (examples `spike_backdrop`, `spike_wallcrop`). Acrylic, Mica and Tabbed showed a flat fill in every variant (inactive, active, framed, non-tool); the owner looked and confirmed that only the undocumented accent blur blurs. Windows' own Mica also looked flat on this machine, so a machine where Mica renders was not observed. Fallbacks tried: the translucent solid (FEAT-0005's disc) and the blurred wallpaper crop, which matched the wallpaper over light and dark, re-cropped after a drag, rebuilt in 5–17 ms and idled at 1.7 MB. Chosen: the crop (ADR-021). "Test" is the measurements and the owner's look, recorded in ADR-021; the spikes have no unit tests. Not checked: Windows 10.

### FEAT-0007 · Spike: "on desktop" z-order that survives Win+D and an Explorer restart
- **State:** Completed · **Spec:** docs/DESIGN.md §5.2 (spike 3) · **Milestone:** M0
- **Depends on:** FEAT-0005
- [ ] Try the `WorkerW` / `Progman` layer, and `HWND_BOTTOM` with `WM_WINDOWPOSCHANGING` plus the shell "show desktop" event
- [x] Each tried against Win+D, Win+M, Explorer restart, a full-screen app, and a second virtual desktop
- [x] Test: the behaviour table, recorded in the ADR
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: each case done by hand
- [x] Docs: ADR in DECISIONS · DESIGN §5.2 · CHANGELOG · CHECKLIST
- **Notes:** Checked 2026-12-15 on Windows 11 26300, one monitor at 100 %, with example `spike_zorder` (modes `bottom`, `owned`, `progman`, `workerw`, `normal`, and `--cover` for a monitor-sized window standing in for a full-screen app). The table is in ADR-022. The first box stays open: the `WorkerW`/`Progman` layer and `HWND_BOTTOM` were tried, the shell "show desktop" event was not built, because the widgets stayed visible through Win+D without it. The first round sent the `WorkerW` message in every mode; a second round without it found `HWND_BOTTOM` once below `Progman`, so the decision is a window owned by `Progman`. Explorer was restarted twice, each time with the owner's OK. Once, after the first restart, all widgets vanished for a while on Win+D and came back; cause unknown, not seen again. Not checked: Windows 10, a second monitor, a real full-screen game.
  Closed by the owner on 2026-12-15 with the first box still open: the shell "show desktop" event was never built or tried. If on-desktop widgets vanish on Win+D in M1's long sessions, ADR-022's `EVENT_SYSTEM_FOREGROUND` fallback is the next step.

### FEAT-0008 · A clock widget on the desktop: drag, lock, click-through, per-monitor DPI
- **State:** Completed · **Spec:** docs/DESIGN.md §5.2, §5.3 · **Milestone:** M0
- **Depends on:** FEAT-0005, FEAT-0007
- [x] A borderless widget window showing the time, drawn with `tiny-skia` + `cosmic-text` and the bundled JetBrains Mono Nerd Font
- [x] Redraws once a second, aligned to the second boundary, and at no other time
- [x] Drag to move; lock; click-through when locked (Ctrl held still allows interaction)
- [ ] `WM_DPICHANGED` handled when dragged across monitors; brought back if its monitor disappears
- [x] Test: tick alignment; nothing renders between ticks
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: release build idles under 15 MB private working set and ~0 % CPU in Task Manager; drag, lock and click-through by hand; DPI across monitors if a second monitor is available
- [x] Docs: DESIGN §5 · README status · CHANGELOG · CHECKLIST
- **Notes:**
  - App (2026-12-15, release build, one 1920×1080 monitor): 1.6 MB private working set and 47 ms of CPU in 60 s idle. The clock's own pixels (PrintWindow) showed it ticking in Windows' 12-hour format with the locale's PM. Started at (5000, −400), it was brought to (1711, 0). A sent `WM_SETTINGCHANGE "intl"` re-read the format; a sent `WM_TIMECHANGE` redrew. The owner checked by hand and reported all working: drag and snap, Alt for freeform, the menu closing on a click away and on Esc, lock, click-through with Ctrl, Z-order, Exit, and 150 % scaling.
  - The DPI box stays open: there is one monitor, so `WM_DPICHANGED` was exercised by a scaling change, not by a drag across monitors, and bring-back by an off-screen start, not by unplugging a monitor. Neither cross-monitor check could be made on this machine. Closed by the owner on 2026-12-15 with this box still open; both checks wait for a machine with a second monitor.
  - The widget reads the clock on its own timer until M1's bus and scheduler; Exit in its menu is temporary and moves to the tray in FEAT-0009; its position, lock and z-order are not saved until `layout.toml` (M1); `[snap]` is not read from `config.toml` until M1.
  - `RUSTSEC-2026-0192` (ttf-parser unmaintained, through cosmic-text 0.19) is ignored in `deny.toml` until M3, by the owner's choice: until skins can bring fonts, only the bundled, hash-checked fonts are parsed (ADR-019).

### FEAT-0009 · The tray icon and a single instance
- **State:** Completed · **Spec:** docs/DESIGN.md §5.3, §11.3 · **Milestone:** M0
- **Depends on:** FEAT-0008
- [x] `tray-icon` + `muda`: Show/Hide all, Lock all, Exit
- [x] Named mutex `Local\ZenithDesklet`; a second launch hands over to the first instead of starting
- [ ] A dead run's tray icon is removed on the next start without relying on a GUID tied to the exe's path
- [x] Test: the single-instance guard (tests that claim it take turns)
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: the menu works; a second launch doesn't add a second icon; after killing the process the old icon is gone on the next start
- [x] Docs: DESIGN §5.3 · README · CHANGELOG · CHECKLIST
- **Notes:**
  - Checked 2026-12-15 (release build, `--data-dir ./tmp-data`): the exe carries the app icon (resource 1, `apps/zenith/zenith.rc`). A second launch exits 0 and the first logs `HandedOver`; the notification area, listed through UI Automation, held one Zenith Desklet button. 1.9 MB private working set idle with the clock and the tray. The owner checked the tray menu by hand; the log shows Hide All, Show All, Lock All, Unlock All and Exit.
  - Unlock All was added at the owner's request: the item reads Unlock All once every widget is locked (DESIGN §5.3).
  - The tests claim mutexes with a name of their own per process and test, so they don't need to take turns and a running copy never collides with them.
  - The dead-icon box stays open. The tray records its window and icon id in `session/tray.toml` and sends `NIM_DELETE` for them on the next start. On this machine Explorer dropped a killed run's icon by itself within a second (UI Automation: one button running, none after the kill, one after the restart), so the next start logged "already gone" and the removal itself never ran against a real leftover. This taskbar runs Windhawk mods, so stock Windows 11 and Windows 10 may still leave the icon; not checked. Closed by the owner on 2026-12-16 with this box still open; the cleanup waits for a machine where a killed run leaves its icon behind.
  - The delete does work from another process: with the host running, `NIM_DELETE` for its recorded window and id 2, sent from a separate PowerShell process, removed its icon (UI Automation: one button, then none). A tray Exit then removed `session/tray.toml`.
  - `tray-icon` 0.24 gives the icon id 2, not 1 (the builder spends the counter's first value); the tray finds its id with `NIM_MODIFY` instead of assuming it.
  - The host does not exit on a polite close request (`taskkill` without `/F` left it running). Logoff and shutdown as clean exits are DESIGN §11.3 work for M1.

### FEAT-0010 · CI/CD on Forgejo and the GitHub mirror
- **State:** Completed · **Spec:** docs/specs/ci-cd-and-releases.md · **Milestone:** M0
- **Branch:** feat/m0-ci-cd
- [x] `.forgejo/workflows/ci.yml` and `release.yml`, `.github/workflows/ci.yml` and `release.yml`, adapted from OmniToaster; cargo steps skipped until `Cargo.toml` exists
- [x] Release scripts: plan, version, notes, build and package, verify, smoke test, mirror push, sync back, notices (`scripts/`, `about.toml`, `about.hbs`)
- [x] Releases off until the Forgejo variable `ZENITH_RELEASES` is `on`
- [x] `keys/README.md`: Zenith's own key, generated by the owner; secrets and setup in the spec §8–§9
- [x] Test: every script parses; the planner's Pester tests pass (40 of 40); the four workflows parse as YAML
- [ ] Owner: signing key generated, `keys/minisign.pub` committed, `ZENITH_MINISIGN_KEY` on both forges, mirror token and URL on Forgejo, Actions enabled, runner serving this repository at capacity 1
- [x] CI: a branch push runs Forgejo's `ci.yml` green; GitHub's `ci.yml` is green on a pull request or on `main`; a merge to `main` posts "Releases are off" and publishes nothing
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test (from FEAT-0001; the cargo steps have nothing to run before it)
- [x] Docs: spec · DESIGN §10 · ADR-017 amended · git and release rules · CHANGELOG · CHECKLIST
- **Notes:** Asked for by the owner ahead of M0. CI checked 2026-12-14: Forgejo `ci.yml` run 1 green on `feat/m0-ci-cd` (40 of 40 Pester tests, Rust checks skipped with no `Cargo.toml`); after the fast-forward to `main`, GitHub `CI` green and Forgejo `release.yml` run 2 green with the notice "Releases are off", no tag and no release on either forge. Also checked 2026-12-14: key id 6556FCD453C4CF92, `keys/minisign.pub` matches the secret key, which signs without a password through the exact `Start-Process` call in `build-and-package.ps1`; `ZENITH_MINISIGN_KEY` is on GitHub; Forgejo is 9.0.3 (repository variables supported) with Actions on. Forgejo's secrets were not checked (the owner chose to skip it), so the Owner box stays open; the first push and mirror run will show them. The release path cannot run before M0 (no workspace) and must not be switched on before M4 (the update-source marker) — spec §5. Gate checked 2026-12-16: Forgejo `ci.yml` run 15 on `f62540a` ran the cargo steps and the smoke test (`self-test: passed`). Closed by the owner on 2026-12-16 with the Owner box still open; checking Forgejo's secrets moved to FEAT-0014 (M4), where the first release run exercises them.

### CR-0001 · The executable is `ZenithDesklet.exe`
- **State:** Completed · **Spec:** docs/DESIGN.md §3, §10 · docs/specs/ci-cd-and-releases.md §6 · **Milestone:** M0
- **Source:** owner request, 2026-12-14
- **Branch:** feat/m0-platform-spikes
- [x] Every mention of `zenith.exe` and `Stop-Process -Name zenith` in docs, rules, scripts and both forges' workflows now says `ZenithDesklet.exe` / `-Name ZenithDesklet`; the Cargo package stays `zenith` (`cargo run -p zenith`)
- [x] The release-asset contract names `ZenithDesklet.exe`; nothing was released under the old name, so no installed copy depends on it
- [x] `apps/zenith` builds `ZenithDesklet.exe` (`[[bin]] name`), with FEAT-0001
- [x] Test: the smoke test and the release build find `ZenithDesklet.exe` (CI on both forges)
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `target/release/ZenithDesklet.exe --version`, and Task Manager shows `ZenithDesklet.exe`
- [x] Docs: DESIGN §1, §3, §10 · rules · spec · scripts · CHANGELOG
- **Notes:** The single-instance mutex stays `Local\ZenithDesklet`, and the data folder stays `ZenithDeskletData`. Checked 2026-12-16: Forgejo `ci.yml` run 15 and GitHub CI on pull request 1 built `target/release/ZenithDesklet.exe` and its smoke test passed; the gate passed locally; `ZenithDesklet.exe --version` printed `Zenith Desklet 0.0.0`, and the running host's process name was `ZenithDesklet` (read through `Get-Process`, the name Task Manager shows, not by eye in Task Manager).

### FEAT-0012 · The app icon in every size it is used at
- **State:** Completed · **Spec:** .claude/rules/build-and-run.md (Assets) · **Milestone:** M0
- **Branch:** feat/m0-platform-spikes
- **Source:** owner request, 2026-12-14 (master `assets/icon/zenithdesklet.png`, 512×512 RGBA)
- [x] `scripts/generate-icons.ps1` regenerates every size from the master; sizes are never edited by hand
- [x] `assets/icon/ZenithDesklet.ico`: 16, 20, 24, 32, 40, 48, 64, 96, 128, 256 for the exe and the tray (16 DIP at 100–250 %)
- [x] `assets/icon/png/zenithdesklet-<n>.png`, 16–512, for the settings window and the README
- [x] README shows the 128 px icon
- [x] App: every size looked at on a light and a dark background, enlarged
- [x] Docs: README · CHANGELOG
- **Notes:** Checked 2026-12-14. Edges are clean on both backgrounds. At 16–24 px the illustration reads as a colourful tile, not as widgets; a simpler small-size master would need the owner's artwork. The icon goes into the exe and the tray with FEAT-0009, which needs a resource step in the build.

---

### FEAT-0013 · Drag snapping: freeform, grid, screen edges and other widgets, with gaps
- **State:** Completed · **Spec:** docs/DESIGN.md §5.3, §8.3 · **Milestone:** M0
- **Branch:** feat/m0-platform-spikes
- **Depends on:** FEAT-0005
- **Source:** owner request, 2026-12-15
- [x] Snap geometry in `zenith-core` (`snap`): grid, the work area's edges and other widgets' edges, each on or off; an edge gap and a widget gap (0 = flush); edge and widget snaps win over the grid inside the threshold; all off = freeform
- [x] Alt held during a drag = freeform for that drag
- [x] Wired into a widget window through `WM_MOVING` (example `spike_snap`, three widgets in one process); FEAT-0008's clock uses the same code
- [x] Test: each rule in `snap`, the gaps, the threshold, the precedence, DPI scale, freeform
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: drag a spike widget to each work-area edge and against another widget, with gap 0 and gap 8, on the grid, freeform, and with Alt held
- [x] Docs: DESIGN §5.3, §8.3 · CHANGELOG · CHECKLIST
- **Notes:** Owner's choices, 2026-12-15: separate toggles, two gap sizes, the work area (not the whole monitor) as the screen edge, a new M0 item tried on a spike. The settings are `[snap]` keys in `config.toml`, read once the config model exists (M1); until then the spike takes them as flags. Checked by hand 2026-12-15 on `spike_snap` (three widgets, `--topmost` so drops land over Notepad, which the screenshot tool allows): with the defaults, the top-left edge gap (8), a widget 8 px beside another and 8 px from the top, the right and bottom edges of the work area (3652 and 1876 on a 3840 x 2064 work area), the grid (1003, 604 -> 1000, 608) and a drop past the threshold falling to the grid; with both gaps 0, flush to the corner and to the neighbour; with all three off, the exact drop point. The display switched between 1920 x 1080 and 3840 x 2160 by itself during the session; the checks ran at both. Alt is read with `GetAsyncKeyState` (the widget's thread never sees the key, GOTCHAS), but the screenshot tool doesn't hold a modifier through a drag, so the owner tried Alt by hand on 2026-12-15 and reported it working; the spike logged Alt seen on 125 drag steps (freeform) and 830 snapped steps.

## Backlog

Milestones M1–M5 are filed with `/milestone M<n> start` when they begin; an
item already here moves under that milestone's task version instead of being
filed again.

### FEAT-0014 · Forgejo's release secrets work on the first release run
- **State:** Pending · **Spec:** docs/specs/ci-cd-and-releases.md §8–§9 · **Milestone:** M4
- **Source:** FEAT-0010's Owner box, moved here by the owner on 2026-12-16
- **Depends on:** FEAT-0010
- [ ] `ZENITH_MINISIGN_KEY` on Forgejo signs `latest.json` in the release job, and the signature verifies against `keys/minisign.pub`
- [ ] The mirror token and URL on Forgejo let the release job fast-forward GitHub and push the tag
- [ ] Test: the first release run with `ZENITH_RELEASES = on` publishes every asset in the contract on both forges
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: the in-app updater (M4) finds and verifies that release
- [ ] Docs: spec · CHANGELOG · CHECKLIST
- **Notes:** The secrets can only be exercised once releases are switched on, which the spec forbids before M4 (the update-source marker).

### FEAT-0011 · Code Scroller widget
- **State:** Pending · **Spec:** docs/DESIGN.md §7.5, §14 · **Milestone:** M3
- **Source:** owner request, 2026-12-14
- [ ] `textfile` provider: `file`, `folder`, `text` and `sample` sources through a bounded read-ahead buffer (2,000 lines), long lines cut at 1,000 characters, UTF-8 and UTF-16 with a BOM, hex view for non-text files
- [ ] Widget: Continuous and One Round, Smooth Scroll and Typewriter, speed in Settings and with Ctrl + wheel, Review Pauses, Start At, built-in syntax colours from theme tokens
- [ ] Frame clock stopped when paused, hidden or at the end of One Round
- [ ] Test: buffer stays bounded on a multi-GB file; hex view for binary input; highlighter tokens; One Round stops the clock
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — a large source file and a binary file in both modes and both motions; CPU under 1.5 % at 30 fps for a 400×300 instance, 0 % paused or hidden
- [ ] Docs: DESIGN §7.5 · README · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** Designed ahead of M3 (DESIGN §7.5, PROPOSAL G1 amended for animating widgets). Filed now so the design commit has an id; nothing is built before M3.
