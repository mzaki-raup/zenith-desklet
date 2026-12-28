# Skins hold the look

> **Status:** being built (CR-0003, M3) · **Design:** [DESIGN §6](../DESIGN.md#6-skins-plugins-and-packages), [§8.2](../DESIGN.md#82-layout), [§9](../DESIGN.md#9-settings-application) · **Format:** [skin-format.md](skin-format.md) · **Decision:** ADR-035 · **Exit criterion:** ROADMAP M3, 5

## 1. Purpose

Everything that makes the desktop look the way it does — the colours, the
fonts, the backdrop, which widgets are placed and where, and each widget's
own style — belongs to a **skin**. One skin is current. A change made in
Settings or on the desktop is saved to it. A skin is made from scratch or by
duplicating another, renamed and deleted, and the one that comes with Zenith
can always be gone back to.

This changes where M2's settings are kept, not what they do.

## 2. User stories

- I change the accent while Zenith Nova is current. Zenith makes my own
  skin, "Zenith Nova (Custom)", and from then on my changes are saved there.
- I duplicate my skin, try other colours and another arrangement, and switch
  between the two. Each comes back whole.
- I switch to another skin and keep my widgets where they are, taking only
  its colours and fonts.
- I delete a skin I no longer want. Zenith Nova itself has no Delete.
- After an update I still have my skin, and Zenith Nova is the new one.

## 3. Surfaces

- **Settings → Skins**, a new page: the skins in a table with the current
  one marked, and New Skin, Duplicate, Rename, Make Current and Delete.
- **Settings → Appearance** and the Desktop and Widgets pages edit the
  current skin. Appearance names it at the top, and while a read-only skin
  is current says that a change is saved to a copy.
- **The tray menu:** nothing new.
- **Files:** `skins/<id>/look.toml` and `skins/<id>/layout.toml`;
  `[skin] current` in `config.toml`.

## 4. Behaviour

### 4.1 What is the skin's and what is the app's

| The skin's (in `skins/<id>/`) | The app's (in `config.toml`) |
|---|---|
| Accent mode and colour; secondary mode, harmony and colour; text and label modes and colours; the look of widgets' icons | Start with Windows, start delay, restore session, cached values (`[startup]`) |
| Default background and opacity | `[recovery]`, `[logging]`, the privacy switches |
| Backdrop: kind, picture, behind icons, area | Snapping (`[snap]`) |
| Fonts for widget text, display, mono and dock labels; the emoji style | The Settings window's and the menus' theme (`[appearance] theme`), the Settings font role |
| The layout: each placed widget, its place, size, lock, click-through, z-order, visibility and name | The animation switch (`[appearance] animations`) |
| Each widget's own style: accent, secondary, text, label, outline, background, opacity, fonts, and its settings (a clock's face) | Which skin is current (`[skin] current`) |
| Its own widget files (`widgets/*.widget.toml`), if it has any | |

`use_my_fonts_in_every_skin` stays in `config.toml` with its meaning
unchanged until §10's question is answered.

### 4.2 The skins there are

- **Zenith Nova** is inside the exe, with its look (the defaults) and its
  starting layout. It is read-only.
- **A skin of the user's** is a folder under `skins/` that Zenith made (New,
  Duplicate, or the copy of §4.3) or that the user wrote by hand.
- **An imported skin** (FEAT-0048) carries `imported = true` in its
  `skin.toml` and is read-only like Zenith Nova.

The seven built-in widget types belong to the app, not to a skin: every
skin's layout can place them, a copy of a skin does not copy their files,
and an update to Zenith improves them in every skin (owner, 2026-12-25). A
skin's own widget files are its own types (`<skin>/<widget>`) and are
copied with it. A layout may also place a type from another skin; if that
skin is deleted, the instance shows the Missing Widget panel.

### 4.3 A change while a read-only skin is current

The first change to the look or the layout while Zenith Nova or an imported
skin is current makes a copy named "<Name> (Custom)", makes it current, and
applies the change to it. Dragging a widget is such a change. One `skin`
info line and one notification say so, once. If "<Name> (Custom)" exists
already, the copy is "<Name> (Custom 2)" and so on: a skin of the user's
is never written over by a copy.

### 4.4 Saving

A change is saved to the current skin's `look.toml` or `layout.toml` by the
save thread, newest only, written beside the file and renamed over it, as
today. Nothing of the look is written to `config.toml` any more.

### 4.5 Making a skin current

Make Current asks one question with three answers: **Use Its Layout**,
**Keep My Layout**, Cancel.

- **Use Its Layout:** the desktop becomes that skin's: its widgets where it
  has them, its look.
- **Keep My Layout:** the widgets stay as they are, with their own styles,
  and take the new skin's look. If the skin is the user's, its layout is
  replaced by the present one. If it is read-only, a "(Custom)" copy is
  made with its look and the present layout (numbered when one is there
  already, never written over), and that copy becomes current.

The switch is saved (`[skin] current`) and survives a restart.

### 4.6 New, Duplicate, Rename, Delete

- **New Skin** asks for a name and makes a skin with Zenith Nova's look and
  no widgets placed (owner, 2026-12-25). It is not made current.
- **Duplicate** copies a skin's look, layout and own widget files under
  "<Name> Copy". A duplicate of a read-only skin is the user's.
- **Rename** changes the name shown. The folder (the id) stays, so layouts
  that name its types keep working.
- **Delete** asks first, No by default, and names the skin. It is disabled
  for Zenith Nova. Deleting the current skin makes Zenith Nova current
  first. The folder is removed; there is no undo.

A name is 1 to 40 characters. The id is made from it (lower case, `-` for
anything else), with `-2`, `-3` when taken.

### 4.7 The first run of this version

Once, when `config.toml` has no `[skin] current`:

