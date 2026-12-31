# Spec — Packs (`.zdpack` export and import)

**Status:** built · **Last updated:** 2026-12-26 · **Source:** docs/DESIGN.md §6.5, §6.6 · **ADR:** ADR-037
**Owner crates:** `zenith-skin` (the format, export, the checks, extraction), `apps/zenith` (the worker, the files' places), `zenith-settings` (the page and the review dialog) · **Milestone:** M3 · **Item:** FEAT-0048

## 1. Purpose

A pack is one `.zdpack` file that carries a skin, a skin with its layout, or
a backup of everything the user set. Export writes one; import reads one
somebody else may have made, so **every pack is hostile until checked**
(DESIGN §6.5, `.claude/rules/security.md`). A pack is not a way to install
code, fonts from Windows, or approvals.

## 2. User stories

- As a skin author, I export my skin as one file and share it.
- As a customiser, I export "my desktop" (the skin with where my widgets
  are) and import it on another PC with other monitors.
- As a user, I back up all my settings and restore them later.
- As someone importing a stranger's pack, I see what it is, what it asks
  for and every file in it before anything is written.

## 3. Surfaces

**Settings → Import / Export** (the page DESIGN §9 names), built from
`form::` pieces:

- **Export** card: What to Export (`form::options`: Skin Only, Skin + My
  Layout, All Settings); Skin (a dropdown of the skins, disabled for All
  Settings; Zenith Nova is not offered, having nothing of the user's);
  Include the Backdrop Picture (checkbox; off, and on for All Settings);
  Include Paths Outside the Data Folder and Coordinates (checkbox, off); **Export**. The
  status line says where the file went, and `exports/` opens in Explorer.
- **Import** card: **Choose Pack…** opens Windows' file dialog (the host's,
  as for a picture). While the pack is checked the card says so and offers
  Cancel. Then the **review dialog** (§4.4).

No tray item, no widget.

## 4. Behaviour

### 4.1 The file

A zip, deflate or stored, no encryption:

```
manifest.toml
skins/<id>/skin.toml            # at least one skin
skins/<id>/look.toml
skins/<id>/layout.toml          # kinds skin-layout and settings
skins/<id>/widgets/…  scripts/…  assets/…
consoles/<name>.toml   # a collection a Console Runner of these skins plays
config.toml                     # kind settings only
wallpapers/<file>               # backdrop pictures a look in the pack names
```

```toml
# manifest.toml
[pack]
format  = 1
kind    = "skin"                # skin | skin-layout | settings
app     = "0.0.0"               # the version that wrote it
created = "2026-12-26 14:03"    # local time, for the reader only
```

Nothing else may be in it: an entry outside these places refuses the pack.
There is no hash in the manifest: a hash inside the file it covers proves
nothing about who made it, and the zip's own CRC of each entry catches
damage (ADR-037; DESIGN §6.6 said `sha256`).

`format` is 1. A higher one is refused with "made by a newer version"; a
lower one would be migrated forward, and there is none yet.

### 4.2 Export

Done by Zenith's save thread (§6); the file is written to
`ZenithDeskletData/exports/<name>-<stamp>.zdpack` (owner, 2026-12-26) as
`.part` and renamed when whole, numbered if the name is taken.

| Kind | Carries |
|---|---|
| **Skin Only** | One skin's `skin.toml`, `look.toml`, `widgets/`, `scripts/`, `assets/` |
| **Skin + My Layout** | The same, and its `layout.toml` |
| **All Settings** | Every skin of the user's as above with its layout, and `config.toml` |

What is left out, always:

- `approvals.toml`, `session/`, `logs/`, `crash/`, `cache/`, `exports/`.
- Any font file from Windows: a `system:<Family>` font is a name in
  `look.toml`, never a file. A skin's own `assets/fonts/` goes with it.
- Files that are not regular files, and files that import would refuse
  (§4.3): the export says which it left out.

What is left out unless ticked:

- **The backdrop picture.** Unticked, `backdrop_picture` is removed from the
  pack's `look.toml` and the picture stays home. Ticked, the picture goes
  into `wallpapers/`.
- **Paths outside the data folder** (an instance's `background_image`
  today; a dock item and a tailed log file). Unticked, the
  key is removed from the pack's `layout.toml`. Ticked, the path's text
  stays; the file it names is never copied.
- **Coordinates** (FEAT-0092). With the same box: unticked, every setting of
  an instance whose text is a place on the earth is removed, whatever its
  name, since it may be where the user lives, and with it the instance's
  `place_name`, what that place is called (FEAT-0103). A backup's `config.toml`
  goes without `[privacy] manual_location` for the same reason (FEAT-0102).

A skin written into a pack has `imported` removed from its `skin.toml`: the
importer decides that, not the pack.

### 4.3 The checks, before anything is written

The pack is opened read-only and checked, in this order, refusing the whole
pack at the first failure with a message naming the entry. The Settings
window makes the checks for the review (§4.4), and Zenith makes them again
on the file as it is when Import is pressed:

| Check | Limit |
|---|---|
| The pack file | ≤ 64 MiB |
| Entries | ≤ 2,000 |
| One entry, as the zip declares it | ≤ 20 MiB (`manifest.toml` and any `.toml`: ≤ 256 KiB) |
| All entries together, as declared | ≤ 256 MiB |
| Encryption, a compression other than deflate or stored, a link entry | refused |

Every entry's name must:

- use `/` only (a `\` refuses it), not start with `/`, hold no `:`, no
  control character, no empty, `.` or `..` part, no part ending in a dot or
  a space, at most 8 parts and 200 characters;
- have no part whose name before the first dot is a Windows device name
  (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`), in any case;
- not repeat another entry's name, compared without case;
- sit in one of §4.1's places, with `<id>` a valid skin id
  (`skin-format.md`) that is not `zenith-nova`, and a `wallpapers/` entry
  directly in that folder;
- end in an extension a skin uses: `toml`, `rhai`, `txt`, `md`, `png`,
  `jpg`, `jpeg`, `ttf`, `otf`, `ttc`. A pack carries nothing else, so never
  a program.

A directory entry is skipped; folders come from the files' names.

Then `manifest.toml` and each skin's `skin.toml` are read (through the
skin loader, by line). A pack with no skin, a kind that does not match
what is in it (a `config.toml` in a skin pack), or a `skin.toml` whose id
is not its folder's name is refused.

