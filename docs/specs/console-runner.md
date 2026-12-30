# Spec — Console Runner

**Status:** implemented · **Last updated:** 2026-12-30 · **Source:** docs/DESIGN.md §7.6 · **ADR:** ADR-054
**Owner crates:** `zenith-providers` (the collection format, a round), `zenith-render` (the `terminal` element), `apps/zenith` (the feed), `zenith-settings` (its pane) · **Milestone:** M3 (FEAT-0077, FEAT-0097)

## 1. Purpose

A make-believe Linux console: someone types commands, and servers that do not
exist answer. It is a show, played from a text file called a **collection**.

It is not a terminal. **Nothing in a collection is ever run, sent or looked
up**, and there is no setting that changes that.

The owner's answers (2026-12-29): all nine collections offered, the two
Malaysian ones included; every effect offered, the screen's each with a
switch; editor-like colours to begin with, the other three to choose; a click
pauses and goes on, as in the Code Scroller. And of the list (2026-12-30): the
user picks and orders it; one round is the whole list once; at random, each
plays once a round.

## 2. User stories

- As a desktop customiser I want a console that hacks away by itself, so that
  my desktop looks like a film's.
- As the same, I want it slower, quieter or in green, without editing a file.
- As the same, I want it to play several collections, in my order or mixed,
  once, a few times or for ever.
- As a power user I want to write my own commands and answers from a template,
  and be told which line is wrong.

## 3. Surfaces

- **Widget** `zenith-nova/console-runner`, 440 × 280, least 200 × 100: a
  `terminal` element (§6) in the frame every widget has. New: Network Scan,
  so it moves at once. At most 5, as every type.
- **Mouse:** a click pauses and goes on, or starts again at the end of the
  last round. While it stands still the wheel looks back through what was
  shown (the last 500 lines). Ctrl + wheel changes the typing speed, shows it
  for a moment and saves it.
- **Menu:** Pause or Go On, Restart, Faster, Slower, Next Command, Collection
  (a submenu). With a list, Collection has what is in the list and marks the
  one playing; choosing another goes to it, and the list goes on from there.
- **Desktop pane, Plays:** **Plays**, One Collection or A List. For a list see
  §5.1. For one, **Collection**, a list in two groups, Built-in and
  My Collections; under it what the chosen one is about, or what is wrong with
  a file of the user's, with its line; **New from Template**, **Edit…** (one of
  the user's, in Notepad), **Open Folder**. Then the settings (§7).

## 4. Collections

### 4.1 Built-in

About 170 commands in all, each collection 18 to 22 and telling a small
story, embedded in the exe:

| Id | Name | What happens |
|---|---|---|
| `network-scan` | Network Scan | Hosts are found, ports listed, one stands out |
| `mainframe` | Mainframe Break-in | A login is guessed, refused, then ACCESS GRANTED |
| `satellite` | Satellite Link | A dish is turned, a signal locked, telemetry read |
| `vault` | Vault Decryption | Key pieces are found one by one, a counter runs down |
| `trace` | Beating a Trace | A trace comes nearer hop by hop and is lost in time |
| `exploit` | Building an Exploit | Code is written, compiled, fails, is mended |
| `admin` | Server Admin's Day | Calm: disks, logs, updates, a restart, coffee |
| `kl-traffic` | KL Traffic Control | Junctions, cameras and rain in a made-up control room |
| `cyberjaya` | Cyberjaya Data Centre | Racks, cooling and a failing disk in a made-up data centre |

- **Made up, always:** addresses from the ranges kept for examples
  (192.0.2.0/24, 198.51.100.0/24, 203.0.113.0/24, 2001:db8::/32), names under
  `.example`, `.test` and `.invalid`. No real company, agency, person or
  product is named as a target; the Malaysian two use place names only.
- **No recipe:** tools that break in are invented. Everyday commands (`ls`,
  `ssh`, `grep`) look real. No code shown works as an attack.
- A test holds the built-in ones to the addresses and names above.

### 4.2 The user's own

