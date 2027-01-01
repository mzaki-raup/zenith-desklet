# Spec — Elements

**Status:** implemented · **Last updated:** 2026-12-26 · **Source:** docs/DESIGN.md §4.3, §6.4, §13 · **ADR:** ADR-026
**Owner crates:** `zenith-core` (format), `zenith-render` (definitions, layout, drawing), `zenith-platform-win` (image decode) · **Milestone:** M1

## 1. Purpose

An element is one drawn thing inside a widget: a text, a meter, a graph, an
image, a list, a chart, a short effect, or a group that lays other elements
out. This spec says what they are, what each one's definition holds, how they are laid out and what
they draw for each kind of value. It is the shape M3's TOML loader will
produce, so the names here are the names a skin will use.

`chart`, `table`, `console` and `anim` came in M3 (FEAT-0050, §4.13–§4.17),
and `brackets`, a widget appearing and the halo (FEAT-0051, §4.18–§4.20).
Not here: `map` (M4, with the widget that needs it); widget types, instances and their windows (FEAT-0022); the
built-in widgets made of these elements (FEAT-0024).

## 2. User stories

- As a skin author, I want a small set of elements with the same geometry and
  colour rules, so that a widget is a list of them and not code.
- As a user, I want numbers, sizes, rates and times written the same way in
  every widget.

## 3. Surfaces

No surface of its own. Until FEAT-0022 gives widgets instances, a debug build
started with `ZENITH_DEBUG_ELEMENTS=1` shows one extra widget holding every
element in place of the clock, to look at them on the desktop
(`=transparent` for no panel).

## 4. Elements

### 4.1 What every element has

| Field | Meaning | Default |
|---|---|---|
| `rect` | `[x, y, w, h]`, each a number of DIPs or a `"n%"` of the parent's width (x, w) or height (y, h). Used as written in an absolute group; in a row or column only `w` and `h` are used, in a grid none of it. | from its place to the parent's far edge; a text, its text's size |
| `bind` | The key whose value it shows | none |
| `color` | A theme token (§4.4 of DESIGN); never a literal colour | per element |
| `warn_at`, `crit_at` | The value from which `color` becomes the `warn` / `crit` token. Compared with a percent's 0–1, or a number as it is. With `crit_at` below `warn_at` the value is a falling one (a battery): at or under each threshold switches | none |

An element is drawn only from its definition, the theme, and the values of
the keys it binds. It never reads a provider, a file or a setting.

### 4.2 `text`

| Field | Meaning | Default |
|---|---|---|
| `format` | The text, with `{…}` fields (§4.9) | `"{}"` |
| `text` | `{ setting = "…" }`: the user's own words instead of `format` ([skin-format.md](skin-format.md) §4.5) | none |
| `role` | The font role (DESIGN §13.2) | `widget_text` |
| `font` | A font id overriding the role's | none |
| `size` | Text size in DIPs | 14 |
| `align` | `start`, `center`, `end`, inside its rect; vertically it is centred | `start` |
| `color` | | `text` |
| `lcd` | `true`, or `{ setting = "…" }` naming a switch: drawn as the digits of a liquid-crystal display (FEAT-0109) | `false` |

- A text with a field is laid out with tabular digits (DESIGN §13.2).
- With `lcd` each character is seven bars `size` high, leaning a little: the
  lit ones in the text's colour, the others faintly there. A colon and a
  point are dots; a letter is smaller and as near as seven bars come to it;
  anything else is room. Every digit is as wide as every other, and a line
  too wide for its rect is made smaller, never cut.
- With no `w` it is as wide as its text. With a `w`, a text that doesn't fit
  is cut with an ellipsis; nothing is ever drawn outside the rect.
- A field whose value is unavailable or not there yet shows `--`, and the
  text is drawn in `text_dim`.

### 4.3 `bar`

A track with a filled part. `direction`: `right` (default), `left`, `up`,
`down`, the way the fill grows. `radius`: corner radius in DIPs (default: half
the thickness, a pill). `color` default `accent`; the track is `panel_line`.
A percent fills its 0–1; a number fills `(value − min) / (max − min)` with
`min` 0 and `max` 1 unless given. No value: the track alone.

### 4.4 `arc`

