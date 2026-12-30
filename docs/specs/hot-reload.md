# Hot reload of skins and `config.toml`

> **Status:** built (FEAT-0046, M3) · **Design:** [DESIGN §6](../DESIGN.md#6-skins-plugins-and-packs), [§8.2](../DESIGN.md#82-the-data-folder) · **Format:** [skin-format.md](skin-format.md) · **Exit criterion:** ROADMAP M3, 2

## 1. Purpose

A skin's author, or anyone editing `config.toml` by hand, saves the file and
sees the desktop follow within a second, without restarting Zenith. A
mistake in the edit never takes a widget off the desktop: the last version
that worked stays drawn, and Zenith says what is wrong.

## 2. User stories

- I change a size or a colour token in my skin's widget file, save, and the
  widget on my desktop is redrawn with it.
- I save a file with a typo. My widget stays as it was, with a mark on it,
  and a notification names the file and the line. I fix the typo, save, and
  the mark goes.
- I change the accent colour in `config.toml` in a text editor and the
  widgets take it.
- I change something in Settings. Nothing reloads: that file was written by
  Zenith itself.

## 3. Surfaces

- **The desktop:** a reloaded widget is redrawn; a broken one keeps its last
  good drawing with a `!` in the warning colour at its top right corner.
- **A notification** from the tray icon, once per broken file per save:
  `skins/<skin>/widgets/<file>:<line>: <what is wrong>`, or
  `config.toml:<line>: ...`.
- **The logs:** `skin` for a skin's files, `config` for `config.toml`: one
  info line per reload saying what changed, an error line for a broken file.
- **Settings**, if it is open: the widget list and the gallery are sent
  again after a skin reload, and every page's values after a config reload.

## 4. Behaviour

### 4.1 What is watched

| Watched | How | Reloaded |
|---|---|---|
| `ZenithDeskletData/skins/`, with everything under it | one change notification on the folder tree | every skin folder but the built-in one |
| `ZenithDeskletData/consoles/` | a change notification on the folder, which is made if it is not there | the list of collections; a widget reads its own at its next round ([console-runner.md](console-runner.md) §4.2) |
| `ZenithDeskletData/config.toml` | a change notification on the data folder itself, not its subfolders, with every other file name ignored | the whole file |

A skin's folder that comes, goes or changes its name counts by itself: an
import moves a finished folder into `skins/`, and Windows then names only the
folder. A folder that Windows reports as written in does not; what changed in
it is named too (BUG-0015).

`layout.toml` is **not** hot-reloaded: Zenith writes it constantly (every
drag), and DESIGN §8.2's rule for a hand edit made while Zenith runs stays as
it is. That line of DESIGN is changed to say so.

A change under `skins/zenith-nova/` reloads nothing, since the built-in
widgets are drawn from the copy inside the exe; the folder is put back as at
start (skin-format.md §5), so the reference copy never stays edited.

### 4.2 From a save to the desktop

1. Windows reports a change. No timer polls.
2. The watcher thread waits until 200 ms have passed with no further report
   (an editor writes a file in several steps), then reads: every skin folder
   again, or `config.toml`. One burst of saves is one reload.
3. What was read goes to the UI thread, which compares it with what it has
   and changes only what differs.

The whole of it is under a second for a skin of ordinary size; the 200 ms
wait is the only delay Zenith adds.

### 4.3 A skin reload

For each widget on the desktop whose type is not built-in, the definition is
made again from the new files with the instance's settings:

- **The same as before:** nothing happens. No redraw, no log line.
- **Different:** the widget is redrawn from it, asks the scheduler for the
  providers it now names and gives up the ones it no longer does, and keeps
  its place. If the file's size changed, the widget takes the file's size,
  as it does when a switch changes its shape. One `skin` info line names
  the widget.
- **Its file no longer loads** (an error, the file or its skin deleted): the
  last good definition stays drawn with the `!` mark, the error is logged
  and notified. The last good version is kept in memory only: after a
  restart a still-broken file is a Missing Widget panel (skin-format.md §8).
- **A type that was missing now loads:** its Missing Widget panel becomes
  the widget.

A new widget file joins the gallery; a deleted one leaves it.

### 4.4 A config reload

The file is read and validated as at start. If it is wrong, nothing changes
and the message is logged and notified; the running settings stay. If it is
right, each section that differs from the running one is applied the way the
same change from Settings is — `[appearance]` with the menu theme and the
backdrop picture, `[fonts]`, `[logging]`, `[startup]`, `[recovery]` —
except that nothing is written back. A setting that is the same is not
touched. Two exceptions: Start with Windows goes the tray item's way, which
writes the `Run` value and then the same value to the file again; and
`[snap]` is read at the next start, since each widget takes it when it is
made.

### 4.5 Zenith's own saves

Zenith's save thread writes `config.toml` whenever a Settings page changes
something. Such a write must not come back as a reload. After each write
the save thread reads the file and keeps a hash of its bytes; the watcher
reads the changed file and drops it when its bytes hash to that. No clock or grace period is
involved, so a hand edit made a moment after a Settings change is still
read.

Zenith writes nothing under `skins/` except putting the built-in skin back,
which reloads nothing (§4.1).

## 5. Data

Nothing new is stored. No file's format changes.

## 6. Threads and idle cost

- One new thread, `watch`, blocked in the Windows wait for both folders'
  notifications; it uses no CPU until a file changes. It is the worker that
  reads and parses, so the UI thread never touches the disk for a reload.
- Its channel to the UI thread is bounded at one reload of each kind; a
  newer reload replaces one not yet taken (only the latest matters).
- The UI thread is woken by one posted message per reload.
- At exit the watcher is told to stop and its handles are closed; a reload
  in flight is dropped.
- If the notification cannot be set up, hot reload is off for the run, said
  once in the `config` log at warn level; there is no fallback to polling.

## 7. Permissions and privacy

A reloaded skin is as untrusted as at start: the same loader, the same
limits, the same held-back providers. The watcher reads only under the data
folder. Messages name paths relative to it.

## 8. Failure

| What happens | What Zenith does |
|---|---|
| A broken skin file | Last good drawn with the mark; error logged and notified |
| A broken `config.toml` | Running settings kept; error logged and notified |
| A file saved while half written (the editor is slow) | The read fails or is wrong: as a broken file, then right again at the editor's last write |
| More changes than the notification buffer holds | Treated as "something changed": everything is read again |
| The `skins` folder itself deleted | Every other skin's widgets keep their last good with the mark |

## 9. Implementation notes

- `zenith-platform-win`: a `watch` module — a folder (with or without its
  subfolders) opened for change notification, a wait with a timeout that
  can be cancelled from another thread. All the Windows calls are there.
- `apps/zenith/src/skins.rs`: the other skins' registry becomes replaceable
  (it is read-once today); a reload keeps the previous definition of a type
  that no longer loads and remembers why.
- `apps/zenith/src/host.rs`: the subscribe step of adding a widget becomes
  a function used again on a reload; a reload event on the UI thread.
- The mark is part of the definition (a small text over the root), so the
  settings preview shows it too and the renderer needs nothing new.

## 10. Open questions

1. Should a broken edit of the built-in skin's reference folder be said to
   the user, or silently put back? Built: put back, one `skin` info line.
2. Is a tray notification per broken save too loud for someone editing a
   skin all afternoon? Built: one per file until that file loads again.

## What is implemented (2026-12-25)

- **Done, skins:** `zenith_platform_win::watch` (a folder tree's change
  notification, a wait with a timeout, a stopper); the `watch` thread in
  `apps/zenith/src/reload.rs` with the 200 ms quiet wait; the reloadable
  registry in `apps/zenith/src/skins.rs` that keeps a type's last good
  definition and marks it; the host's handler, which redraws and
  resubscribes only the widgets whose definition is another; the built-in
  skin's folder put back when it is edited. The UI thread is woken through
  the message the settings pipe already uses.
- **Done, `config.toml`:** the watcher also watches the data folder itself,
  where only `config.toml` counts and `layout.toml` wakes nothing further;
  `reload::OwnSaves` holds the hash the save thread records after each of
  its writes; the host's `config_reloaded` turns each setting that differs
  into the change Settings would send and applies it without saving.
- **Not built:** `[snap]` from a hand edit (next start, §4.4). The UI thread
  makes a reloaded skin's definitions with no text from the bus, so a widget
  made from a text value (an `each`) is made for its `default` words until
  its provider next publishes.
