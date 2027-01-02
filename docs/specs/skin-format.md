# Spec — Skin Format

**Status:** draft · **Last updated:** 2026-12-25 · **Source:** docs/DESIGN.md §6.1–§6.4 · **ADR:** ADR-033
**Owner crates:** `zenith-skin` · **Milestone:** M3

## 1. Purpose

A skin is a folder of TOML files that says what each of its widgets is made
of. This spec is the format of those files and the loader that turns them
into the definitions the host already draws. It replaces the definitions
written in Rust (`zenith-render/src/widgets.rs`) with the same seven widgets
written as files.

It is not the place for scripts (FEAT-0047), packs (FEAT-0048), the look a
skin holds — theme tokens, fonts, backdrop, layout — (CR-0003), or the
elements still to come (FEAT-0050). Each of those adds to this file when it
is built. No native code, ever: PROPOSAL's non-goals.

## 2. User stories

- As a desktop customiser, I want to copy a widget's file, change a size, a
  colour token or a row, and see my version in the gallery.
- As a skin author, I want a mistake in my file answered with the file, the
  line and what is wrong, so that I never guess.
- As a user who never opens a file, I want the built-in widgets to look and
  behave exactly as they did.

## 3. Surfaces

- **`ZenithDeskletData/skins/<skin id>/`** — the files (§4).
- **The Widgets page's gallery** lists every widget of every skin that
  loaded; a skin that failed to load is named there with its error (§8).
- **The `skin` log** carries every warning and error (§8).

There is no new control in Settings in this item. The Skins page is CR-0003.

## 4. The files

### 4.1 The folder

```
skins/<skin id>/
├── skin.toml
└── widgets/
    ├── clock.widget.toml
    └── ...
```

The folder's name is the skin's id: lower-case letters, digits and `-`,
1 to 40 characters. `scripts/`, `assets/` and `theme.toml` (DESIGN §6.2) are
ignored with one warning each until the items that read them are built.

### 4.2 `skin.toml`

```toml
[skin]
format  = 1
id      = "zenith-nova"          # must equal the folder's name
name    = "Zenith Nova"
version = "1.0.0"
author  = "Zenith Desklet"
engine  = ">=0.1"                # the lowest app version it needs

[permissions]                    # docs/specs/scripts-and-permissions.md §4.4
network   = []                   # hosts its scripts may fetch from
providers = []                   # built-in providers its scripts may read
location  = false                # a sensitive provider, by name
```

`format`, `id` and `name` are required. A `format` above 1 is an error
saying to update Zenith; an `engine` (written `">=X.Y"`) the running app
does not meet is an error too.

### 4.3 A widget file

`widgets/<widget id>.widget.toml`; the file's name is the widget's id, with
the same rule as a skin's. Its type id is `<skin id>/<widget id>`
(`zenith-nova/clock`), which is what `layout.toml` already stores.

```toml
[widget]
name        = "Volume"
description = "The volume and what is playing; the wheel changes it, a click mutes"
size        = [240, 84]          # DIPs: what a new instance is made at
min_size    = [165, 80]          # optional; `size` when absent
shape       = "rounded"          # optional; panel-shapes.md §1
radius      = 10                 # the panel's corners, DIPs; 10 when absent
on_click    = "toggle-mute"      # optional
on_scroll   = "change-volume"    # optional

[[source]]
type     = "audio"
interval = "66ms"

[[setting]]
key     = "beep"
type    = "switch"
title   = "Beep When the Wheel Changes the Volume"
default = true

[[element]]
id      = "rows"
type    = "column"
padding = 12
gap     = 8

[[element]]
in    = "rows"
type  = "bar"
h     = 8
bind  = "audio.volume"
color = "accent"
glow    = { radius = 6, strength = 0.6 }
animate = { ease = "out-cubic", ms = 150 }
```

