# Spec — Settings app

**Status:** draft · **Last updated:** 2026-12-20 · **Source:** docs/DESIGN.md §9, §3, §5.1, §11, §12, §13.2 · **ADR:** ADR-009 (egui), ADR-021 (acrylic and Mica), a new ADR for the IPC (FEAT-0030)
**Owner crates:** `zenith-settings` (new, DESIGN §15), `zenith-core`, `zenith-platform-win`, `zenith-log`, `apps/zenith` · **Milestone:** M2

## 1. Purpose

The window where a user changes what the desktop shows without editing TOML:
where each widget sits and how big it is, how it looks, which widgets exist,
how Zenith starts and recovers, and what it logs. It is a separate process
(`ZenithDesklet.exe --settings`), started on demand, that exits when closed, so
the always-on host stays small (DESIGN §1, ADR-002).

It is not a skin editor, it never draws a widget itself (the preview is the
host's own pictures, `.claude/rules/ui.md`), and it never writes `config.toml`
or `layout.toml`: the host owns both files and is their only writer.

## 2. User stories

- I right-click the tray icon, choose **Settings**, and see my desktop in
  miniature with every widget as it looks right now.
- I drag a widget in the preview to another monitor, or pull its corner to make
  it wider, and the real one follows; after a restart it is still there.
- I pick a new accent colour, a background and an opacity, and every widget
  changes while I watch.
- I give the Disk Space widget the font I like, and only that one changes.
- I add a second Clock, rename it "Tokyo", and remove the Battery widget I
  don't need.
- I turn Start with Windows on here and the tray agrees.
- Something misbehaves; I open Logs, show only errors, and export a zip that
  doesn't contain my IP address or my user name.
- I double-click `ZenithDesklet.exe` while Zenith runs and the settings window
  opens — or comes to the front if it is already open.

## 3. Surfaces

**The window.** One window, 1100 × 720 DIPs by default (its size and place are
remembered in `config.toml` `[settings_window]`), minimum 860 × 560. A sidebar
lists all ten pages of DESIGN §9 in its order. The five M2 builds are
Desktop, Widgets, Appearance, Startup & Recovery and Logs; the other five —
Skins, Import / Export ([packs.md](packs.md)), Data & Privacy, Updates (M4) and About (M5) —
are listed too and show one sentence saying which milestone brings them
(owner, 2026-12-20). They hold no controls. Since CR-0003 (2026-12-25) the
Skins page is built: [skins-hold-the-look.md](skins-hold-the-look.md) §3,
§4.5 and §4.6 are its spec. Since FEAT-0102 (2026-12-31) Data & Privacy is
built: [location.md](location.md) §3 is its spec. Since FEAT-0103 it has
a Weather card, and a widget's place setting has **Find a Place…**, a
dialog with the same search ([weather.md](weather.md) §3).

A status line along the bottom: *Connected*, or *Not connected to Zenith —
reconnecting…* while the host is down. While not connected every control
that changes the host is disabled, and the Logs page still works.

**The theme.** The window follows `[appearance] theme` — Dark, Light or System,
System following Windows' app mode live — as the tray menus already do
(FEAT-0018). Colours come from the same theme tokens as the widgets; the light
palette is proposed here and reviewed by the owner on screen. Text uses the
**Settings** font role (DESIGN §13.2).

**The tray.** A **Settings** item at the top of the tray menu, and a
double-click on the tray icon, open the window. A second launch of the exe
while the host runs opens it too, instead of the current hand-over's Show All.
The widget menu gains **Edit in Settings**, which opens the window on the
Widgets page with that instance selected.

**Shared controls**, built once in `zenith-settings` and used on every page:
the colour picker (wheel, hex, the presets, "follow Windows"), the font picker
(§4.5), a labelled row that lines its controls up on one middle line
(ui.md), and the empty / loading / error state for any list.

**The layout standard** (CR-0004; owner, 2026-12-24: "follow some of the
rules in sibling project (hyperstack) for UI such as table, table header,
input component, gap between component, gap between row settings", and
"refer also button"). One module, `form`, holds every number and every
piece, and a page uses them instead of laying a row out by hand
([ui.md](../../.claude/rules/ui.md) → "The settings layout standard"):

- **One field height**, 32 points, for every input — text box, dropdown,
  number, slider, checkbox and radio row, button — set once in the window's
  style (`form::style`). Nothing grows on hover.
- **Gaps:** 10 between the rows of a card, 8 between buttons and between a
  control and what follows it, 18 between the options of one row, 12
  between cards, 18 × 14 inside a card.
- **A settings form is two columns** (`form::field_grid`): the label on the
  left on its control's middle line, 170 points wide in a card and 84 in the
  widget pane; the control on the right. A setting that only applies while
  the one above it is on has its label a step in (`form::sub_label`). A
  checkbox carries its own name and sits in the control column; a hint is a
  row of its own under what it explains, in the dim colour at 12.5.
- **Buttons** are one size and carry an icon and a label
  (`form::button`); the one that destroys something has its label in the
  `crit` colour (`form::danger_button`). The actions of a table's row are
  icons alone with a tooltip (`form::icon_button`), in one column, each
  drawn whether it can act or not, so the column lines up.
- **A table** (`form::table`): one header band in the accent at 22 % with a
  rule under it, 34 high, its titles 14.5 and strong; rows striped, 40
  high when they hold a control, their cells on one middle line and 8 in
  from the column's edge; one column takes the width the others leave, and
  text that can be any length truncates with its whole self in a tooltip.
  An empty table says so under its header.
- **A slider** has a rail that shows, filled up to the handle, and its
  number beside it (`form::slider`).
- **The wheel over a slider or a number field changes it** (FEAT-0090), up for
  more: a step a notch, or a hundredth of a wide range; the page stays still
  meanwhile. Only when the pointer was moved onto it while nothing scrolled, so
  a slider that passes under the pointer while a page scrolls is left alone. A
  slider is `form::slider`, a number field `form::number`.
- **A dropdown goes from A to Z** (CR-0011, `form::a_to_z`), whatever it holds.
  Default, or the entry that stands for no choice (Each Skin's Own, Every
  Category), stays on top; a list with headings is sorted under each.
- **So does every list the user does not order** (CR-0015; owner,
  2026-12-31): the gallery's cards, Your Widgets (by name, a number at the
  end as a number: Clock 2 before Clock 10), the Skins table, the services
  of Data & Privacy and the Logs page's category boxes. Left as they are:
  what the user orders by hand (dock items, a play list, log sources and
  rules), what has an order of its own (time, a search's results, the
  pages, sizes) and a row of two or three radio buttons.
