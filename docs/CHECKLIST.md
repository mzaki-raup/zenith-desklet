# Zenith Desklet — implementation checklist

States: `Completed` · `In-Progress` · `Pending`. Update a line only after the
work is verified (checks pass and the feature was exercised in the running
app).

The rows come from the milestones in [ROADMAP.md](ROADMAP.md); the exit
criteria under each heading are that milestone's own, and no row in a
milestone may read `Completed` until they all hold. The work itself, by id, is
in [TASKS.md](TASKS.md).

Last updated: 2026-12-25

## Planning
> **Done when:** the proposal, design and roadmap are written and reviewed by the owner, the open questions are answered, and the scaffolding points only at files that exist.

| Item | State | Notes |
|---|---|---|
| Proposal | Completed | `docs/PROPOSAL.md`, from `Ideas.md` |
| Design | Completed | `docs/DESIGN.md` §1–§16, including the dock (§7.2), the multi-source Log Scroller (§7.3), the Code Scroller (§7.5), widget instances (§4.5), startup and supervisor (§11), logging (§12) and fonts (§13.2) |
| Roadmap and open questions | Completed | `docs/ROADMAP.md`, M0–M5 |
| Owner review of proposal and design | Pending | |
| Open questions answered | Completed | All eleven, 2026-12-13 — `docs/ROADMAP.md` → Open questions; ADR-010 accepted, ADR-016–018 added |
| Built-in skin display font | Completed | Orbitron (OFL) confirmed and downloaded with its licence into `assets/fonts/`; embedded and drawing the clock since FEAT-0019 |
| Agent scaffolding adapted from OmniToaster | Completed | `CLAUDE.md`, `.claude/` (rules, commands, agents, templates) |
| Ledger files | Completed | `docs/TASKS.md` (M0 filed as FEAT-0001–0010; the Code Scroller as FEAT-0011 in the backlog), this file, `docs/CHANGELOG.md`, `docs/GOTCHAS.md`, `docs/DECISIONS.md` (ADR-001–018) |
| Repository config | Completed | `.gitignore`, `.gitattributes`, `rust-toolchain.toml`, `.cargo/config.toml`, `deny.toml`, `LICENSE` (MIT). Git repository on Forgejo with the GitHub mirror as a second push URL (2026-12-14) |
| Bundled fonts with licences | Completed | `assets/fonts/` (from HyperStack), sums in `assets/fonts/README.md`; embedded since FEAT-0019, each parsed on first use |

## M0 — Platform spikes
> **Exit criteria:** the clock widget idles at < 15 MB and ~0 % CPU; `--self-test` passes; the gate is green; the spike findings are recorded as ADRs in DECISIONS.md.
>
> **Met 2026-12-16**, on `f62540a`: the release clock host idled at 1.9 MB private working set and 0.005 % CPU (47 ms of CPU in 60 s, `--data-dir ./tmp-data`); `--self-test` passed locally and in CI on both forges; fmt, clippy -D warnings, test (71 tests), deny check and the self-test passed. Spikes and their ADRs (DESIGN §5.2): 1 present path → ADR-020; 2 acrylic and Mica → ADR-021; 3 z-order → ADR-022; 4 click-through → ADR-023; 5 multi-monitor and DPI → ADR-024; 6 full-screen detection was not run in M0 and is deferred to M5 with the pause it serves (the owner, 2026-12-16).

