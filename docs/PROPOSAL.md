# Zenith Desklet — Proposal

> Status: Draft v0.1 · 2026-12-13
> Companion docs: [DESIGN.md](DESIGN.md) (architecture and specs) · [ROADMAP.md](ROADMAP.md) (milestones)
> Source idea: [../Ideas.md](../Ideas.md)

## 1. Summary

Zenith Desklet is a **portable, lightweight desktop-widget engine for Windows, written in Rust**. It fills the same role as Rainmeter: skins and widgets live on the desktop and show system stats, time, weather, feeds and more. It differs from Rainmeter in four ways:

- **Modern Windows visuals.** Widgets support acrylic and Mica backdrops, per-widget accent colours and smooth animation.
- **One accent system.** A single accent colour (or a palette) feeds text, lines, outlines, graphs, charts and meters.
- **A first-class settings app.** It shows a live preview of the desktop, places widgets by drag-and-drop, imports and exports settings, and updates the app from inside.
- **Portable by default.** Everything lives in `ZenithDeskletData\` next to the executable: copy the folder to another PC and you're done.

## 2. Problem

Rainmeter is powerful, but:

- Skins are hand-written `.ini` files. Customising colours or layout usually means editing text.
- It was not built for modern Windows materials (acrylic, Mica) or high-DPI multi-monitor setups.
- Plugins are native DLLs, so a downloaded skin can run arbitrary code.
- Nothing lets you preview and arrange every widget on one screen.

Zenith Desklet keeps the good part, a skinnable widget engine driven by data, and fixes the rest.

## 3. Goals

| # | Goal | How we measure it |
|---|------|-------------------|
| G1 | **Lightweight** | Idle with 6 typical widgets: **< 40 MB RAM** (private working set), **< 0.5 % CPU** on a 4-core machine, GPU ≈ 0 when nothing animates. A widget that is visibly animating is outside the idle figure and has its own budget; a Code Scroller that is scrolling may use up to 1.5 % ([DESIGN.md §14](DESIGN.md#14-performance-budget)). |
| G2 | **Redraw only on change** | A widget repaints only when its data or animation frame changes. The process never runs a "game loop". |
| G3 | **Portable** | A single `.exe` plus a `ZenithDeskletData\` folder. No installer, no registry writes. Autostart is opt-in. |
| G4 | **Skinnable** | Skins are declarative TOML with an optional sandboxed script, so users can make one without compiling Rust. |
| G5 | **Shareable** | Skins and their settings export to and import from a single `.zdpack` file. |
| G6 | **Safe by default** | Imported skins can't load native code, touch arbitrary files or reach the network without the user's permission. |
| G7 | **Resilient** | After a crash or hang the app restarts itself and restores every widget in < 2 s. A crash loop drops into safe mode instead of looping forever. |
| G8 | **Picks up where you left off** | Optional start with Windows. Every start restores the last skins, widgets and their settings. |
| G9 | **Observable** | Everything is logged by category (activity, errors, data fetch, animation, ...) with a built-in log viewer. Nothing is uploaded. |
| G10 | **Beautiful out of the box** | It ships a built-in neon/sci-fi skin set that covers every widget in the catalogue. |

## 4. Non-goals (v1)

- **Rainmeter `.ini` / `.rmskin` compatibility.** We won't promise to load Rainmeter skins. A one-way converter may come later (see [ROADMAP.md](ROADMAP.md)).
- **Native (DLL) third-party plugins.** Extension happens through sandboxed scripts first. WASM plugins are a possible later step.
- **macOS and Linux.** The architecture keeps platform code behind traits, but v1 is Windows only.
- **An online skin marketplace.** Sharing is file-based for now.
- **Copies of other skins.** The built-in skin is *inspired by* the neon/space look that Rainmeter skins such as *Neon Space* made popular. *Neon Space* is a commercial skin by 99villages, so Zenith uses **its own** palette, layout, artwork and names.

## 5. Target platform

- **Windows 11 22H2+**: full feature set.
- **Windows 10 1903+**: **supported in v1** (owner's decision, ADR-018). Widgets draw acrylic and Mica themselves from the wallpaper (ADR-021), so they look the same as on Windows 11. Every built-in widget must work and stay readable there.
- x64 first. ARM64 is a build target after M2.

## 6. Users

1. **Desktop customisers**, who want a good-looking desktop with little effort. They use the built-in skins, pick an accent colour and drag widgets into place.
2. **Power users**, who want live system telemetry (CPU, GPU, network, disks, event log) at a glance.
3. **Skin authors**, who write TOML and script skins and share them as `.zdpack` files.

## 7. Feature overview

From [Ideas.md](../Ideas.md), plus suggestions.

**Core**

- Tray-resident background process.
- **Start with Windows** (optional, per-user, no admin) and **restore the last session**: skins, widgets, positions and all their settings, shown instantly with cached values.
- **Supervisor** that restarts the app after a crash or hang, writes a local crash report, and switches to safe mode if one skin or widget keeps crashing it.
- **Activity and diagnostic logs** by category: activity, error, data fetch, provider, animation, render, skin/script, config, supervisor, update, performance. Each has its own level, file and rotation, plus an in-app log viewer and a redacted "Export logs" for bug reports.
- Per-widget size, position, lock, click-through, opacity and z-order (desktop or topmost).
- Backgrounds: solid, transparent, acrylic, Mica and image.
- A global accent colour with per-widget overrides, applied to text, lines, outlines, graphs, charts and meters.
- Display types: text, meter (bar or arc), line graph, histogram, chart, table, console/log, image, animation.
- **Fonts:** bundled fonts with their licences (JetBrains Mono, Fira Code and BitstromWera Nerd Fonts, Noto Color Emoji, Twemoji), plus any font installed in Windows, chosen separately for the settings app, widget text, display numerals, mono text and dock labels, and per widget ([DESIGN.md §13.2](DESIGN.md#132-fonts)).
- Import and export of skins and settings (`.zdpack`).
- **The look lives in skins:** the colours, fonts, backdrop and layout belong to the current skin and are saved to it as they change; skins are made, duplicated, renamed, deleted and switched in Settings, and the one that comes with the app is never changed ([specs/skins-hold-the-look.md](specs/skins-hold-the-look.md)).
- A settings app that previews every widget on a scaled map of all monitors.
- In-app update check, download and self-replace.

**Dock**: a macOS-style app dock on any screen edge, with hover magnification, running-app indicators, custom icons and icon packs, folder stacks, auto-hide and drag-and-drop to add or reorder apps ([DESIGN.md §7.2](DESIGN.md#72-dock-macos-style-app-launcher)).

**Built-in widgets** (catalogue and data sources in [DESIGN.md §7](DESIGN.md#7-widget-catalogue))

Every widget type can be added **up to five times** (owner, 2026-12-23), each copy with its own settings: for example several Log Scrollers watching different logs, or Weather for several cities ([DESIGN.md §4.5](DESIGN.md#45-widget-types-and-instances)).

System Monitor · Log Scroller (Windows Event Log, Zenith's own logs or any log file; [DESIGN.md §7.3](DESIGN.md#73-log-scroller-multi-source)) · Code Scroller (any text, code or file, scrolled continuously or once at a speed you set; [DESIGN.md §7.5](DESIGN.md#75-code-scroller)) · Weather · Prayer Times · Disk Space · News/Feed Ticker · Clock · Calendar · Battery · Volume · Network Monitor · World Map Location · Local and Public IP

**Suggested extras** (Claude's suggestions, not in the original idea list)

- Now Playing / media controls
- Pomodoro and focus timer
- World clocks
- GPU and temperature monitor
- Top processes
- Clipboard history
- Sticky notes
- Uptime and session stats
- Moon phase and sunrise/sunset
- Countdown to events
- Audio visualiser
- Keyboard and mouse activity heatmap
- Ping/latency monitor
- Hijri calendar, which pairs with Prayer Times
- Docker and WSL status

## 8. Inspiration notes

- **Rainmeter.** We borrow its *measures → meters* model: data sources are separate from visuals. This is what makes it flexible.
- **Neon Space style.** A dark, glowing-line, HUD-like aesthetic. We build our own interpretation: thin neon strokes, segmented arcs, scanline accents and a monospace display font.
- **SitDeck.** Its guide describes widgets as focused, interactive views that each pull live data from one or more sources. **Decided:** that is the part Zenith takes, for every widget type — each widget is a live, multi-source, interactive card: values that update as they change, one or more sources per widget, and a drill-down or action on click ([DESIGN.md §7](DESIGN.md#7-widget-catalogue)). No SitDeck widget, layout or style is copied.

## 9. Key risks

| Risk | Mitigation |
|------|------------|
| Acrylic or Mica may conflict with per-pixel transparent windows | Prototyped in **M0**: system backdrops don't show on widget windows, so widgets draw both from the wallpaper (ADR-021, [DESIGN.md §5.1](DESIGN.md#51-backgrounds)). |
| "Pin to desktop" behaviour (surviving Win+D, Explorer restarts) | Prototyped in **M0**: a top-level window owned by the desktop window and kept at the bottom survives both (ADR-022). |
| Shared skins become a malware vector | No native code. Script sandbox, permission manifest and an import confirmation dialog ([DESIGN.md §6.5](DESIGN.md#65-security-model)). |
| Portable folder isn't writable (for example under `Program Files`) | Detect at startup with a probe write, show a clear error naming the folder, and exit without touching anything. No fallback location, so portability never breaks silently ([DESIGN.md §8.1](DESIGN.md#81-location-resolution-at-startup)). |
| The supervisor restarts a broken skin forever | Crash-loop detection: 3 crashes in 2 min → safe mode with the suspect skin or widget named. |
| Logs fill the disk or leak private data | Size and age limits per category; animation logging off by default; IPs, coordinates and URL queries redacted. |
| Scope creep from the size of the widget list | Ship in milestones. The core engine comes first and widgets are just data. |

## 10. Success criteria for v1.0

- All 13 widgets from the idea list ship in the built-in skin.
- Goals G1–G9 are met and measured in CI with a perf smoke test.
- A user can export a skin, import it on another PC and get the same result.
- Self-update works from the settings page, and checksums and signatures are verified.
- Killing the host process brings every widget back in under 2 s with its settings intact. Rebooting with *Start with Windows* on restores the same desktop.