- **A long dropdown list can be dragged** like a page (`form::drag_list`); a
  click still picks.
- A page's scroll bar has its own 12 points beside the cards, so it never
  lies over a card's edge.
- **What scrolls can be dragged** (FEAT-0089): a page, a pane or a list whose
  content is longer than its room scrolls while its content is held and dragged
  with the mouse, and runs on a little when let go (`form::scroll`). A drag that
  begins on a button or a checkbox scrolls and does not press it; a slider, a
  text box, the colour wheel and the desktop's preview keep their own drag. Text
  in these places can't be selected, except on the Logs page, where dragging
  over a line selects it and dragging beside it scrolls.
- **Pasting works in every text field, from any program** (BUG-0010, ADR-053),
  and so does copying out of one. Signs nobody sees, which web pages and
  Windows' dialogs put into what is copied, are taken out on the way in
  (`form::clean_pasted`); a line break is a space in a field of one line. A
  path may be in quotes (`form::path_of`). What a field can't hold is told
  beside it, not dropped in silence.

## 4. Pages and the pieces under them

### 4.1 The process and the pipe

- The host is the pipe server; `--settings` is the client. The host spawns
  `--settings` through the `zenith-platform-win` process helper (its
  `CREATE_NO_WINDOW` keeps a debug build's console away; a release build is
  a GUI program either way) and always passes `--data-dir` with the folder it
  resolved, so both ends name the same pipe. It keeps the child's handle, so
  a second request lets the window take the foreground and sends **Focus**
  instead of starting another. The window's pipe thread acts on **Focus**
  (restore and bring to the front) and **Exit** (close) itself, through
  `zenith-platform-win`: eframe runs no frame while the window is minimised,
  so `ui()` would never see the request (GOTCHAS).
- One window per data folder: `--settings` claims the mutex
  `Local\<pipe name>`; a second one started by hand brings the first to the
  front by its title and exits.
- The pipe name is per user session and per data folder:
  `\\.\pipe\ZenithDesklet.Settings.<session id>.<hash of the data folder>` —
  so two portable copies in different folders never talk to each other, and a
  settings window can find a restarted host without being told its pid.