The declared sizes are not trusted when extracting: each entry is read
through a counter that stops at its limit, and the total likewise.

### 4.4 The review dialog

Shown from what §4.3 read; nothing has been written yet.

- **What it is:** the kind in words, the version that made it and when.
- **Skins:** each one's name and id, and "You have a skin with this id.
  Replacing it takes back what you allowed it." where so.
- **What it asks for:** per skin, the asks of
  [scripts-and-permissions.md](scripts-and-permissions.md) (its scripts,
  each host, each sensitive provider), read-only, with "Everything stays
  off until you allow it under Skins, Permissions" (owner, 2026-12-26).
  Importing never grants anything.
- **Files:** every entry and its size, in a scrolling `form::table`.
- **The choice:**
  - A skin pack, when a skin with the same id exists: **Replace** or
    **Keep Both** (owner, 2026-12-26). Replace moves the present folder to
    `session/before-import/` (emptied at the next import) and puts the
    pack's in its place. Keep Both imports it under a numbered id and
    "<Name> 2". With no such skin there is nothing to choose.
  - A settings pack: **Merge** or **Replace** (owner, 2026-12-26). Merge
    adds its skins (numbered where the id is taken) and pictures, and
    leaves `config.toml` and the current skin alone. Replace also takes
    its `config.toml`, so its current skin, after copying the present
    `config.toml` and every skin it replaces to `session/before-import/`.
    Skins the pack does not have are left as they are.
- **Import** and **Cancel**, Cancel first.

### 4.5 Extraction

On the save thread, into `session/import/` (emptied first), never straight
into `skins/`: the watcher would read a half-written skin. Each file is
created new under that folder from its checked name; the worker looks at a
cancel flag between entries and between blocks. When all are written:

1. Each skin is read with the skin loader. One whose `skin.toml` does not
   load refuses the import; a widget file with errors does not (it shows as
   it would for any skin).
