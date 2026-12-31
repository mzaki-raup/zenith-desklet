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
| `separator` | none | Nothing. Drawn in the style and colour of the Dock's **Separators** settings (below); at first a line 3 DIP thick in the secondary colour, with a soft glow, that fades at both ends |

**Separators** (FEAT-0112; owner, 2026-12-31). Two settings of the Dock,
for all of its separators: **Style** (`separator`) and **Colour**
(`separator_color`, a theme colour or the user's own; the secondary colour
at first; hidden for Space Only). A separator takes the same 6 DIP along
the bar in every style, so choosing one moves no icon, and it is drawn
with the bar, never animated.

| Style | `separator` | |
|---|---|---|
| Glowing Line | `beam` | The line above |
| Thin Line | `line` | 1.5 DIP, fading at both ends |
| Dots | `dots` | Five, smaller towards the ends |
| Dashes | `dashes` | Four short strokes |
| Diamond | `diamond` | A diamond on a faint thin line |
| Chevrons | `chevrons` | Three arrowheads along the bar's width |
| Wave | `wave` | One wavy stroke |
| Star | `star` | A four-pointed star on a faint thin line |
| Space Only | `none` | Its room, and nothing in it |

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
  Items dialog shows it. Esc, a right click, or losing the
  mouse puts it back; further from the bar than an icon's size it comes off
  (§4.10). A press that moves
  before the hold is up drags the dock itself, unless it is locked; a hold works
  on a locked dock too.
- Files dropped on it are added, and an icon dragged off it is removed, with
  Undo (§4.10). A folder shows what is in it (§4.11).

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
its own. With several, the setting **View** under Apps with Several Windows says
what comes: **List** (the default) or a view of §4.12. As a List, a menu has
their titles, each with the item's icon, and the chosen one comes to the front. The menu is just off the bar, in line
with the icon. The item's menu then says **Open New Instance** for Open.

Bringing a window to the front starts nothing, so an item from a pack does not
ask for that. A minimised window of an app run as administrator comes back the
way Alt+Tab brings it (`SwitchToThisWindow`), without an effect. Windows does not
let Zenith minimise or close such a window; a notice says so.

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
(PNG, JPEG, BMP, GIF or ICO, told by its first bytes; 256 MB and
16,384 × 12,288 at most). It is made to fit 256 px and copied to `icons/`, so the picture itself may
go. It is shown as it is, whatever the look; Greyscale, Colour on Hover and
Accent Tint colour it like any other. **Reset Icon** takes the app's own again.
Without its file, an item is shown as if it had none.

### 4.10 Dragging on and off

**On.** What is dropped on the bar from File Explorer becomes items where it was
dropped: a program or a shortcut is an `app`, a folder a `folder`, any other file
a `file`, as in the Items dialog. A shortcut to a folder is that folder; any other
shortcut stays the shortcut, so its arguments and its icon do too. Dropping
approves them (§7). Past 60 items the rest is left out, and a notice says how
many. Only files and folders are taken: not text, a link from a browser or an app
from the Start menu, which are added in the dialog. Windows shows no gap where
the drop will go.

**Off.** A carried icon further from the bar than an icon's size leaves it: it
follows the pointer in a small window of its own, and the bar keeps its place
open. Let go there, it goes in a puff and is no longer an item; carried back, or
with Esc or a right click, it is where it was. With animations off there is no
puff. Separators can't be held, so they come off by the dialog.

**Undo.** For 8 seconds after an item is dragged off, or removed by its menu, the
Dock shows **Undo Remove <name>** where a label goes; a click puts the item back
in its place. The Dock's menu has the same until another item is removed or
Zenith ends. One item is remembered for each dock, in memory only.

### 4.11 Folders

A click on a folder shows what is in it, by the setting **View**:

- **Grid** (the default): a panel beside the icon, up to 5 across and 4 down,
  scrolled with the wheel. Its title is the folder's name, or the whole name of
  the entry under the pointer.
- **Fan**: the first 9 entries in a bow from the icon, each with its name. On the
  left and right edge there is no room for a bow, so a Grid is shown.
- **Carousel, Cover Flow, Orbit, Spiral, Cards, Honeycomb**: §4.12.
- **File Explorer**: the folder opens there.

All but the last have **Open in File Explorer**, as the item's menu does. An entry opens as a
double-click in File Explorer would; a folder in the folder opens in File
Explorer. It closes when something is opened, on Esc, on a click anywhere else or
on the folder's icon again.

**Order**: by Name (folders first, numbers as File Explorer counts them), Date
(newest first) or Kind (folders, then by extension). Hidden and system files are
left out, and `.lnk` and `.url` are not shown in names, as File Explorer does.

