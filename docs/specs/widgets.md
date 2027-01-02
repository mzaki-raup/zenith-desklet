# Built-in widgets

**Status:** Built (FEAT-0024) · **Design:** [DESIGN §7](../DESIGN.md#7-widget-catalogue), [§4.5](../DESIGN.md#45-widget-instances), [§13](../DESIGN.md#13-visual-design--built-in-skin-zenith-nova)

## 1. Purpose

The seven widgets M1 ships: System Monitor, Clock, Calendar, Disk Space,
Network, Battery and Volume. Each is a **definition**: the elements it is made
of, the providers it needs, and what a click or the wheel does on it. The
definitions are written in Rust now and are the type M3's TOML loader will
produce, so the host that draws them does not change when skins arrive.

## 2. User stories

- I start Zenith on a new PC and see the seven widgets, with real figures.
- A provider that fails shows dashes on its own widget; the others carry on.
- I turn the wheel over Volume to change the volume and click it to mute.
- The Calendar shows the new day at midnight, not an hour later.

## 3. Surfaces

- `zenith-render::widgets` — `Definition`, `Source`, `Action`, `Shape`, the
  seven definitions and `built_in()`.
- `apps/zenith::definition_widget` — the one widget the host has: it draws any
  definition from the bus's values.
- `zenith-providers::calendar` and the control half of `zenith-providers::audio`.
- `zenith-platform-win::widget` — `WidgetEvent::Clicked` and `Scrolled`.

## 4. A definition

| Field | Meaning |
|---|---|
| `widget` | The widget type (id, name, default settings), as `resolve` takes it |
| `size` | Width and height in DIPs: what a new instance is made at |
| `min_size` | The smallest an instance may be resized to, in DIPs (FEAT-0031): at it, and at the default and twice the default, at 100 % and 200 %, nothing overlaps or leaves its group and no label or figure is cut short; only user data of any length (an adapter's or a volume's name) may end in an ellipsis. Disk Space's minimum height is its height for the drives it has |
| `radius` | Corner radius of the panel in DIPs; the panel has a `panel_line` frame line, or the instance's own outline (DESIGN §4.5) |
| `sources` | Each provider it needs, by kind, with the interval it asks for |
| `root` | The element tree ([elements.md](elements.md)) |
| `on_click`, `on_scroll` | An `Action`, or nothing |
| `shape` | For a widget whose elements follow a value: the key, and a function building the definition from that value's text |

A widget subscribes to every key its elements name. A key belongs to the
source whose kind is the part before its first `.` (`cpu.total` → `cpu`).
One epsilon is used for every key: 0.002.

The actions are `ToggleMute` and `ChangeVolume`. A definition can't name
anything else, so a skin never reaches a Windows call of its own.

## 5. The twelve

| Widget | Size (DIPs) | Sources and intervals | Shows | Thresholds |
|---|---|---|---|---|
| Clock | 288 × 120 (Digital), 216 × 252 (Analog), 236 × 272 (Neon Ring), 236 × 322 (the two of two parts) | `time` 1 s | One of five faces, the short date under each: the time in Windows' format; a dial with three hands; the time inside a ring of sixty segments lit by the second | none |
| Calendar | 272 × 270, never under 244 × 244 | `calendar` 1 h, and at midnight | Today's date (day, month and year), the weekday heads, a 6 × 7 grid with today in the accent, in any of seventeen calendars | none |
| Weather | 336 × 304 | `weather` 30 min | The sky now and for five days at the shared place or a town of its own ([weather.md](weather.md)) | none |
| Prayer Times | 280 × 441 | `prayer` 1 s, `time` 1 s | The date and the time, the next prayer with a countdown, today's times with the next one highlighted, the Hijri date, the zone with its places and the source ([prayer-times.md](prayer-times.md)) | none |
| Uptime | 336 × 188 | `uptime` 1 s | How long Windows has run: rings for hours, minutes and seconds around the days over a turning core, since when, and the way to the next milestone | none |
| Volume | 272 × 96 | `audio` 66 ms while something plays, else 500 ms | The volume as a figure and a bar, "Muted", the peak level as a second bar | peak: warn 0.8, crit 0.95 |
| Battery | 176 × 202 | `battery` (event-driven) | Charge as an arc and a figure, the state, the time left | falling: warn 0.2, crit 0.1 |
| System Monitor | 340 × 283 | `cpu`, `memory`, `gpu` 1 s | Three segmented rings, the CPU history, RAM and GPU memory used and total | warn 0.75, crit 0.9 |
| Disk Space | 320 × (134 + 34 per volume) | `disks` 30 s, `diskio` 1 s | Per volume: letter, label, free of total, a bar; read and write rates with their histories | bar: warn 0.85, crit 0.95 |
| Animation | 420 × 312 | none | A wireframe scene that moves: one of four ([animation.md](animation.md)) | none |
| World Map | 420 × 270 | `time` 1 s, `place` | The coast of the world, the day and the night, a blinking dot at the place ([world-map.md](world-map.md)) | none |
| IP Addresses | 480 × 190 | `ip` on a change, `public_ip` 30 min | Each connected adapter with its IPv4 and IPv6 address, and the public address once it is switched on ([ip.md](ip.md)) | none |
| Feed Ticker | 560 × 84 (420 × 250 as a list) | `feed` 15 min | Headlines of up to ten RSS and Atom feeds, as a line that moves or a list; a click opens the page after asking once for its site ([feed.md](feed.md)) | a click on a headline |
| Wireframe | 216 × 216 | `place` | A shape's outline, turning: one of 47 (§5); a planet's dot can follow the shared place | none |
| Log Scroller | 420 × 220 | `log`, as lines arrive | The lines of the logs the user chose, in time order, a colour bar for each source | by level: warn, crit |
| Network | 300 × 246 | `network` 1 s | Down and up rates with their histories, totals, the adapters counted | none |

- **Battery** is left off the desktop when Windows reports no battery.
- **Disk Space** follows `disks.letters`: when a volume comes or goes the
  definition is built again and the window resizes. It subscribes to the keys
  of all 26 letters so a new volume has its values at once.
- Month and day names are English (`MMMM`, `dddd` and their short forms in a
  date pattern, [elements.md](elements.md)); the first day of the week is
  Windows' (`LOCALE_IFIRSTDAYOFWEEK`).
- **Clock faces** (FEAT-0040; owner, 2026-12-22). A clock is Digital, Analog
  or Neon Ring, chosen per instance: `face = "digital" | "analog" | "ring"` in
  its `[instance.settings]`, from the **Face** submenu of its right-click menu
  or the **Face** row of its panel on the Desktop page. A missing `face` is
  Digital; one that is none of the three is Digital with a warning under
  `config`. Analog is a `dial` ([elements.md](elements.md) §4.12): hour marks
  in label text, hour and minute hands in main text, the second hand and the
  pin in the secondary colour. Neon Ring is an `arc` of sixty segments from
  twelve o'clock, in the secondary colour with glow, bound to `time.second`;
  it empties as the minute turns over. Minimum sizes: 170 × 84, 120 × 136 and
  170 × 186. Choosing a face puts the clock at that face's own size, since a
  size made for one shape does not suit another. A definition that has
  several looks says so in `Definition.looks` (`Looks`: the title, the
  setting, the options and how to build each); the host, the menu and
  Settings read that and know nothing of clocks. Every face ticks once a
  second and none moves between seconds.
- **Faces of two parts** (FEAT-0058; owner, 2026-12-27). **Analog + Digital**
  (`analog-digital`) has the dial and the time, **Digital + Neon Ring**
  (`digital-ring`) the time and the ring, one over the other with the date
  under both. **On Top** in the clock's pane says which is over the other:
  `analog_digital_top` (`analog`, the default, or `digital`) and
  `digital_ring_top` (`digital`, the default, or `ring`). The ring beside a
  time has the second alone inside it, not the time again. The dial's
  options are offered for Analog + Digital too. Smallest: 170 × 218.
- **Headings** (CR-0018; owner, 2026-12-31). System Monitor, Disk Space
  and Network have a heading as Uptime's: an icon, shown with the widget's other icons (`icons`), and a title
  (`show_title`, `title`), each on at first; with
  neither, the widget is as much lower as the heading was high. Under a
  heading there are 8 to 13 DIPs of air before what the widget shows, in
  these three, Prayer Times and Uptime.
- **Cards** (CR-0019; owner, 2026-12-31). Prayer Times, Weather, Disk
  Space and System Monitor show each of their parts on a rounded card
  ([elements.md](elements.md) §4.26) with 8 DIPs between cards: Prayer
  Times the date and time, the next prayer with its countdown, the day's
  times, and the zone with its places and, last, the source; Weather the
  sky now with the place, the small figures, and the days ahead; Disk
  Space the drives, and reading and writing; System Monitor the rings, the
  processor's load over the last minute (which now says so), and the
  memory in use and in all, the PC's on the left and the graphics card's
  on the right, each behind its icon. The Calendar has the month on one
  card (with a second calendar, that calendar's date under it) and the
  weekdays and days on another; Code Scroller, Console Runner, Log
  Scroller, Uptime and Volume have what they show on one card (CR-0020).
  **Cards** (`cards`, on) hides the cards and leaves everything where it
  is.
- **Battery, Network and Wireframe** have cards too (CR-0022; owner,
  2026-12-31), with the same switch: Battery one; Network one for what
  comes and goes now and in all, one for the graph and one for the
  adapters; Wireframe one for its title, over or under, and one for its
  shape. Battery has the heading every widget has: its icon in the look of
  Settings → Appearance (Icon), and a title (Title, Title Text), and is 26
  DIPs lower with neither. On a PC without a battery it stands at 100 %
  and says "On AC"; how long it lasts stays unavailable.
- **Network's Adapter** (FEAT-0118; owner, 2026-12-31): All, or one of
  the PC's connected adapters from A to Z; the widget then shows that
  adapter's traffic alone (providers.md §4.6). The choice is the
  instance's `adapter` setting, which no skin lists.
- **System Monitor's Indicator** (FEAT-0116; owner, 2026-12-31). The three
  loads are shown as **Meter** (the ring, as before), **Bullet Chart**,
  **Donut** (a whole ring), **Needle Gauge**, **Segmented Bars**, **Tank**
  or **Waffle Chart** (`indicator`; [elements.md](elements.md) §4.4). With
  Meter and Donut the figure is in the middle under the icon; with the
  others it is under the indicator and there is no icon. **Percent
  Marks** (`percent_marks`, on) shows or hides the marks of the Bullet
  Chart and the Needle Gauge. The marks are lines, not numbers: the
  figure under each indicator says the value.
- **The Clock** (CR-0021) has a card for each clock of its face (one, or
  two on a face of two parts) and one for the date, with the same
  **Cards** switch. Its date is written in 15 and in the form **Date
  Form** (`date_form`) says: As Windows (the short date of Windows'
  settings, as before), Short `31/12/2026`, Medium `31 Dec 2026` or Long
  `31 December 2026`. The faces are 16 DIPs wider and 30 to 52 taller:
  Digital 288 × 120, Analog 216 × 252, Neon Ring 236 × 272, the two of
  two parts 236 × 322; 44 lower without the date, 26 taller with a title.
- **The Calendar with a second calendar** (CR-0020) writes the day in 12
  and the other calendar's day in 10 close under it, the two in the
  middle of the cell with what room is left over and under them
  (CR-0030), its heading in 11 (10 for a long calendar's date) and the second
  calendar's date in 11; it is 137 DIPs taller than with one, which
  leaves each day and the day under it their height in every shape
  (BUG-0024).
- **Wireframe's title** stands under its shape or, with **Title Place**
  (`title_place`) on Top, over it (FEAT-0115). Uptime says since when as the
  full date, `7 December 2026`, without the word Since, which no longer
  fits beside the rings.
- **Icons** (FEAT-0058; owner, 2026-12-27). Outline icons
  ([elements.md](elements.md) §4.25), shown or hidden per widget (`icons`,
  on): a clock in the clock's top left corner, a calendar beside the month,
  a speaker beside Volume, a battery in the corner, a processor, memory and
  graphics card over System Monitor's figures, a drive beside each volume,
  and an arrow beside Network's two rates. **Icon Colour** (`icon_color`)
  is the widget's accent, or one the user picks for that widget. How all of
  them are drawn is **Widget Icons** on the Appearance page (FEAT-0071,
  [elements.md](elements.md) §4.25). None of these
  change the widget's size; a Digital clock with its icon cannot be made
  narrower than 200 DIPs (170 without), where the two would meet. Volume and
  Network keep room for theirs always: at least 188 and 266 wide. Wireframe
  and the Dock have none.
- **Three rings** (FEAT-0063; owner, 2026-12-27). Neon Ring, alone or beside a
  time, has the seconds outermost (sixty thin segments), the minutes inside
  them (sixty, thicker) and the hours innermost (twelve, thickest). Each has a
  switch and a colour in the pane: `ring_seconds`, `ring_minutes`, `ring_hours`
  (on) and `ring_second_color` (secondary), `ring_minute_color` (main text),
  `ring_hour_color` (accent). The face is 220 × 236, at least 200 × 216.
- **LCD Digits** (FEAT-0109; owner, 2026-12-31). A switch (`lcd`, off) on
  every face that shows the time as digits: it is drawn as on a
  liquid-crystal display ([elements.md](elements.md) §4.2).
- **Resized** (BUG-0016; owner, 2026-12-31). What stands beside a drawing
  stays beside its middle when a widget is made taller: Uptime's lines
  beside its rings, the Weather's temperature beside its sky.
- **Headings** (FEAT-0062, FEAT-0065; owner, 2026-12-27). Log Scroller, Code
  Scroller and Uptime have a line at the top with an icon and a title, each
  shown or hidden (`icons`, `show_title`, on); the title is the user's own
  (`title`, up to 60 characters; empty is Logs, Code or Uptime). With both
  hidden the content has the room.
- **Calendars** (FEAT-0064; owner, 2026-12-27). **Calendar** (`system`) is the
  calendar the month is drawn in, and its title is today's date in it ("19 December 2026", "10 Rejab 1448 AH"; CR-0029), new just past midnight. **Also Show** (`also`, none) is a second one,
  whose date for today is a line under the title and whose number for each day
  is under that day, smaller, in the secondary colour; 56 DIPs more. The systems are
  in [providers.md](providers.md) §4.10. The weekday heads are the same in all.
- **Uptime** (FEAT-0065; owner, 2026-12-27) has the clock's three rings with
  the days in the middle; **Rings**, their colours, **Turning Core** (the slow
  outline shape behind the days), **Started At** and **Next Milestone** are
  settings. The core keeps turning, which costs what a Wireframe does (§14 of
  DESIGN), so it can be switched off; without the rings the days are a line of
  text. It is not on a new desktop.
- **The Clock's title** (FEAT-0098; owner, 2026-12-30). Every face can have a
  title over it, with a text of the user's ("Clock" without one). It is off to
  begin with. On, the icon stands before it instead of in the corner, and the
  widget is a row taller: 22 for Digital, 24 for the others.
- **Clock options** (FEAT-0043; owner, 2026-12-23). Per clock, as on/off
  settings in its `[instance.settings]`, shown as checkboxes in its pane in
  Settings: **Show the Date** (`date`, on) for every face; and for the
  Analog face **Hour Numbers** (`numbers`, off), 1 to 12 inside the marks in
  main text, **Hour Marks** (`marks`, on), the twelve marks beside them, and
  **Second Hand** (`second_hand`, on). A clock without its
  date is 24 DIPs shorter, at its minimum too, and takes that size when the
  switch changes. A value that is not `true` or `false` is the default. A
  definition made from its instance's settings says so in
  `Definition.configure`; the host and the widget build it again when a
  switch or the face changes, and know nothing of clocks. A face lists only
  the switches it has, so Hour Numbers, Hour Marks and Second Hand are offered for the
  Analog face alone.
- **Wireframe** (FEAT-0056; owner, 2026-12-26) is a `wireframe` element
  ([elements.md](elements.md) §4.22) in the accent colour, which each widget
  can have of its own. Its **Shape** is chosen in its pane or its
  right-click menu, and its **Speed** by a slider, 1 to 60 turns a minute for
  every shape (CR-0009; first each had a lower limit of its own), one setting
  a shape so each starts at what suits it: Globe 4, Cube, Pyramid and Diamond
  5, Icosahedron 4, Torus 3, DNA Helix 6. FEAT-0074 (owner, 2026-12-29) added 21 more:
  Planet, Earth, Rocket, Spaceship, Satellite, UFO, Jet Fighter, Modern
  Building, City Skyline, Bridge, Radio Tower, Wind Turbine, Stadium, Man's
  Head, Woman's Head, Alien, Robot Head, Skull, Exoskeleton, Heart and Sports
  Car. FEAT-0091 (owner, same day) added twelve: KLCC Twin Towers, Penang
  Bridge, A Famosa, Mount Kinabalu, Palace of Justice, Istana Negara, Shah
  Alam Mosque, Federal Territory Mosque, Al-Azim Mosque, Eagle, Space Ground
  Station and Satellite Dish; and FEAT-0094 five: Malayan Tiger, Malaysian
  Flag, the Emblems of Malaysia, Malacca and Selangor; and FEAT-0095 a Formula
  One Car. Every shape but the seven solids has
  **Colours** (FEAT-0099): Accent, at first, or Real Colours, each part as it is
  on the real thing. Planet and Earth have a **Location Dot**: a
  switch (on), and its **Coordinates**, a place as a map writes it
  ([skin-format.md](skin-format.md) §4.5), Greenwich until the user sets
  them. **Follow My Location** (FEAT-0093; off at first, shown with the
  dot) puts the dot at the place of Data & Privacy instead
  ([location.md](location.md)); while that is off or no place is known the
  Coordinates count. The widget looks nothing up itself: the host tells it
  through the `place` source a World Map has ([world-map.md](world-map.md)
  §4). Every shape can have a
  **Title** under it (FEAT-0092; off at first), the user's own words
  (**Title Text**, up to 60 characters; empty is Wireframe) on one line;
  while it follows a place that has a name and Title Text is as it came,
  the title is that name (the owner, 2026-12-29). The name is the one the
  IP service or the user gave: a place Windows found has none, and no town
  is looked up for it (the owner, 2027-01-01). It is in
  the accent colour and cut with an ellipsis where they are too long; the
  shape is drawn in the room above it. All shapes are one size, so another
  shape keeps the size the user gave; a clock's faces are not, and start at their
  own. It never rests while it is shown, so a new desktop does not have
  one: the user adds it.
- **Log Scroller** (FEAT-0052) is a `console`; what it follows is chosen in
  Settings and is no setting of the skin ([log-scroller.md](log-scroller.md)).
  It is not on a new desktop: the user adds it.
- Deferred by the owner (2026-12-16; the analog face was brought forward on
  2026-12-22): the analog clock face (M3), the Hijri
  date (M4), `.ics` events (M5).

## 6. Click and wheel

- Unlocked, a widget is all caption so it can be dragged. A press that ends
  without the window having moved is a click. Locked, the button-up is the
  click. A click-through widget gets neither.
- An unlocked widget's click also **selects** it (FEAT-0114, DESIGN §5.3):
  an accent frame and eight grips show where it is held to be resized.
  While selected, its edges (8 DIP) and corners (16 DIP along each edge)
  answer `WM_NCHITTEST` as Windows' own sizing borders do, so the pointer
  shows the arrows for them; the resize itself is Zenith's, with the mouse
  captured, through the same `resize` its content takes from Settings →
  Desktop, and ends in the same `Moved` event that saves the layout. The
  click still does what it did before (a Volume widget mutes). A press off
  every widget unselects it. The Dock is never selected: its size is its
  items' and its settings'. The frame and grips are part of the widget's
  picture, so Settings → Desktop shows them too.
- The wheel arrives as `WM_MOUSEWHEEL`, 120 to a notch. A widget is never the
  focused window, so this relies on Windows' "Scroll inactive windows when
  hovering over them" (on by default).
- The host turns the event into a request on `audio::Control` and pokes the
  `audio` provider. The provider does it on its own thread before its next
  sample (`metrics::audio_adjust`) and publishes the new volume with it. One
  notch is 2 %. Raising the volume un-mutes.
- Once the wheel has rested for 250 ms after a change, Windows' "Default
  Beep" is played once, so the new volume is heard, as Windows' own slider
  does (owner, 2026-12-19). A click makes no sound. A sound scheme without
  that sound stays silent. **Beep When the Wheel Changes the Volume** in the
  widget's pane in Settings switches it off for that Volume widget
  (`[instance.settings] beep`, `true` by default; FEAT-0035): its turns go
  through `Control::scroll_quietly`, and another Volume widget keeps its own.

## 7. Threads and idle cost

- No new thread. Volume changes run on the thread that samples `audio`.
- The `calendar` provider is due just past the next local midnight or after
  its interval, whichever is sooner; the scheduler's bounded waits and its
  re-plan on resume and clock change cover a sleeping laptop.
- `audio` is sampled every 66 ms only while its last peak was above zero;
  otherwise at 500 ms or slower. The peak bar therefore starts up to half a
  second after sound begins.
- A widget redraws only when a value it shows changed by more than the
  epsilon, or while one of its meters is moving.

## 8. Failure and offline behaviour

| Case | What the user sees |
|---|---|
| A provider faults | Its texts show `--`, its meters are empty; other providers' elements on the same widget keep updating |
| No GPU counters, no audio device | The same, for those elements |
| No battery | No Battery widget |
| A volume unplugged | Disk Space rebuilds without it |
| The volume can't be changed | The provider faults with Windows' message in `provider.log` |

The reason a value is unavailable is logged, not drawn.

## 9. Implementation notes

- A desktop without a `layout.toml` starts the widgets one under another
  from the first widget's place, in columns of at most 640 DIPs, scaled by
  the primary monitor's DPI, and writes the file (DESIGN §4.5). A Disk Space
  that grows later can overlap the widget under it.
- Debug builds: `ZENITH_DEBUG_FAULT=<panic|error|hang>:<n>[:<kind>]` makes the
  named provider (default `time`) misbehave for its first n samples;
  `ZENITH_DEBUG_BATTERY=1` puts the Battery widget on a new desktop on a
  PC without one. More clocks come from Duplicate or `layout.toml`.
  `ZENITH_DEBUG_THRESHOLDS` and `ZENITH_DEBUG_CLOCK_SUFFIX` went with the
  hand-built clock.
- Golden images: every widget at 1.0, 1.5 and 2.0, with fixed values and with
  every value unavailable; the four with thresholds also past warn and past
  crit. Clock, Calendar and Network have no threshold, so no warn or crit
  picture.
- The self-test draws each definition from freshly sampled values and fails
  if a definition names a key no provider published.

## 10. Open questions

- An unavailable Calendar draws `--` in all 42 cells. Readable, not pretty.
- Thousands separators in figures are not built.
