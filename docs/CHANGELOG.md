# Changelog

All notable changes to Zenith Desklet are recorded here. Once releases exist,
the release workflow will prepend a section for every version it publishes,
generated from the Conventional Commit subjects since the previous tag. Do not
edit released sections by hand.

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) · Versioning:
[Semantic Versioning](https://semver.org/).

## Unreleased

- Fixed: a widget's Own Colour accent started from a dull teal; it now starts from the accent the widget is drawn in (FEAT-0033)
- Fixed: the Settings window showed eframe's icon in its title bar and on the taskbar; it now shows Zenith Desklet's (FEAT-0030)
- Fixed: holding the mouse still on the colour wheel sent the same colour to Zenith again on every frame (FEAT-0033)
- The Settings window's Appearance page: the accent, fixed (a hue wheel, a hex field and six Zenith Nova presets) or Windows'; a secondary colour, Auto from the accent (Nova's Offset, Complementary, Split-Complementary, Triadic or Analogous) or Custom; the background and opacity of every widget without its own; and Dark, Light or System, kept in step with the tray. Each change shows on the desktop at once and is saved to `config.toml` (FEAT-0033)
- A widget can have a secondary colour of its own, set from its panel on the Desktop page and saved as `secondary` in `layout.toml`; without one, Auto follows the widget's own accent (FEAT-0033)
- The Desktop page's selected-widget settings are now one tidy panel: name, size and actions on top, Behaviour, Layer and Opacity on the left, Background, Accent and Secondary on the right (FEAT-0033)
- Fixed: dragging a widget on the Settings window's Desktop page didn't snap; a move there now snaps to the grid, the screen edges and the other widgets as a drag on the desktop does, and Alt makes it freeform (FEAT-0031)
- Widget backgrounds: Solid, Transparent, Picture, Acrylic and Mica, per widget from the Desktop page's row or in `layout.toml` (`background`, `background_image`, `opacity`), with defaults in `config.toml`'s `[appearance]`; Acrylic and Mica are the wallpaper behind the widget as Windows places it (fill, fit, stretch, tile, centre, span or a plain colour), blurred and tinted (darker over a light wallpaper, so text stays readable), made again when a move or resize ends, at a DPI change and when the wallpaper changes; a picture is chosen with Windows' Open dialog and fitted to cover the widget (FEAT-0032, ADR-021)
- Widget opacity, 10–100 %, applied as the widget is shown so changing it draws nothing again (FEAT-0032)
- When a widget's acrylic, Mica or picture can't be made it shows a translucent panel, logs why in `render.log`, and Settings says so under its Background (FEAT-0032)
- The Settings window's Desktop page: your monitors in miniature with every widget as it looks now; drag a widget to move the real one, across monitors too, or its edges and corners to resize it, width and height apart; the selected widget's row with its size, Lock, Click-Through, Z-Order, its own accent, Identify (its accent frame flashes three times on the desktop), Edit Widget…, Duplicate and Remove (FEAT-0031)
- Every built-in widget has a minimum size and lays itself out again at any size above it; the size in `layout.toml` is now used when Zenith starts (FEAT-0031)
- Widget pictures reach the Desktop page only while it is open and the window isn't minimised, at most 10 a second per widget (FEAT-0031)
- The settings window, `ZenithDesklet.exe --settings`: opened from the tray's new Settings item, a double-click on the tray icon, a widget's new Edit in Settings, or a second launch of the exe (which used to show every widget); one window per data folder, brought to the front when asked again; all ten pages in the sidebar, each still to be built saying when it comes; Dark, Light and System like the tray; text in the Settings font role (FEAT-0030, ADR-009)
- The settings pipe between Zenith and its settings window: local only, only this user and SYSTEM may open it, each end checks the other runs the same exe, size-limited frames; the window shows "Not connected" while Zenith is down and reconnects every second; Exit from the tray closes it too (FEAT-0030, ADR-031)
- `--self-test` sends every settings message over a real pipe and checks it comes back unchanged (FEAT-0030)
- Zenith Nova's light palette for the settings window (FEAT-0030)
- M2 planned: the settings app spec (`docs/specs/settings-app.md`), M2's eight exit criteria in the roadmap, widget backgrounds added to M2, and items FEAT-0030 to FEAT-0037 under task version v0.0.3
- The animation log (`animation.log`), off by default: each widget's frame clock starting and stopping, with frames, slow frames and draw times, and each frame at `debug` (FEAT-0029)
- Fixed: the levels in `config.toml`'s `[logging]` were read but never used; they now apply when Zenith starts, with `level` for every category not named (the animation log only by name) (FEAT-0029)
- Frame clock lines move from `perf.log` to `animation.log` (FEAT-0029)
- The supervisor: a plain run of `ZenithDesklet.exe` starts the widgets in a hidden child process and starts them again after a crash (after 1, 2, 5, 10, 30 s) or a hang (no heartbeat for 30 s); three ends in two minutes stop it, with a crash report naming the loop and a message box saying where it is; the restarted widgets show "Zenith restarted after a problem" at most once per 10 minutes; tray Exit, a logoff and `taskkill` end both processes cleanly (FEAT-0028, ADR-030)
- Crash reports from the supervisor for a hang or a hard crash, with the last 200 lines of `error.log` and `activity.log`, redacted; the newest 20 reports are kept (FEAT-0028)
- `session/state.toml` records whether the last run ended cleanly (FEAT-0028)
- `scripts/perf-smoke.ps1` starts the app through the supervisor and measures it on its own against 3 MB (FEAT-0028)
- Fixed: closing one widget with Alt+F4 or `taskkill` removed it unsaved; it now closes Zenith cleanly (FEAT-0028)
- Start with Windows, in the tray menu: writes the per-user `Run` value only while it is on and deletes it when turned off; each start points the value at the exe again if the folder moved; Zenith turned off in Task Manager's startup apps is shown and never turned back on; `--autostart` waits `start_delay` (5 s by default) before the widgets appear; a broken `config.toml` never turns it off (FEAT-0027, ADR-029)
- Session restore: a layout change is on disk within a second; the values the widgets showed are saved (`session/values.bin`) and drawn dimmed at the next start until fresh ones arrive, with graphs carrying on after a crash or restart; after five minutes up, `config.toml` and `layout.toml` are kept in `session/last-good/` and used when a file can't be read; `restore_session = false` starts with the default widgets and leaves the last session on disk (FEAT-0026)
- `layout.toml`: the desktop is saved and comes back — each widget's monitor and position (a percentage of the work area), size, lock, click-through, z-order, accent and settings; hand edits, comments and keys Zenith doesn't know are kept; a new desktop writes the file at once (FEAT-0025)
- The widget menu gains Duplicate, Remove... (asks first) and Close (hides that widget until Show All, and stays hidden after a restart) (FEAT-0025)
- `config.toml`: `[snap]` is used by every widget; `[startup]`, `[recovery]` and `[logging]` are read and checked; a value that can't be used, an unknown key and an unknown table are each a warning with the file and the line (FEAT-0025)
- A `config.toml` or `layout.toml` that isn't TOML is reported in a tray notification with the file and the line; Zenith starts with its defaults and leaves the file alone (FEAT-0025)
- `--self-test` checks `config.toml` and `layout.toml`; `scripts/perf-smoke.ps1` measures the fixed six-widget layout (FEAT-0025)
- Removed: the debug switches `ZENITH_DEBUG_CLOCKS` and `ZENITH_DEBUG_CLOCK_ACCENT` (FEAT-0025)
- The seven built-in widgets: Clock, Calendar, Volume, Battery, System Monitor, Disk Space and Network, each a definition (elements, providers, actions) drawn by one host widget; a new desktop shows them in columns, Battery only on a PC that has one, Disk Space with a row per volume present (FEAT-0024, docs/specs/widgets.md)
- Volume: the wheel over the widget changes the volume by 2 % a notch and a click mutes; the level meter is sampled fast only while something plays; when the wheel stops, Windows' default sound plays once so the new volume is heard (FEAT-0024)
- A `calendar` provider (month, weekday heads from Windows' first day of the week, a 6 × 7 grid, today) that is due again just past local midnight; `audio.state` (FEAT-0024)
- Elements: a threshold pair with `crit_at` below `warn_at` is a falling one (battery); date patterns take day and month names; a frame can have rounded corners with a frame line (FEAT-0024)
- Widget windows report a click and the wheel (`WidgetEvent::Clicked`, `Scrolled`) (FEAT-0024)
- Golden images of every built-in widget at 1.0, 1.5 and 2.0: with fixed values, with every value unavailable, and past warn and crit where the widget has thresholds; the self-test draws every built-in widget from sampled values (FEAT-0024)
- Debug builds: `ZENITH_DEBUG_FAULT` takes a provider (`error:3:cpu`); `ZENITH_DEBUG_BATTERY=1` shows the Battery widget on a PC without a battery; `ZENITH_DEBUG_THRESHOLDS` and `ZENITH_DEBUG_CLOCK_SUFFIX` are gone with the hand-built clock (FEAT-0024)
- Removed: the M0 `ClockRenderer`, `ClockFace` and `TimeFormat::widest`, replaced by the Clock definition (FEAT-0024)
- System providers: `cpu` (the figure Task Manager shows, with every core), `memory`, `gpu` (load, name and dedicated memory), `disks` (each volume by letter), `diskio`, `network` (rates, totals and the adapters counted), `battery` and `audio` (volume, mute and peak), each with its keys documented in docs/specs/providers.md; hardware a PC lacks reads as unavailable with its reason, never as an error (FEAT-0023)
- The battery is sampled when Windows reports a change, not on a timer: providers can be event-driven (`Provider::event_driven`, `Scheduler::poke`) (FEAT-0023)
- Decided: system figures come from Zenith's own Windows calls, not the `sysinfo` crate (ADR-027); DESIGN §2 and §7 reworded (FEAT-0023)
- The self-test samples every system provider twice and fails if one errors or never publishes a key it promises (FEAT-0023)
- Debug builds: `ZENITH_DEBUG_PROVIDERS=1` shows a panel of every provider's values in place of the clock (FEAT-0023)
- Widget types and instances: every widget on the desktop is an instance with an id of its own (`clock#1`, `clock#2`), a name, an accent override and its own settings over its type's defaults; the logs name the instance (`[widget=clock#2]`) (FEAT-0022, DESIGN §4.5)
- Several widgets at once: each widget window keeps its own lock, click-through, z-order and place, and dragging one snaps to the others; one hidden control window takes the tray's commands, Exit and a second launch, so Hide All, Lock All and Exit reach every widget (FEAT-0022)
- Widgets showing the same data share one data source: three clocks start one `time` provider (FEAT-0022)
- Changed: the tray says Unlock All only once every widget is locked, and Hide All while any is shown (FEAT-0022)
- Fixed: the bus's dirty marks are taken at every notification whichever widgets are shown, so a hidden widget can no longer hold up the others' redraws (FEAT-0022)
- Static and dynamic layers: labels, meter tracks and glow are drawn once and kept; a value change paints only the elements that changed, each over its own piece of the kept layer, and a draw where nothing changed presents nothing (FEAT-0021, docs/specs/elements.md §4.11)
- Meters can move to a new value (`animate = { ease, ms }` on `bar` and `arc`), driven by a frame clock that runs only while something moves and stops when the last move arrives (FEAT-0021)
- Glow (`glow = { radius, strength }`) on bars, rings and labels, blurred once and cached; a meter's glow follows its lit part and takes the value's colour (FEAT-0021)
- `[appearance] animations = false` and Windows' "Animation effects" setting both make meters jump instead of move (FEAT-0021)
- Changed: a lit ring is now painted over its track, so the edges of lit segments differ by a shade; the three arc golden images were redrawn (FEAT-0021)
- Changed: DESIGN §13.3 and §13.4 say what the static layer and a glow are as built: a meter's lit part glows from a cached blur, and a layout that moves a label redraws the static layer (FEAT-0021)
- Elements: `text`, `bar`, `arc`, `graph`, `histogram`, `image` and `group` (absolute, row, column and grid layout) are drawn by `zenith-render` from a definition, the theme and the values of the keys they bind; a missing or unavailable value draws `--` or the empty track, never a stale number (FEAT-0020, docs/specs/elements.md)
- One formatter for every text: `{key:spec}` with decimals, `bytes`, `rate`, `duration`, `time` and `date` (Windows' own time format and short date), and tabular digits for any text that shows a value (FEAT-0020, ADR-026)
- Image files are decoded by Windows (WIC) off the UI thread: PNG, JPEG, BMP, GIF and ICO by their first bytes, at most 20 MB and 4096 × 4096 pixels (FEAT-0020, ADR-026)
- Golden images of every element at 1.0, 1.5 and 2.0 scale (`crates/zenith-render/tests/golden/`); `ZENITH_UPDATE_GOLDEN=1` rewrites them (FEAT-0020)
- Changed: DESIGN §4.3's text example used a printf-style spec; it is `"{cpu.total:.0}%"` (ADR-026)
- Fonts: the clock is drawn in Orbitron, the built-in skin's display font, with every digit in a cell of the same width so the time doesn't shift; `[fonts]` in `config.toml` picks a font per role (`settings`, `widget_text`, `widget_display`, `widget_mono`, `dock_labels`) as `default`, `bundled:<id>` or `system:<Family Name>`, the emoji style (`emoji:noto-color`, `emoji:twemoji`, `plain`) and `use_my_fonts_in_every_skin` (FEAT-0019, DESIGN §13.2)
- Fonts: any font installed in Windows can be used by its family name, found through DirectWrite and loaded only when something draws with it; a chosen font that isn't on this PC is replaced by the role's default, with one notification from the tray icon and one `render` log line, and the choice is kept (FEAT-0019)
- Fonts: emoji are drawn in colour inside any text, and a glyph the chosen font lacks comes from JetBrains Mono, then Segoe UI (Arabic shapes right to left), then the emoji font; these are loaded when the first glyph is missing (FEAT-0019)
- Changed: DESIGN §13.2's missing-font notice is a tray notification until the settings app exists, and its glyph fallback names the bundled default (ADR-015 amendment)
- Theme tokens and the accent: every colour a widget draws comes from a token (`accent`, `accent_alt`, `text`, `text_dim`, `warn`, `crit`, `bg`), resolved element → widget → skin → global theme; `[appearance] accent_mode = "fixed"` (Zenith Nova's cyan by default, or `accent = "#RRGGBB"`) or `"windows"`, which follows the Windows accent colour live; `warn_at` and `crit_at` switch an element to the `warn` and `crit` colours (FEAT-0018, DESIGN §4.4)
- App theme: a Theme submenu in the tray (Dark, Light, System) themes Zenith's tray menu and the widgets' right-click menu, is saved to `config.toml` at once and remembered at the next start; System follows Windows (FEAT-0018, ADR-025)
- `config.toml` is read for the first time: `[appearance]` only; a value that can't be used is replaced by its default with a warning naming the file and line, and a file that isn't TOML is reported and never written over. Saving the theme keeps the rest of the file, comments included (FEAT-0018, ADR-019 amendment: `toml_edit`)
- Changed: DESIGN §8.3's example showed `accent_mode = "windows"`; the default is `fixed`, as the owner chose on 2026-12-17
- Proposal, design and roadmap written from `Ideas.md` (`docs/PROPOSAL.md`, `docs/DESIGN.md`, `docs/ROADMAP.md`)
- Design: start with Windows, last-session restore, a crash and hang supervisor with safe mode, and logging by category
- Design: a macOS-style dock with custom icons and icon packs
- Design: every widget type can be added any number of times; the Log Scroller reads the Windows Event Log, Zenith's own logs or any log file, one or several per instance
- Design: bundled fonts plus any installed font, chosen per role (settings, widget text, display, mono, dock labels) and per widget
- Design: no fallback data folder — a non-writable `ZenithDeskletData/` is refused with a clear message; `--self-test` defined
- Bundled fonts added with their licences: JetBrains Mono, Fira Code and BitstromWera Nerd Fonts, Noto Color Emoji, Twemoji (`assets/fonts/`)
- Agent scaffolding adapted from OmniToaster: `CLAUDE.md`, `.claude/` rules, commands, agents and templates
- Ledger files: `docs/TASKS.md` (M0 filed as FEAT-0001–FEAT-0009), `docs/CHECKLIST.md`, `docs/GOTCHAS.md`, `docs/DECISIONS.md` (ADR-001–ADR-018)
- Open questions answered: every widget is a live, multi-source, interactive card; Windows 10 supported (ADR-018); Rhai (ADR-010 accepted); English only; log retention defaults kept; the built-in skin gets its own display font
- Design: Prayer Times uses JAKIM e-Solat inside Malaysia with OmniToaster's fallback order, the JAKIM method and Shafi'i Asr by default, and no audio alert (DESIGN §7.4, ADR-016)
- Design: the dock lives alongside the Windows taskbar and FlexTaskbar as a well-behaved AppBar; no option to hide the taskbar (DESIGN §7.2)
- Hosting decided: Forgejo `origin` with a GitHub mirror and CI on this machine, as OmniToaster (ADR-017)
- Orbitron (SIL OFL 1.1) added as the built-in skin's display font, with its licence (`assets/fonts/`, ADR-015 amended)
- Repository config: `.gitignore`, `.gitattributes`, `rust-toolchain.toml`, `.cargo/config.toml`, `deny.toml`; MIT licence
- Design: a Code Scroller widget type scrolls any text, code or file (huge files streamed, non-text as a hex dump), continuously or one round, smooth or typewriter, with the speed set per instance (DESIGN §7.5, ROADMAP M3)
- CI/CD for Forgejo and the GitHub mirror: CI and release workflows on both forges, release scripts, the signed `latest.json` asset contract, and the setup guide for the signing key and mirror token; releases stay off until switched on (FEAT-0010, `docs/specs/ci-cd-and-releases.md`, ADR-017 amended)
- Cargo workspace: `apps/zenith` (builds `ZenithDesklet.exe`), `zenith-core`, `zenith-render`, `zenith-platform-win` and `zenith-log`; release profile with LTO and strip; a manifest test that fails on a `path` dependency carrying a `version` (FEAT-0001)
- Tray icon with Hide All/Show All, Lock All/Unlock All and Exit (Exit moved there from the widget's menu); the exe carries the app icon; one copy per Windows session, and launching it again shows the running copy's widgets; a killed run's tray icon is removed on the next start if Windows still shows it (FEAT-0009, ADR-019 amendment)
- Clock widget on the desktop: the time in Windows' own format, drawn with `tiny-skia` and `cosmic-text` in the bundled JetBrains Mono, redrawn once a second on the second boundary and at no other time; drag with snapping, a right-click menu with Lock, Click-Through (Ctrl over the widget still reaches it), Z-Order and a temporary Exit; redrawn on a DPI change and brought back onto a monitor if it is on none. Idles at 1.6 MB private memory (FEAT-0008, ADR-019 amendment, ADR-023, ADR-024)
- Drag snapping: a dragged widget snaps to a grid, the edges of the monitor's work area and other widgets, each on or off, with an edge gap and a widget gap (0 = flush); all off is freeform, and Alt makes one drag freeform (FEAT-0013, DESIGN §5.3, §8.3 `[snap]`)
- On-desktop z-order spike: a top-level widget window owned by `Progman` and kept at the bottom survives Win+D, Win+M, virtual desktops and an Explorer restart; our attempt at a child of the desktop's own windows drew nothing (FEAT-0007, ADR-022)
- Acrylic and Mica spike: system backdrops show flat on a never-activated widget window, so widgets draw both from a blurred crop of the wallpaper, on Windows 10 and 11 alike (FEAT-0006, ADR-021, ADR-018 amended)
- Present-path spike: `UpdateLayeredWindow` at 1.4 MB against DirectComposition at 16.7 MB for one widget; layered windows chosen (FEAT-0005, ADR-020, ADR-008 amended)
- The app icon: `assets/icon/zenithdesklet.png` master, `ZenithDesklet.ico` (16–256) and PNGs (16–512) generated by `scripts/generate-icons.ps1`; shown in the README (FEAT-0012)
- The portable data folder: `ZenithDeskletData` beside the exe or `--data-dir`, proven writable with a unique probe file, refused with a message naming the folder and nothing left behind; `\\?\` stripped on both sides of every path comparison (FEAT-0002)
- Logging by category (activity, error, render, config, supervisor, perf) on a background thread with 2 MB rotation, a dropped-lines note and a flush that waits; a crash report on panic with the version, Windows build, backtrace and last 200 lines, the data and exe folders redacted (FEAT-0003, ADR-012 amended)
- Command line: `--data-dir`, `--host`, `--version`, `--help`, `--self-test`; an unknown argument is named; the release exe prints to the terminal that started it without breaking captured output (FEAT-0004)
- ADR-019: the libraries M0 adds (`windows`, `thiserror`, `tracing`, `tracing-subscriber`, `toml` for tests)
- The executable is named `ZenithDesklet.exe` (was `zenith.exe`), including the release asset the updater downloads; until the supervisor arrives in M1, a plain run starts the host (CR-0001, DESIGN §3)
- Milestone M0 closed: its exit criteria met on the final build (1.9 MB and ~0 % CPU idle, self-test and gate green, spikes 1–5 in ADR-020–ADR-024); spike 6, full-screen detection, deferred to M5; checking Forgejo's release secrets filed as FEAT-0014 for M4
- Milestone M1 started: exit criteria confirmed, FEAT-0015–FEAT-0029 filed under v0.0.2; the analog clock face moves to M3, the Calendar's Hijri date to M4 and `.ics` events to M5
- Perf-smoke: `scripts/perf-smoke.ps1` measures the idle release host's private working set, CPU (4-core basis) and startup to the first widget present against DESIGN §14 in CI on both forges; a CI probe showed both runners can present a widget window; the widget now logs its first present under `perf` and a failed present under `render` instead of ignoring it (FEAT-0015)
- The data bus, the scheduler and the worker pool: providers publish values, widgets redraw only when a value moves past their epsilon, one notification per batch; providers are shared by kind and parameters at the shortest interval asked; hiding the widgets pauses their providers; the clock now runs on the bus from a `time` provider in the new `zenith-providers` crate; a `provider` log category (FEAT-0016, ADR-019 amendment)
- Provider fault isolation: a data source that panics, fails or hangs no longer stops the app or freezes its widget. The widget shows dashes ("unavailable" or "timed out"), the source is retried after 5 s, 30 s, 2 min, then every 10 min, and a good sample puts it back on its schedule. A caught panic is logged, not written as a crash report (FEAT-0017)
