# Area specs

One spec per area, written from
[.claude/templates/spec-area.md](../../.claude/templates/spec-area.md) when an
area is about to be built and its section of [DESIGN.md](../DESIGN.md) is not
enough to work from. For every area without one, DESIGN.md is the spec.

| Spec | Area |
|---|---|
| [ci-cd-and-releases.md](ci-cd-and-releases.md) | The workflows on both forges, the release pipeline, the asset contract, and the secrets and setup |
| [elements.md](elements.md) | The elements a widget is made of: their definitions, layout, format strings, image decoding and golden images |
| [providers.md](providers.md) | The system providers and every value key they publish; event-driven sampling; what absent hardware reports |
| [settings-app.md](settings-app.md) | The settings process and its pipe, the M2 pages, widget background modes, font pickers, the Logs page and Export logs |
| [skin-format.md](skin-format.md) | A skin's files: `skin.toml`, a widget file, elements written flat, settings, `when`, `repeat`, sizes, limits, errors and warnings; the `zenith-skin` crate |
| [skins-hold-the-look.md](skins-hold-the-look.md) | Skins hold the look (CR-0003): what is the skin's and what is the app's, the current skin, the copy made on the first change, switching with Keep My Layout, New, Duplicate, Rename and Delete, the first-run move |
| [packs.md](packs.md) | Packs (FEAT-0048): the `.zdpack` file, what an export carries and leaves out, the checks before anything is written, the review dialog, extraction and cancel |
| [scripts-and-permissions.md](scripts-and-permissions.md) | Scripts and permissions (FEAT-0047): a skin's scripted providers, what a script may call, the limits, what a skin must declare, and how the user approves it |
| [location.md](location.md) | Location and the Data & Privacy page (FEAT-0102): `[privacy]`, the three sources, the place search, the services table and what never reaches a log or a pack |
| [prayer-times.md](prayer-times.md) | Prayer Times (FEAT-0104): places and JAKIM's zones, what is asked of e-Solat and how its answer is checked, the methods and the high-latitude rules, the order of sources |
| [weather.md](weather.md) | Weather (FEAT-0103): what is asked of Open-Meteo, the keys, every field checked, the cache and its age, the seventeen icons, a widget's own town and the units |
| [network.md](network.md) | The network (FEAT-0101): the one fetcher, what it refuses, cancel, the Network switch, the `fetch` log and a script's `http_get` |
| [hot-reload.md](hot-reload.md) | Hot reload of skins and `config.toml`: what is watched, from a save to the desktop, a broken edit, Zenith's own saves |
| [dock.md](dock.md) | The Dock (FEAT-0053, FEAT-0059 to FEAT-0061): its items, place, pointer, magnification, icons and what an export leaves out |
| [log-scroller.md](log-scroller.md) | The Log Scroller (FEAT-0052): its sources, lines, filters and highlights, the mouse, the feed's threads, approval and what a pack leaves out |
| [console-runner.md](console-runner.md) | The Console Runner (FEAT-0077): its collections and their file format, a round, the `terminal` element, settings and limits |
| [panel-shapes.md](panel-shapes.md) | Panel shapes (FEAT-0041): the shapes, how the panel is drawn, which shape a widget has, how its content follows the outline, sizes |
| [edge-fillers.md](edge-fillers.md) | Edge fillers (FEAT-0110): the twenty drawings, where the free room at a panel's edge is, which filler a widget has |
| [widgets.md](widgets.md) | The nine built-in widgets as definitions: what each shows and asks for, click and wheel, the start layout, their golden images |

Likely first specs, in roadmap order: `widget-engine.md` (M1),
`supervisor.md` (M1), `settings-app.md` (M2), `skins-and-packs.md` (M3),
`dock.md` (M3), `updater.md` (M4).
