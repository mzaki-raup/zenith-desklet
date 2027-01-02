# The updater

**Status:** being built (FEAT-0108, M4). Tried against a local signed test
release; real releases stay switched off until FEAT-0014.

**Governs:** `zenith-supervisor::update` (what is trusted and how the exe is
swapped), `zenith-providers::update` (what is asked of the forge),
`apps/zenith/src/update.rs` and `supervise.rs` (the wiring), the Updates page
of Settings. [DESIGN §10](../DESIGN.md#10-updater) is the outline; the assets
are [ci-cd-and-releases.md](ci-cd-and-releases.md) §6.

## 1. What it is

A copy of Zenith built by the release pipeline can replace its own exe with a
newer one from the forge it came from, after checking that the project's key
signed it. Nothing is installed without the user's click. A new version that
does not run is taken back by itself.

A copy that was not built by the pipeline (a developer's build) has no forge
in it and never asks: the Updates page says so.

## 2. Where it asks

The release build bakes the forge's repository address into the exe
(`ZENITH_RELEASE_REPO`, read with `option_env!`), with the marker
`[zenith-update-source=<url>]` that `scripts/verify-release.ps1` looks for.
From it:

| Forge | The newest release | With betas |
|---|---|---|
| GitHub (`https://github.com/<owner>/<repo>`) | `https://api.github.com/repos/<owner>/<repo>/releases/latest` | `…/releases?per_page=5` |
| Forgejo (`https://<host>/<owner>/<repo>`) | `https://<host>/api/v1/repos/<owner>/<repo>/releases/latest` | `…/releases?limit=5` |

Both answer JSON with `assets[].name` and `assets[].browser_download_url`.
Of a list, the first entry that is no draft is taken. The assets
`latest.json` and `latest.json.minisig` are then fetched from those links,
which must begin with the baked address.

Every request goes through the fetcher (network.md): HTTPS only, a timeout,
`ZenithDesklet/<version>` as the user agent, one line in `fetch.log` with the
host alone. The asker is `update`, **Update Check** in Data & Privacy, with
its own switch; with it off, or the network off, nothing is asked and the
page says why. Limits: 256 KiB for the forge's answer, 64 KiB for the
manifest, 4 KiB for the signature, 256 MiB for the exe.

## 3. When it asks

`[update]` in `config.toml`:

| Key | Values | Default |
|---|---|---|
| `check` | `never`, `startup`, `daily`, `weekly` | `weekly` |
| `channel` | `stable`, `beta` | `stable` |

A check is due a minute after the host starts (`startup`), or when the last
one is a day or a week old; a host that stays up looks at the clock once an
hour, on a timer of the UI thread's control window, and a check itself runs on its own thread,
`update`, one a check, never two at once. When it was last asked is kept in
`update/checked.txt`. **Check Now** on the Updates page and **Check for
Updates** in the tray menu ask at once, whatever `check` says; the tray's
check always says what it found in a notification.

A check only finds out. What it found is shown on the Updates page and, for
a newer version, in one tray notification a version.

## 4. What is trusted

1. The signature over `latest.json` is checked with the public key compiled
   into the exe (`keys/minisign.pub`) **before** the manifest is read. A
   wrong signature, or one by another key, ends the check: "the release is
   not signed by Zenith's key".
2. The manifest: `schema` 1, `product` `ZenithDesklet`, a `version` and a
   `min_supported_version` that are versions, a `channel`, and the asset
   `windows-x64` with an address under the baked one, a size from 1 byte to
   256 MiB and a SHA-256 of 64 hex digits. Anything else ends the check.
3. The offer:

| The manifest's version | Result |
|---|---|
| Not newer than this exe | Up to date |
| Newer, but this exe is older than `min_supported_version` | "Download it by hand", with the release's page |
| Newer, and it was rolled back here before (`update/failed.txt`) | Not offered; the page says so |
| A beta while `channel = "stable"` | Up to date |
| Newer | Offered |

4. **Install and Restart** downloads the exe. Its size and SHA-256 must be
   the manifest's, or it is refused and nothing is kept. Then it is written
   as `update/ZenithDesklet-<version>.exe` with `update/staged.txt` (version,
   size, hash) beside it.

The release's notes are not shown in the app: the page links to the
release's page (`notes_url`, under the baked address), opened in the browser.

## 5. The swap

1. The host saves the session, tells the supervisor "update" over the
   heartbeat pipe, and exits.
2. The supervisor hashes the staged file once more. Then it renames
   `ZenithDesklet.exe` to `ZenithDesklet.exe.old` and moves the staged file
   into place (a copy and a rename when the data folder is on another
   drive). If the second step fails the old exe is put back and the host is
   started again.
3. It starts the new exe with `--post-update` (and `--data-dir` as it was
   given) and exits. The new supervisor waits up to 15 s for the old one to
   let go of the single-instance mutex.
4. While `ZenithDesklet.exe.old` exists the new version is **on trial**.
   Once its host has run for 30 s and sent a heartbeat, `.old` is deleted
   and the trial is over.

## 6. Rollback

On trial, a host that hangs (no heartbeat for `hang_timeout`), or that ends
`max_restarts` times inside `crash_window`, is not given safe mode: the
supervisor renames its own exe to `ZenithDesklet.exe.bad`, renames `.old`
back, writes the version to `update/failed.txt`, puts back
`config.toml.bak-<version>` and each skin's `layout.toml.bak-<version>` if
that version made them, starts the old exe with `--post-update` and exits. The old supervisor deletes `.bad` when
it starts, and the host says in a notification that the update was taken
back. That version is not offered again; a later one is.

## 7. Migrations

`config.toml` and `layout.toml` each carry `format`, a whole number; a file
without one is format 1, which is the only format there is so far. A
version that needs another writes `<file>.bak-<its version>` first, then
changes the file step by step and sets `format` (`zenith-core::migrate`,
run by the host before it reads either file). A file whose `format` is
newer than the exe knows is read as far as it can be, with a warning under
`config` and a notification. The layout is the one in the current skin's
folder.

## 8. Threads, cost, privacy

- One thread, `update`, a check or a download; it ends with it. Closing
  Settings does not stop a download; **Cancel** does.
- One timer on the control window: a minute after the start, then hourly.
  Nothing runs between its ticks.
- What leaves the PC is the request itself: the forge sees the address and
  the user agent with the version. No identifier, no telemetry.
- `update.log` (category `update`, info): each check and what it found,
  each download with its size, each refusal with its reason. The
  supervisor's swap and rollback are in `supervisor.log`.

## 9. Trying it without a release

A debug build (never a release build) reads three environment variables, so
the whole path can be run against a server on this PC: `ZENITH_DEBUG_UPDATE_SOURCE`
(an `http://127.0.0.1:<port>/<owner>/<repo>` address, asked as a Forgejo),
`ZENITH_DEBUG_UPDATE_KEY` (a test public key) and
`ZENITH_DEBUG_UPDATE_VERSION` (the version this exe takes itself for).
`scripts/update-smoke.ps1` takes a test key (made with `rsign generate -E -W`,
never the project's), signs a test release of the debug exe
as version 9.9.9, serves it, starts a copy of the exe as version 0.0.1 on a
scratch data folder, and waits for Check Now and Install and Restart to be
pressed; it passes when the new exe is in place, running, and the old one
is gone after the trial. The rollback is tried by the test host (§10), since
a release that breaks would have to be built broken.

## 10. Tests

- A wrong signature, another key's signature, a changed manifest, a wrong
  hash, a short file and an address outside the forge are each refused, and
  nothing is staged.
- The offer table of §4.
- The swap and the rollback on files in a scratch folder: where each file
  lands, and that a failed second step puts the old exe back.
- The supervisor's trial with the fake host: proven after a heartbeat, a
  hang and a crash loop roll back, a crash below the limit restarts.
- The forge's answers, GitHub's and Forgejo's, against a server on this PC;
  no test asks a forge.
- A migration leaves its backup; a rollback puts it back.
- The real exe with the debug test host (`apps/zenith/tests/supervisor.rs`):
  a copy of the exe, with an update kept for it, puts the update in place,
  runs the trial and deletes the old exe; one whose new hosts crash-loop is
  taken back, with `config.toml` as it was and the version in `failed.txt`.
  The test host's `update` step, `runs:<ms>` and `ZENITH_DEBUG_HOST_TRIAL`
  are for this; with `ZENITH_DEBUG_SUPERVISOR_FAST` the trial is 1 s.
