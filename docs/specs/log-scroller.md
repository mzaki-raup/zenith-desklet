# Spec — Log Scroller

**Status:** draft · **Last updated:** 2026-12-26 · **Source:** docs/DESIGN.md §7.3 · **ADR:** ADR-039, ADR-040
**Owner crates:** `zenith-providers` (parsing, filters, the timeline, tails), `zenith-platform-win` (Event Log, child processes), `apps/zenith` (the feed), `zenith-settings` (the dialog) · **Milestone:** M3 (FEAT-0052)

## 1. Purpose

A live view of logs: Windows' Event Log, Zenith's own, files, and what a
program prints here, in WSL or on another machine. One widget can merge
several into one timeline. It shows logs; it does not store, search or
forward them.

The owner's answers (2026-12-26): the core with the mouse (wheel, pause
under the pointer, jump to latest, click to copy); picking a source in
Settings approves it; text or patterns; sources edited in their own dialog;
and sources from WSL, SSH "etc", read as any command that prints lines.

## 2. User stories

- As a power user, I want System events and my server's log in one widget so
  that I see what happened around a fault.
- As a developer, I want to follow a file inside WSL or on a server I reach
  by SSH so that I don't keep a terminal open for it.
- As a skin author, I want to place the widget without being able to choose
  what it reads.

## 3. Surfaces

- **Widget** `zenith-nova/log-scroller`, 420 × 220, least 200 × 80: one
  `console` element in the frame every widget has. New: it follows Zenith's
  own log until the user edits its sources, so it is never blank.
- **Desktop pane:** a summary ("3 sources, 1 waiting"), **Edit Sources…**,
  and the plain settings: Lines Kept, Newest First, Show Time, Show Level,
  Show Source.
- **Edit Sources dialog** (a modal in the Settings window): tables for
  Sources, Filters and Highlights, each with Add, Edit and Remove. Every
  source shows its state: Following, Paused (its widget is hidden), Needs
  Approval, or what is wrong. Every change is sent as it is made; the host
  answers with the lists and the states (`ipc::Message::Logs`).

## 4. Sources

| Kind | Fields | How |
|---|---|---|
| `zenith` | `category` (optional) | The lines the log thread is given, in process |
| `eventlog` | `channel` | `EvtSubscribe`, on a thread that waits for Windows' signal |
| `file` | `path` | A size check through the open handle (§6) |
| `folder` | `path`, `pattern` (`*.log`) | The newest file that matches, as `file` |
| `wsl` | `distro` (optional), `path` | `wsl.exe [--distribution D] --exec tail -n N -F -- PATH` |
| `ssh` | `host`, `path` | `ssh.exe -T <options> -- HOST "tail -n N -F -- 'PATH'"` |
| `command` | `command` | The program itself; its output and errors are lines |

Every source also has `label` (at most 24 characters), `color` (`accent`,
`accent_alt`, `text_dim`, `warn`, `crit`), `min_level`, and `format`. At most
8 sources a widget.