- **`[[source]]`** — a provider the widget wants: `type` is a built-in
  provider's name (docs/specs/providers.md) and `interval` a duration
  (`66ms`, `1s`, `30s`, `1h`). An unknown `type` is an error. The scheduler
  still owns the timing and the provider's own floor. `log` alone has no
  `interval`: it gives the widget the lines of the logs the user chose for it,
  under the key `log.lines` ([log-scroller.md](log-scroller.md)). A skin can't
  say which logs, and a script can't read them. `code` is the same for the
  text the user chose, under `code.lines`
  ([code-scroller.md](code-scroller.md)), and `terminal` for the round a
  Console Runner plays, under `terminal.lines`
  ([console-runner.md](console-runner.md)).
- **`on_click`, `on_scroll`** — one of the host's actions by name:
  `toggle-mute`, `change-volume`. An unknown one is an error.

### 4.4 Elements

The elements are a tree written flat. Each `[[element]]` has a `type`, and:

| Key | Meaning |
|---|---|
| `id` | A name other elements point at. Optional; unique in the file |
| `in` | The `id` of the group it is inside. The element with none is the root (several may be written: see below) |
| `x`, `y`, `w`, `h` | Where it is: a number is DIPs, a string `"50%"` a part of its parent. Absent, it takes what its parent's layout gives it |
| `title` | `true` for the element that is the widget's title, its icon in it: a notched panel that is not upside down holds it in its raised part ([panel-shapes.md](panel-shapes.md) §4). Absent, `false` |
| `when` | Shown only when it holds (§4.6) |
| `repeat` | Written once, made many times (§4.7) |

Children are in the order they are written. An `in` that names nothing, an
`in` that is not a group and an element inside itself are errors.