| Item | State | Notes |
|---|---|---|
| CI/CD on both forges | Completed | FEAT-0010 — CI green on both forges and the release run publishes nothing while releases are off (2026-12-14); the cargo steps and smoke test run in CI (2026-12-16); closed by the owner with Forgejo's secrets unchecked, moved to FEAT-0014 (M4) |
| Cargo workspace skeleton | Completed | FEAT-0001 — workspace builds and the full gate passes (2026-12-16); closed by the owner with a run on a machine without the VC++ redistributable not made (`dumpbin` shows no VC runtime import) |
| Portable data folder | Completed | FEAT-0002 — refusal checked against write-denied folders (2026-12-14) |
| Logging and crash report | Completed | FEAT-0003 — category files and a redacted crash report seen from the running exe (2026-12-14) |
| Command line and `--self-test` | Completed | FEAT-0004 — CI smoke test passes locally on the release exe; console output checked in a real terminal (2026-12-14) |
| Spike: present path | Completed | FEAT-0005 — `UpdateLayeredWindow` chosen (ADR-020); Windows 10 and a second monitor not checked (2026-12-15) |
| Spike: acrylic and Mica | Completed | FEAT-0006 — widgets draw both from the wallpaper (ADR-021); Windows 10 not checked (2026-12-15) |
| Spike: on-desktop z-order | Completed | FEAT-0007 — closed by the owner (2026-12-15) with the shell "show desktop" hook not built (not needed so far); top-level window owned by `Progman`, kept at the bottom (ADR-022); Windows 10, a second monitor and a real full-screen game not checked (2026-12-15) |
| Drag snapping | Completed | FEAT-0013 — grid, work-area edges and widgets, with gaps, tried on `spike_snap`; Alt-drag checked by the owner (2026-12-15); `config.toml` reading waits for M1's config model |
| Clock widget (drag, lock, click-through, DPI) | Completed | FEAT-0008 — closed by the owner (2026-12-15); 1.6 MB and ~0 % CPU idle; drag, lock, click-through with Ctrl, z-order and 150 % scaling checked by the owner (2026-12-15); a drag across monitors and an unplugged monitor not checked: one monitor here |
| Tray icon and single instance | Completed | FEAT-0009 — menu checked by the owner; second launch hands over, one tray button; idle 1.9 MB (2026-12-15); removing a killed run's icon not exercised: Explorer here drops it by itself; closed by the owner 2026-12-16 with that check not made |
| CI skeleton | Completed | FEAT-0010 — both repositories exist; Forgejo run 15 and GitHub CI on pull request 1 ran the gate and the smoke test on `ZenithDesklet.exe` (2026-12-16) |