2. A skin from a skin pack gets `imported = true` in its `skin.toml`, so it
   is read-only (CR-0003, `skins-hold-the-look.md` §4.2). A settings pack's
   skins keep what they had.
   Its layout loses what Windows would look for on another computer before
   the user was asked anything: a Dock item or a widget's
   `background_image` whose path starts with two slashes of either kind
   (looking there signs in with the user's name). Of each widget type the
   first five stay, as many as the user can add. Each has a notice
   (BUG-0008).
3. Pictures go to `wallpapers/` if the look that names them is imported:
   under their own name when it is free or the bytes are the same,
   otherwise numbered, with that look's `backdrop_picture` rewritten. Each
   is checked by magic bytes first (PNG or JPEG); one that is neither is
   left out with a notice and the look's key removed.
4. Folders are renamed into `skins/` one by one, and for Replace
   `config.toml` last. Hot reload picks them up; nothing restarts.

Cancel, or a failure at any step before 4, removes `session/import/` and
leaves the data folder as it was. A failure during step 4 says which skins
arrived and which did not.

An import never changes which skin is current, except a settings pack's
Replace: its `config.toml` names the current skin, which is read and
shown, and the rest of that file is applied as a hand edit to it is
([hot-reload.md](hot-reload.md)). When the skin that is current is itself
replaced, it is read again and shown. The result says what arrived and
that Skins is where to make one current.

An imported skin that is current is read from its folder and never written
there; the first change makes "<Name> (Custom)", a copy with everything
the skin has (its scripts and assets too, each naming the copy), which
becomes current. The copy has no approvals: its scripts wait for the user
again. Duplicate makes the same full copy.

### 4.6 Positions on other monitors

A layout stores each widget as a monitor and a percentage (DESIGN §4), and
loading one already brings a widget whose monitor is missing onto one that
is there. A pack carries `layout.toml` as it is, so an imported layout goes
through the same code when its skin is made current. This item adds the
test, not a second mapping.

## 5. Data

- `exports/*.zdpack` written; `session/import/` and `session/before-import/`
  used and emptied as said.
- `skin.toml` gains `[skin] imported = true` (set only by import).
- `manifest.toml`'s `format = 1` is the pack format's version.
- No new `config.toml` key.

## 6. Threads and idle cost

No new thread in the host: an export and an import are done by the **save
thread**, after whatever it still had to write, so no save of the look or
the layout runs while a pack is moved in. Saves wait meanwhile; only the
newest of each is kept, as always. Its bounded channel refuses an ask while
it is full ("Try again in a moment"). Cancel raises a flag the save thread
looks at between files and blocks. The check for the review runs in the
settings process on a `pack-check` thread, which only reads. Nothing runs
when nothing is asked, and neither UI thread waits for the disk.

## 7. Permissions and privacy

- A pack never carries approvals. A skin that is replaced loses what it was
  allowed (owner, 2026-12-28): it is taken out of `approvals.toml`, and out
  of the running Zenith, before the first file of the new one is in place.
  So a pack with the id of a skin the user trusts runs nothing until it is
  allowed itself.
- The personal parts are §4.2's two checkboxes, off by default.
- Messages and the `skin` log name entries and paths relative to the data
  folder.

## 8. Failure

| What | The user sees | Log |
|---|---|---|
| The file is not a zip, is damaged, or fails a check | "This pack was not imported: <reason, naming the entry>" on the page | `skin`, warn |
| A newer `format` | "This pack was made by a newer version of Zenith Desklet" | `skin`, warn |
| Disk full or a file cannot be written | The reason; `session/import/` removed | `error` |
| Cancel | "Import cancelled. Nothing was changed" | `skin`, info |
| Export cannot write | The reason; no `.part` left | `error` |

Never a panic: every read of the pack is bounded and every error is a
message.

## 9. Implementation notes

- `zenith-skin`: `pack.rs` — `export`, `inspect` (the checks; returns the
  review), `extract`; the name check is one function with its own tests.
  Uses the `zip` crate already in the tree (ADR-032), now also to read
  (ADR-037). No Windows code: the device-name rule is text.
- `apps/zenith`: the save thread's `pack_ask`, which reads a replaced
  current skin again; the file dialog through
  `zenith-platform-win::dialog` (`pick_pack`), opened by the settings
  process as for a picture.
- `zenith-core::ipc`: `Pack` (export, import, cancel) and `PackDone`,
  hand-encoded like the rest. The review does not cross the pipe: a
  message is at most 64 KiB and a pack may list 2,000 files.
- `zenith-settings`: `packs.rs`, the page and the dialog.
- FEAT-0049 fuzzes `inspect` and `import` (ADR-038): changed packs and
  packs built with hostile names, each held to §4.3 and §4.5.

## 10. Open questions

1. Should Replace of a skin also be offered when the skin being replaced is
   the user's own and not imported? As written it is: Replace is the
   user's choice each time, and the old one is in `session/before-import/`.
2. Should an export of Zenith Nova itself be possible (to share the
   built-in look as a starting point)? As written it is not offered.

## What is implemented

All of it (2026-12-26, FEAT-0048), none of it seen on screen by anyone:
the owner said to take the app check as passed.

- **`zenith-skin`, `pack.rs`:** `export`, `inspect`, `import` and the name
  check, with tests for a path out of the folder, device names, an entry
  too large, a pack of the wrong shape, a round trip into a fresh folder
  with the layout placed on one monitor where it had two, what is personal
  left out or kept as ticked, a cancelled import, Replace and Keep Both, a
  backup's Merge and Replace, and approvals never carried.
- **`store.rs`:** `imported` in `skin.toml`; a full copy of a skin
  (scripts, assets, its id rewritten where its files name it) for
  Duplicate, for "(Custom)" of an imported skin and for Keep Both.
- **The host:** the save thread exports and imports, reads a replaced
  current skin again, and keeps an imported skin unwritten.
- **Settings:** the Import / Export page, Choose Pack…, the review dialog;
  the Skins page says Imported, and lets an imported skin be deleted but
  not renamed.

Not tested: an entry whose real size is larger than the pack declares. The
extraction counts the bytes itself and stops at the limit; no test builds
such a zip by hand. The fuzzing (FEAT-0049) overwrites the sizes a zip
declares among its changes and found nothing in 23,755 packs.

Known and left as it was: there is one backdrop picture file at a time in
`wallpapers/` (choosing a new one removes the one before), so two skins
cannot each keep their own picture yet, and a pack's picture is the one
its look names.