A ring meter centred in its rect, as large as fits. `start_angle` (degrees,
0 at three o'clock, clockwise; default 135), `sweep` (default 270),
`thickness` (DIPs, default 8), `segments` (0, the default, is a solid ring;
otherwise that many segments with a gap between them, and the value lights
whole segments). Value, colours and no-value as the bar; `color` may also be
`{ setting = "…" }`, as an icon's (§4.25).

`style` shows the same value another way (FEAT-0116), filling the
element's rect in place of a ring. What does not change with the value is
part of the static layer; only what is lit is drawn again.

| `style` | |
|---|---|
| `ring` | The ring above (the default) |
| `bars` | Ten bars one over the other, lit from the bottom; each in the colour of its own height: the meter's, `warn` from `warn_at`, `crit` from `crit_at` |
| `bullet` | A band in faint normal, warn and crit parts, a bar along it and a line where the value is; marks under it at each quarter |
| `needle` | A half circle in the same three parts with a needle, and marks outside it at each tenth, longer at 0, 50 and 100 |
| `tank` | A tank that fills from the bottom, with a mark at each quarter |
| `waffle` | Fifty cells, two percent each, lit a row at a time from the bottom left, each in the colour of its own place |

`marks = false` leaves out the marks of `bullet` and `needle`. `segments`,
`start_angle`, `sweep` and `glow` are the ring's alone.

### 4.5 `graph`

A history of a `Series`, oldest at the left, newest at the right edge.
`style`: `line` (default) or `area` (the line, and the space under it filled
with the colour at 25 % opacity). `min`, `max`: the range; default 0 to the
largest value shown, and 0–1 when every value is within 0–1. `stroke` (DIPs,
default 1.5). `color` default `accent_alt`. Fewer than two samples, or no
value: nothing but a base line in `panel_line`.

### 4.6 `histogram`

The same data as bars, one per sample, newest at the right. `gap` (DIPs
between bars, default 1). When there are more samples than whole bars fit,
the newest are shown. Bars stand on whole pixels, so their sides are sharp.
Range and colour as the graph; no value is a base line.

### 4.7 `image`

Draws the picture its key holds (`Value::Image`: premultiplied RGBA pixels).
`fit`: `contain` (default), `cover`, `stretch`. `tint`: a token; when set the
picture's own colours are replaced by it and only its alpha is kept (icons).
No value: nothing. The element never opens a file: whoever owns the widget
decodes the file and publishes the pixels (§6).

### 4.8 `group`

Holds children and lays them out inside its own rect, less `padding` (DIPs).

| `layout` | Children are placed |
|---|---|
| `absolute` (default) | each by its own `rect` |
| `row`, `column` | one after another with `gap` DIPs between. A child with a size along the line takes it; a text without one takes its text's size; the others share what is left equally. Across the line a child fills the group unless it has a size, and is then centred |
| `grid` | in `columns` equal columns and as many equal rows as needed, with `gap` |

Children are drawn in order, later over earlier, clipped to the widget.

`Scene::layout_problems` (FEAT-0031) reports what the last render laid out
badly — a child outside its group or over the one before it in a row,
column or grid, a text cut off at the top or bottom, a label cut short, a
value's text shortened — for the test that fixes each widget's minimum size.
`outline` draws the accent frame a widget flashes when Settings identifies
it, on a copy of the presented picture, never into the cached layers.

### 4.9 Format strings

One formatter in `zenith-core`, used by every text element and, later, the
settings app.

```
"CPU {:.0}%"                         the element's own bind
"{mem.used:bytes} / {mem.total:bytes}"   other keys
"{{literal braces}}"
```

A field is `{key:spec}`; the key is optional (the element's `bind`), the spec
is optional. A format that can't be parsed is an error naming the position,
never a panic.

| Spec | Value | Shows |
|---|---|---|
| none | Number | up to 2 decimals, trailing zeros dropped: `3`, `3.5`, `3.14` |
| none | Percent | whole percent without the sign: `42` |
| none | Text | the text |
| none | Time | the time, as `time` |
| `.N` | Number, Percent | N decimals (a percent is ×100): `41.7` |
| `bytes` | Number | binary units with 3 significant digits: `512 B`, `1.50 KB`, `12.3 GB` |
| `rate` | Number (bytes per second) | as `bytes`, with `/s` |
| `duration` | Number (seconds) | `45s`, `12m 05s`, `3h 07m`, `2d 4h` |
| `time` | Time | Windows' time format, as the clock |
| `minute` | Time | The same without its seconds: `19:08`, `7:08 PM` (FEAT-0103) |
| `date` | Time | Windows' short date. A date pattern may also hold `ddd` / `dddd` and `MMM` / `MMMM`: the day's and the month's name, short or full, in English |
| `fulldate` | Time | The day, the month's name in English and the year, whatever Windows' format: `31 December 2026` (FEAT-0104) |
| `mediumdate` | Time | The same with the month's name cut short: `31 Dec 2026` (CR-0021) |
| `numberdate` | Time | Day, month and year in numbers, whatever Windows' format: `31/12/2026` (CR-0021) |
| `row N name` | Table | The cell of row N, from 0, in the column `name`, as with no spec; nothing if the table has no such row or column |

Any other combination, an unknown spec, a missing key or an unavailable value
is `--`. Thousands separators, month and day names, and long dates arrive with
the Calendar (FEAT-0024).

### 4.10 `glow` and `animate`

| Field | On | Meaning |
|---|---|---|
| `glow = { radius, strength }` | `bar`, `arc`, and a `text` with no fields | A soft halo reaching `radius` DIPs, `strength` 0–1. |
| `animate = { ease, ms }` | `bar`, `arc` | A new value is moved to over `ms` milliseconds instead of jumped to. `ease` is `out-cubic` (default) or `linear`. |

- A glow is blurred **once**, when the static layer is drawn (§4.11), never
  per frame. A label's is part of the static layer. A meter's is the blur of
  its whole shape, kept as coverage; each draw shows the share of it that
  lies along the lit part, in the value's colour (so it turns warn and crit
  with the meter), and it ends in a straight cut at the value's leading
  edge. A track does not glow, and neither does a text that shows a value,
  a graph, a histogram or an image (owner, 2026-12-18).
- A meter's first value appears where it is; only a change moves. A value
  that changes on the way is headed for from where the meter is. No value
  is the empty track at once. Colour follows the real value, not the moving
  one. A segmented ring lights whole segments one after another.
- With animations off — `[appearance] animations = false`, or Windows'
  "Animation effects" — every meter jumps, and one on its way is at its
  value at the next draw.

### 4.11 Layers and the frame clock

DESIGN §13.4, as built in `Scene::render`:

- The **static layer** holds the background, labels (texts with no fields),
  the tracks of meters, and glow. It is drawn again only when the size, the
  scale (DPI), the theme or the background changes — and when a layout
  moves one of its parts, which a value can cause: a number growing wider
  in a row pushes the label after it. That is a correct picture or a stale
  one, so it is drawn again and counted (`Scene::static_builds`, `render`
  log at debug).
- Everything else is the **dynamic layer**. At each draw every element that
  shows a value is compared with how it was last painted (value, colour,
  rectangle). One that differs gets its own rectangle (plus its glow's
  reach) of the static layer put back and is painted again; so is any other
  dynamic element that paints inside that rectangle, such as the number in
  the middle of a ring. Nothing else is touched, and a draw where nothing
  differs presents nothing.
- The **frame clock** (`zenith-render::FrameClock`) runs only while a meter
  is moving: it starts with the draw that begins a move, asks for the next
  frame a sixtieth of a second after each one began, and stops with the
  draw on which the last move arrives. Between moves the widget waits for
  a value, with no timer.

### 4.12 `dial`

An analog clock face (FEAT-0040), centred in its rect and as large as fits.
It shows the `Time` it is bound to; any other value, or none, is the hour
marks alone.

| Field | Meaning | Default |
|---|---|---|
| `seconds` | Whether it has a second hand | `true` |
| `hands` | The token of the hour and minute hands | `text` |
| `second` | The token of the second hand and the pin at the centre | `accent_alt` (the secondary colour) |
| `ticks` | The token of the twelve hour marks, the quarters longer and thicker | `text_dim` |
| `marks` | Whether it has its hour marks (FEAT-0043) | `true` |
| `numbers` | Whether the hours are numbered, 1 to 12, inside the marks (FEAT-0043). In the Widget text font, a fifth of the radius tall; left out when that is under five pixels | `false` |
| `numerals` | The token of the hour numbers | `text` |

The hour hand moves with the minutes (half way to four at 3:30); the minute
hand stands on its minute and the second hand on its second. The marks and
the numbers are in the static layer; the hands are the dynamic layer, drawn again when the time
is another and at no other time. A dial never starts the frame clock: its
hands step once a second with the `time` provider.

### 4.13 The `Table` value

Rows of data are one value, `Value::Table` (owner, 2026-12-26): the names
of its columns and its rows, each row a cell per column. A cell is any
value a text can show (text, number, percent, time). One value carries the
whole list, so a row is never shown half changed. At most 1,000 rows and
16 columns (`Table::MAX_ROWS`, `Table::MAX_COLUMNS`); whoever makes one
keeps to that, and an element reads no further.

A script publishes one as an array of maps, each map a row
(`[#{ name: "a", size: 3 }, …]`): the columns are the first row's keys, a
key a later row lacks is an empty cell, at most 256 rows, a text cell at
most 512 characters. An empty array is still an empty series.

### 4.14 `table`

Rows and columns of a `Table`, with a header. The columns are listed in
the skin; a column the value does not have shows empty cells.

| Field | Meaning | Default |
|---|---|---|
| `columns` | `[{ key, title, w, align, format, color }, …]`, 1 to 16. `key` is the value's column; `title` the header's text (default: the key); `w` a width in DIPs or `"n%"` of the table's (columns without one share what is left equally); `align` as a text's; `format` a format string whose `{}` is the cell (§4.9); `color` a token | — (needed) |
| `header` | Whether the titles are shown | `true` |
| `role`, `size` | The font role and size of every cell | `widget_text`, 12 |
| `row_height` | DIPs from one row to the next | 1.6 × `size` |
| `color`, `header_color` | The cells' token unless a column has its own; the titles' | `text`, `text_dim` |

- The titles and the hairline under them (`panel_line`) are in the static
  layer. The rows are the dynamic layer, drawn again when the value is
  another.
- The **first** rows that fit are shown, whole rows only. No scrolling
  (owner, 2026-12-26: wheel scrolling arrives with the Log Scroller).
- A cell that does not fit its column is cut with an ellipsis. A cell
  whose format cannot show it is `--`. No value: the header alone.

### 4.15 `console`

Lines of text, newest at the bottom, the word of each one's level in its
colour: what a log scroller is made of.

| Field | Meaning | Default |
|---|---|---|
| `format` | The line, a format string whose keys are the value's **columns** (`"{time:time} {text}"`) | `"{text}"` |
| `level` | The column that holds a row's level | `"level"` |
| `role`, `size` | Font role and size | `widget_mono`, 12 |
| `line_height` | DIPs from one line to the next | 1.4 × `size` |
| `color` | The token of a line, but for its level's word | `text` |
| `prefix` | `[{ format, setting }, …]`, up to 4: parts before the line, each shown while its switch is on | none |
| `tint` | The column naming a token that colours the whole line, its level's word too (a highlight) | none |
| `bar` | The column naming the token of a thin bar at the line's left (which source it is from) | none |
| `newest_first` | The newest line on top; `true`, `false` or `{ setting = "name" }` | `false` |

- The **last** rows that fit are shown, the newest on the bottom line. The
  line buffer is the value's: at most `Table::MAX_ROWS` rows, and only the
  lines that fit are ever shaped.
- **Only the level's word is coloured**, as HyperStack's log views do
  (owner, 2026-12-26); the rest of the line is in `color`. In any case:

  | Level | Spellings | Token |
  |---|---|---|
  | trace | `trace`, `trc`, `verbose`, `finest` | `text_dim` |
  | debug | `debug`, `dbg`, `finer`, `fine` | `text_dim` |
  | info | `info`, `inf`, `information`, `notice` | `info` |
  | warn | `warn`, `wrn`, `warning` | `warn` |
  | error | `error`, `err`, `severe` | `crit` |
  | fatal | `fatal`, `critical`, `crit`, `emergency`, `emerg`, `panic`, `alert` | `crit` |

  The word is the value of a field (`level`, `lvl`, `severity`, `loglevel`,
  `log_level`, `levelname`, then `=` or `:`), else the first that stands
  between spaces, brackets, bars or colons. In a row whose `level` column
  says its level, only a word of that level counts: "error" in an `info`
  line is prose. A line without such a word has no colour. The list is
  `zenith_core::loglevel`, and nothing else keeps one.
- A line too long is cut with an ellipsis; nothing wraps. A line that was
  shown before is not shaped again when the lines move up.
- **The mouse** (FEAT-0052). The wheel moves three lines a notch through the
  rows kept. While the pointer is over the widget, or it is scrolled back,
  the lines stand still; "N new" or "Latest" at the newest edge jumps there
  when clicked. A click on a line copies it whole, and "Copied" says so.
- No value, or no rows: nothing.

### 4.16 `chart`

Parts of a whole. The slices are listed in the skin, each with its key
and its colour (owner, 2026-12-26).

| Field | Meaning | Default |
|---|---|---|
| `slices` | `[{ bind, color }, …]`, 1 to 12, drawn in this order | — (needed) |
| `style` | `pie`, `donut`, or `bar` (one bar, stacked) | `donut` |
| `thickness` | A donut's ring in DIPs | 10 |
| `start_angle` | Where a pie or donut starts, degrees, 0 at three o'clock, clockwise | −90 (the top) |
| `direction` | The way a `bar` is stacked: `right`, `left`, `up`, `down` | `right` |
| `radius` | A bar's corner radius in DIPs | half its thickness |

- A slice's share is its value over the sum of all of them. A number
  counts as it is and a percent as its 0–1; a value that is missing,
  unavailable, negative or not a number counts as nothing.
- The whole shape in `panel_line` is in the static layer (the track). The
  slices are the dynamic layer, drawn again when a share is another by a
  thousandth or more.
- When every slice counts as nothing, the track alone.
- A `${n}` or `${item}` in a slice's `bind` is filled by a `repeat`
  around the chart, as in any `bind`.

### 4.17 `anim`

A short effect that plays **once** and stops (owner, 2026-12-26: nothing
loops, so the frame clock always stops and idle stays at about 0 % CPU).

| Field | Meaning | Default |
|---|---|---|
| `effect` | `pulse` (a ring growing from the centre and fading), `sweep` (a band crossing left to right), `scanline` (a line crossing top to bottom), `rotate` (a quarter arc making one turn) | — (needed) |
| `bind` | The key whose **change** plays it | none |
| `appear` | Also play once when the widget first draws | `false`; `true` when there is no `bind` |
| `ms` | How long it plays, 50 to 5,000 | 600 |
| `ease` | `out-cubic` or `linear` | `out-cubic` |
| `thickness` | The line's or ring's thickness in DIPs | 2 |
| `color` | | `accent` |

- It draws nothing when it is not playing. A first value does not play
  it (as a meter's first value does not move); a change does. A change
  while it plays starts it again.
- It is drawn over what is under it, which is drawn again each frame for
  as long as it plays, and at no other time.
- While one plays the frame clock runs (§4.11), and stops with the draw
  on which the last one ends.
- With animations off (§4.10) it never plays and never draws.

### 4.18 `brackets`

Four corner marks, each two short lines meeting at a corner of the
element's area (DESIGN §13.3). A skin puts one over its widget in a
`layers` root.

| Field | Default | Meaning |
|---|---|---|
| `length` | 10 | Each arm's length in DIPs, never more than half the area |
| `thickness` | 1.5 | The line's thickness in DIPs |
| `inset` | 6 | DIPs from the area's edge, so a rounded panel's corner is cleared |
| `color` | `accent` | A theme token |
| `mark` | `bracket` | What stands at each corner: `none`, `bracket`, `circle`, `cross`, `diamond`, `hexagon`, `pentagon`, `square`, `star`, `triangle` (the corner cut off). `length` is how large it is |
| `outline` | `normal` | The mark's line: `normal`, `bold` (twice as thick), `double` (a smaller one inside it), `filled` (faintly, where the mark closes), `glow` (a soft light round it) |
| `shine` | none | `north-east`, `north-west`, `south-east` or `south-west`: a reflection on that corner in place of the marks |

No bind. It is drawn once and not again, except while its widget is
appearing (§4.19), when its marks grow from the corners. On a panel with
a shape the marks stand at the shape's own corners, and a bracket or a
triangle bends along its outline.

**The reflection** (FEAT-0117; owner, 2026-12-31) is an embossed light:
the widget's face looks raised. A bright line with a soft light on it
goes round the chosen corner, and a dark one round the corner across
from it, each **5 DIPs in from the panel's edge** (3 on a card) so that
a rim is left between the light and the edge, and each brightest at the
corner and gone at its ends (owner, 2027-01-01: the light must not
touch the edge). The dark line is the `bg` token's colour, a quarter as
bright. It reaches 2.2 times the corner's
radius and 30 DIPs more along it each way, so a rounder corner has a longer light.
It is in the `text` token's colour. A widget's **cards** (§4.26) are lit
on the same corner while they are shown, each along its own edge and
never more than nine tenths of its shorter side (owner, 2027-01-01).

**The widget's own settings** (FEAT-0117), by name, as a `code` element
follows its own: a widget with a choice `corner` sets `mark` by it, one
with `corner_outline` sets `outline`, one with `reflection` (`off` or a
corner) sets `shine`. Each Zenith Nova widget has all three, in the
group **Corners**: **Widget Corner** (None, then A to Z; Bracket at
first), **Corner Outline** (Normal at first) and **Corner Reflection**
(Off at first). A corner has its marks or a reflection, never both:
choosing a reflection sets Widget Corner to None, and choosing a mark
sets Corner Reflection to Off; the host does this when the setting is
made. They replace the **Corner Brackets** switch (owner, 2026-12-26): a
layout that has `brackets = false` is read as `corner = "none"`, and
`brackets` is not written again. A skin of the user's with a `brackets`
switch of its own and `when = { brackets = true }` works as it did.

### 4.19 A widget appearing

When a widget's window first draws, and animations are on, the widget
plays in for 450 ms (owner, 2026-12-26; DESIGN §13.3's boot animation):
every number and percent it shows counts up from nothing to its value,
so texts count and meters fill; `brackets` draw in; an `anim` with
`appear` plays. It is the host that asks (`Scene::appear`), for every
skin; a scene drawn for a picture (the gallery, a golden image, the
self-test) never plays in. The frame clock runs for those 450 ms and
stops. The host does not ask when animations are off, or when the user's
**Widget Play-In** switch is (§4.21): the widget is then complete in its
first frame. An `anim` does not take the counting for a
change of its value: after the widget is in, its first real change plays
it.

### 4.20 The halo on a clear background

A widget with no panel (the Transparent background) is drawn with a soft
dark edge around everything in it, so light text and thin lines stay
readable over a light wallpaper (owner, 2026-12-26). The frame asks for it
(`Frame.halo`). The edge is the picture's own coverage blurred over
3 DIPs, in the `bg` token's colour, under the picture; nothing of the
picture itself changes colour. It is made again only for the part of the
picture that was painted again, grown by its reach, so a widget whose
values do not change makes none.

Each widget can go without it (owner, 2026-12-26): a switch setting with
the key `halo` is read by the host itself, as Volume's `beep` is, and a
widget drawn with it off has no halo on any background. A widget with no
such setting has the halo. Every Zenith Nova widget has the switch,
**Halo on Transparent**, on by default; the resolver puts what it says in
the definition (`Definition.halo`).

### 4.21 What moves, and its switches

Everything that moves is one of four kinds, and each has a switch in
Settings → Appearance → Animations, all on by default, under the one
switch for all of them (owner, 2026-12-26). They are the app's, not a
skin's: `config.toml` keeps them and no skin's look replaces them.

| Switch | `[appearance]` key | Off means |
|---|---|---|
| Animation Effects | `animations` | Nothing moves, whatever the four below say; Windows' own "Animation effects" off does the same |
| Meter Movement | `animate_meters` | A bar, ring, dial or graph jumps to a new value |
| Widget Play-In | `animate_appear` | A widget is there at once and complete in its first frame (§4.19), and goes at once (§4.24) |
| Spinning Shapes | `animate_shapes` | A `wireframe` stands still where it is (§4.22): `Frame.turning` |
| Scrolling Code | `animate_code` | A `code` turns pages instead of scrolling (§4.23): `Frame.scrolling` |
| Scanline and Effects | `animate_effects` | No `anim` plays (§4.17): `Frame.effects` |

A change is live: the widgets draw again with it. A widget already on the
desktop does not play in again when Widget Play-In is switched on.

### 4.22 `wireframe`

A solid shape drawn as its outline only and turning on its upright axis:
nothing is filled, so the far side shows through (owner, 2026-12-26,
FEAT-0056).

| Field | Meaning | Default |
|---|---|---|
| `shape` | One of the 47 below | — (needed) |
| `speed` | Turns a minute, 0 to 60, or `{ setting = "name" }` for one of the widget's `number` settings (skin-format.md §4.5) | 5 |
| `angle` | Where it starts, in degrees | 30 |
| `thickness` | The lines' thickness in DIPs | 1.5 |
| `color` | | `accent` |
| `colors` | `"accent"`: every line in `color`. `"real"`: each part in its own colour. Or `{ setting = "name" }` for a `choice` of those two | `"accent"` |
| `dot` | `planet` and `earth` only: a dot at a place on it, sending a signal. `true`, `false` or `{ setting = "name" }` for a switch | `false` |
| `place` | Where the dot is: a latitude and a longitude as [skin-format.md](skin-format.md) §4.5 has them (`"2.9228° N, 101.6572° E"`), or `{ setting = "name" }` for a `place` setting | 0, 0 |
| `bind` | `planet` and `earth` only: the key of a place the dot follows in `place`'s stead, a series of a latitude and a longitude (`place.point`, FEAT-0093). While it is unavailable `place` counts. Any other shape shows no value and has no `bind` | none |
| `dot_color` | | `accent_alt` |

The shapes (the first seven FEAT-0056; the rest FEAT-0074, 0091, 0094,
0095 and 0100, chosen by the owner on 2026-12-29 and 30):

| Kind | `shape` |
|---|---|
| Solids | `globe`, `cube`, `pyramid`, `diamond`, `icosahedron`, `torus`, `helix` |
| Space and sky | `planet` (made up, with mountains and craters), `earth`, `rocket`, `spaceship`, `satellite`, `ufo`, `jet`, `ground_station`, `satellite_dish` |
| City | `building`, `skyline`, `bridge`, `radio_tower`, `wind_turbine`, `stadium` |
| Landmarks of Malaysia | `twin_towers` (KLCC), `penang_bridge` (the first), `a_famosa`, `kinabalu`, `palace_of_justice`, `istana_negara`, `shah_alam_mosque`, `federal_mosque`, `al_azim_mosque` |
| Malaysia | `tiger` (Malayan, the whole body), `flag`, `malaysia_emblem`, `malacca_emblem`, `selangor_emblem`, `hibiscus` (the bunga raya, on its stem with two leaves) |
| Figures and objects | `man`, `woman` (heads), `alien`, `robot`, `skull`, `exoskeleton` (a powered suit), `heart`, `car`, `formula_one` (a racing car of no team), `eagle` |

- **How a shape is held:** points and lines made in the code
  (`element/wireframe/models.rs`), never a model file, made the first time
  the shape is drawn and kept. `earth` is the one with data: Natural
  Earth's 1:110m coastline (public domain), thinned by
  `scripts/generate-coastline.ps1` to `element/wireframe/coast.rs`.
- **The landmarks** are simplified until they can be known at 200 pixels:
  their plan, their number of towers and domes and their outline are the
  real ones' as far as that allows; they are not models to scale. The
  emblems are cut out of a board, with the shield before it; their parts
  stand where the real ones' do, without the words.
- **At most 2,000 pieces of line a shape**, which a test holds: what a
  frame costs goes by them and by the area.
- **The dot** blinks, and rings go out from it over the ground. It is not
  drawn while it is on the far side. Where the shape stands still the dot is
  lit and has one ring, and asks for no frame. The place is only what the
  setting says: nothing looks up where the user is.
- No bind. It is drawn as large as fits the element, centred, seen from a
  little above and with a slight perspective. Every shape fits in the same
  ball, so none reaches outside the element at any angle.
- **Depth:** a line at the back is drawn at about a quarter of
  its strength and one at the front whole, in steps between (owner: accent,
  faint at the back). The colour is a token, so a widget's own accent
  colour is the shape's.
- **Real colours** (owner, 2026-12-30, FEAT-0099): the 40 shapes that are of
  something have a colour for each part, of the outline only; nothing is
  filled, and the far side is as faint as in the accent. The colours are the
  real ones where there is one thing to be like: the flag, the emblems, the
  tiger, the red hibiscus, the Earth's land and sea, the landmarks (looked up on 2026-12-30:
  gold domes on Istana Negara, turquoise on the Federal Territory Mosque,
  green roofs on Al-Azim, grey walls under sand-coloured domes on the Palace
  of Justice). Cars, aircraft, heads and other things of no one maker have
  colours chosen for them. The seven solids have none and keep `color`, and
  so does the dot its `dot_color`.
- **They stay readable:** a colour that stands out from what is behind it
  by less than 3 to 1 is made lighter, or on a light panel darker, until it
  does, so black is a grey on a dark panel. Behind it is the widget's own
  background, or the skin's `bg` where that is clear.
- The palette is in `theme.rs` with every other colour; a skin chooses real
  colours but not which they are.
- **It keeps turning.** This is the one element that does not stop by
  itself. How far it has turned is counted from frame to frame, so it goes
  on from where it was after standing still, and a change of its speed or
  its shape does not make it jump.
- **Its lines are Zenith's own drawing** (`element/wireframe/lines.rs`,
  ADR-056), not `tiny-skia`'s: how much of a pixel each piece covers is
  worked out, and 64 points a pixel tell lines that lie over each other from
  ones side by side. A test tries 256 points a pixel against the lines as
  they should be: ours are nearer to that than `tiny-skia`'s, at every width.
- **What it costs** is bounded by the rate: with nothing else moving it is
  drawn 30 times a second, whatever its speed (`Drawn.turning`); a meter
  that moves beside it brings the rate back to 60 for that long. It has its
  own row in the budget (DESIGN §14).
- **It stands still**, and asks for no frame, when its widget is hidden,
  when animations are off or the user's Spinning Shapes switch is (§4.21),
  at speed 0, and in every picture of a widget (the gallery, a golden
  image, the self-test). It is then drawn at the angle it has.
- Measured 2026-12-30 (release, 100 % scale, processor cycles over 8 s, one
  Wireframe of 200 × 200 on the desktop, of a 4-core PC): globe on Solid
  0.55 %, torus 0.65 %, planet 0.85 %, Earth 0.82 %, tiger 0.84 %, the
  Federal Mosque, the most costly to draw, 1.16 %; Real Colours cost about
  the same; torus on Transparent with its halo 0.88 %, and stretched to
  400 × 400, 2.45 %. The cost grows with the area.
- The pause behind a full-screen app and battery saver's lower rate are
  M5's (ROADMAP) and have to cover this element.

### 4.23 `code`

Lines of a `Table` that play by themselves (code-scroller.md, FEAT-0011).

| Field | Meaning | Default |
|---|---|---|
| `bind` | A table with `seq`, `number`, `text`, `spans`, `kind` (code-scroller.md §3) | — (needed) |

- **Everything else is the widget's own settings**, by their names:
  `motion`, `speed`, `typing`, `fps`, `font_size`, and the switches
  `numbers`, `band`, `wrap`, `fade`, `pauses`, `hover_pause`, `scanlines`,
  `glow` (code-scroller.md §4). One the widget does not have keeps its
  default.
- `spans` colours a line: a number of bytes and a letter, one after another:
  `k` keyword, `t` type, `f` function, `s` string, `n` number, `c` comment,
  `d` dim, `i` `w` `e` a log's levels, any other plain.
- **It keeps moving**, at `fps`, and is the second element that does
  (§4.22). A line is made into a picture once; a frame copies pictures.
- **It asks for no frame** when it is paused, at its end, under the pointer
  (with `hover_pause`), dwelling at a line, hidden, and with animations or
  the Scrolling Code switch (§4.21) off. Then, and for a change of speed it
  shows for a moment, it asks once for the time it is to go on
  (`Drawn.wake`).
- With nothing allowed to scroll it turns a page every 6 seconds.

### 4.23a `terminal`

A round of a make-believe console, typed and answered
([console-runner.md](console-runner.md) §6, FEAT-0077).

| Field | Meaning | Default |
|---|---|---|
| `bind` | A table with `kind`, `text`, `spans`, `color`, `seconds`, `from`, `to`, `label` | — (needed) |
| `role` | A font role | `widget_mono` |

- The rest follows the widget's settings by their names, as `code` does.
- Another table is another round, played under what is there. 500 lines are kept.
- It has no frame rate: it is drawn when a letter, a line or a moving part
  is due, and asks to be woken for the next.

### 4.24 Coming in and going

A widget comes onto the desktop with an **entrance** and leaves it with the
same one backwards (owner, 2026-12-27, FEAT-0057). It is no part of a skin:
each frame is made from the widget's finished picture
(`zenith_render::entrance::draw`), after its values, halo and dimming, so
every widget of every skin has it.

It plays when Zenith starts, when a widget is added, duplicated or shown
again, and backwards when one is closed, hidden or removed. Closing Zenith
itself is immediate. A widget chosen another entrance or easing for plays it
at once where it is, so that the user sees the choice.

| Entrance | `entrance` | What is seen |
|---|---|---|
| None | `none` | It is there at once |
| Slide from Left, Right, Top, Bottom | `slide-left`, `slide-right`, `slide-top`, `slide-bottom` | It slides in from that edge of its own rectangle |
| Grow | `grow` | It grows from its middle |
| Appear | `appear` | It fades in |
| Checker | `checker` | One half of a chessboard's squares grows, then the other |
| Old TV, Up and Down (the default) | `tv-horizontal` | A lit line draws itself across the middle, splits in two and the two part |
| Old TV, Sideways | `tv-vertical` | The same with an upright line |
| Glitch | `glitch` | Bands jump aside with their colours pulled apart, less and less |
| Hologram | `hologram` | A flickering, swaying projection in the accent settles as a bright line passes |
| Digital Rain | `rain` | Narrow columns fall in, each at its own time, lit at the head |
| Pixelate | `pixelate` | Large blocks sharpen |
| Iris | `iris` | A lit circle opens |
| Blinds | `blinds` | Slats open |
| Wipe | `wipe` | A lit edge crosses it |
| Random | `random` | Another of these each time a widget comes; it goes the way it came |

| Easing | `entrance_easing` | |
|---|---|---|
| Smooth | `smooth` | Starts and stops gently |
| Steady | `steady` | One speed |
| Braking (the default) | `braking` | Fast, then slowing to a stop |
| Speeding Up | `speeding-up` | Slow, then faster |
| Spring | `spring` | Swings past the end until it rests |
| Overshoot | `overshoot` | Goes too far once and comes back |
| Bounce | `bounce` | Falls onto the end and bounces |
| Ticking | `ticking` | Eight jumps |

- It takes 700 ms, or 1,100 ms with Spring and Bounce, which have to come
  to rest. One that only uncovers the picture (a wipe, an iris) stops at
  whole where a slide or Grow goes past it.
- Nothing is drawn outside the widget's own rectangle, so no neighbour and
  no other monitor is ever drawn over.
- Its lines and light are the widget's accent.
- Widgets that come together (at the start, Show All) begin 90 ms apart in
  the order of the layout, while **One After Another** is on
  (`entrance_in_turn`, on by default). A widget waiting its turn is clear
  and draws nothing; its counting up (§4.19) begins with its turn.
- A widget that goes is played from a still of its last picture. Its
  subscriptions stop at once, and it takes no clicks. The settings window's
  picture of a hidden widget is the whole one again afterwards.
- Hidden while it comes in, or shown while it goes, it turns round from
  where it is.
- The frame clock runs for that time only. Another frame is one pass over
  the widget's pixels; nothing is left running or drawn afterwards.
- The app's choice is in `config.toml` with the other animation switches
  and never in a skin. A widget's own is `entrance` and `entrance_easing`
  in its `[[instance]]`; each follows the app's when it is not there. With
  Widget Play-In or Animation Effects off, or Windows' own, nothing plays.
  A name Zenith does not know warns and is the default.

### 4.25 `icon`

A small line drawing, never a filled one, that says what a widget or a part
of it is about (owner, 2026-12-27, FEAT-0058). It is drawn as strokes on a
grid of 24, so it is sharp at every size and scale and needs no font or
picture. It is part of the static layer: it costs nothing once drawn. With
a `bind` it follows a value instead (FEAT-0103): the value's text is the
name of the glyph to draw, an unknown name or no value draws nothing, and
the icon is drawn with the values, again only when the name changes.

| Field | Default | |
|---|---|---|
| `name` | required without `bind` | `cpu`, `memory`, `gpu`, `download`, `upload`, `drive`, `volume`, `calendar`, `clock`, `battery`, `log`, `code`, `console`, `uptime`, `mosque`; and for the weather `sun`, `moon`, `cloud-sun`, `cloud-moon`, `cloud`, `fog`, `haze`, `haze-moon`, `drizzle`, `rain`, `sleet`, `snow`, `storm`, `thermometer`, `humidity`, `wind`, `umbrella`, `sunrise` or `sunset` |
| `bind` | none | A key whose text names the glyph |
| `color` | `accent` | A theme token, or `{ setting = "…" }` naming a `color` setting ([skin-format.md](skin-format.md) §4.5) |
| `thickness` | 1.25 | The line, in DIPs; thinner where the icon is very small |
| `moving` | false | With a `bind` and a `look`: a glyph of the sky is drawn again and again as it moves (rays go round, clouds drift, rain falls, snow sways, stars twinkle, lightning flickers), at the rate and under the switches a `wireframe` turns ([weather.md](weather.md) §3). Without both, or for another glyph, it stands still |
| `look` | none | For a glyph of the weather: `colour`, `lines`, `glass` or `neon`, painted in its own colours whatever the icon's colour and the Appearance page's look ([weather.md](weather.md) §5); or `{ setting = "…" }` naming a `choice`, where any other value is no look. Another glyph is drawn as without it |

It is as large as fits in the middle of its area, and square.

**Looks** (owner, 2026-12-28, FEAT-0071). The above is Simple. The user picks
one look for the icons of every widget on the Appearance page
(`[appearance] widget_icons`, part of a skin's look); it reaches the element
with the theme (`Theme::icons`), so a change draws the static layer once and
a skin's widget file can't set it.

| Look | |
|---|---|
| `simple` | The lines above |
| `detailed` | The outline over a soft fill, the parts stronger |
| `shaded` | Solid, lit from the top left |
| `neon` | Tubes with a glow |
| `hologram` | See-through, the colour fading into `accent_alt`, doubled, with scan lines |
| `duotone` | The body in `accent_alt`, its parts in the colour |
| `glass` | A tinted pane with a bright rim |
| `metal` | Steel; the only one that does not use the colour |
| `mono` | One solid colour, the parts cut out |

All but Simple draw a fuller glyph: a body, its parts, lines, and small
details that are left out under 24 pixels a side, where they would only blur
it (the processor and the memory have fewer pins there too). The icon's own colour takes the place of the accent. No look paints
outside the icon's square, a glow included.

### 4.26 `card`

A rounded card behind what lies over it (CR-0019): the text's colour,
faint, as its fill and a little stronger as a thin edge, so it is lighter
than a dark panel and darker than a light one. It shows no value and has
no `bind`.

| Field | Default | |
|---|---|---|
| `radius` | 8 | The corners' radius, in DIPs |

It is written first in a `layers` group, with the group that holds the
content after it, padded:

```toml
[[element]]
id   = "now-card"
in   = "body"
type = "layers"

[[element]]
in   = "now-card"
when = { cards = true }
type = "card"

[[element]]
id      = "now"
in      = "now-card"
type    = "row"
padding = 8
```

With the card's `when` off, everything stays where it is and only the
card is not drawn. It is part of the static layer.

### 4.27 `scenery`

A wireframe scene that moves (FEAT-0120, [animation.md](animation.md)).

```toml
[[element]]
type  = "scenery"
scene = "cockpit"                 # cockpit, hack, tower, war
speed = { setting = "speed" }     # 0–60, or a number setting; 5 at first
```

| Field | Default | |
|---|---|---|
| `scene` | none, and it must be given | Which scene |
| `speed` | 5 | A loop takes 120 seconds divided by it; 0 stands still |
| `thickness` | 1.2 | The lines, in DIPs |
| `color` | `accent` | The lines |
| `light` | `accent_alt` | Lamps, instruments and the sun |

It shows no value, so it has no `bind`. It is drawn with a turning
wireframe's frames and stands still, at the beginning of its loop, when
those are off. Nothing of it is drawn outside its area.

### 4.28 `map`

The world laid flat, equirectangular, from the Natural Earth coastline the
Earth wireframe has (FEAT-0105, [world-map.md](world-map.md)).

```toml
[[element]]
type     = "map"
bind     = "time.now"             # the time the day is drawn for
place    = "place.point"          # a series: latitude, longitude
dot      = { setting = "dot" }    # or true, false
daylight = { setting = "daylight" }
grid     = { setting = "grid" }
```

| Field | Default | |
|---|---|---|
| `bind` | none | A time; without one there is no day and night |
| `place` | none | The key of the dot's place; without one, or while it is unavailable, there is no dot |
| `dot` | true | The dot and its rings |
| `daylight` | true | The lit half and the line of dusk |
| `grid` | true | A line every 30° |
| `land` | false | The land a shade darker than the sea |
| `thickness` | 1 | The coast, in DIPs |
| `color` | `accent` | The coast, the grid, the land and the day |
| `dot_color`, `ring_color` | `accent_alt` | The dot at `place` and the rings of its signal: a token, or `{ setting = "name" }` for a color setting |
| `reach` | 5 | 1 to 10, or `{ setting = "name" }` for such a number: how far the rings go, 5 being 0.11 of the map's height |
| `pins` | none | Up to ten other places: `pins = [{ place = "a", dot = "b", ring = "c", reach = "d" }, …]`, each naming a place, two color and a number setting |
| `count` | all | `{ setting = "name" }` for a choice of numbers: how many of `pins` are marked |

The map is twice as wide as it is high, as large as fits, in the middle of
its area. The coast and the grid are in the static layer. The day is drawn
again when the minute changes; the dot's rings move with a turning
wireframe's frames, in 96 steps of 2.4 s, and one ring stands half-way when
those are off. Nothing of it is drawn outside the map.

### 4.29 `ticker`

Headlines, on one line that moves or as a list (FEAT-0107,
[feed.md](feed.md) §3.2).

```toml
[[element]]
type    = "ticker"
bind    = "feed.items"            # a table: title, source, link
speed   = { setting = "speed" }   # or 0 to 60; 1 is four DIPs a second
list    = false                   # true: a headline a row
sources = true                    # where each headline is from
```

| Field | Default | |
|---|---|---|
| `bind` | none | A table with `title`, `source` and `link` columns |
| `list` | `false` | A row for each headline, cut with "…" to fit |
| `speed` | `10` | The line's pace; a number setting from 0 to 60 may hold it |
| `sources` | `true` | The feed's name before a headline, or at the right of its row |
| `role`, `size`, `row_height` | Widget text, 12, 1.7 × size | As a table's |
| `color`, `source_color` | `text`, `accent_alt` | Theme tokens |

The line is drawn once onto a strip, at most 12 000 pixels long, when the
table, the size or the theme changes; a frame copies the part in view,
fading at both ends. It moves only while it is longer than its room and
scrolling is on; otherwise, and as a list, it is drawn on a change and
never again. A click on a headline gives the scene's `click` its link
(`Clicked::Open`); a headline with no link gives nothing.

## 5. Data

None yet. Definitions are built in code until M3's loader; no `config.toml`
or `layout.toml` key belongs to this area.

## 6. Threads and idle cost

- Layout and drawing run on the UI thread, only when the widget is dirty or
  a meter is moving. A text is shaped again only when its string changed,
  and only the elements that changed are painted (§4.11).
- A moving meter costs one frame every sixtieth of a second for its `ms`;
  a blur is never part of a frame.
- An image file is decoded on a worker thread by
  `zenith-platform-win::image` and reaches the widget as a value. The UI
  thread never decodes.
- A table and a console shape a cell or a line only when its text, its
  size or its room changed: rows that only moved up a line are drawn from
  what was kept (§4.15).
- An `anim` costs frames only for its `ms` after a change; it never loops.
- Nothing runs when no value changes.

## 7. Permissions and privacy

An image path comes from the user or the skin's own `assets/` (DESIGN §6.5);
this area does not choose files. Nothing is sent anywhere.

## 8. Failure and offline behaviour

- A row or column that is too small for its children lets the last ones run
  past its edge, where the widget's own edge cuts them. Nothing shrinks.
- Image decode (`zenith-platform-win::image`): the file must be at most
  20 MB, or 256 MB when the user chose it (a backdrop, a widget's background,
  an icon of their own), start with the magic bytes of PNG, JPEG, BMP, GIF or ICO
  whatever its extension, and have at most 67,108,864 pixels (8192²),
  or 201,326,592 (16,384 × 12,288) when the user chose it, and 16,384 on a side. One of more than 16,777,216 pixels (4096²) is shrunk to
  that, in its shape, as it is decoded (CR-0008). Each refusal is a typed error naming the reason; the
  caller publishes `Unavailable` with it and logs it once in `render`.
- A value of the wrong kind for an element (a text bound to a bar) draws the
  element's no-value form; the definition is checked when it is loaded (M3),
  not on every frame.
- A format error is reported when the definition is built.
- A table or a console bound to something that is not a `Table` draws no
  rows; a chart whose slices add up to nothing draws its track alone.

## 9. Implementation notes

- `zenith-core::format`: `Format::parse`, `Format::write`, `Locale` (the time
  and date patterns the platform read).
- `zenith-core::value`: `Value::Image(Arc<ImageRef>)`.
- `zenith-render::element`: the definitions, `layout`, and `Scene`, which
  owns the shaped texts, the two layers and the glow masks, and returns the
  picture, the rectangle it painted again and whether a meter is moving.
  A glow is three box blurs of the shape's coverage, scaled by `strength`
  and a fixed gain.
- `zenith-render::element::lists` (`table`, `console`, and the kept shaped
  lines) and `zenith-render::element::shapes` (`chart`, `anim`).
  `zenith-core::value`: `Table`, `Value::Table`. `zenith-skin::script`
  turns an array of maps into one.
- `zenith-render::frame_clock`: `FrameClock`, told when each draw began and
  ended; it keeps no timer of its own, the window's timer is set from its
  answer.
- `zenith-platform-win::system::animations_enabled`
  (`SPI_GETCLIENTAREAANIMATION`); any other `WM_SETTINGCHANGE` asks the
  content to read it again.
- `zenith-platform-win::image`: decode through WIC (`IWICImagingFactory`,
  converted to 32-bit premultiplied RGBA), returning plain pixels that the
  caller wraps in a `Value::Image`. No new crate and no new `windows`
  feature: `Win32_Graphics_Imaging` was already on (ADR-026).
- Golden images: `crates/zenith-render/tests/golden/<element>@<scale>.png`,
  drawn with bundled fonts only so every machine gets the same pixels;
  compared per channel with a tolerance of 2 and at most 0.1 % of pixels
  over it; `ZENITH_UPDATE_GOLDEN=1` rewrites them.

## 10. Open questions

1. §6.4 writes an arc with `center` and `radius` and a text with `pos`. Here
   every element has one `rect`. M3's loader can accept both spellings; whether
   it should is decided with the skin format.

## What is implemented (2026-12-18)

FEAT-0020: §4.1–§4.9. FEAT-0021: §4.10 and §4.11. FEAT-0024 (2026-12-19):
falling thresholds, day and month names, and `Frame.radius`: a frame drawn
with a radius has a rounded panel with a `panel_line` frame line instead of
a filled rectangle. FEAT-0042 (2026-12-23): `Theme.outline`, set by
`Theme::with_outline`, is a widget's own frame line — a colour with the
line's opacity as its alpha, and a thickness in DIPs; it is not the
`panel_line` token, which a meter's track also draws with. The panel is then
filled to its edge and the line drawn over it wholly inside, so a partly
clear line shows the panel through it evenly; a thickness of 0 draws none.
Without it the hairline is drawn exactly as before.

- FEAT-0021, tested: a value change does not draw the static layer again
  and a new scale, theme, background or size does; only the changed
  element's rectangle is painted; a picture drawn in steps equals the one
  drawn at once (with overlapping, glowing elements); a move's start,
  middle, arrival, change of target and both eases; animations off; a
  bar's and a ring's glow lies along the lit part only; a label's glow is
  drawn once; the frame clock starts, stops with the last move and never
  asks for a frame sooner than its rate.
- FEAT-0021, seen in the running app (debug build, 100 %): glow around the
  lit parts and a label; meters moving once a second; the `perf` log's
  "frame clock stopped after 26 frames in 403 ms" each second, and no such
  line with `animations = false`.
- FEAT-0021, accepted by the owner (2026-12-18) in place of 60: the window's timer is Windows' `SetTimer`,
  which fires on the system's 15.6 ms tick, so the clock's 16.7 ms wait
  comes out at about 64 frames a second, not 60 (measured: 26 frames in
  403–418 ms). Asking for less gives 32.
- FEAT-0021: the 30 fps of battery saver is not built (no battery state
  before FEAT-0023).

- Tested: the formatter; each element's geometry, colours, thresholds and
  no-value form; the three layouts; ellipsis; that an unchanged text is not
  shaped again; the decoder's limits, magic bytes, a damaged file and a
  thread without COM; golden images of the seven elements at 1.0, 1.5 and
  2.0.
- Seen in the running app (debug build, this PC at 100 %, the debug widget
  on a solid panel): every element with live values, warn and crit colours,
  an unavailable value, a cut text, Windows' own time and short date, a
  decoded PNG plain and tinted, colour emoji.
- Not verified: the transparent mode by eye (a window capture shows black
  where the widget is clear); 150 % and 200 % in the running app (the
  goldens cover the drawing); a second monitor; JPEG, BMP and GIF files
  (PNG and ICO are tested; the others go through the same WIC call).
- Not built here: nothing calls the decoder but the debug widget, which
  uses a thread of its own; the scheduler's worker pool takes it over with
  widget instances (FEAT-0022). Definitions are checked only as far as the
  format string; the rest is the TOML loader's job (M3).

FEAT-0050 (2026-12-26): §4.13–§4.17, read from a skin's TOML and, for the
`Table` value, from a script's array of maps.

- Tested: a table's header, hairline and the first rows that fit, a
  column's own colour, a column the value lacks, no value; new rows drawn
  without the static layer being built again; a console's newest lines at
  the bottom in their level's colour; a line shown before not shaped again;
  a chart's shares as a bar, a pie and a donut, what counts as nothing, and
  no redraw while the shares stay put; an `anim` not playing for a first
  value, playing on a change, starting again on a change while playing,
  ending with the frame clock stopped, never playing with animations off,
  and each effect staying inside its element; golden images of the four at
  1.0, 1.5 and 2.0.
- Seen by the owner (2026-12-26) in the debug widget
  (`ZENITH_DEBUG_ELEMENTS=1`) on the solid panel at this desk's scale; no
  built-in widget uses them yet. Other backgrounds and scales: not checked.

FEAT-0051 (2026-12-26): §4.18–§4.21.

- Tested: the brackets' four corners to the pixel, and a value beside them
  not painting them again; a widget appearing from nothing to complete in
  its time, the static layer drawn once more at the end, complete at once
  with animations off; an `anim` not taking the counting for a change; the
  halo around what is drawn and not beyond its reach, the picture itself
  unchanged, made again only for what changed, and the same in steps as at
  once.
- An effect that is not playing (`anim`, the brackets once in) covers
  nothing, so one laid over a whole widget does not make every value under
  it paint the whole widget again.
- The per-widget Corner Brackets and Halo on Transparent switches, and the
  Animations switches (§4.21), saved and sent over the pipe: tested. The
  owner tried them in the running app on 2026-12-26 ("All work"). Not
  checked: the halo on every widget over a light and a dark wallpaper.
