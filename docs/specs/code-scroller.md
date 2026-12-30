# Spec — Code Scroller

**Status:** built · **Last updated:** 2026-12-27 · **Source:** docs/DESIGN.md §7.5 · **ADR:** ADR-041
**Owner crates:** `zenith-providers` (reading, languages), `zenith-render` (the `code` element), `apps/zenith` (the feed, opening a file), `zenith-settings` (its source) · **Milestone:** M3 (FEAT-0011)

## 1. Purpose

A window that plays through text that is already there, by itself, like
someone reviewing code on a hacker's screen. DESIGN §7.5 is the feature; this
is how it is built, and what differs from it.

The owner's answers (2026-12-27): everything in DESIGN §7.5; editor-like
colours, not the accent's; both motions. "Both" is read as a third motion
that is the default: each line is typed while the page glides up. A line is
typed only once the page shows all of it, so with short lines typing waits for
the page (BUG-0011).

## 2. Surfaces

- **Widget** `zenith-nova/code-scroller`, 400 × 300, least 160 × 80: a `code`
  element (elements.md §4.23) in the frame every widget has. New: the
  built-in sample, so it moves at once.
- **Mouse:** a click pauses and goes on, or starts again at the end of One
  Round. A double click opens the file. While it stands still the wheel
  moves through the lines. Ctrl + wheel changes the speed, shows it for a
  moment and saves it.
- **Menu:** Pause or Go On, Restart, Faster, Slower, Open File…
- **Desktop pane:** Source (Built-in Sample, File, Folder, Pasted Text) with
  what it needs, and its settings (§4).

## 3. Reading

One thread a widget, `code-<id>`, holds the open file. It keeps at most 400
lines ahead of the top of the screen and sleeps until the widget says it has
moved on; the UI thread never opens a file. The lines are a `Table` under
`code.<id>`, which its definition binds as `code.lines` (as `log.lines`,
log-scroller.md §6): `seq`, `number`, `text`, `spans`, `kind`.

- A file is never read whole. A line is cut at 1,000 characters; one longer
  than 64 KB is given in pieces, so a file with no line breaks is bounded
  too. The file is opened shared, and again at each pass.
- UTF-8, or UTF-16 with a BOM; bytes that are neither show as `U+FFFD`.
- A NUL or a known binary magic in the first 8 KB is not text: a hex dump, or
  with `Never` "Not a text file" (a folder passes over it).
- A folder: files matching the pattern (`*.rs;*.toml`), links not followed,
  at most 5,000, by name or shuffled, each after a line with its name.
- Pasted text: at most 48 KB, what a message from Settings holds (DESIGN had
  1 MB; a file does for more). Kept as `widgets/<hash>.txt`, named by what it
  holds, so a duplicate shares it. One no longer used is left there.
- **Start At:** the top, a random line, or where it stopped. The place (file,
  byte and line) is kept in the instance's settings while Start At is Where
  It Stopped, and written when it is paused or hidden, when the layout is
  saved for another reason, and at exit.
  A random place in a file over 64 MB has no line numbers: counting them
  would read the file.

## 4. Settings

`source` (a table), and: `motion` (`both`, `smooth`, `typewriter`), `mode`
(`continuous`, `once`), `speed` (30 to 1,800 lines a minute, 180 to begin with),
`typing` (10 to 400 characters a second), `type_from` (`character`, the default,
starts at a line's first character that shows, its indentation there already;
`column` types the indentation too), `cursor` (`block`, the default, `bar`,
`underline`, `outline`, `hidden`; CR-0010), `start`, `language`, `hex`,
`font_size`, `tab`, `fps` (10 to 60), and the switches `numbers`, `band`,
`wrap`, `fade`, `pauses`, `hover_pause`, `scanlines`, `glow`.

A skin may use any of them for its own `code` element.

## 5. Languages

By the file's extension or name; else by its first 50 lines: a `#!` line,
`<?xml` and the like, JSON's shape, or the marks a language is known by, when
one language has clearly the most. Unsure is plain text. The tokeniser goes a
line at a time and keeps only what a line leaves open (a comment, a string).
It is for the eye: it does not parse.

Colours are the theme's `code_*` tokens, fixed and not the accent (owner):
keyword, type, function, string, number, comment. A log's level words are the
Log Scroller's colours.

## 6. Moving

The `code` element keeps how far it has got, and each line as a picture made
once. A frame only copies pictures. It asks for a frame only while something
moves; for a pause or the end of a page it asks to be woken at that time.
Nothing runs when it is paused, at the end, hidden, or the pointer is on it.
With animations off, or Scrolling Code off in Appearance, it turns a page
every 6 seconds.

## 7. Security

- A source is the user's to choose, never a skin's. Choosing it approves it,
  with the same list as the Log Scroller's (`[log_sources]`): one from a pack
  is not opened until it is approved, since a path can name another machine.
- An export leaves out a file or folder, and the place, unless paths are
  included. A pasted text always goes with it, as `widgets/<16 hex>.txt`.
- **Open File** asks once for each file, kept under `[opened_files]` in
  `approvals.toml`. Only kinds that do nothing when opened (text, source,
  data) go to their own app, and none that Windows calls dangerous; every
  other file, scripts, programs and HTML included, opens in Notepad and never
  runs.
- Zenith's logs never hold the path or a line.

## 8. Not here

The pause behind a full-screen app and battery saver's lower rate are M5's.