A widget whose whole tree changes with a setting (a clock's faces) writes a
root for each: every root but the last carries a `when`, the last has none,
and the first whose `when` holds is the widget's.

`type` is one of the element kinds of [elements.md](elements.md) — `text`,
`bar`, `arc`, `dial`, `graph`, `histogram`, `image`, `table`, `console`,
`chart`, `anim`, `brackets`, `wireframe`, `code`, `terminal`, `icon`, `dock` — or a group by its
layout: `row`, `column`, `grid` (with `columns`) or `layers` (children one
over another). Every other key is that element's own field from
elements.md §4, under the name it has there (`bind`, `format`, `size`,
`align`, `role`, `font`, `color`, `min`, `max`, `thickness`, `segments`,
`start_angle`, `sweep`, `style`, `stroke`, `fit`, `tint`, `padding`, `gap`,
`warn_at`, `crit_at`, `glow`, `animate`, and a dial's `seconds`, `marks`,
`numbers`, `hands`, `second`, `ticks`, `numerals`), with the default it has
there.

**The panel's padding.** A widget's root is 8 DIPs inside its panel unless
it says otherwise (owner, 2026-12-25; 12 looked too wide on a small
widget): a root group that does not write `padding` has 8, and a root that is a lone element — one text, one image —
is drawn inside that padding and fills what is left. `padding = 0` on a root
group puts the content against the panel's edge. A group inside another has
no padding unless it writes one. The built-in widgets write 12.

**The user can set it for each widget** (FEAT-0055). Every widget has a
**Padding** number, 0 to 32 px, without its file saying so. It is kept as
`padding` in the instance's `[instance.settings]`; unset is the file's own.

- It replaces the root's padding. Where the root holds `brackets`, it is that of
  the groups beside them, so the brackets stay at the panel's edge.
- A padding wider than the file's makes the widget's smallest size larger by as
  much, so the content keeps its room; a widget under that size grows.
- A `dock` has none: its bar is measured without one.
- A file with a setting of its own named `padding` keeps that one, and the
  panel's can't be set.

**The panel's shape** (FEAT-0041, [panel-shapes.md](panel-shapes.md)). `shape`
in `[widget]` is the one the widget starts with. Every widget but a `dock` also
has the settings `panel_shape`, `corner_radius`, `flip_across`, `flip_down` and `edge_filler` ([edge-fillers.md](edge-fillers.md)) without its file saying so,
and the user's choice wins over the file's. A `when` may ask for a shape by name
(`panel_shape = "circle"`) or for any but the rounded rectangle
(`shaped = true`). Sizes are written for the rounded rectangle and grow in other
shapes, unless a `[[size]]` asks for the shape itself. A file with a setting of
its own named `panel_shape` keeps that one, and its panel stays as the file has
it.

- **A colour is a theme token by name** — `bg`, `panel_line`, `accent`,
  `accent_alt`, `text`, `text_dim`, `warn`, `crit`, `info`, `code_keyword`,
  `code_type`, `code_function`, `code_string`, `code_number`, `code_comment`,
  `console_green`, `console_amber`
  (DESIGN §4.4, §13.1). A hex
  colour is an error: the look belongs to the theme.
- **A font is a role** — `widget_text`, `widget_display`, `widget_mono`,
  `dock_labels`, as `config.toml` names them — and optionally a font id
  (`font = "bundled:orbitron"`), never a family name on its own.
- **A format string** is elements.md §4.9, checked when the file loads.

### 4.5 Settings

A `[[setting]]` is something each instance of the widget can set, kept in
`[instance.settings]` of `layout.toml` as today.

| `type` | Extra keys | Shown as |
|---|---|---|
| `switch` | `default` (true or false) | A checkbox in the widget's pane |
| `choice` | `options = [{ value = "digital", name = "Digital" }, ...]`, `default` | A dropdown in the pane; the first one also a submenu in the widget's right-click menu |
| `number` | `min`, `max`, `default` (whole numbers, `min` below `max`), `unit` (written after it; optional) | A slider in the pane. A value outside the bounds is the default |
| `color` | `default`, a theme token by name | **Own Colour** and a swatch in the pane's Colours. An instance holds `#RRGGBB` or a token; anything else is the default |
| `text` | `default` | A line of text, at most 60 characters. Left empty it is the default. Shown by a text element with `text = { setting = "…" }`, braces and all |
| `place` | `default`, a place | A box for a place on the earth, for a planet's dot ([elements.md](elements.md) §4.22) or a Weather widget's own town. Left empty it is the default. Under it Settings has **Find a Place…**, which searches a town by name and writes its coordinates, and its name into a text setting `place_name` where the widget has one ([weather.md](weather.md) §3) |

`title` is the control's label, in Title Case. A setting may carry a `when`
(§4.6) saying when it applies; the pane hides it otherwise. `group` (optional)
is the section of the pane it stands in; without one it is under **Options**.

A **place** (FEAT-0092; owner, 2026-12-29) is a latitude and a longitude in
degrees, with as many decimals as wanted, written as a map or a person writes
it: `2.9228° N, 101.6572° E`, `2.9228, 101.6572`, `N 2.9228 E 101.6572` or
`2°55'22"N 101°39'26"E`. Without letters the latitude is first, and south and
west are below 0. What is not a place, or is not on the earth, is refused: in
Settings the text stays in the box with a line under it that says how to
write one, and the widget keeps the place it had; in a skin it is an error;
in `layout.toml` it is the default. A place is left out of a pack unless the
user ticks it ([packs.md](packs.md) §4.2), and is never in a log.

A `bind` or a `format` may name a `choice` setting: `${setting.system}` is the
value chosen, so one element can show any of several keys. The widget
subscribes to the key of every option. The Calendar picks its calendar so.

### 4.6 `when`

`when` is a table of settings and the value each must have; all of them must
hold.

```toml
when = { face = "analog", date = true }
when = { face = ["analog", "analog-digital"] }   # either will do
```

It may be on an element (and so on everything inside it), on a
`[[setting]]`, and on a `[[size]]` or `[[resize]]` (§4.8). It names
settings of this widget only; a name that is not one, or a value the
setting cannot have, is an error. There are no expressions: a widget that
needs more is a script's job, later.

A wireframe's `speed` may follow a `number` setting the same way:
`speed = { setting = "globe_speed" }`. The setting's bounds must lie within
what the field takes.

Its `colors` may follow a `choice` whose values are `accent` and `real`:
`colors = { setting = "colours" }`.

An icon's `color` may follow a `color` setting: `color = { setting =
"icon_color" }`.

A `code` or `terminal` element takes every setting it knows by its name, without being told
(elements.md §4.23).

A dial's on/off fields (`seconds`, `marks`, `numbers`) may follow a switch
instead of being written out: `seconds = { setting = "second_hand" }`.

### 4.7 `repeat`

```toml
repeat = { count = 42 }                                  # n = 0 … 41
repeat = { each = "disks.letters", among = "A B C D", default = "C" }   # one per word of the value
```

The element and everything inside it is made once per turn. In its strings
`${n}` is the turn's number, and for `each`, `${item}` is the word,
`${item:lower}` and `${item:upper}` its cases:

```toml
bind = "disks.${item:lower}.percent"
```

- `count` is 1 to 256.
- `each` names a text value; its words, split at spaces, each once and
  sorted, are the items. When that text changes the widget is rebuilt.
  `among` is every word that can appear, so the widget subscribes to all
  their keys once; a word outside `among` is left out. `default` is the
  words used until the provider has given the value.
- A `repeat` inside a `repeat` is an error.

### 4.8 Size by setting and by content

```toml
[[size]]                         # the first whose `when` holds replaces [widget]'s
when     = { face = "analog" }
size     = [200, 216]
min_size = [120, 136]