**Limit**: a Grid, Carousel, Cover Flow and Honeycomb show the first 200, a Fan
9, an Orbit 18, a Spiral 16 and Cards 10; what is left out is counted
beside Open in File Explorer. Of a folder with more than 5,000 entries only the
first 5,000 that Windows names are looked at, and the count says "more than".

### 4.12 Views, and how they open

(Owner, 2026-12-29, FEAT-0075.) A folder's entries, or the windows of an app that
has several, each chosen by a setting of its own:

| View | What it is | Most windows |
|---|---|---|
| `grid` | A panel in rows, scrolled with the wheel | any |
| `fan` | A bow from the icon, with the names beside | 7 |
| `carousel` | A ring seen from a little above; the wheel turns it | any |
| `coverflow` | One in front, the others turned away at its sides, all mirrored below; the wheel goes on | any |
| `orbit` | Half circles around the icon, the first ones nearest | 9 |
| `spiral` | An arm that winds out of its middle | 8 |
| `cards` | A hand of cards; the one under the pointer comes up | 8 |
| `honeycomb` | Six-sided cells in rows, scrolled with the wheel | any |

It is a Grid instead when there are more windows than the view holds, when it
does not fit between the dock and the other side of the screen, when the folder
is empty, and, for Fan and Cards, on the left and right edge.

A **window** is shown as a small picture of what it shows, with its app's icon
and its title. A minimised one has the picture kept when it was minimised from
the dock (§4.8), or else the last one Windows has of it, as on the taskbar. If
there is none, or the window doesn't let itself be drawn, it has only the icon. The pictures are taken once, when the view opens; they are not live. A
click brings the window to the front, as from the List. There is no Open in File
Explorer.

**How it opens**, and backwards, faster, when it closes:

| Effect | |
|---|---|
| `grow` | It grows out of the icon; the default |
| `burst` | Everything flies out of the icon at once and settles |
| `deal` | One after the other is dealt from the icon, turning |
| `swirl` | Everything winds out of the middle into its place |
| `unfold` | It unfolds from the dock like a pleated sheet |
| `domino` | One after the other stands up |
| `hologram` | A beam from the icon draws it in lines, in the accent colour |

With animations off (rules/ui.md) it is there at once and gone at once. Nothing
is drawn once it is open, but when the pointer, the wheel or a picture that
arrives changes it.

### 4.13 Previews

(Owner, 2026-12-29, FEAT-0076.) Two switches for folders and two for an app's
windows, all on:

- **Previews on Cards**: a file's preview in place of its icon, a window's
  picture in place of its app's. Off, there are only icons.
- **Larger Preview**: while the pointer rests on an entry (350 ms), its picture
  with its name is shown larger, up to 480 × 360, beside the view. It goes to
  the side with more room, or above or below where there is none at the sides;
  it is smaller where it must be, and not shown where even 160 × 120 has no
  room. It takes no click and is gone when the pointer leaves the entry.

A **file's** preview is the one File Explorer shows (ADR-049): pictures, and
what this PC has previews for, such as videos, PDFs and Office files. One
without keeps its icon, and so does a folder and a shortcut. Icons come first,
previews after them. Of a file that is only in the cloud, only a preview Windows
has already is used: it is not downloaded.

### 4.14 Auto-hide

(Owner, 2026-12-29, FEAT-0061.) **Auto-Hide** is Never (the default), When
Covered or Always. When Covered hides the dock only while an app's window lies
over the bar's place; a minimised window lies over nothing.

It stays, whatever the setting, while the pointer is on it, a menu of it, a
folder or an app's windows are open, it is dragged or something on it is,
**Undo Remove** is offered, and for 2.5 s after one of its settings changed, so
that the change is seen. Otherwise it goes after **Hides After** (500 ms, 0 to
3000).

It comes back when the pointer touches its edge of the screen, along the length
of the bar. A clear window lies there for that, two pixels thick on the edge of
the screen, and 4 DIP thick beside a taskbar, where the pointer does not stop.
While the dock is out, that window fills the gap between the bar and the edge,
so that the dock does not go while the pointer crosses it. A taskbar that hides
itself on the same edge keeps the edge's outermost pixels: the dock's window
lies just inside them.

| Effect | How it goes, and comes back the other way |
|---|---|
| `slide` | Out over its edge; the default |
| `fade` | It fades where it is |
| `shrink` | It becomes smaller, into the edge |
| `one-by-one` | One icon after the other goes over the edge |

**Speed** is 50 to 200 percent. With animations off it is there or gone at once.
Hidden, it draws nothing.

Behind other windows it could not be called back. So choosing When Covered or
Always puts the dock above all windows, and choosing another layer turns
Auto-Hide off; both are seen in the pane.

Two things it does not do: a file dragged to the edge does not bring it out,
because a drag from File Explorer tells other windows nothing of the pointer;
and the preview in Settings shows an empty place while it is hidden.

### 4.15 Reserved space

