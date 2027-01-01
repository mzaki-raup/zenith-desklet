# The Animation widget

**Status:** built (FEAT-0120), not yet watched in the running app.
**Milestone:** M4. **Owner's request:** 2027-01-01.

## 1. Purpose

A widget that shows a wireframe scene in motion, chosen from a list: what is
seen from a seat in a spaceship, a car, a plane and more. It shows no data;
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
| Car Windscreen | `car` | The road ahead from a **right-hand-drive** car in the left lane: the broken middle line, trees and buildings on both sides, cars stopped on the left, cars coming the other way on the right with their lamps lit, one car ahead, hills on the horizon; inside, the bonnet, the dashboard, the pillars, the mirror, and the steering wheel with its dials **on the right**. |
| Deep Sea Porthole | `porthole` | A bolted round window: light from above, the sea bed going by with weed that sways, fish both ways with their tails going, bubbles rising. |
| Neon Grid | `grid` | A lit grid running to a low sun with bands sinking through it, mountains on both sides, stars that twinkle. |
| Plane Window | `plane` | The window seat: the horizon with mountains for half the way round and sea for the rest, waves, an island, clouds above and below, the wing with a lamp that blinks at its tip, the blind a little down; the plane banks a little. |
| World War Simulation | `war` | A war room's map of the world with a made-up exchange on it (§4.2). |
| Spaceship Cockpit | `cockpit` | Stars coming out of the middle, meteors of every size tumbling past on the left and the right, the top of a planet below with its grid, craters and ranges turning, under a canopy with its panel, a sight and a scanner; the ship rolls and sways. The first one. |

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

### 4.1 The loop

A scene is placed wholly by **the part of its loop that has passed**. Every
thing in it goes round a whole number of times in one loop, so the end of a
loop is its beginning and there is no seam. What stands beside the car's
road comes round after 432 m, which is one loop.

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
