# Edge fillers

**Items:** FEAT-0110 · **Milestone:** M4 · **Builds on:** [panel-shapes.md](panel-shapes.md)

A panel in a shape has more room than what the widget shows needs: above and
below the rows of an oval, in the points of a hexagon, in the wide end of a
corner band. An **edge filler** is a faint drawing in that room. The owner,
2026-12-31: "there is some blank space near the edge … fill up the blank
space with … patterns, objects, geometry shape, wireframe"; and on 2027-01-02:
all four kinds and more of our own, one for the whole app **and** one a widget,
**one at a time**.

## 1. The fillers

| Name in files | Name in Settings | Kind | What it is |
|---|---|---|---|
| `none` | None | | Nothing; the default |
| `dots` | Dot Grid | Pattern | Small dots in rows and columns |
| `hatching` | Hatching | Pattern | Slanted lines |
| `grid` | Fine Grid | Pattern | Squares |
| `honeycomb` | Honeycomb | Pattern | Hexagons that share their sides |
| `waves` | Waves | Pattern | Wavy lines |
| `triangles` | Triangles | Geometry | Rows of triangles |
| `rings` | Rings | Geometry | Circles around the widget's middle |
| `plus-marks` | Plus Marks | Geometry | Small crosses |
| `diamonds` | Diamonds | Geometry | Small diamonds |
| `wire-cubes` | Wire Cubes | Wireframe | Cubes seen from a corner |
| `wire-gems` | Wire Gems | Wireframe | Cut stones |
| `wire-pyramids` | Wire Pyramids | Wireframe | Pyramids |
| `binary` | Binary | Read-out | Rows of noughts and ones |
| `bar-code` | Bar Code | Read-out | Rows of thick and thin bars |
| `ruler-ticks` | Ruler Ticks | Read-out | Rows of a ruler's marks, each fifth and tenth longer |
| `radar` | Radar | Read-out | Wide rings and twelve spokes from the widget's middle |
| `circuit` | Circuit Traces | Our own | Lines along a grid with pads where some end |
| `constellation` | Constellation | Our own | Stars, some joined by lines |
| `stardust` | Stardust | Our own | Scattered dots of several sizes |
| `shards` | Shards | Our own | Scattered triangles |

`zenith_core::filler` holds the names. A filler is the same every time it is
drawn: what looks scattered comes from the cell's place, never from a clock or
a random number.

There is one filler at a time on a widget. A filler is not an element: no skin
file names one, and no element draws one.

## 2. Where it is drawn

A pixel is **free** when all of these hold:

1. the panel has a shape other than the rounded rectangle (that one's room is
   its padding, and stays empty), and the widget has a panel at all (a dock's
   bar has no filler);
2. it is 5 DIPs or more inside the outline, and not in a notched panel's raised
   part, which is the title's;
3. it is not within 6 DIPs of the place of anything the widget shows: every
   element but the brackets and the effects (`anim`), which are laid over the
   widget;
4. it is not **between** two such places in its row of pixels, nor in its
   column. So the gaps between a widget's rows and columns stay empty, and only
   the room around the whole of what it shows is filled.

A filler is drawn over the whole panel and shows only on the free pixels
(`room::Outline::free`, then `filler::paint`). It is the first thing drawn on
the panel's background, under every label, track and mark.

- **Colour:** the accent token: lines at 30 % of it, filled parts at 40 %. No
  colour of its own.
- **Size:** its figures are in DIPs and its lines one DIP wide, so it looks the
  same at every scale.
- **Cost:** it is part of the static layer, drawn when that layer is: on a new
  size, scale, theme, background or shape, and when a place of what the widget
  shows moved. Never per frame, and nothing is kept for it but those places.
- It is on the panel whatever the background is, and comes in and goes with the
  widget's entrance like the rest of the panel.

### 2.1 The title's card

A filler comes up to the title, beside it and above it. So while a widget has
a filler its title stands on a card (owner, 2027-01-02: "some rounded rectangle
box for the title … the size of the box will follow the length of text /
custom text"): the look of a `card` element, its corners 6 DIPs round, around
the title's icon and text and 6 DIPs past them sideways, 4 up and down. It is
as long as what the title says, the user's own text too, and is drawn with
the filler, under the title. There is none without a filler, for a widget
that shows neither title nor icon, and for a title in a notched panel's raised
part, which is its box already.

## 3. Which filler a widget has

The first of these that is set:

1. the instance's own, **Edge Filler** under Panel Shape on the Desktop page
   (`edge_filler` in `[instance.settings]`; `default` follows on, `none` is
   none for this widget whatever the app has);
2. the app's, **Edge Filler** on the Appearance page (`[appearance]
   edge_filler`, `none` at first; `SetAppearance` `edge-filler`). It is saved
   with the look, as the Widget Shape is.

Every widget that can have a shape has the setting without its file saying so.
A widget whose file has its own `panel_shape` setting has none.

## 4. Tests

- Every filler draws only on free pixels, draws something where there is
  room, nothing where there is none, and the same picture twice.
- The free room of an outline: nothing outside it or nearer its edge than the
  margin, nothing in a place that is taken or between two.
- A widget with a filler differs from the same widget without one only in
  free pixels; in a rounded rectangle not at all.
- A widget's own filler, `default` and `none` against the app's; the setting is
  there for a shaped widget and not for a dock.
- `[appearance] edge_filler` read, written and refused when it is no filler;
  `edge-filler` over the pipe.
- The title's card is longer for a longer title and as high; there is none
  without a filler, without a title, in a rounded rectangle and in a notched
  panel's raised part.
- A golden image of every filler on one widget in one shape.

## 5. Not done

- More than one filler at once, a filler's own colour or strength, and a
  filler that moves.
- A filler a skin brings, or one drawn by the user.
