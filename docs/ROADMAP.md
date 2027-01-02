# Zenith Desklet — Roadmap & Plan

> Status: Draft v0.1 · 2026-12-13 · See [PROPOSAL.md](PROPOSAL.md) and [DESIGN.md](DESIGN.md)
> Durations assume one developer working part-time. They are rough estimates, not commitments.

## Milestones

### M0 — Platform spikes (≈ 1–2 weeks)
*Goal: settle the risky Windows questions before building on them.*

- [x] Cargo workspace skeleton (`zenith-core`, `zenith-render`, `zenith-platform-win` and `apps/zenith`).
- [x] One borderless widget window that shows a **clock** rendered with `tiny-skia` and `cosmic-text`.
- [x] Present-path spike: `UpdateLayeredWindow` compared with DirectComposition. Measure RAM, CPU and visual quality ([DESIGN §5.2](DESIGN.md#52-prototype-spikes-m0-all--spike)).
- [~] Acrylic and Mica on a non-activated popup, Windows 11 and Windows 10. *(Partial: Windows 11 checked; Windows 10 not checked on this machine — ADR-021.)*
- [x] "On desktop" z-order that survives Win+D and an Explorer restart.
- [x] Click-through when locked, drag to move, per-monitor DPI.
- [x] Tray icon with Show, Lock and Exit.
- [x] Portable data-folder resolution with the writability probe; a clear error and exit when the folder isn't writable (no fallback location).
- [x] Command line: `--data-dir`, `--host`, `--version`, `--help`, and `--self-test` (headless smoke check used by the gate and CI).
- [x] Basic logging setup (`zenith-log`): category files, levels, rotation. Later work plugs into it from day one.
- [x] Panic hook that writes a crash report.

**Exit criteria:** the clock widget idles at < 15 MB and ~0 % CPU; `--self-test` passes; the gate is green; the spike findings are recorded as ADRs in [DECISIONS.md](DECISIONS.md).

*Met 2026-12-16; the evidence is in [CHECKLIST.md](CHECKLIST.md). Spike 6 (full-screen detection) was not run in M0 and moves to M5.*

### M1 — Engine core, system widgets, session restore and supervisor (≈ 4–5 weeks)
- [x] `Value`, `Provider`, data bus with change detection, scheduler and worker pool.
- [x] Element set: `text`, `bar`, `arc`, `graph`, `histogram`, `group`, `image`.
- [x] Theme tokens and accent system: fixed colour, Windows accent and thresholds.
- [x] Fonts: bundled fonts embedded, font ids (`bundled:`, `skin:`, `system:`), roles, precedence, glyph fallback chain, emoji drawing; missing system fonts fall back with a notice (DESIGN §13.2).
- [x] Static and dynamic layer caching, plus a frame clock for animations.
- [x] Widget types vs instances from the start: instance ids, per-instance settings and overrides, several instances of one type sharing providers.
- [x] Hard-coded widget definitions (TOML loading comes in M3) for **System Monitor, Clock, Calendar, Disk Space, Network, Battery and Volume**.
- [x] `config.toml` and `layout.toml` persistence, plus the widget context menu.
- [x] **Session restore**: debounced atomic saves, per-widget settings, `last-good` copy, cached values for instant display.
- [x] **Start with Windows**: Run key on/off, path fix after the exe moves, start delay, `StartupApproved` check.
- [x] **Supervisor**: single instance, `--host` child, heartbeat, crash and hang restart with backoff, clean exit, crash reports.
- [x] Provider fault isolation (`catch_unwind`, timeouts, retry with backoff).
- [x] Logging for all categories in use so far: activity, error, provider, render, animation, config, supervisor, perf.
- [x] Perf-smoke tool and budgets in CI.

**Exit criteria** (confirmed by the owner, 2026-12-16), each on a release build with `--data-dir ./tmp-data`:

1. A fixed six-widget layout (System Monitor, Clock, Calendar, Disk Space, Network, Volume; Battery hides itself on a desktop) idles **under** DESIGN §14: < 40 MB private working set and < 0.5 % CPU normalised to 4 cores (about 1.2 s of CPU in 60 s), with no audio playing. Perf-smoke measures it; +20 % is only CI's failure line.
2. Startup to widgets visible < 300 ms with cached values (process start to the first present, logged under `perf`). The supervisor stays < 3 MB and ~0 % CPU, measured on its own.
3. Killing the host at random points brings the widgets back in < 2 s with the saved layout; a hang (no heartbeat for `hang_timeout`) restarts it; tray Exit, `WM_CLOSE` and `WM_QUERYENDSESSION`/`WM_ENDSESSION` exit cleanly (a real logoff checked by the owner or recorded as not made).
4. Start with Windows: the value is written when turned on, removed when turned off and fixed after the folder moves; a start disabled in Task Manager is reported, not overridden.
5. Every built-in widget passes `.claude/rules/ui.md`'s screen checklist except item 7 (the settings preview, M2); checks this machine can't make are recorded as not made.
6. `--self-test` samples every built-in provider (`Unavailable` passes; an error or a panic fails) and renders every built-in widget; the gate is green on both forges.

### M2 — Settings app (≈ 3 weeks)
- [x] `ZenithDesklet.exe --settings` (egui) and the named-pipe IPC.
- [x] Desktop page: a multi-monitor preview built from live widget snapshots, with drag and resize.
- [x] Appearance page: accent picker, presets, a secondary colour (Auto by harmony or Custom), background mode, opacity (secondary colour added by the owner, 2026-12-21).
- [x] Font pickers per role and per widget instance: bundled and installed fonts (DirectWrite scan on a worker thread), live preview, emoji style, "Use my fonts in every skin".
- [x] Widgets gallery: add (always a new instance), duplicate, rename, remove; per-instance settings panel.
- [x] Startup & Recovery page: autostart, restore session, auto-restart, crash history.
- [x] **Logs page**: live viewer with category, level, widget and text filters; per-category levels; Export logs (redacted).
- [x] Widget backgrounds: solid, transparent, image, acrylic and Mica (added by the owner, 2026-12-20).
- [x] Your own backdrop picture for acrylic and Mica in place of Windows' wallpaper, copied into the data folder (FEAT-0038, added by the owner, 2026-12-21).

The spec is [specs/settings-app.md](specs/settings-app.md).

**Exit criteria** (confirmed by the owner, 2026-12-20), each on a release build with `--data-dir ./tmp-data`:

1. `--settings` opens from the tray and from a double-click on the exe while the host runs; a second request focuses the open window. Settings stays < 120 MB while open, and no settings process is left after closing it. The host still meets M1's idle budget with settings closed.
2. IPC: the pipe is local and this user's only; a malformed message is rejected and logged, never crashing the host. If the host is killed while settings is open, settings shows "disconnected" and reconnects after the supervisor restarts the host.
3. Desktop page: the preview shows every monitor and every visible widget from the host's snapshots; a drag or resize in the preview moves the real widget and is saved within 1 s; Identify flashes it; `.claude/rules/ui.md` item 7 (preview equals the real thing) passes for every built-in widget.
4. Appearance and fonts: a change to the accent (fixed or follow Windows), background mode, opacity or a role's font applies live and survives a restart; the installed-font list is built on a worker thread, so the window never stalls; settings follows Dark, Light and System.
5. Widgets: Add, Duplicate, Rename and Remove (with confirmation) each show live and are saved; each built-in widget has its own settings panel; the Volume beep can be switched off.
6. Startup & Recovery: Start with Windows writes and removes the Run value as the tray does, and "Disabled by Windows" is shown; restore session and auto-restart are saved; crash history lists `crash/` and opens a report.
7. Logs: the live view filters by category, level, widget and text; a level change applies to the running host without a restart; Export logs writes a redacted zip inside the data folder.
8. `--self-test` covers the IPC messages without opening a window, and the gate is green on both forges.

### M3 — Skin format, scripting, import/export, dock (≈ 4–6 weeks)
- [x] TOML skin and widget schema with validation and helpful errors.
- [x] Hot reload of skins and config.
- [x] Rhai sandbox for custom providers, with the permission manifest enforced.
- [x] `.zdpack` export (skin, skin + layout, all settings — with the backdrop picture in `wallpapers/`, FEAT-0038) and import with the review dialog.
- [x] Remaining elements: `table`, `console`, `chart`, `anim`.
- [x] Analog clock face (moved from M1 by the owner, 2026-12-16; built in M2 as FEAT-0040 at the owner's request, 2026-12-22).
- [x] **Dock**: app/folder/file/action items, icon extraction and cache, custom icons and icon packs, magnification, running indicators, drag-in/reorder/drag-out, auto-hide, optional AppBar space reservation, dock settings page. Checked beside the Windows taskbar **and** FlexTaskbar on the same edge, including an Explorer restart.
- [x] **Zenith Nova** built-in skin (v1 artwork).
- [x] **Log Scroller**: `eventlog`, `zenith` and `file`/`folder` sources, merged timelines, filters, parsing, highlight rules, rate-limited redraws. (`command` came too, with WSL and SSH.)
- [x] **Code Scroller**: `file`/`folder`/`text`/`sample` sources streamed through a bounded read-ahead buffer, Continuous and One Round, Smooth Scroll and Typewriter, speed in Settings and with Ctrl + wheel, built-in syntax colours, hex view for non-text files, and the frame clock stopped whenever it isn't visibly scrolling (DESIGN §7.5, §14).
- [x] Fuzzing of the importer and the loader.
- [x] **Safe mode**: crash-loop detection, suspect skin/widget named, Disable it / Restore last good / Try again.
- [x] `skin` log category: validation warnings, script output and errors.
- [x] **Skins hold the look** (CR-0003; owner, 2026-12-23): one skin is current and changes to the look save to it; skins are made from scratch or duplicated, and deleted, except the built-in one; a Skins page. A skin holds the layout too (question 18, answered 2026-12-23). The built-in and imported skins are read-only and edited through a copy (question 19, answered 2026-12-25).

**Exit criteria** (confirmed by the owner, 2026-12-25), each on a release build with `--data-dir ./tmp-data`:

1. Skins load from TOML: the built-in widgets are defined in `skins/zenith-nova/`, embedded in the exe and extracted to `ZenithDeskletData/skins/` on first run, and draw as they did (the golden images of M1 and M2 unchanged). A malformed file fails with a message naming the file and the line, never a panic; an unknown field warns in the `skin` log.
2. Hot reload: saving a skin file or `config.toml` shows on the desktop within 1 s, without a restart and without a poll loop; a broken edit keeps the last good version drawn and says what is wrong.
3. Rhai: a scripted provider feeds a widget. The operation, call-depth, memory and time limits each stop a script and badge its widget, nothing more; a file outside the skin's `assets/` and a host not in `[permissions].network` are refused; a sensitive provider runs only after the user approves it.
4. Packs: Skin Only, Skin + My Layout and All Settings (with the backdrop picture) export, and import through a review dialog that shows the manifest, the permissions and the file list before anything is extracted. Zip-slip paths, drive letters, device names and oversize entries are rejected, with a test proving where files land; an export imports again on a different monitor layout; paths outside the data folder are left out unless the user ticks Include.
5. Skins hold the look (CR-0003): one skin is current and a change to the look saves to it; a skin is made from scratch or duplicated, renamed and deleted; the built-in and imported skins are read-only and edited through a copy; switching skins rearranges the desktop, with Keep My Layout; a Skins page.
6. Elements: `table`, `console`, `chart` and `anim` have golden images at 1.0, 1.5 and 2.0, and the frame clock stops when no `anim` is running.
7. Dock: app, folder, file and action items; icons extracted off the UI thread and cached; custom icons and icon packs; magnification that moves neighbours smoothly; running indicators; drag-in, reorder and drag-out; auto-hide; AppBar space only when that option is on; a Dock settings page. It works beside the Windows taskbar and FlexTaskbar on the same edge and after an Explorer restart; a launch target from an imported pack is confirmed once; idle CPU ~0 %.
8. Log Scroller and Code Scroller: every source in DESIGN §7.3 and §7.5 except `command`; filters and highlight rules; a tailed file is never locked; redraws are rate-limited and the frame clock stops when nothing scrolls; the DESIGN §14 budgets for both hold.
9. Safe mode: three crashes in two minutes start safe mode instead of another restart, the suspect skin or widget is named, and Disable It, Restore Last Good and Try Again each do what they say.
10. The importer and the TOML loader are fuzzed without a crash; `--self-test` loads and validates the built-in skin from its files; the fixed six-widget layout still meets M1's idle budget; the gate is green on both forges.

*Met 2026-12-31, parts of criteria 3, 4 and 7 on the owner's word; the evidence is in [CHECKLIST.md](CHECKLIST.md).*

### M4 — Network and location widgets + updater (≈ 3 weeks)
- [x] Weather (Open-Meteo, with geocoding search), Feed ticker, Local and Public IP, World Map with pin and day/night terminator.
- [x] Prayer Times (DESIGN §7.4): JAKIM e-Solat inside Malaysia with the cache → stale cache → bundled (if JAKIM's terms allow) → calculated fallback; local calculation elsewhere, JAKIM angles and Shafi'i Asr by default; Hijri date; the source shown on the widget; no audio. Validate against JAKIM's published tables for several zones and against reference tables elsewhere.
- [x] Calendar: JAKIM's Hijri date beside the Gregorian one (moved from M1 by the owner, 2026-12-16). Umm al-Qura's, and sixteen other calendars, came in M3 at the owner's request (FEAT-0064, 2026-12-27).
- [x] Privacy page with all network and location toggles.
- [x] Updater: manifest, SHA-256 plus minisign verification, apply through the supervisor, rollback if the new version crash-loops, migrations.
- [x] `fetch` and `update` log categories with redaction.

**Exit criteria** (confirmed by the owner, 2026-12-31), each on a release build with `--data-dir ./tmp-data`:

1. Network rules: every request is HTTPS with a timeout, on a worker thread, and logged under `fetch`. With Network switched off in Data & Privacy nothing is sent.
2. Redaction: with `redact` on, public IPs, coordinates and URL query strings are masked in the log files and in crash reports (BUG-0002).
3. Location: manual by default; Windows or an IP service is asked only after the user turned it on. The place never reaches a log, and reaches a pack only with Include ticked.
4. Weather: city search, the weather now and a five-day strip, never fetched more often than every 15 minutes; offline it shows the cached values marked as stale.
5. Prayer Times: JAKIM's times for a Malaysian zone, each fallback step labelled on the widget; calculated times within three minutes of JAKIM's published tables for several zones and matching reference tables for cities elsewhere, for both Asr schools. The Calendar shows JAKIM's Hijri date.
6. World Map and IP: the map shows the blinking dot, its signal rings and the day/night line, and Follow My Location works on Planet and Earth (FEAT-0093). Local IPs refresh on a network change; the public IP is off until enabled.
7. Feed ticker: feeds the user added scroll as a ticker or a card list; a click opens the link after one confirmation per domain; a broken feed shows an error and never crashes the widget.
8. Updater: a signed test manifest is found, downloaded and verified; a wrong hash or signature is rejected; the supervisor swaps the exe and rolls back when the new version crash-loops; a config migration makes a backup first. Tried against a local signed test release; switching real releases on is FEAT-0014, when the owner chooses.
9. Budget and gate: the fixed six-widget layout still meets M1's idle budget, `--self-test` covers the new providers without the network, and the gate is green on both forges.

Build order: BUG-0002; the fetcher, the location setting and the Data & Privacy page; Weather; Prayer Times with the Hijri date; World Map and Follow My Location; IP; Feed ticker; the updater.

*Met 2027-01-02, the desktop checks on the owner's word; a rollback in the running app and the comparison with JAKIM's published tables (in the Prayer Times line above) were not made. The evidence is in [CHECKLIST.md](CHECKLIST.md).*

### M5 — Polish → v1.0 (≈ 2–3 weeks)
- [ ] Suggested extras, top-priority first: **Now Playing, Top Processes, World Clocks, Ping, Sunrise/Moon, Pomodoro**. Then the **HUD Cockpit** composite. Then the others of DESIGN §7.1, among them the eleven of 2026-12-29 (FEAT-0078 to FEAT-0088), in the order the owner chooses.
- [ ] Battery-saver mode, pause while a full-screen app runs, multi-monitor hot-plug handling.
- [ ] Golden-image tests for all built-in widgets.
- [ ] Calendar: events from a local `.ics` file (moved from M1 by the owner, 2026-12-16).
- [ ] Docs: a skin-authoring guide with an example skin, and third-party licence notices.
- [ ] Signed release build and GitHub Release with the update manifest.

### Later (post-1.0, unordered)
- WASM provider plugins with a capability-based host API.
- A Direct2D/DirectWrite renderer backend, if profiling justifies it.
- A one-way **Rainmeter `.ini` importer** for simple skins (text, bar, roundline, line meters).
- A skin gallery website.
- A Linux (Wayland layer-shell) or macOS port of the host on top of the platform-agnostic crates.
- Hardware temperatures through an optional companion service.

## Suggested build order inside M1

```
zenith-core::Value ─► Bus (diff + subscribe) ─► Scheduler ─► cpu/memory providers
        │                                                         │
        └────► zenith-render elements ─► layer cache ─► widget window present ◄┘
```

Get **one** value flowing end to end (CPU % shown as text) before adding any more elements or providers.

## Open questions

1–21 are answered: 1–17 (1–11 on 2026-12-13, 12–16 on 2026-12-16, 17 on 2026-12-20), each answer recorded in the document
it changes; 18 on 2026-12-23, 19 and 20 on 2026-12-25, 21 on 2026-12-31.

1. ~~**SitDeck.**~~ Answered: every widget is a live, multi-source, interactive card ([PROPOSAL §8](PROPOSAL.md#8-inspiration-notes), [DESIGN §7](DESIGN.md#7-widget-catalogue)). No SitDeck widget, layout or style is copied.
2. ~~**Neon Space.**~~ Answered: an original neon/HUD skin, Zenith Nova; nothing of *Neon Space* is reused.
3. ~~**Windows 10 support.**~~ Answered: Windows 10 is supported in v1, with degraded effects ([PROPOSAL §5](PROPOSAL.md#5-target-platform), ADR-018).
4. ~~**Prayer Times defaults.**~~ Answered: JAKIM method and Shafi'i Asr by default; no audio alert; JAKIM e-Solat inside Malaysia with OmniToaster's fallback order ([DESIGN §7.4](DESIGN.md#74-prayer-times-sources-and-fallback), ADR-016).
5. ~~**Plugin language.**~~ Answered: Rhai (ADR-010, accepted).
6. ~~**Distribution and hosting.**~~ Answered: the same setup as OmniToaster — Forgejo as `origin` with version authority, a GitHub mirror, CI on this machine, releases published from `main`, each forge's build updating from its own forge, and no code-signing certificate for now (SHA-256 and minisign published instead; the SmartScreen warning is an accepted risk) (ADR-017).
7. ~~**Log retention.**~~ Answered: the proposed defaults — 2 MB × 5 files per category, 14 days, the animation log off, a minidump only when `write_minidump` is turned on ([DESIGN §12](DESIGN.md#12-logging-and-diagnostics)).
8. ~~**Dock and the taskbar.**~~ Answered: the dock lives alongside the Windows taskbar and the owner's FlexTaskbar; no option to hide the taskbar ([DESIGN §7.2](DESIGN.md#72-dock-macos-style-app-launcher)).
9. ~~**Licence.**~~ Answered: **MIT** ([LICENSE](../LICENSE)). Dependencies must be permissively licensed (`deny.toml`).
10. ~~**Languages.**~~ Answered: English only. No locale files and no translation keys.
11. ~~**Built-in skin fonts.**~~ Answered: Zenith Nova gets its own display font, *Orbitron* (OFL), confirmed and downloaded with its licence into `assets/fonts/`; no separate Arabic face ([DESIGN §13.2](DESIGN.md#132-fonts)).
12. ~~**M1 exit criteria.**~~ Answered 2026-12-16: the six criteria under M1.
13. ~~**Crash loop before safe mode.**~~ Answered 2026-12-16: in M1 the supervisor stops after `max_restarts` within `crash_window`, writes a report naming the loop and exits; safe mode arrives in M3.
14. ~~**M1 widget extras.**~~ Answered 2026-12-16: Volume's scroll-to-change and click-to-mute are in M1; the analog clock face moves to M3, the Hijri date on Calendar to M4 and `.ics` events to M5. On 2026-12-22 the owner asked for the clock's faces in M2 (FEAT-0040).
15. ~~**Perf-smoke in CI.**~~ Answered 2026-12-16: probe first whether CI can present a window on both forges, then run perf-smoke windowed in CI or headless there with the windowed run a local gate step (FEAT-0015).
16. ~~**App theme.**~~ Answered 2026-12-16: Dark / Light / System, dark by default, chosen from a Theme submenu in the tray from M1 (Settings → Appearance in M2). It themes Zenith's own menus now and the settings window in M2; widgets keep the dark Zenith Nova palette. Built with FEAT-0018.
17. ~~**M2 scope and exit criteria.**~~ Answered 2026-12-20: the eight criteria under M2; image, acrylic and Mica widget backgrounds are built in M2; resizing a widget sets its width and height separately and the widget reflows; the Logs page tails the log files; the settings pages of later milestones are listed with a note saying when they come ([specs/settings-app.md](specs/settings-app.md)).
18. ~~**Does a skin hold the layout?**~~ Answered 2026-12-23: yes — a skin holds which widgets are placed and where as well as the look, so switching skins rearranges the desktop, with a "Keep My Layout" choice when switching (CR-0003).
19. ~~**Is an imported skin read-only like the built-in one?**~~ Answered 2026-12-25: both through a copy — an imported skin and the built-in one stay read-only, and changing either makes the user's own copy, so an update and the permission approvals stay tied to what was imported (CR-0003).
20. ~~**M3 exit criteria and order.**~~ Answered 2026-12-25: the ten criteria under M3; the skin format is built first, then skins holding the look, Rhai, packs, the new elements, the scrollers, the dock and safe mode.
21. ~~**M4 exit criteria and order.**~~ Answered 2026-12-31: the nine criteria under M4 and its build order; the updater is tried against a local signed test release, and no JAKIM data is bundled.