[[resize]]                       # every one whose `when` holds is added
when = { date = false }
add  = [0, -24]

[[resize]]
each = "disks.letters"           # added once per item
add  = [0, 34]
```

`[[resize]]` adds to both `size` and `min_size`; its `each` must be a key an
element repeats over. A written size below 40 × 24 DIPs or
above 4096 on a side is an error, and a
size that `[[resize]]` takes below it is raised to it.

### 4.9 Limits

| | Limit |
|---|---|
| One file | 256 KB |
| Widgets in a skin | 64 (the first 64 files by name; the rest are ignored with a warning) |
| Skins under `skins/` | 32 (the first 32 folders by name) |
| Elements in a widget, after `repeat` | 1,024 |
| Depth of groups | 16 |
| Sources | 16 · Settings 64 · Options in a choice 64 |

Past a limit is an error for that file, but for the two counts of files
and folders, which are a warning. A file is size-checked before it is read,
and only a regular file is read: a link is refused, since it could name any
file on the PC.

## 5. Data

- `ZenithDeskletData/skins/zenith-nova/` is written from the copy inside the
  exe on first run, and again whenever a file there differs from the exe's
  (an update, or an edit by hand): the built-in skin is read-only (ROADMAP
  question 19). The host draws the built-in widgets from the copy inside
  the exe, so a damaged folder cannot break them; the folder is there to be
  read and copied.
- Any other folder under `skins/` is loaded from its files.
- `layout.toml` and `config.toml` do not change. `skin.toml`'s `format` is
  the version that moves if this format does.

## 6. Threads and idle cost

Skins are read once at start, before the first widget is shown, on the
thread that builds the host; the seven built-in files parse from memory.
Other skins' folders are read on a worker thread (`skins`) started as the
host starts, so a large or slow folder never delays the first present of a
desktop of built-in widgets (DESIGN §14: 300 ms). Whatever first needs
another skin waits for that thread to finish: an instance in `layout.toml`
of another skin's type, or the gallery when Settings asks for it. The limits
of §4.9 bound that wait. Nothing runs afterwards: a definition is
resolved again only when an instance's settings or an `each` value change,
never per frame. Hot reload is FEAT-0046.

## 7. Permissions and privacy

A folder under `skins/` that is not the built-in one is untrusted (DESIGN
§6.5). Its scripts, hosts and sensitive providers are the subject of
[scripts-and-permissions.md](scripts-and-permissions.md) (FEAT-0047). A
`[[source]]` whose provider is sensitive (`eventlog`, `location`,
`public_ip`, `clipboard`, `input_activity`, `file_tail`, `folder_tail`) in
any skin but the built-in one loads with a warning and is never asked for,
so its values stay "unavailable": only a script reads a sensitive provider,
once it is declared and approved.
Nothing is sent anywhere, and messages name paths relative to the data
folder.

## 8. Failure and offline behaviour

- **An error** stops that file: a widget file's error leaves that widget out
  of the gallery, with the others of the skin intact; `skin.toml`'s error
  leaves the whole skin out. The message is
  `skins/<skin>/widgets/<file>:<line>: <what is wrong>`, in the `skin` log
  at error level and beside the skin's name in the gallery.
- **A warning** loads the file: an unknown key (named, with its line), an
  ignored folder, a word outside `among`. In the `skin` log at warn level.
- An instance in `layout.toml` whose type did not load keeps its place and
  shows a panel saying which widget is missing and why; it is not removed
  from the layout.
- If the data folder's `skins/` cannot be written, the built-in widgets
  still draw (from the exe) and one `skin` warning says the copy was not
  made.
- Never a panic: every failure is a typed error (`thiserror`).

## 9. Implementation notes

- **New crate `zenith-skin`** (ADR-033), depending on `zenith-core` and
  `zenith-render`, with no Windows code. It owns: the schema, the loader
  (`toml_edit`, already in the tree, for line numbers), the embedded
  built-in skin, and `resolve`.
- **One function resolves a definition:** `resolve(widget, settings, items)
  -> Definition` applies `when`, `repeat`, `[[size]]` and `[[resize]]`.
  The host, the Settings gallery and the golden-image tests all call it
  (ui.md: resolving is one function).
- **`zenith_render::widgets::Definition` becomes plain data:** its
  `Shape`, `Looks` and `configure` function pointers and its `&'static`
  strings go; what they did is §4.5–§4.8. `built_in()` and the functions
  that build the seven go once their files resolve to the same thing; the
  sample values for the gallery and the golden images stay in Rust.