- The server end is created with `FILE_FLAG_FIRST_PIPE_INSTANCE` and
  `PIPE_REJECT_REMOTE_CLIENTS`, and an explicit DACL that lets only this user
  and SYSTEM open it (a pipe's default lets everyone read). Each end checks
  that the process at the other end runs this same exe
  (`GetNamedPipeServerProcessId` / `GetNamedPipeClientProcessId`, then its
  image path) before it trusts a byte; anything else is refused and logged.
  The window connects with identification-level impersonation only.
- One client at a time: the pipe has one instance, so a second window gets
  "pipe busy". Overlapped I/O lets one thread wait for a frame while another
  writes.
- **Framing:** each frame is a `u32` little-endian length, a `u8` kind and the
  body. Kind 0 is a message, its body TOML through the `toml` crate already in
  the workspace (no new encoding dependency), at most 64 KiB. Kind 1 is a
  snapshot (§4.2). A frame over 16 MiB, an unknown kind or a body that doesn't
  parse closes the connection with one `error` log line naming what was wrong;
  the host carries on.
- **Messages from settings:** `Hello` (its version), `Subscribe` /
  `Unsubscribe` (snapshots), `Place` (an instance's rectangle in physical
  pixels while it is dragged or resized, and once more with `done` when the
  drag ends), `Change` (one edit to one instance: lock, click-through,
  z-order, accent, identify, duplicate, remove; later items add name,
  visible, background, opacity, fonts and the type's own settings),
  `SetAppearance`, `Add`, `SetStartup`, `SetRecovery`, `SetLogLevels`.
  **From the host:** `Welcome` (its version), `State` (config, the monitors
  with their work areas and DPI — they change while Zenith runs — and every
  instance with its rectangle, minimum size, lock, click-through, z-order
  and accent; sent on connect and after every change from either side),
  `Snapshot`,
  `Refused` (an edit the host could not apply, with the reason the page
  shows), `Focus`, and `Exit` (Zenith was exited on purpose — tray Exit,
  `WM_CLOSE`, a logoff — so the window closes too; after a crash there is no
  `Exit` and the window waits for the restarted host). Each item adds the
  messages its page needs; FEAT-0030 has `Hello`, `Welcome`, `State` (theme
  and instances), `Refused`, `Focus` and `Exit`; FEAT-0031 adds the monitors
  and the instances' places to `State`, `Subscribe`, `Unsubscribe`, `Place`,
  `Change` and snapshots.
- A version mismatch in `Hello` / `Welcome` (an update replaced one side)
  shows "Zenith was updated — reopen Settings" and disables the controls.
- Every edit is applied by the host on its UI thread exactly as the same
  action from the tray or a widget menu is, and saved through the existing
  `config-save` thread (debounced, atomic, DESIGN §11.2). So the tray and the
  window can never disagree, and an edit from settings survives a crash
  within a second.
- **Reconnect:** when the pipe breaks the client tries again every second,
  and on connecting takes `Welcome` and `State` afresh. Nothing the user typed
  is lost while it waits: an edit made while disconnected is not possible
  (controls disabled).

### 4.2 Desktop page

- A scaled drawing of every monitor's work area, placed as Windows arranges
  them, each labelled with its number and scale. Every visible widget is drawn
  from its **snapshot**: the pixels the host last presented, premultiplied
  BGRA at the widget's pixel size, with the instance id, monitor and rectangle.
- Snapshots are sent only while the Desktop page is open (`Subscribe`), once
  for every widget on subscribe and then when a widget presents again —
  at most 10 a second per widget, only the newest kept (a widget that redraws
  faster is coalesced, never queued). Nothing is sent once the page closes or
  the window is minimised: the host checks the window before it copies a
  snapshot, and the page subscribes again when the window gets focus back,
  which sends every widget afresh.
- A snapshot frame's body is the instance id (`u16` length, UTF-8), the
  width and height (`u32` each) and the pixels; a body whose pixel count
  doesn't match is refused like any bad frame.
- Drag a widget to move it, across monitors too; drag its edges or corner to
  resize it. The real widget moves and resizes while dragging, and the end of
  the drag is saved. Positions are stored as monitor + percentage (DESIGN
  §4.5), sizes in DIPs.
- A **move** snaps as a drag on the desktop does (DESIGN §5.3): the same
  `zenith_core::snap` with `[snap]`, which `State` carries, on the work area
  and scale of the monitor the widget is mostly on, beside the other shown
  widgets; **Alt** held makes it freeform. The page sends the snapped
  rectangle, so the preview and the real widget land in the same place. A
  resize doesn't snap, as on the desktop.
- **Resize** changes width and height independently (owner, 2026-12-20).
  Each built-in definition declares a minimum size, and its layout reflows
  into the new size the way rows and columns already share space
  ([elements.md](elements.md)); nothing is scaled as a picture. The resize
  stops at the minimum and at the monitor's work area.
- Select a widget to get its panel (DESIGN §9), one framed pane on the right
  of the drawing, 330 points wide, the same size with nothing selected and
  scrolling when the window is short: the name and size, then Identify,
  Edit Widget…, Duplicate and Remove, then a label and a control a row in
  sections — **Behaviour** (Lock, Click-Through, Layer, Opacity),
  **Colours** (Background, with Fill Opacity for a solid one and Picture for an image; Accent, Secondary,
  Main Text, Label Text), **Outline** (Own Outline with a colour swatch,
  then Thickness, 0 to 8 px in half steps, and Opacity, 0 to 100 %, while it
  is on; an own outline starts as one pixel of the accent the widget is
  drawn in; FEAT-0042) and **Fonts** (Text, Display, Mono; §4.5). A
  widget's later settings join as rows or sections (owner, 2026-12-21,
  2026-12-22 and 2026-12-23). A widget whose type has several looks gets one more row
  under Opacity, named by the type — a clock's **Face**: Digital, Analog or
  Neon Ring (FEAT-0040) — and choosing one is the widget's own menu doing it
  (`choose`); `State` carries each instance's choice. Click-Through is shown
  greyed out while the widget is unlocked. It holds: size, Lock, Click-Through,
  Z-Order, Background, Opacity, Accent, **Identify on desktop** (the real
  widget flashes its accent frame three times), **Edit widget…** (Widgets
  page), Duplicate and Remove (Remove asks, No is the default). Background
  and Opacity join the row with the modes they choose (FEAT-0032).
- A locked widget can't be dragged in the preview either; unlock it in the
  row. Click-Through is offered only while it is locked, as in its menu.
- The minimum size is the definition's, in DIPs; the host clamps a `Place` to
  it and to the work area of the monitor the rectangle is on, and the
  preview clamps the same way so the drawing doesn't jump.

- **A Log Scroller's pane** has a Logs section: how many sources it follows,
  how many wait for approval or have a problem, and **Edit Sources…**, which
  opens a dialog over the window ([log-scroller.md](log-scroller.md) §3). The
  dialog asks for the lists with `AskLogs`, is answered with `Logs`, and sends
  every change at once as `Change::Logs`.

### 4.3 Widget backgrounds

The background modes of DESIGN §5.1 for every built-in widget, chosen as a
default on the Appearance page and per instance:

| Mode | Drawn as |
|---|---|
| `solid` | The panel in the `bg` token's colour (default). How much of it shows is the widget's **Fill Opacity**, 0 to 100 %; without one it is the token's own strength (55 % in the dark theme, 100 % in the light) |
| `transparent` | No panel; the elements on clear pixels |
| `image` | A picture the user chooses, `cover` fit, under the elements; checked by magic bytes, size- and pixel-limited and decoded on a worker thread (security.md) |
| `acrylic` | A crop of the wallpaper behind the widget, blurred, tinted with the `bg` token (the panel colour) and given a fine noise (ADR-021) |
| `mica` | The same crop, blurred more and tinted more lightly than acrylic, no noise (ADR-021; owner, 2026-12-20) |

- The crop is taken from the wallpaper as Windows shows it on that monitor
  (fill, fit, stretch, tile, centre and span), rebuilt when a move or resize
  ends — the old crop rides along during a drag (owner, 2026-12-20) — when
  the wallpaper or its style changes (`WM_SETTINGCHANGE`) and at a DPI
  change — never per frame. It is part of the cached static layer.
- A thread of the host's own, `backdrop`, does the work: it takes crop and
  picture jobs, keeps only the newest for each widget, reads the wallpaper
  (`IDesktopWallpaper`, WIC, only the part behind the widget) or decodes the
  picture, blurs and tints it in `zenith-render`, and publishes the finished
  backdrop on the bus as an image under `zenith.backdrop.<instance id>`. The
  widget redraws its static layer when that value changes, and draws the
  `solid` panel until the first one comes.
- In `layout.toml` an instance has `background`, `background_image` (an
  absolute path, dropped from exports unless included, security.md) and
  `opacity`; without them it follows `[appearance] background` and
  `opacity`, which FEAT-0032 reads and the Appearance page (FEAT-0033)
  writes. The Desktop row offers Background, **Choose Picture…** (Windows'
  Open dialog, filtered to PNG, JPEG, BMP and GIF; owner, 2026-12-20) and
  Opacity.
- When there is no picture wallpaper (a solid colour, a slideshow that can't be
  read) the crop is that colour; when reading it fails the widget falls back
  to a translucent `solid`, logged once in `render` and shown in Settings next
  to the widget's Background ("Wallpaper could not be read — showing a
  translucent panel").
- **Opacity** (10–100 %, default 100 %) multiplies the whole widget at
  present, so it costs no redraw.
- **Fill Opacity** (0–100 %) is a `solid` panel's own: it sets how much of
  the panel's colour shows and leaves the text, the meters and the frame
  line whole, so a panel can be fully opaque or barely there under text
  that stays sharp (owner, 2026-12-24: "Solid for background only and have
  their own opacity that not effect foreground text"). It is
  `background_opacity` in `layout.toml`, per instance only; the row is
  under Background while that is Solid, and shows the theme's strength
  (over a light wallpaper the panel is stronger than that, CR-0014)
  until the widget has its own. It is drawn in the static layer, so a
  change draws the widget once. The other modes are pictures and ignore it.

### 4.4 Appearance page

- **Accent:** Fixed (the colour picker), Follow Windows, From Backdrop
  (DESIGN §4.4; a swatch shows the colour found, or a line says there is
  none), and the presets
  (six, from the Zenith Nova palette, DESIGN §13: Cyan, Plasma Violet, Solar
  Amber, Matrix Green, Crimson, Ice White; owner, 2026-12-21). Gradient and
  palette modes are M3.
- **The colour picker** is shared: a hue ring around a saturation and
  brightness square, a hex field (a bad one says "Use six hex digits, like
  #00E5FF") and the preset swatches. The Appearance page shows it inline;
  a widget's own accent and secondary colour open it from a swatch.
- **Widget Icons** (owner, 2026-12-28, FEAT-0071), in the Widgets card: how
  the icons of every widget are drawn — Simple (the default), Detailed,
  Shaded, Neon, Hologram, Duotone, Glass, Metal or Monochrome
  ([elements.md](elements.md) §4.25; `SetAppearance` `widget-icons`). A
  widget's own Icon switch and Icon Colour stay on the Desktop page.
- **Widget Shape** (owner, 2026-12-30, FEAT-0041), in the Widgets card: the
  panel of every widget without a shape of its own — Each Skin's Own (the
  default) or one of [panel-shapes.md](panel-shapes.md) §1 (`SetAppearance`
  `panel-shape`). A widget's own Shape and Corner Radius are in its pane's
  Panel Shape section on the Desktop page.
- **Edge Filler** (owner, 2027-01-02, FEAT-0110), under Widget Shape: what
  is drawn in the room a shape leaves at every widget's edge — None (the
  default) or one of [edge-fillers.md](edge-fillers.md) §1, None first and
  the rest from A to Z (`SetAppearance` `edge-filler`). A widget's own Edge
  Filler is in its pane's Panel Shape section too: Default, None or one of
  them.
- **Secondary colour** (`accent_alt`, DESIGN §4.4; owner, 2026-12-21):
  **Auto**, worked out from the accent by a harmony — Nova's Offset (the
  default), Complementary, Split-Complementary, Triadic, Analogous — with a
  swatch of the colour it gives; or **Custom**, from the picker. The
  Desktop page's widget panel has **Own Colour** for it beside the accent's.