**Reserve Space**, off at first and only there while Auto-Hide is Never: windows
that fill the screen end where the dock begins, as at the taskbar (ADR-051).
Windows gives it a strip beside the bars that are there, so it stacks with the
taskbar and with FlexTaskbar, and with a second dock on the same edge. The strip
is as thick as the bar at rest with its gap on both sides; an icon that is
magnified goes over windows. It is given back when the option is switched off,
the dock is hidden or closed, and when Zenith ends. When another bar comes, goes
or changes, the dock asks again; after Explorer restarts it registers anew.

### 4.16 Icon packs

A pack is a folder in `iconpacks/` with pictures named after apps: `chrome.png`,
`visual-studio-code.svg`. The user puts it there; **Icon Packs Folder** in the
dock's pane opens the place, and makes it if there is none. **Icon Pack** in the
Icons section has None and every folder there, at most 60. The list is looked at
again when Settings connects and when its Desktop page comes to the front.

- PNG, ICO and SVG files are taken, in folders up to four deep. A link is not
  followed.
- An item is looked for by the name it has on the dock, then by its program's
  file name, and folders, the Recycle Bin and File Explorer by `folder`,
  `recycle-bin` or `trash`, and `file-explorer`. Capitals, spaces and signs in
  names do not matter.
- Of several files for one name, an SVG goes before the others, and then the
  largest file.
- The user's own icon for an item goes before the pack's, and the pack's before
  the app's. A look (§4.9) is drawn on the pack's picture too.
- What the pack has nothing for keeps its app's icon.

Change Icon… takes an SVG too, and keeps it as a PNG.

### 4.17 Apps that are not on the dock

**Show Apps Not on the Dock** in the Running Apps section, off at first: after
the user's items and a separator come the apps that have a window and are not on
the dock, in the order they were opened, each once. An app goes when its last
window closes. The dock is as long as that makes it. Zenith's own windows are
not among them.

Such an app does what an item does, with its marks, its windows and its menu. In
place of Remove from Dock its menu has **Keep on Dock**, which puts it at the end
of the user's items; dragging it among those puts it there. It can't be dragged
off, and has no Change Icon… until it is kept. Several docks with the option on
each show the apps that are not on that dock.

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
| `folder_view`, `folder_order` | `grid`, `name` | A view of §4.12 or `explorer`; `name`, `date`, `kind` (§4.11) |
| `folder_effect` | `grow` | An effect of §4.12 |
| `windows_view`, `windows_effect` | `list`, `grow` | `list` or a view, and an effect, of §4.12 |
| `folder_previews`, `folder_larger` | `true` | The switches of §4.13 for folders |
| `windows_previews`, `windows_larger` | `true` | And for an app's windows |
| `auto_hide` | `never` | `never`, `covered`, `always` (§4.14) |
| `hide_effect`, `hide_speed`, `hide_delay` | `slide`, 100, 500 | An effect of §4.14; 50–200 percent; 0–3000 ms |
| `reserve` | `false` | §4.15; not while `auto_hide` is on |
| `icon_pack` | none | The name of a folder in `iconpacks/` (§4.16). Not a setting of the skin's file: what there is to choose is on the disk |
| `show_running` | `false` | §4.17. What it shows is never saved |

Extracted icons go to `cache/icons/<hash>.png`: the hash is of the target, its
modified time, the size asked for, the look and the colours it uses, so an
updated app gets its new icon. The cache is safe to delete.

The user's own icons are in `icons/<hash>.png`, the hash being of the picture; an
item's `icon` is that name and nothing else, never a path (ADR-046). An icon
pack's picture is kept in the cache like an app's, by its file and when that was
written; an export has the pack's name, not its pictures. They stay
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

What is dropped is looked at on a thread that ends with it (`dock-drop`). A
folder is read on one too (`folder`), which then fetches its entries' icons, the
first ones first, and stops when the folder is closed. The icons are in memory
only. A folder that is open draws only when the pointer comes to another entry,
it is scrolled, or icons arrived (ADR-047).

The pictures of an app's windows are taken on a thread that ends with it
(`dock-windows`), because an app may take its time to draw itself; it stops when
the view is closed (ADR-048).

The larger preview is made on a thread that waits, without a poll, for the
pointer to rest on an entry (`dock-preview`); it ends with the view, and of
several asked for meanwhile only the last is made (ADR-049).

The strip at the edge of a dock that hides is a window of the UI thread: Windows
tells it when the pointer comes and goes, and nothing asks for the pointer's
place (ADR-051). For When Covered, and only then, `app-windows` is told of
windows that move too, and says where they are at most every 60 ms.

The `dock` thread looks through the icon packs, a pack at most every 10 s, and
finds the apps that are not on a dock. An SVG is drawn on a thread that ends with
it (`svg`). One not done in 3 s is given up; it can't be stopped, so no other SVG
is drawn until Zenith starts again (ADR-050).