- If there is a `layout.toml`, or `[appearance]` or `[fonts]` hold anything
  of the skin's: `config.toml` and `layout.toml` are copied to
  `session/before-skins/`, a skin "Zenith Nova (Custom)" is made from them,
  it becomes current, the skin's keys leave `config.toml`, and the
  top-level `layout.toml` is removed.
- Otherwise Zenith Nova is current.

Run again, it finds `[skin] current` and does nothing. The copy is in
`session/before-skins/` rather than `session/last-good/`, which the next
run that stays up overwrites.

### 4.8 Hot reload

`look.toml` and `layout.toml` are not hot-reloaded: Zenith writes them at
every change. A hand edit is read when the skin is next made current or at
the next start. A skin's `skin.toml` and widget files reload as before
([hot-reload.md](hot-reload.md)); a new or removed skin folder updates the
Skins page.

### 4.9 Export

An export of a skin leaves out, or asks about, what is personal: the
backdrop picture, a tailed log file's path, dock items (DESIGN §6.6). Built
with the pack export (FEAT-0048): [packs.md](packs.md) §4.2.

## 5. Data

```
skins/<id>/
├── skin.toml        # [skin] format, id, name, ...; imported = true for a pack's
├── look.toml        # [appearance] and [fonts], the skin's keys of §4.1
├── layout.toml      # the format layout.toml has today
└── widgets/         # its own widget files, if any
```

`config.toml` gains `[skin] current = "<id>"`. `look.toml` and the skin's
`layout.toml` are read by the code that reads `config.toml` and
`layout.toml` today; an unknown key warns, a wrong value takes its default
with a warning, a malformed file is an error with the file and the line.
The backdrop picture stays in `wallpapers/`, named by the look.

The pipe gains the list of skins in the state the host sends (id, name,
kind, current, the first error of its files) and one message for each
action of §4.5 and §4.6.

## 6. Threads and idle cost

No new thread. Reading a skin's look and layout when it is made current
happens on the `skins` worker and comes back through the message the
settings pipe uses; the UI thread swaps the widgets. Copying and deleting a
folder happen on that worker too. Nothing here runs while nothing changes.

## 7. Permissions and privacy

- Every path is `skins/<id>/...` with an id that passes the format's id
  rule; Delete and Duplicate never leave `skins/`, and a test proves where
  each lands.
- A skin's layout may hold absolute paths the user chose (a background
  image, later a log file or a dock item). They are the reason for §4.9.
- Read-only is a rule of Zenith's, not a file attribute.

## 8. Failure

- The current skin's folder is gone or its `look.toml` or `layout.toml`
  does not read: Zenith Nova is shown, a notification and a `skin` error
  name the file and the line, and `[skin] current` is left as it is, so
  mending the file brings the skin back at the next start.
- A copy or a delete that fails says why on the Skins page and changes
  nothing else.
- A save that fails is logged under `error`, as today. A `look.toml` or
  `layout.toml` that does not read is never written over: the save says
  so and leaves the file for the user to mend.

## 9. Implementation notes

- Three steps, each with its gate and commit: (1) storage — the current
  skin, its look and layout files, the first-run move, the copy on first
  change; (2) the Skins page and switching; (3) the app check and docs.
- `zenith-core` keeps the config and layout model; the split of
  `[appearance]` and `[fonts]` into the skin's part and the app's is made
  there, so the settings app and the host share it.
- Tests: the split; the move, run twice; a change saved to the current skin
  and to no other; Delete refused for Zenith Nova; a skin folder that fails
  to read falls back with a message; where Duplicate and Delete land.

## 10. Open questions

1. `use_my_fonts_in_every_skin`: with the fonts in the skin, should it go,
   or stay as "my fonts win over an imported skin's"?
2. Should a hand-written skin folder with no `look.toml` (today's `example`)
   be listed as a skin to make current, or only as a source of widgets?
   This spec lists it, with Zenith Nova's look and no layout.

## What is implemented (2026-12-25)

- **Done, step 1 (storage):** `[skin] current` in `config.toml`; the split
  of `[appearance]` and `[fonts]` into the skin's part and the app's
  (`zenith_core::config`: `Loaded::with_look`, `save_look_appearance`,
  `save_look_fonts`, `save_app_fonts`, `remove_look`); `zenith_skin::store`
  with `make`, `make_custom` and the first-run move `migrate`; the host
  reading the current skin's `look.toml` and `layout.toml` at start and its
  save thread writing them, making the "(Custom)" copy of Zenith Nova at
  the first change; a hand edit of `config.toml` no longer touching the
  look; the watcher ignoring the look and layout files Zenith writes.
- **Done, step 2 (the Skins page and switching):** the skins in the pipe's
  state (`State.skins`) and `Message::Skin` with the five asks;
  `zenith_skin::store` with `new_skin`, `duplicate`, `rename` and `delete`;
  the host doing each ask on its save thread, after what is waiting to be
  saved has gone to the old skin, and switching on the UI thread from what
  that thread read (§4.5); a refusal shown on the page. The page is a table
  — Name (the current skin's in bold), Kind (Built-In or Yours), the row's
  actions in the order Duplicate, Rename, Delete, Make Current, and a
  last column that says Current on the skin that is loaded (the order and
  the last column are the owner's, 2026-12-25) — with New Skin under it.
  Appearance names the skin its changes are saved to.
- **Done:** `--self-test` reads the current skin's `look.toml` and
  `layout.toml` when the skin is the user's: a file that does not read
  fails it, a skin that is gone passes with a warning, as the app shows the
  built-in skin then.
- **Done (2026-12-26, FEAT-0048):** an imported skin is read-only and its
  first change makes a full copy; export leaves out what is personal
  unless ticked ([packs.md](packs.md) §4.2, §4.5).
