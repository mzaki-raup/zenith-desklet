# UI and rendering rules

Two surfaces with one visual language:

- **Widgets** — every desktop widget and the dock, drawn by `zenith-render`
  (`tiny-skia` + `cosmic-text`) into per-widget windows owned by
  `zenith-platform-win`. Specs: [DESIGN §4](../../docs/DESIGN.md#4-core-data-model),
  [§5](../../docs/DESIGN.md#5-windows-platform-layer),
  [§7](../../docs/DESIGN.md#7-widget-catalogue),
  [§13](../../docs/DESIGN.md#13-visual-design--built-in-skin-zenith-nova).
- **The settings app** — egui, in its own process (`--settings`), crate
  `zenith-settings`. Spec: [DESIGN §9](../../docs/DESIGN.md#9-settings-application).

## Widgets are drawn only from their definition and their values

This rule keeps the settings preview honest.

- A widget instance is rendered from its **resolved definition** (type +
  instance overrides + theme tokens) and the **current values** of the keys it
  binds. The renderer never reads a provider, a setting file or the registry
  directly.
- The settings app's Desktop page shows **real snapshots streamed from the
  host** (DESIGN §9), not a second renderer. A style option the preview can't
  show is a design bug, not a preview limitation.
- Resolving a definition is one function, used by the host and by golden-image
  tests.

## Theme and colour

- **Every colour comes from a theme token** (`theme.accent`, `theme.text`,
  `theme.warn`, ...; DESIGN §4.4). A hard-coded colour in an element or a
  built-in widget is a finding.
- Accent modes — fixed, follow Windows, gradient, palette — must all work for
  every built-in widget. Look at each one with a light accent and a dark one.
- Thresholds (`warn_at`, `crit_at`) switch to the `warn` / `crit` tokens.
- Hover highlights; it never grows or moves a control. The dock's
  magnification is the one deliberate exception, and it moves neighbours
  smoothly, never jumps.

## Backgrounds

- Solid, transparent, image, acrylic and Mica (DESIGN §5.1). Every built-in
  widget must be readable on each, over a light and a dark wallpaper.
- Acrylic and Mica are a blurred crop of the wallpaper drawn by the renderer,
  on Windows 10 and 11 alike (ADR-021). When the crop fails they fall back to a
  translucent solid, logged in the `render` category and shown in settings,
  never silent.

## Redraw cost

- No continuous repaint. A widget renders on a value change or an animation
  frame; the frame clock runs only while an animation is active, capped at
  60 fps (30 in battery saver).
- The **static layer** (frame, labels, ticks, glow) is cached and rebuilt only
  on resize, theme or DPI change. The dynamic layer redraws only dirty
  elements' bounds.
- Glow is a cached blur of the static layer, never a per-frame blur.
- Text uses tabular numerals so digits don't jitter.
- The animation toggle, battery saver and the Windows "Show animations"
  setting all switch animations off; widgets must look complete without them.

## DPI, monitors and positioning

- Correct at **100% to 250%** scaling. Sizes are stored in DIPs; nothing that
  should scale is a raw pixel size.
- A widget's position is a monitor plus a percentage, so layouts survive a
  different screen. Handle `WM_DPICHANGED` when a widget crosses monitors, and
  bring widgets back onto a visible monitor when one disappears.
- The dock reserves space through the AppBar API only when that option is on.

## Text

- **Title Case** for button labels, menu and list items, setting names and page
  labels (minor words stay lowercase). **Sentence case** for tooltips, hints,
  placeholders, dialog bodies, empty states and validation messages.
- Never format a date, time or number by hand in more than one place: one
  formatter, used by every widget and the settings app.
- Text sizes to its content. User data that can be any length (a feed title, a
  log line, a file path) truncates with an ellipsis; the app's own labels never
  do while there is room.
- Arabic text (prayer names, Hijri date) shapes and lays out right-to-left
  correctly through `cosmic-text`.

## Fonts

[DESIGN §13.2](../../docs/DESIGN.md#132-fonts) is the spec.

- Text is drawn from a **font role** (Settings, Widget text, Widget display,
  Widget mono, Dock labels, Emoji), resolved through the precedence in §13.2.
  A family name hard-coded in a widget or a page is a finding — use the role
  or the theme token.
- Font ids are `default`, `bundled:<id>`, `skin:<file>` or
  `system:<Family Name>`. A missing `system:` font falls back to the role's
  default with a visible notice and one `render` log line, never silently and
  never with blank text.
- Installed fonts are listed on a worker thread and loaded only when used.
  Never load every installed font, and never block a frame on a font scan.
- Every widget must stay readable with each bundled font and with a wide
  installed font (for example Segoe UI Variable at a large size): nothing
  clipped, numbers still aligned.

## The settings app

- One window, the pages in DESIGN §9. Every page and every control works in
  the dark and light theme.
- Every row with more than one control lines them up on **one middle line**:
  set the field height before the row opens (egui fixes a horizontal row's
  height when it opens).
- The right control for the value: a checkbox for on/off, a dropdown for a
  fixed set, a slider or drag value for a number in a range, the shared colour
  picker for a colour, a searchable list for a long list (cities, Event Log
  channels, icon packs), the file picker for a file.
- Every list and every fetch has an **empty**, a **loading** and an **error**
  state, and each says something. Stale or offline data is marked.
- Never parse, lay out, decode or compile a regex inside `ui()` without
  caching.

### The settings layout standard

Taken from HyperStack's UI rules (CR-0004). `zenith-settings/src/form.rs` is
the one place that holds the numbers and the pieces; a page that lays out a
row, a button or a table by hand, or writes one of these numbers itself, is a
finding.

- **Inputs are one height** (`form::FIELD_HEIGHT`, 32), set in the window's
  style by `form::style`. A text box is `form::line_edit`, a slider
  `form::slider`, a number field `form::number`; both take the wheel. A
  dropdown's list begins with `form::drag_list` and goes from A to Z
  through `form::a_to_z`, Default on top. Hover never grows a control.
- **Gaps come from the constants:** `ROW_GAP` (10) between rows,
  `BUTTON_GAP` (8) between controls on a row, `OPTION_GAP` (18) between
  the options of one setting, `PANE_GAP` (8) between a block and the next,
  `CARD_GAP` (12) between cards. No bare `add_space(6.0)`.
- **What scrolls goes through `form::scroll`** (or `form::dragged` for a list
  drawn by rows), so its content can be dragged with the mouse. No bare
  `ScrollArea::show`, except round a text box.
- **A form is `form::field_grid`:** `form::label` then the control, then
  `end_row`; `form::sub_label` for a setting that depends on the one above;
  `form::control_row` for a checkbox; `form::row_hint` for the hint under a
  row; `form::options` for a row of radios. A control taller than a field
  (the colour wheel) is a `form::tall_row`.
- **A section is `form::card`** on a page and `form::section` in a pane, a
  dialog or a page as wide as the window: a shaded card with its title on a
  band (CR-0005). Never a card inside a card.
- **A button is `form::button(icon, label)`** — every one the same size with
  a glyph from `form::icon` and a Title Case label; `form::danger_button`
  for the one that removes or destroys. A table row's actions are
  `form::icon_button`s with a tooltip, disabled rather than hidden.
- **A list of things with the same fields is `form::table`:** the accent
  header band, striped rows, cells on one middle line, one column that
  takes the spare width, and the empty state as its last argument. A row
  that holds a control is `INPUT_ROW_HEIGHT` high.
- A log view's rows are a line of text high: set `interact_size.y` to the
  row height inside it, because `ui.horizontal` opens at the field height.

## Icons and glyphs

Verify a glyph by looking at it on screen. A codepoint being present in a font
does not mean it draws what you expect — say "unverified" rather than assuming.

## Checking a screen

Tests are not enough. Run the app on a scratch data folder and look:

```bash
cargo run -p zenith -- --data-dir ./tmp-data
```

Every item below must hold before a widget or a page is reported done. Write
what you actually checked in the ledger item's **App** box.

1. **Backgrounds.** Solid, transparent, acrylic and Mica (where the OS has it),
   over a light and a dark wallpaper.
2. **Accent.** Two accent colours and "follow Windows"; no hard-coded colour
   shows through.
3. **Values.** Normal, warn and crit thresholds; "unavailable"; the longest
   realistic text.
4. **DPI.** 100%, 150% and 200% at least. Nothing clipped or blurry.
5. **Monitors.** Dragged to a second monitor with a different scale, if there
   is one; otherwise say the check was not made.
6. **Idle cost.** Task Manager shows ~0 % CPU when values aren't changing.
7. **Preview equals the real thing.** Change a style in Settings and compare
   the preview with the desktop.
8. **Interaction.** Drag, lock, click-through, the context menu, and (for the
   dock) magnification, launch, reorder and drag-out.
9. **Glyphs.** Every new glyph seen on screen, not assumed.