- **Text** (FEAT-0039; owner, 2026-12-22; DESIGN §4.4): **Main Text** —
  Theme or Custom — and **Label Text** — Auto (the main text colour,
  dimmed), Theme or Custom — each Custom with the picker from a swatch.
  The Desktop page's widget panel has **Own Colour** for each. Text a
  widget draws in the accent, secondary, warn or crit colour keeps it.
- **Default background** and **default opacity** for widgets that don't set
  their own.
- **Backdrop** (FEAT-0038; owner, 2026-12-21): what acrylic and Mica blur —
  **Windows' Wallpaper** or **My Picture** — with **Choose Picture…**
  (Windows' Open dialog) and the picture's name. Choosing My Picture with no
  picture yet opens the dialog first. The window sends `ImportBackdrop` with
  the chosen file's path; the host checks it on a thread of its own (256 MB,
  its first bytes, at most 16,384 × 12,288 pixels by decoding it) and copies it
  into `wallpapers/`, replacing the one before. One of more than 4096 × 4096
  pixels in all is kept shrunk to that, as a JPEG, and one whose file is over
  20 MB is kept as a JPEG too (CR-0008); the user's file
  is left as it is. It then sets `[appearance]
  backdrop = "picture"` and `backdrop_picture` (relative to the data folder)
  and makes every acrylic and Mica panel again. A refused file says why
  under the row (`backdrop_note` in `State`) and changes nothing. The
  picture fills each monitor's work area (clear of a taskbar that reserves
  its space; owner, 2026-12-22) — **Fill Work Area**, the default — or the
  whole monitor — **Fill Whole Screen** (`SetAppearance` `backdrop-area`,
  `State`'s `backdrop_area`, `[appearance] backdrop_area`) — cropped
  evenly, over black, and is made again when a work area changes; Windows'
  wallpaper is never changed. M3's "all settings" export carries
  `wallpapers/` with it (ROADMAP M3).
- **App theme:** Dark, Light, System — the tray's Theme submenu, kept in step.
- **Fonts** (§4.5): one picker per role.
- **Animations** (owner, 2026-12-26): a card with the **Animation Effects**
  checkbox and, under it, **Meter Movement**, **Widget Play-In**,
  **Spinning Shapes** (FEAT-0056), **Scrolling Code** (FEAT-0011) and **Scanline and Effects**, each with a one-line hint and each disabled
  while Animation Effects is off (elements.md §4.21). Below them, live while
  Widget Play-In is on, are **Entrance**, **Easing** and **One After
  Another** (FEAT-0057, elements.md §4.24); choosing one plays it on every
  widget that follows it. The Desktop page's pane has an **Entrance**
  section for one widget, whose first option follows these
  (`Change` `entrance`). Both have a **Preview** under them with a **Play**
  button (owner, 2026-12-27): a widget comes in, stays 0.8 s, goes, and is
  shown whole again. It plays by itself when the entrance or easing chosen
  there changes. It is the type's gallery picture (§4.6; the first type's on
  this page) drawn by the desktop's own function, so it has made-up values
  and the colours the page was opened with. The window is drawn again only
  while it moves, and it is disabled with Widget Play-In. One message carries all of the card
  (`SetAppearance` `animations`, a number: bit 0 all, 1 meters, 2 play-in,
  3 effects, 4 shapes, 5 code, 6 one after another, 8–15 the entrance's and
  16–23 the easing's place in its list); `State` carries the same number. Saved in
  `config.toml` (`animations`, `animate_meters`, `animate_appear`,
  `animate_effects`, `animate_shapes`, `animate_code`, `entrance`,
  `entrance_easing`, `entrance_in_turn`), never in a skin.
- Every change applies live to the desktop and the preview and is saved.
- Not in M2 (DESIGN §9 lists them): editing theme tokens other than the
  accent and the secondary colour, glow strength. (The animation toggle
  came into the window with FEAT-0051.)

### 4.5 Font pickers

- One picker per role — Settings, Widget text, Widget display, Widget mono,
  Dock labels — on the Appearance page, and an override for Text, Display and
  Mono on each widget instance: a **Fonts** row in the selected widget's panel
  on the Desktop page, which the Widgets page's instance panel reuses
  (FEAT-0035). *Default* there follows the app's. The emoji style (Noto Color
  Emoji, Twemoji or Plain) and **Use My Fonts in Every Skin** sit under the
  role pickers (DESIGN §13.2).
