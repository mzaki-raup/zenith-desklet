# Spec — Dock

**Status:** draft · **Last updated:** 2026-12-27 · **Source:** docs/DESIGN.md §7.2
**Owner crates:** `zenith-render`, `zenith-platform-win`, `zenith-settings`, `apps/zenith` · **Milestone:** M3

## 1. Purpose

A bar of icons on a screen edge that opens apps, folders, files and a few
built-in actions. It lives beside the Windows taskbar and FlexTaskbar; it
never hides or replaces either (owner's decision, DESIGN §7.2).

## 2. User stories

- As a desktop customiser, I want my apps on a bar that looks like the rest of
  my desktop, so that I launch them from there.
- As someone moving from macOS, I want icons to grow under the pointer and a
  mark under the running ones.
- As a skin author, I want to set the dock's look without ever choosing what is
  on somebody's dock.

## 3. Surfaces

- **The dock**: a widget type, `dock`, in Zenith Nova. One new element, `dock`,
  draws the bar, its icons, marks and label. It is a widget like the others:
  accent, background, outline, opacity, entrance, name, five at most.
- **Its pane on the Desktop page**: the settings of §5 and an **Items…** button.
- **The Items dialog**: a `form::table` of the items with Add Installed App, Add
  Command (both §4.7), Add App File, Add File, Add Folder, Add Link, Add Action
  and Add Separator, and per row Move Up,
  Move Down, Edit (its name; a link's address; an app's arguments and the
  folder it starts in) and Remove. Change Icon comes with part four.
- **Its menu**: over an item, that item's commands first, then the widget's own.

## 4. Behaviour

### 4.1 Items

| `kind` | `target` | Opens |
|---|---|---|
| `app` | an `.exe` or `.lnk` path, or `shell:AppsFolder\<AppUserModelID>` | The app, with `args` and `folder` if given |
| `command` | a `shell:` name, or an address with another program's scheme (`ms-settings:display`) | What Windows opens for it |
| `folder` | a folder | A grid of what is in it; fan and File Explorer are the other choices |
| `file` | a file | Its default app |
| `url` | an `https://` or `http://` address, nothing else | The default browser |
| `action` | `show-desktop`, `lock`, `sleep`, `recycle-bin`, `settings` | That action |
| `separator` | none | Nothing |

An item also has a `label`, and an `icon` once one is chosen for it. At most 60
items. An item that can't be read is left out with a warning and stays in the
file. Launching goes through `ShellExecuteExW` with the verb `open`, or `runas`
only from **Open as Administrator**, where Windows itself asks.

"Run a script from the skin" (DESIGN §7.2) is left out: a script has no way to
act on anything (scripts-and-permissions.md), so it would do nothing.

### 4.2 The first items

A new dock copies the apps pinned to the taskbar, once: the shortcuts in the
user's `User Pinned\TaskBar` folder, which is only read. Each is resolved to
its program, so unpinning it later changes nothing here. They come in name
order, because Windows keeps the pinned order in an undocumented form, and a
Store app that has no shortcut there is missed. Then a separator and the
Recycle Bin.

### 4.3 Place

A dock has an **edge** (bottom, top, left, right), a monitor and an offset
along the edge (percent, 50 is the middle), in place of a free position. It is
inside the monitor's work area, so it is never under a taskbar, and is placed
again when the work area, the monitors, the scale or its items change. Dragging
it takes it to the nearest edge of the monitor it is dropped on.

Its window is larger than the bar: room for icons to grow and for the label.
What is clear there is not the dock's, and clicks in it reach what is behind.

It is above other windows by default (`topmost`), and hides while an app is
full screen on its monitor. Explorer says when one is, to whoever registered as
an app bar: while a dock is `topmost` Zenith's control window is registered and
never asks for a position, so no space is reserved.

### 4.4 Pointer

- Click: the item, or the app's window if it is running (§4.6).
- Middle click or Ctrl+click: opens it again, running or not.
- Hover: the item's label over it. Icons grow only with Magnification on, the
  one place where a control grows (rules/ui.md).
- Hold an icon for the hold time (half a second unless set), then drag it along
  the bar (owner, 2026-12-27): the others make room at once, so the gap is
  where it will go. Letting go writes the new order to the instance and the
  Items dialog shows it. Esc, a right click, losing the mouse or letting go
  further from the bar than an icon's size puts it back. A press that moves
  before the hold is up drags the dock itself, unless it is locked; a hold works
  on a locked dock too.
- From part three: drag out to remove (with Undo), files in to add.

**Under the pointer** (owner, 2026-12-27) an icon does one of: Magnify, Grow,
Lift, Jump, Bounce, Wiggle, Pulse, Spin, Flip, Glow or nothing; the moving ones
once, or for as long as the pointer stays. A plate behind it and dimming the
others go with any of them. **A click** bounces, presses, flashes or does
nothing. Icons are in full colour, grey, in colour under the pointer only,
tinted with the accent, or drawn again in one of twelve looks (§4.9). With animations off (rules/ui.md) nothing moves; the
plate, the dimming and the label stay.

### 4.5 Magnification

`size = icon × (1 + (max − 1) × cos²(π/2 × d / spread))` for a pointer `d` icon
widths away, and `icon` from `spread` on. Neighbours are pushed so that the
point under the pointer stays under it, and the bar grows with them. It eases in
and out on arrival and leaving; the frame clock stops once nothing moves.

### 4.6 Running apps

An `app` item is running while it has a window the taskbar would show: visible,
on this virtual desktop, neither a tool window nor owned by another. Minimised
ones count; an app that only sits in the tray does not.

A window is an item's when

- its program is the item's, a shortcut followed to its target; or
- the item is a Store app and the window, or its process, has that
  AppUserModelID; or
- the item starts an updater with `--processStart <name>.exe`, as Discord's
  shortcut does, and the window's program has that name somewhere under the
  updater's folder.

A web app installed from Chrome or Edge is its own app: its windows carry
`Chrome._crx_<id>` or `MSEdge._crx_<id>`, and an item is one by that name or by
`--app-id=<id>` in its arguments. Its windows do not mark the browser. Other
arguments are not compared: two items for one program, a browser's profiles
among them, are marked together.

The **mark** is at the screen's side of the icon and stays there while the icon
moves: a dot for each window up to three, a line, or a glow. **Zenith Settings**
has one too.

A click on a running app with one window brings it to the front, restored if it
was minimised, or minimises it if it is in front already, itself or a dialog of
its own. With several, a menu lists their titles, each with the item's icon,
and the chosen one comes to the front. The menu is just off the bar, in line
with the icon. The item's menu then says **Open New Instance** for Open.

Bringing a window to the front starts nothing, so an item from a pack does not
ask for that. Windows does not let Zenith minimise, restore or close the window
of an app run as administrator; a notice says so.

**Closing** (owner, 2026-12-28), from the item's menu:

- **Close Window**, or **Close All Windows** with several, while it has one. It
  is what the window's own X does, so the app may ask to save, or go on in the
  system tray. A window with a question open comes to the front instead.
- **Force Close...**, while the app has a process, with a window or only in the
  system tray, which a program outside the app can't close politely. It always
  asks first, naming the program and how many processes there are, because what
  is not saved is lost; No is the default. Then every process of this Windows
  session that is the item's by the rules above is ended. One still there two
  seconds later is told in a notice: it runs as administrator, or something
  starts it again.

Force Close is never there for File Explorer, which is the desktop and the
taskbar too, for Zenith, or for a web app, which lives in its browser's
processes. What an app started is left alone unless it is the same program. The
processes are listed when the menu opens, never while it is closed.

### 4.7 Installed apps and commands

As FlexTaskbar does it (owner, 2026-12-27).

**Add Installed App…** lists Windows' Apps folder, the list Start has: desktop
programs, Store apps, and web apps installed from Chrome, Edge or another
browser, each with its kind. The search looks at both. Only the first 100
matches are shown. A shortcut whose program is gone is left out. The item is an
`app` with the target `shell:AppsFolder\<name>`; an app with a character in its
name that no item may have is added by its program's path.

**Add Command…** takes what the Run box takes and makes the item it means:

| Typed | Item |
|---|---|
| `shell:AppsFolder\<AppUserModelID>` | `app` |
| `shell:Downloads`, `shell:::{…}`, `ms-settings:display`, `steam://…` | `command` |
| `https://…` | `url` |
| A path or a name (`notepad`, `%ProgramFiles%\…`, `chrome_proxy.exe --app-id=…`) | `app`, `folder` or `file`, with the whole path found for it |

A name is looked for in the registry's App Paths, next to the browser for
`chrome_proxy.exe` and `msedge_proxy.exe`, and on the `PATH`, once, when it is
saved: an item always holds the whole path, so what it opens can't change later.
A `command` can't be `file:`, `javascript:`, `vbscript:` or `data:`. Nothing goes
through `cmd.exe`.

An app of the Apps folder is started by the shell item itself, as Start does.

A program inside a Store app's folder (`WindowsApps\<name>_<version>_…`) is
kept by the app's name in the Apps folder instead, `<name>_<publisher>!<app>`,
because an update takes the folder away (BUG-0007). The Dock changes such an
item by itself, with its label, icon and approval kept; one with arguments, or
whose package has several apps, stays as it is.

### 4.8 Window effects

(Owner, 2026-12-28.) A click on the dock that brings back a minimised window
draws it out of its icon, and one that minimises a window draws it in, the same
way backwards. A window that is only behind others comes to the front without
one, and the window's own minimise button keeps Windows' animation.

| `window_effect` | The window |
|---|---|
| `genie` | pours into the icon along two curves, the near side first |
| `suck` | is drawn into a point, the near side first |
| `scale` | shrinks in a straight line |
| `wave` | ripples like a flag on the way |
| `tornado` | narrows to a funnel that sways from side to side |
| `tiles` | flies in as tiles, one after another |
| `shatter` | scatters in tiles, which are then pulled in |
| `blinds` | closes in slats that slide away |
| `fold` | folds up in pleats |
| `beam` | closes to a line in the accent colour, which runs into the icon |
| `none` | does what Windows does |

`window_speed` is in percent; at 100 the way out of the icon
takes 0.45 s. The way in takes 0.65 s: it has no still picture
after it, and at the same 0.45 s it looked far quicker. With animations off
(rules/ui.md) there is none.

What is drawn is a still picture of the window, or Windows' own live one where
there is none (ADR-045), cut in
upright pieces: a piece moves, stretches and fades, and can't turn or slant. If
any step fails, the window is minimised or restored as without an effect. A
window that comes back draws itself under a still copy of its picture, which
then fades (0.36 s together): browsers lay themselves out again first, and that
flickered. Zenith holds the copy in memory for that long and never saves it.

What a window showed when it was minimised from the dock is kept in memory, for
the last 8 of them, and is what comes out of the icon: a browser drops its page
once minimised and would be black. It is let go when the window is opened or
closed, by whatever way, when no dock is shown and when Zenith exits, and is
never written to a file or a log (ADR-045).

A second click while an effect plays ends it at once.

### 4.9 Looks and own icons

Owner, 2026-12-28. One choice for the whole dock, **Icons → Style**. Each look is
made from the app's own icon, taken at 256 px, for every item added:

| `icon_style` | |
|---|---|
| `wireframe`, `shaded`, `hatched` | bright outlines in the plain accent, as the widgets' brackets are, over a faint fill, four shades, or strokes |
| `neon` | glowing outlines in the icon's own colours |
| `blueprint` | white outlines on a blue sheet with a grid |
| `hologram` | scan lines, from the accent at the top to the secondary colour |
| `duotone` | light and dark as the accent and the secondary colour |
| `halftone` | dots of the accent, larger where the icon is light |
| `glass`, `metal`, `pixel` | a white symbol on frosted glass; brushed steel; blocks |
| `mono` | one flat colour, `mono`: White, Black, Accent or Own Colour (`mono_color`). The symbol shows in full, what it stands on as a softer shade |

An item without an icon (a link, a target that is gone) has its first letter on
a plate in the same look; the letter is in the dock labels' default font. A look
is made again when the look, a colour it uses or the app's own icon changes.
Blueprint, Metal, Neon and Pixel don't use the accent. An icon that is a photo
or a busy picture gets crowded.

**Change Icon…** in an item's menu takes the user's own picture for that item
(PNG, JPEG, BMP, GIF or ICO, told by its first bytes; 20 MB and 4096 × 4096 at
most). It is made to fit 256 px and copied to `icons/`, so the picture itself may
go. It is shown as it is, whatever the look; Greyscale, Colour on Hover and
Accent Tint colour it like any other. **Reset Icon** takes the app's own again.
Without its file, an item is shown as if it had none.

## 5. Data

In the instance's `[instance.settings]`:

| Key | Default | |
|---|---|---|
| `items` | the first items (§4.2) | A list of tables: `kind`, `target`, `args`, `folder`, `label`, `icon` |
| `edge` | `bottom` | `bottom`, `top`, `left`, `right` |
| `offset` | 50 | 0–100 |
| `icon_size`, `spacing` | 48, 8 | 24–128 and 0–32 DIP |
| `icon_style` | `own` | `own`, `grey`, `hover`, `accent`, or a look (§4.9) |
| `mono`, `mono_color` | `white`, the accent | `white`, `black`, `accent`, `own`, and that own colour |
| `labels` | `true` | |
| `hover` | `magnify` | `magnify`, `grow`, `lift`, `jump`, `bounce`, `wiggle`, `pulse`, `spin`, `flip`, `glow`, `none` |
| `hover_size` | 150 | 110–200, percent: Magnify and Grow |
| `spread` | 3 | 1–5 icons: Magnify |
| `hover_repeat` | `false` | The moving effects |
| `plate`, `dim_others` | `true`, `false` | |
| `click` | `bounce` | `bounce`, `press`, `flash`, `none` |
| `window_effect`, `window_speed` | `genie`, 100 | §4.8; 50–200 percent |
| `rearrange`, `hold_time` | `true`, 500 | 200–3000 ms |
| `indicator` | `dot` | `dot`, `line`, `glow`, `none` |
| `folder_view` | `grid` | `grid`, `fan`, `explorer` (part three) |
| `auto_hide`, `reserve` | `false` | (part four) |

Extracted icons go to `cache/icons/<hash>.png`: the hash is of the target, its
modified time, the size asked for, the look and the colours it uses, so an
updated app gets its new icon. The cache is safe to delete.

The user's own icons are in `icons/<hash>.png`, the hash being of the picture; an
item's `icon` is that name and nothing else, never a path (ADR-046). They stay
when an item goes, since another may have the same one. An export has the names
and not the pictures.

## 6. Threads and idle cost

Icons are extracted, decoded and cached on one worker thread for every dock
(`dock`), over a bounded channel; the bar shows a plain outline until one
arrives. A look is drawn on it too. Only the last word on a dock counts, so a
colour dragged along the wheel is not made at every step: the icons are
made once it has rested for 200 ms. The cache starts again
at 500 files. The Recycle Bin's icon is never
kept, because it says whether the bin is empty. Launching
is on a worker too, because the shell may wait on a slow disk. A still dock draws
nothing.

While a dock is shown, one thread (`app-windows`) waits for windows that come
and go, told by `SetWinEventHook`, never by a poll. It lists them once a burst
is over (60 ms) and passes the list on only when it changed; the `dock` thread
matches it to the items. No titles are kept: they are read when the list is
asked for (ADR-044).

## 7. Permissions and privacy

- Items are chosen by the user, never by a skin: a `dock` element has no way to
  name one, and a skin's own `layout.toml` may not carry them unless the user
  put them there.
- An export carries the look always and the items only with **Include Paths
  Outside the Data Folder**, the one switch for everything of that sort
  (packs.md). Without it the list goes out empty, not missing, so the dock does
  not fill itself with the taskbar's pins on the other PC. On import, an item
  whose target is not there is greyed out; Locate… comes with part four.
- A path with a quote in it, or with signs that show text in another order,
  is not an item. The question before a pack's item opens names its target,
  its arguments and the folder it starts in (BUG-0008).
- An item that came in a pack asks once before its first launch, naming the
  whole target and its arguments. The approval is in `approvals.toml`, never in
  the pack, and holds the target with its arguments and folder: another
  argument is another question. What the user adds in the dialog, and the first
  items, are approved by that; reordering or renaming a pack's item is not.
- Logs name an item by its kind and label, never its path or arguments, and
  never have a window's title or program.
- An app is closed, politely or by force, only from its item's menu.

## 8. Failure and offline behaviour

| What | Seen |
|---|---|
| The target is gone | A greyed icon; a click says so. Logged in `error` |
| No icon could be made | An outline of a page with the label's first letter. Logged in `render` |
| Launch refused by Windows or cancelled at the administrator question | A notice, except for a cancel |
| Explorer restarts | Placed and registered again on `TaskbarCreated` |
| The monitor is unplugged | The dock is on the primary one until it is back |

## 9. Implementation notes

- `zenith-render`: `element/dock.rs` — layout, the magnification curve, hit
  test and painting, with no Windows in it.
- `zenith-platform-win`: `icons.rs` (`IShellItemImageFactory`), `shell.rs`
  (launching, actions, shortcuts), `apps.rs` (installed apps, finding a program),
  `app_windows.rs` (the windows, their events,
  bringing one to the front, closing an app), later `appbar.rs`.
- `zenith-render`: `icon_look.rs` — the looks, plain arithmetic on pixels.
- `apps/zenith`: `dock.rs` — items read and checked, icons asked for, clicks.
- The AppBar and re-entrancy lessons in GOTCHAS → Dock are requirements.
- No new dependency. SVG icons would need `resvg`; that is an ADR of part four.

## 10. The parts

| | Item | What it brings |
|---|---|---|
| 1 | FEAT-0053 | The bar on an edge, items, icons, labels, launching, the pane and the Items dialog, the export rule |
| 2 | FEAT-0059 | Magnification and the other effects (built with part one), running marks, bring to front, minimise, window list, new instance |
| 3 | FEAT-0060 | Reorder by hold and drag (built with part one), drag in, drag out with Undo; folders as a grid or a fan |
| 4 | FEAT-0061 | Auto-hide, reserved space, icon packs, running apps not on the dock |
| + | FEAT-0070 | Twelve looks for the icons, and the user's own |

## 11. Open questions

The owner had not answered these when this was written; each stands as
recommended until they say otherwise.

1. Four parts, tried one by one.
2. The first items are the taskbar's pins, a separator and the Recycle Bin.
3. Above other windows by default.
4. A folder opens a grid; fan and File Explorer are settings.
