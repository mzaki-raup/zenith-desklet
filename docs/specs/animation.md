# The Animation widget

**Status:** built (FEAT-0120), not yet watched in the running app.
**Milestone:** M4. **Owner's request:** 2027-01-01.

## 1. Purpose

A widget that shows a wireframe scene in motion, chosen from a list: what is
seen from a seat in a spaceship, a skyscraper going up, a network being broken into, a war room's map. It shows no data;
it is there to be looked at.

## 2. User stories

- I add an Animation widget and choose which scene it plays.
- I give it a title, an icon, a card and corners as any other widget has.
- I make it larger or smaller, and slower or faster.

## 3. Surfaces

- The widget **Animation** (`zenith-nova/animation`), 420 × 312 DIPs, never
  under 168 × 150. It is the user's to add; it is not on a new desktop.
- Its settings: **Scene**, **Speed**, the heading's **Icon**, **Icon
  Colour**, **Title** and **Title Text**, **Cards**, the three corner
  settings (elements.md §4.18) and **Halo on Transparent**.
- The element `scenery` (elements.md §4.27), which a skin may use too.

## 4. The scenes

Every scene is drawn in lines only, in the `accent` colour, with its lamps
and instruments in `accent_alt`. A to Z in the list:

| Scene | `scene` | What is seen |
|---|---|---|
| Building a Skyscraper | `tower` | A pair of tall towers going up, seen from all round (§4.3). |
| Network Intrusion | `hack` | A network of machines, and somebody getting at a server through it unseen (§4.4). |
| Spaceship Cockpit | `cockpit` | Stars coming out of the middle, meteors of every size tumbling past on the left and the right, the top of a planet below with its grid, craters and ranges turning, under a canopy with its panel, a sight and a scanner; the ship rolls and sways. The first one. |
| World War Simulation | `war` | A war room's map of the world with a made-up exchange on it (§4.2). |

### 4.2 World War Simulation

A made-up war on a map of the world, as a film's war room shows one (the
owner, 2027-01-01). Nothing in it is taken from anywhere or asked of
anyone: the places and the order of the shots are a fixed list in the
renderer, the same every loop.

- **The map:** the coast of the World Map, fainter, inside a frame, with a
  radar's line going over it four times a loop and two satellites each
  three times round the world.
- **The places:** fourteen, in the lamps' colour, each with rings going
  out from it — the USA (east and west), Russia (Moscow and Siberia),
  China, India, North and South Korea, the EU, Türkiye, Japan, Iran, South
  America and Australia — and three submarines, drawn as diamonds, in the
  Pacific, the Atlantic and the Indian Ocean.
- **The exchange:** 28 missiles, several in the air at once, each on an arc
  the shorter way round the world (over the Pacific it leaves one edge of
  the map and comes in at the other) with a fading tail. It opens with one
  shot over the Sea of Japan, widens pair by pair, the submarines come up,
  and it ends in a salvo.
- **What comes of a missile:** about half are caught — a line rises from
  where it was going and it ends in a burst in the air; the others fall, with
  rings and a cross, and that place goes faint and stops signalling.
- **Five lamps** at the foot of the map, one more lit at each turn for the
  worse.
- **The end:** at 0.93 of the loop it is over; the lamps go out and every
  place comes back, so the loop ends as it began.

### 4.3 Building a Skyscraper

