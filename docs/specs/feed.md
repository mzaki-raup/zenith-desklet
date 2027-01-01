# The Feed Ticker widget

**Status:** built (FEAT-0107), not yet looked at in the running app.
**Milestone:** M4, exit criterion 7.

## 1. Purpose

Headlines from the RSS and Atom feeds the user added, on one line that
moves or as a list. A click on a headline opens its page in the browser,
after asking once for each site. A feed that is broken, huge or hostile
costs a line of status, never the widget.

## 2. User stories

- As a user, I add a feed's address to a Feed Ticker and see its
  headlines scroll past, or as a list.
- As a user, I click a headline and its page opens in my browser, after I
  said once that its site may be opened.
- As a user, I see why a feed shows nothing (no answer, not a feed,
  switched off) instead of an empty widget.
- As a user who shares a pack, my feed addresses stay out of it unless I
  say so.

## 3. Surfaces

The built-in widget `zenith-nova/feed-ticker` ("Feed Ticker", 560 × 84;
420 × 250 as a list). It is not on a new desktop: it asks a site, so it is
the user's to add.

| Setting | Kind | Default | |
|---|---|---|---|
| Icon, Icon Colour, Title, Title Text | as every widget | on, accent, on, "News" | |
| Show As | choice | Ticker | List · Ticker |
| Speed | number 1–60 | 10 | Ticker only; 1 is four DIPs a second |
| Feed Names | switch | on | where each headline is from |
| Feeds | choice 01–10 | 01 | how many address fields are shown |
| Feed *n* Address | `address` | Feed 1: `https://www.bernama.com/en/rssfeed.php` (ADR-061); the rest none | |
| Cards, the corner settings, Halo on Transparent | as every widget | | |

A field left empty is the address it started with, so Feed 1 is Bernama
until another address is written over it. After the heading the widget
says what is wrong, when something is.

### 3.1 The `address` setting type

`type = "address"` in a `[[setting]]`: one line, at most 300 characters,
beginning `https://`, with a site and no `name:password@` before it
(`zenith_core::widget::is_address`). `default` may be left out (none).
Settings shows a wider limit for it and says "That is not a feed's
address. It begins with https://" for anything else. A value that is no
address is never used: the default is.

### 3.2 The `ticker` element

`type = "ticker"`, bound to a table with `title`, `source` and `link`
columns (elements.md §4.29). `list = true` draws a headline a row, each
cut with "…" to fit, its feed's name at the right; otherwise every
headline is drawn once onto one strip, a small diamond between two, and
each frame puts the part of the strip that is in view on the widget,
fading at both ends. `speed` is 0–60 or `{ setting = "…" }`; `sources =
false` leaves the feeds' names out; `role`, `size`, `row_height`, `color`
and `source_color` are as a table's.

- **Redraw only on change.** A list, and a line that fits its room, are
  still. A longer line moves with the frame clock, and only while
  animations are on (the app's switch, the widget's, Windows' "Show
  animations"); with them off it stands at its start.
- **The strip is made once** for a table, a size and a theme, and is at
  most 12 000 pixels long; the headlines after that are left out.
- **A click** on a headline gives its `link`; a headline with none does
  nothing.

## 4. The source

`feed` (`crates/zenith-providers/src/feed.rs`), made by the host for each
instance from the address settings it shows: each once, at most 10.

- **Keys.** `feed.items` (a table: `title`, `source`, `link`; the feeds
  taken in turn, at most 30 headlines a feed and 60 in all) and
  `feed.status` (a sentence, empty when all is well). The provider's own
  keys are `feed.<id>.…`, where `<id>` is a hash of the address list; the
  host tells each instance its `<id>`. **No address is part of a key or a
  provider's name**, because those are logged.
- **Asked** through the shared fetcher (network.md): HTTPS only, 10 s,
  1 MiB, three redirects, service name `feed` ("News Feeds" in Data &
  Privacy, with its own switch). At the soonest every 15 minutes.
- **Once for an address.** Every feed asked is kept in memory by address
  for 14 minutes (a failure for 5), so the same address on two widgets,
  or in two lists, is asked once.
- **Only what changed.** A feed's `ETag` and `Last-Modified` are sent back
  as `If-None-Match` and `If-Modified-Since`; `304` keeps the headlines.
- **Read with `roxmltree`** (ADR-061): RSS 2.0 (`rss/channel/item`), RSS
  1.0 (`rdf:RDF/item`) and Atom (`feed/entry`, the `link` with no `rel`
  or `rel="alternate"`). A document type is refused whole, so no entity
  is expanded and nothing outside is read; a document of more than 50 000
  nodes is refused. ISO-8859-1 and Windows-1252 are read as Latin-1 when
  the XML declaration says so, anything else as UTF-8.
- **Titles** lose their markup and their runs of spaces and are cut at
  200 characters. **A link** is kept only if it is `http://` or
  `https://` with a site, at most 2 000 characters, one word: a
  `javascript:` line, a file or a program is dropped and its headline
  is shown without a link.
- **Never a fault.** A feed that does not answer, answers with an error or
  is not a feed is said by `feed.status` ("1 of 3 feeds did not come:
  …") while the others are shown, and what it last gave is kept. No
  address is in the sentence.

## 5. Opening a headline

The click reaches the host as a link. Only a Feed Ticker's links are
opened, and only `http://` and `https://` ones: checked in the provider,
again by the host, and again by `zenith_platform_win::shell::open_link`,
which refuses anything else whatever its caller checked.

The first click for a site asks "Open this page in your browser?" with
the whole link and "You won't be asked again for <site>." Yes is kept in
`approvals.toml` as `web:<site>`; No opens nothing and asks again the next
time. The question waits on a thread of its own (`open-link`).

## 6. Threads and idle cost

The provider is blocking: it runs on the worker pool, one feed at a time.
The strip is drawn on the UI thread when the headlines change, not each
frame; a frame copies pixels. Hidden, it is not asked and does not move.

## 7. Security and privacy

- A feed's address may hold a private token. It is kept in `layout.toml`
  only; it is in no key, no log line and no sentence the widget shows
  (`fetch.log` names the host, as for every request).
- **Packs.** Addresses are left out of an export unless *Include* is
  ticked, and an import always leaves them out and says so: a pack cannot
  make Zenith ask a site.
- **Skins.** `feed` is a sensitive provider: a skin other than Zenith Nova
  that uses it shows nothing until the user approves it (DESIGN §6.5).
- Nothing is run and nothing is fetched because of a feed's content: no
  images, no scripts, no enclosures.
- No test asks an outside service; every one uses a server on this PC.

## 8. Tests

- `feed.rs`: the three formats and Latin-1; broken, cut-off, huge and
  hostile documents (an entity bomb, an outside entity) refused; an
  address is `https` and a link a web page and nothing else; feeds in
  turn, asked once, asked again with what they had, `304` keeps them; a
  failing feed is said and the others shown, with no address in the
  sentence.
- `shell.rs`: only a web address is a link.
- `apps/zenith/src/feed.rs`: the addresses an instance asks; a site's
  approval name.
- `pack.rs`: an address goes into a pack only when asked.
- `element.rs`: a line that fits is still, a longer one moves and a click
  finds its headline; a list cuts its rows.
- Golden images: `widget-feed-ticker-normal`, `-unavailable`, `-list`.

## 9. Open

- Headline dates are not shown: Bernama's feed has none.
- A feed served as `http://` only cannot be added.
- Not looked at in the running app.