One TOML file each in `ZenithDeskletData/consoles/`. **New from Template**
writes a commented file there that shows every kind of step, under the first
free name (`my-collection.toml`, `my-collection-2.toml`), has the widget play it
and opens it in Notepad; the guide is `docs/guides/console-collections.md`. A changed file is
read again when the next round starts. The folder is watched
([hot-reload.md](hot-reload.md)), so the list and what is wrong follow it, and
one that could not be played is tried again.

```toml
format      = 1
name        = "My Collection"
description = "What the list says about it"
user        = "neo"
host        = "relay.example"
prompt      = "{user}@{host}:~$ "

[[step]]
run    = "scan --fast {ip}"
answer = [
    "Looking at {ip}...",
    { progress = "Ports", seconds = 3 },
    { text = "22/tcp open", color = "good" },
]

[[step]]
joined = true              # stays after the step before it when shuffled
run    = "connect {ip} --key {hex:8}"
wait   = 1.5               # seconds before the answer, in place of the setting
answer = [{ banner = "ACCESS GRANTED", color = "good" }]
```

`answer` may also be one text of several lines (`"""`), each shown plain.
What an answer's line can be:

| Kind | What it is |
|---|---|
| a text, or `{ text, color }` | One line. `color`: `plain`, `good`, `warn`, `bad`, `dim`, `accent` |
| `{ progress, seconds }` | A bar that fills, with its per cent |
| `{ spinner, seconds, done }` | A turning sign, then the word in `done` |
| `{ counter, from, to, seconds }` | A number that runs up or down |
| `{ hex, lines }` | A hex dump of made-up bytes |
| `{ table }` | Rows of cells, lined up |
| `{ rain, seconds }` | A few lines of falling signs |
| `{ banner, color }` | Words in a box, large |
| `{ code, language }` | Lines in the Code Scroller's colours |
| `{ wait }` | Seconds in which nothing happens |

**Placeholders**, in `run`, `answer` and `prompt`: `{user}`, `{host}`,
`{ip}`, `{name}`, `{port}`, `{time}`, `{date}`, `{number:4}`, `{hex:8}`. One
is the same all through a round and another in the next; `{ip:2}` is a
second address, `{hex:8:2}` a second key. `{{` is a brace. An unknown one is a mistake in the file, but not in
`code`, which has braces of its own: there they stay as written.
`{time}` and `{date}` are the clock's when the round starts; nothing else about the computer or its
user can be asked for.

**Limits:** 256 KB a file, 200 steps, 200 lines an answer, 5,000 lines in
a round with what dumps and tables become, 500 characters a
line, 60 seconds for anything that takes time, 100 files. Over one, the file
is refused with the line and the limit. An unknown field is a warning.

## 5. A round

A collection played through once. The feed reads the file, fills in the
placeholders, shuffles if asked and hands the whole round over as a `Table`
under `terminal.<id>`, bound as `terminal.lines`. Between rounds:

- **Mode:** Continuous, One Round, or Number of Rounds (2 to 99).

The new round goes on under the last one. After the last, the prompt stands
there with its cursor, which no longer blinks.

### 5.1 A list

With **Plays** at A List a round is the whole list once, each collection in it
played through.

- **From:** Built-in, My Collections, or Both.
- **Play Order:** In Sequence, as the list stands, or Random: each one once a
  round, mixed again for the next, which never begins with the one that ended
  the last.
- **The list** has every collection of the chosen kind, with a switch and Move
  Up and Move Down on each. All are on to begin with, the built-in ones first;
  a new file of the user's joins at the end, on.
- One that can't be read, or has a mistake, is left out of the round with a
  line in the log; its mistake stands in the list. If none is left the widget
  says so, and tries again when a file or the list changes.
- A change to the list plays it from its beginning.

## 6. The `terminal` element

- A command is typed at an uneven pace, as a person does, quicker inside a
  word. **Typing Slips:** now and then a wrong letter, seen and taken back.
  **Tab Completion:** a long path sometimes appears at once.
- After the command it waits, then the answer comes line by line. A
  progress bar, spinner, counter or rain is drawn over in its own place.
- Commands are coloured by a tokeniser of its own, a line at a time:
  prompt, command, option, string, path, address, number, operator.