A pair of tall towers built from nothing in one loop, in three dimensions
(the owner, 2027-01-01: "from foundation to the top tower antenna", "make a
klcc as model", "spinning while the building progress to finish"). The
model is the KLCC towers as the Wireframe's Twin Towers shape has them: a
star of sixteen points that steps in as it rises.

- **What is built, in order of height:** eight piles under each tower, the
  slab, the two towers floor by floor with their five steps in, the round
  annexe behind each, the legs and the two decks of the bridge between
  them as the floors pass it, then each pinnacle's cone, ball and mast.
  Only what is below the height reached is drawn, so every line grows
  upward.
- **The eye** goes round the pair twice in a loop, a little above it,
  looking at the floor being made, and draws back as the towers grow. The
  far side of each tower is fainter than the near one.
- **While it is built:** the floor being made is lit; a crane stands on
  each tower, its jib going round with a load on its line; a hoist runs up
  and down each tower's outer side.
- **A staff at the side** with a mark at the height reached.
- **Finished** (0.82 of the build): a lamp blinks on each mast and a band
  of light climbs each tower twice. Then it is taken down from the top
  (0.94 to 1), which is the next loop's beginning.
- **Standing still** (animations off) it is the finished pair: its loop is
  counted from there.

The scenes the widget began with and no longer has — Car Windscreen, Deep
Sea Porthole, Neon Grid, Plane Window — were removed on the owner's word
(2027-01-01, CR-0027). A widget that was set to one of them plays
Spaceship Cockpit.

### 4.4 Network Intrusion

A made-up break-in as a film shows one (the owner, 2027-01-01: "how hackers
bounce from node to node and proxying some network to hack a server
without being trace", "make it big"; then "not look good and impressive.
Please change it to more impressive and creative", which made it what it
is now: in 3D, seen from a place that goes round it). It is a picture and a
fixed list of stages in the renderer: nothing is read from this PC's
network and nothing in it is a way to do it.

- **The place:** a floor of squares, seen from above and to one side by an
  eye that goes round it once a loop and sways. Sixteen machines hang over
  it at their own heights, each with a thread down to a ring on the floor;
  27 lines join them, each an arch, with something going along every one.
- **The machines:** the fourteen relays are boxes that turn slowly. The
  intruder's own is a stone turning over a stand. The **server** is four
  machines one on the other on the floor with what it keeps, a stone, over
  them, inside a **cage** of bars that goes round, which is its firewall.
- **Looking round** (0.02 to 0.10): hoops go out over the floor from the
  intruder.
- **Hop by hop** (0.10 to 0.43): eleven hops by a roundabout way, never the
  straight one. Each is a lit arch that grows. The relay it reaches is
  then in the intruder's hands: it turns fast, a stone in it, a light
  standing on it, part of a hoop going round under it. A row of squares at
  the foot counts them.
- **The cage** (0.43 to 0.54): tried three times, each ending in a flash on
  its bars; the fourth opens a gap in it that stays.
- **Through** (0.54 to 0.58): the lit line reaches the server.
- **Out with it** (0.58 to 0.80): dots go in and small stones come out, all
  the way along; a light goes up and down the server and the stone over it
  grows small.
- **Followed** (from 0.70): a thick line in the accent colour comes back
  from the server along the way taken, a light from above on its head and
  a sight going round on the floor under it.
- **Cut** (0.80): the intruder cuts an arch behind itself, with a burst,
  and the way from there back to its own machine goes dark, hop by hop.
  The one who follows reaches the relay before the cut (0.85), looks
  about, and draws back.
- **As it was** (0.93): the cage whole, the stone its own size.

### 4.1 The loop

A scene is placed wholly by **the part of its loop that has passed**. Every
thing in it goes round a whole number of times in one loop, so the end of a
loop is its beginning and there is no seam.

**Speed** is 1 to 20, 5 at first: a loop takes 120 seconds divided by it
(24 seconds at 5). The moment is counted within one loop, so it stays exact
however long the PC has been on.

## 5. Data

None. `[instance.settings]` holds `scene` and `speed` beside the settings
every widget has.

## 6. Threads and idle cost

No thread and no provider. It is drawn on the UI thread with the frames a
turning wireframe has (half the frame clock's, elements.md §4.22) and only
while it is shown: a hidden widget, a full-screen app and the other pauses
stop it as they stop any animation. With **Spinning Shapes** off, or
animations off, it stands still at the beginning of its loop, complete. Its
lines are gathered into a few strokes a frame; what it costs while it plays
has not been measured yet (the item's App box).

## 7. Permissions and privacy

Nothing is read, fetched or written.

## 8. Failure and offline behaviour

There is nothing to fail. An area under 8 pixels either way is left empty.

## 9. Implementation notes

- `zenith-render/src/element/scenery.rs`: `Scenery { scene, speed,
  thickness, color, light }` and one function a scene. Lines are cut to the
  element's area; a scene seen through a window (the plane's, the porthole)
  keeps only what is inside its rounded outline.
- Things are placed by `rnd(n, salt)`, which is the same every time, so a
  scene looks the same on every PC and in the golden images.
- The heading's icon is the `console` glyph until the widget has one of its
  own.

## 10. Open questions

- More scenes (a train's window, a city at night, a radar room) when the
  owner asks for them.
- Whether a scene should follow the theme's other colours or have real ones,
  as a wireframe can.