- **Embedding** is `include_str!` of each file under `skins/zenith-nova/`
  in a table, with a test that the table and the folder list the same
  files. No new dependency.
- The `skin` log category is added to `zenith-log`.

## 10. Open questions

1. Should a widget file be able to give its own sample values for the
   gallery? Proposed: later, with the first skin that has its own provider
   (FEAT-0047).
2. Should an unknown key be an error once the format settles? Proposed: it
   stays a warning (DESIGN §6.5).

## What is implemented (2026-12-25)

- **Done:** the `zenith-skin` crate — `load_manifest`, `load_widget`,
  `Widget::resolve`, `Widget::definition`, `Widget::keys`, the limits, errors
  by file and line and warnings for unknown keys — and the built-in skin's
  files under `skins/zenith-nova/`, embedded in the crate.
- **Done:** the app draws from the files. `zenith_render::Definition` is
  plain data that `Widget::definition` makes for an instance's settings; the
  host, the widget's menu, the settings pipe, the Widgets gallery, the
  Settings window's titles and `--self-test` all get it through
  `apps/zenith/src/skins.rs`. The Rust definitions are gone. The golden
  images are drawn from the files and none of them changed. The host writes
  the built-in skin to `ZenithDeskletData/skins/zenith-nova/` at start and
  puts back a file that is missing or differs; the `skin` log category
  exists; `--self-test` fails when the built-in skin does not load.
- **Done:** other folders under `skins/` are read (`zenith_skin::load_folder`
  on the `skins` thread), their widgets join the gallery and can be added;
  one broken file leaves the rest of its skin; an instance whose type did
  not load shows a "Missing Widget" panel in its place with the type and the
  reason; a sensitive provider in such a skin is held back.
- **Not yet:** an error is not shown beside the skin's name in the gallery
  (§8) — the gallery has no skin names until CR-0003's Skins page; it is in
  the `skin` log and on a placed instance's panel. A skin fixed on disk is
  read at the next start (hot reload is FEAT-0046). The Settings window
  names an unnamed instance of another skin by its type id, not its title.
  The made-up values for the gallery and the golden images are still a
  table in `zenith-render` (open question 1), so another skin's widget is
  drawn in the gallery with no values.