- A picker chooses a **family** only; weight and size stay the element's.
- Messages: `SetFonts` (`set` = a role's name, `emoji` or
  `use_my_fonts_in_every_skin`; `to`) for the app's, saved to `[fonts]` in
  `config.toml`; `Change` `font` (`role`, `to`) for a widget's, saved as
  `font_text`, `font_display`, `font_mono` on its `[[instance]]`. `State`
  carries both. A `skin:` id is refused in either. Widgets draw again at
  once; a new Settings font is read on the font-list thread and the window
  takes it when it arrives.
- The list: *Default*, the bundled fonts, then the installed families. The
  installed list comes from `fonts::list_installed_families` on its own
  `font-list` thread in the settings process; until it arrives the list says
  "Loading installed fonts…", and if it fails it says so and keeps the bundled
  ones. A search box filters it.
- **Live preview:** each row shows its name drawn in that font, and the
  desktop and the Desktop page's preview show the change as it is made. The
  row's picture is drawn by `zenith-render` (cosmic-text)
  on the font-list thread and cached per family — never in `ui()`, and only the
  rows on screen are drawn. Not in M2: a sample line in the picker (digits,
  the role's typical text, Arabic for Widget text).
- A chosen `system:` font that is later uninstalled falls back as DESIGN §13.2
  already says, with the notice; the picker shows it as "missing".

### 4.6 Widgets page

- **Layout** (CR-0016; owner, 2026-12-31: "add a column between Widget
  card list and widget setting. THe setting page maybe wider"): three
  columns side by side, each scrolling on its own — the gallery, **Your
  Widgets** (340 wide; Name, State and the actions, without the Type, which
  a name says until it is renamed), and the selected widget's pane (400
  wide here, 350 on the Desktop page). The window opens 1400 × 780 so that
  they fit. Where the page is too narrow for two cards a row beside the
  other two, it is as it was: the gallery and the list on the left,
  scrolling together, the list with its Type; on
  the right the same pane the Desktop page has (§4.2), for the same selected
  widget — one selection for both pages, so **Edit Widget…** on the Desktop
  page opens this one with that widget selected.
- **Gallery:** the widget types this PC can add (`State`'s `type` list) as
  cards with a thumbnail, name and one-line description. The host draws each
  once with made-up values (`widgets::sample`) in the app's colours and fonts
  when the page opens (`Gallery`), and sends it as a snapshot named
  `type:<type id>`; until it arrives the card says "Drawing…". The cards
  follow the page's width: as many a row as fit at 170 points or more, each
  stretched so the row is full, all one height. A debug build opens on the
  page `ZENITH_DEBUG_PAGE` names ("Widgets"), to look at one without a
  click, with the widget `ZENITH_DEBUG_SELECT` names ("clock#1") selected
  on the Desktop page. **Add**
  (`Add`) always places a new instance, unlocked, where the start layout
  would put the next one.
- **Instances:** listed under their type by name (the type's name and its
  number until renamed: "Clock 2"), each with Rename (inline, 1–40
  characters, any script, `layout::valid_name`; Enter or Save keeps it,
  Escape or Cancel doesn't), Duplicate and Remove (asks; No is the default).
  Hidden (closed) instances are listed too, with **Show** (`Change` `show`).
  The list is one table as wide as the page (CR-0004), from A to Z by
  name (CR-0015): **Name**, **Type**, **State** (Shown or Hidden) and the
  row's actions as icons — Show (greyed while it is on the desktop),
  Rename, Duplicate (greyed at the limit) and Remove. With no instance at
  all the table says so.
- **Instance pane:** selecting one shows its settings — Lock, Click-Through,
  Layer, Opacity, Background, the colours, a font per role — and with them
  the type's own: a clock's Face, and each on/off setting its definition
  lists (`Definition::switches`, `Change` `switch`), which today is Volume's
  **Beep When the Wheel Changes the Volume** (on by default, FEAT-0024).
- The widget's own **Edit in Settings** menu item opens the window, or
  brings the open one forward, on this page with that widget selected: the
  host sends `Edit { id }` (`kind = "edit"`) — at once to a connected
  window, or after its `State` to one it has just started.

### 4.7 Startup & Recovery page

- **Start with Windows**, with "Disabled by Windows Startup settings" when
  `StartupApproved` says so (DESIGN §11.1) — the same code path as the tray
  item (`switch_start_with_windows` in the host), so the Run value is written
  or deleted first and the setting saved only if that worked. A write that
  fails comes back as `Refused` with the reason, shown under the checkbox
  until the next try; the tray's tick follows the page and the page the
  tray's.
- **Start Delay** (a slider, 0–60 s; a longer one from `config.toml`, up to
  10 minutes, is shown as it is), **Restore Last Session**, **Show Cached
  Values at Start**. They act the next time Zenith starts, and the page says
  so. With Restore Last Session off the layout is neither read nor written.
- **Auto-Restart After a Crash**, **Restarts Before Giving Up** (1–20) and
  **Hang Timeout** (5 s to 10 minutes); the supervisor reads them at its next
  start, and the page says so.
- A number is sent once, when its drag or its typing ends, not at every
  step; a checkbox at once (`SetStartup`, `SetRecovery`). The host keeps
  `[startup]` and `[recovery]` in `State` and saves them through the
  `config-save` thread (`config::save_startup`, `save_recovery`), leaving
  `start_with_windows` to the Run value's own save.
- **Crash History:** the reports in `crash/`, newest first, each with its
  time and the line that says what happened (the panic's message, or what
  the supervisor saw: `zenith_log::list_reports`, which reads the first
  4 KiB of each). The window reads the folder itself, on a `crash-list`
  thread, each time the page opens and on **Refresh**, so the list is there
  while Zenith is not. **Open Report** opens one with the program Windows
  uses for `.txt`, and **Open Folder** the folder, through
  `zenith-platform-win::shell::open` (`ShellExecute`, verb `open`, no
  arguments); only a plain `.txt` file name inside `crash/` is ever passed.
  States: "Reading the crash reports…", "No crashes recorded.", and why the
  folder could not be read or a report not opened.
  Safe mode's buttons are in a window of its own, not on this page (DESIGN §11.3).

### 4.8 Logs page

- **Live view** of the files under `logs/`, read by the settings process
  itself, read-only and shared (owner, 2026-12-20): every category, the
  supervisor's included, and it keeps working while the host restarts. It
  starts with the last 500 lines and follows new ones; a rotated file is
  followed into its successor.
- **Filters:** category (checkboxes), lowest level, widget (instance id or
  name, matched in the line), and text. **Pause** stops following; the
  scroll stays where it is. At most 10,000 lines are held; older ones drop.
- **Levels:** one dropdown per category, the animation log's included.
  `SetLogLevels` applies them to the running host at once (the FEAT-0029 path)
  and saves them in `[logging]`; the supervisor takes them at its next start.
- **Export logs:** a zip of `logs/` and `crash/` written to
  `ZenithDeskletData/exports/logs-<date>-<time>.zip`, then shown in Explorer.
  Lines are redacted again on the way into the zip whatever `redact` is set
  to — public IPs, coordinates, URL query strings — and the data folder, the
  exe's folder and the user's profile folder become `<data>`, `<app>` and
  `<home>`. Nothing is uploaded.
- **Open folder** opens `logs/`.

As built (FEAT-0037):

- `zenith-log` has the reading side: `parse_line` (time, level, category,
  the rest; a line that isn't one — the second line of a message with a
  line break — takes the time and level of the line before it),
  `Follower` (every category's file, the last 256 KiB of each at the start
  and the newest 500 lines of them all in time order, then each look's new
  whole lines; a half-written line waits for its end) and the export.
  `zenith-settings` depends on `zenith-log` for them.
- A rollover is followed through the handle still open on the renamed file:
  it is read to its end, and when `<category>.log` is shorter than what was
  read — or longer with nothing new on the handle — the new file is opened
  from its start. Files are opened with Rust's `File::open`, which on
  Windows shares reading, writing and deleting, so the writer can rename a
  file being read.
- `error.log` repeats every warning and error its category's file has. The
  view shows each once: a warning or error whose time, category and text
  were just seen is its second copy.
- The `log-tail` thread starts when the page opens and ends when another
  page is shown; the lines go with it, and opening the page again starts
  from the newest. While paused the thread keeps reading and holds up to
  10,000 lines for Resume.
- The filters are checkboxes per category, **Lowest Level**, **Widget** and
  **Text**; the last two are looked for anywhere in the line and its
  category, whatever the case, and both must be there. Which lines show is
  worked out when the lines or the filter change, not at every frame, and
  only the rows in view are drawn.
- **Log Levels** (folded until opened): `State`'s `log_categories` and
  `log_levels` list every category built and its level now;
  `SetLogLevels` (`category`, `level`) is refused for a name that is no
  log. The host puts it in `[logging.categories]`, applies `[logging]`
  through `apply_log_levels` and saves it with `config::save_log_level`.
- In a line only the level's word is coloured (owner, 2026-12-23, as
  HyperStack's log views do): error in `crit`, warning in `warn`, info in a
  blue — one for the dark theme and one for the light, not the accent,
  which can be any colour — and debug and trace in the dim text colour.
  `look::level_color` is the one place that says so.
- A section anywhere is a shaded card (owner, 2026-12-28, CR-0005): its title
  on a band 34 high, tinted with the accent and with an accent mark before it,
  and its controls under that on a shade halfway between the band and the
  window, so the three are told apart in both themes. On a page it is `form::card`, at most
  920 px wide; in the selected widget's pane, in a dialog and where a page is as
  wide as the window it is `form::section`, 12 inside. The pane itself has only
  a line around it and the window's own colour, so its cards stand out. No card
  is inside another, but for the pictures of the widget types.
- **Export Logs** runs on a `log-export` thread: `zenith_log::export_logs`
  writes `exports/logs-<stamp>.zip.part` (the `zip` crate, deflate, ADR-032)
  and renames it when whole; a second export in the same second is
  `…-2.zip`. Every line goes through `redact_line` — a public IPv4 or IPv6
  address becomes `<ip>` (private, loopback and link-local ones stay),
  `lat=`/`lon=` values and `latitude, longitude` pairs with two decimals or
  more are rounded to one, and a URL's `?query` becomes `?<redacted>` — and
  then the three folders become `<data>`, `<app>` and `<home>`. The page
  says where it went and opens `exports/`; it does not select the file.

## 5. Data

| Key | File | Default | Notes |
|---|---|---|---|
| `[settings_window] size`, `pos`, `maximized` | `config.toml` | 1100 × 720, centred | Written by the host on a `SetWindow` message when the window closes |
| `[appearance] background`, `opacity` | `config.toml` | `solid`, 1.0 | The defaults for every instance |
| `[appearance.fonts] settings`, `text`, `display`, `mono`, `dock`, `emoji`, `user_fonts_everywhere` | `config.toml` | `default`, colour, off | Font ids as DESIGN §13.2 |
| `background`, `background_image`, `opacity`, `[instance.fonts]` | `layout.toml`, per instance | unset (follow the defaults) | `background_image` is a path the user chose: absolute, dropped from exports unless included (DESIGN §6.6) |
| `size` | `layout.toml`, per instance | the definition's size | Already read and written; M2 makes the host honour it |
| `[instance.settings] beep` | `layout.toml`, Volume | `true` | |
| `[instance.settings] icons`, `icon_color` | `layout.toml`, every built-in widget but Wireframe and the scrollers | `true`, `accent` | FEAT-0058; a checkbox, and Icon Colour in the pane's Colours |
| `[instance.settings] analog_digital_top`, `digital_ring_top` | `layout.toml`, Clock | `analog`, `digital` | FEAT-0058; On Top, for the face of two parts it goes with |
| `[instance.settings] padding` | `layout.toml`, every widget but the Dock | the skin's own, 12 for most built-in ones | FEAT-0055; a slider, 0 to 32 px, with a button back to the skin's own ([skin-format.md](skin-format.md) §4.4) |
| `[instance.settings] date`, `numbers`, `marks`, `second_hand` | `layout.toml`, Clock | `true`, `false`, `true`, `true` | FEAT-0043; all but `date` are the Analog face's ([widgets.md](widgets.md) §5) |

The format numbers don't change: every key is new and optional, and an older
build ignores it with the unknown-key warning.

## 6. Threads and idle cost

- **Host:** two new threads. `settings-ipc` waits in `ConnectNamedPipe` or a
  read and costs nothing while no window is open; messages reach the UI
  thread through a bounded channel (64) and one `PostMessage`, as dirty marks
  do, and a full channel closes the connection (a client that floods is
  broken). `settings-ipc-out` writes what the UI thread queues (bounded, 64;
  a full queue drops the message with a log line), so a window that stops
  reading never freezes the widgets. Edits are applied on the UI thread.
  Snapshots are copied out on the UI thread after a present (the pixels are
  already there) only while subscribed, and written by the out thread; a
  slow reader means older snapshots are replaced, not queued.
- **With the window closed, the host's idle cost does not change** — M1's
  exit criterion 1 is measured again at the end of M2.
- **Settings process:** eframe in reactive mode — it repaints on input, on a
  message from the host and on a new log line, never on a timer. Its own
  threads: `settings-pipe` (read and reconnect), `font-list` (the scan and the
  previews), `log-tail` (one blocking read loop over the open files with a 250
  ms check for new data and rotation — the only polling, and only while the
  Logs page is open). Under 120 MB while open (DESIGN §14).
- **Backgrounds:** the wallpaper crop and its blur run on a worker thread and
  land in the static layer; idle cost is unchanged.

## 7. Permissions and privacy

- No network. Nothing leaves the machine; Export logs writes a file the user
  attaches themselves.
- The pipe is local, this user's only, and checked against squatting (§4.1).
- A background image and a crash report are files the user picks or Zenith
  wrote; nothing here lets a skin choose a file or launch anything.
- **Open report** and **Open folder** open a file or folder through the
  shell's default handler for that type, through `zenith-platform-win` — the
  path is always one under the data folder.

## 8. Failure and offline behaviour

| What fails | What the user sees | Logged |
|---|---|---|
| The host is not running or restarting | The status line, controls disabled, Logs still live | `activity` (settings) |
| An edit the host refuses (a Run value it can't write, an image that won't decode) | `Refused`'s reason beside the control, the control back to its old value | `error` (host) |
| A malformed frame | The connection drops and reconnects; the host carries on | `error` (host) |
| The installed-font scan fails | "Installed fonts could not be listed"; bundled fonts still offered | `render` (settings) |
| The wallpaper can't be read | The translucent panel, and the note beside Background | `render` (host), once |
| A crash report or log can't be read | Its row says so | `error` (settings) |
| Export fails (disk full, folder not writable) | A message naming the file and the reason; no half-written zip left | `error` (settings) |

## 9. Implementation notes

- **`zenith-settings`** (library, no Windows code): the pages, the shared
  controls, the client state machine, the log tail and filters, the export's
  redaction. Its Windows needs (the pipe client, the shell open, the font
  scan) come through `zenith-platform-win`, which the binary passes in, so
  clippy on Linux still checks it.
- **`zenith-core`**: the message types and their TOML encoding (`ipc`
  module, through `toml_edit`, which the crate already uses — no serde), the
  new config and layout keys, and `size` honoured in resolve.
- **`zenith-platform-win`**: the pipe server and client (`ipc`), the server's
  image check, the wallpaper crop (from the M0 `spike_wallcrop`), shell open,
  the identify flash.
- **`zenith-render`**: the background modes in the static layer, the blur and
  noise, a definition's minimum size and reflow at any size.
- **`zenith-log`**: the line parser the viewer filters with, and the
  redaction the export reuses.
- **`apps/zenith`**: the `--settings` role, the host's `settings-ipc` thread
  and message handling, the tray item and the hand-over change.
- **New dependencies**, each with its ADR before it lands: `eframe` / `egui`
  (ADR-009, accepted with its features when FEAT-0030 measures them —
  `default-features = false`, the `glow` backend unless measurement says
  otherwise), and a zip writer for Export logs (FEAT-0037).

## 10. Open questions

None open. Answered by the owner, 2026-12-20: resize is free width and height
with each widget reflowing; the Logs page tails the files; the pages built in
later milestones are listed with a note; image, acrylic and Mica backgrounds
are built in M2; the M2 exit criteria in ROADMAP.md.

## What is implemented (2026-12-21)

- CR-0002: at most `ipc::most_of` widgets of one type (5; 15 Wireframes, CR-0007), hidden
  ones counted. The gallery's **Add** and every **Duplicate** are disabled
  at the limit, with a hint saying why; the host checks again
  (`room_for`), and answers a request past the limit — the widget menu's
  Duplicate, or a window with an old state — with a tray notice and
  `Refused`, making nothing.

- FEAT-0037: §4.8 — the `log-tail` and `log-export` threads, the filters,
  `SetLogLevels`, `State`'s log levels and Export Logs. Found on the way:
  `[logging] redact` masks nothing in the log files themselves (BUG-0002);
  the export redacts whatever it is set to.

- FEAT-0036: §4.7 — `SetStartup`, `SetRecovery`, `State`'s `startup`
  (with `disabled_by_windows`) and `recovery`, `Refused` shown on the page,
  and the crash history. `show_cached_values` is honoured from here on: it
  was read from `config.toml` since M1 and never acted on.

- FEAT-0038 (in progress): §4.4's Backdrop — `ImportBackdrop`,
  `SetAppearance` `backdrop`, `State`'s `backdrop`, `backdrop_picture` and
  `backdrop_note`, the copy into `wallpapers/` (`apps/zenith` `backdrop::import`)
  and the crop of the picture (`zenith-platform-win::wallpaper::behind`).

- FEAT-0039 (in progress): §4.4's Text — `SetAppearance` `text-mode`,
  `text`, `label-mode`, `label` and the matching `State` fields,
  `Change::Text` and `Change::Label` (`text`, `label` in `layout.toml`),
  and `config::text_colours`, which the host turns into the `text` and
  `text_dim` tokens of each widget's theme.

- FEAT-0033 (in progress): §4.4 without the font pickers (§4.5,
  FEAT-0034) — `SetAppearance` (accent mode and colour, secondary mode,
  harmony and colour, background, opacity, theme) and the matching `State`
  fields, `config::save_appearance` (one write, keeping the rest of the
  file), the shared picker (`zenith-settings::color`), the Appearance page,
  and a widget's own secondary colour (`Change::Secondary`, `secondary` in
  `layout.toml`) beside its own accent on the Desktop panel. The theme set
  here moves the tray's Theme submenu, and the tray's moves the page.

- FEAT-0030: §4.1 — the process, the pipe, `Hello`, `Welcome`, `State`
  (theme and instances), `Refused`, `Focus` and `Exit`, and the pages listed.
- FEAT-0032 (in progress): §4.3 — the five modes, `background`,
  `background_image` and `opacity` per instance and in `[appearance]`, the
  `backdrop` thread, the wallpaper crop for every style, the picture's
  `cover` fit, opacity at present, a new crop when a move or resize ends, at
  a DPI change and when the wallpaper changes, and the row's Background,
  Choose Picture… and Opacity with the note under them. The tint with `bg`
  is at least 62 % for acrylic, 42 % for Mica and 50 % for a picture, and
  grows until the panel's average brightness (luma) is at most 48, 60 and
  48 of 255, so light text stays readable over a light wallpaper (seen,
  2026-12-20); over a dark one the base tint holds and Mica stays the
  lighter. Since FEAT-0038 the ceiling is reached by scaling brightness, not
  by more tint, so a panel keeps the colours behind it; over the user's own
  backdrop picture the base tint is 35 % for acrylic and 25 % for Mica.
  While My Picture is the backdrop the picture is also shown across the
  whole desktop, under the widgets and over the icons (DESIGN §5.1,
  ADR-022) — or behind the icons, with **In Front of Icons** or **Behind
  Icons** under the Backdrop row (`SetAppearance` `backdrop-behind-icons`,
  `State`'s `backdrop_behind_icons`, `[appearance] backdrop_behind_icons`;
  owner, 2026-12-22) — and the Desktop page draws the backdrop — the picture or
  Windows' wallpaper — under its monitors (owner, 2026-12-22).
- FEAT-0031: §4.2 without Background and Opacity (FEAT-0032) — `Subscribe`,
  `Unsubscribe`, `Place`, `Change`, snapshots through the host's pacer, the
  monitors and places in `State`, a minimum size per built-in widget, and
  the Desktop page. The page clamps a drag as the host does
  (`zenith-settings::place`); a move keeps the widget's size in DIPs, and
  snaps with `[snap]` from `State` unless Alt is held.