- **Colours:** *Editor* takes the theme's `code_*` tokens; *Green Screen* and
  *Amber Screen* two new tokens, `console_green` and `console_amber`, in
  three strengths; *My Accent* the accent and the secondary colour. In all of
  them `warn` and `bad` are the theme's `warn` and `crit`.
- **Screen effects**, each a switch: Scanlines, Glow, Flicker, Glitch. Glow is
  a blur made once a line, never a frame. Flicker is faint and slower than
  three times a second, and a glitch moves a few lines sideways for a moment
  and never flashes: quick bright flashes can cause a seizure. Both are off to
  begin with.
- With animations off, or Scrolling Code off in Appearance, a command and its
  whole answer appear at once, one every 6 seconds, with no screen effect that
  moves.

## 7. Settings

| Setting | Values | Starts as |
|---|---|---|
| `mode`, `rounds` | Continuous, One Round, Number of Rounds; 2 to 99 | Continuous; 3 |
| `order` | As Written, Shuffled | As Written |
| `typing` | 2 to 80 characters a second | 16 |
| `answer_delay` | 0 to 5,000 ms | 400 |
| `answer_speed` | 2 to 200 lines a second | 25 |
| `pause` | 0 to 30,000 ms between commands | 1,200 |
| `colors` | Editor, Green Screen, Amber Screen, My Accent | Editor |
| `cursor`, `blink` | Block, Bar, Underline, Outline, Hidden; a switch | Block, on |
| `slips`, `tab_complete` | switches | on |
| `scanlines`, `glow` | switches | on, off |
| `flicker`, `glitch` | switches | off |
| `font_size` | 8 to 24 | 11 |
| `hover_pause` | switch | off |

And the heading, brackets, padding and halo every widget has.

And in the Plays card, kept as §8 says:

| Setting | Values | Starts as |
|---|---|---|
| `plays` | `one`, `list` | `one` |
| `from` | `built-in`, `mine`, `both` | `both` |
| `random` | a switch | off |
| `playlist` | the list's order, and what is off | nothing: all, on |

## 8. Data

`[instance.settings] collection = "network-scan"`, or `"user:<file name>"`.
`playlist = ["vault", "-trace", "user:show.toml"]` is the order of a list, a
`-` before one that is off; one it doesn't name comes after them, on. It is
kept whole whatever `from` says, so changing that loses nothing.
A file name only: a separator, `..`, a drive or a device name is refused, and
the file must be a regular one directly in `consoles/`; links are not followed.
`config.toml` and `layout.toml` keep their format version. A collection has
its own, `format = 1`.

## 9. Threads and idle cost

- One thread, `consoles`, reads the collections and makes the rounds of every
  Console Runner, and sleeps in between. It starts with the first of them.
- The element never runs a frame clock: it asks to be woken for the next
  letter or line, or at the end of a wait, and 12 times a second while a bar,
  spinner, counter or rain moves. A blinking cursor wakes it twice
  a second and paints only the cursor; with Blink off a wait costs nothing.
- Nothing runs while it is paused, at the end or hidden.
- At most 500 lines are kept. Budget: that of the Code Scroller.

## 10. Permissions and privacy

- A collection is text. It holds no script, no address that is opened and no
  file that is read, so it needs no approval, from a pack either.
- **Packs:** an export takes the user's collections its widgets show, for a list
  every one that is on in it. The
  import lists them as files, checks their names and sizes and writes them only
  to `consoles/`; one whose name is taken by another text gets a number behind
  it, in the layout too. What is in it is checked when it is read, as any.
- Logs name a collection by its id, and one of the user's as "a collection of
  the user's", never its words.

## 11. Failure

| What | What is seen |
|---|---|
| The file is gone or cannot be read | "Collection not found" in the widget and the pane |
| Nothing in a list can be played | "Nothing in the list can be played: look in Settings, Desktop" in the widget |
| A mistake in it | "Line 12: ..." in the pane; the widget says to look in Settings |
| It breaks while it plays | The round goes on to its end, then the message |

Each is one line in the `render` log. No other collection is put in its place.

## 12. Not here

Split panes, sound, typing into it, playing what a real program prints (the
Log Scroller does that), and the pause behind a full-screen app (M5).

## 13. Open questions

1. The starting values in §7 are proposals, for the owner to feel in the app.
