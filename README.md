<div align="center">

<img src="assets/icon/png/zenithdesklet-128.png" alt="Zenith Desklet icon" width="128" height="128">

# Zenith Desklet

<p>
  <a href="https://github.com/mzaki-raup/zenith-desklet/releases"><img src="https://img.shields.io/github/downloads/mzaki-raup/zenith-desklet/total?style=for-the-badge&color=5F4B87&labelColor=14161A" alt="Downloads"></a>
  <a href="https://github.com/mzaki-raup/zenith-desklet/releases/latest"><img src="https://img.shields.io/github/v/release/mzaki-raup/zenith-desklet?style=for-the-badge&color=5F4B87&labelColor=14161A" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/mzaki-raup/zenith-desklet?style=for-the-badge&color=5F4B87&labelColor=14161A" alt="License"></a>
  <a href="https://github.com/mzaki-raup/zenith-desklet/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/mzaki-raup/zenith-desklet/ci.yml?branch=main&label=build&style=for-the-badge&color=5F4B87&labelColor=14161A" alt="Build"></a>
  <a href="https://github.com/mzaki-raup/zenith-desklet/stargazers"><img src="https://img.shields.io/github/stars/mzaki-raup/zenith-desklet?style=for-the-badge&color=5F4B87&labelColor=14161A" alt="Stars"></a>
</p>

</div>

Zenith Desklet is a portable, lightweight desktop-widget engine for Windows,
written in Rust. It puts skinnable widgets on your desktop — system monitor,
clock, calendar, weather, prayer times, disk space, network, battery, volume,
news ticker, log scrollers, a world map with your location, your IP addresses,
and a macOS-style app dock — and keeps all of its data in a
`ZenithDeskletData/` folder next to the executable.

**Status (2027-01-02): M0 to M4 are done; M5 — polish to v1.0 — is next.** M3 brought skins, scripting, packs and the dock:
the built-in widgets are drawn from the skin's TOML files, and
a skin folder you put under `ZenithDeskletData/skins/` is read at start
([the format](docs/specs/skin-format.md)), and an edit to a skin's file or
to `config.toml` shows on the desktop within a second. The colours, fonts,
backdrop and layout are kept in a skin: Settings → Skins lists them, makes,
duplicates, renames and deletes them, and switches between them. A skin can
carry sandboxed Rhai scripts as data sources of its own
([how](docs/specs/scripts-and-permissions.md)); none runs until you allow it
under Settings → Skins → Permissions. A skin, a skin with your layout, or
all your settings export as one `.zdpack` file and import after a review of
what is in it ([how](docs/specs/packs.md)). M4 brought one
fetcher for everything asked of the internet, the place you set under
Settings → Data & Privacy, the Weather, Prayer Times, World Map, IP Addresses
and Feed Ticker widgets, and the updater.
Nothing is released yet, so the Downloads and Release badges above have
nothing to count until the first release.

| Milestone | What it brings | State |
|---|---|---|
| M0 | Platform spikes and a first clock widget | Done |
| M1 | The engine, seven system widgets, session restore, Start with Windows, the supervisor | Done; the checks not made are listed in [docs/CHECKLIST.md](docs/CHECKLIST.md) |
| M2 | The settings app | Done; the checks not made are listed in [docs/CHECKLIST.md](docs/CHECKLIST.md) |
| M3 | Skin format, scripting, import and export, the dock | Done; the checks not made are listed in [docs/CHECKLIST.md](docs/CHECKLIST.md) |
| M4 | Network and location widgets, the updater | Done; the checks not made are listed in [docs/CHECKLIST.md](docs/CHECKLIST.md) |
| **M5** | **Polish to v1.0** | **Next** |

What runs today (`ZenithDesklet.exe`):

