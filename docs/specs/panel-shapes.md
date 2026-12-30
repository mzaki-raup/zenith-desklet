# Panel shapes

**Items:** FEAT-0041, FEAT-0096 · **Milestone:** M3 · **Format decision:** ADR-055

A widget's panel can be more than a rounded rectangle. What the widget shows
follows the outline: it is rearranged to the room the shape has, not shrunk
into a rectangle inside it (owner, 2026-12-22).

## 1. The shapes

| Name in files | Name in Settings | Outline |
|---|---|---|
| `rounded` | Rounded Rectangle | The one every widget had, and the default |
| `circle` | Circle | A circle; the widget is as wide as it is high |
| `oval` | Oval | An ellipse that fills the widget |
| `capsule` | Capsule | Round ends |
| `hexagon` | Hexagon | A point left and right |
| `octagon` | Octagon | Four corners cut evenly |
| `diamond` | Diamond | |
| `trapezium` | Trapezium | Narrower at the top |
| `parallelogram` | Parallelogram | Leans to the right |
| `triangle` | Triangle | Its point on top |
| `side-triangle` | Side Triangle | Its point to the right |
| `arc-triangle` | Arc Triangle | Its three sides are arcs |
| `barrel` | Barrel | Its left and right sides bulge |
| `arch` | Arch | Half an oval on top |
| `cut-corners` | Cut Corners | The top left and bottom right cut off |
| `notched` | Notched | The top edge steps down on the right |
| `leaf` | Leaf | Two round corners, two sharp |
| `shield` | Shield | |
| `corner-band` | Corner Band | A band along the top and the left; its inner edge is an arc |
| `wide-corner-band` | Wide Corner Band | The same, thicker |
| `corner-curve` | Corner Curve | A corner whose third side is an arc that bends into it, to two points |
| `slanted-end` | Slanted End | The right end cut at 45° |
| `steep-end` | Steep End | The right end cut at a steeper slant |

The last five in the table are from drawings of the owner's (FEAT-0096), where they stand
round a middle, one for each corner. So a panel can be **flipped**: *Flip Left to
Right* (`flip_across`) and *Flip Upside Down* (`flip_down`), each offered only for
a shape it changes. What the widget shows is never mirrored; it is laid out anew
in the outline as it then stands.

The **corner radius** (0 to 60 DIPs) rounds the corners of any shape that has
them, up to half way to the next corner. A triangle with sharp points and one
with round ones are the same shape with another radius.

`zenith_core::shape` holds the names and gives an outline as points. Nothing
else knows what a shape looks like.

## 2. Drawing

- One outline fills the panel, carries its frame line (or the user's own
  outline), and cuts acrylic, Mica and a picture. The frame line lies wholly
  inside it.
- Nothing is drawn outside: a scan line or a glow that reaches past the edge is
  cut there.
- The brackets bend along the outline, at its corners, as far from the edge
  everywhere. A shape without corners
  has four, where lines from its middle to the box's corners meet it.
- Identify's flash follows the outline.
- The rounded rectangle is drawn as it always was, to the pixel.
- The window is as large as the box. Its pixels outside the shape are clear, and
  Windows gives a click on a clear pixel to what is behind. So dragging,
  resizing and the right-click menu answer only inside the shape.

## 3. Which shape a widget has

The first of these that is set:

1. the instance's own, **Shape** under Panel Shape on the Desktop page
   (`panel_shape` in `[instance.settings]`; `default` follows on);
2. the app's, **Widget Shape** on the Appearance page (`[appearance]
   panel_shape`, part of the skin's look; `default` follows on);
3. the skin's, `shape` in the file's `[widget]` table;
4. the rounded rectangle.

**Corner Radius** is set per widget only (`corner_radius`); unset is the
file's `radius`. So are the two flips. A Dock has neither: it is a bar without a panel of this kind.
A name that is no shape warns with its file and line and is passed over.

## 4. Content

Worked out when the shape, the size, the padding or what a row needs changes,
never per frame. A value one digit longer rarely moves anything: a row's need is
the widest it has been, in steps of 6 DIPs.

- For every row of pixels it is known how far left and right the panel reaches,
  less the padding measured straight to the edge.
- The rows of a widget are placed as one block, from the top and share of the
  height that give each row the width it needs and the graphs, dials and lines
  the most room. Without anything that fills the height, the block stands at the
  shape's middle, which is lower in a triangle.
- A row whose parts don't fit side by side as the file has them is set close
  (each part as wide as it needs), and if that is too wide its parts are
  stacked.
- Something round (a dial, a ring, a pie, a wireframe) gets the largest circle
  there is room for.
- Grids with as many columns stand under each other: a calendar's days and the
  names above them keep one grid.
- A Log Scroller's lines each begin and end at the outline at their height. So
  do a Code Scroller's; one that wraps breaks at the narrowest line's width,
  and one that does not fades out at the edge. A Console Runner's lines come in
  at the bottom and go up, so they break at the narrowest width.
- A small mark in a corner (the clock's icon) moves to the highest place where it
  covers nothing, at the left or else the right; else to the top inside a ring.
  Where there is none (a dial that fills a small panel) it is left out.
- **Notched, not upside down**, is the one shape that has a place for the title
  (CR-0012). Its raised part, at the top left or, flipped, at the top right, holds
  the element the skin marks with `title = true` and nothing else: the icon at the
  panel's edge, so at the left or the right end, and the words beside it. The part is as wide as the title needs, never
  narrower than without one (45 % of the panel) and at most nine tenths of the
  panel with its slope; a longer title is cut with "…". It is as high as the
  title needs. The rest of the widget has the room below. A lone icon, the
  Clock's and the Battery's, is a title too: the raised part is at least as high
  as it needs. With no title and no icon, hidden or never there, the raised part
  is a step at most 8 DIPs high and the rest of the widget takes its place, as
  it takes the heading's in every other shape (CR-0013): lines and rows keep the
  panel's whole width, which the raised part itself would not give them. In
  every other shape, and in Notched upside down, titles and icons
  stay where they are.
- A text asks for 150 DIPs at most (more in a large size), so a long name is cut
  and doesn't push the rest about.

A widget may have an arrangement of its own: a `when` may ask for
`panel_shape = "circle"` or `shaped = true` (any shape but the rounded
rectangle), in an element, a `[[size]]` or a `[[resize]]`.

## 5. Size

A shape has less room than its box, so a widget is larger in one: its size and
its smallest size are multiplied by what the shape costs
(`Shape::grown`, and `grown_least`, which gives a little more, since words don't
shrink). A `[[size]]` that asks for the shape is taken as written.
Choosing another shape starts the widget at that shape's size, as another clock
face does.

## 6. Tests

- Every outline fills its box and never leaves it, with every radius.
- Every built-in widget in every shape, every way round, at its smallest, default and one and a
  half times its default size: nothing overlaps, no label or figure is cut
  short, nothing is past the edge.
- Golden images of each shape, every way round, at 1.0, 1.5 and 2.0.
- Without its icon and title each widget's content begins where they were, on a
  plain panel and in Notched both ways.
- A title is in the raised part of the one shape that has it and in no other; the
  part grows with it to its limit, and only a longer one is cut.
- A flip is offered for exactly the shapes it changes.
- An unknown shape warns and draws the rounded rectangle.

## 7. Not done

- A radius or a flip for the whole app, and a flip in a skin's file.
- Shapes turned by an angle, and shapes drawn by the user.
