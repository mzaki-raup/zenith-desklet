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
| Dot Colour, Signal Colour | `dot_color`, `ring_color` | accent_alt | The own place's dot and the rings of its signal (FEAT-0121) |
| Signal Size | `ring_size` | 5 | 1 to 10: how far the rings go; 5 is a ninth of the map's height, 10 twice that |
| Day and Night | `daylight` | on | |
| Grid Lines | `grid` | on | A line every 30° |
| Shaded Land | `land` | on | The land a shade darker than the sea |
| Other Places | `places` | None | None, or 01 to 10: how many places more are marked (§4.1) |
| Place *n*, Place *n* Dot Colour, Place *n* Signal Colour, Place *n* Signal Size | `place_n`, `dot_n`, `ring_n`, `size_n` | a city, warn, warn, 5 | Shown for the places there are |
| Cards, the three corner settings, Halo on Transparent | | | As every widget |

The map is in the `accent` colour and the dot in `accent_alt`, the secondary
colour (the owner, 2026-12-28), until the user gives the dot another.

## 4. The place

The widget asks for the source `place`. That is no provider and asks nobody
anything: the host tells each map its place through three keys of its
instance, which its definition reads as

| Key | Value |
|---|---|
| `place.title` | The heading: Title Text if the user changed it, else the place's name, else Title Text as it came |
| `place.coords` | Where the place is, to a hundredth of a degree; with no place, "Set a place in Settings, Data & Privacy" |
| `place.point` | A series of the latitude and the longitude in degrees; unavailable with no place |

They are told again when the shared place is found or changed, and when any
setting of the widget changes. A widget whose settings show no Use My
Location (or Follow My Location) switch has no place at all: a Wireframe
that is no planet, or whose Location Dot is off, keeps its own title. With
location off in Data & Privacy and Use My Location on, there is no place:
the map is drawn without a dot and the line says what to do.

### 4.1 Other places

Up to ten places more (the owner, 2027-01-01), each a `place` setting the
user types, pastes or finds as any other, with a dot colour, a signal colour
and a signal size of its own. A skin file holds 64 settings at most and a
place takes four, so there is no switch for each: **Other Places** says how
many there are, and the settings of the rest are not shown. A place has no
name. They are the widget's own settings: nobody is asked anything, and
like every place they leave with a pack only when the outside-paths box is
ticked. Two places never send their rings out at the same moment.

### 4.2 The land

The coast is lines, not areas: 53 of its 61 lines close on themselves, and
the other eight are joined end to end into the Americas, Europe with Asia
and Africa, Antarctica (closed by way of the south pole) and the end of
Siberia beyond the date line. Filled by the even-odd rule, a sea inside a
land (the Caspian) stays sea. The shade is the map's colour at 14 in 100,
in the static layer.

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
- Golden images of the widget with a place, with none and with four other
  places, at three scales.
- The widget's settings reach the map: the own dot's colours and reach, as
  many places as Other Places says, each in its colours.
- The land is the coasts' inside, and a sea within it is not.
- The static layer is not drawn again for the dot or a new minute.

## 9. Open

- A place has no name on the map.
- What the blinking costs in the running app is not measured.