- **Nineteen widgets** — Animation (a wireframe scene that moves: a spaceship's cockpit, a skyscraper being built, a network intrusion, a war room's map of the world), Clock (digital, in plain or LCD digits, analog, rings of hours, minutes and
  seconds, or two of them together in the order you choose), Calendar (today's date over the month, in any
  of seventeen calendars, from Gregorian and Islamic to Chinese and Maya, with
  a second one's date under each day if you like),
  Volume, Battery (on a PC that has one), System Monitor, Disk Space,
  Network (every adapter together or the one you choose), Uptime, Wireframe (one of 47 outline shapes that keep turning, from
  a cube to a spaceship, the KLCC towers, a tiger or a skull; the Earth shows a blinking
  dot at the coordinates you set or at your own place, each can have a title, and 40 of them can be
  drawn in the real thing's colours), World Map (the coast of the world with the day and the
  night on it, and a dot that blinks where you are and at up to ten places more), Feed Ticker (headlines from up to ten RSS and Atom feeds you add, as a line that moves or a list; a click opens the page, after asking once for each site), IP Addresses (each network adapter's IPv4 and IPv6 address, and your public address once you switch it on), Log Scroller (Windows event logs, files, a file in WSL or on
  a server you reach by SSH, or what any command prints, in one timeline),
  Code Scroller (a file, a folder or a pasted text that types and scrolls by
  itself in an editor's colours), Console Runner (a make-believe hacker's console
  that types commands and gets answers, from nine collections or
  [your own](docs/guides/console-collections.md), one or a list of them;
  nothing it shows is ever run), a Dock, Weather and Prayer Times; add
  the ones that are not on the desktop from Settings → Widgets.
  Their places are saved in `layout.toml` and come back at the next start.
- **Weather, now and ahead:** the sky drawn in its own colours (or as
  coloured lines, glass, neon or one colour), with the place and its
  coordinates beside it, the temperature,
  what it feels like, humidity, wind, the chance of rain, sunrise and
  sunset, the next five days, and haze when the air is dusty, from
  Open-Meteo with no account or key
  (weather data by [Open-Meteo.com](https://open-meteo.com/), CC BY 4.0).
  It follows the place you set in Settings → Data & Privacy, or a town of
  its own, so two widgets can show two cities. Metric or imperial is
  chosen once. The last forecast is kept and marked with its age for when
  you are offline.
- **Prayer times:** the next prayer with a countdown, today's times with
  the next one highlighted, the date, the time and the Hijri date. Inside Malaysia they are
  JAKIM e-Solat's own for your zone, fetched a month at a time and kept, so
  the widget works offline; anywhere else, or when JAKIM cannot be reached,
  they are worked out from the sun in one of eight methods with Shafi'i or
  Hanafi Asr. The widget always says which it shows, and it makes no
  sound. With JAKIM's month kept, the Calendar's Hijri calendar follows
  JAKIM's date. (Town positions for the zones from
  [GeoNames](https://www.geonames.org/), CC BY 4.0.)
- **Your place and your privacy** — nothing is asked of the internet until
  a widget needs it; every service has its own switch under Settings →
  Data & Privacy, and your location is off until you turn it on or type a
  place. Requests are HTTPS only, and the place never reaches a log.
- **A dock** on any edge of the screen, beside the Windows taskbar: apps,
  files, folders, links and actions, starting with the apps you pinned to the
  taskbar. Icons magnify, lift, bounce, spin or glow under the pointer; hold
  one and drag it to rearrange them, or off the Dock to remove it, with Undo.
  Drop files, folders and shortcuts on it from File Explorer to add them; a
  folder opens as a grid, a fan, a carousel, Cover Flow, an orbit, a spiral, a
  hand of cards or a honeycomb of what is in it, bursting, dealt, unfolding or
  drawn by a hologram's beam. A mark shows which apps are running; a click
  brings a running one to the front, minimises it or shows its windows, as a
  list or with a picture of each in any of those views, and its menu closes it,
  by force if need be, from the system tray too. Files show the preview File
  Explorer has for them, and a larger one shows while the pointer rests on it.
  A minimised window pours out of its icon like a genie, or in nine other ways.
  The icons can be drawn again in one of twelve looks, such as Wireframe, Neon,
  Blueprint, Glass or one flat colour, or be a picture of your own or from an
  icon pack (a folder of PNG, ICO or SVG files named after apps). The Dock can
  hide itself, always or while a window covers it, and come back when the pointer
  touches the edge; or keep its space free, so that maximised windows end at it;
  and show apps that run but are not on it. Its separators come in several
  styles and a colour of your own.
  Add any app Start knows, Store, Chrome and Edge apps among them, or a
  command such as `shell:Downloads` or `ms-settings:display`.
- **A supervisor** that starts them, and starts them again after a crash or a
  hang.
- **A tray icon** with Settings, Start with Windows and Exit.
- **Icons** on the widgets, in one of nine looks from plain lines to Neon, Glass
  and Metal, shown or hidden and coloured per widget,
  and titles of your own on the scrollers and Uptime.
- **Skins** — folders of TOML files, with sandboxed Rhai scripts if a skin
  wants values of its own. A saved edit shows on the desktop at once. A skin
  you import asks before it reads anything sensitive or runs a script.
- **The settings app**, with these pages built so far:
  - **Desktop** — a live preview of your monitors; drag a widget to move it,
    its edges to resize it (or click an unlocked widget on the desktop itself
    and drag the grips that appear), and change its background, shape, colours, padding
    and fonts in the pane beside it.
  - **Widgets** — a gallery to add from, your widgets listed to rename,
    duplicate or remove (up to five of each), and the chosen one's settings
    beside them.
  - **Appearance** — the accent (your own or Windows'), a secondary colour,
    text colours, the background and opacity of every widget, its shape
    (twenty-three, from a circle to a shield; what it shows follows the
    outline), a mark at each widget's corners (a bracket, a circle, a star and six more, or an embossed reflection), a faint edge filler for the room a shape leaves (twenty, from a dot grid to wire cubes and a constellation), your own backdrop picture, how widgets come in and go (sixteen entrances, eight
    easings), which animations play, the app theme and a font for each role.
  - **Data & Privacy** — your place (typed, searched by name or found by
    Windows or your IP address, as you allow), metric or imperial, and a
    switch for each service Zenith may ask.
  - **Updates** — the version you have, how often Zenith looks for a newer
    one, and Install and Restart. A release is only installed if the
    project's key signed it, and a new version that does not run is taken
    back by itself. (Releases are not switched on yet.)
  - **Startup & Recovery** — Start with Windows, the session, restarts after
    a crash, and the crash reports.
  - **Skins** — the skins you have: make one current, start a new one,
    duplicate, rename or delete it, and approve what it asks for.
  - **Import / Export** — a skin or your whole setup as one `.zdpack` file.
  - **Logs** — every log live, filtered by category, level, widget and text;
    a level per category; and Export Logs, a zip with addresses, coordinates
    and your folders' names masked.

![Eleven of the built-in widgets and the dock, drawn with fixed values](docs/screenshots/widgets.png)

The accent and the secondary colour are yours to pick, so the widgets can be
made to suit the wallpaper — here over three, with Acrylic and Mica panels
blurring what is behind them:

![Amber and pink over a sunset wallpaper](docs/screenshots/desktop-sunset.png)
![Cyan and blue over an ocean wallpaper](docs/screenshots/desktop-ocean.png)
![Lime and gold over a forest wallpaper](docs/screenshots/desktop-forest.png)

| | |
|---|---|
| ![The Desktop page: a live preview of the monitor](docs/screenshots/settings-desktop.png) | ![The Skins page: each skin with what can be done with it](docs/screenshots/settings-skins.png) |
| ![The Widgets page: a gallery of cards and your widgets listed](docs/screenshots/settings-widgets.png) | ![The Appearance page: the accent wheel, secondary and text colours](docs/screenshots/settings-appearance.png) |
| ![The Logs page: filters and the live view](docs/screenshots/settings-logs.png) | ![The Startup & Recovery page](docs/screenshots/settings-startup.png) |

What is planned, and how far it has got, is in
[docs/ROADMAP.md](docs/ROADMAP.md) and [docs/CHECKLIST.md](docs/CHECKLIST.md).

## What it does, and will do

- **Widgets that redraw only when their data changes**, so a desktop full of
  them stays under about 40 MB of memory and half a percent of CPU (a widget
  you set to animate all the time, such as a scrolling Code Scroller, costs a
  little more while it moves).
- **Any widget, up to five times**, each copy with its own settings: several
  log scrollers watching different logs, weather for several cities, a dock
  per monitor.
- **Modern Windows looks:** solid, transparent, acrylic, Mica or image
  backgrounds, one accent colour (or the Windows accent) for every line,
  graph, meter and outline, and an original neon/HUD built-in skin.
- **A macOS-style dock** with hover magnification, running-app dots, custom
  icons and icon packs, folder stacks and auto-hide.
- **A settings app** with a live preview of all your monitors: drag widgets
  into place, pick colours and backgrounds, add and duplicate widgets.
- **Skins you can share:** declarative TOML plus sandboxed Rhai scripts,
  exported and imported as one `.zdpack` file. Imported skins can't run native
  code or reach the network without your approval.
- **Starts with Windows** (optional) and **restores your last session**.
- **A supervisor** that restarts Zenith after a crash or hang, and switches to
  safe mode if it keeps crashing: it names the widget that did it, and can
  disable it, restore the last good settings or try again.
- **Logs by category** — activity, errors, data fetch, animation and more —
  with an in-app viewer. Nothing is ever uploaded.
- **Fonts:** JetBrains Mono, Fira Code and BitstromWera Nerd Fonts, Orbitron
  (the built-in skin's display font) and two emoji fonts bundled, and any font installed on your PC usable for the
  settings app, widget text, numbers, mono text and dock labels — each
  separately, and per widget.
- **Updates from Settings**, checked against a SHA-256 checksum and a
  minisign signature before the exe is replaced.

## Portable

Everything lives in `ZenithDeskletData/` beside the exe: settings, layouts,
skins, caches and logs. Copy the folder to another PC and your desktop comes
with it. The one thing written outside it is the HKCU `Run` value for *Start
with Windows*, and only while that option is on. If the folder is not
writable (for example under `Program Files`), Zenith says so and exits
rather than writing anywhere else.

## Documents

| Document | What it covers |
|---|---|
| [docs/PROPOSAL.md](docs/PROPOSAL.md) | Goals, non-goals, features, risks |
| [docs/DESIGN.md](docs/DESIGN.md) | Architecture, platform layer, skins and security, widget catalogue, dock, log scroller, data folder, settings, updater, supervisor, logging, visual design, performance budget |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Milestones M0–M5 and the open questions |
| [docs/DECISIONS.md](docs/DECISIONS.md) | Architecture decision records |
| [docs/specs/ci-cd-and-releases.md](docs/specs/ci-cd-and-releases.md) | CI and releases on Forgejo and the GitHub mirror, and how to set up their secrets |
| [docs/TASKS.md](docs/TASKS.md) | The work ledger |
| [docs/CHECKLIST.md](docs/CHECKLIST.md) | Milestone progress |
| [docs/CHANGELOG.md](docs/CHANGELOG.md) | What changed |
| [docs/GOTCHAS.md](docs/GOTCHAS.md) | Known traps and their fixes |
| [CLAUDE.md](CLAUDE.md) and [.claude/](.claude/README.md) | Instructions for Claude Code sessions working on this repository |

## Requirements (planned)

- Windows 11 22H2 or later for the full feature set; Windows 10 1903 or later
  is supported too.
- English only.
- x64.

## Build and run

```powershell
cargo build --release -p zenith
```

This produces `target/release/ZenithDesklet.exe`, with the C runtime linked
in, so the folder runs on a machine without the Visual C++ redistributable.

```powershell
cargo run -p zenith -- --data-dir ./tmp-data
```

```powershell
cargo run -p zenith -- --self-test
```

Settings opens from the tray icon (**Settings**, or a double-click on the
icon), from a second launch of the exe while Zenith runs, or on its own:

```powershell
cargo run -p zenith -- --settings --data-dir ./tmp-data
```

Always develop against a scratch `--data-dir`, so a real
`ZenithDeskletData/` is never touched.

## Restrictions and non-goals

- No Rainmeter `.ini` / `.rmskin` compatibility in v1.
- No native (DLL) third-party plugins; extensions are sandboxed scripts.
- Windows only in v1.
- No telemetry, no analytics, no crash upload.
- The built-in skin is original work in a neon/HUD style; it copies no
  artwork, layout or name from any existing Rainmeter skin.

## Licence

MIT — see [LICENSE](LICENSE).

The bundled fonts keep their own licences, listed in
[assets/fonts/README.md](assets/fonts/README.md). Emoji graphics from
Twemoji are © Twitter, Inc. and other contributors, licensed under
[CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/).