## M1 — Engine core, system widgets, session restore and supervisor
> **Exit criteria:** confirmed by the owner 2026-12-16 — the six criteria under M1 in [ROADMAP.md](ROADMAP.md#m1--engine-core-system-widgets-session-restore-and-supervisor--45-weeks). Ledger: FEAT-0015–FEAT-0029 under v0.0.2.
>
> **Five of six met 2026-12-20**, on `1b16ca3`; every ledger item Completed, four of them closed by the owner with their App box open ("record as not made"). (1) perf-smoke on the release build, fixed six-widget layout: 13.4 MB private, 0.17 % CPU (2026-12-19), and CI's perf-smoke green on `1b16ca3`. (2) first widget 48–53 ms after process start; the supervisor 1.76 MB and 0 ms of CPU in 20 s. (3) a kill: widgets back in 1.1 s with the same layout (2.2 s for a second kill inside the crash window, the 2 s backoff); a hang replaced in 28.9 s; tray Exit and `WM_CLOSE` clean; a real logoff not made. (4) FEAT-0027. (5) ui.md's checklist, with the checks not made listed under FEAT-0024. (6) the self-test and the gate green on Forgejo; **not met:** GitHub has not run CI on this branch, its sign-in refusing the push (401). M1's rows stay as they are until it has.
>
> **Closed 2026-12-24.** Criterion 6 is met: GitHub ran CI green on `948caac` (run 51614220197, started by hand), a commit that has `1b16ca3` and every M1 commit behind it, and Forgejo was green on the same commit. The rows below move to Completed with the checks that were not made still named in each.

| Item | State | Notes |
|---|---|---|
| Values, providers, bus, scheduler, worker pool | Completed | FEAT-0016 Completed — the clock runs on the bus and the scheduler; Hide pauses its provider; 2.4 MB idle (2026-12-16) |
| Widget types and instances | Completed | FEAT-0025 Completed, closed by the owner (2026-12-20) — `config.toml` and `layout.toml` read, checked and written, and the menu's Duplicate, Remove, Close and Click-Through seen in the running app (2026-12-19, 2026-12-20); a drag, the notification and a second monitor not made. FEAT-0022 Completed — instance ids, names, overrides and settings; per-window state and a control window; three clocks in the running app locked, made click-through and re-ordered one at a time, tray commands and a second launch reaching all three, one `time` provider (2026-12-18). A drag snapping to another widget seen by the owner. `layout.toml` is FEAT-0025 |
| Elements, theme tokens, accent system | Completed | FEAT-0018 Completed — tokens, precedence, thresholds, a fixed and a live Windows accent seen in the running app; the tray's Theme submenu clicked through by the owner, System following Windows live (2026-12-17); stock Windows 10 and 11 and a high-contrast theme not checked. FEAT-0020 — text, bar, arc, graph, histogram, image and group built, golden-tested at three scales and seen live in a debug widget (2026-12-18); the transparent background seen over other widgets on the desktop (2026-12-20). FEAT-0021 — static and dynamic layers, glow, moving meters and the frame clock built and seen in the debug widget (2026-12-18); frames come at about 64 a second, accepted by the owner in place of 60; Windows' "Animation effects" switched off and on by the owner while it ran. Chart, table, console, map and anim are M3 |
| Fonts: bundled, roles, fallback, emoji | Completed | FEAT-0019 built and seen in the running app on 2026-12-17 (each bundled font, Segoe UI Variable and Impact, colour emoji in both styles, Arabic, the missing-font notification); the font pickers are M2, skin fonts M3; not seen at 150 % or 200 % scaling |
| Layer caching and frame clock | Completed | FEAT-0021 Completed — see the Elements row (2026-12-18) |
| System widgets (System Monitor, Clock, Calendar, Disk, Network, Battery, Volume) | Completed | FEAT-0023 Completed — the eight system providers built, their values read in the running app against Windows' own figures and seen by the owner to match Task Manager (2026-12-18). FEAT-0024 Completed, closed by the owner (2026-12-20) — the seven widgets built as definitions, golden-tested at three scales and run on the desktop with real values; a failing `cpu` provider showed dashes on its ring while the rest updated (2026-12-19). Volume's wheel, click and sound checked by the owner; a second fixed accent, the Battery widget through its debug switch, and Lock All, Hide and Show on all seven seen (2026-12-19). System Monitor's warn and crit seen live, and Click-Through from a widget's menu (2026-12-20). Other backgrounds (M2), warn and crit for the other widgets in the app, 150 % and 200 % scaling, a second monitor and the Battery widget on a real battery were not made |
| Session restore | Completed | FEAT-0026 Completed, closed by the owner (2026-12-20) — saves within a second, `values.bin`, last-good and `restore_session` built and seen in the running app after a kill (2026-12-19; startup 49–53 ms); a drag and the notification not made. |
| Start with Windows | Completed | FEAT-0027 — `Run` value on/off, the fix after a move and the 5 s `--autostart` delay seen in the running app on the real key with the owner's OK (2026-12-19); `StartupApproved` by test only; a real logon not made. |
| Supervisor | Completed | FEAT-0028 — restart after a kill (widgets back in 1.1 s, layout unchanged), hang detection (28.9 s), the crash-loop stop with its report and message box, hand-over, tray Exit and `taskkill` ending both, all seen in the running app (2026-12-19); supervisor 1.8 MB. Completed, closed by the owner (2026-12-20); a real logoff not made. |
| Logging: provider and animation | Completed | FEAT-0029 — `[logging]` levels applied from `config.toml`; a faulted provider seen in `provider.log`, and the animation log off by default and writing frames when turned on, in the running app (2026-12-20) |
| Provider fault isolation | Completed | FEAT-0017 — panics, errors and hangs show "unavailable", backoff and recovery seen in the app; "others keep updating" shown by test only, one widget so far (2026-12-16) |
| Perf-smoke tool in CI | Completed | FEAT-0015 Completed — `scripts/perf-smoke.ps1` runs windowed in CI on both forges (2026-12-16); the fixed six-widget layout joins with FEAT-0025; the supervisor measured on its own against 3 MB with FEAT-0028 (1.76 MB, 2026-12-19) |

## M2 — Settings app
> **Exit criteria:** the eight in [ROADMAP.md](ROADMAP.md#m2--settings-app--3-weeks), confirmed by the owner on 2026-12-20. Started 2026-12-20 on `feat/m2-settings-app`, branched from M1's branch while M1 waits on GitHub CI; items FEAT-0030 to FEAT-0037 under task version v0.0.3; spec [specs/settings-app.md](specs/settings-app.md).

> **Closed 2026-12-24** on `948caac`, by the owner's acceptance of the checks that were not made (each is named in its ledger item). Criterion by criterion: **1** Settings opened from the tray, a second request focused the window, 76.6 MB open, the host idle at 297 ms of CPU in 30 s — a tray double-click and a plain second launch not seen. **2** the pipe's refusals are tested; Settings reconnected through a forced host crash (FEAT-0036, FEAT-0037). **3** drag, resize, Identify and saves within the second read from the app's logs; preview against desktop on the owner's word — 150 % and 200 % and a second monitor not made. **4** accent (fixed and Follow Windows), default background and opacity and every font role set live and kept over a restart; the theme from the page and the tray. **5** Add, Duplicate, Rename and Remove worked by the owner; each widget's pane; Volume's beep switch. **6** the Run value written and removed, the session and restart settings saved, a crash report listed and opened. **7** filters, a live level change and a redacted export. **8** `--self-test` passed in the gate (418 tests), and CI is green on both forges for `948caac`: Forgejo in 6m4s, GitHub run 51614220197.

| Item | State | Notes |
|---|---|---|
| Settings process and IPC | Completed | FEAT-0030; Settings at 76.6 MB open, a second request focusing the window and a reconnect through a host restart seen on 2026-12-24. Not seen, accepted by the owner the same day: a double-click on the tray icon, a plain second launch, a version mismatch on screen |
| Desktop preview page | Completed | FEAT-0031; drag, resize and the widget pane worked by the owner and read back from the app's logs on 2026-12-24. Not made, accepted by the owner the same day: 150 % and 200 % scale, a second monitor |
| Widget backgrounds | Completed | FEAT-0032 (added by the owner, 2026-12-20) — the five modes, opacity and the Desktop row built; seen in the running app (2026-12-20) over a plain black background, a light picture and a dark picture (set with the owner's go-ahead and put back): Transparent, Picture, Acrylic and Mica in the Settings preview, the crops following a wallpaper change while running, a mislabelled picture refused with one `render` line, and `layout.toml` keeping the fields. The row's controls and opacity on the desktop were worked by the owner on 2026-12-24 (in the app's logs). A Solid panel's own **Fill Opacity** (FEAT-0044) was added and tried by the owner the same day. On 2026-12-24 each mode was captured over a light and a dark wallpaper, with the crop following a wallpaper change while running. Not made, accepted by the owner the same day: a DPI change, a failed crop's note, perf-smoke on acrylic, Windows 10 |
| Appearance page and font pickers | Completed | FEAT-0033, FEAT-0034; also the backdrop picture (FEAT-0038) and text colours (FEAT-0039). Built and used by the owner. The font pickers (FEAT-0034) are Completed: every role and four widgets' own fonts set, saved and kept over a restart on 2026-12-24. The Appearance page (FEAT-0033) and the text colours (FEAT-0039) are Completed too: accent modes, defaults, the theme from the page and the tray, and both text colours worked by the owner and read back from the app's files on 2026-12-24. The backdrop picture (FEAT-0038) is Completed on the owner's word of 2026-12-24 ("assume all OK") for the icons, Explorer and Windows' wallpaper steps, which left nothing in the logs; the moved data folder was checked by the agent |
| Widgets gallery and instances | Completed | FEAT-0035; also clock faces (FEAT-0040), the five-per-type limit (CR-0002), a widget's own outline (FEAT-0042), clock options (FEAT-0043), the layout standard (CR-0004) and a Solid panel's Fill Opacity (FEAT-0044), all Completed on 2026-12-24; what was not made and accepted by the owner is in each item's notes (150 % scale, the fifth clock's menu notice, Fill Opacity after a restart, the Settings page screenshots). Seen in a debug build on 2026-12-23 from pictures: Add and Duplicate greyed out at five clocks, three clocks each with its own face, outlines over Solid, Transparent and Acrylic, and the clock's date, hour numbers and second hand. Open: every check that needs a click (the ledger lists them), idle CPU |
| Startup & Recovery page | Completed | FEAT-0036; Start with Windows on and off with the registry and tray agreeing, a report from a forced crash listed and opened, and Start Delay saved to `config.toml`, checked on the release build (2026-12-24). Not changed by hand: Restarts Before Giving Up and Hang Timeout |
| Logs page | Completed | FEAT-0037; lines arriving through a host restart, a category and text filter, a level change reaching the host's log, and Export Logs with its zip unpacked and found redacted, checked on the release build (2026-12-24); Pause and Resume too. Not tried by hand: the 10,000-line cap and a rotation. One Export Logs click of the owner's did nothing, seen once and not reproduced |

## M3 — Skin format, scripting, import/export, dock
> **Exit criteria:** the ten in [ROADMAP.md](ROADMAP.md#m3--skin-format-scripting-importexport-dock--46-weeks), confirmed by the owner on 2026-12-25. Started 2026-12-25 on `feat/m3-skins-and-dock`, from `main`; items FEAT-0045 to FEAT-0055 with CR-0003 and FEAT-0011 under task version v0.0.4, the skin format first.

> **Closed 2026-12-31** by the owner, on `6d652c3`, merged into `main`. All ten criteria are met; parts of 3, 4 and 7 rest on the owner's word (the table below). Each check that was not made is named in its ledger item, its box left open.

| Item | State | Notes |
|---|---|---|
| Skin schema, validation, hot reload | Completed | FEAT-0045: the built-in widgets are read from TOML and drawn from it, golden images unchanged (2026-12-25), and other skin folders are read, with a Missing Widget panel for a type that did not load; seen in the running app by the owner. FEAT-0045 Completed. Hot reload of skins and `config.toml` is built (FEAT-0046), checked from the logs and, for the skin half, on screen by the owner. Hot reload is FEAT-0046; skins holding the look is CR-0003: the storage, the Skins page and switching are built and were tried in the running app by the owner (2026-12-25); CR-0003 was closed on 2026-12-26 with FEAT-0048's export and read-only imported skins, by test and not seen in the app |
| Rhai sandbox and permissions | Completed | FEAT-0047 (2026-12-26): scripted providers under limits, `[permissions]`, approvals on the Skins page. `http_get` checks its rules and fetches from M4. The app check is the owner's word |
| `.zdpack` export and import | Completed | FEAT-0048 (2026-12-26): export of a skin, a skin with its layout or all settings; import checked whole before anything is written, with the review dialog; imported skins read-only. The app check was **not made**: the owner said to take it as passed. Fuzzed in FEAT-0049 (2026-12-26, ADR-038): a seeded mutator on stable in the ordinary tests, and five minutes of each target (351,103 files, 23,755 packs, 168,585 scripts) without a failure; not coverage-guided |
| Remaining elements | Completed | FEAT-0050 (2026-12-26): `table`, `console`, `chart` and `anim` built and tested, with the `Table` value; gate green. Seen by the owner in the debug widget on the solid panel; other backgrounds and scales not checked |
| Zenith Nova built-in skin | Completed | FEAT-0051 (2026-12-26): brackets, the play-in, the halo on Transparent and three scanlines, with a switch for each, built and tested; gate green; the owner looked in the running app ("All work"). Every background over a light and a dark made-up wallpaper checked 2026-12-30. Not checked: ui.md's whole list for every widget |
| Spinning outline shapes (Wireframe) | Completed | FEAT-0056 (2026-12-26): seven shapes, a speed for each, built; gate green; CPU measured inside DESIGN §14; the owner looked in the running app ("All work"). Not checked: every background; pausing behind a full-screen app and on battery saver is M5's |
| Log Scroller | Completed | FEAT-0052 (2026-12-26): sources, dialog and mouse built; gate green; CPU measured; the owner tried it and said "All work". Level words then coloured as HyperStack does. A file renamed while followed lost no line, and CPU measured again, 2026-12-31. Not checked: other scales and backgrounds. The Code Scroller is FEAT-0011 |
| Code Scroller | Completed | FEAT-0011 (2026-12-27): sources, motions, mouse, menu and dialog built; gate green; CPU measured inside DESIGN §14; the owner tried it and said "All work". Where typing starts (FEAT-0066) tried too, 2026-12-28. A 2.1 GB file and hidden measured 2026-12-30 (0.25 to 0.30 %, 0 % hidden). Not checked: paused in the app, other scales; README's pictures not retaken |
| Console Runner | Completed | FEAT-0077 (2026-12-30): element, feed, nine collections, template, Settings and packs built; gate green; the owner tried it and said "Works". A list of collections in sequence or at random (FEAT-0097) built and tested; gate green, 839 tests; the list on the owner's word. CPU 0.19 % playing, 0 % hidden (2026-12-30). Not checked: each collection, loop mode and speed |
| Entrances and easings | Completed | FEAT-0057 (2026-12-27): sixteen entrances, Random and eight easings built, for every widget and per widget; a preview in Settings; gate green; the owner tried it and said all work. CPU measured 2026-12-30. Not checked: each one over both wallpapers |
| Icons and clock faces of two parts | Completed | FEAT-0058 (2026-12-27): tried by the owner in the release; the face and icon setting came back after a restart |
| Scroller headings, clock rings, calendars, Uptime | Completed | FEAT-0062 to FEAT-0065 (2026-12-27): built, tested and tried by the owner ("all Ok"), and the second calendar's number under each day after it ("Looks right") |
| A widget's padding | Completed | FEAT-0055 (2026-12-29): the slider and its way back built, tested and tried by the owner ("All work"). Not confirmed separately in the app: a widget from another skin, and the value after a restart |
| Dragging and the wheel in Settings | Completed | FEAT-0089, FEAT-0090 (2026-12-29): built, tested and tried by the owner ("All work") |
| More Wireframe shapes | Completed | FEAT-0074 (2026-12-29): 21 shapes and the planet's dot built and tested; gate green; the owner tried them and said "all look right"; CPU in the app not measured. Twelve more, nine of them Malaysian landmarks (FEAT-0091), and exact coordinates with a title under the shape (FEAT-0092), and five more shapes, a tiger, the flag and three emblems (FEAT-0094), are built and tested; gate green; the owner tried them: "All work". A Formula One car (FEAT-0095) and up to 60 turns a minute (CR-0009): gate green; the owner tried them: "Both work". Real colours (FEAT-0099, 2026-12-30): built and tested; gate green; the owner tried them: "Works"; CPU measured 2026-12-30: the Earth and the planet over the budget, inside it since our own line drawing (BUG-0013: 0.82 % and 0.85 %; the owner: "All Ok"). The hibiscus (FEAT-0100, 2026-12-30): built and tested; gate green; CPU 0.92 to 0.95 %; the owner tried it: "Looks right" |
| Widget shapes | Completed | FEAT-0041, FEAT-0096, CR-0012 (2026-12-30): twenty-three shapes, five of them from the owner's drawings, with flips; a title in Notched's raised part; the content following each, the settings and the skin format built and tested; gate green. In the release (2026-12-30): kept over a restart, and five shapes at 150 %. Not checked: dragging by the shape and its empty corners (the owner's word), the preview, every background |
| Safe mode | Completed | FEAT-0054 (2026-12-29): tested with a crashing test host, and the window and its three choices tried by the owner in a copy made to crash. Not tried in the app: a crash with no suspect, an imported skin |
| Dock | Completed | FEAT-0053 (2026-12-27): the spec is written, in four parts (FEAT-0053, FEAT-0059 to FEAT-0061). Part one (the bar, items, icons, launching, the Items dialog) is built and tried by the owner ("All works"); effects under the pointer and rearranging by hold and drag too. Part two (running marks, to the front, minimise, the window list, a new instance; FEAT-0059) is built, tested and tried by the owner ("All work"). Installed apps and commands as items (FEAT-0067) too, 2026-12-28. Dragging in and out with Undo, and folders as a grid or a fan (FEAT-0060) were built 2026-12-28; on the owner's word. Auto-hide, reserved space, icon packs and running apps not on the dock (FEAT-0061) were built 2026-12-29 and tried by the owner ("all works"); an Explorer restart checked 2026-12-30. Six more views for folders and an app's windows, and seven ways to open (FEAT-0075, 2026-12-29), are built and tried by the owner ("Both works"). Previews of files and a larger one under the pointer (FEAT-0076, 2026-12-29) too ("All work"). |

**The ten exit criteria, gone through 2026-12-31** (release build; "word": on the owner's word, not seen by Claude):

| # | Holds? | On what |
|---|---|---|
| 1 Skins from TOML | Yes | Golden images; a fresh folder gets `skins/zenith-nova/`; a broken file named its line and an unknown field warned (release, 2026-12-30) |
| 2 Hot reload | Yes | 0.22 to 0.23 s for a widget file, 0.21 s for `config.toml`; a broken edit kept the last good one (release, 2026-12-30) |
| 3 Rhai | Yes | A test for each limit and refusal; the approval and a runaway script: word |
| 4 Packs | Yes, one part on word | Tests for zip-slip, drive letters, device names, sizes, where files land and another monitor layout; a pack with a layout and a Dock exported and imported in the release (2026-12-30). All Settings, and a cancel half-way: word |
| 5 Skins hold the look | Yes | Tests; switching, copying and deleting tried by the owner |
| 6 Elements | Yes | Golden images at 1.0, 1.5 and 2.0; a test that the frame clock stops |
| 7 Dock | Yes, partly on word | Tests; an Explorer restart and a pack's items asking once (release, 2026-12-30); idle 0.005 %. Dragging in, about and out, and FlexTaskbar beside it: word |
| 8 Log and Code Scroller | Yes | Logs 0.02 to 0.49 % of 0.5 %, code 0.25 to 0.37 % of 1.5 %, 0 % hidden; a followed file renamed without losing a line (release, 2026-12-30 and 31) |
| 9 Safe mode | Yes | A crashing test host; the window and its three choices tried by the owner |
| 10 Fuzzing, self-test, idle, both forges | Yes | Five minutes a target without a crash; six widgets idle at 0.21 % of 0.5 %; Forgejo run 84 and GitHub run 52785187732 green on `6d652c3` |

Smaller checks not made are in the ledger items' notes under v0.0.4 ("Closed by the owner with M3"); no criterion asks for them.

## M4 — Network and location widgets + updater
> **Exit criteria:** the nine in [ROADMAP.md](ROADMAP.md#m4--network-and-location-widgets--updater--3-weeks), confirmed by the owner on 2026-12-31. Started 2026-12-31 on `feat/m4-network-and-updater`, from `main`; items BUG-0002, FEAT-0093 and FEAT-0101 to FEAT-0108 under task version v0.0.5, the log redaction first.

| Item | State | Notes |
|---|---|---|
| Weather, Feed ticker, IPs, World Map | Completed | FEAT-0103, FEAT-0105 to FEAT-0107 and FEAT-0093 (2027-01-02): built and tested, gate green; Weather, the feed and the public address asked their services from the owner's release (`fetch.log`); the owner: "I've seen them work". Not checked by name: the stale mark with the network off, a feed's click |
| Prayer Times | Completed | FEAT-0104 (2027-01-02): built and tested, gate green; e-Solat's times and a fallback step seen in the release's log; the owner: "I've seen them work". Not made: the calculated times compared with JAKIM's published tables and reference tables elsewhere |
| Privacy page | Completed | FEAT-0102 (2026-12-31): the location setting and the Data & Privacy page built and tested, gate green; the owner tried it and said "All work" |
| Updater | Completed | FEAT-0108 (2027-01-02): built and tested; a signed test release found, installed and kept by the running app. Not made: a rollback in the app, which ran in the tests only |


> **Closed 2027-01-02** by the owner, on `feat/m4-network-and-updater`. The desktop checks rest on the owner's word ("I've seen them work", after running the release from day to day); each check that was not made is named below and in its ledger item, its box left open.

| Criterion | Met | How |
|---|---|---|
| 1 Network rules | Yes, one part on word | Tests; the release's `fetch.log` names HTTPS hosts alone, each with its time. Network switched off: tests and word |
| 2 Redaction | Yes | Tests (BUG-0002); no query string and no IP address in any of the release's log files |
| 3 Location | Yes | Tests; the owner tried the page ("All work"). A widget's own place was written to the activity log until BUG-0022, fixed and tested; the log not looked at after it |
| 4 Weather | Yes, one part on word | Tests; search, forecast and air asked in the release. Two of forty requests came inside fifteen minutes, each after a restart (BUG-0023); fixed, and a restart 12.5 minutes after a request asked for none. The stale mark offline: tests and word |
| 5 Prayer Times | In part | e-Solat's times and a fallback step in the release's log; the Hijri date on the owner's word. **Not made:** the calculated times against JAKIM's published tables and reference tables elsewhere |
| 6 World Map and IP | Yes, on word | Tests; the public address asked only after it was switched on. The dot, rings, day/night line and Follow My Location: word |
| 7 Feed ticker | Yes, one part on word | Tests; Bernama's feed asked in the release, a 500 answer among them, without a crash. A click and its question: word |
| 8 Updater | In part | Tests for each refusal, the swap, the rollback and the migration's backup; a signed test release found, installed and kept in the app. **Not made:** a rollback in the running app |
| 9 Budget and gate | Yes | Release of `9f7ad69`: 19.1 MB of 40, 0.18 % of 0.5 % CPU, 82 ms of 300 to the first present; gate green (1006 tests) and CI green on both forges |

## M5 — Polish → v1.0
> **Exit criteria:** PROPOSAL.md §10, success criteria for v1.0.

| Item | State | Notes |
|---|---|---|
| Suggested extra widgets | Pending | |
| Battery saver, full-screen pause, monitor hot-plug | Pending | |
| Golden-image tests for every built-in widget | Pending | |
| Skin-authoring guide, third-party notices | Pending | |
| Signed release and update manifest | Pending | |
