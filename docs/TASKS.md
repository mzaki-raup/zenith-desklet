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
Version : v0.0.4
Features : FEAT-0065
Bugs : BUG-0004
Change Request : CR-0004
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

## v0.0.2 — Done 2026-12-24

Milestone M1 — engine core, system widgets, session restore and supervisor
([ROADMAP.md](ROADMAP.md#m1--engine-core-system-widgets-session-restore-and-supervisor--45-weeks)).
Filed 2026-12-16 with the owner's answers: the exit criteria, the crash-loop behaviour,
Volume actions in M1 and a CI probe before perf-smoke is placed.

### FEAT-0015 · Perf-smoke tool, and whether CI can present a window
- **State:** Completed · **Spec:** docs/DESIGN.md §14, §16 · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- [x] A CI step on both forges creates and presents a layered window with a timeout and logs whether it worked; the result decides whether perf-smoke runs windowed in CI or headless there with the windowed run a local gate step (owner, 2026-12-16)
- [x] `scripts/perf-smoke.ps1`: starts the host for 60 s, samples private working set and CPU time, normalises CPU to 4 cores, warns above budget and fails above budget + 20 % (the fixed six-widget layout joins with FEAT-0025, the supervisor's own measure with FEAT-0028)
- [x] Startup to widgets visible logged under `perf` (process start to the first present)
- [x] Run in CI on both forges in the mode the probe allows
- [x] Test: perf-smoke fails on an over-budget fake measurement and passes on an in-budget one
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — perf-smoke against the M0 clock, then against each widget as it lands; the CI log shows the probe result
- [x] Docs: DESIGN §14, §16 · testing.md · spec ci-cd-and-releases · CHANGELOG · CHECKLIST
- **Notes:** Built first so every later item is measured as it lands. The exit criterion is *under* the §14 budget; +20 % is only CI's failure line.
  - Probe, 2026-12-16 (`02fa4c1`): the widget was presented on all three — locally (session 1, first present 37 ms after process start), on GitHub's runner (session 2, interactive, 29 ms) and on Forgejo's runner on this machine (session 0, not interactive, 33 ms; only its tray icon failed, with no Explorer in session 0). So perf-smoke runs windowed in CI on both forges, as the owner chose. Session 0 has no visible desktop, so CI's figures measure the real code paths but not what a user sees; the local run stays the check for that.
  - The widget used to ignore `UpdateLayeredWindow`'s result; it now logs the first present under `perf` and the first failure under `render`.
  - Perf-smoke is a PowerShell script beside the other CI scripts rather than a `tools/` crate: it only starts a process and reads counters, and Pester tests its budget arithmetic (4 tests). It measures private working set (Task Manager's figure), not `GetProcessMemoryInfo`'s committed private bytes; DESIGN §14 now says so.
  - Local run, 2026-12-16, release build, the M0 clock: 1.9 MB private working set, 0 ms of CPU in 60 s (Windows counts CPU in 15.6 ms steps, so a few microseconds a second often never registers), first present 45 ms. A run with a 1 MB RAM budget failed with exit code 1 and left no scratch folder.
  - CI, 2026-12-16 (`e924007`): GitHub 1.7 MB, 16 ms of CPU in 60 s (0.007 %), first present 16 ms; Forgejo run 21 1.6 MB, 62 ms (0.026 %), 37 ms, and 44 of 44 Pester tests. Each later item runs perf-smoke for its own App check; testing.md needed no change.

### FEAT-0016 · Values, the data bus, the scheduler and the worker pool
- **State:** Completed · **Spec:** docs/DESIGN.md §3, §4.1, §4.2 · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0015
- [x] `Value`, `Key`, the `Provider` trait in `zenith-core`
- [x] Bus: compares each value with the last (per-element epsilon), marks subscribed widgets dirty, merges dirty marks into one `PostMessage` per batch through a bounded channel that coalesces
- [x] Scheduler thread: each instance's next due time (scanned; no heap needed at this size), interval = minimum of subscribers and never below `min_interval()`, bounded waits (≤ 60 s) with a clock re-check, re-plan on resume and on a clock change (the midnight re-plan moved to FEAT-0024)
- [x] Worker pool (2 named threads, started with the first blocking provider) for `is_blocking()` providers; providers shared by `(type, params)`; a provider with no active subscribers stops
- [x] Hide All (and a hidden widget) pauses its subscriptions, so its providers stop sampling (they keep their state until the last unsubscribe)
- [x] The M0 clock moves onto the bus and the scheduler (no timer of its own)
- [x] Test: epsilon diffing, dirty-mark merging, scheduler order, sharing by `(type, params)`, interval = minimum, pause and resume, a stopped provider with no subscribers
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the clock still ticks on the second; Hide All stops the time provider (log); idle CPU unchanged from M0
- [x] Docs: DESIGN §3, §4 · ADR (crossbeam, chrono if used) · CHANGELOG · CHECKLIST
- **Notes:**
  - Built as planned with the advisor's corrections, and differing from the boxes' wording in four places, each written into DESIGN §3: the scheduler keeps each instance's due time and scans for the earliest (dozens at most, so no heap); it waits with crossbeam's `select!` timeout, at most 60 s, instead of a condvar; the pool has 2 threads and starts with the first blocking provider; Hide pauses the subscription rather than unsubscribing, so a provider keeps its state, and only the last unsubscribe drops it. The midnight re-plan has nothing to serve yet (`time` samples every second) and comes with the Calendar (FEAT-0024); a time-zone change reaches the clock within a second because `time` reads the offset at each sample.
  - The bus clears its "notified" flag before taking the dirty marks, so a publish in between is never lost; a notification that can't be sent (no window yet) is tried again. The host subscribes only once the window reports `Ready`, and a new or resumed subscription samples at once.
  - `zenith-providers` joined the workspace with `time` only (DESIGN §15); the Windows UTC offset is passed in as a function, so the crate has no Windows dependency. The `provider` log category was added here (FEAT-0029 keeps `animation`). `Value::Time` is an instant and an offset, not `chrono`.
  - Tests: 17 new (value 2, provider 1, bus 4, scheduler 8 with a fake clock plus two thread tests with 10 s limits, time 2). The self-test samples the `time` provider.
  - Checked 2026-12-16, release build, `--data-dir ./tmp-app`: two window captures read 2:24:01 PM and 2:24:04 PM; Hide (posted tray command) logged "WidgetId(1)'s subscriptions paused" in `provider.log`, Show "resumed", and captures after Show read 2:24:37 PM and 2:24:42 PM; Exit returned 0. Perf-smoke: 2.4 MB private working set (M0: 1.9 MB; the scheduler thread), 62 ms of CPU in 60 s (0.026 % on a 4-core basis), first present 50 ms. Idle CPU against M0: M0 read 0–47 ms in 60 s on this machine, this build 62 ms, one 15.6 ms step above M0's highest; both round to ~0 %.
  - Bring-back regressed and was fixed before closing (advisor's catch): with the clock waiting for its first bus value, bring-back placed a 1×1 window. Reproduced with the debug build and `ZENITH_DEBUG_AT=5000,-400` on the 3840-wide display: back at (3839, 0) to (4048, 59), almost all off-screen. Fixed by drawing a full-size placeholder (dashes in the widest text) until the first sample: back at (3631, 0) to (3840, 59). GOTCHAS has the entry.
  - The re-plan wiring was checked in the running app: a posted `WM_TIMECHANGE` and a `WM_POWERBROADCAST` with `PBT_APMRESUMEAUTOMATIC` each logged `ClockChanged` / `Resumed` in `activity.log` and "every provider sampled now" in `provider.log`.
  - Known and left: after Show All the layered window shows its last bitmap for the few milliseconds until the resumed sample arrives.

### FEAT-0017 · Provider fault isolation
- **State:** Completed · **Spec:** docs/DESIGN.md §3 (fault isolation) · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0016
- [x] Every `sample()` inside `catch_unwind`; a panicking or failing provider is marked faulted, its widgets show "unavailable"
- [x] Retry with backoff 5 s, 30 s, 2 min, 10 min, then the normal schedule
- [x] A provider over its timeout (2 s local, 10 s network) is abandoned and logged as slow
- [x] Test: a test provider that panics, errors and hangs: faulted, backoff timings, abandoned after the timeout, the others keep sampling
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — a debug-only faulty provider shows "unavailable" on its widget and recovers (the others updating meanwhile moved to FEAT-0024: the clock is the only widget yet)
- [x] Docs: DESIGN §3 · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:**
  - The backoff box read as: the n-th fault in a row waits 5 s, 30 s, 2 min, then 10 min for every later one, and never less than the normal next sample; a good sample goes back to the normal schedule (and logs "recovered"). Hide/Show and a new subscriber wait for the retry; Replan (resume, clock change) retries at once and keeps the count.
  - The timeout box as built: `Provider::timeout()` (2 s local, 10 s blocking). Only a blocking sample can be abandoned: a new worker takes its place, and the stuck worker exits when its sample returns. A local one runs on the scheduler thread and is measured when it returns. Either way it counts as a fault, its widgets show "timed out" and its values are dropped. A sample that never returns keeps its provider in the stuck thread, so it is never retried; its widgets show "timed out" until the host restarts.
  - Fixed after the first commit (advisor's review): each abandoned sample added a worker for good, so a fetch overrunning at every retry would have added about 144 threads a day. The job now carries an "abandoned" flag and only its own worker retires; a shared count would retire a healthy worker while the stuck one never returns. A test with a provider overrunning its timeout five times keeps the pool at ≤ 3 workers and back to 2. The caught-panic log line is now redacted like a crash report.
  - A caught panic writes no crash report: `CrashContext::caught` asks `zenith_core::scheduler::sampling()`, and the hook logs the message and location under `provider` instead.
  - The clock draws dashes (`--:--:-- PM`) for "unavailable"; the reason is not drawn (a panic message can hold paths, and redaction covers logs, not the desktop).
  - Tests: 6 new in `scheduler` (backoff steps and reset, never sooner than normal, resume waits but replan retries, abandon and late return, a panicking, failing and hung provider beside a good one, a slow sample's values dropped). The last was written to reproduce a bug found in the app check, failed on the earlier code and passes now.
  - App, 2026-12-16, debug build, `ZENITH_DEBUG_FAULT=panic:2`, `error:2` and `hang:2`, captures at 3 s, 12 s and 42 s: dashes while faulted, the right time after "recovered after 2 fault(s)" in `provider.log` (faults at 0 s and 5 s, recovery 30 s later), and no file in `crash/` after the panics. The first hang run showed a stale 4:17:02 at 4:17:05: the late sample's values were published and stood until the retry. Fixed (values dropped, GOTCHAS); the rerun showed dashes in six captures over 13 s, then 4:50:48 at 16:50:49.
  - "While the others update" can't be shown in the app with one widget; the thread test proves it, and the app check moved to FEAT-0024.

### FEAT-0018 · Theme tokens and the accent system
- **State:** Completed · **Spec:** docs/DESIGN.md §4.4, §13.1 · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0016
- [x] Tokens `accent`, `accent_alt`, `text`, `text_dim`, `warn`, `crit`, `bg`; precedence element → widget override → skin theme → global theme
- [x] Accent modes fixed and follow-Windows (read through `zenith-platform-win`, updated live on change)
- [x] Thresholds `warn_at` / `crit_at` switch an element to the `warn` / `crit` token
- [x] App theme Dark / Light / System (`[appearance] theme`, default `dark`): a Theme submenu in the tray; it themes Zenith's own menus (tray and widget right-click) now and the settings window in M2; widgets stay on the dark Zenith Nova palette; System follows Windows' app mode and changes live (owner, 2026-12-16)
- [x] Test: precedence resolution; threshold switching; no hard-coded colour in a built-in widget (a check over the definitions)
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — change the Windows accent colour (with the owner's OK) and see widgets follow; a fixed accent; warn and crit thresholds
- [x] Docs: DESIGN §4.4 · CHANGELOG · CHECKLIST
- **Notes:** Gradient and palette modes are not on M1's roadmap line; they come with the skin format (M3). The app theme was asked for by the owner on 2026-12-16 (ROADMAP open question 16). Windows has no documented API for dark Win32 menus; check whether `muda` supports it, otherwise the undocumented `uxtheme` route, and record the choice in an ADR before building on it. The settings window's light palette is proposed by Claude and reviewed by the owner on screen in M2.
  - The owner's answers, 2026-12-17: the default accent is Zenith Nova's cyan, fixed (`accent_mode = "fixed"`; DESIGN §8.3's excerpt corrected); and `[appearance]` is saved now rather than with FEAT-0025, so the tray's choice survives a restart.
  - Built: `zenith-core::config` reads `accent_mode`, `accent` and `theme` and writes `theme` (`toml_edit`, ADR-019 amended); `zenith-render::theme` has `Token`, `Overrides`, `Theme::resolve` and `Thresholds`; `zenith-platform-win::appearance` reads the accent through `UISettings` and themes the menus (ADR-025: `muda` themes menu bars only, so `uxtheme`'s `SetPreferredAppMode`). The host saves on a `config-save` thread, so the click never waits for the disk; FEAT-0026's debounced saver replaces it.
  - The global theme is the Nova palette with the user's accent; skins and widget overrides don't exist yet, so the three upper levels are empty in the app and the precedence is proven by the unit test only.
  - "A check over the definitions" is a scan of `zenith-render`'s sources until definitions exist: no colour is made outside `theme.rs`. FEAT-0024 should point it at the definitions.
  - Not in this item: unknown keys in `[appearance]` and the other tables are not warned about (FEAT-0025 validates the whole file); a malformed `config.toml` is reported in the `error` log only, not on screen (FEAT-0025's App box); `config.toml` is not watched for hand edits (DESIGN §8.2 hot reload has no item yet); the tray has no accent choice (Settings → Appearance, M2).
  - Tests: 8 in `config` (defaults, read, bad values with their lines, malformed file named with its line, save lands in the folder asked for and leaves nothing else, comments and unknown tables kept, a malformed file not written over), 6 in `theme`, 1 in `clock` (the text takes its token's colour), 2 in `appearance`. 113 in the workspace.
  - App, 2026-12-17, debug build, `--host --data-dir ./tmp-data`, the clock's own pixels read with `PrintWindow` and the open right-click menu's colour read from the screen:
    - no `config.toml`: text `#00E5FF`, menu `#2B2B2B`;
    - the tray's theme commands posted to the widget window (Light, System, Dark, Light): menu `#F9F9F9`, `#2B2B2B`, `#2B2B2B`, `#F9F9F9`, and `config.toml` held the matching `theme` after each; restarted with `theme = "light"`: menu `#F9F9F9`;
    - `accent = "#B44CFF"` fixed: text `#B44CFF`, and saving kept the file's comments;
    - `accent_mode = "windows"`: text `#0078D4`, which is Windows' accent here;
    - `ZENITH_DEBUG_THRESHOLDS=1` (debug builds: warn from second 20, crit from second 40): `#00E5FF` at seconds 1, 9, 17; `#FFB020` at 26, 34; `#FF4D4D` at 42, 44, 53;
    - `accent_mode = "palette"`, `accent = "cyan"`, `theme = "blue"`: three warnings in `config.log` with lines 2, 3, 4, and the defaults drawn;
    - `[appearance` (malformed): the error names line 1, the clock starts with the defaults, and choosing a theme leaves the file untouched and logs why.
    - the Windows accent changed while the app ran, with the owner's OK (2026-12-17), `accent_mode = "windows"`: text `#0078D4`, then `#E81123` within 2 s of the accent being set to red, then `#0078D4` again once it was put back; `activity.log` has one "accent colour changed; clock redrawn" line per change, though Windows broadcasts several messages for each. The accent was changed with `uxtheme`'s `SetUserColorPreference` (the call Settings makes), because the Settings window could not be driven (GOTCHAS), and Windows' preference and registry value read back as they were before.
  - The tray's Theme submenu, clicked through by the owner (2026-12-17), all six steps passed: System ticked at the start; Light ticks only Light and both menus turn light; clicking the ticked item leaves it ticked; Dark turns both menus dark; with System, both menus follow Windows switched between dark and light without a restart; after Exit and a new start the last choice is still ticked and in `config.toml`.
  - Not checked: stock Windows 10 and 11, where an untouched menu is light (ADR-025), and a high-contrast theme.

### FEAT-0019 · Fonts: roles, ids, precedence, fallback and emoji
- **State:** Completed · **Spec:** docs/DESIGN.md §13.2 · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0018
- [x] Bundled fonts embedded; font ids `default`, `bundled:<id>`, `skin:<file>`, `system:<Family>`; roles Settings, Widget text, Widget display, Widget mono, Dock labels, Emoji; the §13.2 precedence
- [x] Installed fonts listed on a worker thread and loaded only when used
- [x] Glyph fallback chain; colour emoji drawn (checked first, before relying on the bundled emoji fonts)
- [x] A missing `system:` font falls back to the role default with a visible notice and one `render` log line
- [x] Test: precedence; a missing system font falls back and logs once; an emoji renders with colour pixels
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each bundled font and a wide installed font in a widget: nothing clipped, numbers aligned; an emoji seen on screen
- [x] Docs: DESIGN §13.2 · assets/fonts/README · CHANGELOG · CHECKLIST
- **Notes:**
  - Owner, 2026-12-17: the clock moves to the Widget display role (Orbitron) now; a chosen font that isn't installed is told by a tray notification, once per font per start, until Settings exists.
  - Checked first, with a throwaway example: `cosmic-text` 0.19 draws Noto Color Emoji (bitmaps) and Twemoji (COLR) in colour through its ordinary fallback, and selects Orbitron's weights from the one variable file. Both are tests now.
  - Orbitron's digits are not of one width and it has no `tnum`, so a changing number is laid out with each digit in a cell of the widest digit's width. On the clock "11" therefore stands wider apart than Orbitron sets it.
  - Box 1: `skin:<file>` is read as an id and refused in `[fonts]`; loading a skin's own font arrives with the skin format (M3). Emoji is a style (`emoji:noto-color`, `emoji:twemoji`, `plain`), not a text font. Only Widget display has a user yet (the clock); the other roles resolve and are tested, and are used from FEAT-0020 on.
  - Box 2: `fonts::list_installed_families` lists on its own `font-list` thread (tested); nothing calls it until the font picker (M2). A font's files are found by family name when a widget is built, 0 to 1 ms in the `perf` log, and nothing is looked for until a font is asked for (tested).
  - Changed from DESIGN §13.2 as it stood, and written there: installed fonts go by typographic family (`Segoe UI Variable` did not exist as a family otherwise); the glyph fallback's "bundled default" is JetBrains Mono for every role; Segoe UI is loaded beside Segoe UI Variable, which has no Arabic; CJK is no longer claimed, since neither Segoe font has it. CJK fallback has no item yet.
  - Found and fixed on the way: Arabic drew as empty boxes on this PC once Segoe UI Variable was found, because Segoe UI was then not loaded. A test with Windows' real fonts (`apps/zenith`) failed with 6 missing glyphs before the fix and passes after it.
  - Gate, 2026-12-17: fmt, clippy `-D warnings`, 144 tests, `cargo deny check`, `--self-test`, all by exit code. `scripts/perf-smoke.ps1` on a release build made before the Arabic fix: 1.95 MB private working set, 0.026 % CPU, 52 ms to the first present.
  - App (debug build, `--host --data-dir ./tmp-data`, widget pixels read with `PrintWindow`): the clock in Orbitron (232×59, the same size at two different seconds), in each of `bundled:jetbrains-mono-nf`, `bundled:fira-code-nf` and `bundled:bitstrom-wera-nf`, in `system:Segoe UI Variable` and `system:Impact`: nothing clipped, the digits in line. With the debug-only `ZENITH_DEBUG_CLOCK_SUFFIX`: 😀 and 🌙 in colour with Noto and with Twemoji and in the accent colour with `plain`; ☀️ in colour; Arabic joined and right to left; a Cyrillic letter and a Nerd Font icon. `system:Zenith Missing Font`: the notification "Zenith Missing Font isn't installed on this PC. Using Orbitron instead." seen on screen, one `render` line, the clock in Orbitron.
  - Not checked: 150 % and 200 % scaling and a second monitor in the running app (the renderer's scale tests pass); a PC without Segoe UI Variable (Windows 10); a notification while Windows' Do Not Disturb is on, which Windows may hide (the log line is still written). The Opus advisor was not available and `/review` was not run.

### FEAT-0020 · Elements: text, bar, arc, graph, histogram, group, image
- **State:** Completed · **Spec:** docs/DESIGN.md §4.3, docs/specs/elements.md · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0019
- [x] Each element drawn by `zenith-render` from its resolved definition and bound values only
- [x] `text` with one shared number/date formatter and tabular numerals; `image` decoded off the UI thread with a pixel limit and a magic-byte check
- [x] Test: golden images of each element at 1.0, 1.5 and 2.0 scale with fixed values
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — a debug layout with every element on solid and transparent backgrounds
- [x] Docs: DESIGN §4.3 · CHANGELOG · CHECKLIST
- **Notes:**
  - DESIGN §4.3 is one table, so `docs/specs/elements.md` was written first (2026-12-18) and the code built from it.
  - Owner, 2026-12-18: images are decoded by Windows (WIC), not a new crate; a text's format is `{key:spec}` with the key optional (ADR-026).
  - Definitions, layout and drawing are in `zenith-render::element`; the formatter is `zenith-core::format`; the decoder is `zenith-platform-win::image`. Glow and animation are FEAT-0021; the clock stays its own renderer until FEAT-0024 makes it a definition.
  - The formatter writes numbers, percents, bytes, rates, durations, Windows' time format and Windows' short date. Month and day names and thousands separators are not in it (FEAT-0024, with the Calendar).
  - Nothing calls the decoder yet but the debug widget, on a thread of its own; the worker pool takes it over with widget instances (FEAT-0022). PNG and ICO are tested; JPEG, BMP and GIF go through the same call and were not tried.
  - Gate, 2026-12-18: fmt, clippy `-D warnings`, 194 tests, `cargo deny check`, `--self-test`, all by exit code. Each golden was looked at before it was kept; the first text golden had lost its fourth line off the bottom and was redone.
  - App (debug build, `--host --data-dir ./tmp-data`, `ZENITH_DEBUG_ELEMENTS=1`, pixels read with `PrintWindow`): on the solid panel, every element with live values for 45 s: both arcs and three bars moving through accent, warn and crit; line and area graphs and the histogram growing by a sample a second; the icon decoded and drawn plain and tinted; a long name cut with an ellipsis; `Sensor -- °C` dimmed; Windows' time and `18/12/2026`; `1d 22h` and `1.91 MB/s`; colour emoji.
  - **App box open:** with `ZENITH_DEBUG_ELEMENTS=transparent` the widget ran and drew the same elements, but a window capture shows black where the widget is clear, so whether the wallpaper shows through and the text stays readable over it was not judged. It needs a look at the desktop.
  - Not checked: 150 % and 200 % scaling and a second monitor in the running app (the goldens cover the drawing at 1.5 and 2.0). The Opus advisor was not available and `/review` was not run.
  - **App box closed 2026-12-20:** the transparent debug widget placed over the Disk Space and Network widgets and seen in a screenshot of the desktop: their bars, graphs and labels show through every gap between its elements, and its own elements draw on top of them. This desktop's wallpaper is solid black, so a light or picture wallpaper was not tried.

### FEAT-0021 · Static and dynamic layers, and the frame clock
- **State:** Completed · **Spec:** docs/DESIGN.md §13.4, docs/specs/elements.md §4.10–§4.11, ui.md (Redraw cost) · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0020
- [x] Static layer (frame, labels, ticks, glow) cached and rebuilt only on resize, theme or DPI change; the dynamic layer redraws only dirty elements' bounds
- [x] Frame clock runs only while an animation is active, capped at 60 fps; stops otherwise; the Windows "Show animations" setting turns animations off
- [x] Test: a value change does not rebuild the static layer; the frame clock stops when the last animation ends
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — idle CPU with a value-only widget; an animation starts and stops the clock (perf log)
- [x] Docs: DESIGN §13.4 · CHANGELOG · CHECKLIST
- **Notes:**
  - Owner, 2026-12-18: a meter's lit part glows too, from a cached blur of its whole shape shown along the lit part; changing texts, graphs and tracks don't glow. DESIGN §13.3 was reworded. `.claude/rules/ui.md` still says "glow is a cached blur of the static layer"; it was left for the owner.
  - Built in `zenith-render`: `Scene::render` (the two layers, dirty rectangles, moves, glow masks), `FrameClock`; `glow` and `animate` on the definitions (DESIGN §6.4's names). `[appearance] animations` is read; `zenith-platform-win::system::animations_enabled` reads Windows' setting and any other `WM_SETTINGCHANGE` re-reads it.
  - The static layer is also drawn again when a layout moves one of its parts (a wider number pushing a label). DESIGN §13.4 says so now; there is a test for it.
  - A lit ring is painted over its track now, which changed 0.7–1.3 % of the arc goldens' pixels, all on the edges of lit segments. The difference picture was looked at and the three arc goldens redrawn. `Scene::draw` became `Scene::render`, so the FEAT-0020 test "drawing goes over what is there" became "the background is under everything", with the same assertions.
  - Gate, 2026-12-18: fmt, clippy `-D warnings`, 208 tests, `cargo deny check`, `--self-test`, all by exit code.
  - App (debug build, `--host --data-dir ./tmp-data`, `ZENITH_DEBUG_ELEMENTS=1`, 40 s each): with animations on, the `perf` log has "frame clock stopped after 26 frames in 403 ms" once a second (402–418 ms) and nothing between; 1,219 ms of CPU, 3.05 % of one core. With `animations = false`: no frame-clock line, 344 ms of CPU, 0.86 % of one core, with twelve values changing every second. Both are a debug build's figures (the debug widget doesn't exist in a release build), so they say the clock stops, not what the budget is. Glow seen around both rings, three bars and a label.
  - The cap: the clock asks for a frame every sixtieth of a second, but the window's `SetTimer` fires on Windows' 15.6 ms tick, so frames come at about 64 a second (26 in 403 ms). Owner, 2026-12-18: 64 is accepted; no finer timer. DESIGN §13.4 says so.
  - Windows' setting, switched by the owner while the debug widget ran (2026-12-18, "Animate controls and elements inside windows" in Performance Options): off at 21:13:05, the `activity` log has "animations are off", the last frame-clock line is 21:13:05.428 with none in the next two minutes, and the owner saw the meters jump once a second; on again at 21:15:33, "animations are on" and the once-a-second frame-clock lines came back. No restart either way. 156 ms of CPU in 10 s while off (debug build).
  - Not built: battery saver's 30 fps (no battery state before FEAT-0023); a clock shared between widgets (one widget until FEAT-0022); presenting only the changed rectangle (the whole picture is still handed to `UpdateLayeredWindow`). The `animation` log category is FEAT-0029; the clock's line is in `perf` until then.
  - Not checked: 150 % and 200 % and a second monitor in the running app; the transparent background by eye. The Opus advisor was not available and `/review` was not run.

### FEAT-0022 · Widget types and instances, and one control window for many widgets
- **State:** Completed · **Spec:** docs/DESIGN.md §4.5 · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0016
- [x] Types (definitions) and instances with stable ids `<type>#<n>`, names, per-instance settings and overrides
- [x] Several instances of one type share providers by `(type, params)`
- [x] The control window takes the bus's dirty marks whatever each widget's visibility; today a hidden clock returns before `take_dirty`, which leaves the bus's "notified" flag set until Show (harmless with one widget, blocking with several) (from FEAT-0016)
- [x] Widget state per window instead of M0's thread-local single window; one message-only control window receives tray commands, Exit and the single-instance hand-over (M0 found the window by class name, which picks an arbitrary widget once there are several)
- [x] Test: id allocation, override resolution, provider sharing between two instances
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — two clocks: drag, lock and click-through act on one only; tray Hide/Show/Lock/Exit reach both; a second launch still hands over
- [x] Docs: DESIGN §4.5 · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:**
  - Built: `zenith-core::widget` (`TypeId`, `InstanceId`, `WidgetType`, `Instance`, `Instances`, `resolve`); `zenith-platform-win::widget` rewritten around a `Widget` per window and a control window (`start`, `add`, `run`, the `App` trait); the host's `HostApp`. DESIGN §3, §4.5 and §5 say what was built.
  - **The control window is top-level and never shown, not message-only** as this item first said: a message-only window gets no broadcasts (GOTCHAS, Widget Windows) and the clock-change and resume broadcasts must be acted on once, not once per widget. A second launch finds it by its class.
  - Choices made here, for the owner to overrule: an id's number is never given twice in a run (kept across runs from FEAT-0025); an instance's setting replaces the type's default whole, lists and tables included; the only look override so far is the accent; a widget being dragged now snaps to the other widgets (DESIGN §5.3 always said so; there were none before).
  - Until `layout.toml` (FEAT-0025) the host shows one clock. Debug builds: `ZENITH_DEBUG_CLOCKS=n` for more, `ZENITH_DEBUG_CLOCK_ACCENT=#rrggbb` for one more with its own accent.
  - Each clock loads its own fonts (0 ms after the first, by the perf log, but its own copy in memory). Sharing them is left for FEAT-0024, when widgets stop being hand-built.
  - Gate, 2026-12-18: fmt, clippy `-D warnings`, 212 tests, `cargo deny check`, `--self-test`, all by exit code.
  - App (debug build, `--host --data-dir ./tmp-data`, `ZENITH_DEBUG_CLOCKS=2`, `ZENITH_DEBUG_CLOCK_ACCENT=#2EF2A0`; windows listed and read with `PrintWindow`, the tray's commands posted to the control window, a widget's own menu driven with keys): three clocks, `clock#1`–`clock#3`, the first two in Windows' accent `#0078D4` and the third in `#2EF2A0`, all three changing every second. Lock from `clock#2`'s menu locked that one only; Click-Through set `WS_EX_TRANSPARENT` on that one only; Z-Order changed `clock#3` only. Hide All hid three, Show All showed three and they ticked again; Lock All and Unlock All reached three. With all hidden, a second `--host` exited 0, all three came back, one process remained and the log has one `HandedOver`. Exit closed everything. `provider.log` has one "time{} started" for the three. 46.9 ms of CPU in 20 s and 3.7 MB private with three clocks.
  - Owner, 2026-12-18, by hand with two clocks: a dragged clock snaps to the other. Before that, with the debug elements panel in place of the first clock (`ZENITH_DEBUG_ELEMENTS` left set), Lock All, Unlock All, Hide All and Show All from the real tray menu reached both widgets (the log, 22:17:08–22:17:26); the panel itself doesn't snap, as it never has.
  - Not made: a real clock change or a resume from sleep. A `WM_TIMECHANGE` posted to the control window logged one `ClockChanged`, and a registered message broadcast to every window reached it, so broadcasts do arrive; a script's `WM_TIMECHANGE` broadcast reached nothing (GOTCHAS). The tray menu's labels with one of two widgets locked were not read.
  - The Opus advisor was not available and `/review` was not run.

### FEAT-0023 · System providers: cpu, memory, gpu, time, disks, network, battery, audio
- **State:** Completed · **Spec:** docs/specs/providers.md (DESIGN §7) · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0017
- [x] The `zenith-providers` crate joins the workspace (DESIGN §15); Windows calls behind `zenith-platform-win`
- [x] `cpu`, `memory`, `gpu` (PDH, DXGI), `time` (aligned to the second or minute), `disks` and `diskio`, `network`, `battery` (event-driven), `audio` (Core Audio volume and peak meter)
- [x] A provider whose hardware is absent returns `Unavailable(reason)`, never an error
- [x] Test: each provider samples once; absent hardware is `Unavailable`; value keys documented
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — values match Task Manager for CPU, memory, disk and network; battery reports none on this desktop
- [x] Docs: DESIGN §7 · ADR (sysinfo or own PDH calls) · CHANGELOG · CHECKLIST
- **Notes:**
  - Owner, 2026-12-18: own Windows calls, not `sysinfo` (ADR-027). `zenith-platform-win::metrics` holds the calls; the eight providers are in `zenith-providers`; `apps/zenith/src/providers.rs` joins them. Every key is in docs/specs/providers.md. `time` was already there (FEAT-0016).
  - `battery` is event-driven: `Provider::event_driven` and `Scheduler::poke`, fed by the control window's power notifications (`AppEvent::PowerChanged`). Shown by test only: this PC has no battery, so no notification was ever seen arriving.
  - Choices made here, for the owner to overrule: the CPU figure is `% Processor Utility` shown as at most 100; the GPU is the adapter with the most dedicated memory and its figure the busiest engine; `network` adds the connected hardware adapters (one chosen adapter comes with the widget's settings); `audio` is polled, volume notifications left for the Volume widget; `gpu` and `disks` run on the worker pool.
  - Gate, 2026-12-18: fmt, clippy `-D warnings`, 233 tests, `cargo deny check`, `--self-test` (78 values from 8 providers; unavailable here: the three `battery.*`, "no battery"), all by exit code.
  - App (debug build, `--host --data-dir ./tmp-data`, `ZENITH_DEBUG_PROVIDERS=1`: a panel of every value in place of the clock, read from a `PrintWindow` capture and compared with Windows' own figures read by script at the same time, not with Task Manager's window): memory 19.5 GB / 31.6 GB against 19.46 / 31.65; C: 1.03 TB / 1.82 TB, free 807 GB, against 1,054 GB / 1,862 GB, free 807.5; CPU 18 % and core 0 71 % against 13–26 % and 58–78 % over the same three seconds; GPU 3 % against 2.6 %; GPU memory 3.44 GB against 3,688,792,064 bytes; disk I/O in the range the counter gave; `network.adapters` "Ethernet", the one physical adapter that is up (Tailscale and the Hyper-V switches left out); battery shown as unavailable; volume 100 %, peak moving. No fault or slow sample in the logs. 1.13 s of CPU in about two minutes and 12.7 MB private, debug build, eight providers a second.
  - Owner, 2026-12-18, by eye beside Task Manager: the values match. The network rate was not compared with a second source by script; the owner's look is its check.
  - The Opus advisor was not available and `/review` was not run.

### FEAT-0024 · The seven built-in widget definitions
- **State:** Completed · **Spec:** docs/specs/widgets.md, docs/DESIGN.md §7, §13 · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0020, FEAT-0021, FEAT-0022, FEAT-0023
- [x] System Monitor, Clock (digital), Calendar (Gregorian month grid), Disk Space, Network, Battery (hidden on a desktop) and Volume, as hard-coded definitions of the same type M3's TOML loader will produce, outside `apps/zenith` so golden tests and the single resolve function reach them
- [x] Volume: scroll changes the volume, click mutes (owner, 2026-12-16); the VU meter animates only while audio plays
- [x] The scheduler re-plans at local midnight, so the Calendar turns over on time (moved from FEAT-0016)
- [x] App: one provider made to fail (`ZENITH_DEBUG_FAULT`, extended to name the provider) shows "unavailable" on its widget while the other widgets keep updating (moved from FEAT-0017)
- [x] Test: golden images of every widget at 1.0, 1.5 and 2.0 with fixed values, normal, warn, crit and unavailable
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — ui.md's screen checklist for each widget except item 7 (settings preview, M2); checks this machine can't make noted
- [x] Docs: DESIGN §7 · README · screenshots · CHANGELOG · CHECKLIST
- **Notes:** Deferred by the owner on 2026-12-16: the analog clock face (M3, with the remaining elements), the Hijri date (M4, with Prayer Times) and `.ics` events (M5).
  - Built 2026-12-19; docs/specs/widgets.md is the spec. Choices made without the owner, each for the owner to overrule: definitions live in `zenith-render::widgets`; the host has one widget that draws any definition (the hand-built clock, `ClockRenderer` and `ClockFace` are removed); month and day names are English, the week's first day is Windows'; one wheel notch is 2 %, and raising the volume un-mutes; the Battery widget is not created on a PC without a battery; Disk Space resizes with the volumes present; until `layout.toml` the widgets start in columns; one epsilon (0.002) for every key; `ZENITH_DEBUG_THRESHOLDS` and `ZENITH_DEBUG_CLOCK_SUFFIX` are gone.
  - Volume in the running app: tried by the owner on 2026-12-19 with an eight-step scenario (wheel up and down, click to mute and back, wheel up while muted, a drag not muting, the same locked, the level bar with sound and after it, a change made in Windows followed): all passed. The wheel relies on Windows' "Scroll inactive windows when hovering over them".
  - Added at the owner's request the same day: Windows' "Default Beep" once the wheel has rested for 250 ms, as Windows' own slider sounds a new volume. Always on until the settings app can switch it off (M2). Unit-tested with a fake clock, and heard by the owner in the running app (2026-12-19).
  - The midnight box as built: no new scheduler code. The `calendar` provider's `next_due` is just past the next local midnight (or its interval, sooner), which the scheduler already honours; a test covers it. A real midnight was not waited for.
  - Goldens: 66 files. Every widget with fixed values and with everything unavailable; warn and crit only for the four with thresholds (System Monitor, Disk Space, Battery, Volume). Clock, Calendar and Network have none, so "normal, warn, crit and unavailable" is not literal for them. Each 2.0 picture of the normal state, the Battery and Volume crit, Disk Space warn and two unavailable ones were looked at. An unavailable Calendar is 42 cells of dashes: readable, not pretty.
  - Found by the gate and the app: a test of mine asserted on `Definition::keys()` where it meant the root's keys (fixed in the test, before any commit); Disk Space was placed by its one-volume size and then grew over Network (now sized from the volumes present at start).
  - App, 2026-12-19, debug build, `--host --data-dir ./tmp-data`, 100 % scaling, one monitor, follow-Windows accent (#0078D4), windows captured with `PrintWindow`: six widgets (no battery here) with no overlap; the clock in Windows' 12-hour format with the short date; December 2026 with Sunday first as Windows has it and the 19th in the accent; CPU 3 %, RAM 57 %, GPU 0 % with RAM 18.2 / 31.6 GB; three volumes with labels, free space and bars; read/write and down/up rates with graphs; Volume 100 %. With `ZENITH_DEBUG_FAULT=error:3:cpu`: the CPU ring read `--%` and its graph was empty while RAM moved from 18.2 to 18.1 GB beside it, and `provider.log` had "cpu{} faulted ... retried in 120s". The widget shows dashes, not the word "unavailable" (docs/specs/elements.md). Idle: 0.33 s of CPU in 20 s in the debug build with every widget live (about 0.4 % of this PC); a release build was not measured.
  - ui.md's checklist, second pass (2026-12-19, debug build, `accent_mode = "fixed"`, `accent = "#FF8A00"`, `ZENITH_DEBUG_BATTERY=1`): seven widgets, every accent part orange and the second series purple (`accent_alt`), no cyan left anywhere; with the first pass's Windows accent that is items 2's two accents and "follow Windows". The Battery widget stood under Volume with an empty arc and dashes for figure, state and time, as a PC without a battery reports. Lock All, Hide, Show and Unlock All (posted tray commands) reached all seven: every window answered locked, then hidden, then shown, then unlocked, and `provider.log` had each widget's subscriptions paused and resumed. The owner's Volume check covered a drag and a locked click on that widget.
  - Third pass (2026-12-20, debug build, desktop screenshot): with memory in heavy use System Monitor's RAM ring and figure turned the `warn` colour at 84 % and the `crit` colour at 92–94 %, then back to the accent at 47 %. Click-Through chosen from System Monitor's own menu once locked: the window took `WS_EX_TRANSPARENT` and the file `click_through = true`; Unlock All cleared it from the window (the file keeps the choice, which acts only while locked, as DESIGN §8.3 says).
  - ui.md's checklist, still not made, so the App box stays open: backgrounds other than the solid panel (no way to choose one for a built-in widget until the settings app's Appearance page, M2) and a light wallpaper; warn and crit in the running app for Disk Space, Battery and Volume (seen for System Monitor); 150 % and 200 % (a Windows setting, the owner's); a second monitor (one here); a drag on the six widgets other than Volume; the Battery widget on a PC with a real battery; idle cost in a release build.
  - Screenshot: `docs/screenshots/widgets.png` is put together from the 1.0 golden images, so it holds fixed values and no drive labels from this PC. A capture of the real desktop is the owner's to add.
  - The Opus advisor was not available and `/review` has not run.
  - **Closed by the owner 2026-12-20 with the App box open** ("record as not made"). Not made: backgrounds other than the solid panel (nothing can choose one before M2's Appearance page); a light or picture wallpaper; warn and crit in the app for Disk Space, Battery and Volume; 150 % and 200 % scaling; a second monitor and a real battery (neither on this PC); a drag on the six widgets other than Volume; idle cost of a release build on its own (perf-smoke measured the six-widget layout: 13.4 MB, 0.17 % CPU, 2026-12-19).

### FEAT-0025 · `config.toml` and `layout.toml`, and the widget context menu
- **State:** Completed · **Spec:** docs/DESIGN.md §8.2, §8.3, §4.5 · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0022
- [x] The config model: `[appearance]`, `[snap]`, `[startup]`, `[recovery]`, `[logging]` read and validated; unknown fields warn; a malformed file names the file and line
- [x] `layout.toml` instances with monitor + percentage positions, size, lock, click-through, z-order, overrides and `[instance.settings]`
- [x] Widget context menu: Lock, Click-Through, Z-Order, Duplicate, Remove (confirmed), Close
- [x] `scripts/perf-smoke.ps1` seeds its scratch folder with the fixed six-widget `layout.toml` of the M1 exit criteria (moved from FEAT-0015)
- [x] Test: round trip of both files; unknown-field warning; malformed file message; atomic write lands in the data folder
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — change a widget from its menu and see `layout.toml` follow; a hand-broken file gives a clear message
- [x] Docs: DESIGN §8 · CHANGELOG · CHECKLIST
- **Notes:** `[appearance]` is already read, and its `theme` written, by `zenith-core::config` (FEAT-0018, `toml_edit`); this item grows that module rather than starting another. Left for here by FEAT-0018: warnings for unknown keys, and a malformed file's message shown on screen, not only logged.
  - Built 2026-12-19. The owner's answers that day: **Close** hides that one widget and is remembered (`visible = false`; Show All brings it back; Remove deletes); a `layout.toml` that isn't TOML gives a tray notification, the default widgets, and **no write** to the file until it parses again; `pos` is a percentage of the monitor's work area.
  - What ran: the gate, exit code 0 each (fmt, clippy, tests, deny, self-test with its new "config and layout" check). In the running app (debug build, `./tmp-data`, one monitor at 100 %), with each menu entry chosen by posting keys to the widget's own menu: a new desktop wrote `layout.toml` with six instances; Lock, Z-Order ▸ Normal, Duplicate and Close each appeared in the file within the second; after Exit and a restart the clock was still locked and normal and the closed copy still hidden; Hide All then Show All brought it back and `visible` left the file; Remove... answered No kept it, answered Yes took it out of the file and off the desktop. A hand edit (a comment, an unknown key, a clock named "Tokyo" with accent `#FF8A00` at 50 %/50 % on a monitor that isn't there, an instance of an unknown type) started with the orange clock mid-screen on the primary monitor, two warnings in `config.log` with their lines, and all four survived the next save. A `layout.toml` and a `config.toml` broken by hand: both errors in `error.log` with file and line, the default widgets shown, and both files byte-for-byte the same after a menu change. `scripts/perf-smoke.ps1` run once on the debug build to see its seeded six widgets at their places (its figures mean nothing on a debug build).
  - 2026-12-20: Click-Through from a widget's menu checked (see FEAT-0024). A `layout.toml` broken by hand again started with the last-good layout and logged the error with its line; two desktop screenshots, 2 and 5 s after start, showed no notification. Whether Windows held it back (Do Not Disturb, the app's notification setting) or the screenshot left it out was not found.
  - **Not verified, so the App box stays open:** the tray notification for a broken file was sent (no "not shown" line) but not seen by eye, and two files broken at once send two notifications that Windows may show as one; a **drag** writing the new `pos` (the code path is the same `locate` the first save uses, but no drag was made: mouse input is not synthesised); a second monitor and a scale other than 100 %. The Pester tests for the perf script were not run here (this machine has Pester 3; CI runs them). The owner said on 2026-12-19 to take these as all right without trying them; the box stays open because none of them was seen.
  - Choices made here, for the owner to overrule: `[startup]`, `[recovery]` and `[logging]` are read and checked only, each acted on by its own item (FEAT-0027, FEAT-0028, FEAT-0029); `[snap]` is used at once. Monitors are numbered primary first, then left to right, top to bottom. An instance on a monitor that isn't there is shown on the primary one and keeps its `monitor` in the file until it is moved. `size` is written and read but not applied (no resizing in M1). `locked` is always written; `click_through`, `visible`, `z_order` and `accent` only when not the default. A duplicate is 24 DIP down and across, unlocked. Saves go through the `config-save` thread, newest layout only; FEAT-0026 replaces it with the debounced saver.
  - Known limit: the tray says Hide All while any widget is shown, so bringing back one closed widget is Hide All then Show All until the settings app lists instances (M2).
  - Removed: the debug switches `ZENITH_DEBUG_CLOCKS` and `ZENITH_DEBUG_CLOCK_ACCENT` (Duplicate and `layout.toml` do it). `ZENITH_DEBUG_BATTERY` and `ZENITH_DEBUG_AT` now apply to a new desktop only.
  - **Closed by the owner 2026-12-20 with the App box open** ("record as not made"). Not made: the tray notification for a broken file seen on screen; a drag writing the new `pos`; a second monitor and a scale other than 100 %.
  - Not in this item: hot reload of hand edits (M2; a hand edit made while Zenith runs is overwritten for the keys Zenith writes), last-good and debounce (FEAT-0026), the menu's Opacity, Rename, Refresh, Show Logs and Edit in Settings.

### FEAT-0026 · Session restore
- **State:** Completed · **Spec:** docs/DESIGN.md §11.2 · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0025
- [x] Every change saved within 1 s, debounced and atomic
- [x] `session/last-good/` after 5 minutes up; a file that fails to parse falls back to it with an error logged
- [x] `session/values.bin`: last values (graph histories) shown dimmed at start until fresh data arrives
- [x] `restore_session = false` starts with the default layout and keeps the old one on disk
- [x] Test: debounce; last-good fallback; values.bin round trip and a damaged values.bin ignored
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — move and restyle widgets, kill the host, start again: the same desktop, graphs not empty; startup to visible under 300 ms (perf log)
- [x] Docs: DESIGN §11.2 · ADR (values.bin format) · CHANGELOG · CHECKLIST
- **Notes:** Built 2026-12-19. What ran: the gate, exit code 0 each (fmt, clippy, tests, deny, self-test). In the running app on `./tmp-data` (one monitor, 100 %): three menu changes (Lock, Duplicate, Z-Order) were each in `layout.toml` about 0.4 s later; `values.bin` (4.5 KB, 168 values) appeared 30 s after start; the host was killed by its process id and started again — `layout.toml` byte-for-byte the same, "168 value(s) from the last run, saved 20 s ago" in `config.log`, and System Monitor captured 0.6 s after start drawn dimmed with its last CPU, RAM and a full graph, then 5 s later at full strength with the graph carried on. After 5 minutes up both files were in `session/last-good/`. A `layout.toml` broken by hand then started with the last-good layout, an error naming the file and line, and the broken file left untouched after a menu change; a `values.bin` with one byte changed was ignored ("its checksum is wrong") and the widgets started empty. With `restore_session = false` the default widgets showed and `layout.toml` and `values.bin` were unchanged after a menu change and a clean exit. Release build, three starts: first widget present 49–53 ms after process start (budget 300 ms).
  - **Not verified, so the App box stays open:** "move" was done from the menu, not by a drag (mouse input is not synthesised), and there is nothing to restyle a widget with yet (Settings, M2); the tray notification for the last-good fallback was sent but not seen by eye; a `config.toml` falling back to its last-good copy is built and not tried in the app.
  - Choices made here, for the owner to overrule: values are written every 30 s and at a clean exit, so a kill loses at most 30 s of graph; a graph carries on from the saved history only if it was saved in the last 2 minutes, older values are shown dimmed and the history starts again; dimmed is 60 % opacity for the whole widget until every value it shows is fresh; times are not saved, so the Clock is never dimmed; a broken `layout.toml` started from last-good is still not written until it parses (the 2026-12-19 answer for FEAT-0025 carried over), so changes made in that run are not kept; with `restore_session = false` nothing of the session is read or written, including `values.bin`.
  - Known limit: a widget whose provider never publishes one of its cached keys again would stay dimmed. Every built-in provider publishes all its keys each sample, and a faulted one publishes "unavailable", so none does today.
  - **Closed by the owner 2026-12-20 with the App box open** ("record as not made"). Not made: a move by drag; a restyle (nothing to restyle with before M2); the last-good notification seen on screen; a `config.toml` falling back to its last-good copy in the running app.
  - Not in this item: `session/state.toml` and `clean_exit` (FEAT-0028); `[providers.<key>]`; weather, feeds and public IP in `values.bin` (their widgets, M4; the format already holds them).

### FEAT-0027 · Start with Windows
- **State:** Completed · **Spec:** docs/DESIGN.md §11.1 · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0025
- [x] HKCU `Run` value with `--autostart` written only while the option is on, deleted when turned off, refreshed when the exe has moved
- [x] `StartupApproved` read: disabled in Task Manager is reported, never re-enabled
- [x] Start delay; `--autostart` goes straight to the tray
- [x] Task Scheduler alternative evaluated and recorded in an ADR
- [x] Test: against a throwaway key, never the real `Run` key: written, fixed after a move, removed, a missing key treated as nothing set
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — with the owner's OK: turn the option on, check the value, move the folder, start, check the value, turn it off
- [x] Docs: DESIGN §11.1 · ADR · CHANGELOG · CHECKLIST
- **Notes:**
  - Built: `zenith-platform-win::autostart` (the `Run` value, `StartupApproved`, `sync`, `status`); the tray item *Start with Windows* (it reads *(Disabled by Windows)* when Task Manager has Zenith off); `--autostart`; `[startup] start_with_windows` saved by the tray switch. ADR-029 (Run value over a Task Scheduler task); GOTCHAS ×3.
  - The command includes `--data-dir "<folder>"` when the data folder was given on the command line, so the copy Windows starts reads the same settings. With the option off, a value that starts another copy of the exe is left alone.
  - A `config.toml` that could not be read as it is never changes the value (otherwise its default `false` would delete it on every start).
  - Tests use a private hive file (`RegLoadAppKey`) under `target/test-scratch`; the real `Run` key was read before and after the gate and had no `ZenithDesklet` value either time.
  - Seen in the app (2026-12-19): `--autostart --data-dir ./tmp-data` with the option off logged "waiting 5000 ms first", and the widgets appeared 5.07 s later. The `Run` value stayed absent.
  - The Task Scheduler task was evaluated on paper only: none was created on this machine.
  - App check on the real `Run` key with the owner's OK (2026-12-19). The switch was sent as the tray's own command (code 9) to our window, not clicked.
    - Turned on: the value was written as `"…\target\debug\ZenithDesklet.exe" --autostart --data-dir "…\tmp-data"`, and `config.toml` got `start_with_windows = true`.
    - A copy started from `target/test-scratch/moved-27/`: the value was rewritten to that path.
    - The original started again: rewritten back. Turned off: the value was deleted and `start_with_windows = false` saved.
    - The value was absent before and after.
  - Not seen: the tray item drawn on screen, the *(Disabled by Windows)* text and notification with a real Task Manager switch (covered by the hive test), and a real logon.
  - Known limit: a copy started by hand during the start delay finds no window to hand over to and exits.

### FEAT-0028 · The supervisor
- **State:** Completed · **Spec:** docs/DESIGN.md §11.3, §3 · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0022
- [x] The `zenith-supervisor` crate joins the workspace (DESIGN §15); a plain run is the supervisor, which holds `Local\ZenithDesklet` and spawns `--host` with `CREATE_NO_WINDOW`; a hand-started `--host` while a supervisor runs hands over instead of adding a second tray icon
- [x] Heartbeat from the host's UI thread every 5 s over a named pipe that rejects remote clients; no heartbeat for `hang_timeout` = hang: terminate, report, restart
- [x] Crash restart with backoff 1 s, 2 s, 5 s, 10 s, 30 s; after `max_restarts` within `crash_window` the supervisor stops, writes a report naming the loop, and exits (owner, 2026-12-16; safe mode is M3)
- [x] Clean exit: tray Exit tells the supervisor first; `WM_CLOSE`, `WM_QUERYENDSESSION` and `WM_ENDSESSION` exit cleanly and write `clean_exit` to `session/state.toml`
- [x] The restarted host shows the restart notice (at most one per 10 minutes); crash reports from both processes, newest 20 kept
- [x] `scripts/perf-smoke.ps1` measures the supervisor process on its own against < 3 MB (moved from FEAT-0015)
- [x] Test: a test host that panics, hangs or exits on command: restart, backoff, hang detection, stop after the crash loop, clean exit
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — kill the host at random points: widgets back in under 2 s with the same layout; a hang restarts; tray Exit ends both processes; supervisor under 3 MB measured on its own; a real logoff checked by the owner or noted as not made
- [x] Docs: DESIGN §3, §11.3 · ADR (process and pipe) · build-and-run.md · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:**
  - 2026-12-19, release build, `tmp-data`: a killed host was replaced and its first widget drawn in 1112–1134 ms with `layout.toml` unchanged. A second kill within the crash window waits the 2 s backoff, so its widgets were back in 2229 ms: by design, past the 2 s of the App box.
  - A host frozen with `NtSuspendProcess` was ended and replaced after 28.9 s (`hang_timeout` 30 s from its last beat) and a report written.
  - Two kills and a hang inside two minutes stopped the supervisor: a report naming the loop, then the message box, whose text was read from its window ("The widgets crashed 3 times in 2 minutes so Zenith stopped starting them. The report is in crash\2026-12-19-200048-2.txt.").
  - A hand-started `--host` handed over and exited (code 0), leaving one host. Tray Exit and `taskkill` without `/F` each ended both processes with code 0 and `clean_exit = true`.
  - Supervisor idle: 0 ms of CPU in 20 s, 1.79 MB private; perf-smoke 1.76 MB against 3 MB, host 13.4 MB, CPU 0.17 %, first present 48 ms.
  - Reports are redacted (no `D:\WORKSPACES` left, `<data>` in its place).
  - Integration tests (`apps/zenith/tests/supervisor.rs`) run the real exe with the debug test host: clean exit, crash and restart, hang, panic (the host's report only), crash loop.
  - Not checked: a real logoff or shutdown (`WM_ENDSESSION`), left for the owner; the restart notice was written (`session/state.toml`, the activity log), but not seen on screen.
  - **Closed by the owner 2026-12-20 with the App box open** ("record as not made"). Not made: a real logoff or shutdown (`WM_QUERYENDSESSION`/`WM_ENDSESSION`); the restart notice seen on screen. A second kill inside the crash window brings the widgets back in 2.2 s, past the box's 2 s, because of the 2 s backoff (DESIGN §11.3), accepted as designed.
  - Found on the way: before this, `WM_CLOSE` to a widget (Alt+F4 on a focused widget, `taskkill`) destroyed that widget alone and unsaved. It now closes Zenith cleanly.

### FEAT-0029 · Logging for the categories in use: provider and animation
- **State:** Completed · **Spec:** docs/DESIGN.md §12.1 · **Milestone:** M1
- **Branch:** feat/m1-engine-core
- **Depends on:** FEAT-0017, FEAT-0021
- [x] `provider` and `animation` categories added (activity, error, render, config, supervisor and perf exist since M0; `fetch` is M4)
- [x] The animation log off by default; runtime level changes from `config.toml`
- [x] Test: category routing for the new categories; the animation file absent when off
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — a faulted provider shows in the provider log; turning the animation log on writes frames
- [x] Docs: DESIGN §12 · CHANGELOG · CHECKLIST
- **Notes:**
  - `provider` already existed (FEAT-0017); only `animation` was new. `[logging]` was parsed but never applied, so this item applies it.
  - Owner, 2026-12-19: levels apply when `config.toml` is read at start; no file watching. A change needs a restart until Settings (M2).
  - `level` in `config.toml` became optional: unwritten, every category keeps its DESIGN default, rather than all becoming `info`.
  - 2026-12-20, `tmp-data`: with `ZENITH_DEBUG_FAULT=error:4:cpu` (debug build), `provider.log` showed cpu faulted 1, 2 and 3 in a row with its 5 s, 30 s and 2 min retries; with the defaults no `animation.log` appeared. With `animation = "debug"` (release build, 15 s) it had 33 starts, 31 stops and 724 frame lines, each naming its widget (system monitor, disk space...), slowest draw 0.40 ms, none slower than a frame. `fetch` gave one `config` line, and `config.toml` was restored after.

## v0.0.3 — Done 2026-12-24

Milestone M2 — the settings app
([ROADMAP.md](ROADMAP.md#m2--settings-app--3-weeks)); spec
[specs/settings-app.md](specs/settings-app.md). Filed 2026-12-20 with the
owner's answers: the eight exit criteria, the branch taken from M1's while M1
waits on GitHub CI, widget backgrounds in M2, free width-and-height resize,
the Logs page tailing the files, and later pages listed with a note.
Branch for every item: `feat/m2-settings-app`.

### FEAT-0030 · The settings process, its window and the pipe
- **State:** Completed · **Spec:** docs/specs/settings-app.md §3, §4.1, §6 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- [x] ADR-009 accepted with what was measured: `eframe`/`egui` with `default-features = false`, the backend, the binary-size and RAM cost, and `cargo deny` clean
- [x] New ADR for the pipe (ADR-031): the name per session and data folder, `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`, the server-image check, the framing, TOML messages
- [x] `zenith-settings` crate: the window, the ten-page sidebar (five built in M2, five with their "coming later" note), the status line, Dark / Light / System, the Settings font role
- [x] `zenith-core::ipc`: the messages and frames, with limits; `zenith-platform-win::ipc`: server and client
- [x] Host: the `settings-ipc` thread, a bounded channel into the UI thread, `Hello`/`Welcome`/`State`/`Refused`/`Focus`; the Settings tray item, the tray icon's double-click, a second launch opening settings, the widget menu's Edit in Settings
- [ ] Settings: connect, reconnect every second, controls disabled while not connected, a version mismatch named
- [x] `--self-test` round-trips every message through the encoder and a real local pipe, without a window
- [x] Test: framing limits (over-size, unknown kind, bad TOML close the connection); a second client refused; the client refuses a server that is not this exe; reconnect after the server goes away
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data`, release build — Settings from the tray, from a double-click on the tray icon and from a second launch; a second request focuses it; Dark, Light and System; kill the host while it is open and watch "Not connected" then reconnect; Task Manager: settings under 120 MB, none left after closing, host idle unchanged (perf-smoke)
- [x] Docs: DESIGN §3, §9 · spec · ADRs · README · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** Exit criteria 1, 2 and 8. The settings window's light palette is proposed here and reviewed by the owner on screen (FEAT-0018's note).
  - 2026-12-20, release build on `tmp-data`: Settings opened by the tray's Settings command (posted to the control window, the code the menu item sends) and by a second launch; a second request brought it to the front, minimised too; Dark, Light and System switched live from the tray (System = dark here); the host killed while it was open: the window reconnected to the restarted host within a second (log; too quick to see "Not connected" on screen); settings 51 MB private working set idle (94 MB in its first seconds), 0 s CPU in 30 s; tray Exit with the window minimised closed it, no process left; perf-smoke within budget (13.4 MB, 0.21 %, supervisor 2 MB, 51 ms to first present).
  - Not checked yet, so the Settings and App boxes stay open: a double-click on the tray icon and the widget menu's Edit in Settings (both need a real click); a version mismatch shown on screen; "controls disabled while not connected" has no controls to disable until FEAT-0031.
  - Fixed on the way: a minimised window ignored Focus and Exit, because eframe runs no frame while minimised; the pipe thread now restores or closes it through `zenith-platform-win` (GOTCHAS). The first window the host opened came up minimised; the next one it opened, and two started by hand, did not. Not explained; watch for it.
  - Test box: the host closing a connection on a bad frame is code, not a test; the decoder's errors are tested (`zenith-core::ipc`).
  - Left for later items: the window's size is not remembered (`[settings_window]`), the accent in `State` (FEAT-0033), the egui default window icon, selecting the widget on Edit in Settings (FEAT-0035). The settings process logs its own "Zenith started" and "Zenith stopped" in `activity.log`, which reads as if Zenith itself did.
  - Release build on `tmp-data`, 2026-12-24, by the agent: Settings started with `--settings` beside the running host connected within a second and, 12 s after opening on its first page, held 76.6 MB of private working set (the figure Task Manager shows as Memory and §14 measures; 195 MB committed), under the 120 MB budget; the host beside it 11.3 MB. Earlier the same day `activity.log` has "already open; brought to the front" for a second request from the tray, and the Logs page check of FEAT-0037 saw Settings reconnect through a host restart. Still not seen: a double-click on the tray icon, a plain second launch of the exe opening Settings, and a version mismatch named on screen (it cannot be made with one build).
  - Owner, 2026-12-24, shown the three checks above that were not seen: "Yes, accept it". Closed on that word; the Settings and App boxes stay unticked because those checks did not run.

### FEAT-0031 · Desktop page: the live preview, drag, resize and identify
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4.2 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0030
- [x] Monitors drawn to scale as Windows arranges them, each with its number and scale
- [x] Snapshots: sent only while subscribed, at most 10 a second per widget, newest only; none while the page is closed or the window minimised
- [x] Drag moves the real widget (across monitors too); the end is saved as monitor + percentage
- [x] Resize by edge and corner, width and height apart; each built-in definition has a minimum size and reflows (zenith-render); the host honours `size`
- [x] The selected widget's row: size, Lock, Click-Through, Z-Order, Background, Opacity, Accent, Identify (three accent flashes), Edit widget…, Duplicate, Remove (asks)
- [x] Test: snapshot coalescing; percent placement round trip across monitors; each built-in widget laid out at its minimum, its default and twice its default without overlap
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — drag and resize each built-in widget in the preview and watch the desktop; `layout.toml` written within 1 s; Identify; ui.md item 7 for every built-in widget; 150 % and 200 %, a second monitor if there is one; idle CPU with the page closed
- [x] Docs: DESIGN §4.5, §9 · spec · widgets.md · elements.md · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** Exit criterion 3. Resize is free width and height with reflow (owner, 2026-12-20).
  - Background and Opacity join the row with FEAT-0032 (spec §4.2), so the row box waits for it as well as for a click.
  - Gate (2026-12-20): fmt, clippy, 330 tests passed, deny, self-test passed. Tests added: the protocol's new messages and snapshot frames round trip, and a snapshot whose pixels don't match its size is refused; the pacer (one per 100 ms per widget, newest kept, cleared); a widget dropped on another monitor keeps that monitor and percentage after the monitors change; every built-in at its minimum, default and twice default at 100 % and 200 % with no layout problem, and each with problems at half its minimum (the check can fail); the page's drag clamps (a move across scales keeps DIPs, the minimum, the work area); Identify's three flashes.
  - Seen in the running app (release, `tmp-data`, one monitor at 100 %): the monitor labelled "1 · 100%" with all seven widgets drawn from their snapshots, the clock ticking in the preview; minimised, the window used 0 ms of CPU in 30 s and the clock was current again on restore; memory steady at 172 MB over a minute. Host CPU per 30 s: 219 ms with Settings closed, 312 ms minimised, 391 ms with the page open.
  - Not checked yet, so Drag, Resize, the row and the App box stay open: every one needs a real drag or click, which I don't make; nor 150 %/200 % (changing the scale needs the owner's go-ahead), nor a second monitor (there is none). `layout.toml` written within 1 s of a drop: not seen.
  - Owner, 2026-12-21: a drag in the preview didn't snap. A move there now snaps with `[snap]` from `State` through the same `zenith_core::snap` (`place::snapped`), Alt for freeform; test `a_move_snaps_beside_another_widget_and_freeform_leaves_it`; gate 348 tests passed. The owner dragged in the preview on 2026-12-21 and reported it snapping.
  - App, release build on `tmp-data`, 2026-12-24, one monitor at 100 %: the owner worked the Desktop page and reported "Done"; the agent then read the app's files. `activity.log` has moves of every widget, `Locked`, `ClickThrough`, `ZOrder` (Topmost, Normal, OnDesktop), Opacity, Background (Mica, Acrylic, Transparent, Image, Solid), Accent set and cleared, Identify, Duplicate and Remove; `config.log` has a `layout.toml` save in the same second as each; `layout.toml` holds positions as monitor + percentage and new sizes for Volume, System Monitor, Disk Space and Network. What the widgets looked like while this happened (the three flashes, the reflow, the preview against the desktop) is on the owner's word. Drag, Resize and the row are ticked on that. Across monitors was not made (one monitor), nor 150 % and 200 %, so the App box stays open.
  - A size in `layout.toml` now wins over the definition's default; Disk Space's height follows its drives only while no size is saved larger than it needs.
  - Display scale, 2026-12-24: the owner chose to skip the 150 % and 200 % checks ("Skip the scale checks"); not made. With no second monitor either, the App box stays open.
  - Owner, 2026-12-24, shown this item's open checks: "assume all those OK." Closed on that word. The App box stays unticked because its checks did not run: 150 % and 200 % scale, a second monitor.

### FEAT-0032 · Widget backgrounds: solid, transparent, image, acrylic and Mica
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4.3; docs/DESIGN.md §5.1; ADR-021 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Source:** owner, 2026-12-20
- [x] `background`, `background_image` and `opacity` per instance in `layout.toml`, with defaults in `[appearance]`
- [x] Image: magic-byte check, size and pixel limits, decoded on a worker thread, `cover` fit
- [ ] Acrylic and Mica: the wallpaper crop behind the widget as Windows shows it (fill, fit, stretch, tile, centre, span; a solid colour), blurred and tinted from the `panel` token (acrylic with noise), in the cached static layer; rebuilt on move, resize, wallpaper change and DPI change, never per frame
- [ ] A crop that fails: translucent solid, one `render` log line, the note in Settings
- [x] Opacity applied at present, no redraw
- [x] Test: crop geometry for each wallpaper style and two monitors; a value change doesn't rebuild the static layer; an oversized or mislabelled image is refused with a message
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — every built-in widget in every mode over a light and a dark picture wallpaper (the owner's go-ahead is needed before the wallpaper is changed), then over the solid one; drag an acrylic widget and see the crop follow; perf-smoke with every widget on acrylic
- [x] Docs: DESIGN §5.1 · spec · ADR-021 accepted · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** Part of exit criterion 4. Windows 10 can't be checked on this machine (ADR-018); recorded as not made.
  - GitHub CI, 2026-12-21: run 50792220367 (started by hand; GitHub runs only on `main`, `beta` and pull requests) passed the gate on `b934cfe` in 12 min, as Forgejo run 3102 had.
  - Built 2026-12-20: the `backdrop` thread (`apps/zenith/src/backdrop.rs`), `zenith-platform-win::wallpaper` (`IDesktopWallpaper` + WIC, only the part behind the widget), `zenith-core::wallpaper` (placement for each style), `zenith-render::backdrop` (blur, tint, noise, cover), the picture panel in the static layer, opacity at present (`Change::Opacity`), `AppEvent::WallpaperChanged`, and the row's Background, Choose Picture… and Opacity with the note.
  - Tests: 7 placement tests in `zenith-core::wallpaper` (every style, two monitors, span); a real crop of this desk's wallpaper; blur, Mica lighter than acrylic, fixed noise; cover fit; `a_picture_panel_is_drawn_once_and_again_only_for_a_new_picture`; the refusal of a mislabelled, damaged, oversized or too-many-pixel image was already tested in `zenith-platform-win::image` and is the same `decode` the backdrop thread calls. Gate 2026-12-20: fmt, clippy, 342 tests, deny, self-test.
  - App, 2026-12-20, release build, this desk's wallpaper as it is (none: a black background colour): the Settings preview showed Volume transparent, Disk Space on a picture, the clock on acrylic and the calendar on Mica; `layout.toml` kept every field through the host's rewrite; no backdrop warnings in `render.log`. Over a very colourful picture Disk Space's small text is hard to read at the 45 % tint.
  - App, 2026-12-20, with the owner's go-ahead to change the wallpaper (put back to none afterwards, settings compared): over a light picture the crops showed its colours but the panels were mid-grey under white text — fixed with a brightness ceiling on the tint (`over_a_light_wallpaper_the_panel_is_darkened_to_its_ceiling`), then every widget read well over it; switched to a dark picture while running, `WallpaperChanged` arrived and every crop was made again; a text file named `.png` as a widget's picture gave one `render` line naming the widget and the file type, and the widget a translucent panel. Gate again after the fix: 343 tests.
  - App, release build on `tmp-data`, 2026-12-24: the owner set Mica, Acrylic, Transparent, Image and Solid on a widget, moved widgets after it and ran Opacity from 100 down to 10 (all in `activity.log`); no backdrop warning in `render.log`. Opacity is ticked on the owner's word that the desktop widget followed. The Acrylic box stays open: a wallpaper change and a DPI change were not made, nor perf-smoke on acrylic. Owner, same day: "when set a widget background solid and opacity is 100%, why it not follow it?" — Solid draws the `bg` token, which Nova's dark theme sets to `#0A0E1A` at 55 % (`Theme::nova`, DESIGN §13), so a Solid panel is see-through at 100 % opacity; what Solid should mean is the owner's call, not decided here.
  - Still to check: the row's controls clicked (and the note seen under Background), a drag with acrylic, opacity on the desktop (the widgets were under a maximised window, and the preview doesn't carry opacity), perf-smoke with every widget on acrylic. The Acrylic, fallback and opacity boxes stay open until those are seen.
  - Wallpapers, 2026-12-24, by the agent with the owner's go-ahead ("You script it", "You take screenshots"): a light and a dark test picture made locally were set as Windows' wallpaper by script and the wallpaper set back to none afterwards (read back empty). Release build on a fresh scratch folder (`tmp-data/shots-data`, Backdrop on Windows' Wallpaper, one monitor at 100 %, dark theme), the six built-in widgets with the default background set to each mode in turn and the desktop captured from the screen: over the light picture Acrylic and Mica are dark panels with every text readable; Solid is the 55 % panel, grey over it, values readable and the dim label text faint; Transparent leaves white and dim text straight on the light picture, where values and labels are hard to read (the dark theme's text; nothing in the app warns of it). Over the dark picture all four are readable. With Acrylic running, the wallpaper was changed from light to dark and the panels followed within 4 s without a restart. No render warning was logged. Not made: Image as a default (it needs a picture per widget; the owner set one per widget the same day), the light theme, a DPI change (scale checks skipped by the owner), perf-smoke with every widget on acrylic (the script has no such option). So the Acrylic box (DPI change) and the App box (perf-smoke) stay open.
  - Owner, 2026-12-24, shown this item's open checks: "assume all those OK." Closed on that word. Three boxes stay unticked because their checks did not run: the crop remade at a DPI change (the Acrylic box), a failed crop's fallback seen with its note in Settings (the fallback box; the mislabelled-picture refusal was seen on 2026-12-20), and perf-smoke with every widget on acrylic (the App box).

### FEAT-0033 · Appearance page
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4.4 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0030, FEAT-0032
- [x] The shared colour picker: wheel, hex, the six Zenith Nova presets, Follow Windows
- [x] Secondary colour: Auto from the accent by a harmony (Nova's offset, complementary, split, triadic, analogous) or Custom; and Own Colour per widget on the Desktop panel
- [x] Accent Fixed / Follow Windows, default background, default opacity, App theme (kept in step with the tray's Theme submenu)
- [x] Each change live on the desktop and in the preview, and saved
- [x] Test: each `SetAppearance` field round-trips through `config.toml`; a bad hex is refused with a message; each harmony, and Nova's offset giving Nova's own pair
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — two accents and Follow Windows on every widget, each background default, opacity; restart and see them kept; the tray and the page agree on the theme
- [x] Docs: DESIGN §9 · spec · CHANGELOG · CHECKLIST
- **Notes:** Part of exit criterion 4. Gradient and palette accents are M3.
  - Owner, 2026-12-21: the six presets in DESIGN (not eight), a hue wheel for the picker; a secondary colour added, Auto (every harmony offered, Nova's offset the default) or Custom, and per widget on the Desktop panel. The Desktop page's row became a framed panel in two labelled columns (owner asked for it tidy).
  - Built: `SetAppearance` and `[appearance]`'s new keys (`config::save_appearance`, one write, newest only through the `config-save` thread), `Harmony` and `Rgb::to_hsv`/`from_hsv` in `zenith-core::config`, `secondary` per instance in `layout.toml`, `Theme::with_accent_alt`, `Change::Secondary` in the widget window; the Appearance page and `zenith-settings::color`.
  - Gate (2026-12-21): fmt, clippy, 350 tests passed, deny, self-test passed. Tests added: each `[appearance]` field saved, keeping the rest, and read back; bad secondary keys warn; every new message round-trips and a bad hex, harmony or mode is refused; each harmony, a grey staying grey, and Nova's offset giving `#B44CFF` from `#00E5FF`; the hex field's message.
  - Seen in the running app: the Appearance page drawn (Follow Windows with Windows' swatch, the wheel greyed out, the presets, Background, Opacity, the theme) and the Desktop page's empty panel. Not yet: any change made from the page, nor a restart to see it kept.
  - Owner's check, 2026-12-21 (`activity.log`, `config.toml`): Fixed and three accents picked on the wheel reached Zenith and were saved (`accent = "#FEF301"`, `accent_mode = "fixed"`, the secondary keys written with their defaults). Found: a still pointer on the wheel sent the same accent up to ten times a drag. Fixed (the picker keeps what it last sent; GOTCHAS), test `a_still_pointer_on_the_wheel_picks_once_even_before_zenith_answers`, failing before the fix; gate 351 tests passed. Not yet exercised: the secondary controls, a widget's own secondary colour, Background, Opacity, the theme from the page, a restart.
  - Owner's second check, 2026-12-21 (`activity.log`, `config.toml`, `layout.toml`): every harmony chosen in turn, Custom with a colour from the swatch's picker, and Own Colour for the secondary on three widgets, each sent once and saved (`secondary_mode = "custom"`, `secondary = "#4F4CFF"`; `secondary` on clock#1, calendar#1 and system-monitor#1); a 24-step drag on the wheel sent 24 different colours, none twice. After a restart the Desktop preview showed the red accent, the blue custom secondary on Network's Up and Disk's Write lines, and the three widgets' own teal accent. Not yet: Background, Opacity and the theme from the page.
  - Owner, 2026-12-21: a widget's Own Colour for the accent now starts from the accent it is drawn in (fixed or Windows'), as the secondary's does, not the window's selection colour (it gave a dull #07596A). Gate 351 tests passed; not yet ticked by hand.
  - Owner, 2026-12-21: README screenshots to come, showing several accent and secondary colours over different wallpapers (`docs/screenshots/`); each wallpaper change needs the owner's go-ahead.
  - App, release build on `tmp-data`, 2026-12-24: after a restart by the agent the owner reported the accent (`#8F762B`, fixed) and the acrylic default "all kept". The page's controls were not worked in this pass (nothing from them in `activity.log` or `config.log` after 20:45), so the open boxes stay open.
  - App, same build, a second pass by the owner at 21:37–21:39, read from `activity.log` and `config.toml`: a new fixed accent picked on the wheel (saved as `#17872E`), Secondary on Auto with the Complementary, Split, Triadic and Analogous harmonies, and the theme switched to Light and back to Dark from the page. Not in the logs, so their boxes stay open: Follow Windows, the default Background and the default Opacity, and the theme switched from the tray. After the agent's restart the owner reported the green accent kept.
  - App, same build, a third pass by the owner at 21:56–21:58, read from `activity.log` and `config.toml`: Follow Windows and back to Fixed, the default Opacity slid through its range, the default Background set to Mica (saved; Volume and Network, which have none of their own, are on it), the backdrop switched between Windows' and the picture, and the theme set to System and back to Dark from the page. "Live and saved" is ticked: every change is in `config.toml`, and that the desktop and the preview followed is on the owner's word. Still not in the logs: the theme switched from the tray's submenu, so the first box and the App box stay open for that alone.
  - Fourth pass, 22:00: the theme set to Light and Dark from the tray's submenu (`activity.log`, without the `settings:` prefix; `config.log` has `theme = "light"` and `"dark"` saved in the same second); that the page agreed is on the owner's word. The App box is ticked on the four passes together. Its exceptions: as a default only Mica was set today (Acrylic was the default before), not each of the five modes, and the per-instance row has set all five.

### FEAT-0034 · Font pickers per role and per widget
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4.5; docs/DESIGN.md §13.2 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0033
- [x] The shared font picker: Default, the bundled fonts, the installed families from the `font-list` thread with Loading and error states, a search box
- [x] Previews drawn by zenith-render on the font-list thread, cached per family, only for rows on screen
- [x] One picker per role on the Appearance page; an override per role on each instance; emoji style; Use my fonts in every skin
- [x] A missing `system:` font shown as missing
- [x] Test: the role precedence with an instance override; the preview cache keyed per family; the list filter
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — change each role and one widget's font, watch the desktop; scroll the installed list with no stall; restart and see them kept
- [x] Docs: DESIGN §13.2 · spec · CHANGELOG · CHECKLIST
- **Notes:** Part of exit criterion 4. The owner's answers (2026-12-22): the
  per-widget override sits in the selected widget's panel on the Desktop page
  now, and the Widgets page reuses it in FEAT-0035; a picker chooses a family
  only, no weight or size. Left out, and said so in the spec: the picker's
  sample line (digits, the role's text, Arabic) — a row shows the font's name
  in that font, and the desktop is the live sample. App, seen 2026-12-22 on the
  release build: with `widget_text = "system:Georgia"` in `config.toml` every
  widget's text came up in Georgia, and with `font_display = "system:Impact"`
  and `font_text = "system:Comic Sans MS"` on `calendar#1` in `layout.toml`
  that calendar alone drew its title in Impact and its days in Comic Sans, at
  start. **Not seen yet** (clicks in the Settings window are the owner's): the
  pickers themselves — the list, the previews, the search, a missing font's
  label, a live change of each role and of one widget, the window's own font
  changing, scrolling without a stall, and the choices kept over a restart.
  Docs stays open for the CHECKLIST row. Owner, 2026-12-23: the Fonts row
  showed once the panel had room; then asked for the widget's settings in a
  pane on the right of the drawing, with room for later settings — done here
  (sections Behaviour, Colours, Fonts; it scrolls), with the drawing at the
  top beside it; the owner: "Looks good". The App box stays open for what was
  not confirmed: scrolling the list without a stall, a missing font's label,
  and the choices kept over a restart.
  - App, release build on `tmp-data`, 2026-12-24, 21:39–21:44, read from `activity.log`, `config.toml` and `layout.toml`: the owner set the Settings, Widget Display, Widget Text (Algerian, then Arial) and Widget Mono roles, switched Use My Fonts in Every Skin on and off, and gave Calendar, System Monitor, Disk Space and the clock their own fonts; all are saved, and `render.log` has no missing-font line. How the desktop looked and that the installed list scrolled without a stall are on the owner's word. The agent then restarted the app and the owner reported the fonts "all kept". A missing font's label in the picker was not looked at in this pass.

### FEAT-0035 · Widgets page: gallery, instances and their settings
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4.6 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0031
- [x] Gallery of the built-in types with thumbnails rendered by the host from sample values; Add places a new instance
- [x] Instances under their type, hidden ones too: Duplicate, Rename (1–40 characters), Remove (asks, No by default), Show
- [x] The instance panel: name, Lock, Click-Through, Z-Order, Background, Opacity, Accent, fonts, and the type's own settings; Volume's beep switch
- [x] Test: Add always makes a new id; Rename's limits; Remove of the last instance of a type; the beep setting read by the Volume widget
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — add, duplicate, rename and remove each built-in type and watch the desktop and `layout.toml`; turn the beep off and turn the wheel over Volume
- [x] Docs: DESIGN §4.5, §9 · spec · widgets.md · CHANGELOG · CHECKLIST
- **Notes:** Exit criterion 5. Built 2026-12-23 with these choices of mine, for the owner to
  change: the page has the gallery and list on the left and the Desktop page's
  pane on the right, with one selection for both pages; Rename is inline in the
  list; the type's on/off settings are a general list on the definition
  (`switches`), of which Volume's beep is the only one; an unnamed widget is
  listed as its type and number ("Clock 2"), on the Desktop page too.
  "Add always makes a new id" is the existing
  `ids_count_from_one_per_type_name_and_are_never_given_twice`. Built later
  (2026-12-24): the widget menu's Edit in Settings selects the widget on this
  page — the host sends `Edit { id }`, at once to a connected window or after
  its `State` to one it has just started. Gate green with it (415 tests); the
  round trip of the message and the window keeping the id are tested, the
  host's now-or-after-Hello choice is not. Not seen in the app by the agent,
  since it needs a real right-click; the owner clicked it on the release build
  on `tmp-data` and reported "Works" (2026-12-24).
  The owner found the first layout not following the window's width and untidy
  (2026-12-23): the gallery became a grid of equal cards that fills the width,
  the list one framed box. Seen in a debug build opened on the page with
  `ZENITH_DEBUG_PAGE=Widgets` at one window width: six cards three a row,
  the list's first rows with their buttons in view. The owner then tried the
  release build and said it works (2026-12-23); which of the clicks and window
  widths they tried is not recorded, and I made none of them myself. Docs is
  open for the CHECKLIST row.
  - 2026-12-24: the Docs box waited only on `docs/CHECKLIST.md`, which moves after verification; the owner's "Works" on the gallery, the list and Edit in Settings is above, so the row is updated and the item closed.

### FEAT-0036 · Startup & Recovery page
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4.7; docs/DESIGN.md §11 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0030
- [x] Start with Windows through the tray's code path, with "Disabled by Windows Startup settings"
- [x] Start delay, Restore last session, Show cached values, Auto-restart, Restarts before giving up, Hang timeout
- [x] Crash history from `crash/`, newest first; Open report and Open folder through `zenith-platform-win`
- [x] Test: a refused Run write leaves the setting unsaved and shows the reason; the crash list's order and its empty state
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — Start with Windows on and off from the page with the registry checked and the tray agreeing; a report from a forced crash listed and opened
- [x] Docs: DESIGN §11 · spec · CHANGELOG · CHECKLIST
- **Notes:** Exit criterion 6. Safe mode's buttons come with safe mode (M3).
  Built 2026-12-23 with these choices of mine, for the owner to change: the
  window reads `crash/` itself (so the list shows while Zenith is down)
  rather than asking the host; "first line" is the line that says what
  happened, since every report's first line is the same title; a number is
  sent when its drag or typing ends; the delay slider stops at 60 s as the
  spec says though `config.toml` takes 10 minutes. `show_cached_values` was
  read and never acted on; it is now (GOTCHAS). The refusal test uses a
  missing exe path, the one refusal that needs no registry. Seen in a debug
  build opened with `ZENITH_DEBUG_PAGE`: the page with the scratch folder's
  nine reports listed. The owner tried the release build and said it works
  (2026-12-23), but the logs of that run show no change made from the page —
  no Start with Windows, delay or recovery edit — so the App box stays open:
  **not checked** are Start with Windows on and off with the registry and the
  tray, the numbers saved, and a report from a forced crash listed and opened.
  Checked 2026-12-24 on the release build, the owner clicking: ticking the
  page wrote the HKCU `Run` value (`"…\ZenithDesklet.exe" --autostart
  --data-dir "…\tmp-data"`) and `start_with_windows = true`, the tray's item
  was ticked too (owner), and unticking deleted the value and saved `false`;
  `activity.log` and `config.log` carry both changes. The host stopped by
  its process id: the supervisor wrote `crash/2026-12-24-115408.txt`,
  started a new host after 1000 ms with the six widgets where they were, and
  the window reconnected; the report was listed first and opened (owner).
  The number, the same day, by my own drag in the window with the owner's
  leave: Start Delay dragged to 36 s was sent when the mouse was released
  (`settings: StartDelay(36)`) and saved as `start_delay = "36s"`; 5 typed
  and Enter put it back. The owner's own two tries before that reached
  neither the window nor Zenith, cause unknown. Restarts Before Giving Up
  and Hang Timeout were not changed by hand; they share the delay's code.

### FEAT-0037 · Logs page and Export logs
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4.8; docs/DESIGN.md §12 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0030
- [x] The `log-tail` thread: the last 500 lines, following new ones and rotations, read-only and shared, only while the page is open
- [x] Filters by category, lowest level, widget and text; Pause; at most 10,000 lines held
- [x] A level dropdown per category, applied to the running host at once and saved
- [x] Export logs: a zip of `logs/` and `crash/` in `exports/`, redacted on the way in, `<data>`, `<app>`, `<home>`, no half-written file on failure; Open folder
- [x] An ADR for the zip writer
- [x] Test: the line parser; each filter; a rotation followed; the export redacts an IP, coordinates, a query string and the three folders, and lands in `exports/`
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — watch lines arrive while the host restarts; filter; change a level and see the host's log change without a restart; export and open the zip
- [x] Docs: DESIGN §12 · spec · ADR · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** Exit criterion 7. The view tails the files (owner, 2026-12-20).
  Built 2026-12-23 with these choices of mine, for the owner to change: the
  `zip` crate, as DESIGN §2 already names it, rather than a writer of our
  own (ADR-032); Widget and Text are both looked for anywhere in the line;
  each warning shows once though `error.log` repeats it; the levels sit in
  a folded Log Levels section; after an export the `exports` folder opens
  without the file selected; the lines are dropped when the page is left.
  Found: `[logging] redact` is not applied to the log files (BUG-0002).
  The owner tried the page on 2026-12-23 and asked for two changes, both
  made: every settings section in a card (`form::card`, used by
  Appearance, Startup & Recovery, the Logs filters and the Desktop pane),
  and only the level's word coloured, info in blue, as HyperStack does.
  Which clicks the owner tried is not recorded, so the App box stays open.
  Checked 2026-12-24 on the release build, the owner clicking: Provider set
  to Debug reached the host at once ("the provider log is now written at
  debug", same process), was saved under `[logging.categories]`, and
  `provider.log` took debug lines at the next subscription and after a
  restart. Export Logs wrote `exports/logs-2026-12-24-115319.zip` with the
  eight logs and ten crash reports; unpacked, no user name, drive path, IPv4
  address or query string was found, and 382 lines carry `<data>`, `<app>`
  or `<home>`. Lines arrived by themselves through a forced host restart
  and a category with a text filter left only matching lines (owner).
  **Seen once, not explained:** the owner's first Export Logs click left no
  folder, no zip and no log line; the second worked. Two later changes of
  the owner's (a level, the delay) also never showed in the window, which
  was healthy and connected in a screenshot, so the likelier cause is a
  click that did not land than a fault in Export Logs. Pause, by my own
  clicks with the owner's leave: the view stopped at 500 lines while three
  new ones were written, and Resume showed 503. **Not tried by hand:** the
  10,000-line cap and a rotation (the rotation has its test).

### FEAT-0038 · Your own backdrop picture for Acrylic and Mica
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4.4; docs/DESIGN.md §5.1, §8.2 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0032, FEAT-0033
- **Source:** owner, 2026-12-21
- [x] Appearance page: **Backdrop** — Windows' Wallpaper or My Picture, with Choose Picture… (Windows' Open dialog) and the chosen picture's name
- [x] The picture checked by magic bytes, size and pixel limits, decoded off the UI thread, and copied into `ZenithDeskletData/wallpapers/`, replacing the one before; a bad file says why and changes nothing
- [x] `[appearance] backdrop = "windows" | "picture"` and `backdrop_picture`, a path relative to the data folder
- [x] Acrylic and Mica blur the part of the picture behind each widget, the picture filling each monitor; remade when the choice or the picture changes; Windows' wallpaper changes are ignored while My Picture is on
- [x] While My Picture is on, the picture fills the whole desktop under the widgets (one click-through window over every monitor, owned by `Progman`, on-desktop widgets owned by it); taken away when the backdrop goes back to Windows' wallpaper; made again when a monitor changes
- [x] The Desktop page's preview draws the backdrop — the picture or Windows' wallpaper — under its monitors
- [x] The picture fills each monitor's work area (Fill Work Area, the default) or the whole monitor (Fill Whole Screen; `[appearance] backdrop_area`), and is made again when a work area changes
- [x] In Front of Icons or Behind Icons under the Backdrop row (`[appearance] backdrop_behind_icons`); behind them the picture is a child of `Progman` below the icons, drawn through DirectComposition
- [x] Test: the copy lands in `wallpapers/` and replaces the last one; a mislabelled or oversized file is refused; the crop geometry for a picture filling two monitors; the keys round-trip through `config.toml`
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — choose a picture, see every Acrylic and Mica widget take it; switch back to Windows' wallpaper; restart and see the choice kept; move the data folder and see it still found
- [x] Docs: DESIGN §5.1, §8.2, §8.3 · spec · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** Owner's choices, 2026-12-21: behind Zenith's panels only — Windows' own wallpaper is never changed (portable rules); one picture at a time, copied in; planned here in M2, and M3's "all settings" export (ROADMAP M3, `.zdpack`) carries `wallpapers/` with it.
  - Built 2026-12-21: `ImportBackdrop` and `SetAppearance` `backdrop`; the host copies the picture on a `backdrop-import` thread (`backdrop::import`: 20 MB before reading, magic bytes and pixels by decoding, written as `.importing` then renamed, the old one removed) and answers through `State` (`backdrop`, `backdrop_picture`, `backdrop_note`); `wallpaper::behind(rect, Some(picture))` crops it with Fill on the monitor under the widget, over black. Tests: `a_picture_lands_in_wallpapers_and_replaces_the_last_one`, `a_mislabelled_or_oversized_file_is_refused_and_changes_nothing`, the config round trip and `a_backdrop_picture_outside_wallpapers_is_ignored_with_a_warning`; the geometry is `fill_covers_the_monitor_and_cuts_the_overflow_evenly` (the left monitor). The crop test found a transparent PNG left holes (GOTCHAS). Gate: 354 tests passed. Not yet seen in the app.
  - Owner's check, 2026-12-22: Choose Picture… copied `Neon Space.png` (1920×986) into `tmp-data/wallpapers/`, wrote `backdrop = "picture"` and `backdrop_picture = "wallpapers/Neon Space.png"`, no error logged. With Background Acrylic the owner saw no change: that picture is nearly black and the acrylic tint darkens it, so it looks like Windows' wallpaper. Checked with a vivid gradient set in `config.toml` and a restart: the calendar's panel turned an olive blur of it, so the choice survives a restart and acrylic blurs the picture. The bad-file refusal is checked by the tests only. Not yet checked in the app: switching back to Windows' Wallpaper, Windows' wallpaper changes being ignored, Mica, and moving the data folder. The page's scroll area shrank to its widest row, so the picture's name ran under the scroll bar; it now takes the panel's full width (owner, 2026-12-22).
  - The owner still couldn't recognise the picture: the brightness ceiling was reached by growing the navy tint up to 95 %, so every light backdrop became the same grey-blue, and Acrylic's 62 % tint left little of a dark one. Owner's choice, 2026-12-22: colours kept and a lighter tint over the user's own picture — the ceiling is now reached by scaling brightness (`dim`), and the base tint over the own picture is 35 % acrylic, 25 % Mica (ADR-021 amended, GOTCHAS). Tests first, failing on the old code: `a_bright_backdrop_is_darkened_but_keeps_its_colour`, `the_users_own_picture_shows_through_more_than_windows_wallpaper`. Gate: 356 tests passed. App, release build, Acrylic over Neon Space: the clock, calendar, volume and system-monitor panels show its blurred cyan rings, unlike the purple Windows wallpaper around them, and the text stays readable (screenshots taken).
  - The owner wanted the picture across the whole desktop as well, with the panels blurring it, drawn by Zenith over the desktop (icons covered), and the preview to show it (owner, 2026-12-22). Built: `widget::set_desktop_backdrop` (one layered, click-through window over every monitor, owned by `Progman`, kept at the bottom; on-desktop widgets owned by it, given back to `Progman` before it closes — ADR-022 amended), `backdrop::desktop` on a `desktop-backdrop` thread (newest ask wins), `AppEvent::DisplayChanged`; the Settings preview gets each work area's backdrop through `PreviewBackdrop` on a `backdrop-preview` thread, shrunk to 480 px. Tests: `two_monitors_make_one_picture_clear_where_neither_is`, `a_backdrop_is_shrunk_to_fit_and_averaged`. Gate: 358 tests passed. App, release build: Neon Space across the desktop with every widget over it and the acrylic panels blurring it; the Desktop page's monitor shows it under the snapshots. Not checked: clicks reaching the desktop through it, Win+D, switching back to Windows' Wallpaper in the running app, a monitor change, Explorer restarting.
  - The owner asked for the picture in front of or behind the desktop icons (2026-12-22). Behind first used `0x052C` and a layered child — of `Progman`'s new `WorkerW`, then of `Progman` below `SHELLDLL_DefView`: placed right and visible, never drawn (24H2's `Progman` has no surface). Owner's choice: try DirectComposition. Built: `[appearance] backdrop_behind_icons`, `SetAppearance` `backdrop-behind-icons`, `State`'s `backdrop_behind_icons`, the two radio buttons, `composition::Composed` (a DirectComposition surface on Direct3D 11, WARP as fallback), the exe's manifest, and the backdrop made again once on `TaskbarCreated` (ADR-022 amended, GOTCHAS). Tests: the config and IPC round trips carry the key. App, release build, Behind Icons: Neon Space fills the desktop under the widgets; the window is `Progman`'s child between `SHELLDLL_DefView` and `WorkerW`. Not checked: the icons drawn over it (the desktop icons are hidden on this machine), switching between the two in the running app, Explorer restarting, a build before 24H2.
  - Owner's check, 2026-12-22 14:47: switched In Front of Icons ↔ Behind Icons five times on the Appearance page; each saved `[appearance]`, no error or render warning logged, and it ended in front: a top-level `ZenithBackdrop` again, Neon Space across the desktop under every widget. Still not seen: the icons over the picture (the desktop icons stay hidden here), Explorer restarting, a build before 24H2.
  - The owner's FlexTaskbar reserves its own space and the picture ran under it (owner, 2026-12-22). The picture now fills each monitor's work area — the desktop picture (`backdrop::desktop` uses `Monitor::work`), the panel crops (`wallpaper::behind` places it on the monitor's `rcWork`) and so the preview. Test: `fill_on_a_work_area_keeps_clear_of_a_reserved_taskbar`.
  - The owner asked what happens when FlexTaskbar and Windows' taskbar hide themselves, and chose both answers (2026-12-22): the picture follows the work area live — `AppEvent::WorkAreaChanged` from `WM_SETTINGCHANGE`/`SPI_SETWORKAREA` remakes the desktop picture and the panels and sends the monitors to Settings — and a setting, Fill Work Area (the default) or Fill Whole Screen (`[appearance] backdrop_area`, `SetAppearance` `backdrop-area`, `State`'s `backdrop_area`; `wallpaper::behind` and `backdrop::desktop` take the area). Tests: the config and IPC round trips carry the key. Gate: 361 tests passed. App, release build: the backdrop window is (0,0)–(1920,984), the monitor's work area on a 1920×1080 screen with FlexTaskbar reserving 96 px (read from the window; no screenshot could be taken). Not checked: the live update when a bar hides or moves, Fill Whole Screen from the page, the panels and the preview.
  - App, release build on `tmp-data`, 2026-12-24: the owner chose a backdrop picture three times; two were copied into `wallpapers/` and saved (`config.log`), and a 34,595,745-byte file was refused with "That picture can't be used: it is 34595745 bytes; the limit is 20 MB" (`error.log`). After a restart by the agent the owner reported the picture kept.
  - App, release build on `tmp-data`, 2026-12-24, 22:04–22:08, one monitor at 100 %: the owner was given five steps (Acrylic and Mica over the picture and a new picture; Fill Work Area and Fill Whole Screen with a bar hiding; the desktop icons shown and Behind/In Front of Icons; Explorer restarted; Windows' wallpaper changed while My Picture is on) and reported "done. assume all OK". In `activity.log`: Mica and Acrylic set on a widget, `BackdropArea` Screen and Work, two `WorkAreaChanged` after it, `BackdropBehindIcons` on and off, Backdrop to Windows' and back to the picture; no render warning or error. Not in the logs, and so wholly on the owner's word, including whether the step was made at all: the icons drawn over the picture, Explorer restarting, and Windows' wallpaper changing. The boxes are ticked on that word, the owner's to give.
  - Moved data folder, by the agent, same day: the app started on a copy of `config.toml`, `layout.toml` and `wallpapers/` at another path showed the `ZenithBackdrop` window over the work area ((0,0)–(1920,984)) within 3 s and logged no render warning, so the relative `backdrop_picture` is found from wherever the folder is. The copy was deleted afterwards. (A first probe with `FindWindowW` reported no window in a run that had one; the check was repeated with `EnumWindows`, which also finds it in the ordinary run.)

### FEAT-0039 · Main and label text colours, app-wide and per widget
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4.4; docs/DESIGN.md §4.4, §8.3 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0033, FEAT-0038
- **Source:** owner, 2026-12-22
- [x] Appearance page: **Text** — Main Text (Theme or Custom) and Label Text (Auto, Theme or Custom); Auto is the main text colour dimmed
- [x] Desktop panel: the same two for one widget, over the app-wide ones, like accent and secondary
- [x] `[appearance] text_mode`/`text`, `label_mode`/`label` in `config.toml`; per-instance `text` and `label` in `layout.toml`; drawn through the existing `text` and `text_dim` tokens, so no widget changes its own colours
- [x] Test: the keys round-trip; a bad colour warns and falls back; the per-widget colour beats the app-wide one; Auto follows the main text colour
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — set both colours app-wide and on one widget; see main text (values, day numbers) and label text (units, captions, weekday names, the date under the clock) change on the desktop and in the preview; restart and see them kept
- [x] Docs: DESIGN §4.4, §8.3 · spec · CHANGELOG · CHECKLIST
- **Notes:** Owner's choices, 2026-12-22: main text Theme or Custom; label text Auto, Theme or Custom; set app-wide and per widget. Text drawn in the accent, secondary, warn or crit colour (the clock's time, the calendar title and today, Down/Up, the volume state) keeps those colours. Waits for FEAT-0038's app check (owner, 2026-12-22).
  - Started on the owner's word, 2026-12-22, before FEAT-0038's app check was finished. Built: `TextMode`, `LabelMode`, `config::text_colours` and `dimmed` (Auto: 55 % of the main text over Nova's panel; the theme's label while the main text is the theme's); `text`, `label` in `layout.toml`; `SetAppearance` `text-mode`, `text`, `label-mode`, `label`, `Change::Text`, `Change::Label` and the `State` fields; the host puts them into each widget's `text` and `text_dim` tokens (`instance_theme`); the Appearance page's Text section and the Desktop panel's Main Text and Label Text rows. Tests: `a_widgets_text_colours_are_its_own_then_the_apps_then_the_themes`, `a_bad_text_colour_warns_and_keeps_the_default`, the config, layout and IPC round trips. Gate: 361 tests passed. Not yet seen in the app.
  - Owner's check, 2026-12-22: Custom main and label text set from the page changed the clock and the charts at once, but not the calendar or the volume: the host told widgets to draw again only for the accent, secondary and background changes, and those two draw at no other time. Test first, failing on the old code: `a_change_of_any_colour_a_widget_draws_in_redraws_every_widget`; `draws_again` now names every `AppearanceChange` (GOTCHAS).
  - Owner's check after the fix, 2026-12-22: "its working now" — the calendar and the volume change with the page. Gate: 362 tests passed. Not confirmed: a widget's own Main Text and Label Text from the Desktop panel, and the colours kept over a restart (the scratch `config.toml` holds `text_mode = "custom"`, `label_mode = "custom"`).
  - App, release build on `tmp-data`, 2026-12-24: after a restart by the agent the owner reported the custom main (`#DE0F25`) and label (`#2A3FC7`) text colours "all kept"; they were set in an earlier session. Setting them app-wide and on one widget was not done in this pass, so the App box stays open.
  - App, same build, 21:38–21:42, read from `activity.log`: the owner switched Main Text and Label Text app-wide between Theme, Auto and Custom, and picked both colours on one widget from its pane. A new app-wide custom colour was not picked in this pass (the saved ones are from an earlier session).
  - Third pass, 21:58: Main Text to Custom and back to Theme, Label Text to Auto; still no app-wide colour picked, so the App box stays open.
  - Fourth pass, 22:00–22:01: Main Text set to Custom and a colour picked (saved `#C00FDE`), Label Text the same (`#00E5FF`). With the per-widget picks at 21:41 and the restart at 21:34 the App box is ticked; which texts changed on screen is on the owner's word.

### FEAT-0040 · Clock faces: Digital, Analog and Neon Ring
- **State:** Completed · **Spec:** docs/specs/widgets.md §5; docs/specs/elements.md §4.12; docs/DESIGN.md §5.3, §7 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0024, FEAT-0031
- **Source:** owner, 2026-12-22
- [x] A `dial` element: twelve hour marks in the static layer, hour and minute hands in the main text colour and a second hand in the secondary colour, drawn again only when its time changes, with no frame clock
- [x] The clock's three faces — Digital (as before), Analog (the dial with the date under it) and Neon Ring (the time inside a ring of sixty segments lit by the second) — each a definition with its own size and minimum size; `time.second` from the `time` provider for the ring
- [x] The face is chosen per clock from a **Face** submenu in its right-click menu and a **Face** row in its panel on the Desktop page; saved as `face` in `[instance.settings]`; the clock takes the new face's own size
- [x] Test: the hands point at the time (3:00:30, 3:30, 15:30); no second hand when off; marks alone with no time; a new second draws again and the same one doesn't; each face's keys, looks and setting; a face named in the settings is the one made, an unknown one is Digital with a warning; goldens of Analog and Neon Ring at 1.0, 1.5 and 2.0; both reflow at their minimum, default and twice default size; the IPC round trip of `choose` and an instance's choice
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — right-click the clock → Face → Analog, then Neon Ring, then Digital; the same from the Desktop page's panel, with the preview following; restart and see the face kept; a second clock keeps its own face; idle CPU still ~0 %
- [x] Docs: specs · DESIGN §5.3, §7 · ROADMAP question 14 · CHANGELOG · CHECKLIST
- **Notes:** Owner's choices, 2026-12-22: all three faces; chosen in Settings and in the right-click menu; the analog face is a dial with hour marks, three hands (the second hand in the secondary colour) and the date in label text below. The analog face had been deferred to M3 (ROADMAP question 14, 2026-12-16); the owner asked for it now. All faces tick once a second: none animates between seconds, so the idle cost is the digital clock's.
  - Built 2026-12-22: `Kind::Dial`; `ClockFace`, `clock_face` and `Definition.looks` (`Looks`); `time.second`; `WidgetContent::choice`/`choose`, the menu's submenu, `WidgetEvent::Chose`, `Change::Choose`; IPC `choose` and `InstanceInfo.choice`; the host's `definition_of(type, settings)` and `chose`; the Desktop panel's row. Gate: 368 tests passed, clippy, deny and the self-test clean. The twelve new golden images were looked at (2.0 scale): hands at 14:05:09, nine segments lit. Not yet seen in the app: the owner's copy of Zenith was running and locks the release exe, so no release build was made. Known gap: a face chosen from Settings for a clock that is hidden keeps the old face's saved size until it is shown and moved.
  - App, release build, 2026-12-22 (100 %, one monitor): with `face = "analog"` written into the scratch `layout.toml` the clock started as the dial at 200 × 216, hands at the time, second hand in the secondary colour, date in label text, with the custom text colours of the scratch config; the Desktop page's preview showed the same dial. Not checked: the Face submenu and the panel's Face row (they need real clicks, which the owner makes), Neon Ring on the desktop, the face kept after a change and a restart, two clocks with different faces, idle CPU.
  - Owner's check, 2026-12-22: "Works" — Face from the clock's right-click menu and from the Desktop panel, and the face kept over a restart, as asked. The App box stays open for what was not confirmed: a second clock with its own face, and idle CPU.
  - App, debug build, 2026-12-23: three clocks side by side from one layout file, one Digital, one Analog and one Neon Ring, each with its own face on the desktop and in the Desktop page's preview, and each pane's Face row naming its own. Idle CPU is still to be measured on a release build.
  - Idle cost, release build on `tmp-data` (six widgets, a clock and the System Monitor among them, Settings closed), 2026-12-23: 672 ms of processor time in 60 s, 1.1 % of one core and 0.035 % of the 32-thread machine, with 17.7 MB private memory. Read from the host process's counters, not from perf-smoke.
  - Idle CPU, release build on `tmp-data`, 2026-12-24: with the six widgets and one Disk Space copy shown, the clock on the Analog face with its second hand, the host used 297 ms of CPU in 30 s (about 1 % of one core, 0.25 % of a 4-core machine, inside DESIGN §14's 0.5 %) at 20.9 MB private; the supervisor 0 ms at 2.7 MB. On 2026-12-20 the digital clock's layout measured 219 ms in 30 s. With the owner's "Works" of 2026-12-22 and the three clocks seen on 2026-12-23, the App box is ticked.

### CR-0002 · At most five widgets of one type
- **State:** Completed · **Spec:** docs/DESIGN.md §4.5; docs/specs/settings-app.md (What is implemented); docs/PROPOSAL.md §8 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Source:** the owner, 2026-12-23: "make a limit for widget to duplicate, for example 3 or 5"; five per type, for Add and Duplicate alike, chosen the same day
- [x] Spec first: DESIGN §4.5 and PROPOSAL no longer say "as many times as you like"
- [x] The host refuses Add and Duplicate past five of a type, hidden ones counted, with a tray notice and `Refused`
- [x] Settings greys out Add in the gallery and Duplicate on the Widgets and Desktop pages at the limit, with a hint
- [x] Test: a type is full at five, hidden ones counted, and other types are not
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App (`--data-dir ./tmp-data`): add Clocks to five and see Add and Duplicate grey out; Duplicate from a fifth clock's menu shows the notice and makes nothing; remove one and they come back
- [x] Docs: DESIGN · PROPOSAL · README · spec · CHANGELOG · CHECKLIST not needed
- **Notes:** A layout that already holds more than five of a type is loaded as it is; no more can be added. The widget menu's Duplicate stays enabled and answers with the notice. The host's own check has no unit test (it needs the running host); the rule it shares with Settings is tested.
  - App, debug build on a scratch layout with five clocks, one of them hidden, 2026-12-23, from pictures of the Settings window: Add on the Clock card and Duplicate on every clock were greyed out on the Widgets page, and Duplicate in a clock's pane on the Desktop page; the other types' Add and Duplicate were not. Not checked, they need real clicks: Duplicate from a fifth clock's own menu and its notice, and Add and Duplicate coming back after one is removed.
  - App, release build on `tmp-data`, 2026-12-24: the owner duplicated clocks up to five (clock#2 to clock#6 in `activity.log`, ten instances in `config.log`) and removed them again, and reported "Done". No refusal is in the logs, so Duplicate from a fifth clock's own menu was either not tried or is not logged; the App box stays open for it.
  - Owner, 2026-12-24, shown this item's open checks: "assume all those OK." Closed on that word. The App box stays unticked because one check did not run: Duplicate from a fifth clock's own menu and its tray notice.

### CR-0004 · The Settings window follows HyperStack's layout standard
- **State:** Completed · **Spec:** docs/specs/settings-app.md §3 (The layout standard), §4.6; .claude/rules/ui.md (The settings layout standard) · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0037
- **Source:** the owner, 2026-12-24: "Can you at least follow some of the rules in sibling project (hyperstack) for UI such as table, table header, input component, gap between component, gap between row settings, etc.", then "refer also button"
- [x] Spec first: settings-app.md §3 gains the layout standard; ui.md gains the rules a page follows
- [x] `form` holds the numbers and the pieces: one field height in the window's style, the gaps, `field_grid` with `label`, `sub_label`, `control_row` and `row_hint`, `options`, `line_edit`, `slider`, `button`, `danger_button`, `icon_button`, `subsection`, `table`
- [x] Every page uses them: Startup & Recovery, Appearance, Logs, the widget pane on the Desktop and Widgets pages, the Widgets gallery and list, the font and colour pickers
- [x] Tables with the accent header band: Crash History, Fonts, Your Widgets (row actions as icons with tooltips, disabled not hidden)
- [x] Test: the window's style gives every input one height and no growth on hover
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App (`--data-dir ./tmp-data`): every page in the dark and the light theme, at 100 % and 150 %; each button, the table rows' icons and the inline rename clicked; the window at its minimum size
- [x] Docs: spec · ui.md · CHANGELOG · GOTCHAS · README's screenshots retaken (2026-12-27)
- **Notes:** What was taken from HyperStack (`.claude/rules/ui.md` and `hs-ui`'s `form.rs` and `table.rs` there) and what was not, my choices and the owner may change them: taken — the field height (32), the gaps (row 10, button 8, option 18), the two-column form with a 170 label column, buttons with an icon and a label, the card's margins, the table's header band, striping and row heights, the slider's filled rail, no growth on hover. Not taken — sortable and resizable table columns, the toolbar and the dialogs' footer (Zenith has no such surface yet); `egui_extras` is not a dependency here, so the table is drawn by `form::table`. The widget pane keeps its own 84-wide label column: it is 330 wide. The gallery's Add became the plus alone, with a tooltip, so a type's name shows whole.
  - Gate, 2026-12-24: 416 tests passed, fmt, clippy, deny and the self-test clean.
  - App, release build on `tmp-data`, 2026-12-24: the owner clicked through the new layout and reported "Looks good" — on the owner's word, not seen by the agent, and without saying which of the buttons, the light theme or the minimum size were tried. 150 % was not made (it needs a Windows display change, left for the display scale checks), so the App box stays open.
  - App, debug build on a scratch layout (`tmp-data/checks`, 100 %, one monitor, dark theme), 2026-12-24, from pictures of the Settings window made tall enough to show a whole page: Startup & Recovery (the two-column cards, the Crash History table with three reports), Appearance (every card, the Fonts table's header and first row), Logs, the Widgets page (gallery, the table of seven widgets, the pane) and the Desktop page's pane. Glyphs seen drawn: folder, refresh, report, pause, export, picture, identify, edit, duplicate, remove, add, show. Not seen: the resume, yes and no glyphs, the light theme, 150 %, the minimum window size, the inline rename, and no button was clicked.
  - 150 %, 2026-12-24: the owner chose to skip the scale checks; not made.
  - Owner, 2026-12-24, shown this item's open checks: "assume all those OK." Closed on that word. Two boxes stay unticked: App (150 %, and no pass through every page in the light theme and at the minimum size was recorded) and Docs (the README's four Settings page screenshots still show the layout from before this item).

### FEAT-0042 · A widget's own outline: colour, thickness and opacity
- **State:** Completed · **Spec:** docs/DESIGN.md §4.5; docs/specs/settings-app.md (Desktop page, the widget's pane); docs/specs/elements.md (What is implemented) · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0031, FEAT-0039
- **Source:** the owner, 2026-12-23: "Add option for each widget can set outline border color, thick and opacity"
- [x] Spec first: DESIGN §4.5's three keys, the pane's Outline section, the renderer's own frame line
- [x] `Outline` (colour, width in DIPs 0–8, opacity 0–100 %) on an instance: read from and written to `layout.toml`, carried over IPC (`change = "outline"`, `InstanceInfo.outline`), copied by Duplicate
- [x] The renderer draws it in the static layer: the panel filled to its edge, the line wholly inside over it; without one the hairline is drawn exactly as before (the golden images do not change)
- [x] The Desktop page's widget pane has an **Outline** card: Own Outline with a swatch, then Thickness and Opacity
- [x] Test: the line's colour, width and opacity in the drawn panel, none for 0 width or 0 opacity, the hairline without one; the layout file's read, round trip and warnings; the IPC round trip and refusals; clamping
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — select a widget on the Desktop page → Outline → Own Outline; change the colour, Thickness and Opacity and see the widget and the preview follow; restart and see it kept; turn it off and see the thin line back; over Transparent, Acrylic and a picture background
- [x] Docs: DESIGN §4.5 · specs · CHANGELOG · CHECKLIST · README not needed
- **Notes:** Filed under M2 because it is one more section of the widget pane the milestone builds. My choices, the owner may change them: thickness 0 to 8 DIPs in half steps (the built-in widgets pad their content by more than that); the line is drawn inside the panel's edge, so a widget never grows; an own outline starts as 1 px of the accent the widget is drawn in; no app-wide outline setting on the Appearance page — the request was per widget. A panel with no radius (none of the built-in ones) has no frame line and so no outline.
  - Gate, 2026-12-23: 412 tests passed, clippy, deny and the self-test clean.
  - App, debug build on a scratch layout (`tmp-data/checks`, 100 %, one monitor), 2026-12-23, from pictures of the widget windows and of the Settings window: a clock with `outline = "#FF4D9A"`, 4 px, 100 % drew the pink line on the desktop and in the Desktop page's preview; a Neon Ring clock with width 0 drew no line; a System Monitor on Acrylic drew 2 px of white at 80 %; an Analog clock on Transparent drew 8 px of cyan at 50 %; the pane's **Outline** card showed each one's switch, swatch, Thickness and Opacity as the file had them. The first look found two defects, fixed before the second (GOTCHAS, Widget Windows and Rendering): the outline's colour reached every meter's track through the `panel_line` token, and a Transparent widget drew no outline. Not checked, they need real clicks: turning Own Outline on and off, the swatch and the two sliders changing the widget live, the values kept after a change and a restart, a picture background. A debug build selects the widget `ZENITH_DEBUG_SELECT` names, which is how the pane was seen.
  - App, release build on `tmp-data`, 2026-12-23: the owner clicked through it and reported "Works" — the checks that need a click are on the owner's word, not seen by the agent.

### FEAT-0043 · Clock options: the date, hour numbers and the second hand
- **State:** Completed · **Spec:** docs/specs/widgets.md §5 (Clock options); docs/specs/elements.md §4.12; docs/DESIGN.md §7 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0040, FEAT-0035
- **Source:** the owner, 2026-12-23: "make clock can be customize also like for all clock enable/disable date below, for analog clok with/without clock number, etc"
- [x] Spec first: widgets.md §5, elements.md §4.12, the settings table
- [x] **Show the Date** for every face (`date`, on): off, the clock has no date and is 24 DIPs shorter, at its minimum too
- [x] **Hour Numbers** for the Analog face (`numbers`, off): 1 to 12 inside the marks, drawn with the static layer
- [x] **Second Hand** for the Analog face (`second_hand`, on)
- [x] **Hour Marks** for the Analog face (`marks`, on): the marks beside the numbers, off for numbers alone or a bare dial (owner, 2026-12-23: "the indicator beside number also can be enable/disable")
- [x] They are the clock's switches in its pane on the Desktop and Widgets pages; a switch redraws the clock at once, is saved in `[instance.settings]` and is kept when the face changes
- [x] Test: the numbers drawn only when asked, under their marks, and not again on a new second; each switch in the definition made from an instance's settings, the size without the date, the switches each face lists, a bad value as the default; every face with its switches the other way reflows at its minimum, default and twice default size; the host makes a clock with its switches whatever its face setting
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — select a clock on the Desktop page; untick Show the Date and see it go and the clock shrink, on each face; on the Analog face tick Hour Numbers and untick Second Hand; change the face and see the switches kept; restart and see them kept
- [x] Docs: specs · DESIGN §7 · CHANGELOG · CHECKLIST · README not needed
- **Notes:** The owner's "etc" was not spelled out; I built the two named and added Second Hand, which the dial already had as a field. Not built, to be asked for if wanted: seconds on or off in the digital time, 12 or 24 hours (both follow Windows' time format today), Roman numerals, numbers in place of the marks, the options in the clock's right-click menu. Hour numbers are left out when the dial is so small they would be under five pixels tall.
  - Gate, 2026-12-23, run again with Hour Marks: 415 tests passed, clippy, deny and the self-test clean. The clocks with their switches the other way are checked for reflow at the three sizes but not for the test's "cramped at half its minimum" proof: a dial alone has no text to cut, so that proof cannot hold for it.
  - App, debug build on a scratch layout (`tmp-data/checks`, 100 %, one monitor), 2026-12-23, from pictures of the widget windows and the Settings window: a Digital clock with `date = false` was 272 × 64 with no date; a Neon Ring clock without its date 200 × 192; an Analog clock with `numbers = true` and `second_hand = false` showed 1 to 12 inside the marks, two hands and the date; another with numbers and no date showed its second hand and no date; the pane listed Show the Date alone for Digital and all three for Analog, ticked as the file had them. Not checked, they need real clicks: a checkbox changing the clock live and its size, the switches kept over a face change, and kept after a change and a restart.
  - App, release build on `tmp-data`, 2026-12-23: the owner clicked through it and reported "Works" — the checks that need a click are on the owner's word, not seen by the agent.

### BUG-0001 · A test fails when the processor is boosted: the raw CPU counter is over 100
- **State:** Completed · **Spec:** docs/GOTCHAS.md (Providers: `% Processor Utility` can read past 100) · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Source:** Forgejo CI run 3128 on bbab205, 2026-12-22
- [x] Reproduced: `metrics::tests::counters_open_read_and_keep_the_order_asked_for` asserted the raw `_Total` of `% Processor Utility` within 0–100 and read 146.87 in CI
- [x] Fix: the test accepts any finite reading that is not negative; the raw counter is allowed past 100 and the `cpu` provider clamps it (already tested by `the_total_each_core_in_order_and_a_history_are_published`)
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] CI green on the branch again
- [x] Docs: GOTCHAS · CHANGELOG not needed (no behaviour a user sees)
- **Notes:** The test was wrong, not the code: GOTCHAS already said the counter passes 100 and must be clamped by whoever shows it. The owner chose to fix the bound (2026-12-22). The failure depends on the processor's speed at the moment of the test, which is why earlier runs passed. Forgejo CI run 3129 on d05822f passed (2026-12-22).

### FEAT-0044 · A Solid background's own opacity
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4.2, §4.3 (Fill Opacity); docs/DESIGN.md §4.5, §5.1 · **Milestone:** M2
- **Branch:** feat/m2-settings-app
- **Depends on:** FEAT-0032
- **Source:** the owner, 2026-12-24: "when set a widget background solid and opacity is 100%, why it not follow it?", then "Solid for background only and have their own opacity that not effect foreground text"
- [x] Spec first: settings-app.md §4.3 gains Fill Opacity; DESIGN §4.5 and §5.1 gain `background_opacity`
- [x] `background_opacity` (0–100 %) on an instance: read from and written to `layout.toml`, carried over IPC (`change = "background-opacity"`, `InstanceInfo.background_opacity`), copied by Duplicate
- [x] A Solid panel is drawn that much, in the static layer; the text, the meters and the frame line are whole; the other modes ignore it; without one the theme's strength, as before (the golden images do not change)
- [x] The widget pane has **Fill Opacity** under Background while that is Solid
- [x] Test: the layout file's read, round trip and warning; the IPC round trip and refusal; the panel's fill colour for each mode (`solid_panel`: only a Solid panel's alpha moves)
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App (`--data-dir ./tmp-data`): a Solid widget at Fill Opacity 100 % hides the wallpaper behind it and at 0 % shows only its text and line; the text does not fade; the preview matches the desktop; restart and see it kept; Duplicate keeps it
- [x] Docs: DESIGN · spec · CHANGELOG · CHECKLIST · README not needed
- **Notes:** The cause of the owner's question: Solid draws the `bg` token, which Nova's dark theme sets to `#0A0E1A` at 55 %, so a Solid panel was 45 % see-through with Opacity at 100 %. My choices, the owner may change them: per widget only (no app-wide default on the Appearance page); the whole-widget **Opacity** stays as it is, fading text and panel together; the default look does not change, a widget without its own value is drawn as before.
  - Gate, 2026-12-24: 418 tests passed, fmt, clippy, deny and the self-test clean. The test is of the fill colour the widget hands the renderer, not of drawn pixels; that the text stays whole on screen is for the App box.
  - Duplicate copies it because a copy is the original's `Placed` cloned; no test of its own.
  - App, release build on `tmp-data`, 2026-12-24, one monitor at 100 %: the owner slid Fill Opacity on Disk Space from 0 to 100 %, switched it to Acrylic, Mica and back to Solid, and reported "Works"; `activity.log` has every step and `layout.toml` holds `background_opacity = 100`. That the text stayed whole and the preview matched is on the owner's word. Not in the logs, so the App box stays open: a restart with the value kept, and a Duplicate of that widget.
  - 22:01: the owner duplicated Disk Space; `disk-space#2` is in `layout.toml` with `background_opacity = 62`, as the original. Still open: that a widget comes back at its Fill Opacity after a restart was not asked of the owner at the restarts of 21:34 and 21:52.
  - Owner, 2026-12-24, shown this item's open checks: "assume all those OK." Closed on that word. The App box stays unticked because one check was not confirmed: a widget coming back at its Fill Opacity after a restart (the file's read is covered by a test).

## v0.0.4 — Done 2026-12-31

Milestone M3 — skin format, scripting, import/export and dock
([ROADMAP.md](ROADMAP.md#m3--skin-format-scripting-importexport-dock--46-weeks)).
Filed 2026-12-25 with the owner's answers: the ten exit criteria, both the
built-in and imported skins edited through a copy (question 19), and the skin
format built first. Branch for every item: `feat/m3-skins-and-dock`. The items
are in build order; CR-0003 and FEAT-0011 moved here from the backlog.

### FEAT-0100 · The hibiscus (Bunga Raya) as a Wireframe shape
- **State:** Completed · **Spec:** docs/specs/elements.md §4.22; docs/specs/widgets.md §5 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-30: "can you add another wireframe object? Hibiscus/Bunga Raya."
- [x] Spec: the shape in elements.md §4.22 and the widget's list
- [x] The shape: five waved petals, the column with its anthers and five stigmas, the cup, a stem and two leaves
- [x] In the widget's Shape setting, with its own speed and Real Colours
- [x] Test: the tests every shape has; golden images in the accent and in real colours
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the flower turning, in the accent and in Real Colours
- [x] Docs: spec · DESIGN · README · CHANGELOG · CHECKLIST
- **Notes:** The red one, the national flower's own colour, with a darker throat, a pink column and yellow anthers. Gate 2026-12-30 (843 tests; the picture tests once more after three older pictures the update had rewritten were put back). CPU on the desktop at 200 × 200, by processor cycles: 0.92 % in the accent, 0.95 % in Real Colours; 6 to 8 MB. Looked at on a sheet at five angles on dark and light; the owner tried it in the release on 2026-12-30: "Looks right".

### CR-0014 · Labels on a Solid panel over a light wallpaper
- **State:** Completed · **Spec:** docs/DESIGN.md §4.4, §5.1 · **Milestone:** M3
- **Source:** found in the M3 checks, 2026-12-30
- [x] The owner chooses: a stronger Solid panel to start with, or one that darkens over a light wallpaper as Acrylic does, or as it is (2026-12-30: "Darken the panel only over light wallpaper")
- [x] Test: label text on Solid keeps a contrast of 3:1 over white
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App (the owner, 2026-12-30: "All Ok"; seven widget types by Claude, not every one): `--data-dir ./tmp-data` — every widget on Solid over a light wallpaper
- [x] Docs: DESIGN · CHANGELOG · CHECKLIST
- **Notes:** Built 2026-12-30: the lightest tenth of the wallpaper behind the widget decides, and the panel is made just strong enough. Checked in the release over a plain light and a plain dark backdrop picture of our own, seven widget types: 0.80 strong over the light one, 0.55 as before over the dark one, and a widget with its own Background Opacity of 20 % kept it. Not every widget, and not over a real photo or a light Windows wallpaper, which was left to the owner. Before: The theme's `bg` is 55 % strong, and a Solid panel shows it so unless the widget has its own Background Opacity. Acrylic, Mica and Picture are held dark enough by `backdrop::dim`; Solid is not.

### BUG-0015 · An imported skin is missing from the Skins page
- **State:** Completed · **Spec:** docs/specs/hot-reload.md §4.1; docs/specs/packs.md · **Milestone:** M3
- **Source:** found in the M3 checks, 2026-12-30
- [x] A skin's folder that comes, goes or is replaced in one move is read again; one that is only written in still counts by what changed in it
- [x] Test: a folder moved into `skins/`, and another into its place, is each a reload; it failed before the fix
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — import a pack; its skin is on the Skins page at once
- [x] Docs: hot-reload.md · CHANGELOG · GOTCHAS
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: the Skins page itself, looked at right after an import. Import moves the finished folder into place, so Windows names the folder and nothing in it, and the watcher passed over a folder that was still there. Gate green 2026-12-30, 845 tests. In the release a folder moved into `skins/` was read again within a second (log); the Skins page itself was not looked at after the fix. The page showed the skin only after another file under `skins/` changed or a restart.

### BUG-0014 · A disk that does not answer freezes every widget while Settings is open
- **State:** Completed · **Spec:** docs/DESIGN.md §3; docs/specs/settings-app.md · **Milestone:** M3
- **Source:** found in the M3 checks, 2026-12-30
- [x] The UI thread never asks a drive: it uses the letters found last, which a thread `drives` finds anew. Only the first question waits, 250 ms at most; without an answer, every drive Windows knows of counts
- [x] Test: with a drive that does not answer, the letters are still there at once, and it is not asked twice
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — widgets, Settings and Disk Space as before
- [x] Docs: DESIGN §3 · threads-and-scheduling.md · CHANGELOG · GOTCHAS
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: Settings and Disk Space looked at after the fix; a disk that hangs can't be made here. `send_settings_state` makes every widget type's definition, and Disk Space's asks `metrics::volumes()`, which asks every drive, on the UI thread. While the scale was changed at 17:21:06 the widgets stood still for 16.6 s; Windows logged a reset of the USB disk E: at 17:21:22 (UASPStor 129, disk 153). The same change with a disk that answers takes 0.1 s. Gate green 2026-12-30, 845 tests. A disk that hangs cannot be made here, so that case rests on the test.

### BUG-0013 · The Earth and the planet cost more than a turning shape may
- **State:** Completed · **Spec:** docs/DESIGN.md §14; docs/specs/elements.md §4.22 · **Milestone:** M3
- **Source:** measured in the M3 checks, 2026-12-30
- [x] Both at 200 × 200 and 30 fps under 1.5 % of a 4-core PC, by processor cycles, in the accent and in Real Colours; the tiger too (1.51 %)
- [x] The pictures are nearer to the true lines than before, tested at three widths (was: stay as they are; the owner chose our own drawing, 2026-12-30: "don't compromise quality")
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App (the owner, 2026-12-30: "All Ok"): `--data-dir ./tmp-data` — both turning, with the dot
- [x] Docs: DESIGN §14 not needed · elements.md · ADR-056 · CHANGELOG · CHECKLIST
- **Notes:** Built 2026-12-30: our own line drawing (ADR-056). By cycles, 200 × 200 at 30 fps: Earth 0.82 % (Real Colours 0.77), planet 0.85 (0.87), tiger 0.84 (0.73), Federal Mosque 1.16, Istana Negara 0.89, globe 0.55, torus 0.65. Before: 1.70 to 1.73 %. The earlier figures, 0.36 to 0.65 % for the first seven shapes, were read from Windows' CPU time (BUG-0012) and are to be measured again. Timed in a release build, a frame of 200 × 200 (2026-12-30): Earth 1.56 to 1.65 ms, planet 1.67, skyline 1.32 to 1.51, tiger 1.27, torus 1.17 to 1.30, hibiscus 0.93 to 1.00, cube 0.15. Of the Earth's, 0.21 ms makes the outlines of the lines and the rest fills them; simpler joints would save 0.3 ms on the Earth but only 0.1 ms on the planet. What would help is a rasteriser of our own for thin lines, which changes the smoothing of every Wireframe picture a little: the owner decides.

### BUG-0012 · The CPU check counts in steps too coarse for short frames
- **State:** Completed · **Spec:** docs/DESIGN.md §14 · **Milestone:** M3
- **Source:** found in the M3 checks, 2026-12-30
- [x] `scripts/perf-smoke.ps1` counts with `QueryProcessCycleTime`, and how many cycles a second of work is from a loop of its own
- [x] Test (Forgejo CI run 84, 2026-12-30: "counts a load of short pieces for what it is"): a load of a known size reads within a tenth of a percent of a 4-core PC
- [x] The figures in the specs taken from CPU time measured again
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] Docs: DESIGN §14 · CHANGELOG
- **Notes:** Windows adds CPU time in steps of 15.6 ms, to whoever runs at that moment. A Code Scroller read 0.000 % that takes 0.27 %, the Earth 0.47 % that takes 1.72 %. Against a loop busy for 0.22 s in 5 s, cycles read 0.30 s and CPU time 0.52 s. The fixed six-widget layout is inside its budget by cycles too: 0.20 % of 0.5 %; the script itself reads 0.35 % ten seconds after the start. The test needs Pester 5, which is not on this machine: its steps were run by hand five times (within 0.01 %), and CI runs it.

### FEAT-0045 · Skins and widget definitions in TOML: the `zenith-skin` crate
- **State:** Completed · **Spec:** docs/DESIGN.md §6.1–§6.4, §12; docs/specs/skin-format.md · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- [x] Spec first: `docs/specs/skin-format.md` from the template — `skin.toml`, a widget file, every element and binding as it is built today, what is an error and what is a warning; an ADR for the crate and the format
- [x] New crate `zenith-skin` (no Windows dependencies): the schema, a loader that returns typed errors naming the file and the line, and warnings for unknown fields
- [x] The seven built-in widgets and the clock faces written as TOML under `skins/zenith-nova/`, embedded in the exe and extracted to `ZenithDeskletData/skins/` on first run; the host builds its definitions from them and the compiled-in ones go
- [x] The `skin` log category: validation warnings and errors
- [x] `--self-test` loads and validates the built-in skin from its files
- [x] Test: each built-in widget's TOML resolves to the definition it replaces (the golden images of M1 and M2 unchanged); a malformed file's error names file and line; an unknown field warns; extraction lands under `skins/` and nowhere else
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — a fresh folder gets `skins/zenith-nova/`; every widget looks as before; break a file by hand and read the message
- [x] Docs: spec · DESIGN §6, §15 · DECISIONS · README · CHANGELOG · CHECKLIST
- **Notes:** Exit criterion 1. Everything later in M3 loads through this.
  - Spec and ADR-033 written 2026-12-25, before any code. My choices in them, for the owner to change: elements written flat with `in` (not nested tables); colours only as theme tokens, a hex colour refused; `when` as a table of settings with no expressions; `repeat` by `count` or by `each` over a text value; `[[size]]` and `[[resize]]` for a size that follows a setting or the content; the built-in widgets drawn from the copy inside the exe, with the folder under `skins/` a read-only reference that is put back when it differs; any other folder under `skins/` loaded as a skin whose widgets join the gallery; sensitive providers in such a skin unavailable until FEAT-0047. The spec's two open questions are proposals, not answers.
  - Crate and files, 2026-12-25: `zenith-skin` (loader, resolver, limits) and the eight files of `skins/zenith-nova/`, embedded with `include_str!`. 16 tests: the loader's errors and warnings by line, the limits, and each built-in file resolving to exactly the Rust definition it replaces (`Element` equality, sizes, sources, actions, switches, faces) — the clock for 3 faces × 16 switch combinations, Disk Space for five drive sets. Writing the files showed three things the first spec lacked, now in it: several roots chosen by `when` (the clock's faces differ at the root), a dial's on/off fields following a switch, and `default` words for an `each` before its provider answers. The third box (the host built from the files, the Rust definitions gone, extraction on first run) is not done: the host still draws from Rust, so nothing on screen has changed and the App box has nothing to check yet.
  - Gate, 2026-12-25, for this step: fmt, clippy `-D warnings`, 434 tests passed and none failed, deny and the self-test clean. The Gate box stays open until the item's last code is in.
  - The host on the files, 2026-12-25: `zenith_render::Definition` is plain data made by `Widget::definition`; the Rust definitions (`built_in`, `clock_with`, `disk_space` and the rest) are deleted; `apps/zenith/src/skins.rs` is the one place the host, the gallery and the self-test get a definition; the built-in skin is written to `skins/zenith-nova/` at start and put back when a file differs (a test asserts where the files land and that a file of the user's own is left alone). The tests that compared the files with the Rust definitions went with the Rust definitions; what they proved is now proved by the golden images, drawn from the files, none of which changed, and by the tests of the built-in widgets moved to `crates/zenith-skin/tests/built_in.rs`. Not done, and not in a box above though the spec describes it: reading other folders under `skins/`, the missing-widget panel and holding back sensitive providers — the spec's "What is implemented" says so.
  - Gate, 2026-12-25, with the host on the files: fmt, clippy `-D warnings`, 432 tests passed and none failed, deny and the self-test clean (its `skin.log` reads "Zenith Nova read: 7 widgets"); no golden image changed. Clippy on Linux for `zenith-skin` has not run: nothing on this branch is pushed. The App box is open: nothing has been seen in the running app.
  - App, 2026-12-25, release build on `tmp-data`: the folder got `skins/zenith-nova/` with its eight files at the first start (`skin.log`: "wrote 8 files", "Zenith Nova read: 7 widgets", no error); with `clock.widget.toml` edited by hand and `skin.toml` deleted, the next start wrote 2 files and both were as shipped again. The owner looked at the desktop and said the widgets all look right. The App box stays open for its third part: "break a file by hand and read the message" cannot be seen yet, because the built-in widgets are drawn from the copy in the exe and no other skin folder is read. Not checked by me: the widgets on screen, the faces, the switches, the gallery.
  - Other skin folders, 2026-12-25: `zenith_skin::load_folder` (a regular file only, size-checked before it is read, 64 widget files a skin), read by the host on a `skins` thread (32 folders); what first needs another skin waits for that thread, a desktop of built-in widgets never does. An instance whose type did not load is no longer left off the desktop: it shows a "Missing Widget" panel in its place with the type and the reason. A sensitive provider in such a skin loads with a warning and is never asked for. Not built, and said in the spec: the error beside the skin's name in the gallery (there are no skin names there until CR-0003), and another skin's title for an unnamed instance in Settings. Gate: fmt, clippy `-D warnings`, 438 tests passed and none failed, deny and the self-test clean.
  - App, 2026-12-25, release build on `tmp-data/skin-check` (an `example` skin with a good widget, one with a hex colour, one asking for `location`, a `scripts` folder, and a layout that also names `gone/gauge`): `skin.log` read "Example (skins/example) read: 2 widgets", the error `skins/example/widgets/broken.widget.toml:8: color must be one of: ...`, the warnings for `wobble` (line 5), for `scripts` and for `location`, and "shows that it is missing" for `broken#1` and `gauge#1` with each reason; nothing in `error.log` but those lines. Read from the logs only: the panels and the Hello widget have not been seen on screen by me.
  - The panel's padding, 2026-12-25: the owner saw the example skin's Hello and Where widgets drawn against the panel's edge (each file's root was a lone text) and chose a default. A root that does not write `padding` now has 8 DIPs (12 at first; the owner found it too wide on the small Hello widget the same day), a lone element as the root is drawn inside it, and `padding = 0` gives the edge back; the seven built-in files write their own, so their golden images do not move. In the spec (§4.4) with a test.
  - Closed 2026-12-25. Gate with everything in: fmt, clippy `-D warnings`, 439 tests passed and none failed, deny and the self-test clean; no golden image changed. App box, on the release build: the folder, the put-back and the `skin` log lines were read by me; what is on screen — the built-in widgets as before, then on `tmp-data/skin-check` the Hello and Where widgets with their padding and the two Missing Widget panels with their reasons (the broken file's message by file and line) — was looked at by the owner, who said they look right; I did not see the screen. Not checked: the gallery listing and adding the example skin's widgets, other scales than 100 %, clippy on Linux for `zenith-skin` (nothing on the branch is pushed). Left for later items, as the spec's "What is implemented" says: errors beside a skin's name in the gallery (CR-0003), re-reading a mended file without a restart (FEAT-0046), a padding set in Settings (FEAT-0055).

### FEAT-0046 · Hot reload of skins and `config.toml`
- **State:** Completed · **Spec:** docs/specs/hot-reload.md; docs/DESIGN.md §6, §8; docs/specs/skin-format.md · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0045
- [x] A change notification on the current skin's folder and on `config.toml` (the Windows notification through `zenith-platform-win`, not a poll), debounced, read on a worker thread
- [x] A good edit replaces the definitions and redraws the widgets it touches; a broken one keeps the last good version drawn, badges the widget and logs under `skin`
- [x] Zenith's own saves do not trigger a reload of what it just wrote
- [x] Test: a debounced burst reloads once; a broken file keeps the last good definition; a self-written save is ignored
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App (by script on the release, 2026-12-30; the `!` mark and the notification seen by the owner, 2026-12-25): `--data-dir ./tmp-data` — edit a widget file and `config.toml` in a text editor and watch the desktop follow within a second; break one and mend it; idle CPU still ~0 %
- [x] Docs: spec · DESIGN · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** Exit criterion 2. Checked again on the release, 2026-12-30: three edits of a widget's size were on the desktop after 219, 228 and 234 ms, measured at its window; a missing quote named `skins/probe/widgets/uptime.widget.toml:2` and the widget stayed; mended, it was drawn from its file; an unknown field warned; `config.toml` was taken 206 ms after the save, and a broken one named its line and changed nothing. The six-widget layout, with the watcher running, idles at 0.21 % of a 4-core PC.
  - Spec written 2026-12-25, before any code: `docs/specs/hot-reload.md`. My choices in it, for the owner to change: the whole `skins/` tree is watched (there is no current skin until CR-0003); `layout.toml` is not hot-reloaded; a 200 ms quiet wait makes one reload of a burst; a type that stops loading keeps its last good definition with a `!` mark and a tray notification, in memory only; Zenith's own save of `config.toml` is told apart by a hash of the bytes it wrote, not by a clock; no fallback to polling if the notification cannot be set up.
  - Skins, 2026-12-25 (the first of two steps; `config.toml` is the second, so the boxes above stay open): the watcher in `zenith-platform-win` (`watch.rs`, overlapped `ReadDirectoryChangesW`, no poll), the `watch` thread with the 200 ms quiet wait, the registry that keeps and marks a type's last good definition, the host redrawing and resubscribing only what changed. Gate: fmt, clippy `-D warnings`, 445 tests passed and none failed, deny and the self-test clean. App, release build on `tmp-data/skin-check`, read from `skin.log` with the files edited by a script: an edit to `hello.widget.toml` redrew `hello#1` (the reload's lines are within 1 ms of each other, about 200 ms after the save); mending `broken.widget.toml` turned its Missing Widget panel into the widget; breaking `hello.widget.toml` logged `skins/example/widgets/hello.widget.toml:4: size must be two numbers: [w, h]` and kept the widget; mending it with another size redrew it and `layout.toml` was saved; an edit to `skins/zenith-nova/skin.toml` logged "1 files put back" and the file was as shipped again. Idle afterwards: the host had used 0.125 s of CPU in its first 25 s, edits included. Not seen by me: the screen (the `!` mark, the redraws), the tray notification for the broken file.
  - `config.toml`, 2026-12-25 (the second step): the watcher also watches the data folder, where only `config.toml` counts; the save thread records a hash of the file after each of its own writes and the watcher skips a file that matches it; the host applies each setting that differs through the setters Settings uses, without saving. `[snap]` from a hand edit is read at the next start, and Start with Windows writes its value again, both said in the spec. Gate: fmt, clippy `-D warnings`, 446 tests passed and none failed, deny and the self-test clean. App, release build on `tmp-data/skin-check`, `config.toml` written by a script, read from `config.log` and `error.log`: a new file with a red accent and 70 % opacity logged "2 setting(s) taken from it"; adding a log level, 1; a broken file logged `config.toml, line 1: unclosed table` and "the settings stay as they are"; mended with a blue accent and no log level, 3; the same text saved again, nothing; the file was as the script left it, so nothing was written back. Not exercised in the app: a Settings change not coming back as a reload (a unit test covers the watcher's side); fonts, startup, recovery and the backdrop from a hand edit; idle CPU measured over a minute. Not seen by me: the colours changing on screen, the notification for the broken file. No new GOTCHAS entry: nothing went wrong that the file should warn of.
  - Seen by the owner, 2026-12-25, on `tmp-data/skin-check` with `hello.widget.toml` broken while the app ran: the `!` mark on Hello and the tray notification naming the file — "Yes, both".
  - FEAT-0045 on the forges, 2026-12-25: `7ea446f` green on Forgejo (run 58, 5m36s) and on GitHub (run 51734961476, started by hand).

### CR-0003 · The look lives in skins: one is current, edits save to it, and skins are made, duplicated and deleted
- **State:** Completed · **Spec:** docs/specs/skins-hold-the-look.md; docs/DESIGN.md §6 (skins), §8.2–§8.3 (what `config.toml` and `layout.toml` hold), §9 (a Skins page; the Appearance page edits the current skin), §10 (built-in skin updates); docs/specs/settings-app.md · **Milestone:** M3
- **Source:** the owner, 2026-12-23: widgets and appearance (backdrop, colours, fonts and so on) belong under skins; the default skin is what is built now; a new skin is made from scratch or by duplicating one; one skin is current and changes save to it automatically; any skin can be deleted except the one that comes with the app. Filed for M3 on the owner's word the same day
- **Depends on:** FEAT-0045, FEAT-0033, FEAT-0034, FEAT-0038, FEAT-0039, FEAT-0042
- [x] Spec first: which settings are the skin's (the look: accent, secondary and text colours, fonts, backdrop, default background and opacity, glow, widget definitions, each widget's own style) and which stay the app's (Start with Windows, recovery, logging, privacy switches, snapping, the Settings window's own theme); DESIGN §6, §8 and §9 changed to say so; an ADR for the storage change
- [x] One skin is current, named in `config.toml`; a change to the look made in Settings is saved to that skin's files, through the save thread, newest only
- [x] A skin holds the layout too — which widgets are placed, where, and each one's settings — so making a skin current rearranges the desktop; switching offers **Keep My Layout**, which takes the new skin's look and leaves the widgets where they are (owner, 2026-12-23)
- [x] A Skins page: the skins listed with the current one marked; New (from scratch), Duplicate, Rename, Make Current, Delete (asked first; never offered for the built-in skin)
- [x] The built-in skin is read-only: the first change to the look while it is current makes "Zenith Nova (Custom)" and switches to it, so an update can replace Zenith Nova and "back to default" is always there; an imported skin is read-only the same way and edited through a copy (ROADMAP question 19, answered by the owner 2026-12-25: both through a copy)
- [x] The first run of this version moves today's `[appearance]` and `[fonts]` and each widget's own style into a first custom skin, once, with the old files kept in `session/last-good/`
- [x] Export of an edited skin drops or asks about what is personal: the backdrop picture, a log file's path, dock items (DESIGN §6.6)
- [x] Test: the split of settings between skin and app; the move from today's files, run twice; a change saved to the current skin and to no other; Delete refused for the built-in skin; a skin folder that fails to read falls back to the built-in one with a message
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — duplicate Zenith Nova, change its accent, font and backdrop, switch back and forth and see each look whole; restart and see the current skin kept; delete the copy; see Delete missing for Zenith Nova
- [x] Docs: DESIGN §6, §8, §9, §10 · specs · PROPOSAL · README · CHANGELOG · CHECKLIST · DECISIONS
- **Notes:** Today the look is spread over `config.toml` (`[appearance]`, `[fonts]`) and `layout.toml` (each widget's own colours, fonts, face, outline), and the widget definitions are compiled in; M3 already makes skins folders under `skins/`, so this changes where M2's settings are kept, not what they do. The owner answered ROADMAP question 18 on 2026-12-23: a skin holds the layout too. Question 19 is still the owner's to decide before the spec is written: whether an imported skin, and the built-in one, is read-only and edited through a copy. My view, given to the owner on 2026-12-23: a skin holds the look and not the app's behaviour; the built-in skin is edited through a copy; a skin holds the layout too, with a "Keep My Layout" choice when switching.
  - 2026-12-25: moved from the backlog under v0.0.4 when M3 started; question 19 answered (both through a copy). Exit criterion 5.
  - 2026-12-25, started: the spec is written (docs/specs/skins-hold-the-look.md), nothing built. The owner's answers the same day: a copy of a skin keeps using the seven built-in widget types and does not copy their files; New Skin starts with Zenith Nova's look and no widgets; the export box stays in this item, so the item stays open until FEAT-0048's export exists. The spec's own choices, for the owner to overrule: a drag while a read-only skin is current also makes the "(Custom)" copy, since the layout is the skin's; the first-run copy of the old files goes to `session/before-skins/` and not `session/last-good/`, which the next run overwrites; `look.toml` and the skin's `layout.toml` are not hot-reloaded. DESIGN §6, §8 and §9 and the ADR (ADR-035) are changed with the first step that is built, not before.
  - Step 1 (storage), 2026-12-25, of three; no box above is ticked for it, since each also needs the Skins page: `[skin] current`, the split of the look from the app's settings in `zenith-core`, `zenith_skin::store` with the first-run move, the host reading and its save thread writing the current skin's `look.toml` and `layout.toml`, the "(Custom)" copy at the first change. The spec was corrected in one place: a copy never reuses a "(Custom)" skin that is there, it is numbered instead. Gate: fmt, clippy `-D warnings`, 450 tests passed and none failed; deny and the self-test passed on the build before the two fixes below, and no dependency changed. Two of my own tests failed on their own data first (a font id that is not bundled; the word `theme` as a value) and were corrected; a third failure was real — see GOTCHAS, the folder's own change notice. App, release build: a fresh folder started with Zenith Nova current, no skin made and no `config.toml` written; a copy of `tmp-data`'s `config.toml` and `layout.toml` (`tmp-data/skins-move`) was moved into `skins/zenith-nova-custom`, its `layout.toml` byte for byte the old one, its `look.toml` holding the accent, text colours, background and backdrop, `config.toml` left with the theme, the Settings font, startup and logging, and the old files in `session/before-skins/`; one screenshot (taken with the owner's leave, to find a stray window that turned out to be another program's) showed the six widgets drawn with those colours and the backdrop. Not checked: a change made in the running app landing in the skin's files, and the copy and its notification at the first change on Zenith Nova — both need a click or a drag, which is the owner's; ADR-035 written, DESIGN §8.2 and §8.3 changed.
  - The same day, on the final build and a fresh folder (`tmp-data/skins-fresh`), the owner dragged a widget and changed the accent, and said the notification about a skin of their own showed ("Yes, it did"). Read by me afterwards: `skins/zenith-nova-custom` made with `skin.toml`, a `layout.toml` of six instances and a `look.toml` with the new accent; `config.toml` holding only `[skin] current`; `skin.log` with one line for the copy and one re-read of the new folder, none for the saves after it; no error logged.
  - Step 2 (the Skins page and switching), 2026-12-25: the list of skins and the five asks in the pipe, the folder work in `zenith_skin::store`, the host doing each ask on its save thread and switching on the UI thread, the page itself, and Appearance naming the current skin. Gate on the final code: fmt, clippy `-D warnings`, 452 tests passed and none failed, deny and the self-test clean. App, release build on `tmp-data/skins-fresh`: the owner tried the eight things I listed — the list, Duplicate, Make Current with Use Its Layout and with Keep My Layout, a change of accent and a drag saved to the copy and the first skin coming back whole, New Skin, Rename, Delete, and the line on Appearance — and said "All works"; I saw none of it on screen. Read by me: after a restart `skin.log` says the current skin is the one that was current. The owner then asked for three changes to the table, made the same day and looked at by them ("Looks right"): Make Current to the right of Delete, no "(Current)" after the name, and a last column saying Current on the loaded skin.
  - Boxes left open after step 2, and why. The read-only box: built and tried for Zenith Nova; an imported skin cannot exist until FEAT-0048. The export box: FEAT-0048, on the owner's word. The App box: a change of font and of backdrop carried across a switch was not asked of the owner, only the accent and a drag; and Delete for Zenith Nova is shown disabled, not missing, as the layout standard has it. The Gate box: ticked only when the item closes. The Docs box: PROPOSAL, CHECKLIST and DESIGN §6 and §10 are not yet changed. Also not done: the self-test reading the current skin's files. The first-run box is ticked with the old files kept in `session/before-skins/`, not `session/last-good/` as the box says (the spec's choice, noted above). The Test box: every part has its test but one — "a change saved to the current skin and to no other" has no test of its own yet, only the app check.
  - Later the same day: that test is written (`a_change_is_saved_to_the_current_skin_and_to_no_other`, in the host), so the Test box is ticked; `--self-test` reads the current skin's `look.toml` and `layout.toml`, run on a plain folder and on `tmp-data/skins-move`, whose current skin is the user's, both passing; DESIGN §3, §6 and §10, PROPOSAL and the checklist are changed, so the Docs box is ticked for what is built (export's own docs come with FEAT-0048). Gate: fmt, clippy `-D warnings`, 453 tests passed and none failed, deny and the self-test clean; the Gate box waits for the item to close. Still open: the read-only box and the export box (FEAT-0048), and in the App box a font and a backdrop carried across a switch.
  - The same day the owner changed a widget font and the backdrop on one skin, switched to another with Use Its Layout and back, and said both were kept ("Yes, both kept"); I did not see the screen. The App box is ticked on the owner's word for all of it, with one difference from its wording: Delete for Zenith Nova is shown disabled, not missing. The item stays In-Progress for the export box and the imported-skin half of the read-only box (FEAT-0048), and the Gate box with them.
  - 2026-12-26, closed with FEAT-0048: an imported skin is read-only and edited through a copy, and export leaves out the backdrop picture and paths outside the data folder unless ticked (dock items and tailed log files join `USER_PATHS` in `pack.rs` when they exist). Both by test; neither seen in the app (FEAT-0048's Notes). Gate green the same day.

### FEAT-0047 · Rhai sandbox, scripted providers and the permission manifest
- **State:** Completed · **Spec:** docs/DESIGN.md §6.5; .claude/rules/security.md; docs/specs/skin-format.md; docs/specs/scripts-and-permissions.md · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0045
- [x] Spec and ADR first: the `rhai` dependency, the limits' numbers, the host functions a script may call, `[permissions]` in `skin.toml`
- [x] A scripted provider: a script sampled by the scheduler on a worker thread, publishing `Value`s to the bus like any provider
- [x] Operation, call-depth, memory and time limits; hitting one stops that script, badges its widget and logs under `skin`
- [x] No file access but the skin's own `assets/`, read-only; network only through `http_get`, HTTPS, only to hosts in `[permissions].network`
- [x] Sensitive providers must be declared and are approved by the user one by one; the approvals are stored per skin
- [x] Test: each limit stops a script written to hit it; a path outside `assets/` and a host not listed are refused; an undeclared and an unapproved sensitive provider give `Unavailable`
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — a sample skin with a scripted provider feeding a widget; a runaway script badged while the others keep updating; the approval prompt
- [x] Docs: spec · DESIGN §6.5 · DECISIONS · README · CHANGELOG · CHECKLIST
- **Notes:** Exit criterion 3. `cargo deny` must pass with the new dependency.
  - 2026-12-25, started: the spec (docs/specs/scripts-and-permissions.md) and ADR-036 (Proposed) are written, nothing built. The owner's answers the same day: `http_get`'s rules are built now and its fetch in M4 with the HTTP client; approval is given on the Skins page, with a tray notification when a skin on the desktop is waiting; every skin but Zenith Nova needs approval, one written by hand included. The spec's own choices, for the owner to overrule: a scripted provider is named in `skin.toml` as `[[provider]]` and asked for as `<skin id>/<id>`; it publishes only under `<skin id>.<id>.`; running a skin's scripts is itself an ask; approvals live in `approvals.toml` with a hash of what was asked; the limits' numbers (§4.3). The Opus advisor named in the workflow was not available in this session, so the plan was not put to it.
  - 2026-12-26, built. Changed from the note above: approvals carry no hash, since a skin has only what is both asked for now and approved; a script is the body of one sample with a `state` map the host keeps, because a Rhai function cannot see the script's variables. The owner's fourth answer (2026-12-25): no total memory cap inside one sample; Rhai's per-value limits are kept, lowered to 50,000 operations and 16 KiB strings, and `state` is capped at 256 KiB between samples. So the "memory" of the limits box is a bound and not a cap, said in the spec (§4.3) and ADR-036.
  - "Badges its widget": a stopped script's values show as unavailable, as for any provider that failed, with the reason in `skin.log`. No other mark is drawn on the widget.
  - `http_get`: the refusals are built and tested (not HTTPS, a host not listed or not approved); the fetch itself is M4's, by the owner's answer.
  - Gate (2026-12-26): fmt, clippy, tests, deny with `rhai`'s crates and the self-test all exit 0.
  - App (2026-12-26), on the owner's word ("All work"), with a sample skin "Script Demo" in `tmp-data\skins-fresh`: Needs Approval and the Permissions button on the Skins page; both widgets unavailable and a tray notification before approval; the uptime widget counting after it; the runaway one staying unavailable while the others updated; approval taken back. I saw none of it on screen; `skin.log` shows the uptime script's first sample with the line it read from `assets/`, and the runaway script stopped at "did more than 50000 operations in one sample" and retried at 5 s and 30 s. The shield glyph of the Permissions button was not confirmed by name: the owner's "All work" covers the button, not what the glyph looks like.
  - Still the owner's to answer (spec §10): one tick for a skin's scripts or one for each script; retry with backoff or stay stopped.

### FEAT-0048 · `.zdpack` export and import with the review dialog
- **State:** Completed · **Spec:** docs/DESIGN.md §6.5, §6.6; .claude/rules/security.md; docs/specs/packs.md · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0045, CR-0003
- [x] Spec and ADR first: the pack format (`manifest.format = 1`), the size limits, the zip dependency
- [x] Export: Skin Only, Skin + My Layout, All Settings (with the backdrop picture in `wallpapers/`, FEAT-0038); paths outside the data folder left out unless Include is ticked; no font copied from Windows
- [x] Import: size limits before extraction; every entry path normalised; `..`, absolute paths, drive letters and device names rejected; hashing and extraction on a worker thread, cancellable
- [x] The review dialog: the manifest, the permissions and the file list shown before anything is extracted; Merge or Replace
- [x] Positions map onto a different monitor layout (monitor index plus percentage)
- [x] Test: zip-slip, a device name and an oversize entry rejected, with where files land asserted; export then import on a different monitor layout; a cancelled import leaves nothing behind; user paths dropped
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — export each kind, import each into a fresh folder, read the dialog, cancel one half-way
- [x] Docs: spec · DESIGN §6.6 · DECISIONS · README · CHANGELOG · CHECKLIST
- **Notes:** Exit criterion 4.
  - 2026-12-26, started: the spec (docs/specs/packs.md) and ADR-037 (Proposed) are written, nothing built. The owner's answers the same day: an export is written to `exports/` and shown in Explorer; a skin with an id the user has is replaced or kept beside it, chosen each time; for an All Settings pack Merge adds its skins and pictures and Replace also restores `config.toml`; what a skin asks for is shown in the review dialog and approved later under Skins, Permissions. The spec's own choices, for the owner to overrule: no hash in the manifest and no `sha2` (the box says "hashing"; ADR-037 says why not); the limits' numbers and the list of extensions a pack may carry (§4.3); extraction to `session/import/` first; the page is Import / Export, not the Skins page. The Opus advisor named in the workflow was not available in this session, so the plan was not put to it.
  - 2026-12-26, built. **The App box is open: nobody saw it.** The build ran on `tmp-data\skins-fresh` with a list of things to try, and the owner answered "assume all work" and closed the item on that. What stands in for it is tests, which the App box does not accept as proof.
  - Changed from the box's wording: no hashing (ADR-037); the work is done by the host's save thread, not a worker of its own, so no save runs while a pack is moved in, and the review is read by the settings process because a pipe message holds 64 KiB (spec §6, §9). Cancel is a flag the save thread looks at between files and blocks.
  - Gate (2026-12-26): fmt, clippy, tests, deny and the self-test all exit 0, with `--locked`.
  - Not tested: an entry larger than the pack declares (the counter is there; no test builds such a zip). Left for FEAT-0049's fuzzing.
  - Found on the way and fixed here, with a test: Duplicate did not copy a skin's scripts or assets. Found and left: one backdrop picture file at a time in `wallpapers/`, shared by every skin.
  - Still the owner's (spec §10): whether Replace is offered for a skin of the user's own, as built; whether Zenith Nova itself can be exported, as built it cannot.

### FEAT-0049 · Fuzzing the importer and the TOML loader
- **State:** Completed · **Spec:** docs/DESIGN.md §16; .claude/rules/testing.md · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0045, FEAT-0048
- [x] Fuzz targets for the skin loader and the pack importer, with a seed corpus from the built-in skin and a sample pack; how they are run (nightly toolchain or a property test on stable) decided in an ADR
- [ ] Each crash found becomes a test before its fix
- [x] Test: the targets run for a fixed time without a crash, and the corpus runs in the ordinary test suite
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] Docs: DESIGN §16 · DECISIONS · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** Part of exit criterion 10. No App box: nothing to see on screen.
  - 2026-12-26, built. The owner chose a seeded mutator on stable with no new package (ADR-038), and added the script sandbox as a third target, which DESIGN §16 lists and this item did not.
  - **The "each crash found" box is open because no crash was found**; the place for one is there (`what_was_found_stays_fixed`, `tests/corpus/found/`).
  - Timed run, 300 s a target, debug build: 351,103 changed skin and settings files (136,615 taken as good), 23,755 packs (3,994 imported), 168,585 scripts (92,199 samples that gave values), no failure. The short run in the ordinary tests is 4,000 files, 300 packs and 1,500 scripts on a fixed seed.
  - What a clean run does and does not say: the fuzzing is not coverage-guided, so it covers what a changed corpus reaches. The first version of the mutator had 96 % of its inputs refused by the TOML parser or the zip reader; its clean five minutes were thrown away and the mutator rewritten (GOTCHAS, Testing). No bug was planted to prove it can find one.
  - Gate (2026-12-26): fmt, clippy, tests (487 passed), deny and the self-test all exit 0, with `--locked`.

### FEAT-0050 · Elements: `table`, `console`, `chart` and `anim`
- **State:** Completed · **Spec:** docs/specs/elements.md §4.13–§4.17; docs/DESIGN.md §4, §13 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0045
- [x] Spec first: the four elements added to `docs/specs/elements.md`
- [x] `table` and `console` (rows of text, long text cut with an ellipsis, a bounded line buffer); `chart`; `anim` (frames on the frame clock, off with the animation switches)
- [x] Colours from theme tokens and text from font roles; static parts in the static layer
- [x] Test: golden images of each at 1.0, 1.5 and 2.0; a value change does not rebuild the static layer; the frame clock stops when no `anim` runs
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — each element in a debug widget over every background, with animations on and off; idle CPU ~0 %
- [x] Docs: spec · DESIGN · CHANGELOG · CHECKLIST
- **Notes:** Exit criterion 6. The scrollers and the dock are built from these. The owner's four answers (2026-12-26): rows are a new `Value::Table`, which a script can publish as an array of maps; a chart's slices are listed in the skin, each with its key and colour token; an `anim` plays once on a change (or on appearing) and stops, never loops; no wheel scrolling here — a console shows the newest lines that fit and a table the first rows, and scrolling arrives with FEAT-0052. Gate with `--locked` (2026-12-26): fmt, clippy, 502 tests, deny and the self-test all passed. The bounded line buffer is the value's own limit (1,000 rows; 256 from a script) and the kept shaped lines, one per line shown. No built-in widget uses the four yet, so they are seen only in the debug widget (`ZENITH_DEBUG_ELEMENTS=1`, a debug build). The golden images were looked at once at 2.0; the console's has no right-to-left text, because the tests' bundled-only fonts have no Arabic. App (2026-12-26, a debug build on `tmp-data/elements`): the owner looked at the debug widget and answered "All look right" to what was asked — the table and the console gaining a line a second in their level colours, the three charts moving, the four effects playing once a second, CPU between seconds, and animations off. Not checked by anyone: the other backgrounds (the run was on the solid panel only), other scales and a second monitor; the box stays open for those. Closed by the owner as it stands (2026-12-26).

### FEAT-0051 · Zenith Nova, the built-in skin's v1 artwork
- **State:** Completed · **Spec:** docs/DESIGN.md §13; docs/specs/elements.md §4.18–§4.20 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0045, FEAT-0050
- [x] The skin's final look for every built-in widget, in its TOML (the dock's and the scrollers' look comes with their own items; the skin has no asset files)
- [x] Readable on every background over a light and a dark wallpaper, including Transparent over a light one (found 2026-12-24)
- [x] Test: golden images retaken for what changed, looked at one by one
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — ui.md's screen checklist for every widget
- [x] Docs: DESIGN §13 · README screenshots (2026-12-27; the three over wallpapers are still those of 2026-12-24) · CHANGELOG · CHECKLIST
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: ui.md's whole screen checklist for every widget. Checked by Claude in the release, 2026-12-30: drawn off the screen, every widget but the Dock on Solid, Transparent, Acrylic, Mica and Picture over a light and a dark made-up wallpaper. All read well but Solid over the light one, whose grey labels nearly vanish (CR-0014). The look is the owner's to accept. The owner's four answers (2026-12-26): refine what is there, keeping each widget's layout; add all three of DESIGN §13.3's missing motifs (corner brackets, the scanline on update, the boot animation); a dark halo on the Transparent background; the dock's and the scrollers' look with FEAT-0052, FEAT-0011 and FEAT-0053, each with its own golden images. Built: the `brackets` element, around every widget; a widget playing in for 450 ms when its window first draws (numbers count up, meters fill, brackets draw in), asked for by the host for every skin and off with animations; a halo under everything when the background is Transparent; a scanline in Battery, Volume and Calendar only, because a widget whose value changes every second would keep the frame clock running most of the time (my decision, written into DESIGN §13.3 — the owner may want it elsewhere). No spacing, size or alignment was changed: on a sheet of all seven nothing looked off. The 78 widget golden images were retaken and differ from the old ones by the bracket pixels alone (144 at scale 1); eight of them were looked at, at 1.5, not all 99, so that box is open. `the_battery_warns_as_it_runs_low` read the ring as the root's first child; it now finds the ring inside the frame, with the same assertions. Gate with `--locked` (2026-12-26): fmt, clippy, 507 tests, deny and the self-test passed. Seen and not diagnosed: the debug build left running for FEAT-0050's check was ended by the supervisor as hung at 16:06, while builds had the machine saturated (the restarted host took 5.5 s to its first widget and the cpu provider was marked too slow); the report is `tmp-data/elements/crash/2026-12-26-160642.txt`. README's screenshots are not retaken. **Owner's look (2026-12-26):** after running the release build on a scratch folder the owner said "all OK"; which backgrounds, wallpapers and scales they tried is not known, so the readable-on-every-background and App boxes stay open. **Asked for then, and built:** a Corner Brackets switch and a Halo on Transparent switch on every widget, both on by default (elements.md §4.18, §4.20); an Animations card in Settings → Appearance with a switch each for Meter Movement, Widget Play-In and Scanline and Effects under Animation Effects (owner: "A switch for each"; elements.md §4.21). Three older tests that listed a widget's switches were changed to expect the two new ones after the widget's own. The spinning outline shapes the owner also asked for are FEAT-0056. The owner then tried the switches and the Animations card in the release build on a scratch folder and said "All work" (2026-12-26). All 78 widget golden images were looked at on 2026-12-26 (26 states at 1.0, 1.5 and 2.0): nothing clipped, brackets clear of the content; the 21 element images the retake had only re-encoded, with identical pixels, were put back. The README's `widgets.png` was remade from them; its four Settings screenshots were not retaken, so the Docs box stays open.

### FEAT-0052 · Log Scroller
- **State:** Completed · **Spec:** docs/specs/log-scroller.md; docs/DESIGN.md §7.3, §14; .claude/rules/threads-and-scheduling.md · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0050
- [x] Sources: `eventlog` (a subscription, not a poll), `zenith` and `file`/`folder` tails opened read-only and fully shared; merged into one timeline
- [x] Filters, parsing and highlight rules, compiled once and cached
- [x] Lines batched and rate-limited into the UI thread over a bounded channel
- [x] `eventlog` and file tails are sensitive: declared and approved; sources chosen by the user in Settings, never by a skin
- [x] Test: a merged timeline in time order; a filter and a highlight rule; a tailed file can still be written, renamed and deleted by its owner; a burst of lines redraws at the limited rate
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App (the sources on the owner's word, 2026-12-26; the rest by Claude, 2026-12-31): `--data-dir ./tmp-data` — each source on the desktop, a busy log, a rotated file; CPU inside DESIGN §14 and ~0 % when nothing arrives
- [x] Docs: DESIGN §7.3 · README · CHANGELOG · CHECKLIST · GOTCHAS
- [x] `wsl`, `ssh` and `command` sources (owner, 2026-12-26): started without a shell, hidden, ended with Zenith, started again with backoff; SSH in batch mode with the user's own keys
- [x] The wheel, pause under the pointer, jump to latest, click to copy
- [x] Only the level's word coloured, with HyperStack's colours and spellings (owner, 2026-12-26)
- [x] Test: a source not approved is never opened; a pack never brings a `wsl`, `ssh` or `command` source; a host or path can't become an option or a second command
- **Notes:** Part of exit criterion 8. Measured again by processor cycles in the release, 2026-12-31, one 420 × 220 instance, of a 4-core PC: a quiet file 0.015 %, a file written 480 lines a second 0.15 to 0.16 %, a program printing without end 0.49 % (the budget is 0.5 %). The busy file was renamed while it was followed and a new one put in its place: no line was lost and the new one's lines came. No child was left when Zenith was ended. **The owner's answers (2026-12-26):** the core plus the mouse; picking a source approves it; text and patterns; its own dialog; WSL, SSH "etc" too, read as any command. Built 2026-12-26. Gate with `--locked` on the final code: fmt, clippy, 553 tests, deny and the self-test passed. The six golden images are new; three were looked at (normal at 1.0 and 2.0, unavailable at 1.5). CPU, release build, one widget, 10 s a case: a quiet file and the System channel 0 to 16 ms; a file held open and written 180 lines a second 47 ms; a program printing without end 203 ms (0.5 % on 4 cores) after the feed was held to 500 lines a tenth of a second — before that it took half a core; `tail` in WSL 0 ms, and no child was left after Zenith was ended. **Owner's look (2026-12-26):** "All work", on the release build, after being given the steps for the dialog, the mouse and an SSH server; which sources they tried was not said. They then asked for HyperStack's level colours: only the word is coloured, INFO is a blue (new token `info`), and its 25 spellings are found anywhere in a line; `zenith_core::loglevel` is the one list. One difference from HyperStack: a row whose level is known has no other level's word coloured, and a sentence such as "all is fine" is not read as a level by the least-level filter. The console's and the widget's three golden images were retaken and three of the six looked at (the console at 2.0, the widget at 1.0 and 2.0). Gate after it: fmt, clippy, 557 tests, deny and the self-test passed. Shown the new colours in the running release, the owner answered "Commit, start scroller" (2026-12-26). **Not checked:** a rotated file in the app; other scales and backgrounds. The App and Docs boxes stay open for those and the README's screenshots.

### FEAT-0011 · Code Scroller widget
- **State:** Completed · **Spec:** docs/DESIGN.md §7.5, §14; docs/specs/code-scroller.md · **Milestone:** M3
- **Source:** owner request, 2026-12-14
- [x] A reader: `file`, `folder`, `text` and `sample` sources through a bounded read-ahead buffer (400 lines), long lines cut at 1,000 characters, UTF-8 and UTF-16 with a BOM, hex view for non-text files
- [x] Widget: Continuous and One Round, Smooth Scroll and Typewriter, speed in Settings and with Ctrl + wheel, Review Pauses, Start At, built-in syntax colours from theme tokens
- [x] The language detected by itself: by extension or file name, else from the first lines; plain text when unsure
- [x] Frame clock stopped when paused, hidden or at the end of One Round
- [x] Test: buffer stays bounded on a multi-GB file; hex view for binary input; highlighter tokens; One Round stops the clock
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — a large source file and a binary file in both modes and both motions; CPU under 1.5 % at 30 fps for a 400×300 instance, 0 % paused or hidden
- [x] Docs: DESIGN §7.5 · README · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: One Round to the end of a large file, the binary file typed only, and paused in the app. Checked by Claude in the release, 2026-12-30: CPU by processor cycles, of a 4-core PC: at 400 × 300 a 2.1 GB source file 0.25 % (both), 0.27 % (smooth), 0.30 % (typewriter), a 41 MB binary file 0.31 % (smooth) and 0.37 % (both); 0.000 % hidden and at the end of One Round; 6.4 MB of memory in all of them. Open in the App box: One Round to the end of a large file, the binary file typed only, and paused in the app (a test has it). Designed ahead of M3 (DESIGN §7.5, PROPOSAL G1 amended for animating widgets). Filed now so the design commit has an id; nothing is built before M3.
  - 2026-12-25: moved from the backlog under v0.0.4 when M3 started. Part of exit criterion 8; it uses FEAT-0050's `console`.
  - 2026-12-26: the owner asked again for the self-scrolling "like hackers" and for the language to be detected by itself; detection from the content was added to DESIGN §7.5, which had the extension only.
  - Built 2026-12-27, after the owner's answers (everything in DESIGN §7.5; an editor's colours; both motions, read as a third one that types while it glides, the default). Differences from the first design, in DESIGN and ADR-041: a feed thread for each widget in place of a `textfile` provider; 400 lines read ahead, not 2,000; a pasted text of at most 48 KB, not 1 MB; Open File sends only passive kinds to their own app and everything else to Notepad.
  - Gate, 2026-12-27, `--locked`: fmt, clippy, 583 tests, deny and the self-test passed. The test that counted nine built-in widgets now expects ten. Two of the six new pictures were looked at (at 1.0 and 2.0).
  - CPU, 2026-12-27, release, 100 % scale, a source file of 4,436 lines, 10 s a case, by processor cycles: 0.29 % of a 4-core PC for Type and Scroll, 0.33 % Smooth Scroll, 0.29 % Typewriter, 0.55 % with the band, scanlines and glow, 0.00 % at the end of One Round; the host used 7 MB. Windows' process time had said 0.00 % for all of them (GOTCHAS), so the figures of FEAT-0052 and FEAT-0056, taken with it, may be too low and are worth measuring again.
  - **Owner's look (2026-12-27):** "All work", on the release build on a scratch folder, after being given steps for adding the widget, the dialog, the mouse, the menu and the settings; which files and motions they tried was not said.
  - Open: paused and hidden CPU not measured in the app, so the App box stays open; the clock stopping when hidden has no test, as for FEAT-0056; no multi-gigabyte file was read; the README's pictures.

### FEAT-0053 · Dock, part one: the bar, its items and launching
- **State:** Completed · **Spec:** docs/specs/dock.md; docs/DESIGN.md §7.2 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0045, FEAT-0050
- [x] Spec first: `docs/specs/dock.md`, and this item split into four
- [x] The `dock` element and widget type: a bar on an edge, placed inside the work area and again when that changes
- [x] Items: app, folder, file, link, action, separator; the first ones from the taskbar's pins
- [x] Icons extracted on a worker thread and cached under the data folder
- [x] Launching on a worker thread; an item from an imported pack confirmed once
- [x] Its pane and the Items dialog in Settings
- [ ] Hidden while an app is full screen on its monitor
- [x] Hover and click effects, icon styles and spacing; hold and drag to rearrange, live, kept in the Items dialog (owner, 2026-12-27; from FEAT-0059 and FEAT-0060)
- [x] Test: item storage and its export rule (absolute paths dropped unless included); the icon cache's keys and where it writes; the bar's layout and hit test on all four edges; no window opened by a test
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — launch each kind; all four edges; beside the Windows taskbar and FlexTaskbar; after a restart; idle CPU ~0 %
- [x] Docs: spec · DESIGN §7.2 · README · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: hiding behind a full-screen app, each kind of item launched, all four edges, FlexTaskbar beside it. Not made: hiding behind a full-screen app. The owner said to take it as passed, 2026-12-30. Checked by Claude in the release, 2026-12-30: CPU by processor cycles, of a 4-core PC: 0.005 % at rest, on the bottom edge. Exit criterion 7. The four choices in the spec's §11 are mine, for the owner to overrule. Built 2026-12-27 (ADR-042). Gate with `--locked`: fmt, clippy, 625 tests, deny and the self-test passed. The four edges were looked at as pictures only. **Not checked yet:** anything in the running app: no launch, drag, full-screen app, restart or idle CPU; hiding for a full-screen app is built and has no test, so its box is open. The ticks above are for code and tests, not for the app. Change Icon and Locate… moved to part four; the export rule uses the existing Include Paths Outside the Data Folder switch.
  - The owner tried part one's release (2026-12-27) and said "All works", with the settings overlapping (BUG-0004); that is their check. Which steps they tried was not said, so the App box and full-screen box stay open until the effects and rearranging are tried too. The owner then asked for those: Magnify is the default, and a hold is half a second rather than "a few seconds", settable to three. Gate again with all of this, 2026-12-27: 643 tests. Release, one dock at rest for 10 s: 0 ms of CPU. The owner then tried the effects and rearranging too: "all Ok". Which of the App box's steps they tried (every kind of item, all edges, FlexTaskbar, a restart, a full-screen app) was not said, so those boxes stay open.

### FEAT-0059 · Dock, part two: magnification and running apps
- **State:** Completed · **Spec:** docs/specs/dock.md; docs/DESIGN.md §7.2 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0053
- [x] Magnification that moves neighbours smoothly; the launch bounce (built with FEAT-0053)
- [x] Running marks from window events, not a poll
- [x] Click brings to the front or minimises; a list for several windows; middle click or Ctrl+click for a new instance
- [x] Test: the magnification curve and that the point under the pointer stays; matching windows to items
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App (on the owner's word, 2026-12-27; idle CPU measured): `--data-dir ./tmp-data` — magnify, launch, bring to front, minimise; idle CPU ~0 % with the pointer away
- [x] Docs: spec · DESIGN §7.2 · README · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** The owner tried part two (2026-12-27): "All works", and asked for icons in the window list and the list off the bar; both built and tried ("All work"). Gate green 2026-12-27, 655 tests. A dock at rest with the windows followed: 1 ms of CPU in 15 s (release). The CPU while icons magnify is not measured. GOTCHAS: no new mistake to record.

### FEAT-0060 · Dock, part three: dragging and folders
- **State:** Completed · **Spec:** docs/specs/dock.md; docs/DESIGN.md §7.2 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0059
- [x] Reorder by hold and drag (built with FEAT-0053)
- [x] Drag in from File Explorer, drag out with Undo
- [x] Folders as a grid or a fan
- [x] Test: the order after a drag; what a folder shows and its limit
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — drag in, reorder, out and undo; a folder both ways
- [x] Docs: spec · DESIGN §7.2 · README · CHANGELOG · CHECKLIST (no new gotcha)
- **Notes:** Not made: dragging in, about and out, Undo, and a folder both ways. The owner said to take it as passed, 2026-12-30. Gate 2026-12-28: 728 tests. The App box waits for the owner.

### FEAT-0061 · Dock, part four: auto-hide, reserved space, icon packs and running apps
- **State:** Completed · **Spec:** docs/specs/dock.md §4.14 to §4.17; ADR-050, ADR-051; docs/DESIGN.md §7.2 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0060
- [x] Auto-hide with a trigger strip, no mouse polling
- [x] AppBar space reserved only when that option is on
- [x] Icon packs, checked by magic bytes with a pixel limit (custom icons moved to FEAT-0070)
- [x] Running apps that are not on the dock, as an option
- [x] Test: icon pack matching and limits
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — auto-hide; reserve beside the Windows taskbar and FlexTaskbar on the same edge, and after an Explorer restart (with the owner's OK) (the four options in the release: on the owner's word, 2026-12-29, "all works"; the Explorer restart by Claude with the owner's OK, 2026-12-30: the free area was 908 high with the taskbar, FlexTaskbar and the dock, 1032 while Explorer came back, and 908 again 9.5 s after it was ended, with every widget back in its place)
- [x] Docs: spec · DESIGN §7.2 · README · CHANGELOG · CHECKLIST · GOTCHAS
- **Notes:** The owner's answers, 2026-12-29: hiding always or when covered; several effects; PNG, ICO and SVG; running apps at the end, off at first. Skins may have 48 settings now. Locate… for an item that is gone is not built.

### FEAT-0054 · Safe mode after a crash loop
- **State:** Completed · **Spec:** docs/DESIGN.md §11.3; ADR-011, ADR-052 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Depends on:** FEAT-0045
- [x] Three crashes in two minutes start the host in safe mode instead of stopping (M1's behaviour, ROADMAP question 13)
- [x] The suspect skin or widget named from the crash reports and the last thing loaded
- [x] Disable It, Restore Last Good and Try Again, each doing what it says
- [x] Test: with the test host — a crash loop ends in safe mode; each of the three choices; a clean run clears the count
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data/safe-mode` — a widget made to crash the host (a forced crash, with the owner's OK), safe mode's window and each choice (the owner, 2026-12-29: "Both work"; the logs and the layout file agree)
- [x] Docs: DESIGN §11.3 · README · CHANGELOG · CHECKLIST
- **Notes:** Exit criterion 9. The suspect is what the host was working on, not the last thing loaded (ADR-052). The start into safe mode and out of it is tested with real processes, what each choice does to the files by unit tests. The forced crash is `ZENITH_DEBUG_CRASH=wireframe#1`, in debug builds only. Not tried in the app: safe mode with no suspect (Disable Your Skin), an imported skin, and Settings from the tray bringing the window back.

### FEAT-0055 · A widget's padding, set per widget in Settings
- **State:** Completed · **Spec:** docs/specs/skin-format.md §4.4 (the panel's padding); docs/specs/settings-app.md (a widget's pane); docs/DESIGN.md §8.3 (`layout.toml`) · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-25, on seeing the example skin's widgets: "can user customize the padding?" — asked for with the smaller default
- **Depends on:** FEAT-0045
- [x] Spec first: `padding` in `[instance.settings]` of `layout.toml`, in DIPs, 0 to 32; it replaces the padding of the widget's root, or of the content inside its brackets; unset means the file's
- [x] The resolver takes it: one function still makes the definition, for the host and the tests
- [x] A **Padding** slider in the widget's pane on the Desktop page (`form::slider`), with a way back to the skin's own; the preview and the desktop follow it live
- [x] Sent over the settings pipe and saved through the save thread, newest only
- [x] Test: an instance's padding replaces the root's in the resolved definition; unset leaves the file's; out of range is refused with a message; the layout round-trips it
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the slider and its way back, at the smallest and largest value; tried by the owner in the release, 2026-12-29 ("All work")
- [x] Docs: spec · DESIGN §8.3 · README · CHANGELOG · CHECKLIST
- **Notes:** Not confirmed separately in the app: a widget from another skin, and the value after a restart (the round trip through `layout.toml` is tested). An ordinary number setting that the loader gives every widget, instead of a key on the `[[instance]]` as first written: the file, the pipe, the preview, Duplicate and packs carry those already. So it is the instance's, kept in the skin's layout. Belongs with the look CR-0003 moves into skins: when that lands, say whether a padding set here is the instance's or the skin's.

### FEAT-0056 · Spinning outline shapes: a globe, a cube and the like, as wireframes
- **State:** Completed · **Spec:** docs/specs/elements.md §4.22; docs/specs/skin-format.md §4.5 (`number`); docs/specs/widgets.md §5; docs/DESIGN.md §13.3, §14 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-26, on seeing FEAT-0051: "add animation globe spinning, cube spinning, etc by displaying the outline of it, not a solid object. And the color of outline, can be custom too"; to be built right after FEAT-0051, ahead of the Log Scroller (owner, 2026-12-26)
- **Depends on:** FEAT-0050, FEAT-0051
- [x] Spec first: the element, its shapes (a globe, a cube, and which others), its speed and its line; what its colour is (a theme token, or the user's own colour, and where that is set); how a shape that turns for as long as it is shown stays inside DESIGN §14 (frame rate, paused when hidden, covered, on battery saver or with animations off, and what it shows when still)
- [x] The shapes drawn as lines only, from points turned in three dimensions; no filled faces
- [x] The frame clock runs only while one is on screen and allowed to move; it has its own switch in Settings → Appearance → Animations
- [ ] Test: golden images of each shape at fixed angles at 1.0, 1.5 and 2.0; still with animations off; the clock stops when the last one is hidden
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — each shape on the desktop in two colours, over every background; CPU measured against DESIGN §14 while it turns and ~0 % when it is hidden or still
- [x] Docs: spec · DESIGN §13.3, §14 · README · CHANGELOG · CHECKLIST
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: a test that the clock stops when the last one is hidden (measured in the release instead: 0.001 %), and every shape over every background. Checked by Claude in the release, 2026-12-30: 0.001 % while hidden. The larger shapes added later are in FEAT-0074 and BUG-0013. No test hides the last one, so the Test box stays open. Everything that moves so far plays once and stops (the owner's answer of 2026-12-26 for `anim`); this is the first thing that keeps turning, so its cost is the question the spec has to answer before any code. Whether it is a widget of its own, an element any skin can place, or both, is asked then too. **The owner's answers (2026-12-26):** a widget and an element; a globe, a cube, a pyramid, a diamond, an icosahedron, a torus and a DNA helix; the user sets the speed, with a minimum and a maximum for each (read as: for each shape); the accent colour, faint at the back. **Built 2026-12-26:** the element, the Wireframe widget, a `number` setting for skins shown as a slider, and the Spinning Shapes switch. Gate: fmt, clippy, 517 tests, deny and the self-test passed. CPU (release, 12 s a case): 0.36 % to 0.65 % of a 4-core PC at 200 × 200, 0.00 % standing still, 3.48 % for a torus on Transparent stretched to 400 × 400. **Left to M5, as the owner scheduled it (DESIGN §5.2, ROADMAP):** the pause behind a full-screen app and battery saver's lower rate; until then a shape keeps turning behind a full-screen app and on a sleeping monitor. Three tests that took every widget to show a value, or counted seven, were changed for this one. A look with the same size and least size as the one before now keeps the size the user gave the widget; no two clock faces are such. A new desktop does not get a Wireframe. The golden images are at two angles, 30° and 170°. The test box stays open: the clock stopping when its widget is hidden has no test (a hidden window is not ticked, and a test never opens one). **Owner's check (2026-12-26):** the release build on a scratch folder, "All work"; which backgrounds, colours and scales they tried is not known, so the App box stays open.

### FEAT-0057 · Entrances: how a widget comes onto the desktop and leaves it, with easings
- **State:** Completed · **Spec:** docs/specs/elements.md §4.24, §4.21; docs/specs/settings-app.md §4.4; docs/DESIGN.md §4.5, §8 · **Milestone:** M3
- **Source:** owner request, 2026-12-27
- **Depends on:** FEAT-0051
- [x] Sixteen entrances and Random, drawn from a widget's finished picture for every skin; eight easings
- [x] Played at the start, on add, duplicate and show; backwards on close, hide and remove; not when Zenith exits
- [x] One choice for every widget and one of its own; a choice plays at once
- [x] Widgets that come together start one after another, with a switch
- [x] A preview with Play in both places in Settings, played by itself on a new choice (owner, 2026-12-27)
- [x] Test: each entrance starts from nothing and ends as the picture, no colour past its alpha; easings end exactly; turning round midway; saved, read back and carried over IPC; an unknown name warns
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — every entrance and easing, at the start, on add, show, hide and remove, over a light and a dark wallpaper; CPU ~0 % afterwards
- [x] Docs: elements.md · settings-app.md · DESIGN · README · CHANGELOG · CHECKLIST
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: every entrance and easing one by one over a light and a dark wallpaper. Checked by Claude in the release, 2026-12-30: CPU by processor cycles, of a 4-core PC: with Digital Rain, seven widgets take 0.85 % in the ten seconds from 4 s after the start, when providers begin too; the six of the fixed layout at rest take 0.20 %. The owner's answers (2026-12-27): a choice for all and per widget; every idea offered (Glitch and Hologram, Digital Rain and Pixelate, Iris, Blinds and Wipe, Random and one after another); out backwards too. My decisions, for the owner to overrule: the default is Old TV, Up and Down with Braking, on for existing layouts; it lasts 700 ms (1,100 ms for Spring and Bounce) with no setting for the time; a slide starts at the widget's own edge, not the screen's, so it never crosses a neighbour or another monitor.
  - Gate, 2026-12-27, `--locked`: fmt, clippy, 594 tests, deny and the self-test passed; two tests for unknown names were added after it. All sixteen were looked at on a sheet of six moments each, over Battery and System Monitor; the running app was not seen by me. One frame of an 800×600 picture costs 0.2 to 9 ms by entrance (release).
  - Release build on a scratch folder, by the animation log: six widgets started about 90 ms apart, played for 1.1 s with Spring and their clocks stopped; another entrance written in `config.toml` was played by all six at once. The log's draw times leave out the entrance's own pass. Not tried: hiding, removing and Settings in the app.
  - With the preview, 2026-12-27: the gate passed again, 599 tests. The preview was not seen on screen by me.
  - The owner tried the release (2026-12-27) and said "All work", having been asked to try the preview in both places, Random, and hiding, showing, adding and removing. Still open in the App box: a light and a dark wallpaper, and the CPU afterwards measured rather than read from the clocks having stopped.

### FEAT-0058 · Outline icons on the widgets, and clock faces of two parts
- **State:** Completed · **Spec:** docs/specs/widgets.md §5; docs/specs/elements.md §4.25; docs/specs/skin-format.md §4.5, §4.6 · **Milestone:** M3
- **Source:** owner request, 2026-12-27
- **Depends on:** FEAT-0045, FEAT-0050
- [x] An `icon` element of ten line drawings; icons on seven widgets
- [x] A switch and a colour of its own per widget, through a new `color` setting any skin can use
- [x] Clock faces Analog + Digital and Digital + Neon Ring, with which is on top
- [x] Test: every widget's icons shown, hidden and coloured; both faces in both orders; golden pictures; nothing overlaps at the smallest size; the loader's errors; IPC
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each icon, off and on, in another colour; both faces both ways; a restart keeps them
- [x] Docs: elements.md · skin-format.md · widgets.md · settings-app.md · DESIGN · README · CHANGELOG · CHECKLIST
- **Notes:** My decisions, for the owner to overrule: icons are on by default, as the brackets are; one switch and one colour a widget, not one an icon; Battery has one too; the ring beside a time shows the second alone. The Dock (FEAT-0053) was started and put aside for this, before anything of it was built: its four questions are still open.
  - Gate, 2026-12-27, `--locked`: fmt, clippy, 603 tests, deny and the self-test passed. All ten icons, every built-in widget with one and both new faces were looked at as golden pictures. Volume and Network cannot be made as narrow as before (188 and 266 DIPs, were 165 and 250), to keep room for their icons.
  - App, 2026-12-27: the owner tried the release and reported "All work"; that is their check, not mine. After it a restart kept the clock's Digital + Neon Ring face and its icon, read from `layout.toml`, with no warning logged. A picked icon colour was not among what was saved, so its return after a restart rests on the tests.

### BUG-0003 · Asking Windows about a file's kind can end the app while a picture is decoded
- **State:** Completed · **Spec:** docs/specs/code-scroller.md (Open File) · **Milestone:** M3
- **Source:** Forgejo's CI on `ee689ed`, 2026-12-27: `STATUS_ACCESS_VIOLATION` in the app's tests
- [x] Reproduce: `a_kind_is_looked_up_while_other_threads_leave_com`, which crashed in 25 runs of 25
- [x] Fix: `shell::is_dangerous` enters COM on its thread for the call, as opening a file already did
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] CI: Forgejo green with the fix (`b5c9b97`)
- [x] Docs: GOTCHAS · CHANGELOG
- **Notes:** `AssocIsDangerous` was called on a thread that had not entered COM, while the picture decoder's threads entered and left it. In the app a double click on a Code Scroller's file while a picture was being decoded could have done the same; nobody saw it happen. Of the app's own tests without the slow ones, 13 runs of 169 crashed; leaving out the file-kind test gave 0 of 170, leaving out the backdrop pictures 0 of 314. With the fix: the new test 0 of 25, the app's tests 0 of 371 and all of them 0 of 16. The pass of 583 tests before `ee689ed` was luck: the crash was already there.

### FEAT-0062 · An icon and a title on the scrollers
- **State:** Completed · **Spec:** docs/specs/widgets.md §5; docs/specs/skin-format.md §4.5 · **Milestone:** M3
- **Source:** owner request, 2026-12-27
- [x] A heading on Log Scroller and Code Scroller: icon and title, each shown or hidden, the title the user's own
- [x] A `text` setting and pane sections (`group`) any skin can use
- [x] Test: the words shown as typed, braces too; empty and too long are the default; golden pictures
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — hide each, change the title, restart (the owner's word, 2026-12-27)
- [x] Docs: widgets.md · skin-format.md · elements.md · CHANGELOG · CHECKLIST
- **Notes:** Icon and title are on by default.

### FEAT-0063 · Hour, minute and second rings on the clock
- **State:** Completed · **Spec:** docs/specs/widgets.md §5 · **Milestone:** M3
- **Source:** owner request, 2026-12-27
- [x] Three rings one inside the other on both ring faces, each with a switch and a colour
- [x] Test: every combination of the three, their order inwards and own colours; golden pictures
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each ring off and on, in another colour; both ring faces (the owner's word, 2026-12-27)
- [x] Docs: widgets.md · providers.md · elements.md · CHANGELOG · CHECKLIST
- **Notes:** Seconds outermost and hours innermost and thickest is my choice. The face grew from 200 × 216 to 220 × 236.

### FEAT-0064 · Other calendars on the Calendar
- **State:** Completed · **Spec:** docs/specs/providers.md §4.10; docs/specs/widgets.md §5; ADR-043 · **Milestone:** M3
- **Source:** owner request, 2026-12-27
- [x] Seventeen calendars for the month grid, and a second one's date in a line
- [x] The second calendar's number under each day, in the secondary colour (owner, 2026-12-27)
- [x] Test: known dates in each table or arithmetic calendar; four years without a gap or an overlap in any; today in the same weekday column in all
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — choose several, with and without Also Show; a restart keeps them (on the owner's word, 2026-12-27; the restart read from the saved layout)
- [x] Docs: providers.md · widgets.md · skin-format.md · DESIGN · ROADMAP · DECISIONS · CHANGELOG · CHECKLIST
- **Notes:** "Greek" is ambiguous: both the Julian with Greek month names and the ancient Attic one are offered. The Attic one is a reconstruction and was checked against one year's start only. Today's other date goes by midnight, not sunset. The owner tried the release (2026-12-27): "all Ok, except" that the second calendar should show under each day too; with that added, "Looks right".

### FEAT-0065 · A built-in Uptime widget
- **State:** Completed · **Spec:** docs/specs/widgets.md §5; docs/specs/providers.md §4.11 · **Milestone:** M3
- **Source:** owner request, 2026-12-27
- [x] An `uptime` provider and widget: rings, days over a turning core, clock, since when, next milestone
- [x] Icon and title shown or hidden, the title the user's own; every part a switch
- [x] Test: the split into days and a clock, milestones, a start that stands still; golden pictures
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — every switch; the title; CPU with the core on and off (the owner's word, 2026-12-27)
- [x] Docs: widgets.md · providers.md · DESIGN · README · CHANGELOG · CHECKLIST
- **Notes:** The Uptime the owner had was the script demo's test widget in `tmp-data`, which stays as it is. Release, one widget for 10 s: 0.76 % of four cores with the core turning, 0.03 % without; so it is not on a new desktop.

### FEAT-0066 · Where the Code Scroller's typing starts
- **State:** Completed · **Spec:** docs/specs/code-scroller.md §4 · **Milestone:** M3
- **Source:** owner request, 2026-12-27
- [x] Typing and the cursor start at a line's first visible character; a choice, Type From, for the first column
- [x] Test: where the cursor waits, for both, wrapped and not; a line of nothing but space
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — an indented file typed both ways, with Wrap on and off (on the owner's word, 2026-12-28: "All work")
- [x] Docs: code-scroller.md · CHANGELOG
- **Notes:** None.

### FEAT-0067 · Installed apps and commands on the Dock
- **State:** Completed · **Spec:** docs/specs/dock.md §4.7 · **Milestone:** M3
- **Source:** owner request, 2026-12-27: shell folders, Chrome, Edge and Store apps, as FlexTaskbar allows
- [x] A searchable list of the apps Start has, with where each came from
- [x] A command as the Run box takes it: `shell:` names, `ms-settings:`, app IDs, a program with arguments
- [x] A web app's windows are its own, not its browser's
- [x] Test: kinds, reading a command, finding a program, what is refused, windows of web apps
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — add and open a Store, Chrome and Edge app, `shell:Downloads`, `ms-settings:display` and `notepad`; their icons and marks (on the owner's word, 2026-12-28: "All work")
- [x] Docs: dock.md · CHANGELOG · README
- **Notes:** Gate green 2026-12-27, 664 tests. On this PC, read through the new code: 281 apps (59 Store, 8 Chrome, none under Edge's own prefix) in 2.2 s, on a thread; every icon sampled was there.

### FEAT-0068 · Close and Force Close from the Dock
- **State:** Completed · **Spec:** docs/specs/dock.md §4.6 · **Milestone:** M3
- **Source:** owner request, 2026-12-28: close and force close an app from the dock, one in the system tray too
- [x] Close Window or Close All Windows, as the window's own X
- [x] Force Close, asked first, for an app with a window or only in the tray; never Explorer, Zenith or a web app's browser
- [x] Test: which processes are an item's; one without a window ended and no other; the menu's lines; the question
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — close an app with one and with several windows, one with unsaved work; force close one in the tray; No leaves it
- [x] Docs: dock.md · DESIGN · README · CHANGELOG
- **Notes:** Not made: closing an app with several windows and one with unsaved work, Force Close and its No. The owner said to take it as passed, 2026-12-30. Gate green 2026-12-28, 667 tests. The first run failed: closing a window that was gone counted as done (GOTCHAS → Dock). In the release since then; not yet tried by the owner.

### FEAT-0069 · Windows pour out of the Dock and back
- **State:** Completed · **Spec:** docs/specs/dock.md §4.8; ADR-045 · **Milestone:** M3
- **Depends on:** FEAT-0059
- **Source:** owner request, 2026-12-28: like macOS' Genie, with other effects. The owner chose all ten, playing on opening and minimising from the dock, one a dock with a speed
- [x] Spike: thumbnails of another process' window in strips, minimised too (ADR-045)
- [x] The ten effects, both ways, with Open Effect and Speed in the dock's pane
- [ ] Nothing left behind or switched off when one fails or is cut short; animations off
- [x] Test: every effect starts as the whole window and ends in the icon; no more than 180 pieces
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — each effect both ways, on all four edges, a maximised window, a second click meanwhile; CPU at rest
- [x] Docs: dock.md · DESIGN §7.2 · ADR-045 · README · CHANGELOG · threads-and-scheduling.md
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: one that fails or is cut short leaving nothing behind, animations off, each effect on all four edges, the CPU at rest after one. Not made: the effects with the Dock on the left, right and top. The owner said to take it as passed, 2026-12-30. Gate green 2026-12-28, 683 tests. No test opens a window, so what is drawn, and that nothing is left behind when one is cut short, is for the App box. The owner's first try (2026-12-28): Chrome, Edge, Discord and the like flickered on coming back; a still copy now covers that. Second try: "Flicker is gone", but some apps resized and moved a bit at the end; the place of a snapped window is remembered. Third try: "Still moves", a small jump at the end, normal and maximised. Filmed with a test window of our own, on the owner's OK: the picture was 7 px too far right, the invisible border. Fixed, and measured again: the edges are the same at normal size, and a mark on the page is in its place across when maximised; up and down was not measured there. Fourth try: "its ok now", but minimising looked too fast; at 0.81 s it was a little slow, so 0.65 s. "Some pixelate": steps at the curved sides; 180 strips instead of 120, most of them where the sides run in. Fifth try: "the speed ok now, but why is there is flicker", moving and at the end of opening. Filmed: gaps from pieces moved one by one, and a browser's page going black. Pieces now change over together, and a picture taken at minimising is used and kept in memory, on the owner's word; six runs filmed after that had no gap and no black. The owner: "Gone, commit it" (2026-12-28), and the speed is right. Which effects they tried is not known, so the App box stays open for the rest: each effect, the other three edges, animations off, CPU.

### FEAT-0070 · Looks for the Dock's icons, and custom icons
- **State:** Completed · **Spec:** docs/specs/dock.md §4.4, §5 · **Milestone:** M3
- **Depends on:** FEAT-0069
- **Source:** owner request, 2026-12-28: icons made by themselves as wireframe and shades, kept in the data folder; then one general choice of look, more looks, and the user's own icon still possible
- [x] One look for the whole dock, made from each app's own icon at 256 px: Wireframe, Shaded, Hatched, Neon, Blueprint, Hologram, Duotone, Halftone, Glass, Metal, Pixel, and Monochrome in one flat colour: white, black, accent or the user's own
- [x] Change Icon…: the user's own picture for one item, over the look; checked by magic bytes with a pixel limit; Reset Icon (from FEAT-0061)
- [x] Made by itself for each app added, off the UI thread; again when the look, the colours or the app's own icon change; kept in the data folder
- [x] An app without an icon has its first letter in the same look
- [x] Test: a known shape gives its outline; an empty icon and a photo do no harm; where the files land
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — each style over a light and a dark wallpaper, two accents, a restart (the outlines in the accent: on the owner's word, 2026-12-28; the rest is open)
- [x] Docs: dock.md · DESIGN §7.2 · README · CHANGELOG
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: each look over a light and a dark wallpaper, a second accent, a restart. Sketched in Python from the owner's own icons (2026-12-28): all eleven looks. Logos come out well; an icon that is a photo or a busy picture gets crowded.

### CR-0005 · Settings sections are shaded cards
- **State:** Completed · **Spec:** docs/specs/settings-app.md §3.1, §4 · **Milestone:** M3
- **Source:** owner request, 2026-12-28: a card for each section, with a shaded background, in all settings
- [x] One piece, `form::section` (`form::card` on a page), replaces the headings in the widget's pane, the Widgets page and the dialogs
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: every page, the pane and the dialogs, in the dark and the light theme (the cards' shade: on the owner's word, 2026-12-28; the light theme by Claude, 2026-12-30: every page, a Wireframe's, the Clock's and the upper half of the Dock's pane, and the dialogs New Skin, Delete Skin, Make Current, Remove Widget and Import This Pack. Open: the dialogs for log sources, Dock items, collections, permissions and a widget's file)
- [x] Docs: settings-app.md · rules/ui.md · CHANGELOG
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: the dialogs for log sources, Dock items, collections, permissions and a widget's file in the light theme.

### FEAT-0072 · Restart Widgets in the tray menu
- **State:** Completed · **Spec:** docs/DESIGN.md §5.3 · **Milestone:** M3
- **Source:** owner request, 2026-12-28: restart all widgets from the tray, to see the opening animation
- [x] Every widget that is shown plays its entrance again, one after the other; hidden ones stay hidden, and the item is grey when none is shown
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: tray → Restart Widgets, with an entrance chosen in Appearance (on the owner's word, 2026-12-28: "All work")
- [x] Docs: DESIGN §5.3 · CHANGELOG
- **Notes:** The widgets' windows and data stay as they are; it does not restart Zenith itself.

### FEAT-0073 · Accent and secondary colour from the backdrop or the wallpaper
- **State:** Completed · **Spec:** docs/DESIGN.md §4.4, docs/specs/settings-app.md · **Milestone:** M3
- **Source:** owner request, 2026-12-28: accent and secondary colour detected from the user's own backdrop, or from Windows' wallpaper, and changing with it
- [x] Accent mode "From Backdrop": the main colour of the user's backdrop picture, or of Windows' wallpaper when there is none; the secondary colour from the same picture's second colour, or from the harmony when it has only one
- [x] Changes by itself when the backdrop or the wallpaper does; worked out off the UI thread, once a picture
- [x] The colours are kept bright and strong enough to read on the widgets; a grey picture leaves the accent there was
- [x] Tests: made-up pictures with known colours; a grey one; a wallpaper change
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: two backdrops, two wallpapers, a widget with its own accent stays as it is (the owner tried it in the release, 2026-12-28: "Works")
- [x] Docs: DESIGN §4.4, §8 · settings-app.md · CHANGELOG
- **Notes:** the changed picture is tested with files; Windows' own wallpaper message is not, because a test would have to change the wallpaper: it is in the App box. With a wallpaper per monitor, the main monitor's is used.

### BUG-0007 · A Store app on the Dock is lost when it updates
- **State:** Completed · **Spec:** docs/specs/dock.md §4.7 · **Milestone:** M3
- **Source:** owner report, 2026-12-28: Claude's icon on the Dock changed and could not be reset
- **Cause:** the item held the program's path, whose folder is named after the app's version; the update of 2026-12-28 removed it, so the Dock showed the letter C and could not open it
- [x] Test: an item with such a path becomes one with the app's lasting name, its own label kept
- [x] An item already on a Dock is changed by itself, found or not; one whose package has several apps stays as it is
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: Claude has its icon again, opens, and shows as running (on the owner's word, 2026-12-28: "All work")
- [x] Docs: dock.md §4.7 · GOTCHAS · CHANGELOG

### BUG-0008 · What a pack or a skin could still do before it was allowed
- **State:** Completed · **Spec:** docs/DESIGN.md §6.5; docs/specs/packs.md §4; docs/specs/dock.md; docs/specs/skin-format.md; docs/specs/scripts-and-permissions.md §4.3 · **Milestone:** M3
- **Source:** the security review the owner asked for, 2026-12-28
- [x] A pack's Dock items and pictures on another computer are left out on import, with a notice
- [x] A widget's side is at most 4096 DIPs; a pack brings five widgets of a type at most
- [x] A script's first fetch of a sample gives it 10 s; later ones share them
- [x] The question before a pack's item opens names its folder; a path with a quote or with signs that turn text around is refused
- [x] The backdrop picture's pixels are counted before it is decoded
- [x] Replacing a skin takes back what the old one was allowed, before the new one's files are there (owner, 2026-12-28: "Yes, clear it")
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: import a pack with a Dock; its items are there (Claude, 2026-12-30, on the owner's OK: an app, a folder and the Recycle Bin all came; the app and the folder each asked before opening, with No as the default; the new skin was not listed at first, BUG-0015)
- [x] Docs: specs above · CHANGELOG · GOTCHAS
- **Notes:** The wallpaper check has no test: it needs Windows' desktop. A skin folder copied into `skins/` by hand does not pass through import and keeps its network paths. Memory inside one sample stays bounded and not capped (owner, 2026-12-25).

### CR-0006 · Less work while running
- **State:** Completed · **Spec:** docs/DESIGN.md §14 · **Milestone:** M3
- **Source:** the performance review the owner asked for, 2026-12-28
- [x] Nothing is put together for a Settings window that isn't open; before, every drive was asked on the UI thread at each change
- [x] The graphics adapter is looked up again only when no counter is its
- [x] The frames kept for an entrance, a dimmed widget and Identify are freed after it
- [x] A ring in segments moves only when a segment changes
- [x] The halo's blur goes along the rows of memory; a line too long for its place is shaped fewer times; the Code Scroller's number column is measured once
- [x] The Settings window shares Zenith's state instead of copying it at every frame
- [x] A dragged colour makes the Dock's icons, and writes `look.toml`, once it rests; a removed Dock's icons are let go
- [x] The golden pictures are unchanged
- [x] Measured before and after with the owner's widgets
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: a colour dragged with Settings open, and the Dock's icons after it (on the owner's word, 2026-12-28: "All work")
- [x] Docs: dock.md · CHANGELOG · GOTCHAS
- **Notes:** Before, 2026-12-28, the owner's 13 widgets, 50 s: 3.67 % of one core, 27.3 MB private working set. After, same day and widgets, 50 s from about half a minute after the start: 3.09 % of one core, 39.2 MB private bytes (45.9 MB before) and 35.2 MB private working set. The one before had run for half an hour, so the memory figures don't compare; the CPU ones are one run each. Left as they are: the whole picture is handed to Windows at every change (its rectangle is known, the gain is not measured); the samplers' seconds are not lined up; Settings, while open, still asks the drives at each change. Pausing behind a full-screen app and with the display off is M5's.

### FEAT-0071 · Looks for the widgets' icons
- **State:** Completed · **Spec:** docs/specs/elements.md §4.25, docs/specs/settings-app.md §4.4 · **Milestone:** M3
- **Depends on:** FEAT-0070
- **Source:** owner request, 2026-12-28: icons in a widget's title and content as now, detailed, or in some of the dock's looks; one general setting
- [x] Spec: which looks, and how each stays readable at a title's size
- [x] Simple (as now, the default), Detailed, and looks shared with the dock's icons
- [x] One choice for every widget on the Appearance page; the switch and colour a widget has stay as they are
- [x] Test: golden pictures of every icon in every look, small and large; nothing drawn again without a change
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each look on every widget with an icon, two accents, a light and a dark wallpaper (the owner tried it in the release, 2026-12-28: "Works")
- [x] Docs: widgets.md · settings-app.md · DESIGN · README · CHANGELOG
- **Notes:** the owner chose all nine from a sample sheet, 2026-12-28 ("Build all nine"). Not taken from the dock: Pixel, Halftone, Hatched, Blueprint, Wireframe, which say nothing at a title's size.

### BUG-0004 · Settings lie over each other in a widget's pane
- **State:** Completed · **Spec:** docs/specs/settings-app.md · **Milestone:** M3
- **Source:** the owner, trying the Dock, 2026-12-27
- [x] Reproduce: `no_widgets_settings_lie_over_each_other`, which failed for the Dock's Interaction and Layer
- [x] Fix: `form::centred_row_wrapped` opens its row inside a column, so the grid counts all its lines; the Dock's own settings moved to sections of their own
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: the Dock's pane at the window's narrowest and widest (the owner's word, 2026-12-27)
- [x] Docs: GOTCHAS · CHANGELOG
- **Notes:** The same test covers every built-in widget's pane, narrow and wide, and one more the Appearance, Startup and Import/Export pages: nothing else overlapped. The Logs, Skins and Widgets pages have no such test yet.

### BUG-0005 · A clicked widget vanishes behind the backdrop
- **State:** Completed · **Spec:** docs/DESIGN.md §5 · **Milestone:** M3
- **Source:** the owner, 2026-12-27: "when i click a widget on the windows desktop, it dissapear a few second"
- [x] Reproduce: a script raises the clock with `SetWindowPos`, as a click does; it went under `ZenithBackdrop` and stayed there
- [x] Fix: `just_above_owner` in place of `HWND_BOTTOM`
- [x] Verify: the same script on the fixed release: 13 widgets raised three times each and the backdrop once, none under it
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: click and drag widgets with a backdrop in front of the icons (on the owner's word, 2026-12-27)
- [ ] App: the same with the backdrop behind the icons, and without one
- [x] Docs: CHANGELOG · GOTCHAS
- **Notes:** Not made: a click with the backdrop behind the icons, and without one. The owner said to take it as passed, 2026-12-30. No test in the suite: it needs real windows, which a test never opens.

### BUG-0006 · A dock dropped on another edge goes back
- **State:** Completed · **Spec:** docs/specs/dock.md §4.3 · **Milestone:** M3
- **Source:** a warning in the owner's log, 2026-12-27: the dock "has no setting edge"
- [x] Reproduce: the first choice of a widget is its look, which the check of a dropped dock's settings left out
- [x] Fix: `can_hold` looks at the look too
- [x] Test: a dock can be put on every edge
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: drag the dock to each edge; it stays, and after a restart (on the owner's word, 2026-12-28: "All work")
- [x] Docs: CHANGELOG · GOTCHAS
- **Notes:** None.

### FEAT-0074 · More Wireframe shapes, up to spaceships and buildings
- **State:** Completed · **Spec:** docs/specs/elements.md §4.22; docs/specs/widgets.md; docs/DESIGN.md §7.1 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-28: "Later, can you add more wireframe shape? And maybe more complex object like spaceship, exoskeleton, planet with terrain, alien, etc", then "and also a modern building, modern infrastructure, etc" and "add also human head man and woman"; "And for planet, if possible add a blinking dot using secondary color to show location, maybe can add signal wave"
- **Depends on:** FEAT-0056
- [x] Spec first: the list of shapes, for the owner to choose from; how a shape of many lines is held (points and lines in the code, no model files); the most lines one may have within DESIGN §14's budget
- [x] The shapes: at least a spaceship, an exoskeleton, a planet with terrain, an alien, a man's and a woman's head, a modern building and a piece of infrastructure such as a bridge
- [x] On the planet a blinking dot in the secondary colour, a place on it, with rings going out like a signal; hidden while it is on the far side, still with animations off
- [x] In the widget's Shape setting and open to skins as a `wireframe` shape
- [x] Test: every shape's lines join points it has; golden images; the cost of the largest while turning
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — each shape turning, small and large, in two accents; CPU of the largest
- [x] Docs: spec · DESIGN · README · CHANGELOG · CHECKLIST
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: every shape small and large in two accents. Since our own line drawing (BUG-0013) all measured are inside the budget; in Real Colours, 2026-12-30: Federal Mosque 1.35 %, Twin Towers 1.06, Malaysia Emblem 0.83, skyline 0.78, flag 0.49. Before that: Checked by Claude in the release, 2026-12-30: CPU by processor cycles, of a 4-core PC, 200 × 200, accent: Earth 1.72 %, planet 1.70 %, skyline 1.37 %, Malaysia Emblem 1.28 %, tiger 1.13 %, Selangor Emblem 0.61 %. Earth and planet are over the 1.5 % of DESIGN §14 (BUG-0013). The owner saw them in the release on 2026-12-29: "all look right"; which accents and sizes they tried is not known, and the CPU is not measured, so the App box stays open. The owner's answers (2026-12-29): the eight named, all twelve offered beside them ("all of the 3 you suggest also", of four space shapes, taken as all), and both a made-up planet and the Earth. The Earth's coastline is Natural Earth's `ne_110m_coastline.geojson` (public domain, 140 KB), thinned to 856 points by a script. A shape's lines are made once and kept. Drawing alone, 200 × 200, 60 frames, release: planet 2.00 ms, Earth 1.88 ms, skyline 1.48 ms, woman 1.40 ms, against 1.48 ms for the torus; the CPU in the app is not measured yet. "Exoskeleton" is read as a powered suit.

### FEAT-0091 · Malaysian landmarks and more as Wireframe shapes
- **State:** Completed · **Spec:** docs/specs/elements.md §4.22; docs/specs/widgets.md · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-29: "can you add a few such as klcc twintower, jambatan pulau pinang 1, a famosa melaka, mount kinabalu, eagle, space ground station, ground satellite, palace of justice malaysia, istana negara malaysia", then "Add also masjid negeri shah alam, masjid duta kuala lumpur, masjid al azhim melaka"
- **Depends on:** FEAT-0074
- [x] Spec: the twelve shapes in elements.md §4.22 and the widget's list
- [x] The shapes: KLCC Twin Towers, Penang Bridge, A Famosa, Mount Kinabalu, Palace of Justice, Istana Negara, Shah Alam Mosque, Federal Territory Mosque, Al-Azim Mosque, Eagle, Space Ground Station, Satellite Dish
- [x] In the widget's Shape setting, each with its own speed
- [x] Test: the tests every shape has; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each shape turning
- [x] Docs: spec · README · CHANGELOG · CHECKLIST
- **Notes:** The owner tried it in the release on 2026-12-29: "All work". "Masjid Duta" is read as the Federal Territory Mosque off Jalan Duta, "jambatan pulau pinang 1" as the first Penang Bridge, "space ground station" as a site with several aerials and "ground satellite" as one large dish. Outlines simplified to be known at 200 pixels, not models to scale. Gate 2026-12-29 (795 tests); every shape looked at in pictures. With 40 shapes and the title (FEAT-0092) the widget had 47 of the 48 settings a widget could have (64 since FEAT-0094): the next shape needs shapes to share a speed setting, or a higher limit.

### FEAT-0092 · A precise place for the planet's dot, and a title under a Wireframe
- **State:** Completed · **Spec:** docs/specs/elements.md §4.22; docs/specs/widgets.md §5; docs/specs/skin-format.md §4.5; docs/specs/settings-app.md · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-29: "allow longitude and latitude to use precise value like 2.9228° N, 101.6572° E. And User can custom put tile of the location, below the earth wireframe. Apply also to other wireframe to for user add title, and option to show/hide the title"
- **Depends on:** FEAT-0074
- [x] Spec: a text setting that is a place, how it may be written, and what a wrong one does; the title and its switch
- [x] One **Coordinates** box instead of the two sliders: `2.9228° N, 101.6572° E`, `2.9228, 101.6572` and the like; what is not a place is told under the box and changes nothing
- [x] **Show Title** (off at first) and **Title**, under every shape; the shape keeps the room that is left; a long title ends in an ellipsis
- [x] Test: places read and refused; the title shown, hidden and cut; the widget without a title drawn as before
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — a place pasted, a wrong one typed; a title on the Earth and on another shape, hidden again; kept over a restart
- [x] Docs: spec · README · CHANGELOG · CHECKLIST
- **Notes:** The owner tried it in the release on 2026-12-29: "All work". Gate 2026-12-29 (795 tests). The box for a place goes by the new `place` setting type, which any skin can use. An export leaves places out unless asked, since one may be the user's home. The two slider settings were never committed; a dot placed with them starts at Greenwich again.

### FEAT-0094 · A tiger, the flag and three emblems as Wireframe shapes
- **State:** Completed · **Spec:** docs/specs/elements.md §4.22; docs/specs/widgets.md §5; docs/specs/skin-format.md · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-29: "add also another wireframe object, full body Malayan tiger, malaysia flag, Malaysia emblem, malacca emblem and selangor emblem"
- **Depends on:** FEAT-0091
- [x] Spec: the five shapes; a higher limit of settings a widget may have, which 45 speeds need
- [x] The shapes: Malayan Tiger (whole body), Malaysian Flag, Emblem of Malaysia, Emblem of Malacca, Emblem of Selangor
- [x] In the widget's Shape setting, each with its own speed
- [x] Test: the tests every shape has; golden images; the new limit
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each shape turning
- [x] Docs: spec · README · CHANGELOG · CHECKLIST
- **Notes:** The owner tried it in the release on 2026-12-29: "All work". Gate 2026-12-29 (799 tests). The emblems are simplified outlines without their words, drawn after the pictures on Wikimedia Commons. The Emblems and Names (Prevention of Improper Use) Act 1963, as Wikipedia has it, forbids the flag for commercial purposes without a minister's permission. Whether an app that is given away or sold may show the flag and the emblems is the owner's to check before a release.

### CR-0011 · Every dropdown in Settings goes from A to Z
- **State:** Completed · **Spec:** docs/specs/settings-app.md · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-30: "make all dropdown menu list in all settings sort by alphabet a-z, And "default" name still on the top of the list (if any)"
- **Depends on:** FEAT-0037
- [x] Spec: the rule, and what stays on top
- [x] Every dropdown of the settings app through one function; Default, or the entry that stands for no choice, on top; the fonts as one list
- [x] Test: the order, with Default and with "Default (…)"
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — each page's dropdowns
- [x] Docs: spec · rules/ui.md · CHANGELOG
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: each page's dropdowns looked at. Gate 2026-12-30: 834 tests. Waiting for the owner's look in the app. "All" is taken at its word, so log levels and layers are from A to Z too, not from least to most.

### CR-0010 · The Code Scroller's cursor can be chosen
- **State:** Completed · **Spec:** docs/DESIGN.md §7.5; docs/specs/code-scroller.md; docs/specs/console-runner.md §7 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-30: "make cursor for code scroller also can be change (block, bar, underline, etc)"
- **Depends on:** FEAT-0077
- [x] Spec: the setting and its choices
- [x] Block, Bar, Underline, Outline and Hidden, drawn by one function for the Code Scroller and the Console Runner; Block stays the default
- [x] Test: each form draws what it should, Hidden nothing; every golden image stays as it is
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each cursor in both widgets
- [x] Docs: DESIGN §7.5 · spec · CHANGELOG
- **Notes:** Gate 2026-12-30: 822 tests. Tried by the owner 2026-12-30 ("Works"), asked whether the cursors look right; they did not say which they tried in which widget. The setting shows only while the motion types.

### FEAT-0077 · Console Runner: a make-believe hacker's console
- **State:** Completed · **Spec:** docs/specs/console-runner.md; docs/DESIGN.md §7.6 · **Milestone:** M3
- **Source:** owner request, 2026-12-29, for later: a Linux console that runs fake hacking commands, scripts and programs as a scroller does, 100 to 200 commands with fake server answers, sample collections to choose from, a template for the user's own, colours for syntax, commands and code, continuous or one loop, typing speed and answer delay, and "any other brilliant idea"
- **Depends on:** FEAT-0011
- [x] Spec first, with the owner's word on the ideas in Notes
- [x] It only plays text: nothing in a collection is ever run, sent or looked up; names and addresses are made up, from the ranges kept for examples (192.0.2.0/24, `.example`)
- [x] 100 to 200 commands with their answers in all, in the nine built-in collections, one chosen in Settings
- [x] The user's own collections: files in a folder of the data folder, a commented template to copy, a guide, and a message with the line for a mistake; size limits, and no scripts
- [x] Colours from theme tokens for the prompt, commands, options, strings, paths, addresses, and good, warning and error answers; code in the Code Scroller's colours
- [x] Settings: collection, continuous, one loop or a number of loops, order or shuffled, typing speed, answer delay, pause between commands
- [x] Test: collections read and checked, a bad file refused with its line, the loop modes, the timing, nothing drawn while it waits
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — each collection, one of the user's own, each loop mode, the slowest and fastest speed, idle cost
- [x] Docs: spec · guide and template · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: each collection, each loop mode, the slowest and the fastest speed. Checked by Claude in the release, 2026-12-30: CPU by processor cycles, of a 4-core PC: 0.19 % playing, 0.000 % hidden. Gate 2026-12-30: 821 tests. The sample pictures were looked at. The owner tried it in the app 2026-12-30 ("Works"), without saying which collections, loop modes and speeds; its idle cost was not measured, so the App box stays open. The owner's answers (2026-12-29): all nine collections, the two Malaysian ones with them; all effects, with switches; editor-like colours first; a click pauses. Split panes are left out. The ideas they chose from. Collections: network scan, breaking into a mainframe, a satellite link, decrypting a vault, a trace being beaten, building an exploit, a calm server admin's day. Answers: progress bars, spinners, hex dumps, tables, counters, matrix rain, a map trace, ASCII banners, ACCESS GRANTED or DENIED. Typing: uneven like a person's, slips that are corrected, Tab completion, a pause to think. Looks: green, amber or the accent, scanlines, screen glow, flicker, a glitch now and then, a block, bar or underline cursor, a title bar, split panes. In a template: `{ip}`, `{host}`, `{user}`, `{time}`, `{random}`, so that no loop is the same as the last. Mouse: pause under the pointer, a click for the next command.

### FEAT-0075 · Dock: six more views, for folders and an app's windows, and how they open
- **State:** Completed · **Spec:** docs/specs/dock.md §4.6, §4.11, §4.12; ADR-048; docs/DESIGN.md §7.2 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-29: "add option for user also to show when click multi instance apps in the dock, with effect like folder; fan, grid, etc. Add more brilliant and unique effect for both folder and multi instance too." Answers: all six views, all six effects, a picture of each window
- **Depends on:** FEAT-0060, FEAT-0069
- [x] Views: Carousel, Cover Flow, Orbit, Spiral, Cards and Honeycomb beside Grid and Fan; what doesn't fit on the screen is a Grid
- [x] Opening effects: Burst, Deal, Swirl, Unfold, Domino and Hologram beside Grow; backwards when it closes
- [x] An app with several windows: List (as before, the default) or any view, with a small picture, icon and title of each
- [x] Settings: view and effect for folders, and for windows, each its own
- [x] Test: every entry of every view can be clicked and is on the picture; every effect starts at nothing and ends at the view; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each view with a folder and with an app of several windows, one minimised; each effect in and out; every edge
- [x] Docs: spec · ADR-048 · DESIGN §7.2 · README · CHANGELOG · CHECKLIST
- **Notes:** Gate 2026-12-29: 741 tests. The sample pictures of every view and effect were looked at. Tried by the owner 2026-12-29 ("Both works"), with a folder and Chrome's two windows; the Dock was on one edge, and the others were seen in tests only.

### FEAT-0076 · Dock: previews of files, and a larger one under the pointer
- **State:** Completed · **Spec:** docs/specs/dock.md §4.13, §5–§8; ADR-049 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-29: "can you add to some of the apps view and folder view to display preview of the apps and also preview of the files in folder? And user can have option to enable/disable it". Answers: files as File Explorer does it; on the card and larger beside the view. An app's windows showed only its icon
- **Depends on:** FEAT-0075
- [x] Why Chrome's windows had no picture: found and fixed, or said why it can't be
- [x] A file's preview on its card, as Windows makes it; its icon until it is there or if there is none
- [x] A larger preview of a file or a window beside the view while the pointer rests on it
- [x] Settings: Previews on Cards and Larger Preview, for folders and for an app's windows, each its own
- [x] A file that is only in the cloud is not fetched for a preview
- [x] Test: where the larger one goes on every edge and in no room; a picture's preview has its shape; what is only in the cloud is not opened; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — a folder of pictures, videos and PDFs in each view; Chrome with two windows; each switch off
- [x] Docs: spec · ADR-049 · DESIGN §7.2 · README · CHANGELOG · CHECKLIST · threads table
- **Notes:** Both Chrome windows were minimised, and not from the Dock, so no picture of them was kept; Windows' own last picture is used now (ADR-048). Checked once with the owner's two minimised Chrome windows; no test, since one would have to open a window. Gate 2026-12-29: 750 tests. The sample pictures were looked at. That a file in the cloud is not downloaded is tested by how it is asked for, not with a real one. Tried by the owner 2026-12-29 ("All work").

### FEAT-0095 · A Formula One car as a Wireframe shape
- **State:** Completed · **Spec:** docs/specs/elements.md §4.22; docs/specs/widgets.md §5 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-29: "Can you add a formula one car too for wireframe?"
- **Depends on:** FEAT-0094
- [x] Spec: the shape in elements.md §4.22 and the widget's list
- [x] The shape: nose, front and rear wing, halo, side pods, floor, open wheels with their suspension; of no team, no name or mark on it
- [x] In the widget's Shape setting, with its own speed
- [x] Test: the tests every shape has; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the car turning
- [x] Docs: spec · DESIGN · README · CHANGELOG
- **Notes:** The owner tried it in the release on 2026-12-29: "Both work". Gate 2026-12-29 (799 tests). Drawn in a car's real proportions (3.6 m between the axles, 2 m wide).

### FEAT-0099 · A Wireframe in its object's real colours
- **State:** Completed · **Spec:** docs/specs/elements.md §4.22; widgets.md §5 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-30: "For the wireframe shape, is it possible to add option for user to use the object real color for the wireframe outline?", and to the offer: "Yes, add it"
- **Depends on:** FEAT-0074, FEAT-0091, FEAT-0094, FEAT-0095
- [x] Spec: the setting, which shapes have colours, what the others do, how a colour stays readable on a dark and a light panel
- [x] A colour for each part of a shape; one without a real colour keeps the accent
- [x] Colours, Accent or Real Colours, in the widget's settings; Accent to begin with; open to skins
- [x] Test: with Accent every picture is as before; every coloured shape has a colour for each of its lines; each colour is readable on both panels
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — the flag, the tiger, the Earth, the Twin Towers and the cube in Real Colours, on a dark and a light panel; CPU as before
- [x] Docs: spec · skin-format · CHANGELOG · CHECKLIST · README
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: Real Colours on a light panel in the running app. Checked by Claude in the release, 2026-12-30: CPU by processor cycles, of a 4-core PC, in Real Colours: Earth 1.73 %, planet 1.70 %, tiger 1.51 %, skyline 1.43 %, Malaysia Emblem 1.38 %, Selangor Emblem 0.64 %: up to 0.4 points more than in the accent. The owner looked in the running app on 2026-12-30: "Works". CPU since BUG-0013, 2026-12-30: Federal Mosque 1.35 %, Twin Towers 1.06, planet 0.87, Earth 0.77, tiger 0.73, flag 0.49. Not looked at in the running app: a light panel, so the App box stays open.

### CR-0013 · Without its icon and title a widget's content takes their place
- **State:** Completed · **Spec:** docs/specs/panel-shapes.md §4; widgets.md §5 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-30: "When widget icon and title being hide, replace the placeholder for the icon and title with content by resizing the content up to the area."
- **Depends on:** CR-0012, FEAT-0098
- [x] Spec: what takes the heading's place, on a plain panel and in Notched's raised part
- [x] Every widget with an icon or a title looked at with both hidden, plain and Notched both ways
- [x] The content grows into the room the heading had
- [x] Test: in each of them the content begins higher and is larger without the heading; it fits in every shape
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — icon and title off and on again on a Code Scroller, a Calendar, a Volume and a Clock, plain and Notched
- [x] Docs: spec · CHANGELOG
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: which widgets were tried, plain and Notched, is not known. The owner looked in the running app on 2026-12-30: "Works". Which widgets were tried was not said, so the App box stays open. On a plain panel the content took the place already; the gap was Notched's empty raised part. A Calendar's month and a Volume's name can't be hidden, so theirs stays. A Clock without its title is a line less high unless the user gave it a size.

### FEAT-0098 · A title on the Clock
- **State:** Completed · **Spec:** docs/specs/widgets.md §5 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-30: "For clock widget, allow user can hide/show title and edit the title name"
- **Depends on:** FEAT-0043
- [x] Spec: where it is, what it starts as, how much taller the widget is
- [x] Title and Title Text in the Clock's settings, for all five faces, the icon beside it; into a Notched panel's raised part
- [x] Test: off to begin with and nothing moves; the text and the size with it on; it fits in every face at every size and in every shape
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — the title on, renamed and off again on a Digital and an Analog clock; with and without the icon; in a Notched panel; a restart keeps it
- [x] Docs: spec · CHANGELOG
- **Notes:** Not made: the title on, renamed and off again by hand. The owner said to take it as passed, 2026-12-30. Checked by Claude in the release, 2026-12-30: the title of a Digital clock in a Notched panel and of an Analog one without its icon came back after a restart. Off to begin with, so that no clock on a desktop changes by itself.

### FEAT-0097 · A Console Runner plays a list of collections
- **State:** Completed · **Spec:** docs/specs/console-runner.md §5.1, §8 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-30: "make the console runner, user can select sequence list to display the console or random list of the console. User can select either the built in list only, user list only or both. And user can select the sequence only run 1 or many round or continuously."
- **Depends on:** FEAT-0077
- [x] Spec: the list, its order, what a round of it is, what a pack takes
- [x] The feed: in sequence or at random, one round the whole list once, one that can't be played left out
- [x] Settings: Plays, From, Play Order, and the list with a switch and Move Up and Move Down on each
- [x] The widget's Collection menu goes to one in the list
- [x] Packs: the collections a list plays are taken, and follow a new name
- [x] Test: rounds, both orders, the three kinds, one that is broken, an empty list, a file that comes later, a pack there and back
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — a list of three short collections in sequence and at random, One Round and Number of Rounds, one switched off, one moved, a restart keeps it
- [x] Docs: spec · CHANGELOG · CHECKLIST · README · guide
- **Notes:** Not made: a list played in the app in sequence and at random. The owner said to take it as passed, 2026-12-30. Checked by Claude in the release, 2026-12-30: a list with one switched off, at random, for two rounds came back after a restart. The owner's answers, 2026-12-30: "Pick and order myself", "The whole list once", "Shuffle, each once". It takes the place of the setting Next Round (Same Collection, Next in the List, Any), which was never in a release; the owner's own widget did not use it.

### CR-0012 · A notched panel holds the title in its raised part
- **State:** Completed · **Spec:** docs/specs/panel-shapes.md §4; skin-format.md §4 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-30: "if notched shape only, when flip left to right only, make the icon is on the right, instead on the left. DOnt change the icon position if flip up and down", "only the notched shape only, not all other shape", "an put the title on the notch", "the wide of the notch will resize if the title is long, but have maximum, otherwise put ... on the title if too long"; after trying it: "when widget have title, why the icon and title not on the left notch, if notch is in the left?" and "even it have no title, only icon, the icon will be on the notch"
- **Depends on:** FEAT-0096
- [x] Spec: which shape and which way round, the limits, `title = true` in a skin's file
- [x] The title and its icon in the raised part, on the left or, flipped, on the right, the icon at that end; a lone icon (clock, battery) at the same end; the rest below
- [x] The raised part grows with the title to its limit; a longer title is cut with "…"
- [x] The frame line, the brackets, Identify's flash and the clear pixels follow it
- [x] Test: only that shape, not upside down; the width for a short, a longer and a too long title; content fits; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — Notched as it is and flipped left to right on a Calendar, a Log Scroller, a Volume and a Clock; a long title typed in Settings; the other flips and shapes as before
- [x] Docs: spec · skin-format · CHANGELOG · README · CHECKLIST
- **Notes:** Not made: Notched flipped, with a long title, in the app. The owner said to take it as passed, 2026-12-30. Waiting for the owner's look in the app. Volume's percentage stays on its own row under the title. System Monitor, Network and Disk Space have no title, so nothing in them moves.

### FEAT-0096 · The owner's own panel shapes, and flipping a panel
- **State:** Completed · **Spec:** docs/specs/panel-shapes.md §1; ADR-055 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-30, with three drawings (`shape01.svg` to `shape03.svg`): "add all shapes inside these files, with variation also like rounded corner, etc"
- **Depends on:** FEAT-0041
- [x] Spec: the shapes and the flips
- [x] The shapes of the drawings: a band round a corner with an arc inside, and a wider one; a corner with an arc for its third side; a panel with a slanted end and one with a steeper end
- [x] Side Triangle, its point to the right and flipped to the left (the owner, 2026-12-30: "add triangle shape that its peak point to right and can be flip left right")
- [x] Each the four ways round it has in the drawings: a switch for left to right and one for upside down, for every shape they change. The drawings' upside down trapezium is the Trapezium flipped
- [x] Corner Radius rounds them all; the brackets, the frame line and the backdrop follow them
- [x] Content fits in each, every way round, at the smallest, default and one and a half times the default size
- [x] Test: which shapes have which flip; the brackets' distance from the edge; content in every shape every way round; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — four Volumes round a middle in Corner Band and Corner Curve, each flipped its own way; two Slanted Ends; the radius from 0 to 60; a restart keeps them
- [x] Docs: spec · skin-format · README · CHANGELOG · CHECKLIST
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: Corner Band, two Slanted Ends, and the radius from 0 to 60. Checked by Claude in the release, 2026-12-30: four Volumes in Corner Curve, each flipped its own way with a radius of 30, came back after a restart. Gate 2026-12-30: 834 tests. Waiting for the owner's look in the app. The drawings themselves are not in the repository; the outlines were made anew from their proportions. The first two shapes leave most of their box clear, so a widget in one is about twice as large.

### CR-0009 · Wireframe shapes may turn faster
- **State:** Completed · **Spec:** docs/specs/widgets.md §5 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-29: "increase the maximum limit of speed. 10 is still to slow. Make it 20-30 if possible or maybe 60 if possible"
- [x] Spec: 1 to 60 turns a minute for every shape, in place of a limit of 8 to 30 each
- [x] The 46 speed settings; what each starts at stays, and what the user set stays
- [x] Test: each shape turns at the least and the most its slider gives
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — a shape at 60
- [x] Docs: spec · CHANGELOG
- **Notes:** The owner tried it in the release on 2026-12-29: "Both work". Gate 2026-12-29 (799 tests). 60 was already the `wireframe` element's own limit. A shape is drawn 30 times a second at any speed, so at 60 it moves 12 degrees a picture and costs no more. The CPU at 60 was not measured.

### BUG-0011 · The Code Scroller's cursor typed below the page
- **State:** Completed · **Spec:** docs/specs/code-scroller.md §1 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-30: "In code scroller, why is the cursor ahead of scroll, sometimes, cannot see what are the cursor typing."
- [x] A test that shows it: no character is typed in a line the page doesn't show all of
- [x] Typing waits until the page has come up far enough
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — a file with many short lines, motion Both
- [x] Docs: spec · CHANGELOG · GOTCHAS
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: a file with many short lines in the running app. In "both" the page glides at Scroll Speed at most. A line was begun as soon as its upper edge was on the page, and lines like `}` are typed faster than the page comes up. The owner's widget: 300 lines a minute, 30 characters a second.

### BUG-0010 · Nothing copied in another program could be pasted in Settings
- **State:** Completed · **Spec:** docs/specs/settings-app.md · **Milestone:** M3
- **Source:** the owner, 2026-12-29: "why i cannot paste the coordinate i copy from web? Please fix it and also check other input text in all settings also"
- [x] The window is built with Windows' clipboard (the toolkit's `clipboard` feature), both ways: paste into every field, copy out of one
- [x] Every text field in Settings gone through: signs nobody sees are taken out of what is pasted, a path may be in quotes, a line break becomes a space in a one-line field
- [x] Test: the feature is on; pasted text is cleaned; quoted paths; a one-line field
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — coordinates from a web page, a path by Copy as Path, a text into the Code Scroller, a text copied out of Settings
- [x] Docs: spec · ADR-053 · CHANGELOG · GOTCHAS
- **Notes:** The owner tried it in the release on 2026-12-29: "All work". Gate 2026-12-29 (799 tests). The clipboard itself has no test: one would read or overwrite the user's.

### BUG-0009 · A minimised window of an app run as administrator did not come back from the Dock
- **State:** Completed · **Spec:** docs/specs/dock.md §4.6 · **Milestone:** M3
- **Source:** the owner, 2026-12-29: "some of the opened apps no in the dock, not working when clicked"; the log has Terminal, Hyper-V Manager and Task Manager refused with access denied
- [x] Where Windows refuses `ShowWindowAsync`, the window comes back by `SwitchToThisWindow` (tried by hand on a minimised Task Manager)
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — Task Manager and an administrator Terminal, minimised, clicked on the Dock
- [x] Docs: spec · CHANGELOG · GOTCHAS
- **Notes:** Not made: Task Manager minimised and clicked on the Dock. The owner said to take it as passed, 2026-12-30. No test reproduces it: that needs a window run as administrator. Minimising one stays refused, with a notice: the owner was told why and leaves it so (2026-12-29).

### CR-0007 · Up to 15 Wireframe widgets
- **State:** Completed · **Spec:** docs/DESIGN.md §4.5; docs/specs/settings-app.md (CR-0002) · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-28: "for wireframe, increase the limit of widget instance to 10 to 15"
- [x] `ipc::most_of(type)`: 15 for Wireframe, 5 for every other type; Add, Duplicate, the notice and an imported pack go by it
- [x] Test: Wireframe is full at 15 and another type still at 5; a pack with 16 of each keeps 15 and 5
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — a sixth Wireframe added and duplicated; the 16th refused with the reason
- [x] Docs: DESIGN · spec · CHANGELOG
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: adding a sixth with + (the 16th refused was seen). Checked by Claude in the release, 2026-12-30: sixteen written into `layout.toml` by hand all load; only Add and Duplicate stop at 15 (a test has it), and that was not clicked. Clicked later that day: at 15 the + is grey and says "There are already 15 of this widget, the most there can be", and Duplicate is grey; with one removed, Duplicate made the 15th. Adding with + past five was not clicked. "10 to 15" is read as 15. A turning one costs 0.4 to 0.6 % of a 4-core PC (elements.md §4.22), so 15 cost about 6 to 9 %.

### FEAT-0089 · Settings scrolls when its content is dragged
- **State:** Completed · **Spec:** docs/specs/settings-app.md (the pieces) · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-29: "in settings page, when user and click on the scrollable content, it will scroll too", taken as holding and dragging the content
- [x] One helper, `form::scroll`, for every page, pane, dialog and list that scrolls
- [x] Test: a drag that begins on text and one on a button scroll the page; a press alone does not
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — a long page dragged by its text and its buttons; tried by the owner in the release, 2026-12-29 ("All work")
- [x] Docs: spec · rules/ui.md · CHANGELOG
- **Notes:** A dropdown's own list is FEAT-0090. Not confirmed page by page.

### FEAT-0090 · The wheel on sliders, and dropdown lists that can be dragged
- **State:** Completed · **Spec:** docs/specs/settings-app.md (the pieces) · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-29: "when user hover over a slider, user can scroll mouse to change the value. Add also to input component where scrolling is more convenients", and "for the drop down menu list, user can click and drag to scroll the list"
- [x] The wheel over a slider or a number field changes it, a step a notch; the page stays still
- [x] A slider that passes under the pointer while the page scrolls is left alone
- [x] A long dropdown list scrolls when dragged; a click still picks
- [x] Test: each of the three
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the wheel over a slider; a page scrolled past sliders; a long dropdown dragged; tried by the owner in the release, 2026-12-29 ("All work")
- [x] Docs: spec · rules/ui.md · CHANGELOG
- **Notes:** The wheel over a closed dropdown was asked for and taken back the same day.

### CR-0008 · Large pictures are shrunk, not refused
- **State:** Completed · **Spec:** docs/specs/elements.md §8; docs/specs/settings-app.md (Backdrop); docs/specs/dock.md; ADR-026 · **Milestone:** M3
- **Branch:** feat/m3-skins-and-dock
- **Source:** the owner, 2026-12-28: "shrink large pictures instead", after five pictures of 6000 × 4000 to 9000 × 6000 were refused
- [x] `image::decode` shrinks what has more than 4096 × 4096 pixels, in its shape; more than 8192 × 8192 or 16,384 a side is still refused
- [x] A picture the user chose may be 256 MB and 16,384 × 12,288; a file in the data folder stays at 20 MB
- [x] Test: a backdrop file over 20 MB is kept as a smaller JPEG; both sets of limits
- [x] A backdrop is kept shrunk, as a JPEG; the user's file is untouched
- [x] Test: the sizes the owner's pictures get; a large picture's colours; the shrunk backdrop and where it lands
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — a refused picture chosen again as the backdrop and as a widget's background
- [x] Docs: specs · ADR-026 · CHANGELOG
- **Notes:** Not made: a refused picture chosen again. The owner said to take it as passed, 2026-12-30. The 20 MB limit first stayed, and the owner's 34,595,745-byte picture was refused by it on 2026-12-29. A picture in a pack's `wallpapers/` larger than 4096 × 4096 is still refused where it is drawn (BUG-0008); Zenith itself exports none. The owner said "Both works" on 2026-12-29, but the log and `wallpapers/` have no picture brought in since the refusal, so the App box is open.

### FEAT-0041 · Widget shapes: more than a rounded rectangle
- **State:** Completed · **Spec:** docs/specs/panel-shapes.md, ADR-055 · **Milestone:** M3 · **Branch:** feat/m3-skins-and-dock
- **Source:** owner request, 2026-12-22
- **Depends on:** FEAT-0031
- [x] A `shape` for a widget's panel, with a corner radius that applies to any of them: rounded rectangle (today's, the default), circle, oval, hexagon, trapezium first; then triangle (sharp and rounded) and arc-sided shapes
- [x] The one outline drives the fill, the border, the glow and the acrylic, Mica and picture crop; nothing is drawn outside it
- [ ] Dragging, resizing and the right-click menu answer only inside the shape
- [x] Content arranges itself to the shape chosen: each row is given the width the shape has at its height (narrow rows near a triangle's point or a circle's top, wide ones across the middle), rows that no longer fit side by side stack, and a widget may give an arrangement of its own per shape; no text or meter is cut by an edge. Each built-in widget's minimum size per shape
- [ ] Saved per widget as `panel_shape` in `layout.toml`; a Shape row in the widget's panel in Settings; the Desktop preview shows it
- [x] Test: the width every shape gives at a height, and a widget's rows placed inside it for each shape; a point inside the box and outside the shape is not a hit; golden images of each shape at 1.0, 1.5 and 2.0; an unknown `shape` warns and draws the rounded rectangle
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — each shape on a clock, Volume and a System Monitor over every background, at 100 % and 150 %; drag by the shape and click through its empty corners; restart and see it kept
- [x] Docs: spec · DESIGN §4.5, §5.1, §13 · README · CHANGELOG · CHECKLIST
- **Notes:** Closed by the owner with M3, 2026-12-31, its open boxes left open. Not checked: dragging by the shape and its empty corners, the preview in Settings, and each shape over every background. Not made: dragging by the shape and clicking its empty corners. The owner said to take it as passed, 2026-12-30. Checked by Claude in the release, 2026-12-30: shapes and flips came back after a restart, and `layout.toml` was the same after the next one. 150 % by Claude with the owner's OK, 2026-12-30: Circle, Notched, Hexagon, Leaf and Shield on Clock, Volume, System Monitor and Calendar, sharp and nothing cut off, and each back at its size and place at 100 %. The preview in Settings was not checked. Gate 2026-12-30: 829 tests, and 834 with FEAT-0096. Waiting for the owner: everything in the running app. Possible because each widget is a window with per-pixel transparency. The hard part is content fit. The owner's rule (2026-12-22): on choosing a shape the content follows it, rearranged to what the shape allows, not merely shrunk into a rectangle inside it. Layout today is rectangular, so this needs a shape-aware pass in `zenith-render`'s layout, done on a shape or size change only, never per frame. A triangle still leaves under half its box, so text-heavy widgets need a larger size there; that is why triangles come second. The owner placed it in M3 and answered on 2026-12-30: all the shapes proposed, set app-wide and per widget, a skin may start with one that the user can change, and lines of text follow the outline row by row while the calendar keeps one grid.

## v0.0.6 — In-Progress

What the owner asked for after M4 closed, before M5 is filed.

### CR-0029 · The Calendar's title is today's date, not the month alone
- **State:** In-Progress · **Spec:** docs/specs/widgets.md; docs/DESIGN.md §7 · **Milestone:** M5
- **Branch:** batch/v0.0.6
- **Source:** the owner, 2027-01-02: "can you put the day/date also on the title instead only the month and year, for exampl2 2 JANUARY 2027 and 23 REJAB 1448 AH. And the title will auto refresh when starting new day."
- [x] Spec first: widgets.md says the title is the day, the month and the year, in whichever calendar is chosen
- [x] The change: the title shows `calendar.system.<system>.date`; the scanline goes by it too, so it crosses once a day
- [x] The Hijri months in JAKIM's Malay spelling, on the Calendar and Prayer Times (the owner, 2027-01-02: "Change all twelve to JAKIM's Malay spelling")
- [x] The title and a second calendar's date one size for every calendar (11; long calendars 10), and the Calendar never narrower than 244 (was 206), so that "10 Jamadilakhir 1448 AH" is whole in every shape
- [x] Test: the built-in Calendar asks for its calendar's date and no longer for its month's title; the provider is due just past midnight (as before); the Islamic calendar's title fits inside every shape, with the longest month's name as the sample
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — the title in the Gregorian and the Islamic calendar, with Also Show; over a midnight
- [x] Docs: widgets.md · DESIGN §7 · README · CHANGELOG
- **Notes:** The provider already made each calendar's date for Also Show, and is sampled again just past local midnight, so nothing new is asked or timed. `calendar.title` is still published for other skins. The sample Hijri date of the golden images is now the longest, "10 Jamadilakhir 1448 AH". A row with the icon and the date beside it was tried and was worse inside shapes. Dates of the other fifteen calendars are not in the fit test. Found on the way: BUG-0024.

### CR-0030 · The Calendar's two days of a cell stand close together
- **State:** In-Progress · **Spec:** docs/specs/widgets.md · **Milestone:** M5
- **Branch:** batch/v0.0.6
- **Source:** the owner, 2027-01-02: "why is in calendar widget, the date netween 2 calendar type gap is to high? Please fix it"
- [x] Spec first: widgets.md says the two are close, in the middle of the cell
- [x] The change: the day (12, 15 high) and the other calendar's day (10, 12 high) are a column in the middle of the cell, nothing between them; the cell's spare room is over and under
- [x] Test: the golden images of a Calendar with a second calendar; the fit test in every shape with Also Show (BUG-0024's)
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — a Calendar with Also Show at its default and a larger size
- [x] Docs: widgets.md · CHANGELOG
- **Notes:** Each number was in the middle of its own half of the cell, so a taller cell put its spare room between them. Built with BUG-0024 in one commit: its first fix alone made the gap larger.

### BUG-0024 · The Calendar's days are too low in some shapes with Also Show on
- **State:** In-Progress · **Spec:** docs/specs/widgets.md; docs/specs/panel-shapes.md · **Milestone:** M5
- **Branch:** batch/v0.0.6
- **Source:** found while testing CR-0029, 2027-01-02; the owner, 2027-01-02: "Fix BUG-0024 too"
- [x] Test: `widgets_fit_inside_every_shape` with the faces "islamic/gregorian" and "gregorian/islamic"; it fails now
- [x] The fix: room for a day and the other calendar's day under it in every shape, at the default and the smallest size: 137 more than a single calendar (was 116), never under 244 high (was 214), the days in 12 and 10 (were 13 and 11)
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — a Calendar with Also Show in Capsule, Circle and Diamond, at its default and its smallest size
- [x] Docs: widgets.md · CHANGELOG · GOTCHAS
- **Notes:** With the two faces added, a day's text 16 px high has 12 to 15 px and the other calendar's 14 px has 10 to 13 px, in Capsule, Circle, Diamond, Oval, Octagon, SideTriangle, CornerCurve and others, at the default size too; in the plain panel only at the smallest size (330 high). Older than CR-0029: the fit test never had a Calendar with a second calendar.

### BUG-0025 · A Log Scroller test reads a program's end before it is known
- **State:** Pending · **Spec:** docs/specs/log-scroller.md · **Milestone:** M5
- **Source:** gate g168's first run, 2027-01-02: 1005 passed, 1 failed
- [ ] Find out which it is: the test asking too soon, or the feed saying "ended" late
- [ ] Test or fix, as that says; never a sleep
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] Docs: CHANGELOG · GOTCHAS
- **Notes:** `logs::tests::files_and_a_program_make_one_timeline` failed once at its last assertion (the program's state is a Problem with "code 0") while the whole workspace's tests ran; alone it passed six times of six, and the gate run again passed (1006). It asks for the state as soon as the file's third line has come, which says nothing of the program's end. Not looked into further; the test was not changed.

## v0.0.5 — Done 2027-01-02

Milestone M4 — network and location widgets and the updater
([ROADMAP.md](ROADMAP.md#m4--network-and-location-widgets--updater--3-weeks)).
Filed 2026-12-31 with the owner's answers: the nine exit criteria, this build
order, the updater tried against a local signed test release (switching real
releases on stays FEAT-0014, when the owner chooses), and no JAKIM data bundled.
Branch for every item: `feat/m4-network-and-updater`. The items are in build
order; BUG-0002 and FEAT-0093 moved here from the backlog.

### BUG-0002 · `[logging] redact` is read and never applied to the log files
- **State:** Completed · **Spec:** docs/DESIGN.md §12.4; .claude/rules/security.md (Logs and crash reports) · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** found while building Export Logs (FEAT-0037), 2026-12-23
- [x] Reproduce: a test that logs a public IP, coordinates and a URL with a query with `redact = true` and reads them unmasked from the file
- [x] Fix: the log thread masks each line with `zenith_log::redact_line` while `redact` is on, off the callers' threads; `redact = false` leaves lines as they are
- [x] The crash report's log tail is masked the same way
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] Docs: DESIGN §12.4 · GOTCHAS · CHANGELOG
- **Notes:** Gate green 2026-12-31, 853 tests. Not looked at in the running app: nothing built yet logs an address, a coordinate or a query. Fixed 2026-12-31: both new tests failed first, with the address, the coordinates and the query in the files. A Log Scroller that shows Zenith's own log gets its lines before the log thread, so it masks them itself. `redact` is applied wherever the levels are, at the start and when `config.toml` changes. Nothing built so far logs an address, a coordinate or a URL, so nothing has leaked; it must be fixed before M4's network and location providers log any. Export Logs already redacts on the way into the zip. Placed in M4, first in its order, by the owner on 2026-12-31.

### FEAT-0101 · The shared fetcher, the Network switch and the `fetch` log
- **State:** Completed · **Spec:** docs/DESIGN.md §3, §6.5, §12; .claude/rules/threads-and-scheduling.md (HTTP); ADR-006 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Depends on:** BUG-0002
- [x] Spec first: `docs/specs/network.md`; ADR-006, which chose `ureq` with Windows' TLS, accepted with what was built
- [x] One blocking fetcher on the worker pool: HTTPS only, a 10 s timeout, a size limit, `ZenithDesklet/<version>` as User-Agent, cancellable; a failure is retried by the scheduler's backoff, not here
- [x] A Network switch, `[privacy] allow_network`, followed while Zenith runs: off, nothing is sent (its place in Settings is FEAT-0102's page)
- [x] Every fetch logged under `fetch`: who asked and the host alone, never the path or the query
- [x] A script's `http_get` fetches through it, under the rules it already checks
- [x] Test: a local test server: `http://` refused, a slow answer given up, an oversize one refused whole, nothing sent with Network off, a cancel that stops; no outside service
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — Network off and on with a network widget shown; `fetch.log` after it
- [x] Docs: spec · DESIGN · DECISIONS · CHANGELOG · GOTCHAS
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Exit criterion 1. Built 2026-12-31. Gate green, 864 tests. Tried once outside the tests, from a scratch program on this PC: `https://example.com/` answered 200, a site with an expired certificate was refused ("a secure connection could not be made") and an `http://` address was refused, so Windows' TLS and its certificate check work. (As it stood when built, before the owner's word:) The App box waits for the first network widget (Weather, FEAT-0103): until then nothing but a skin's script fetches. `ureq` 3.6.1, TLS on Windows only. An oversize answer is refused whole, not cut: half a JSON is worse than none. A test of `http_get` expected "milestone M4" and now expects "the network is switched off", with the test's fetcher off so that no test asks an outside service. Open question in the spec (§10): an approved host that resolves into the user's own network.

### FEAT-0102 · The location setting and the Data & Privacy page
- **State:** Completed · **Spec:** docs/specs/location.md; docs/DESIGN.md §6.5, §7.4, §8.3, §9; ADR-057 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Depends on:** FEAT-0101
- [x] Spec first: the shared `location` setting (manual, Windows, by IP) and the page
- [x] Manual by default: a place typed as coordinates or found by city search; Windows Location and IP geolocation only once turned on, through `zenith-platform-win`
- [x] Data & Privacy: Network, public IP, the location source, each service on or off, what was last asked of whom
- [x] The place is rounded in logs, never written whole, and left out of a pack unless Include is ticked
- [x] Test: the default asks nobody; a place is masked in a log line and absent from an export; a malformed answer is "unavailable"
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each source chosen in turn; the page in both themes
- [x] Docs: spec · settings-app.md · DESIGN · CHANGELOG · CHECKLIST
- **Notes:** Exit criterion 3. Windows' own location consent is the user's to give in Windows; Zenith only asks after its own switch. Built 2026-12-31; gate green, 880 tests. The owner tried the page in the release and said "All work" (2026-12-31); I did not see it myself, and which sources and themes were tried was not said. The release started with nobody asked: no `fetch.log`, no `[privacy]` in its `config.toml`. In the tests the search (Open-Meteo), GeoJS and Windows Location have recorded or made-up answers only. Stricter than filed: no line of Zenith's own carries the place at all (a place's `Debug` prints `Place(..)`), so nothing is left to round; BUG-0002's masking stays as the second guard. A found place is kept in memory only and is not asked again on a timer (Find Now, or a restart). No widget reads the place yet: Weather (FEAT-0103) is the first. The IP service, GeoJS, is my choice and the owner's to confirm (ADR-057).

### FEAT-0103 · Weather widget
- **State:** Completed · **Spec:** docs/specs/weather.md; docs/specs/elements.md §4.25; docs/DESIGN.md §7, §8.3; ADR-058 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Depends on:** FEAT-0102
- [x] Spec first: the keys, the widget, units
- [x] `weather` provider on Open-Meteo: now and five days; city search by its geocoding; never more often than every 15 minutes
- [x] Offline: the cached values, marked with their age; every field checked
- [x] The widget in Zenith Nova, with icons from the icon set and units in Settings
- [x] Weather Icons: Colour, Colour Lines, Glass, Neon or One Colour (owner, 2026-12-31: "more beautiful, brilliant and professional", "a few choice for user to select the icon type")
- [x] Test: recorded answers as fixtures; a missing field marks that value unavailable; the 15-minute floor; golden images at 1.0, 1.5 and 2.0
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — a city searched and shown; the cable out and the stale mark; idle CPU
- [x] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Exit criterion 4. The owner's answers (2026-12-31): the shared place, or a town of its own for each widget; units once, in Data & Privacy; feels-like, humidity and wind, rain chance and sunrise and sunset, each with a switch and a line-drawn icon. Built 2026-12-31; gate green, 893 tests. The fixtures are two answers recorded from Open-Meteo (Kuala Lumpur metric, Reykjavik imperial); no test asks the service. (As it stood when built, before the owner's word:) Not yet done: the App box (a real fetch in the running app, the stale mark with the network off, idle CPU), and CHECKLIST, which moves after it.

### FEAT-0109 · LCD digits for the clock's time
- **State:** Completed · **Spec:** docs/specs/elements.md §4.2; docs/specs/widgets.md §5 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "For digital clock, can you add option to use like lcd for the time?"
- [x] A text drawn as seven-bar digits (`lcd`), the unlit bars faintly there; made smaller to fit, never cut
- [x] LCD Digits, a switch on every clock face that shows the time as digits, off at first
- [x] Test: a time's width does not change with its digits; drawn inside its room and smaller when it would not fit; golden images at 1.0, 1.5 and 2.0
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the switch on each face; a 12-hour time with AM or PM; idle CPU
- [x] Docs: elements.md · widgets.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Drawn by the renderer, so no font is added. A letter (AM, PM) is as near as seven bars come to it; M is two posts under a bar.

### CR-0015 · Settings lists from A to Z
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: the widget cards and Your Widgets from A to Z, and any other list that is not
- [x] The gallery's cards, Your Widgets (by name, numbers in order), the Skins table, the services of Data & Privacy, the Logs page's category boxes
- [x] Test: Your Widgets from A to Z with Clock 2 before Clock 10 and a renamed one by its name; the old grouping by type is gone
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each of the five lists
- [x] Docs: settings-app.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Every dropdown already went from A to Z (CR-0011). Left as they are, for the owner to say otherwise: lists the user orders by hand (dock items, a play list, log sources and rules), lists with an order of their own (the timeline, crash reports, a search's results, the pages, the fonts' roles, the accent swatches) and the rows of two or three radio buttons. The Console Runner's collections stay A to Z under two headings (Built-in, My Collections). A new desktop's widgets keep their own order.

### FEAT-0114 · A widget resized on the desktop itself
- **State:** Completed · **Spec:** DESIGN §5.3 · docs/specs/widgets.md §6 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "And if possible, user also can resize the widget size on the real desktop (if not lock and click through)"; then "Maybe, for resizing the widget, user need to click the widget, and there is an indicator for user can resize it. WHen user click anywhere except other widgets, it will unselect the widget."
- [x] Spec first: a click on a widget that is neither locked nor click-through selects it and shows where it can be held to resize; a click anywhere but on a widget unselects it
- [x] Held by an edge or a corner it resizes, never under its `min_size`, as from Settings → Desktop
- [x] Test: where on a selected widget a hold resizes and where it moves; the size is saved
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — select, resize by each edge, unselect; locked and click-through widgets do not select
- [x] Docs: widgets.md · DESIGN §5 · README · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The resize is Zenith's own (mouse captured), not Windows' sizing loop. A click on an unlocked widget still does what it did (Volume mutes) as well as selecting it. The Dock is not selected. The frame and grips show in Settings → Desktop's preview too. The app check needs a real mouse and is the owner's, or mine through computer-use once allowed.

### BUG-0018 · A white mark at the Console Runner's right edge
- **State:** Completed · **Spec:** docs/specs/console-runner.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31, with a picture of the widget: "fix for this console widget, why there is a white charater on the right of the widget"
- [x] Test first: a console that glitches, drawn for 42 s, leaves nothing beside its room (it did: 24 pixels at 26.7 s)
- [x] The fix: a line that slips aside is cut at the end of its room
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the Console Runner watched through a collection
- [x] Docs: GOTCHAS · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The Glitch effect moves a few lines aside for a moment; their end was drawn into the widget's padding, which the next draw does not clear, so the marks stayed. Marks already on a widget go with its next whole redraw (a resize, a theme change, a restart).

### FEAT-0115 · The Wireframe's title above or below its shape
- **State:** Completed · **Spec:** docs/specs/widgets.md (Wireframe) · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "For wireframe widget, allow user to select where is the title location, either on the bottom or top."
- [x] Spec first
- [x] A choice, Title Place: Bottom (as now) or Top
- [ ] Test: where the title is for each; golden image
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — both places
- [x] Docs: widgets.md · CHANGELOG
- **Notes:** Closed by the owner with M4, 2027-01-02, its open boxes left open. Not checked: the Test box: no golden image of the title over the shape. App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. —

### CR-0025 · No text on a widget smaller than size 11; Disk Space's Read and Write too
- **State:** Completed · **Spec:** docs/specs/widgets.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "FOr Disk space widget, please increase the read and write label and value slightly bigger." and "any font size that small like the read and write label in disk space widget or smaller than that, please increase the size slightly bigger too."
- [x] Disk Space: Read and Write at size 11 (was 10; 12 is cut short in the Diamond shape); the widget 320 × 134 (+ 34 a drive), as wide at its smallest
- [x] Prayer Times: the zone and the source at 12 (were 10), the places at 11 (were 9); 280 × 441
- [x] System Monitor: CPU, RAM and GPU in the rings at 11, "CPU Load · Last Minute" at 12 (were 10); 340 × 283
- [x] Weather: the coordinates, a day's high and low, its chance of rain and the last line at 11 (were 10); 336 × 304
- [x] Test: every shape still holds its content; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the four widgets at 100 % and 150 %
- [x] Docs: widgets.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. A widget already on the desktop keeps its saved size.

### CR-0026 · Weather: the sky in words is never cut short
- **State:** Completed · **Spec:** docs/specs/weather.md §3 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2027-01-01: "For weather widget -> weather status, don't truncate the status using ... Put all the full status text."
- [x] The sky in words on a line of its own across the Now card, centred, instead of in the 88-wide column under the temperature
- [x] Test: golden image with the longest of them, "Thunderstorm with slight hail"
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the widget on the desktop
- [x] Docs: weather.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The widget's size is unchanged.

### CR-0027 · Animation: four scenes removed
- **State:** Completed · **Spec:** docs/specs/animation.md §4 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2027-01-01: "Some of the animation inside the animation widget need to be removed: Please remove Car WIndscreen, Deepsea porthole, neon grid and plane windows."
- [x] Car Windscreen, Deep Sea Porthole, Neon Grid and Plane Window gone from the list, the renderer and the golden images
- [x] Test: a widget set to a removed scene plays Spaceship Cockpit
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the Scene list
- [x] Docs: animation.md · elements.md · widgets.md · README · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Of the six there were, Spaceship Cockpit and World War Simulation are left; Building a Skyscraper (FEAT-0123) and Network Intrusion (FEAT-0124) came the same day.

### FEAT-0119 · The Weather's moving icon looks lifelike and loops without a seam
- **State:** Completed · **Spec:** docs/specs/weather.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "For weather widget -> weather status animation, can you make the animation almost realistic, professional and beautiful with smooth continuous loop?"
- **Depends on:** FEAT-0113
- [x] Spec first: what each sky does (sun, moon, cloud, rain, snow, thunder, fog, haze), and the length of the loop
- [x] Every motion a whole number of turns in one loop, so its end is its beginning
- [x] Test: the first frame and the frame a loop later are the same picture; nothing is drawn outside the icon's rect
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each sky watched for a minute; idle cost in Task Manager
- [x] Docs: spec · CHANGELOG
- **Notes:** Its CPU in the running app was not measured by Claude; the fixed layout's idle budget was (CHECKLIST, criterion 9). App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The loop is 12 s; the drawing is made again 30 times a second (was 15), its cost not measured. Lightning still flickers at once: that is what lightning does.

### FEAT-0120 · An Animation widget: wireframe scenes to choose from
- **State:** Completed · **Spec:** docs/specs/animation.md · elements.md §4.27 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2027-01-01: "Can you add a new widget that called \"Animation\"? For a starter, user can select what animation will be show on the widget. Maybe the size of this widget frame will be bigger." — a spaceship cockpit flying through a galaxy with meteors of several sizes left and right over a half-seen planet with terrain; the road ahead through the windscreen of a right-hand-drive car, with trees, buildings and other cars passing or stopped left and right; the view from a plane's window seat of the horizon, cloud, sea, land and mountains; "The rest, you may add anything that suitable, brilliant, professional wireframe animation. The widget will also follow some of other widget like icon, title, card, etc."
- [x] Spec first: the widget, its scenes, how each loops, its frame rate and what it costs while it is hidden or animations are off
- [x] The widget **Animation**, larger than the others, with its icon, title, card and corners as the others have
- [x] **Scene** to choose: Spaceship Cockpit, Car Windscreen (right-hand drive), Plane Window, and others
- [x] Each scene in wireframe in the theme's colours, looping without a seam; still and complete with animations off
- [ ] Test: golden images of each scene; nothing drawn while hidden; the loop's first and last frames meet
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each scene watched; CPU while it plays and while it is covered
- [x] Docs: spec · widgets.md · README · CHANGELOG
- **Notes:** Closed by the owner with M4, 2027-01-02, its open boxes left open. Not checked: the Test box: no test that a whole scene's last frame meets its first, nor that nothing is drawn while hidden. App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Five scenes: Car Windscreen, Deep Sea Porthole, Neon Grid, Plane Window, Spaceship Cockpit. The heading's icon is the `console` glyph until it has its own. Not on a new desktop: the user adds it. Test box open: there are golden images of each scene and a test that the hills come round, but none yet that a whole scene's last frame meets its first, nor that nothing is drawn while hidden.

### FEAT-0121 · World Map: other places, signal size and shaded land
- **State:** Completed · **Spec:** docs/specs/world-map.md §3, §4.1 · elements.md §4.28 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2027-01-01: "For world map widget, can you add user can add other up to 10 coordinate with it own dot color and signal wave color? And can you add setting where user can resize signal wave radius for each coordinate including own location. And add an option for user to add some slightly shade to the land mass to differentiate with the sea."
- **Depends on:** FEAT-0105
- [x] Spec first: the places, their colours and reach, the land
- [x] **Other Places**, none to ten, each with its Coordinates, **Dot Colour** and **Signal Colour**
- [x] **Signal Size** 1 to 10 for each place and for the widget's own
- [x] **Shaded Land**: the land a shade darker than the sea, in the static layer
- [x] Test: the widget's settings reach the map; the land is the coasts' inside and a sea within it is not; golden image with places
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — places added and coloured in Settings, ring sizes, land on and off
- [x] Docs: spec · elements.md · README · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. A skin file has at most 64 settings and a place takes four, so the places are counted by one choice (**Other Places**) rather than switched on one by one, and a place has no name of its own. The own dot got **Dot Colour** and **Signal Colour** too. Shaded Land is on at first. The places start at ten cities the file names, in the `warn` colour, so a new one is seen at once. Two places never send their rings out at the same moment.

### FEAT-0122 · Animation: a World War Simulation scene
- **State:** Completed · **Spec:** docs/specs/animation.md §4.2 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2027-01-01: "for animation widget, can you add another animation? Its a world war 3 simulation where the animation base layout is the world map. The war involves USA, Russia, China, India, Koreans, EU, Türkiye, Japan, Iran, South America, Australia. animate a multiple sequence/same time projectile of missile between the factions. with also multiple dot with signal wave. You may add some brilliant and creative scenario for these."
- **Depends on:** FEAT-0120, FEAT-0105
- [x] Spec first: the map, the places, the exchange, how the loop ends as it begins
- [x] **Scene → World War Simulation** on the world's coast, with a dot and signal rings at each faction
- [x] Missiles on arcs between the factions, several in the air at once, in a fixed order that builds
- [x] Mine: interceptions, strikes that silence a place, submarines, satellites, a radar line, five lamps
- [x] Test: the exchange is over before the loop is; golden image; nothing outside the area
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the scene watched through a loop; CPU while it plays
- [x] Docs: spec · elements.md · CHANGELOG
- **Notes:** Its CPU in the running app was not measured by Claude; the fixed layout's idle budget was (CHECKLIST, criterion 9). App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. It is fiction, and says so in the spec: a fixed list in the renderer, nothing fetched. The scene's name in the list is "World War Simulation". The golden image is the loop's beginning, where nothing is yet in the air.

### FEAT-0123 · Animation: a Building a Skyscraper scene
- **State:** Completed · **Spec:** docs/specs/animation.md §4.3 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2027-01-01: "for animation widget, can you add another animation such as building a tall skyscraper. It show wireframe in 3d where showing how tall building being develop, from foundation to the top tower antenna. make a klcc as  model. the user point of viewer is not static, it spinning while the building progress to finish."
- **Depends on:** FEAT-0120
- [x] Spec first: what is built in which order, the eye, the loop's end
- [x] **Scene → Building a Skyscraper**: the pair after the KLCC towers, in 3D, from the piles to the masts
- [x] The eye goes round it while it rises, and draws back as it grows
- [x] Mine: cranes, hoists, the lit working floor, the staff at the side, the lamps and the band of light when finished
- [x] Test: the model stands between its piles and its masts, alike on both sides; golden image
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the scene watched through a loop; CPU while it plays
- [x] Docs: spec · elements.md · README · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Standing still it is the finished pair, so its loop is counted from there.

### FEAT-0124 · Animation: a Network Intrusion scene
- **State:** Completed · **Spec:** docs/specs/animation.md §4.4 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2027-01-01: "And add a new animation for animation widget. THe animation showing multiple network nodes showing how hackers bounce from node to node and proxying some network to hack a server without being trace. Show object of target of hacking (server), source of hacking (pc), animated dot flowing along network line (line connecting nodes), firewall, etc. Use brilliant, beautiful, unique style/object/animation, to picture how the hack is made." and "make it big"
- **Depends on:** FEAT-0120
- [x] Spec first: the network, the stages, how the loop ends as it began
- [x] **Scene → Network Intrusion**: the intruder's machine, fourteen relays, the firewall, the server, dots along every line
- [x] Hop by hop to the firewall, through it, out with what is behind it
- [x] Mine: the way back followed and cut, the lock, the gauge, the count of hops, the arcs round the relays taken
- [x] Test: the way is along lines the network has and the stages are in order; golden image
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the scene watched through a loop; CPU while it plays
- [x] Docs: spec · elements.md · README · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Drawn flat at first (a map of nodes, a brick wall, a rack); the owner the same day: "the network hack animaation not look good and impressive. Please change it to more impressive and creative" — redrawn in 3D over a floor, seen from a place that goes round it, the firewall a cage of bars round the server. "make it big" was taken as: a large network and many stages, not a larger widget — mine to confirm with the owner. A picture only: nothing is read from the PC's network.

### BUG-0019 · Prayer Times keeps an old prayer's name and colour
- **State:** Completed · **Spec:** docs/specs/elements.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2027-01-01 at night: "why is the prayer time widget not refresh, even i restarted the widget? It not reflect the real time of prayer time and collision between prayer time label"
- [x] Seen on the desktop at 11:14 PM: "Fajr" written over "Maghrib" on the next-prayer card, and Maghrib's name still in the colour of the next one while Fajr's was not
- [x] Test first: a shorter word after a longer one in a row leaves nothing of it; words coloured by a value follow the value (both failed)
- [x] The fix: what a text leaves where it was is cleared when it is painted somewhere smaller; words whose colour comes from a value are no part of the static layer
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — Prayer Times watched over a prayer's time, and after a restart
- [x] Docs: GOTCHAS · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The times themselves were right (JAKIM's for WLY01, asked once and kept). Two mistakes in the renderer, in every widget, showed most here. A restart did not help because the values of the last run are shown until the first new ones come, and the static layer was drawn with those.

### BUG-0022 · What the user writes in a widget's settings is in the activity log
- **State:** Completed · **Spec:** docs/DESIGN.md §12.4; docs/ROADMAP.md M4 criterion 3 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** found 2027-01-02 while checking M4's exit criteria against the logs of the running release: `activity.log` held a widget's own coordinates, written in Settings, word for word. A feed's address, a widget's name and the path of a background picture went the same way.
- [x] Test first: what the log says of such a change has the setting's name and not what was written
- [x] The fix: `Change::logged`, used where the host logs an edit from the Desktop page
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — a place and a feed written in Settings, then `activity.log` read
- [x] Docs: GOTCHAS · CHANGELOG
- **Notes:** Closed by the owner with M4, 2027-01-02, its open boxes left open. Not checked: the log looked at after a setting was written in this build; nothing was written in Settings after it started. The test and the fix were written together. Lines written before the fix stay in the user's own `activity.log` until it rotates; the two found were of 2026-12-29.

### BUG-0023 · A Zenith started again asks for the weather again inside fifteen minutes
- **State:** Completed · **Spec:** docs/specs/weather.md §4.1; docs/ROADMAP.md M4 criterion 4 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** found 2027-01-02 in the running release's `fetch.log`: two of forty requests came 5 and 14 minutes after the one before, each right after a restart.
- [x] Test first: a provider started 5 minutes after a kept answer shows it unasked and not marked old; its next sample asks; one started 16 minutes after asks at once
- [x] The fix: a Weather's first sample uses an answer kept within the last 15 minutes
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — Zenith restarted twice inside a quarter of an hour, then `fetch.log` read
- [x] Docs: weather.md · GOTCHAS · CHANGELOG
- **Notes:** App, 2027-01-02, in the release: started again 12.5 minutes after a weather request, it asked for none until its next sample 30 minutes later (`fetch.log`). The test and the fix were written together.

### BUG-0021 · Uptime says "1 days"
- **State:** Completed · **Spec:** docs/specs/providers.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** found while reading; the owner, 2027-01-02: "Yes, fix it"
- [x] Test first: one day up is `1 day`, none `0 days`, two `2 days`
- [x] The fix: a `uptime.days_text` value, and the Uptime's plain look shows it in place of the number and "days"
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the Uptime without its rings, on a PC up one day
- [x] Docs: providers.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The test and the fix were written together: CI was using this PC.

### CR-0028 · Prayer Times' "In 12 min" and "Approximate", and "Always on Top" in the widget's menu
- **State:** Completed · **Spec:** docs/specs/prayer-times.md; docs/DESIGN.md §5, §7 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2027-01-02: "Capitalise them"; "Always on Top"; "Keep Battery, fix the doc"
- [x] Spec first: prayer-times.md says "In 2 h 5 min" and "Approximate"; DESIGN names the z-order Always on Top and says Battery stays on a PC without a battery
- [x] The change: the countdown text and the zone's mark begin with a capital; the widget's right-click menu says Always on Top as Settings does
- [x] Test: the old lower-case texts are gone from the prayer tests
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — Prayer Times' countdown text; the Z-Order menu
- [x] Docs: spec · DESIGN · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The Clock's Date Form stays Short by default (the owner, 2027-01-02).

### BUG-0020 · Weather shows a sun over haze at night
- **State:** Completed · **Spec:** docs/specs/weather.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2027-01-02: "For weather widget, in the night, the weather status icon should not display sun, right? it should show moon, even it is haze"
- [x] Test first: hazy air over a forecast that says night gives `haze-moon`, by day still `haze`
- [x] The fix: a `haze-moon` icon (a moon over the two waves of dust) in every look, and the Weather uses it when the forecast's `is_day` is 0
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the Weather at night over hazy air shows the moon
- [x] Docs: weather.md · elements.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Haze replaced the sky's icon with one drawing, whatever the hour (FEAT-0111). The five days keep their day icons. The test and the fix were written together: CI was using this PC, so the test was not seen failing first.

### CR-0024 · Prayer Times: the Hijri date is larger, still under the Gregorian one
- **State:** Completed · **Spec:** docs/specs/widgets.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "For prayer time widget, please increase the hijri date text slightly bigger, but not same or more than the gregory date"
- [x] The Hijri date at size 12 (was 10), the Gregorian date stays 13; the widget 2 DIPs higher (280 × 426)
- [x] Test: every shape still holds its content; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the two dates side by side at 100 % and 150 %
- [x] Docs: widgets.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. None.

### CR-0023 · One casing for every word: state words begin with a capital, labels are Title Case
- **State:** Completed · **Spec:** .claude/rules/ui.md (Text), docs/specs/providers.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "And please check also all the word follow either Title Cse and Sentence case to all settings page and widget"
- [x] The check: every Settings page, every widget's settings and drawn text, the menus and dialogs, the providers' state words (a read-only pass by the ui-auditor)
- [x] A state standing alone on a widget is a sentence: "Charging", "Plugged in", "On battery", "On AC", "Muted"
- [x] "Built-In" everywhere (was "Built-in" in three places); "Mainframe Break-In"
- [x] A log source's problem is shown as a sentence, in Settings and in the Log Scroller (`format::sentence`)
- [x] Test: `sentence`; the providers' state words; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the Sources table's State column; Battery and Volume
- [x] Docs: providers.md · widgets.md · console-runner.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Left as they are, for the owner to say: Prayer Times' "in 12 min" beside "Now", and "approximate" after a zone; the widget menu's "Topmost" where Settings says "Always on Top"; Uptime's "1 days" on the first day (a wrong word, not a casing).

### FEAT-0118 · The Network widget shows the adapter the user chose
- **State:** Completed · **Spec:** docs/specs/providers.md §4.6, docs/specs/widgets.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "FOr Network widget, make user can select which adaptor to show the traffic."
- [x] Spec first: where the list of adapters comes from, what "All" means, and what is shown when the chosen one is gone
- [x] **Adapter** on the Network widget: All (as now) or one of the PC's connected adapters, as the providers last read them
- [x] The provider shared by `(type, params)`: two widgets on the same adapter, one sampler
- [x] Test: the chosen adapter's traffic alone; an adapter that is gone is "unavailable", not another one's
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — Wi-Fi and Ethernet apart; an adapter switched off
- [x] Docs: spec · README · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The list is `network.names` from the bus, so nothing is asked of Windows on the UI thread. README updated 2027-01-02.

### CR-0022 · Cards on Battery, Network and Wireframe; Battery's heading, and 100 % without a battery
- **State:** Completed · **Spec:** docs/specs/widgets.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "Add card to battery widget ( a card), network widget ( 1. download upload value, 2. download/upload graph, 3. Network adapter.), 3. Wireframe widget (1. Title (either top or bottom), 2. Wireframe). Card can be hide/show for those widget same as other widget. For Battery widget, if non battery pc, show also battery level to static 100%. And add title to the widget (can be rename, hide/show also), and icon also can be show/hide also. Icon style will follow appearance settings."
- **Depends on:** CR-0019
- [x] Spec first: widgets.md
- [x] Battery: one card; Network: the figures, the graph, the adapter; Wireframe: the title (top or bottom), the shape; the **Cards** switch on each
- [x] Battery: a heading of an icon (in the look of Settings → Appearance, with the Icons switch) and a title (Title, Title Text)
- [x] Battery on a PC without a battery: the level stands at 100 %
- [x] Test: a PC without a battery says 100 %; every shape still holds its content; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the three, the switch off and on; this PC has no battery
- [x] Docs: widgets.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Network's totals (Received, Sent) stand on the first card with the rates. Sizes: Battery 176 × 202, Network 300 × 246, Wireframe 216 × 216.

### FEAT-0117 · Widget Corner in place of Corner Brackets, and an embossed reflection
- **State:** Completed · **Spec:** docs/specs/elements.md §4.18 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "Can you change bracket to Widget Corner. Is an option for the widget corner with this list: 1. None, 2. Bracket, 3. circle (like punched), 4. angled corner triangle, 5. square, 6. hexagon, 7. Pentagon, 8. five pointed star, etc, you may add other brilliant/professional/unique/modern shape/object/item , all in an ordered alphabet list. And those outline can be option as normal, glow, etc (anything that you can add of brilliant/professional/unique/modern). And can you add also an emboss like reflection on the corner for widget where user can option it between widget corner. WHen user enable this, it will disable widget corner, vice versa. This emboss like reflection, user can select it from north west, north east, south west and south east. Emboss size is proportion of corner radius, by making it professional and beauty."
- [x] Spec first: the corner marks, their outlines, the reflection, and what a widget saved with Corner Brackets off or on becomes
- [x] **Widget Corner** on every widget, A to Z with None first: Bracket (as now), Circle, Hexagon, Pentagon, Square, Star, Triangle, and others
- [x] **Corner Outline**: Normal, Glow, and others
- [x] **Corner Reflection**: an embossed light at one corner (North West, North East, South West, South East), as large as the corner's radius asks; switching it on switches Widget Corner to None, and choosing a corner mark switches it off
- [x] Skins: `brackets` keeps working as it does
- [x] Test: golden images of each mark, outline and reflection; an old layout's Corner Brackets carried over; drawn with the static layer only
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each on several shapes and backgrounds
- [x] Docs: specs · README · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Marks: Bracket, Circle, Cross, Diamond, Hexagon, Pentagon, Square, Star, Triangle. Outlines: Normal, Bold, Double, Filled, Glow. The reflection's light is in the `text` colour, so on a light theme it is a dark line, and its shade is the `bg` colour darkened. The owner, 2027-01-01: "the bevel/emboss also apply to card as well if card is enable" — a widget's cards are lit on the same corner; and "It suppose not shine touching the edge, should have gap to show that the widget surface is raise" — the light lies 5 DIPs in from the edge (3 on a card), with shade round the corner across, and a test holds that nothing touches the edge. README updated 2027-01-02.

### FEAT-0116 · A choice of indicator on System Monitor
- **State:** Completed · **Spec:** docs/specs/widgets.md · docs/specs/elements.md (to be written) · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "FOr system monitor widget, user can change the indicator with meter (default), segmented vertical bar, gauge needle (with percent mark on the outside of meter), Waffle Chart (with color), Bullet chart ( with percent indicator (can be show or hide) with percent amount value, and any other brilliant/beautiful/unique/modern/etc measure for the meter."
- [x] Spec first: each indicator, what it draws from one value 0–1, its warn and crit colours
- [x] **Indicator** on System Monitor: Meter (as now), Bullet Chart, Donut, Needle Gauge with marks outside, Segmented Bars, Tank, Waffle Chart; **Percent Marks** shows or hides the bullet's and the needle's
- [x] Each drawn only when its value changes; colours from theme tokens
- [x] Test: golden images of each at normal, warn, crit and unavailable; every shape still holds its content
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each indicator on each background
- [x] Docs: spec · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The percent marks are lines, not numbers; the figure under each indicator gives the value. The heading icons of the three loads show with Meter and Donut only. README updated 2027-01-02.

### CR-0021 · Cards on the Clock, and its date larger in a chosen form
- **State:** Completed · **Spec:** docs/specs/widgets.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "add card for clock too: 1, the primary clock, 2. the secondary clock (if dual), 3. Date (if enable). Those card can be hide/show too. Increase the size of font for date (If enable) in clock widget. And user can change to use short date, medium date or long date. THe format can be 1. Short date - 31/12/2026, 2. Medium Date - 31 Dec 2026, 3. Long Date - 31 December 2026."
- **Depends on:** CR-0019
- [x] Spec first: widgets.md
- [x] A card for the first clock, one for the second (when there are two) and one for the date (when shown); the **Cards** switch
- [x] The date larger (15, was 13); **Date Form**: Short `31/12/2026`, Medium `31 Dec 2026`, Long `31 December 2026`
- [x] Test: the three forms as written; every shape still holds its content; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — one clock and two, the date in each form, the switch off and on
- [x] Docs: widgets.md · elements.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. A fourth form, As Windows, stays the default: it is what the Clock wrote before (the short date of Windows' own settings), so a clock already on a desktop does not change by itself. The owner to say whether Short should be the default instead.

### CR-0020 · Cards on the Calendar, the three scrollers, Uptime and Volume; the Calendar's two dates larger and apart
- **State:** Completed · **Spec:** docs/specs/widgets.md · docs/specs/elements.md §4.26 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "For dual calendar, can you make gap top bottom between date"; "and increase slightly the size of font for both dual calendar date, the secondary date is much smaller than primary date."; "increase font size of header date for dual calendar too. and add card for both calendar widget on the 1. current date (both), 2. the calendar date. Add also card for Code scroller content, console runner content and log runner content. And those also have option to show/hide too."; "Add a card also for uptime widget and can be hide/show too."; "add a card for volume too and can be hide/show too."
- **Depends on:** CR-0019
- [x] Spec first: widgets.md (Cards, the sizes)
- [x] Calendar: the month (and with a second calendar its date) on one card, the weekdays and days on another
- [x] Calendar with a second calendar: the day 13 and the other calendar's 11 (they were 12 and 9), with room over and under them; the heading 16 (13 for a long month name) and the second date 13
- [x] Code Scroller, Console Runner and Log Scroller: what they show on a card
- [x] Uptime and Volume: what they show on a card
- [x] A **Cards** switch on each of the six
- [x] Test: every shape still holds its content; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the six on each background, the switch off and on
- [x] Docs: widgets.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Each is 16 DIPs wider at the least and taller; the Calendar is 272 × 270, and 116 taller with a second calendar.

### CR-0019 · Cards inside Prayer Times, Weather, Disk Space and System Monitor
- **State:** Completed · **Spec:** docs/specs/widgets.md · weather.md · prayer-times.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "For prayer time widget, can you add rounded rectangle card for 1. Current date (hijri and gregorian) and time, 2. Upcoming Prayer time and countdown, 3. the Prayer list table, 4. the Location and source. For the location put the location list below the location code and the Source in most below. For Weather widget, please add also rounded rectangle card to 1. Current Weather and location, 2. Humidity, wind, sunrise, sunset, etc, 3. weather Forecast. For Drive Widget, please add also rounded rectangle card to 1. Drive list, 2. Realtime Drive read and write speed. For System monitoring Widget, please add also rounded rectangle card to 1. Meter Row, 2. Speed Graph (i dont know what the graph measure), 3. the Ram and GPU usage/total. All those 4 widgets, add some gap between cards. and make all look professional. For Uptime Widget, please use full date: 31 December 2026. For System Monitor widget, Make the font, slightly bigger for Ram and GPU usage/total. And add icon too for those 2 item split the information like a table, where the left is the ram usage/total, while the right side is GPU usage/total."
- [x] Spec first
- [x] Prayer Times: four cards (date and time; next prayer and countdown; the times; zone, its places, then the source last)
- [x] Weather: three cards (now and the place; the small figures; the days ahead)
- [x] Disk Space: two cards (the drives; read and write)
- [x] System Monitor: three cards (the rings; the graph, now saying what it measures; RAM and GPU memory, larger, each with its icon, left and right)
- [x] A **Cards** switch on each of the four (owner, same day: "user can hide/show it too. if hide, the content still the same with the gap between them")
- [x] Uptime: "Since" as the full date, `31 December 2026`
- [x] Test: every shape still holds its content; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the five on each background
- [x] Docs: the specs · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The widgets are larger: Prayer Times 280 × 424, Weather 320 × 300, System Monitor 340 × 280, Disk Space 30 higher. System Monitor's graph is the processor's load over the last minute or so; it gets a label.

### CR-0018 · A heading on System Monitor, Disk Space and Network, and air under every heading
- **State:** Completed · **Spec:** docs/specs/widgets.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "Add some gap between widget header title and content for these widget: Prayer times widget, Uptime widget). And please add icon and title for system monitoring widget, drive widget, network widget, etc). Put also gap between the new requested icon/title and content too."
- [x] Spec first: widgets.md (the sizes, the heading)
- [x] Prayer Times and Uptime: more room between the heading and what is under it; Prayer Times' date and time in 13, not 11 (owner: "make the font for current date and time slightly bigger")
- [x] System Monitor, Disk Space and Network: a heading of an icon and a title, the icon with the widget's Icons switch, the title with Title and Title Text; with neither the widget is that much lower
- [ ] Test: the widgets' icons counted; every shape still holds its content; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each of the five on the desktop, the heading switched off and on
- [x] Docs: widgets.md · CHANGELOG
- **Notes:** Closed by the owner with M4, 2027-01-02, its open boxes left open. Not checked: the Test box, as it stood. App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The three are 26 to 31 DIPs taller; a widget already on the desktop keeps the size it was saved with until it is resized. Battery, Calendar and Volume keep what they had: the owner named three "etc".

### FEAT-0113 · The Weather's drawing of the sky now moves
- **State:** Completed · **Spec:** docs/specs/weather.md §3 · docs/specs/elements.md §4.25 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "If possible, can you make the weather status icon animate? Only for the current weather, not for the forecast"
- [x] Spec first: weather.md §3, elements.md §4.25 (`moving`)
- [x] An `icon` with `moving` draws a glyph of the sky as it is at the moment: rays, clouds, rain, snow, fog, haze, stars, lightning
- [x] Only the drawing of now moves; **Moving Weather Icon** switches it off; it stands still with Spinning Shapes off and in One Colour
- [x] Test: every moving drawing stays inside its grid and changes; the still ones don't; one moving icon in the widget, none with the switch off
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the sky moving, the days still; CPU while it moves
- [x] Docs: weather.md · elements.md · README · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Drawn again about fifteen times a second while it moves, as a wireframe is, so a Weather widget is no longer at rest; the cost has not been measured.

### CR-0017 · The Weather's heading is as every widget's; the place stands beside the sky
- **State:** Completed · **Spec:** docs/specs/weather.md §3 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "the weather widget icon need to follow from general settings with Weather as a title. For location of the weather, put on the right of Weather status (Icon and status) with suitable font size"; then "for the location, put also a smaller font below it, the longitud and latitude"
- [x] Spec first: weather.md §3, §4.2
- [x] The heading's icon in the look of Settings → Appearance with **Icon Colour**; the title "Weather" or the user's own; **Place as Title** is gone
- [x] The place's name beside the sky now, its coordinates smaller under it (`weather.coords`), each with a switch
- [x] One Colour's colour for the drawings is now **Weather Icon Colour** (`sky_color`)
- [x] Test: the widget's icons and colours; the coordinates as written
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the heading with two icon looks; a long place name; no place
- [x] Docs: weather.md · README · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. A widget that had a colour under the old `icon_color` for One Colour now has it as its heading icon's colour. With no place the name and the coordinates are empty; the last line says why.

### BUG-0017 · The Logs page moves by itself, and the log fills with "Settings"
- **State:** Completed · **Spec:** docs/specs/settings-app.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "why is this apps log run like crazy?"
- [x] Test first: the view drawn again and again with nothing new comes to rest (it did not: a row a part of a point high, and a bar that came and went with a long line)
- [x] A row is a whole number of points high; the view's scroll bars are always there
- [x] The host no longer writes "Settings" for each thing Settings sends it
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the Logs page open and still
- [x] Docs: GOTCHAS · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Seen in the owner's open window: the same lines moving by a part of a row from one picture to the next, the bottom bar there in one and gone in the other. The "Settings" line has no test of its own.

### CR-0016 · The Widgets page side by side
- **State:** Completed · **Spec:** docs/specs/settings-app.md §4.6 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "please make the widget setting more UX friendly. I suggest, for My Widget List, add a column between Widget card list and widget setting. THe setting page maybe wider than now."
- [x] Spec first: settings-app.md §4.6
- [x] The gallery, Your Widgets and the selected widget's pane side by side, each scrolling on its own; the pane 400 wide; the window opens 1400 × 780
- [x] A page too narrow for it keeps the old layout
- [x] Test: where it is side by side and where not; two cards a row at the least width; the opening window is wide enough
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the page at its opening size, made narrow, and with a widget selected
- [x] Docs: settings-app.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The narrow list has no Type column. The Desktop page's pane keeps its 350.

### BUG-0016 · Uptime's lines leave its rings when the widget is made taller
- **State:** Completed · **Spec:** docs/specs/widgets.md §5 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31, of the Weather: "when i resize the weather widget higher, the weather icon not align with the temperature"; then "Check other widget also"
- [x] Every built-in widget drawn half as tall again, half as wide again and both, and looked at: Uptime alone had it (its rings in the middle, its lines at the top)
- [x] The lines share the room over and under them, in Uptime and in the Weather
- [x] Test: golden image of the Weather made taller; Uptime's goldens redrawn, its lines now beside the middle of its rings
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — Uptime and Weather dragged taller
- [x] Docs: widgets.md · weather.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The others keep their parts together or fill from the top by design (Disk Space, Volume), which is not a misalignment. At its own size Uptime's lines moved down a little, to the middle.

### FEAT-0110 · Something drawn in the room a shape leaves at a widget's edge
- **State:** Completed · **Spec:** docs/specs/edge-fillers.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "in some widget with some shape, there is some blank space near the edge. Can you make some option for user to fill up the blank space with list of option of single/multiple patterns, objects, geometry shape, wireframe, etc and user can option hide/show it."
- [x] The owner answers: which fillers to begin with; one for the whole app, one a widget, or both; whether more than one at once
- [x] Spec first: where the room is for each of the 23 shapes, what may be drawn there, and that it never covers the content
- [x] The fillers, each drawn once with the static layer; a switch to show or hide
- [x] Test: nothing drawn over the content's room or outside the shape; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each filler on several shapes; idle CPU
- [x] Docs: spec · CHANGELOG · README
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Built 2027-01-02: twenty fillers; the room is worked out from the outline and the places of what a widget shows, the same rule for every shape, and a rounded rectangle has none; the app's in Appearance, a widget's own (Default, None or one) under Panel Shape. The golden sheet was looked at; nothing yet on the desktop. The owner, 2027-01-02, on the filler beside the title: keep it, and "add … some rounded rectangle box for the title … the size of the box will follow the length of text / custom text" — the title's card (spec §2.1), drawn only while a filler is. The owner, 2027-01-02: patterns, geometry shapes, wireframe objects and tech read-outs, "all above with add some brilliant and creative idea"; chosen for the whole app and on each widget ("Both"); "One at a time".

### FEAT-0111 · Haze on the Weather widget
- **State:** Completed · **Spec:** docs/specs/weather.md §4, §5, §7; ADR-059 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Depends on:** FEAT-0103
- **Source:** the owner, 2026-12-31: "is haze can be detected and have its own icon?", then "Add haze"
- [x] The air asked of Open-Meteo's Air Quality service after each forecast; haze on a dry sky from PM2.5 of 35.5 µg/m³; `weather.aqi`
- [x] Its own service, Air Quality, with a switch on Data & Privacy
- [x] The `haze` drawing, in every look
- [x] Test: a hand-written answer as fixture; rain stays rain; a bad figure is not used; kept three hours, and where the file lands; switched off, no haze and no kept file
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the Air Quality row and its switch; a place with dusty air shows Haze
- [x] Docs: weather.md · elements.md · DESIGN · DECISIONS · README · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The real service has not been asked from this PC by Claude; the fixture is written in its documented shape.

### FEAT-0112 · Separator styles and colour on the Dock
- **State:** Completed · **Spec:** docs/specs/dock.md §3 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Source:** the owner, 2026-12-31: "For dock widget separator, make user can choose variation of brilliant, beautiful, unique separator, and maybe can change color too."
- [x] Nine styles, each in the separator's same room along the bar
- [x] Style and Colour in the Dock's settings, under Separators; the colour a theme colour or the user's own
- [x] Test: golden images of each style, and of one in an own colour, at 1.0, 1.5 and 2.0
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — each style on a lying and a standing bar; a colour picked; with magnification
- [x] Docs: dock.md · CHANGELOG
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. One style for all of a dock's separators, not one each.

### FEAT-0104 · Prayer Times widget, and JAKIM's Hijri date on the Calendar
- **State:** Completed · **Spec:** docs/specs/prayer-times.md; docs/DESIGN.md §7.4; ADR-016 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Depends on:** FEAT-0102
- [x] Spec first: zones, methods, the fallback function, what the widget says
- [x] Calculation: the methods of DESIGN §7, both Asr schools, high-latitude rules; JAKIM preset 18.0° and 18.0°
- [x] JAKIM e-Solat for a Malaysian zone, a month at a time, cached under `cache/prayer/`; the six-step fallback in one function, each step logged and labelled on the widget
- [x] The widget: the next prayer with a countdown, today's list, the source; no sound
- [x] The Calendar shows JAKIM's Hijri date when JAKIM is the source
- [ ] Test: against JAKIM's published tables for several zones (within three minutes) and reference tables for cities elsewhere, both Asr schools; each fallback step; a range never crosses 31 December; recorded answers as fixtures
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — a Malaysian zone and a city elsewhere; the label after the network is cut; midnight re-plan
- [x] Docs: spec · DESIGN §7.4 · README · CHANGELOG · CHECKLIST
- **Notes:** Closed by the owner with M4, 2027-01-02, its open boxes left open. Not checked: the Test box: calculated times against JAKIM's published tables and the reference tables elsewhere were not compared. App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Exit criterion 5. Nothing of JAKIM's is bundled (owner, 2026-12-31), so step 4 finds nothing. Built (2026-12-31): the calculation, the reader, the zone lookup, the provider with the order of sources, the widget and the Calendar's date; gate g128 green, 916 passed. (As it stood when built, before the owner's word:) Not yet tried in the running app, and e-Solat itself has never been asked from this PC: every test uses a local server and the recorded month. The Test box stays open for the reference tables elsewhere. The Calendar follows JAKIM's date while any month of JAKIM's is kept, and does not say which calendar it shows. "approximate" stands beside the zone's code, not after the source, so that both lines fit the narrow shapes. On a month's last night the next prayer is that day's Fajr a day on, found while answering the owner's question about the new year, with a test. The date is in full (`fulldate`, owner: "use full gregorian date such as 31 December 2026"). Reworked the same day at the owner's word ("replace with mosque icon instead of cresent. ANd hightlight the next approaching prayer time. Put a countdown too. Put Gregorian date and year too. and put real time current time too. List all location tied with the location code too."): a `mosque` icon, the countdown by the second, the date and the clock, the next prayer in the `warn` colour, the zone's places on the widget and in the zone list. The zone list, its towns and the recorded answers are copied from OmniToaster. No reference table for a city outside Malaysia is at hand: those tests check order and the two Asr schools, not published times.

### FEAT-0105 · World Map widget
- **State:** Completed · **Spec:** docs/specs/world-map.md; docs/specs/elements.md §4.28; docs/DESIGN.md §7 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Depends on:** FEAT-0102
- [x] Spec first: the `map` element and the widget
- [x] An equirectangular map from the Natural Earth coastline already in the repository, in the static layer
- [x] A blinking dot in the secondary colour with signal rings at the place; the day/night line, moved once a minute
- [x] The frame clock runs only for the dot, and stops with animations off or hidden
- [x] Test: a place lands on its pixel; the terminator at an equinox and a solstice; golden images; the static layer is not rebuilt for the dot
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the map on the desktop with a manual place; CPU while the dot blinks and hidden
- [x] Docs: spec · DESIGN §7, §14 · README · CHANGELOG · CHECKLIST
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Exit criterion 6. Its title follows FEAT-0093's rule: the place's name unless the user changed Title Text; a text setting cannot be empty, so the words it came with ("World Map") stand for "none". The place comes from a `place` source the host answers itself (`apps/zenith/src/place.rs`): the shared place or a town of its own, by a Weather widget's settings. The map is in the accent and the dot in the secondary colour with no colour settings of their own. Not on a new desktop. A globe icon was added for its heading. The dot's rings go in 96 steps of 2.4 s, so a blinking map is drawn at most 40 times a second.

### FEAT-0093 · Follow My Location for the Wireframe's dot
- **State:** Completed · **Spec:** docs/specs/elements.md §4.22; docs/DESIGN.md §6.5, §7.4 · **Milestone:** M4
- **Source:** the owner, 2026-12-29: "Yes, file it for M4", and "if location detection enable, please change the title to location detected, and still user can custom put it"
- **Depends on:** FEAT-0092, FEAT-0102, FEAT-0105
- [x] Spec: the switch, where the name of the place comes from, and what is shown while it is not known
- [x] **Follow My Location** on Planet and Earth, off at first; the dot goes where the shared location is; with location off, or not known, the Coordinates box counts
- [x] The title is the name of the place that was found while Title Text is empty; the user's own words always win
- [x] World Map (M4) has the same title and the same rule
- [x] Nothing is asked of Windows or a service until the user turned location on in Data & Privacy; the place never reaches a log or, unless ticked, a pack
- [x] Test · Gate · App · Docs
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. The Windows Location API gives a place, not its name. The owner, 2027-01-01: "Name from IP service" — the name is the one the IP service or the user gave; a place Windows found has none, the title stays the user's or the widget's own, and no list of towns is downloaded. Built on the `place` source of FEAT-0105: a planet's `wireframe` binds `place.point`, and the title is `place.title`. Title Text cannot be empty, so the words it came with ("Wireframe") stand for "none". (As it stood when built, before the owner's word:) Test · Gate · App · Docs is one box and stays open until the app check: the tests (`place::tests`, the loader's and the built-in skin's) and gate g151 (948 passed) ran; the app check did not.

### FEAT-0106 · Local and Public IP widget
- **State:** Completed · **Spec:** docs/specs/ip.md · docs/DESIGN.md §7 · ADR-060 · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Depends on:** FEAT-0101
- [x] Spec first: the keys and the table
- [x] `ip.local` from `GetAdaptersAddresses`, again on a network change, not polled
- [x] `ip.public`, off until enabled, from an endpoint the user can change; its answer checked as an address
- [x] Test: an answer that is not an address is unavailable; public IP off sends nothing; the address is masked in logs
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [x] App: `--data-dir ./tmp-data` — the table with a network change; public IP enabled and off again
- [x] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Exit criterion 6. The owner, 2027-01-01: GeoJS for the public address ("GeoJS"), no endpoint of the user's own yet ("Not now" — so the third box is built without "an endpoint the user can change"), and the adapters as "A choice in the widget". The widget is **IP Addresses**; the public address's keys are `public_ip.address` and `public_ip.shown`, under the sensitive provider `public_ip`, not `ip.public`.

### FEAT-0107 · Feed ticker widget
- **State:** Completed · **Spec:** docs/specs/feed.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Depends on:** FEAT-0101
- [x] Spec first: the feed list, ticker and cards, an ADR for `feed-rs` — docs/specs/feed.md; ADR-061 (roxmltree in its place, Bernama as the first feed)
- [x] `feed` provider: RSS and Atom addresses the user added, caching headers kept, a size limit
- [x] A ticker or a card list; titles of any length end in "…"; the frame clock runs only while the ticker moves
- [x] A click opens the link through the confirmed-action function, once per domain; only http and https
- [x] Test: broken, huge and hostile feeds do no harm; a `javascript:` link is refused; conditional requests; golden images
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test — 971 passed, 0 failed (2027-01-02)
- [x] App: `--data-dir ./tmp-data` — two feeds, a click, a broken address; CPU while it moves and hidden
- [x] Docs: spec · DESIGN §7, §14 · DECISIONS · README · CHANGELOG · CHECKLIST — DESIGN §14 needed no change
- **Notes:** App: the owner, 2027-01-02, having run the release from day to day: "I've seen them work"; which cases they tried is not known. Exit criterion 7. (As it stood when built, before the owner's word:) Built 2027-01-02 and not yet looked at in the running app: no real feed has been asked (no test asks an outside service), so Bernama's feed itself, a click's question and the browser opening, and the CPU while the line moves are all unchecked. Decided while building, for the owner to confirm: an imported pack never brings feed addresses (they are dropped with a notice); `feed` is a provider an imported skin needs approval for; the Feed Ticker is not on a new desktop; an empty Feed 1 is Bernama again (write another address over it); the approval for a site is kept in `approvals.toml` as `web:<site>` beside the files Open File may open. The owner, 2027-01-01, by question: the parser is "roxmltree (Recommended)" (already in the build through resvg; our own reading of RSS 2.0, RSS 1.0 and Atom; no `feed-rs`); the feed list is "On each widget (Recommended)" (up to 10 addresses on each Feed Ticker, the same address on two widgets fetched once); a new Feed Ticker starts with "A starter feed", and which: "Bernama" — `https://www.bernama.com/en/rssfeed.php`, checked 2027-01-01: RSS 2.0, ISO-8859-1, 10 items of title, link and description, no dates, links `http://`.

### FEAT-0108 · The updater
- **State:** Completed · **Spec:** docs/DESIGN.md §10, §11.3; docs/specs/ci-cd-and-releases.md · **Milestone:** M4
- **Branch:** feat/m4-network-and-updater
- **Depends on:** FEAT-0101
- [x] Spec first: `docs/specs/updater.md`; ADRs for the minisign verifier and SHA-256
- [x] Check: the manifest of the forge the exe was built for (the update-source marker), on a worker thread, with an Updates page in Settings and the `update` log
- [x] Download into `update/`, then SHA-256 and the minisign signature against the key in the exe; either wrong, it is rejected
- [x] Apply through the supervisor: rename, move, `--post-update`, `.old` removed after 30 s of heartbeats
- [x] Rollback when the new version crash-loops or never beats; that version is not offered again
- [x] Migrations by `config.format` and `layout.format`, with a backup first
- [x] Test: a wrong hash, a wrong signature and a short file are rejected; the swap and the rollback with the test host; a migration leaves its backup; where every file lands
- [x] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — a local signed test release found, verified, applied and rolled back
- [x] Docs: spec · DESIGN §10 · DECISIONS · README · CHANGELOG · CHECKLIST
- **Notes:** Closed by the owner with M4, 2027-01-02, its open boxes left open. Not checked: a rollback in the running app, which ran in the tests only; the tray item and the notification are on the owner's word ("I've seen them work"). Exit criterion 8. Tried against a local test release signed with a test key (owner, 2026-12-31); a real release is FEAT-0014. App, 2027-01-02: `scripts/update-smoke.ps1` ran a copy of the debug exe as 0.0.1 against a signed test release on 127.0.0.1 — it checked by itself a minute after its start and `update.log` shows 9.9.9 found and offered. Then, the same day, with the Updates page open on that copy (Version 0.0.1, Updates From 127.0.0.1:47613, "Version 9.9.9 is available."): Install and Restart pressed, by the keyboard; 9.9.9 was downloaded, checked, put in place by the supervisor, ran its 30 s trial and the old exe was deleted — the script said PASS. Not made in the app: a rollback (it needs a release that does not run; it ran in the tests with the real exe and the test host), the tray item, the notification, and a click by the mouse (the clicks sent to that window did not arrive; the keyboard did). The download, both rejections, the swap, the trial and the rollback ran in the tests, the last three with the real exe and the test host. The Opus advisor was not available.

## Backlog

Milestones M1–M5 are filed with `/milestone M<n> start` when they begin; an
item already here moves under that milestone's task version instead of being
filed again.

### FEAT-0078 · Animation: a Matrix Rain scene that follows the CPU
- **State:** Pending · **Spec:** docs/specs/animation.md; docs/DESIGN.md §7.1 · **Milestone:** M5
- **Source:** suggested to the owner, 2026-12-29: "File all of them for later". The owner, 2027-01-02: "Yes, rewrite it as an Animation scene with cpu link"
- **Depends on:** FEAT-0120
- [ ] Spec first: the scene in docs/specs/animation.md §4, and what Follow CPU does
- [ ] A scene **Matrix Rain** in the Animation widget's Scene list: falling glyphs in the accent colour, with the widget's Speed
- [ ] **Follow CPU**, a switch shown for this scene alone: the rain is heavier when the CPU is busy. The widget asks for `cpu` only while the scene is Matrix Rain and the switch is on
- [ ] Test: golden images of the scene; heavier at a high `cpu` than at a low one; no `cpu` subscription with the switch off or another scene; nothing drawn while hidden
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — in two accents, on each background, with the switch on and off; CPU while it plays
- [ ] Docs: animation.md · elements.md · DESIGN §7 · README · CHANGELOG
- **Notes:** Filed as a widget of its own before the Animation widget existed (FEAT-0120, 2027-01-01); a scene gets its list, speed, heading, cards and pause while hidden. Not to be confused with the entrance Digital Rain (elements.md). It never rests while shown: held to DESIGN §14's budget. Whether Follow CPU is on at first is to be asked when it is built.

### FEAT-0079 · Radar widget
- **State:** Pending · **Spec:** docs/DESIGN.md §7.1 · **Milestone:** M5
- **Source:** suggested to the owner, 2026-12-29: "File all of them for later"
- [ ] Spec first: a section in docs/specs/widgets.md
- [ ] A sweeping beam; each blip is a running app, sized by the memory it uses
- [ ] Data: `processes` (comes with Top Processes)
- [ ] Test: its values and its golden images; at most five of it
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — in two accents, on each background, idle cost
- [ ] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** Names of programs are shown on the widget and never logged.

### FEAT-0080 · Reactor Core widget
- **State:** Pending · **Spec:** docs/DESIGN.md §7.1 · **Milestone:** M5
- **Source:** suggested to the owner, 2026-12-29: "File all of them for later"
- [ ] Spec first: a section in docs/specs/widgets.md
- [ ] A glowing core that spins faster and gets hotter with the CPU's and GPU's load
- [ ] Data: `cpu`, `gpu`
- [ ] Test: its values and its golden images; at most five of it
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — in two accents, on each background, idle cost
- [ ] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** One of the three suggested first: the showpiece that still shows real values. Turns only as fast as the budget allows; still with animations off.

### FEAT-0081 · Desktop Pet widget
- **State:** Pending · **Spec:** docs/DESIGN.md §7.1 · **Milestone:** M5
- **Source:** suggested to the owner, 2026-12-29: "File all of them for later"
- [ ] Spec first: a section in docs/specs/widgets.md
- [ ] A small neon robot or cat that sleeps when the PC is idle, sweats under load and yawns late at night
- [ ] Data: `cpu`, `time`, and how long there was no input
- [ ] Test: its values and its golden images; at most five of it
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — in two accents, on each background, idle cost
- [ ] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** How long there was no input is asked of Windows as one number; no key or movement is read. `input_activity` is a sensitive provider for skins.

### FEAT-0082 · Star Map widget
- **State:** Pending · **Spec:** docs/DESIGN.md §7.1 · **Milestone:** M5
- **Source:** suggested to the owner, 2026-12-29: "File all of them for later"
- [ ] Spec first: a section in docs/specs/widgets.md
- [ ] The night sky above the user's place now
- [ ] Data: `time` and a place, worked out on the PC from a small star catalogue
- [ ] Test: its values and its golden images; at most five of it
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — in two accents, on each background, idle cost
- [ ] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** The place is typed or chosen, as in Prayer Times; location stays off until enabled. The catalogue's licence needs checking.

### FEAT-0083 · Orrery widget
- **State:** Pending · **Spec:** docs/DESIGN.md §7.1 · **Milestone:** M5
- **Source:** suggested to the owner, 2026-12-29: "File all of them for later"
- [ ] Spec first: a section in docs/specs/widgets.md
- [ ] The planets where they are today, turning slowly around the sun
- [ ] Data: `time`, worked out on the PC
- [ ] Test: its values and its golden images; at most five of it
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — in two accents, on each background, idle cost
- [ ] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** Shares the astronomy with Prayer Times and Moon Phase.

### FEAT-0084 · Git Pulse widget
- **State:** Pending · **Spec:** docs/DESIGN.md §7.1 · **Milestone:** M5
- **Source:** suggested to the owner, 2026-12-29: "File all of them for later"
- [ ] Spec first: a section in docs/specs/widgets.md
- [ ] Branch, uncommitted files and a year of commits as a heat map, for project folders the user chose
- [ ] Data: the folders' Git data, read only
- [ ] Test: its values and its golden images; at most five of it
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — in two accents, on each background, idle cost
- [ ] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** Folders are chosen in Settings, never by a skin; absolute paths leave an export. Whether to read Git's files or start `git.exe` is an ADR. Never writes to a repository.

### FEAT-0085 · Build Status widget
- **State:** Pending · **Spec:** docs/DESIGN.md §7.1 · **Milestone:** M5
- **Source:** suggested to the owner, 2026-12-29: "File all of them for later"
- [ ] Spec first: a section in docs/specs/widgets.md
- [ ] CI runs on Forgejo and GitHub as lights, flashing when one fails
- [ ] Data: the forges' APIs, HTTPS only
- [ ] Test: its values and its golden images; at most five of it
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — in two accents, on each background, idle cost
- [ ] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** One of the three suggested first. New outbound addresses: an ADR, and a switch in Data & Privacy. A token for a private repository goes in Windows Credential Manager, typed by the user, never in a file, a log or an export.

### FEAT-0086 · Service Watch widget
- **State:** Pending · **Spec:** docs/DESIGN.md §7.1 · **Milestone:** M5
- **Source:** suggested to the owner, 2026-12-29: "File all of them for later"
- [ ] Spec first: a section in docs/specs/widgets.md
- [ ] Up or down lights and answer times for servers and sites the user chose
- [ ] Data: HTTPS requests and ICMP (with Ping)
- [ ] Test: its values and its golden images; at most five of it
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — in two accents, on each background, idle cost
- [ ] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** New outbound addresses, each added by the user, never by a skin; an ADR, a least interval and a switch in Data & Privacy.

### FEAT-0087 · Habit Grid widget
- **State:** Pending · **Spec:** docs/DESIGN.md §7.1 · **Milestone:** M5
- **Source:** suggested to the owner, 2026-12-29: "File all of them for later"
- [ ] Spec first: a section in docs/specs/widgets.md
- [ ] Daily habits as a coloured year grid, with streaks; a click marks today
- [ ] Data: local, kept in the data folder
- [ ] Test: its values and its golden images; at most five of it
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — in two accents, on each background, idle cost
- [ ] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** A place for a widget's own data has to be designed (with Sticky Note). Left out of an export unless ticked.

### FEAT-0088 · Year Progress widget
- **State:** Pending · **Spec:** docs/DESIGN.md §7.1 · **Milestone:** M5
- **Source:** suggested to the owner, 2026-12-29: "File all of them for later"
- [ ] Spec first: a section in docs/specs/widgets.md
- [ ] How much of the day, week, month and year has gone, in rings
- [ ] Data: `time`
- [ ] Test: its values and its golden images; at most five of it
- [ ] Gate: fmt · clippy -D warnings · test --workspace --locked -j 4 · deny check · --self-test
- [ ] App: `--data-dir ./tmp-data` — in two accents, on each background, idle cost
- [ ] Docs: spec · DESIGN §7 · README · CHANGELOG · CHECKLIST
- **Notes:** Drawn only when a shown number changes.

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