## 7. Permissions and privacy

- Items are chosen by the user, never by a skin: a `dock` element has no way to
  name one, and a skin's own `layout.toml` may not carry them unless the user
  put them there.
- An export carries the look always and the items only with **Include Paths
  Outside the Data Folder and Coordinates**, the one switch for everything of that sort
  (packs.md). Without it the list goes out empty, not missing, so the dock does
  not fill itself with the taskbar's pins on the other PC. On import, an item
  whose target is not there is greyed out; Locate… is not built yet.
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
- The small pictures of windows are in memory only while the view is open, never
  in a file or a log, and never leave the PC. A window that forbids being
  recorded shows its icon.
- A folder a pack brought asks before it is read, as before any first opening.
  With **Previews on Cards** and **Larger Preview** off, only the names, dates and
  icons of its entries are read, never what is in them. With either on, Windows
  makes the previews, as in File Explorer: its own code or another program's
  opens the file, and Windows keeps the preview in its own cache, not Zenith.
  A log has the number of entries, no name.
- An icon pack is someone else's. Only regular files in `iconpacks/` are read: at
  most 20,000 of a pack, 4 MB each, an SVG 2 MB. A PNG or ICO is known by its
  first bytes and decoded with the pixel limit of every picture. An SVG can't
  read a file or an address, has no texts or pictures in it, and may not define
  entities, repeat parts of itself more than 32 times or nest more than 64 deep
  (ADR-050). The setting is a folder's name that is looked for among those there,
  so a pack or a layout can't lead anywhere else with it.
- An app that is on the dock only because it runs is opened without a question:
  it runs already. Its label is the app's name, never a window's title.
- Nothing dropped on the Dock or dragged off it is moved, copied or deleted:
  only the list of items changes.

## 8. Failure and offline behaviour

| What | Seen |
|---|---|
| The target is gone | A greyed icon; a click says so. Logged in `error` |
| No icon could be made | An outline of a page with the label's first letter. Logged in `render` |
| Launch refused by Windows or cancelled at the administrator question | A notice, except for a cancel |
| A folder can't be read | A notice with Windows' reason. Logged in `error` |
| A file has no preview, or making it fails | Its icon |
| A folder has nothing in it | "This folder is empty", and Open in File Explorer |
| The icon pack is gone, or a file in it is no picture | The app's own icon. A bad file is logged in `render` |
| The strip at the edge can't be made | Logged in `render`; the tray and Settings still show the dock |
| Something dropped can't be an item | The rest is added; a notice says how many were not |
| Explorer restarts | Placed and registered again on `TaskbarCreated` |
| The monitor is unplugged | The dock is on the primary one until it is back |

## 9. Implementation notes

- `zenith-render`: `element/dock.rs` — layout, the magnification curve, hit
  test and painting, with no Windows in it.
- `zenith-platform-win`: `icons.rs` (`IShellItemImageFactory`), `shell.rs`
  (launching, actions, shortcuts), `apps.rs` (installed apps, finding a program),
  `app_windows.rs` (the windows, their events,
  bringing one to the front, closing an app), `app_bar.rs` (reserved space),
  `widget/edge.rs` (the strip, and the space of a widget).
- `zenith-render`: `icon_look.rs` — the looks, plain arithmetic on pixels.
- `apps/zenith`: `dock.rs` — items read and checked, icons asked for, clicks.
- The AppBar and re-entrancy lessons in GOTCHAS → Dock are requirements.
- `zenith-render`: `hiding.rs` — when a dock hides and how that looks; `svg.rs` —
  an SVG as pixels, with `resvg` (ADR-050).
- `apps/zenith`: `icon_packs.rs` — what is in the packs.

## 10. The parts

| | Item | What it brings |
|---|---|---|
| 1 | FEAT-0053 | The bar on an edge, items, icons, labels, launching, the pane and the Items dialog, the export rule |
| 2 | FEAT-0059 | Magnification and the other effects (built with part one), running marks, bring to front, minimise, window list, new instance |
| 3 | FEAT-0060 | Reorder by hold and drag (built with part one), drag in, drag out with Undo; folders as a grid or a fan |
| 4 | FEAT-0061 | Auto-hide, reserved space, icon packs, running apps not on the dock |
| + | FEAT-0075 | Six more views, for folders and an app's windows, and how they open |
| + | FEAT-0076 | Previews of files, and a larger one under the pointer |
| + | FEAT-0070 | Twelve looks for the icons, and the user's own |

## 11. Open questions

The owner had not answered these when this was written; each stands as
recommended until they say otherwise.

1. Four parts, tried one by one.
2. The first items are the taskbar's pins, a separator and the Recycle Bin.
3. Above other windows by default.
4. A folder opens a grid; fan and File Explorer are settings.
