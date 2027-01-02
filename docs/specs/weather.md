# Spec — Weather

**Status:** built, to be checked in the running app (FEAT-0103) · **Last updated:** 2026-12-31 · **Source:** docs/DESIGN.md §3, §7, §8.3 · **ADR:** ADR-057, ADR-058
**Owner crates:** `zenith-providers` (`weather`), `zenith-render` (`icon`), `zenith-skin`, `zenith-settings`, `apps/zenith` · **Milestone:** M4

## 1. Purpose

The weather where the user is, or in a town they chose for that widget:
now and the next five days, from Open-Meteo, which needs no key. It is the
first widget that reads the shared place ([location.md](location.md)) and
the first that asks the internet by itself.

The owner's answers (2026-12-31): each Weather widget follows the shared
place unless it was given a town of its own; the units are chosen once, in
Data & Privacy; it shows feels-like, humidity and wind, the chance of rain,
and sunrise and sunset, each with its own switch, "all with beautiful
weather wireframe icon".

## 2. User stories

- As a user, I add Weather and it shows my town's weather, once I have set
  a place.
- As a user, I add a second Weather and give it another town.
- As a user on a train, I still see the last weather it knew, marked with
  how old it is.
- As a user, I switch the Weather service off in Data & Privacy and nothing
  is asked.

## 3. Surfaces

**The widget** (Zenith Nova, `weather.widget.toml`), 320 × 300 DIPs, its three parts under the heading each on a card ([widgets.md](widgets.md), CR-0019):

- A heading: the `cloud-sun` icon, in the look of Settings → Appearance
  and its own **Icon Colour** as every widget's heading icon is, and a
  title, "Weather" or the user's own **Title Text** (CR-0017).
- Now: a large drawing of the sky that follows it, the temperature
  with its unit. Under them, across the whole card, the sky in words
  ("Thunderstorm with slight hail"): on a line of its own so that none of
  them is ever cut short (the owner, 2027-01-01, CR-0026). Beside
  the temperature, at the far edge, the place's name and, smaller under it, where it
  is to a hundredth of a degree ("3.14° N, 101.69° E"); **Place Name** and
  **Coordinates** switch them off. The coordinates are drawn, never
  logged ([location.md](location.md)).
- The drawing of the sky now **moves** (FEAT-0113, **Moving Weather
  Icon**, on at first): the sun's rays go slowly round and reach
  out in turn, clouds drift, rise and breathe, raindrops fall faster and
  faster and splash where they land, snow falls swaying and turning,
  fog and haze slide, stars twinkle each in its own time and lightning
  flickers. What falls comes and goes small, never at once, and every
  motion goes round a whole number of times in **12 seconds**, so the
  drawing has no seam (FEAT-0119). The days ahead and the small figures stand still. It moves
  only in a look of its own (§5), not in One Colour, and stands still
  with Spinning Shapes off in Settings → Appearance, with animations off
  in Windows, and while the widget is hidden; it is drawn again at the
  rate a wireframe is.
- The small figures, three across, each behind its own drawing: what it
  feels like, humidity, wind with the direction it blows from, the chance
  of rain today, sunrise, sunset.
- The next five days: the day's name, its drawing, the highest and the
  lowest temperature, and the chance of rain.
