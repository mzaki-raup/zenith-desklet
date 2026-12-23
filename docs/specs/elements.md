# Spec — Elements

**Status:** implemented (the first seven) · **Last updated:** 2026-12-18 · **Source:** docs/DESIGN.md §4.3, §6.4, §13 · **ADR:** ADR-026
**Owner crates:** `zenith-core` (format), `zenith-render` (definitions, layout, drawing), `zenith-platform-win` (image decode) · **Milestone:** M1

## 1. Purpose

An element is one drawn thing inside a widget: a text, a meter, a graph, an
image, or a group that lays other elements out. This spec says what the first
seven are, what each one's definition holds, how they are laid out and what
they draw for each kind of value. It is the shape M3's TOML loader will
produce, so the names here are the names a skin will use.

Not here: `chart`, `table`, `console`, `map` and `anim` (M3, with the widgets
that need them); widget types, instances and their windows (FEAT-0022); the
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
| `role` | The font role (DESIGN §13.2) | `widget_text` |
| `font` | A font id overriding the role's | none |
| `size` | Text size in DIPs | 14 |
| `align` | `start`, `center`, `end`, inside its rect; vertically it is centred | `start` |
| `color` | | `text` |

- A text with a field is laid out with tabular digits (DESIGN §13.2).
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
whole segments). Value, colours and no-value as the bar.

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
| `date` | Time | Windows' short date. A date pattern may also hold `ddd` / `dddd` and `MMM` / `MMMM`: the day's and the month's name, short or full, in English |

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
- Nothing runs when no value changes.

## 7. Permissions and privacy

An image path comes from the user or the skin's own `assets/` (DESIGN §6.5);
this area does not choose files. Nothing is sent anywhere.

## 8. Failure and offline behaviour

- A row or column that is too small for its children lets the last ones run
  past its edge, where the widget's own edge cuts them. Nothing shrinks.
- Image decode (`zenith-platform-win::image::decode`): the file must be at
  most 20 MB, start with the magic bytes of PNG, JPEG, BMP, GIF or ICO
  whatever its extension, and decode to at most 16,777,216 pixels (4096²) and
  16,384 on a side. Each refusal is a typed error naming the reason; the
  caller publishes `Unavailable` with it and logs it once in `render`.
- A value of the wrong kind for an element (a text bound to a bar) draws the
  element's no-value form; the definition is checked when it is loaded (M3),
  not on every frame.
- A format error is reported when the definition is built.

## 9. Implementation notes

- `zenith-core::format`: `Format::parse`, `Format::write`, `Locale` (the time
  and date patterns the platform read).
- `zenith-core::value`: `Value::Image(Arc<ImageRef>)`.
- `zenith-render::element`: the definitions, `layout`, and `Scene`, which
  owns the shaped texts, the two layers and the glow masks, and returns the
  picture, the rectangle it painted again and whether a meter is moving.
  A glow is three box blurs of the shape's coverage, scaled by `strength`
  and a fixed gain.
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
