# Spec — Location, and the Data & Privacy Page

**Status:** built (FEAT-0102) · **Last updated:** 2026-12-31 · **Source:** docs/DESIGN.md §6.5, §7.4, §8.3, §9 · **ADR:** ADR-057
**Owner crates:** `zenith-core` (`config`, `ipc`), `zenith-providers` (`location`, `net`), `zenith-platform-win` (`location`), `zenith-settings` (`privacy`), `apps/zenith` · **Milestone:** M4

## 1. Purpose

Weather, Prayer Times, the World Map and the Wireframe's dot all need to
know where the user is. There is one place for all of them, set once, and
by default it is the one the user typed: a fresh copy asks nobody where it
is. The Data & Privacy page is where the user sees and switches everything
that leaves the PC.

## 2. User stories

- As a user, I type my town into a search box, pick it from the answers,
  and every widget that needs a place has it.
- As a user who moves about with a laptop, I turn on Windows Location or
  location by IP address, knowing it is off until I do.
- As a user, I see on one page what Zenith asks of the internet, of whom,
  and when it last did, and I can switch each service off, or all of them.

## 3. Surfaces

Settings → **Data & Privacy**, three cards, and a fourth, **Weather**, with
the units of every Weather widget ([weather.md](weather.md) §3):

- **Network.** *Allow Network* (on at first): off, nothing is sent, by
  anything. *Look Up My Public IP Address* (off at first): the switch the
  Local and Public IP widget (FEAT-0106) needs before it asks.
