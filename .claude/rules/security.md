# Security and privacy rules

Read [DESIGN §6.5](../../docs/DESIGN.md#65-security-model) (the security model)
and [§12.4](../../docs/DESIGN.md#124-privacy) (log privacy) before changing
anything here.

Zenith has no accounts and no cloud. Its security surface is **the skins and
packs people share, the files and apps the user points it at, and what it
writes** — not authentication.

## Portability

- All app data goes under `ZenithDeskletData/` beside the exe (DESIGN §8.2).
  Nothing is written outside it.
- **The one exception** is the single HKCU `Run` value for "Start with
  Windows", written through `zenith-platform-win` only while the option is on,
  refreshed on each launch so a moved portable folder still starts, and
  deleted when the option is turned off. No other registry key, ever.
- Never `%APPDATA%`, `%LOCALAPPDATA%`, `%TEMP%` or `Documents`. If
  `ZenithDeskletData/` isn't writable, show a clear error and exit without
  touching anything — no fallback location (DESIGN §8.1).
- Paths stored in `config.toml` and `layout.toml` are **relative** to the data
  folder wherever they point inside it. The exceptions are paths the user
  chose outside it — dock items, log files a Log Scroller tails — which are
  absolute by nature and are dropped from exports unless the user ticks
  "include" (DESIGN §6.6, §7.2).
- Never commit `ZenithDeskletData/` or `tmp-data/`.

## Imported skins and packs are untrusted

Every `.zdpack` and every skin folder the user didn't write is treated as
hostile (DESIGN §6.5):

1. **No native code.** A skin can't load a DLL, run an executable or open a
   shell. There is no API for it, and a review that finds one is a must-fix.
2. **Zip handling:** size limits before extraction, every entry path
   normalised, and `..`, absolute paths, drive letters and device names
   rejected (zip-slip). Extraction lands under `skins/` or `packs/` and a test
   proves where.
3. **The import dialog** shows the manifest, the permission list and the file
   list before anything is extracted.
4. **Rhai sandbox:** operation, call-depth, memory and time limits; no file
   system access except the skin's own `assets/`, read-only; network only
   through the host's `http_get`, only to hosts listed in
   `[permissions].network`.
5. **Sensitive providers** — `location`, `eventlog`, `public_ip`, `clipboard`,
   `input_activity`, file and folder tails — must be declared, and the user
   approves each one.
6. **Actions** (launch an app, open a URL, run a dock item from an imported
   pack) go through host functions that confirm each new target once.
7. Unknown TOML fields warn; a malformed file fails with a message naming the
   file and the line, never a panic.

## Files the user points at

- A Log Scroller's or Code Scroller's file or folder source, a dock item, an icon pack and a
  custom icon are chosen by the user in Settings, never by a skin.
- Images and icons are size-limited and checked by **magic bytes**, not
  extension, and decoded with a pixel limit, off the UI thread. A corrupt file
  fails with a message, it doesn't hang or exhaust memory.
- Fonts: an installed font is used in place (`system:<Family>`), never copied
  into the data folder or an export. A font inside a skin needs its licence
  file, passes a magic-byte check and a 20 MB limit, and is parsed on a
  worker thread (DESIGN §13.2). New bundled fonts follow
  `assets/fonts/README.md` → "Adding a font".
- A tailed log file is opened read-only and shared (`FILE_SHARE_READ |
  FILE_SHARE_WRITE | FILE_SHARE_DELETE`), so Zenith never locks another
  program's log.

## Network

- The only outbound requests are the ones in DESIGN §7 (weather, feeds the user
  added, JAKIM e-Solat prayer times inside Malaysia, public IP and IP
  geolocation when enabled) and the update check.
  HTTPS only, a timeout, and the user can switch each off (Settings → Data &
  Privacy). Public IP and location are **off** until enabled. The one
  connection that is not HTTPS is Windows' own `ssh.exe`, to a host the user
  added to a Log Scroller (ADR-040): batch mode, no password, no host key
  accepted.
- Every field of an external response is validated. A missing or malformed
  field marks that value unavailable; it never crashes the provider.
- No telemetry, no analytics, no crash upload.

## Logs and crash reports

- Logs go under `ZenithDeskletData/logs/`, crash reports under `crash/`
  (DESIGN §8.2, §11.3, §12).
- With `redact = true` (the default), public IPs, coordinates (rounded),
  URL query strings and anything a provider marks sensitive are masked. A
  crash report also replaces the data folder and the exe's folder with
  `<data>` and `<app>`.
- Logs and crash reports **stay local**. "Export logs" builds a redacted zip
  for the user to attach themselves.

## Secrets

- No secrets in the repository. Only `keys/minisign.pub` and `keys/README.md`
  are ever committed; `.gitignore` excludes every other key file.
- Zenith needs no API keys (Open-Meteo is keyless). If one ever becomes
  necessary, it goes in the Windows Credential Manager — never in
  `config.toml`, never in a skin, never in a log.

## Supply chain and release

- `cargo deny check` is part of the gate and runs in CI ([testing.md](testing.md)).
- Release assets are published with SHA-256 checksums and a minisign
  signature; the updater verifies both before the supervisor replaces the exe
  (DESIGN §10).
