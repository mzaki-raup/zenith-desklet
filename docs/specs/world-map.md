# The World Map widget

**Status:** built (FEAT-0105), not yet looked at in the running app.
**Milestone:** M4, exit criterion 6.

## 1. Purpose

The world laid flat, with the half the sun shines on lit, and a blinking dot
where you are. It says at a glance where it is day, and shows that Zenith
knows the place the Weather and the Prayer Times go by.

## 2. User stories

- I add a World Map and see the coast of every land, and where it is day.
- With a place set in Data & Privacy, a dot blinks there, with rings going
  out from it like a signal.
- I give one map a town of its own, so two maps show two places.
- Its heading is the name of my place unless I type my own.

## 3. Surfaces

- The widget **World Map** (`zenith-nova/world-map`), 420 × 270 DIPs, never
  under 220 × 150. It is the user's to add; it is not on a new desktop,
  where no place is known yet.
- The element `map` (elements.md §4.28), which a skin may use too.
- Its settings:

| Setting | Key | At first | |
|---|---|---|---|
| Icon, Icon Colour | `icons`, `icon_color` | on, accent | The heading's globe |
| Title | `show_title` | on | |
| Title Text | `title` | World Map | Left as it is, the heading is the place's name, and "World Map" while there is no place or it has no name. The user's own words always win (the owner, 2026-12-29); a text setting cannot be empty, so the words it came with stand for "none" |
| Use My Location | `my_location` | on | The shared place of Data & Privacy ([location.md](location.md)); off, the town below |
| Name, Coordinates | `place_name`, `coordinates` | Greenwich | A town of its own, as a Weather widget has ([weather.md](weather.md) §3) |
| Coordinates Line | `show_coords` | on | The line under the map: `3.15° N, 101.70° E`, or what to do when there is no place |
| Dot at the Place | `dot` | on | |
| Day and Night | `daylight` | on | |
| Grid Lines | `grid` | on | A line every 30° |
| Cards, the three corner settings, Halo on Transparent | | | As every widget |

The map is in the `accent` colour and the dot in `accent_alt`, the secondary
colour (the owner, 2026-12-28).

## 4. The place

The widget asks for the source `place`. That is no provider and asks nobody
anything: the host tells each map its place through three keys of its
instance, which its definition reads as

| Key | Value |
|---|---|
| `place.title` | The heading: Title Text if the user changed it, else the place's name, else Title Text as it came |
| `place.coords` | Where the place is, to a hundredth of a degree; with no place, "Set a place in Settings, Data & Privacy" |
| `place.point` | A series of the latitude and the longitude in degrees; unavailable with no place |

They are told again when the shared place is found or changed, and when one
of the widget's four settings of its place or its Title Text changes. With
location off in Data & Privacy and Use My Location on, there is no place:
the map is drawn without a dot and the line says what to do.

## 5. The day and the night

The sun's place over the earth is reckoned from the time alone (the
Astronomical Almanac's low-precision formulas, good to about a hundredth of
a degree): its latitude is its declination, its longitude where it is noon
by the sundial. The line of dusk is, for each meridian, the latitude at which
the sun is on the horizon. The half with the day is lit faintly in the map's
colour and the line drawn over it.

The map binds `time.now`, which changes every second; it is drawn again only
when the **minute** changes, in which the line moves a quarter of a degree.

## 6. Threads and idle cost

No thread, no provider and no request. The coast and the grid are in the
static layer, drawn again only for a new size, theme or scale. The dot's
rings take 2.4 s on their way in 96 steps, so a blinking map is drawn at
most 40 times a second, and only the map's own area. With Spinning Shapes
or all animations off, and while the widget is hidden, nothing moves: one
ring stands half-way and the frame clock is stopped.

## 7. Security and privacy

- Nothing is asked of Windows or a service by this widget; the place is the
  one Data & Privacy already has, and that is off until the user turns it on.
- The place is drawn on the widget only. It is never written to a log, and
  the widget's `coordinates` and `place_name` leave with a pack only when the
  outside-paths box is ticked, as a Weather widget's do.

## 8. Tests

- A place lands on its pixel; the map is two to one in the middle of its room.
- The sun is over the equator at an equinox and a tropic at a solstice, and
  over Greenwich at its noon; the line of dusk stands upright at an equinox
  and leans 23.44° at a solstice.
- The heading is the user's words, then the place, then the widget's name.
- Golden images of the widget with a place and with none, at three scales.
- The static layer is not drawn again for the dot or a new minute.

## 9. Open

- The map has no other pins (DESIGN §4 says "with pins"): none is asked for
  yet.
- What the blinking costs in the running app is not measured.