- A last line: how old the figures are when they could not be fetched
  ("Offline · 2 h old"), or why there are none ("Set a place in Settings,
  Data & Privacy", "the network is switched off").

Switches, each on at first: Icon, Title, Moving Weather Icon, Place Name,
Coordinates, Feels Like,
Humidity and Wind, Rain Chance (today's and each day's), Sunrise and
Sunset, Five Days, Halo on Transparent; and the corners (elements.md §4.18). **Weather
Icons** (§5) chooses how the drawings are painted. Made taller, the
widget keeps the temperature and the sky's words beside the middle of the
drawing.

**Its place**, under Place in the widget's settings: **Use My Location**
(on at first: the shared place of Data & Privacy). Off, the widget has a
town of its own: **Name** and **Coordinates**, typed, or filled by **Find
a Place…**, a dialog with the search of Data & Privacy
([location.md](location.md) §4.3) whose Use Place writes both. The button
is under every `place` setting, the Wireframe's too; a widget with a text
setting `place_name` gets the name as well.

**Data & Privacy** gains a **Weather** card with **Units**: Metric (°C,
km/h; at first) or Imperial (°F, mph), kept as `[privacy] weather_units`,
and a row for the service in the Services table. A new desktop does not
start with a Weather widget: it is added from the Widgets page.

## 4. The provider

### 4.1 What is asked

`weather{lat,lon,units}`: one request to
`https://api.open-meteo.com/v1/forecast` for the current temperature,
apparent temperature, humidity, weather code, wind speed and direction and
whether it is day; and, for six days from today, the weather code, the
highest and lowest temperature, the highest chance of precipitation,
sunrise and sunset; `timezone=auto`. The coordinates are rounded to two
decimals (about a kilometre) before they are sent, so the service is not
told the house, and two widgets a street apart share one provider.

It is a blocking provider on the worker pool, asked every 30 minutes and
never more often than every **15 minutes**, whatever a widget asks
(`min_interval`). The scheduler re-plans after a wake, so a laptop opened
in the morning asks at once. A Zenith that is started again within 15
minutes of a kept answer shows that answer, as fresh, and asks at its next
sample (BUG-0023).

### 4.2 Its values

A definition binds the names below; each instance's are its provider's
own (`weather.<lat>_<lon>_<units>.…`), so two towns never mix.

| Key | Value | |
|---|---|---|
| `weather.temp`, `weather.feels` | Number | In the chosen unit |
| `weather.temp_unit`, `weather.wind_unit` | Text | `°C` / `°F`, `km/h` / `mph` |
| `weather.icon` | Text | A glyph of §5: by the code, and by day or night |
| `weather.sky` | Text | The code in words, as Open-Meteo lists them; `Haze` when the air says so (below) |
| `weather.aqi` | Number | The US air quality index, 0 upwards; unavailable without the Air Quality service |
| `weather.humidity`, `weather.rain` | Percent | |
| `weather.wind` | Number | |
| `weather.wind_from` | Text | `N`, `NE`, … one of eight |
| `weather.sunrise`, `weather.sunset` | Time | In the place's own offset |
| `weather.day.0.name` … `weather.day.4.name` | Text | `Mon` … `Sun`, in English; 0 is tomorrow |
| `weather.day.N.icon`, `.max`, `.min`, `.rain` | Text, Number, Number, Percent | |
| `weather.age` | Text | Empty when fresh; else `Offline · 2 h old`. In a widget, also why there is no weather |
| `weather.place` | Text | The place's name; from the host, not the provider. Empty with no place |
| `weather.coords` | Text | `3.14° N, 101.69° E`, to a hundredth of a degree; from the host. Empty with no place |

### 4.3 Every field is checked

A number that is missing, not a number, or outside what weather can be
(a temperature beyond ±100 °C or its Fahrenheit, a humidity or chance
outside 0–100, a wind under 0 or over 500) makes **that value**
unavailable, and the others stay. An unknown weather code is "Unknown"
with the cloud. An answer that is not JSON, has no `current`, or is an
error object, is a failed sample.

### 4.4 Offline

Each good answer is kept, as it came, in
`cache/weather/<lat>_<lon>_<units>.json`. When a sample fails (no network,
Network off, the service switched off or down), the kept answer is shown
with its age in `weather.age`, up to seven days old (each day carries its
own date, so an old answer never puts a figure under the wrong day). With
nothing kept, or only something older, there are no values and the
widget's last line says why:

- Network or the Weather service switched off: the fetcher's sentence
  ("The network is switched off"). The sample is not a failure, so
  nothing is tried again before the next one is due; turning the switch
  back on asks at once.
- Anything else (no connection, a bad answer): "No answer from the
  weather service", and the scheduler backs off as for any provider.

## 5. The icons

Line drawings on the icon element's grid of 24 (elements.md §4.25), in
every look of the Appearance page: `sun`, `moon`, `cloud-sun`,
`cloud-moon`, `cloud`, `fog`, `haze` (a sun over two waves of dust),
`haze-moon` (a moon over them, for the night),
`drizzle`, `rain`, `sleet`, `snow`,
`storm` for the sky, and `thermometer`, `humidity`, `wind`, `umbrella`
(the chance of rain), `sunrise`, `sunset` for the figures. The fuller
looks give each a body, as the other glyphs have.

**In their own colours** (owner, 2026-12-31: more beautiful, with a few
kinds to choose from). **Weather Icons** in the widget's settings
(`sky`) is how every drawing of the widget is painted, the heading's and
the small ones too:

| Choice | `sky` | |
|---|---|---|
| Colour (at first) | `colour` | Filled and shaded: a golden sun and a pale moon in their own light, white clouds and grey ones that rain, blue rain, a yellow bolt |
| Colour Lines | `lines` | Lines, each thing's in its own colour; what is in front hides what is behind |
| Glass | `glass` | Tinted panes with a bright rim |
| Neon | `neon` | The coloured lines as glowing tubes |
| One Colour | `plain` | The line drawings above, in **Weather Icon Colour** and **Small Icon Colour** (shown only with this choice) and the look of the Appearance page |

The colours are fixed paints (`theme::pigment::sky`), not theme tokens:
a sun is not the accent's colour. Each drawing is made of pieces, one
thing each, and a look paints the pieces (`element/sky.rs`).

An `icon` element may now take its glyph from a value: `bind` names a key
whose text is a glyph's name, and `name` may then be left out; an unknown
name or an unavailable value draws nothing. A bound icon is in the dynamic
layer and is redrawn only when its name changes.

## 6. Threads and idle cost

No thread of its own: the scheduler and its pool. Between samples it costs
nothing; the widget redraws when a value changes, which is at most every
15 minutes.

**Haze** (FEAT-0111; owner, 2026-12-31: "Add haze"; ADR-059). The
forecast has no code for haze, so after each good forecast the air is asked
of `https://air-quality-api.open-meteo.com/v1/air-quality` for the same
rounded place: `current=us_aqi,pm2_5`. When the fine dust (PM2.5) is 35.5
µg/m³ or more — where the US index passes 100 — or, with no dust told, the
index is over 100, a sky that is clear, partly cloudy or overcast becomes
`haze` and "Haze" — `haze-moon` when the forecast says it is night
(BUG-0020). Rain, snow, fog and thunder stay what they are, and so
do the five days. A figure that is not a number, or not a possible one, is
not used. The answer is kept beside the weather's as
`cache/weather/<id>.air.json` and counts for three hours when offline; no
answer, or the service switched off, is a sky without haze, and the kept
file is removed.

## 7. Permissions and privacy

- The air's service is `air` (Air Quality) in Data & Privacy, on at
  first, with a switch of its own: off, the Weather shows no haze and
  asks only for the forecast.
- The service is `weather` in Data & Privacy, on at first, asked only while
  a Weather widget is shown and a place is known.
- Open-Meteo sees the rounded coordinates and the PC's address. `fetch.log`
  has the host alone. The cache file's name holds the rounded coordinates;
  it is in `cache/`, which no pack carries.
- A widget's own town is in `layout.toml` and leaves a pack with the other
  places unless Include Paths is ticked ([packs.md](packs.md)).

## 8. Failure and offline behaviour

- No place: every value is unavailable with "Set a place in Settings,
  Data & Privacy", and nothing is asked.
- §4.4 for a failed fetch; §4.3 for a bad field.

## 9. Implementation notes

- `zenith_providers::weather`: `parse` (pure, tested with two recorded
  answers and broken ones), `WeatherProvider` (fetch, cache, values).
- The host (`apps/zenith/src/weather.rs`) makes the provider for an
  instance from its place and the units and subscribes again when the
  place, the widget's own town or the units change. It tells the widget
  three things under keys of the instance: what its weather's keys start
  with, what the place is called (`weather.place`) and where it is
  (`weather.coords`). The widget reads
  `weather.…` through the first, so a definition never names a place.
- `zenith-render`'s sample values draw the widget in the gallery and the
  golden images: Kuala Lumpur on an afternoon of showers.

## 10. Open questions

None.