- **SSH** uses Windows' `ssh.exe` with the user's own keys and
  `~/.ssh/config`. Options: `BatchMode=yes` (never asks, so it can't hang),
  `ConnectTimeout=10`, `ServerAliveInterval=15`, `ServerAliveCountMax=3`,
  `ClearAllForwardings=yes`. Zenith never asks for, sees or keeps a password
  and never accepts a host key: an unknown host fails, and the message says
  to connect once in a terminal. A host starting with `-`, or holding a
  space or a control character, is refused. The path is quoted for the
  remote shell; a leading `~/` still means the home folder.
- **Command** is split into a program and its arguments as Windows does and
  started **without a shell**. Pipes need an explicit `cmd /c` or `pwsh -c`.
- A child runs hidden, with no input, in a job that ends its whole tree with
  Zenith. One that ends is started again after 5 s, 30 s, 2 min, then every
  10 min; one minute of running starts that count over.

### 4.1 Lines

`format`: `auto`, `plain`, `json`, or a pattern with the named groups `time`,
`level`, `source`, `message`. `auto` knows JSON lines, an ISO time (`T` or a
space, optional fraction and offset) and a level word at the start, bracketed
or not. A level further on is read too, and stays in the text: a field
(`level=error`), or one of the spellings in elements.md §4.15 in capitals or
before a bracket, a bar or a colon; "all is fine" has no level. JSON lines
may give it as a word, as syslog's 0 to 7 or as pino's numbers. The levels
are trace, debug, info, warn, error and fatal, and `min_level` goes by that
order. A line with no time has the time it was read. One that starts with a
space or a tab and has no time is a continuation and takes the time and level
of the line above. Control characters and ANSI colours are removed; a line is
cut at 1,000 characters.

An Event Log line is `[id] provider: first line of the message`.

### 4.2 Timeline, filters, highlights

- Lines are ordered by time, and by arrival when times are equal.
- `filters`: `{ kind = "include" | "exclude", text, pattern }`. With any
  include, a line must match one; a line matching an exclude is dropped.
  Event ids and providers are in the line's text, so they need no field.
- `highlights`: `{ text, pattern, color }`; the first that matches colours
  the line. At most 16 of each. Text ignores ASCII case. A pattern is
  `regex-lite`, at most 256 characters, compiled once when it is saved; a bad
  one is refused in the dialog with its reason.

### 4.3 Mouse

The wheel moves three lines a notch through the kept lines. The view stands
still while the pointer is over the widget or it is scrolled back; new lines
are still kept, and "N new" shows at the edge. Clicking that jumps to the
newest. Leaving the widget at the newest line lets it run again. A click on a
line copies it whole. A click-through widget has none of this.

## 5. Data

`[instance.settings]` in `layout.toml`: `sources`, `filters`, `highlights`
(lists of tables), `lines` (50 to 1,000, default 500), `newest_first`,
`show_time`, `show_level`, `show_source`. No format version changes.

`approvals.toml` gains `[log_sources] allowed = [...]`, one text a source
made of its kind and what it reads. Saving the dialog adds them.

## 6. Threads and idle cost

- One `log-feed` thread takes lines from a bounded channel (4,096) and
  publishes each widget's rows as a `Table` under `log.<instance>` at most
  **10 times a second**. It sleeps until something is said. It takes at most
  500 lines a tenth of a second, all widgets together. When the channel
  is full a source waits, so no line is lost and a program that prints
  without end is slowed to what can be shown.
- One thread a source: a file's or folder's checks its size, an Event Log's
  waits for Windows' signal, a program's waits on its output, with a second
  for its errors.
- **The size check.** Windows reports a write only when the writer closes or
  flushes the file: measured 2026-12-26, five writes to a file held open gave
  no notification. A folder watch would therefore need the check beside it,
  and would add only a thread, so there is no watch: each followed file's size
  is asked twice a second through the handle already open, and a folder is
  looked through for a newer file every five seconds.
- Hidden widgets stop their sources, children included, and read the last
  lines again when shown.

## 7. Permissions and privacy

- Only the dialog chooses a source. A skin can't: the widget's `sources` is
  not a skin setting.
- A source not in `approvals.toml` is never opened, whoever wrote it into
  `layout.toml`; the dialog offers Approve.
- **Packs:** an export leaves out every source but `zenith` unless "include"
  is ticked. An import always drops `wsl`, `ssh` and `command`; the others
  arrive waiting for approval.
- Files are opened to read and fully shared.
- SSH is the one connection Zenith causes that is not HTTPS, and only for a
  source the user added.
- Zenith's logs name a source by kind and label, never its path, host,
  command or lines.

## 8. Failure and offline behaviour

A source's fault is one line in the widget, in `warn`, with its label ("web:
can't be reached, trying again in 30 s"), its state in the dialog, and one
`provider` log line. Others keep going. The Security channel says it needs
Zenith to run as administrator. A missing file is waited for.

## 9. Implementation notes

- New package: `regex-lite` (ADR-039). JSON lines are read by a small reader
  of one flat object.
- `console` gains a highlight colour column, a tag bar, newest first, and a
  scroll offset (elements.md §4.15).
- Left for a later item: notifications, the ticker, opening Event Viewer,
  line wrap.

## 10. Open questions

1. A remote `tail` may live on until its next line after `ssh` is stopped;
   that is how SSH without a terminal behaves.