- **Location.** *Source*: Manual (at first), Windows Location, By IP
  Address. Under it, what the place is now ("Kuala Lumpur · 3.139° N,
  101.687° E"), "Not set", "Asking…", or why it is not known.
  - Manual: a **Name** box and a **Coordinates** box (anything
    `zenith_core::place::parse` reads) with **Set Place** and **Clear
    Place**, and **Find a Place**: a search box,
    a Search button and the answers in a table, each with a Use button.
  - Windows Location and By IP Address: a **Find Now** button, and a hint
    saying who is asked. Windows' own consent is given in Windows'
    Settings; Zenith never opens or changes it.
- **Services.** A table of every service this version can ask: its name,
  the host, when it was last asked and what came of it, and its switch.
  Empty state: none (the table always has rows).

## 4. The place

### 4.1 `[privacy]` in `config.toml`

```toml
[privacy]
allow_network   = true
public_ip       = false
location        = "manual"     # manual | windows | ip
manual_location = { name = "Kuala Lumpur", lat = 3.139, lon = 101.687 }
off             = ["places"]   # services switched off, by name
```

`manual_location` is absent until the user sets one: the place is then
"not set", and a widget that needs one says so. A latitude outside ±90 or
a longitude outside ±180 is refused with a warning, and the place is not
set. A name is at most 80 characters. `off` names services of §4.4; a name
nobody knows is kept and warned about.

### 4.2 Where it comes from

| Source | Who is asked | When |
|---|---|---|
| `manual` | nobody | — |
| `windows` | Windows' Location API (`Windows.Devices.Geolocation`), through `zenith-platform-win` | at start, when the source is chosen, on Find Now |
| `ip` | GeoJS, `https://get.geojs.io/v1/ip/geo.json` (ADR-057), through the fetcher | the same |

A place that was found is kept in memory only: it is never written to
`config.toml`, a log or the session. It is not asked again on a timer; a
user who has moved presses Find Now or starts Zenith again. (A later item
may re-ask after the PC wakes.)

Windows gives coordinates and no name; the name is then empty and the page
shows the coordinates alone (the nearest town is FEAT-0093's). GeoJS gives
a city, which becomes the name. While a source other than Manual has not
answered, or failed, the place is **not known**: the manual place is not
used in its stead, so a widget never shows one town while claiming to
follow another.

### 4.3 The search

Open-Meteo's geocoding, `https://geocoding-api.open-meteo.com/v1/search`
with `name`, `count=10`, `language=en`, `format=json`, asked only when the
user presses Search (or Enter) with two characters or more. Each answer is
shown as its name, its region and country, and its coordinates. Picking
one sets Name and Coordinates. Location data is GeoNames', and the page
says so under the table.

### 4.4 Services

Each thing that asks the internet has a name, which is the `who` of its
requests and its line in `fetch.log`:

| Name | Title | Host |
|---|---|---|
| `places` | Place Search | `geocoding-api.open-meteo.com` |
| `feed` | News Feeds | the addresses on each Feed Ticker (ADR-061; [feed.md](feed.md) §4) |
| `update` | Update Check | the site this copy of Zenith came from (ADR-062; [updater.md](updater.md) §2) |
| `air` | Air Quality | `air-quality-api.open-meteo.com` (ADR-059; [weather.md](weather.md) §4) |
| `location` | Location by IP Address | `get.geojs.io` |
| `public_ip` | Public IP Address | `get.geojs.io` (ADR-060; [ip.md](ip.md) §4.2) |
| `prayer` | Prayer Times (JAKIM) | `www.e-solat.gov.my` (ADR-016; [prayer-times.md](prayer-times.md) §4) |
| `weather` | Weather | `api.open-meteo.com` |

Each later widget adds its row. A service named in `off` is refused by the
fetcher before anything is sent ("the service is switched off in Data &
Privacy"). A skin's script is not a service: it asks only the hosts the
user approved for that skin, and its requests are in `fetch.log`.

## 5. Data

Settings and the host exchange three messages: `SetPrivacy` (one change),
`AskPrivacy` (when the page opens, and its Refresh), and `Privacy` (the
settings, the place as it is now, the search's answers and each service's
last request), which the host also sends after a change, a search and an
answer about the place. `FindPlace { query }` starts a search and `Locate`
asks the source again.

## 6. Threads and idle cost

One thread a question, named `location` (Windows or GeoJS) or
`place-search`, which ends with its answer; never two of the same name at
once that counts: a newer ask cancels the fetch under way, and the answer
to an older one is dropped (Windows cannot be cancelled; it gives up after
10 seconds). The answer wakes the UI thread once. Nothing here runs on a timer, so the idle cost is none.

## 7. Permissions and privacy

- Nothing is asked of Windows or GeoJS until the user chose that source.
  The default asks nobody; a test proves it with a fetcher that counts.
- The place never reaches a log: no line of Zenith's own carries a
  latitude, a longitude or the name, whatever `redact` is. A change is
  logged as "the place was changed". `fetch.log` names the host alone, so
  the search's words are not in it either.
- A Settings pack carries `config.toml` without `manual_location` unless
  **Include Outside Paths** is ticked, as for a Wireframe's coordinates
  ([packs.md](packs.md)).
- A skin reads the place only through the sensitive provider `location`,
  after approval (DESIGN §6.5); that provider is built with the first
  widget that binds it.
- GeoJS sees the PC's public address, as any site does, and says it keeps
  no access logs. Open-Meteo sees the words searched for.

## 8. Failure and offline behaviour

- Every field of an answer is checked. A search answer without a name or
  with coordinates off the earth is left out; one that is not JSON, or has
  no usable result, is "nothing was found" or "the answer could not be
  read". A GeoJS answer without usable coordinates is "the service did not
  say where this is".
- Windows: location switched off, or refused for desktop apps, is said in
  those words with where to turn it on; no fix within 10 seconds is "Windows
  could not find where this PC is".
- Network off, the service off, no connection: the fetcher's own sentence,
  shown under Source or under the search box.

## 9. Implementation notes

- `zenith_providers::location`: `search`, `by_ip` and their parsers, pure
  but for the fetcher; `serde_json` reads the answers (ADR-057).
- `zenith_platform_win::location::ask`: `Geolocator::RequestAccessAsync`,
  then `GetGeopositionAsyncWithAgeAndTimeout` (an hour old at most, 10 s).
- `Net` keeps the last request of each `who` (host, when, outcome), at most
  32 names, for the Services table.

## 10. Open questions

- Should a found place be asked again after the PC wakes or the network
  changes? Not built; the user presses Find Now.
