# Decisions (ADR log)

**Last updated:** 2026-12-13

One record per decision a later reader would otherwise have to guess at: a new
dependency, a wire protocol, a storage or pack format, a UI structure, a
platform restriction, a bundled asset. Numbering continues from the last record
in this file and is never reused. Use
[.claude/templates/adr.md](../.claude/templates/adr.md).

**Status** is `Proposed` until the owner approves it, `Accepted` once approved,
`Implemented M<n>` once code lands against it, and `Superseded by ADR-0NN` when
it is replaced — never silently edited. Most records below are **Proposed**:
they restate a decision made in [DESIGN.md](DESIGN.md), and the M0 spikes may
still change ADR-007 and ADR-008. ADR-010 and ADR-016–018 are **Accepted**:
the owner answered the roadmap's open questions on 2026-12-13.

---

## ADR-001 · A Cargo workspace of `zenith-*` crates, not a single crate

**Status:** Implemented M0 · **Milestone:** M0

**Context.** The design needs strict boundaries: Windows code isolated, the
engine and renderer testable anywhere, providers and widgets kept apart. A
single crate makes those boundaries advisory only.

**Decision.** A workspace (DESIGN §15): binary `apps/zenith` (package
`zenith`, exe `ZenithDesklet.exe`) and libraries `zenith-core`, `zenith-render`,
`zenith-skin`, `zenith-providers`, `zenith-platform-win`, `zenith-supervisor`,
`zenith-log`, `zenith-settings`. The version lives once in
`[workspace.package]`; `path` dependencies never repeat it.

**Consequences.** More `Cargo.toml` files. Every gate command is
`--workspace`. Clippy on Linux enforces that Windows code stays in
`zenith-platform-win`.

**Implemented (M0, FEAT-0001).** M0 creates `apps/zenith`, `zenith-core`,
`zenith-render`, `zenith-platform-win` and `zenith-log`; the other crates join
in the milestone that needs them. Every member says `version.workspace = true`,
and a manifest test (`apps/zenith/tests/manifests.rs`) fails on any `path`
dependency that also carries a `version`.

---

## ADR-002 · One exe in three roles: supervisor, host, settings

**Status:** Proposed · **Milestone:** M1, M2

**Context.** The host must stay small and always on; the settings UI is heavy
and rarely open; a crash must be recoverable without the user noticing.

**Decision.** `ZenithDesklet.exe` with no flags is the supervisor; `--host` runs the
widgets, tray and providers; `--settings` runs the egui settings app on demand
and exits when closed. Host and settings talk over a named pipe (DESIGN §1,
§3).

**Consequences.** IPC to design and test. The settings app's memory is zero
when it is closed. Debugging uses `--host` directly so a restart doesn't
swallow a backtrace.

---

## ADR-003 · Threads and channels, no async runtime

**Status:** Proposed · **Milestone:** M1

**Context.** The host needs a UI message loop, a scheduler, a few blocking
fetches and file tails — not thousands of concurrent connections. An async
runtime costs memory and complexity the budget (DESIGN §14) can't spare.

**Decision.** Named threads (UI, scheduler, worker pool, IPC, log) and
crossbeam channels; blocking `ureq` on worker threads; one `PostMessage` per
batch of dirty widgets (DESIGN §3). `deny.toml` bans `tokio`.

**Consequences.** Cancellation is explicit (flags, timeouts). Libraries that
only offer async APIs are ruled out or wrapped on a worker thread.

---

## ADR-004 · Portable: one data folder beside the exe, no fallback, static CRT

**Status:** Proposed · **Milestone:** M0

**Context.** The idea notes ask for settings in `ZenithDeskletData` beside the
exe. The sibling project OmniToaster refuses to fall back to another location,
because a silent fallback breaks portability without the user noticing.

**Decision.** All data under `ZenithDeskletData/` beside the exe (or
`--data-dir`). If it isn't writable, show a clear message and exit. The single
HKCU `Run` value for "Start with Windows" is the only write outside it.
`+crt-static` so the exe needs no VC++ redistributable (DESIGN §8.1).

**Consequences.** Running from `Program Files` is refused by design. Paths the
user picks outside the folder (dock items, tailed logs) are stored absolute and
left out of exports unless the user includes them.

---

## ADR-005 · Measures and meters: providers publish, widgets redraw only on change

**Status:** Proposed · **Milestone:** M1

**Context.** The performance goal (< 40 MB, < 0.5 % CPU idle with six
widgets) rules out a render loop.

**Decision.** Providers produce typed `Value`s on the scheduler's timing; the
bus diffs each value against the last (with an epsilon) and marks only
subscribed widgets dirty; widgets render dirty elements over a cached static
layer; the frame clock runs only while an animation is active. Providers are
shared by `(type, params)` (DESIGN §1, §3, §4, §13.4).

**Consequences.** Every element type needs a change test. The perf-smoke test
(DESIGN §14) guards the budget in CI.

---

## ADR-006 · TLS through Windows' SChannel

**Status:** Accepted 2026-12-31 (FEAT-0101) · **Milestone:** M4

**Context.** Weather, feeds, IP lookups, JAKIM prayer times (ADR-016) and the
update check need HTTPS. A
C-bound OpenSSL breaks the static portable build.

**Decision.** `ureq` with its native-tls backend (SChannel on Windows), as
OmniToaster does. `deny.toml` bans `openssl-sys`.

**Consequences.** Certificate handling follows Windows' trust store.

**As built (FEAT-0101, 2026-12-31).** `ureq` 3.6.1 without its default features (no rustls, no ring, no bundled root list, no gzip), with `native-tls-no-default` on Windows only, in `zenith-providers`: on another system `native-tls` would mean OpenSSL, so there the crate builds without TLS and the platform-neutral crates stay buildable. The agent is told `TlsProvider::NativeTls` and `RootCerts::PlatformVerifier` by hand; ureq picks neither by itself. One fetcher holds every rule ([specs/network.md](specs/network.md)).

---

## ADR-007 · One top-level window per widget

**Status:** Proposed · **Milestone:** M0

**Context.** A full-screen transparent overlay blocks clicks, costs a large
surface and can't give each widget its own backdrop or z-order.

**Decision.** Each widget instance is its own `WS_POPUP`, `WS_EX_TOOLWINDOW`,
`WS_EX_NOACTIVATE` window, per-monitor DPI aware v2 (DESIGN §5).

**Consequences.** Many small windows; z-order and "on desktop" behaviour per
window, settled by the M0 spike (FEAT-0007).

---

## ADR-008 · Widget rendering with `tiny-skia` and `cosmic-text`; present path from the M0 spike

**Status:** Proposed · **Milestone:** M0

**Context.** Widgets are small 2D surfaces redrawn rarely. `wgpu` costs driver
memory per window; Skia bindings make the exe large.

**Decision.** `tiny-skia` (CPU) for drawing and `cosmic-text` for shaping, into
a premultiplied buffer. The present path — `UpdateLayeredWindow` or
DirectComposition, possibly per background mode — is decided by FEAT-0005 and
recorded as an amendment here. A Direct2D backend can come later behind the
same `Renderer` trait (DESIGN §2, §5.2).

**Consequences.** Glow and blur are implemented by us and cached.

**Amended 2026-12-15 (FEAT-0005).** The present path is `UpdateLayeredWindow`
for solid, transparent and image backgrounds: ADR-020.

---

## ADR-009 · The settings app in egui

**Status:** Accepted 2026-12-20 (FEAT-0030) · **Milestone:** M2

**Context.** The settings app is a rich form UI that is open rarely.

**Decision.** `eframe`/`egui` in the `--settings` process, with
`default-features = false` so no unwanted bundled font or licence comes in
(a lesson from OmniToaster's `cargo deny` failure). Continuous repaint doesn't
matter because the process lives only while open (DESIGN §9).

**Consequences.** The look is drawn to match the widget theme by hand. Font
roles apply to it too (ADR-015).

**Measured (FEAT-0030, 2026-12-20).** `eframe` 0.38.1 with
`default-features = false, features = ["glow"]`: the OpenGL backend, no
`wgpu`, no bundled fonts, no persistence. Release exe 24.7 MB → 29.8 MB
(+5.1 MB). The open window on this machine (32 logical processors): a
private working set of 51 MB idle (94 MB in the first seconds), 0 s of CPU
in 30 s idle — it draws only on input or a message from the host. The
host's own figures are unchanged (perf-smoke: 13.4 MB, 0.21 % CPU).
`cargo deny check` is clean with the new tree; its duplicate-version
warnings (`windows-sys`, `syn`, `read-fonts`, `skrifa` and others) are
warnings only.

---

## ADR-010 · Skins as TOML plus sandboxed Rhai; no native plugins

**Status:** Accepted 2026-12-13 (owner chose Rhai over Lua) · **Milestone:** M3

**Context.** Skins are shared between people, so a skin is untrusted code.
Native DLL plugins can do anything.

**Decision.** Declarative TOML widgets and themes; custom providers in `rhai`
with operation, depth, memory and time limits; a permission manifest the user
approves; `.zdpack` (zip) for sharing with zip-slip protection (DESIGN §6). WASM
plugins are a possible later step.

**Consequences.** Some Rainmeter-style plugins can't be written. The skin
schema is a format others rely on, so it is versioned and migrated.

---

## ADR-011 · Supervisor: heartbeat, backoff, safe mode after three crashes in two minutes

**Status:** Proposed · **Milestone:** M1, M3

**Context.** Users asked for the app to come back by itself after a crash, but
a broken skin must not cause a restart loop.

**Decision.** The supervisor watches the host's process handle and a 5 s
heartbeat; it restarts after a crash or a 30 s hang with 1, 2, 5, 10, 30 s
backoff; three crashes within two minutes start the host in `--safe-mode`
(built-in skin only, scripts and animations off) and name the suspect skin or
widget (DESIGN §11.3).

**Consequences.** Crash reports must record the active skin, widget and
provider. Updates are applied by the supervisor (ADR-013).

---

## ADR-012 · Logging by category, local only, redacted

**Status:** Proposed · **Milestone:** M0, M1

**Context.** Users asked for activity, error, animation and data-fetch logs;
logs must not fill the disk or leak private data.

**Decision.** `tracing` with one rolling file per category and a level per
category; a background log thread behind a bounded channel; redaction of IPs,
coordinates and URL queries by default; nothing uploaded (DESIGN §12).

**Consequences.** Hot paths check the level before formatting. The animation
category is off by default.

**Amended 2026-12-14 (M0, FEAT-0003).** The log thread is Zenith's own, not
`tracing-appender`: that crate rolls files by time, while §12.3 needs a size
limit per file, a "N lines dropped" note when the bounded channel is full, and
a flush that waits for the line (docs/GOTCHAS.md, "Logging"). Each event is
formatted on the calling thread by one `tracing-subscriber` layer and written
by the `zenith-log` thread; the local UTC offset and the Windows build come
from `zenith-platform-win`, so `zenith-log` makes no Windows calls and needs
no date library. M0 writes six categories (activity, error, render, config,
supervisor, perf); the others arrive with the code that logs to them.

---

## ADR-013 · Updates verified by SHA-256 and minisign, applied by the supervisor

**Status:** Proposed · **Milestone:** M4

**Context.** A portable exe has to replace itself while running, and an update
channel is an attack surface.

**Decision.** A release manifest with SHA-256 and a minisign signature checked
against a public key compiled into the exe; the supervisor renames the running
exe, moves the new one in, starts it, and rolls back if the new host
crash-loops (DESIGN §10). Verification uses `minisign-verify`.

**Consequences.** Release asset names become a contract. The signing key lives
outside the repository.

---

## ADR-014 · Widget types and instances

**Status:** Proposed · **Milestone:** M1 · built in FEAT-0022 (2026-12-18), `layout.toml` in FEAT-0025

**Context.** Users want several copies of any widget, each with its own
settings — several Log Scrollers, weather for several cities.

**Decision.** A `.widget.toml` is a type; the desktop holds instances
(`<type>#<n>`) with their own position, overrides and settings in
`layout.toml`; providers are still shared by parameters (DESIGN §4.5).

**Consequences.** Every widget's settings must be per instance from the start;
logs, faults and safe mode identify instances.

---

## ADR-015 · Bundled fonts plus installed fonts, chosen per role

**Status:** Proposed · **Milestone:** M1, M2

**Context.** The owner asked for the same bundled fonts as HyperStack, with
their licences, and for users to pick any installed font for the settings app,
widgets and so on separately.

**Decision.** Embed JetBrains Mono, Fira Code and BitstromWera Nerd Font Mono,
Noto Color Emoji and Twemoji (`assets/fonts/`, licences beside them). Font ids
`default`, `bundled:<id>`, `skin:<file>`, `system:<Family>`; roles Settings,
Widget text, Widget display, Widget mono, Dock labels, Emoji; precedence
element → instance → skin theme → user (or user first, when the user asks);
installed fonts listed through DirectWrite on a worker thread and loaded on
demand; missing fonts fall back visibly (DESIGN §13.2).

**Amended 2026-12-13.** The built-in skin Zenith Nova gets its own display
font: *Orbitron* (`bundled:orbitron`), confirmed by the owner and downloaded
unchanged from Google Fonts' repository at a pinned commit, with its OFL
licence (`assets/fonts/README.md`). It is a 38 KB variable font (weight
400–900), Latin only, under a Reserved Font Name, so it is never subset or
modified under its own name. Whether `cosmic-text` selects its weights is
checked in M1 and recorded here. No Arabic face: the app is English only.

**Amended 2026-12-17 (FEAT-0019).** Checked: `cosmic-text` 0.19 selects
Orbitron's weights from the one variable file (more ink at 700 than 400, more
again at 900), and draws both emoji fonts in colour through its ordinary
fallback (Noto's bitmaps and Twemoji's COLR layers), so nothing of our own
rasterises emoji. Orbitron's digits are not tabular and it has no `tnum`
feature; the renderer lays digits out in equal cells instead. Installed fonts
are named by typographic family (`IDWriteFactory6`, the older collection
before Windows 10 1803). `zenith-render` now depends on `zenith-core` (font
ids and roles), `tracing` and `unicode-script` (the type `cosmic-text`'s
fallback trait takes; already in the tree), and `zenith-platform-win` enables
the `windows` feature `Win32_Graphics_DirectWrite`. A missing font is told by
a tray notification until Settings exists.

**Consequences.** About 20 MB of fonts in the exe (mapped image, not private
memory). Exports carry font ids, never installed font files. Twemoji's CC-BY
attribution must appear in Settings → About and the README.

---

## ADR-016 · Prayer times from JAKIM e-Solat in Malaysia, with OmniToaster's fallback order

**Status:** Accepted 2026-12-13 · **Milestone:** M4

**Context.** The owner chose the JAKIM method and Shafi'i Asr as defaults, no
audio alert, and JAKIM's own published times inside Malaysia with the fallback
order OmniToaster uses. That adds an external endpoint the first design did not
have (Prayer Times was calculation only).

**Options.**

| Option | For | Against |
|---|---|---|
| **JAKIM e-Solat in Malaysia, calculated elsewhere and as fallback** | The times Malaysian users actually follow; proven in OmniToaster | An undocumented endpoint that can change; a network call for a widget that used to need none |
| Calculation only | No network, no endpoint risk | Calculated times differ from JAKIM's by up to a few minutes, and users compare them with the mosque |

**Decision.** The `prayer` provider asks JAKIM e-Solat (`takwimsolat`, one zone
a month at a time) only in Malaysia, with the order in DESIGN §7.4: fresh cache
→ live fetch → stale cache for today → bundled dataset (only if JAKIM's terms
allow) → calculated (JAKIM preset Fajr 18.0°, Isha 18.0°, Shafi'i Asr) →
last known times marked stale. The source is always shown on the widget. No
azan and no sound.

**Consequences.** Recorded responses are test fixtures, so a change of shape
fails a test. A fetch range never crosses 31 December. Network use is
switchable in Settings → Data & Privacy like every other fetch. Bundling a
dataset waits on a terms check. The zone mapping from location is shared with
the place setting of DESIGN §7.4, which uses the Windows Location API or IP
geolocation only when the user has turned them on.

---

## ADR-017 · Hosting: Forgejo authoritative, GitHub mirrored, CI on this machine

**Status:** Accepted 2026-12-13 · **Milestone:** M0 (CI), M5 (releases)

**Context.** The owner asked for the same setup as OmniToaster (its ADR-012 and
its update-source record).

**Decision.** `origin` is the owner's Forgejo instance and holds version
authority; its release workflow owns `main` and publishes every release from
the Conventional Commit types. GitHub is a public mirror, fast-forwarded by the
release job and a push-to-mirror script; changes made on GitHub come back
fast-forward only. Forgejo's runner is this machine. Each forge builds its own
release, and the build script bakes that forge into the exe, so a copy from
either forge updates from the same forge. No code-signing certificate for now:
releases carry SHA-256 checksums and a minisign signature, and the SmartScreen
warning on first run is an accepted risk, documented in the README.

**Consequences.** CI builds are `-j 4` and no local cargo command runs while a
job does. `.github/` workflows are guarded so Forgejo Actions doesn't run them.
Never set a Forgejo push mirror while GitHub is writable. The repositories and
their URLs come from the owner; nothing is created or pushed until then
(`.claude/rules/git.md`).

**Amended 2026-12-14.** The owner created both repositories
(`git.zacx.net/owner/zenith-desklet`, `github.com/mzaki-raup/zenith-desklet`,
GitHub as a second push URL on `origin`). The workflows and release scripts are
OmniToaster's, renamed, with three changes: the update manifest is
`latest.json` as DESIGN §10 says; Zenith has its own signing key and secret
names (`ZENITH_*`); and releases stay off until the repository variable
`ZENITH_RELEASES` is `on`, because before M4 there is no updater for the
release verification to check. Spec: `docs/specs/ci-cd-and-releases.md`.

---

## ADR-018 · Windows 10 is supported in v1

**Status:** Accepted 2026-12-13 · **Milestone:** M0–M5

**Context.** The roadmap asked whether to target Windows 11 only to save effort.
The owner chose to support Windows 10 too.

**Decision.** Windows 11 22H2+ gets the full feature set; Windows 10 1903+ is
supported with degraded effects: Mica falls back to acrylic, acrylic to a
translucent solid, and system-backdrop calls are made only where the build has
them (PROPOSAL §5, DESIGN §5.1). Every fallback is logged in `render` and shown
in Settings.

**Consequences.** Every backdrop and window behaviour needs a Windows 10 path,
and the M0 spikes record Windows 10 results. This machine runs Windows 11, so
Windows 10 checks need a Windows 10 machine or VM; until one is available they
are recorded as **not made**, never implied.

**Amended 2026-12-15 (FEAT-0006).** Widgets draw acrylic and Mica themselves
from the wallpaper (ADR-021), so Windows 10 gets the same backgrounds as
Windows 11; the degraded path is now only the failure fallback, a translucent
solid.

---

## ADR-019 · The libraries M0 adds

**Status:** Proposed · **Milestone:** M0 · **Date:** 2026-12-14

**Context.** DESIGN §2 says to confirm each crate's version, maintenance and
licence before relying on it. M0 is the first code, so these are the first
dependencies; `cargo deny check` passes with all of them.

**Decision.**

| Crate | Version | Licence | Used by | Why |
|---|---|---|---|---|
| `windows` | 0.101 | MIT OR Apache-2.0 | `zenith-platform-win` | Microsoft's own bindings (DESIGN §2); only the features a module needs are turned on |
| `thiserror` | 2.0 | MIT OR Apache-2.0 | `zenith-core`, `zenith-log` | Typed library errors (`.claude/rules/rust.md`) |
| `tracing` | 0.1 | MIT | `zenith-log`, `apps/zenith` | Structured events with targets and spans (ADR-012) |
| `tracing-subscriber` | 0.3, `registry` and `std` only | MIT | `zenith-log` | The span registry the category layer reads; no formatter, no env filter |
| `toml` | 1.2 (dev only) | MIT OR Apache-2.0 | `apps/zenith` tests | The manifest test reads every `Cargo.toml` |
| `tiny-skia` | 0.12 (dev only, for now) | BSD-3-Clause | `zenith-platform-win` spikes | The drawing library ADR-008 chose; becomes a normal dependency of `zenith-render` in FEAT-0008 |

Not added: `tracing-appender` (ADR-012 amendment), `chrono`/`time` (the
calendar maths is 20 lines in `zenith-log`, the offset comes from Windows),
`clap` (six flags parse by hand), `backtrace` (`std::backtrace` is enough).

**Consequences.** A new crate later gets its own row here or its own ADR.
`windows` moves fast between versions; an upgrade is a deliberate change, not
part of an unrelated one.

**Amended 2026-12-15 (FEAT-0008).** Two rows change with the clock widget:

| Crate | Version | Licence | Used by | Why |
|---|---|---|---|---|
| `tiny-skia` | 0.12 | BSD-3-Clause | `zenith-render` | Now a normal dependency: the clock's panel and its cached static layer |
| `cosmic-text` | 0.19, `std` and `swash` only | MIT OR Apache-2.0 | `zenith-render` | Shaping and drawing text (ADR-008); the bundled JetBrains Mono Nerd Font is embedded and loaded from memory, so no installed font is scanned |

`cosmic-text` 0.19 brings `fontdb` 0.23 and with it `ttf-parser`, which
RustSec marks unmaintained (`RUSTSEC-2026-0192`, an "unmaintained" notice, no
known vulnerability). The owner chose to ignore it in `deny.toml` until M3:
until skins can bring their own fonts, only the bundled fonts, whose SHA-256
is listed in `assets/fonts/README.md`, are parsed. Revisit before M3 opens
font loading to skins.

**Amended 2026-12-15 (FEAT-0009).** Two more crates:

| Crate | Version | Licence | Used by | Why |
|---|---|---|---|---|
| `tray-icon` | 0.24, no default features | MIT OR Apache-2.0 | `zenith-platform-win` | The tray icon (DESIGN §2); brings `muda` for the menu and `windows-sys` beside `windows`. No GUID: it keys the icon by its window and a per-process id, which the dead-icon cleanup records |
| `embed-resource` | 3.0 (build only) | MIT | `apps/zenith` | Compiles `zenith.rc` so the exe carries the app icon; does nothing when the target isn't Windows |

**Amended 2026-12-16 (FEAT-0016, M1).** The bus and the scheduler add one crate, the channel ADR-003 already chose:

| Crate | Version | Licence | Used by | Why |
|---|---|---|---|---|
| `crossbeam-channel` | 0.5 | MIT OR Apache-2.0 | `zenith-core` | The scheduler's command channel and the worker pool's job and result channels, with `select!` and a timeout for the scheduler's bounded wait (ADR-003). `std::sync::mpsc` has no `select` |

`tracing` is now also used by `zenith-core` (the `provider` log category). Still no `chrono`: `Value::Time` is an instant and an offset, and `zenith-log`'s calendar maths breaks it down.

**Amended 2026-12-17 (FEAT-0018, M1).** `config.toml` gets its first reader and writer:

| Crate | Version | Licence | Used by | Why |
|---|---|---|---|---|
| `toml_edit` | 0.25, `parse` and `display` only | MIT OR Apache-2.0 | `zenith-core` | Reads `config.toml` with the line of every value, and writes one key back without touching the rest: the file is the user's, and a save from the tray must not drop their comments or a key this version doesn't know. `serde` + `toml` (DESIGN §2) would rewrite the whole file. It shares `toml_parser`, `toml_writer` and `toml_datetime` with the `toml` crate already in the lock file, and adds `indexmap` and `winnow` |

The `windows` crate gains the `UI_ViewManagement` feature for `UISettings` (the accent colour, DESIGN §4.4). No `serde` yet: three keys are read by hand. FEAT-0025 decides whether the full config model wants it.

---

## ADR-020 · Widgets present through `UpdateLayeredWindow`

**Status:** Proposed · **Milestone:** M0 · **Date:** 2026-12-15

**Context.** ADR-008 left the present path to the FEAT-0005 spike: a layered
window fed by `UpdateLayeredWindow`, or a `WS_EX_NOREDIRECTIONBITMAP` window
fed by DirectComposition. DESIGN §14 gives the whole host 15 MB of private
working set at idle.

**Options.**

| Option | For | Against |
|---|---|---|
| **`WS_EX_LAYERED` + `UpdateLayeredWindow` from a DIB section** | 1.4 MB, no GPU memory; the tiny-skia buffer is copied straight in; per-pixel alpha and hit-testing come free | DWM backdrops (acrylic, Mica) don't apply to layered windows |
| DirectComposition: a premultiplied swap chain for composition | GPU composition; may take system backdrops | 16.7 MB for one widget, more than the whole idle budget, before any other code; a D3D device per process |

**Measured** (2026-12-15, Windows 11 26300, release builds of
`crates/zenith-platform-win/examples/spike_layered.rs` and `spike_dcomp.rs`):
a 180×180 DIP widget with a translucent disc, a ring and a hand, redrawn once
a second, sampled for 60 s after 10 s of warm-up.

| | Private working set | CPU (16 cores) | GPU memory | GPU engines |
|---|---|---|---|---|
| Layered | 1.4 MB | 0.005 % (47 ms in 60 s) | 0 | 0 % |
| DirectComposition | 16.7 MB | 0.002 % (16 ms in 60 s) | 3.7 MB shared | 0.04 % |

Seen on screen: the two are indistinguishable over a dark and a light
wallpaper, with no fringe or halo at the anti-aliased edges (premultiplied
alpha is right on both). Both drag with the left button, both stay on the
desktop through Win+D and Win+M, and both redraw sharp at 270 px when scaling
changes to 150 % while they run (`WM_DPICHANGED`), and back to 180 px at 100 %.

**Decision.** Every widget with a solid, transparent or image background is a
layered window presented with `UpdateLayeredWindow`. Acrylic and Mica, which a
layered window can't have, are decided by the FEAT-0006 spike, as DESIGN §5.2
expected; DirectComposition is not used unless that spike needs it.

**Consequences.** `zenith-platform-win` owns the DIB section and the
RGBA→BGRA copy; `zenith-render` keeps drawing into a premultiplied `tiny-skia`
pixmap. Only the DirectComposition device's fixed cost was measured, not what a
second window adds; it is moot unless FEAT-0006 brings DirectComposition back.
Not checked: Windows 10 (no machine, ADR-018) and a second monitor. Found on
the way, for the z-order spike (FEAT-0007): both widget windows ended up
minimized while the screenshot tool hid windows it had not been allowed to
show (by what call was not seen), and a new widget window opens above other
apps' windows, so neither "on desktop" nor "can't be minimized" comes free.
FEAT-0007 allows its spike windows in the screenshot tool before testing, so
the tool's own hiding isn't taken for a z-order failure.

---

## ADR-021 · Acrylic and Mica on widgets are drawn by us from the wallpaper

**Status:** Accepted (FEAT-0032, 2026-12-20) · **Milestone:** M0 · **Date:** 2026-12-15

**Context.** DESIGN §5.1 planned acrylic and Mica through DWM system backdrops
(`DWMWA_SYSTEMBACKDROP_TYPE`). A widget window is a small captionless popup
that never becomes active, and ADR-020 made it a layered window, which DWM
backdrops don't apply to at all. The FEAT-0006 spike checked whether a
non-layered popup would get them.

**Options.**

| Option | For | Against |
|---|---|---|
| **A blurred, tinted crop of the wallpaper behind the widget, drawn by `zenith-render` into the layered window** | Looks like acrylic on every widget, active or not, on Windows 10 and 11 alike; keeps one present path (ADR-020); 1.7 MB idle | Blurs only the wallpaper, not windows behind the widget; must follow wallpaper changes, styles and monitors |
| DWM system backdrop (`DWMSBT_TRANSIENTWINDOW`, `MAINWINDOW`, `TABBEDWINDOW`) on a non-layered popup | The system's own material | Flat fill on a never-activated popup in every variant tried; needs a second present path; Windows 11 only |
| `SetWindowCompositionAttribute` accent blur | Blurs while inactive, on Windows 10 too | Undocumented; can change or vanish in any Windows update |

**Measured** (2026-12-15, Windows 11 26300, examples `spike_backdrop` and
`spike_wallcrop` in `zenith-platform-win`):

- Every DWM call returns OK, and a popup with its frame extended into the
  client area composites client alpha drawn with `BitBlt` (mode `none` is
  clear glass).
- Acrylic, Mica and Tabbed show as a flat grey or black fill while the popup
  is inactive, and also when it is active, framed or not a tool window. The
  owner looked at the screen and confirmed that only the accent blur blurs.
  Windows' own Mica (Notepad's and Settings' title bars) also looked flat on
  this machine, with transparency effects on and Energy saver off, so how a
  machine where Mica does render treats these popups was not observed.
- The wallpaper crop: the wallpaper decoded with WIC (no new dependency),
  stretched to the monitor, cropped to the widget, blurred (three box passes,
  radius 1/12 of the size), darkened 55 %, clipped to a rounded rectangle.
  Rebuilt in 5–17 ms, only at start and after a drag; 1.7 MB private working
  set idle (2.2 MB right after the decode), CPU 0.003 %. It matched the
  wallpaper behind it over a light and a dark area and re-cropped after a drag.

**Decision.** A widget's Acrylic and Mica backgrounds are a blurred, tinted
crop of the wallpaper behind it, drawn by `zenith-render` and presented
through the layered window like every other background. Mica uses a stronger
blur and a lighter tint than Acrylic. If the crop fails (no wallpaper, an
unreadable file, a solid-colour desktop), the widget falls back to a
translucent solid, logged in `render` and shown in Settings. The settings app
is an ordinary activated window and may still use the system Mica.

**Consequences.**

- Windows 10 gets the same acrylic and Mica as Windows 11, which amends
  ADR-018's "Mica falls back to acrylic, acrylic to a translucent solid".
- Window corners are drawn by the renderer on both versions:
  `DWMWA_WINDOW_CORNER_PREFERENCE` doesn't apply to layered windows.
- To build in M1: every wallpaper style (fill, fit, stretch, tile, center,
  span), a different wallpaper per monitor (`IDesktopWallpaper`), a new crop
  on `WM_SETTINGCHANGE` with `SPI_SETDESKWALLPAPER` (slideshows included), a
  solid-colour desktop, and the decode on a worker thread, never the UI thread.
- Other windows behind a widget are not blurred; on the desktop layer only the
  wallpaper is behind it, which is where widgets live.
- Not checked: Windows 10 (no machine, ADR-018).

**Built** (FEAT-0032, M2 rather than M1). A new host thread, `backdrop`,
takes a job per widget (newest only), reads the monitor's wallpaper, style and
background colour through `IDesktopWallpaper`, and decodes with WIC only the
part behind the widget (`zenith_core::wallpaper::pieces` does the placing for
each style; a tiled picture is decoded once). `zenith-render::backdrop` blurs
(three box passes each way), tints with the `bg` token and adds a fixed noise
to acrylic; the result is published on the bus under
`zenith.backdrop.<instance id>` and drawn as the panel in the static layer,
which keeps the picture's `Arc` to know a new one. `zenith-platform-win` now
depends on `zenith-core` (no Windows code in it) for that arithmetic. Mica is
blurred twice as far and tinted 42 % against acrylic's 62 % (owner,
2026-12-20). Over a light wallpaper those tints left a mid-grey panel with
white text on it, so the tint also grows until the panel's average luma is at
most 48 (acrylic) or 60 (Mica) of 255 — the job of the luminosity layer in
Windows' own acrylic. Over a dark wallpaper the base tints hold.

Amended 2026-12-22 (FEAT-0038, owner): growing the tint pulled every light
wallpaper toward the navy panel colour, so every panel looked alike and the
user's own backdrop picture couldn't be recognised. The ceiling is now kept by
scaling the tinted pixels' brightness, which keeps their colour, and over the
user's own picture the base tint is 35 % (acrylic) and 25 % (Mica). The
ceilings — and so the readability of light text — are unchanged.

## ADR-022 · "On desktop" is a top-level window owned by `Progman`, kept at the bottom

**Status:** Proposed · **Milestone:** M0 · **Date:** 2026-12-15

**Context.** DESIGN §5.2 spike 3: an "on desktop" widget must stay below every
app window, stay visible after Win+D and Win+M, and survive an Explorer
restart. The candidates were reparenting into the shell's desktop windows
(`Progman`, or the wallpaper `WorkerW` that wallpaper apps use) and a
top-level window held at `HWND_BOTTOM`. The FEAT-0007 spike checked them with
the ADR-020 widget window (`WS_EX_LAYERED | WS_EX_TOOLWINDOW |
WS_EX_NOACTIVATE`).

**Measured** (2026-12-15, Windows 11 26300, one monitor at 100 %, example
`spike_zorder` in `zenith-platform-win`; each case done by hand, with the
spike windows allowed in the screenshot tool, and checked with the windows'
own state, the z-order and a pixel check of each widget on a capture of the
screen):

| Mode | Shows | Under app windows | Win+D | Win+M | Full-screen app | Second virtual desktop | Explorer restart |
|---|---|---|---|---|---|---|---|
| `owned`: top-level, owned by `Progman`, `HWND_BOTTOM` forced in `WM_WINDOWPOSCHANGING` | yes | yes | visible | not minimized | covered by it, back after | on every desktop | survives; re-owned to the new `Progman` on `TaskbarCreated` |
| `bottom`: the same without the owner | **once below `Progman`, hidden** | yes, also after a drag | visible | not minimized | covered | on every desktop | survives |
| `normal`: top-level, no pinning | yes | yes, also after a drag (it never activates) | visible | not minimized | covered | on every desktop | survives |
| child (`WS_CHILD`) of `Progman` | **never drawn** | — | — | — | — | — | not tried |
| child (`WS_CHILD`) of the wallpaper `WorkerW` | **never drawn** | — | — | — | — | — | not tried |

- The first round sent `0x052C` (the message that makes Explorer create the
  wallpaper `WorkerW`) in every mode, which the product never does. In a
  later round it went only to the child modes, and Explorer was restarted
  twice in all.
- `HWND_BOTTOM` is the very bottom of the z-order, below `Progman`, which
  covers the whole screen. Usually Explorer keeps `Progman` lowest and the
  widget ends up just above it, but once a freshly started `bottom` widget,
  in an Explorer that had just restarted and had not been sent `0x052C`, sat
  below `Progman` and was invisible while `normal` beside it showed. An owned
  window is always kept above its owner, so `owned` can't fall below
  `Progman`; it was pushed back to the bottom more often than `bottom` for
  the same reason.
- Once, on the first Win+D after the first Explorer restart, all three
  top-level widgets, `normal` included, disappeared from the screen for at
  least 10 s while visible, uncloaked, not minimized and above `Progman` in
  the z-order, and were back by the next look, during which the screenshot
  tool had hidden and restored other windows. The cause is not known. It did
  not happen on later Win+D presses or after the second restart.
- Children: `SetParent` into either window succeeds, the window reports
  itself visible at the right place, `UpdateLayeredWindow` returns no error
  and Windows reports version 10.0 to the exe (its manifest is loaded), but
  the widget never appears. Not pursued further, since a top-level window
  passes.

**Decision.** "On desktop" is a top-level widget window owned by `Progman`
(`GWLP_HWNDPARENT`), created at `HWND_BOTTOM`, forcing `hwndInsertAfter =
HWND_BOTTOM` in `WM_WINDOWPOSCHANGING` whenever its z-order changes and
refusing `SC_MINIMIZE`. On `TaskbarCreated` it takes the new `Progman` as its
owner and goes back to the bottom. No reparenting and no shell-hook "show
desktop" handler: the tool-window, non-activating popup already stays visible
through Win+D and Win+M. "Normal" is the same window without owner and
pinning; "Topmost" uses `HWND_TOPMOST`.

**Consequences.**

- Nothing is re-created after an Explorer restart; the host handles
  `TaskbarCreated` (re-own, re-pin, and the tray icon in FEAT-0009).
- Widgets sit above the desktop icons, as Rainmeter's do; behind the icons
  would need the `WorkerW` child, which doesn't draw.
- The unexplained disappearance is a risk to watch in M1's long sessions: if
  it comes back, re-present and re-pin when the desktop becomes the
  foreground window (`EVENT_SYSTEM_FOREGROUND`).
- Not checked: Windows 10 (ADR-018), a second monitor, a real full-screen
  game (a borderless monitor-sized window stood in for it).

Amended 2026-12-22 (FEAT-0038, owner): the user's backdrop picture is shown
across the desktop by one more window of this kind — layered, click-through,
covering every monitor, owned by `Progman` and pinned to the bottom. While it
exists an on-desktop widget is owned by it instead of `Progman`: two windows
both pinned to the bottom would trade places, but Windows always keeps an
owned window above its owner, so the widgets stay over the picture. Before
the backdrop window is destroyed the widgets are given back to `Progman`, as
owned windows close with their owner. It covers the desktop icons, which the
owner accepted over the undocumented `WorkerW` route.

Amended again 2026-12-22 (FEAT-0038, owner): the picture can also go
**behind the desktop icons** (`[appearance] backdrop_behind_icons`). Tried on
Windows 11 build 26300: sending `0x052C` to `Progman` makes a `WorkerW` child
of `Progman`, below the icons' `SHELLDLL_DefView`. Since 24H2 `Progman` has
`WS_EX_NOREDIRECTIONBITMAP`, no surface of its own, so a layered child — of
that `WorkerW`, or of `Progman` just below `SHELLDLL_DefView` — is placed
right and visible but never drawn, which is also why M0's layered child
didn't draw. Content through **DirectComposition** is composed by DWM
whatever the parent, so behind the icons the backdrop is a plain child of
`Progman` (`WS_EX_NOREDIRECTIONBITMAP`, no layering) just below
`SHELLDLL_DefView`, showing the picture as a DirectComposition surface on a
Direct3D 11 device (the graphics card, else WARP). Clicks still reach the
desktop, which is above it. On builds before 24H2 the window is a child of
the top-level `WorkerW` after the one that holds the icons, as wallpaper
programs do; not checked here. The exe now carries a manifest declaring
Windows 7 to 11 (`apps/zenith/zenith.manifest`), which Windows needs before
it allows a layered child window. The window goes with Explorer when it
restarts and is made again once on `TaskbarCreated`. The route is
undocumented; the in-front window stays the default.

---

## ADR-023 · Click-through is `WS_EX_TRANSPARENT`, with a mouse hook only for Ctrl

**Status:** Proposed · **Milestone:** M0 · **Date:** 2026-12-15

**Context.** DESIGN §5.2 spike 4: a locked widget can be click-through, and
holding Ctrl over it must still let the user reach its menu. The two
candidates were `WS_EX_TRANSPARENT` on the layered window and `HTTRANSPARENT`
from `WM_NCHITTEST`.

**Decision.** `WS_EX_TRANSPARENT`, set while the widget is locked and
click-through. `HTTRANSPARENT` passes a click only to windows of the same
thread (as Windows documents it), so it can never let a click reach the desktop
or another program. Because a transparent window gets no mouse messages at all,
Ctrl is watched by a `WH_MOUSE_LL` hook: on each mouse move it clears the style
while the pointer is over the widget with Ctrl down, and sets it again
otherwise. The hook is installed only while some widget is click-through and
removed as soon as none is, and it reads positions only, never keys
(Ctrl comes from `GetAsyncKeyState`, as Alt does for snapping).

**Consequences.**

- A low-level hook runs in our UI thread for every mouse move in the session
  while it is installed; its handler is a rectangle test and a key-state read,
  and it must stay that cheap (Windows drops a hook that takes too long).
- A hover tooltip on a click-through widget needs Ctrl.
- Checked by the owner on the clock (FEAT-0008); not checked on Windows 10.

---

## ADR-024 · Per-monitor DPI v2, and widgets brought back onto a monitor

**Status:** Proposed · **Milestone:** M0 · **Date:** 2026-12-15

**Context.** DESIGN §5.2 spike 5: widgets must be sharp at 100–250 % and
survive a monitor that disappears.

**Decision.** The host declares per-monitor v2 DPI awareness. A widget draws
at its window's DPI; on `WM_DPICHANGED` it is drawn again at the new DPI and
moved to the rectangle Windows suggests. At start and on `WM_DISPLAYCHANGE`, a
widget that is on no monitor is moved into the nearest monitor's work area.

**Consequences.**

- Sizes are DIPs times the DPI scale, measured from the text, so nothing is a
  fixed pixel size.
- `TaskbarCreated` also arrives on a display change, not only after an
  Explorer restart; the widget re-owns and re-pins on either (ADR-022).
- Checked on one monitor: a 150 % scaling change (the owner) and an
  off-screen start, (5000, −400) → (1711, 0). Not checked: a drag across two
  monitors with different scales, and unplugging a monitor. Both wait for a
  machine with a second monitor.

---

## ADR-025 · Zenith's popup menus are themed through `uxtheme`'s `SetPreferredAppMode`

**Status:** Proposed · **Milestone:** M1 · **Date:** 2026-12-17

**Context.** The owner asked for an app theme, Dark / Light / System, that
themes Zenith's own menus now and the settings window in M2 (ROADMAP open
question 16, FEAT-0018). Zenith has two popup menus: the tray's, built by
`muda`, and a widget's right-click menu, built with `CreatePopupMenu`. Windows
has no documented way to choose a Win32 popup menu's theme.

**What was tried** (`examples/spike_dark_menu.rs`, Windows 11 build 26300,
Windows in dark app mode): a popup menu opened under each mode, and the
menu's most common screen colour read back.

| Mode | Menu colour |
|---|---|
| Nothing called | `#2B2B2B` |
| `ForceDark` (2) | `#2B2B2B` |
| `ForceLight` (3) | `#F9F9F9` |
| `AllowDark` (1) | `#2B2B2B` |
| `ForceDark` again | `#2B2B2B` |

`muda` 0.19 has a `MenuTheme`, but it draws menu bars only
(`dark_menu_bar.rs`); its popup menus are plain `TrackPopupMenu`.

**Decision.** `zenith-platform-win::appearance::set_menu_theme` calls two
undocumented exports of the system's `uxtheme.dll`, by ordinal:
`SetPreferredAppMode` (135) with `ForceDark`, `ForceLight` or `AllowDark`
(for System), then `FlushMenuThemes` (136). The setting is process-wide, so
one call themes both menus and any later one. `FlushMenuThemes` runs again on
`WM_SETTINGCHANGE` for `ImmersiveColorSet`, so System follows Windows.

**Alternatives.**

- Owner-drawn menus: full control and documented, but every item, check
  mark, submenu arrow, hover state and DPI size would be ours to draw, for
  both menus, and `muda` would have to go.
- Our own popup window drawn by `zenith-render`: the look would match the
  widgets, but it is a second windowing surface (focus, dismissal, keyboard,
  submenus) for a menu with six items. Worth revisiting if the menus grow.
- Do nothing: menus would follow whatever Windows draws, and Light could not
  be chosen on a dark system.

**Consequences.**

- The exports are undocumented. They have kept these ordinals since Windows
  10 1903 (build 18362) and are what Explorer, Notepad++ and `muda` itself
  rely on, but Microsoft may change them. The call is guarded: below build
  18362 (where ordinal 135 is a different function) or if either export is
  missing, nothing is called, the menus stay as Windows draws them, and the
  `render` log says so.
- "Nothing called" was already dark on the test machine. Stock Windows draws
  an untouched Win32 popup menu light; this machine runs an Insider build
  with Windhawk, either of which may be why. So Dark was proven here only by
  switching to Light and back, and **the check on a stock Windows 10 and a
  stock Windows 11 was not made**.
- A high-contrast theme was not tried.
- The settings window (M2) is egui and themes itself; this ADR covers the
  Win32 menus only.

---

## ADR-026 · Images are decoded by Windows (WIC), and a text's format is `{key:spec}`

**Status:** Accepted 2026-12-18 (owner chose both) · **Milestone:** M1 · **Date:** 2026-12-18

**Context.** FEAT-0020 builds the first elements. The `image` element needs a
decoder for files a user or a skin points at (untrusted), and DESIGN showed
two different format syntaxes for `text` (`"{cpu.total:%.0}%"` in §4.3,
`"{:.0}%"` in §6.4). Skins will depend on both answers.

**Options, decoding.**

| Option | For | Against |
|---|---|---|
| **Windows WIC, in `zenith-platform-win`** | PNG, JPEG, BMP, GIF and ICO with no new dependency; already used for the wallpaper crop (ADR-021); the renderer only ever sees pixels | Windows only, so decoding is not tested on Linux; the decoder is Microsoft's, patched by Windows Update, not by us |
| The `png` crate already in the tree | Runs anywhere | PNG only |
| The `image` crate | Many formats, anywhere | A new dependency tree to audit and keep through `cargo deny` |

**Options, format.**

| Option | For | Against |
|---|---|---|
| **`{key:spec}`, key optional** | `"{:.0}%"` for the element's own value and `"{mem.used:bytes} / {mem.total:bytes}"` for several in one text; specs are words, not printf | A small language of our own to document |
| One value per text | Simplest | "used / total" needs two elements |
| printf style | Familiar from C | A second mini-language inside the first |

**Decision.** `zenith-platform-win::image` decodes through WIC to premultiplied
RGBA, after checking the file's size (20 MB), its magic bytes (never its
extension) and the picture's size (4096 × 4096 pixels, 16,384 a side), on a
worker thread; the result reaches a widget as `Value::Image`. The format
string is `{key:spec}` with the specs `.0`–`.6`, `bytes`, `rate`, `duration`,
`time` and `date`, parsed once by `zenith-core::format`
([specs/elements.md](specs/elements.md) §4.9). §4.3's example was corrected.

**Consequences.**

- Since 2026-12-28 (CR-0008) a picture may have 8192 × 8192 pixels in its
  file — one the user chose, 16,384 × 12,288 and 256 MB, while 20 MB stays
  the limit of a file in the data folder, which a pack may have brought — and WIC shrinks it to 4096 × 4096 as it decodes. A backdrop that was
  shrunk is kept as a JPEG that WIC writes: as a PNG a photo that size can be
  over the 20 MB a file may have, and every panel would decode the original.
- No new crate and no new `windows` feature. `apps/zenith` names `tiny-skia`
  directly (already in the tree) for the debug widget's pixmap.
- An SVG is not an image here; nor is WebP, though WIC may have a codec for
  it: the magic-byte list is the allow-list, and adding a format is a change
  to it.
- Month and day names, thousands separators and long dates are not in the
  formatter yet (FEAT-0024, with the Calendar). A date pattern that asks for
  a name gets the number.
- `zenith-core` has its own days-to-date function beside `zenith-log`'s,
  because neither crate depends on the other.

## ADR-027 · System figures come from our own Windows calls, not `sysinfo`

**Status:** Accepted 2026-12-18 (owner chose) · **Milestone:** M1 · **Date:** 2026-12-18

**Context.** FEAT-0023 builds the system providers. DESIGN §2 named `sysinfo`
for CPU, memory, processes and disks and direct Win32 for the rest, and the
ledger asked for the choice to be recorded.

**Options.**

| Option | For | Against |
|---|---|---|
| **Our own calls in `zenith-platform-win`** | One way of reading for all eight providers; the CPU figure is Task Manager's (`% Processor Utility`); no new crate to audit; each provider opens only what it reads | More `unsafe` of our own to get right; PDH's buffers and COM's rules are ours to handle |
| `sysinfo` for CPU, memory and disks | Written and maintained by others; runs on other platforms | Its CPU figure is `% Processor Time`, which disagrees with Task Manager on modern processors; network, battery, GPU and audio still need our own calls, so two ways of reading; a refresh does more than a widget asks for |

**Decision.** No `sysinfo`. `zenith-platform-win::metrics` holds every call:
PDH (English counter names) for CPU, GPU and disk I/O,
`GlobalMemoryStatusEx`, the volume calls, `GetIfTable2`,
`GetSystemPowerStatus`, DXGI for the adapter and Core Audio for the output
device. The providers in `zenith-providers` take those as functions and stay
free of Windows. The keys they publish are in
[specs/providers.md](specs/providers.md).

**Consequences.**

- No new crate. New `windows` features: `Win32_System_Performance`,
  `Win32_System_Power`, `Win32_NetworkManagement_IpHelper`,
  `Win32_NetworkManagement_Ndis`, `Win32_Networking_WinSock`,
  `Win32_Media_Audio`, `Win32_Media_Audio_Endpoints`,
  `Win32_System_Com_StructuredStorage` and `Win32_System_Variant`.
- A provider can be **event-driven** (`Provider::event_driven`,
  `Scheduler::poke`): the battery is sampled when the control window gets a
  power notification, never on a timer. No new thread.
- Top Processes and uptime, when their widgets come, are also our own calls.
- A port to another platform writes its own `metrics`; the providers and
  their tests carry over as they are.

## ADR-028 · `session/values.bin` is our own small binary format

**Status:** Accepted 2026-12-19 · **Milestone:** M1 · **Date:** 2026-12-19

**Context.** FEAT-0026 saves the values the widgets showed, so a restart
draws them at once and graphs are not empty (DESIGN §11.2). The ledger asked
for the format to be recorded.

**Options.**

| Option | For | Against |
|---|---|---|
| **Our own binary, written by `zenith-core::session`** | No new crate; a few hundred bytes of code; 4–5 KB on disk for the built-in widgets; a checksum tells a whole file from a damaged one | A format to keep; not readable in an editor |
| TOML with `toml_edit` | Readable; the crate is already here | Slow and large for series of floats written every 30 s; invites hand edits to what is only a cache |
| `bincode` or `postcard` with `serde` | Less code here | Two new crates and `serde` derives on `Value` for one small file |

**Decision.** Our own format, little-endian:

```
"ZDV1"                      4 bytes
body length                 u32
FNV-1a 64 of the body       u64
body:
  saved, ms since 1970 UTC  i64
  count                     u32
  count entries:
    key length, key         u16, UTF-8
    kind                    u8: 1 number (f64) · 2 percent (f32)
                                3 text (u32 length, UTF-8)
                                4 series (u32 count, f32 each)
```

**Consequences.**

- It is a cache, never the only copy of anything: a file with another magic,
  a wrong length or checksum, a number that is not finite, a key over 256
  bytes, a text or series over 4096, or over 1 MB in all is ignored as a
  whole and logged. There is no migration: a new version is a new magic and
  the old file is ignored once.
- Times, pictures, records and "unavailable" are not saved.
- The checksum catches a cut-short or scribbled file. It is not a defence
  against anyone; the limits and the checked reads are what keep a hostile
  file from costing memory or a panic.
- Written whole (a file beside it, then a rename) every 30 s and at exit,
  by the `config-save` thread. No new thread.

## ADR-029 · Start with Windows is the HKCU `Run` value, not a Task Scheduler task

**Status:** Accepted 2026-12-19 · **Milestone:** M1 · **Date:** 2026-12-19

**Context.** DESIGN §11.1 made the `Run` value the default and asked for a
Task Scheduler logon task to be evaluated in M1 (FEAT-0027). The task's
draws are a delay built into the trigger and "only on AC power".

**Options.**

| Option | For | Against |
|---|---|---|
| **`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\ZenithDesklet`** | One value, per user, no admin rights; deleting it leaves nothing behind; Task Manager's startup apps lists it, so the user can turn it off where they expect, and Zenith can read that (`StartupApproved`) | No delay of its own, so Zenith waits `start_delay` itself; no "AC only" |
| Task Scheduler logon task (Task Scheduler COM API or `schtasks.exe`) | Delay and power conditions in the trigger | A task with its own XML, folder and history to clean up; COM or a child process for a few registry bytes; Task Manager's startup apps doesn't list it, so a user can't find what starts Zenith; a portable folder that moves leaves a task pointing at nothing until Zenith runs again, same as the value, but harder for a user to see and remove by hand |

**Decision.** The `Run` value. The task was evaluated on paper only: no task
was created on this machine, and whether a logon trigger for the current user
needs elevation was not tried.

**Consequences.**

- Written by `zenith-platform-win::autostart` only while the option is on,
  with `--autostart` and, when the data folder isn't the one beside the exe,
  `--data-dir "<folder>"`, so the copy Windows starts reads the same
  settings. Each start rewrites a value that starts another path (the folder
  moved). With the option off, a value that starts this exe is deleted; one
  that starts another copy is that copy's and is left alone.
- A `config.toml` that could not be read as it is (defaults or last-good in
  use) never changes the value, so a broken hand edit can't turn Start with
  Windows off.
- `StartupApproved\Run` is read, never written: a first byte with the low bit
  set (03, 07) means turned off in Task Manager (02 and 03 seen on this
  machine). Zenith says so in the tray item and a notification and leaves it.
- `--autostart` waits `start_delay` (default 5 s, at most 10 minutes) before
  making any window; the widgets and the tray then appear as on any start.
  A second copy started by hand during the wait finds no window to hand over
  to and exits.
- Tests load a private hive from a file (`RegLoadAppKey`) and never open the
  real `Run` key.

## ADR-030 · The supervisor: one exe, a hidden child, a one-way heartbeat pipe

**Status:** Accepted 2026-12-19 · **Milestone:** M1 · **Date:** 2026-12-19

**Context.** FEAT-0028 builds the supervisor ADR-002 and ADR-011 describe.
The ledger asked for the process and pipe design to be recorded. The owner
answered on 2026-12-16 that a crash loop stops the supervisor in M1 (safe
mode is M3), and on 2026-12-19 that the user then sees one message box.

**Options for the heartbeat.**

| Option | For | Against |
|---|---|---|
| **A named pipe the supervisor serves; the host writes one byte per beat** | Local only (`PIPE_REJECT_REMOTE_CLIENTS`); default security lets only this user, SYSTEM and administrators write; the host's end is a plain file write; the supervisor reads on one blocking thread | A thread in the supervisor |
| A shared-memory counter the supervisor reads | No thread | Polling to read it; a section object and its name to secure |
| Window messages to a hidden supervisor window | Familiar | The supervisor would need a window and a message loop, which DESIGN keeps out of it |

**Decision.**

- A plain run is the supervisor. It claims `Local\ZenithDesklet`, reads
  `[recovery]` and `start_delay`, and starts `ZenithDesklet.exe --host`
  (plus `--data-dir` when it was given) through
  `zenith-platform-win::process::spawn_hidden`, with `CREATE_NO_WINDOW`.
- Pipe `\\.\pipe\ZenithDesklet.Supervisor.<supervisor pid>`, inbound, one
  instance, `FILE_FLAG_FIRST_PIPE_INSTANCE`. Its name reaches the host in
  `ZENITH_SUPERVISOR_PIPE`. A host with that variable doesn't claim the
  mutex. A host started by hand claims it, or hands over to the running
  copy's widgets.
- The host's UI thread writes `H` every 5 s from a timer on the control
  window, so a frozen message loop is a hang. It writes `X` before an exit
  on purpose: tray Exit, or `WM_ENDSESSION` at logoff and shutdown.
- The supervisor waits on the process handle until the next heartbeat is
  due: no polling. An exit after `X` is clean, and the supervisor exits too.
  Any other exit (code 0 included) is a crash. No heartbeat for
  `hang_timeout` is a hang: the host is terminated.
- A crash or hang restarts the host after 1, 2, 5, 10, 30 s (the last
  repeats). `max_restarts` ends within `crash_window` (default 3 in 2
  minutes, hangs included) stops it. The supervisor then writes a report
  naming the loop, shows one message box saying where the report is, and
  exits.
- A restarted host gets `ZENITH_RESTARTED=<n>` and shows "Zenith restarted
  after a problem" at most once per 10 minutes, tracked in
  `session/state.toml` with `clean_exit`.
- The supervisor writes a report for a hang or a hard crash. A panic (exit
  code 101) has the host's own report, so the supervisor writes none. The
  newest 20 reports are kept.
- `--autostart` makes the supervisor wait `start_delay` before the first
  start. Restarts never wait it.
- The decisions live in `zenith-supervisor`, which has no Windows code; the
  process and the pipe are behind its `Host` trait.

**Consequences.**

- The supervisor and the host write different log files, except the two
  "Zenith started" and "Zenith stopped" lines in `activity.log`.
- A debug build has a test host (`ZENITH_DEBUG_HOST`) and a fast,
  dialog-free supervisor for tests (`ZENITH_DEBUG_SUPERVISOR_FAST`,
  `ZENITH_DEBUG_MUTEX`). The integration tests run the real exe with these
  and never open a window.
- Not built: minidumps (`write_minidump` is read and not acted on yet), safe
  mode (M3), "View report" in the notice (a notification can't carry a
  button yet).

---

## ADR-031 · The settings pipe: one duplex pipe per session and data folder, TOML messages

**Status:** Accepted 2026-12-20 · **Milestone:** M2 · **Date:** 2026-12-20

**Context.** The settings window is its own process (ADR-002, ADR-009), so
everything it shows and changes crosses to the host. FEAT-0030 builds the
link; [specs/settings-app.md](specs/settings-app.md) §4.1 is the spec.

**Options.**

| Option | For | Against |
|---|---|---|
| **One duplex named pipe the host serves, overlapped, with length-prefixed frames** | Local only; one connection to reason about; a reader and a writer thread can share it; snapshots and messages on one channel | Overlapped I/O to write; the host needs a thread to read and one to write |
| Two one-way pipes (as the heartbeat is one) | Plain blocking I/O on each | Two names, two security checks, two connections that can half-break |
| `WM_COPYDATA` between windows | No threads | Needs the host's control window to answer synchronously on the UI thread, which a slow window would stall; no streaming |

| Encoding | For | Against |
|---|---|---|
| **TOML through `toml_edit`** (already in `zenith-core`) | No new dependency; readable in a log; the same reader style as `config.toml` | Hand-written encode and decode per message |
| serde + `postcard` or `bincode` | Derived | A new dependency and serde in `zenith-core` for one link |

**Decision.**

- Pipe `\\.\pipe\ZenithDesklet.Settings.<session id>.<FNV-1a of the data
  folder, lower-cased>`: two portable copies never meet, and a window finds
  a restarted host by name. One instance, `FILE_FLAG_FIRST_PIPE_INSTANCE`,
  `PIPE_REJECT_REMOTE_CLIENTS`, duplex, overlapped, 64 KiB each way.
- An explicit DACL, `D:P(A;;GA;;;<this user>)(A;;GA;;;SY)`. A pipe's
  default security lets everyone *read*, which on a duplex pipe would let
  another user take the one instance.
- Each end checks that the process at the other end runs this same exe
  (`GetNamedPipe{Server,Client}ProcessId`, then `QueryFullProcessImageNameW`)
  before it trusts a byte. The window connects with
  `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`.
- Frames: `u32` LE length, a kind byte, the body. Kind 0 is a message
  (TOML, at most 64 KiB), kind 1 a snapshot (at most 16 MiB). The length is
  checked before anything is allocated. Anything else closes the
  connection with one `error` line; the host carries on.
- The host's `settings-ipc` thread accepts and reads; `settings-ipc-out`
  writes what the UI thread queues. The UI thread never touches the pipe.
- The host spawns `--settings` with `--data-dir` and keeps the child, so a
  second request becomes `AllowSetForegroundWindow` and a `Focus` message.
  A second launch of the exe now opens Settings instead of showing every
  widget. On an exit on purpose the host sends `Exit` and the window closes.

**Consequences.**

- `--settings` holds the mutex `Local\<pipe name>`: one window per data
  folder.
- ADR-030's heartbeat pipe keeps the default security. It is inbound, so a
  reader finds nothing to read, but another signed-in user could still take
  its one instance; the same explicit DACL would close that. Not changed
  here: it is M1's code and a follow-up of its own.
- `--self-test` round-trips every message over a real pipe without a window.

## ADR-032 · The `zip` crate writes Export Logs' zip, deflate only

**Status:** Accepted 2026-12-23 · **Milestone:** M2 · **Date:** 2026-12-23

**Context.** Export Logs (FEAT-0037,
[specs/settings-app.md](specs/settings-app.md) §4.8) writes a zip of
`logs/` and `crash/` for the user to attach to a bug report. DESIGN §2
already names `zip` as the packaging crate for `.zdpack` (M3); this is the
first thing that needs it.

**Options.**

| Option | For | Against |
|---|---|---|
| **The `zip` crate, `default-features = false`, `deflate-flate2-zlib-rs`** | The crate DESIGN §2 names, so M3's import and export use what is already vetted; `flate2` with `zlib-rs` is in the tree already (through `png`); MIT | Six new packages in `Cargo.lock`, most of them optional parts this build never compiles |
| Our own writer over `flate2` and `crc32fast` | No new package; a write-only zip is about a hundred lines | A second zip implementation once M3 brings the crate in for reading; our own bugs in a file format other programs must open |
| Stored (uncompressed) entries, our own writer | Trivial | Logs are text: 60 MB where 4 MB would do |

**Decision.**

- `zip = { version = "9.10.1", default-features = false, features =
  ["deflate-flate2-zlib-rs"] }`, in `zenith-log` only, which owns the logs
  and their redaction. No encryption, no other compression, no time crate:
  entries carry the zip format's default date.
- It is used to **write** here. Reading a zip someone else made — the
  `.zdpack` import, with its size limits and zip-slip checks (DESIGN §6.5) —
  is M3's, and gets its own review; the test here reads back only the zip
  it has just written.
- The zip is written as `logs-<stamp>.zip.part` beside its final name and
  renamed when whole, so a failure leaves nothing behind.

**Consequences.**

- `cargo deny check` covers the new packages like any other; the gate ran
  it when this landed.
- `zenith-settings` now depends on `zenith-log` (a path dependency) for the
  line parser and the follower. `zenith-log` stays free of Windows code.

---

## ADR-033 · A `zenith-skin` crate reads skins: declarative TOML, the built-in skin inside the exe

**Status:** Accepted 2026-12-25 · **Milestone:** M3 · **Date:** 2026-12-25

**Context.** Until M3 the seven widgets are Rust functions in
`zenith-render`, and three of them need more than a fixed tree: the clock
changes with its face and switches, the calendar repeats a cell 42 times,
and Disk Space has a row per drive and grows with them. Those are function
pointers in `Definition` today (`Shape`, `Looks`, `configure`). M3's first
exit criterion is the same widgets from files
([specs/skin-format.md](specs/skin-format.md), FEAT-0045), and DESIGN §15
already names the crate.

**Options.**

| Option | For | Against |
|---|---|---|
| **Declarative TOML: `when`, `repeat`, `[[size]]` and `[[resize]]`** | Covers all seven with no code in a skin; every mistake has a file and a line; nothing to sandbox; a fuzzer has one parser to break | Four small constructs to specify and test; a widget that needs real logic waits for a script |
| A Rhai script builds each widget's tree | Any layout is possible | Code runs to draw the built-in clock; the sandbox (FEAT-0047) would have to come first; errors are run-time, not load-time |
| Keep the three dynamic widgets in Rust, files for the rest | Least work | Two kinds of widget for ever; a user cannot copy and change the clock |
| Nested TOML tables for the tree | Mirrors the tree | `[[root.children.children.children]]` at depth; one misplaced header moves a subtree silently |

**Decision.**

- A new crate, `zenith-skin`, with no Windows code, depending on
  `zenith-core` and `zenith-render`. It owns the schema, the loader, the
  embedded built-in skin and the one `resolve` function.
- Elements are written flat, each naming its group with `in`.
- Parsing is `toml_edit`, already in the tree for the config, because it
  gives the position of every key for messages. No new dependency.
- The built-in skin's files live in `skins/zenith-nova/` in the
  repository, are embedded with `include_str!`, drawn from the embedded
  copy, and written to `ZenithDeskletData/skins/zenith-nova/` as a
  read-only reference that is put back when it differs (ROADMAP question
  19).
- `skin.toml` carries `format = 1`.

**Consequences.**

- `zenith_render::widgets::Definition` loses its function pointers and
  `&'static` strings and becomes plain data; the host, the settings pipe
  and the Settings gallery change where they used them.
- The golden images of M1 and M2 are the test that the files say what the
  Rust said: they must not change.
- A change to a built-in widget is now a change to a file under
  `skins/zenith-nova/`, and to the format's spec when it needs a new key.
- Interacts with ADR-032 (`zip`, for packs in FEAT-0048) and with the
  Rhai decision still to be recorded for FEAT-0047.

---

## ADR-034 · A `watch` thread reloads skins and `config.toml` on Windows' change notification

**Status:** Accepted 2026-12-25 · **Milestone:** M3 · **Date:** 2026-12-25

**Context.** M3's second exit criterion is that an edit to a skin's file or
to `config.toml` reaches the desktop within a second, without a poll, and
that a broken edit keeps the last good version
([specs/hot-reload.md](specs/hot-reload.md), FEAT-0046). The host's threads
(DESIGN §3) had none that waits on the file system, and the UI thread never
blocks or reads a file.

**Options.**

| Option | For | Against |
|---|---|---|
| **One `watch` thread on overlapped `ReadDirectoryChangesW`** | No poll and no cost while nothing changes; one thread for both folders; reading and validating happen off the UI thread; no new dependency (the `windows` crate is already in `zenith-platform-win`) | One more thread in the host; a notification buffer to parse by hand |
| The `notify` crate | Less code of ours | A new dependency and its tree for one Windows call; it starts its own thread anyway; `cargo deny` surface grows |
| The scheduler thread checks modification times | No new thread | It is a poll, which the criterion and the threading rules forbid; a second's delay at best |
| Read on the UI thread when woken | No shared state | File reads and TOML parsing on the thread that must never block |

**Decision.**

- `zenith_platform_win::watch` wraps the Windows call: folders opened with
  a recursive flag each, a wait with a timeout, and a stopper event. It is
  the only place that touches the API.
- The host starts one thread named `watch` (`apps/zenith/src/reload.rs`)
  on `<data>/skins/` (recursive) and on the data folder itself, where only
  `config.toml` counts. After a change it waits for 200 ms of quiet, reads
  what changed, and wakes the UI thread with the message the settings pipe
  already uses. The UI thread only swaps in what was read.
- Zenith's own saves of `config.toml` are told from a hand edit by a hash
  of the file that the save thread records after each write.
- There is no polling fallback. If the watcher cannot start, it is logged
  and a hand edit is read at the next start, as before.
- `layout.toml` is not hot-reloaded: Zenith writes it at every drag.

**Consequences.**

- The host has one more thread, idle in a wait until a file changes. It is
  stopped and joined when the host closes.
- A type that stops loading keeps its last good definition, marked, so a
  half-saved file never empties a widget.
- Everything else in the data folder (`layout.toml`, logs, the session)
  wakes the thread and is dropped at once, without the quiet wait.
- CR-0003 (skins hold the look) and FEAT-0048 (packs) build on this: a
  skin written by Settings or an import is picked up by the same thread.

---

## ADR-035 · The look and the layout are kept in the current skin's folder, not in `config.toml`

**Status:** Accepted 2026-12-25 · **Milestone:** M3 · **Date:** 2026-12-25

**Context.** Through M2 the look was spread over `config.toml`
(`[appearance]`, `[fonts]`) and a top-level `layout.toml` (each widget's
place and own style). The owner asked on 2026-12-23 for the look to belong
to skins: one current, changes saved to it, skins made, duplicated and
deleted, the built-in one always there to go back to (CR-0003,
[specs/skins-hold-the-look.md](specs/skins-hold-the-look.md)). That is a
change of storage format, and files written by M2 exist.

**Options.**

| Option | For | Against |
|---|---|---|
| **`look.toml` and `layout.toml` in `skins/<id>/`, `[skin] current` in `config.toml`** | A skin is one folder to copy, export or delete; the two files keep the formats they had, so one reader and one writer serve both; `config.toml` is left with the app's behaviour only | A one-time move of existing files; two more files a skin may hold |
| Keep the files where they are and store skins as named sections inside them | No move | One file grows with every skin; a skin cannot be shared as a folder; a mistake in one skin breaks all |
| One `skin.toml` holding manifest, look and layout | One file a skin | Zenith would rewrite, at every drag, a file an author edits by hand and the watcher reloads |

**Decision.**

- A skin's look is `skins/<id>/look.toml` (`[appearance]` and `[fonts]`,
  the skin's keys only) and its layout `skins/<id>/layout.toml`, in the
  formats `config.toml` and `layout.toml` had. `config.toml` gains `[skin]
  current`.
- The theme of the Settings window and the menus, the animation switch,
  the Settings font and everything about startup, recovery, logging and
  snapping stay in `config.toml`.
- Zenith Nova is read-only and is not a folder Zenith writes: the first
  change while it is current makes "Zenith Nova (Custom)" and switches to
  it. A copy never takes the place of a skin that is there.
- The seven built-in widget types belong to the app; a copy of a skin does
  not copy their files (owner, 2026-12-25).
- Once, at the first start of this version, the old files are copied to
  `session/before-skins/`, moved into a first skin of the user's, and
  taken out of their old places.

**Consequences.**

- A data folder written by an earlier build is changed at its first start
  with this one; an earlier build then finds no look and no layout in the
  old places. The copies in `session/before-skins/` are the way back.
- `session/last-good/` keeps `config.toml` and the current skin's
  `layout.toml`.
- Packs (FEAT-0048) export and import this folder, and must leave out what
  is personal in it (spec §4.9).
- The watcher (ADR-034) ignores `look.toml` and `layout.toml`, which
  Zenith writes itself.

## ADR-036 · Rhai for skin scripts, and approvals kept in a file of the app's

**Status:** Accepted 2026-12-26 (built in FEAT-0047; each limit has a test) · **Milestone:** M3 · **Date:** 2026-12-25

**Context.** DESIGN §6.5 gives a skin an optional script for a data source
of its own, sandboxed, and asks that sensitive providers and network hosts
be declared and approved. FEAT-0047 builds it
([specs/scripts-and-permissions.md](specs/scripts-and-permissions.md)).
That is a new dependency and a new file in the data folder. A skin is
untrusted, the user's own included (owner, 2026-12-25).

**Options.**

| Option | For | Against |
|---|---|---|
| **`rhai` (1.27, MIT OR Apache-2.0)** | Pure Rust, no native code and no build script that fetches anything; an interpreter with limits on operations, call depth and the size of strings, arrays and maps built in; nothing reaches the machine unless the host registers a function for it | An interpreter's speed, which a sample every few seconds does not feel; no single memory cap; adds its dependencies to the exe |
| A WASM runtime | Stronger isolation, any source language | A far larger dependency; authors need a compiler; DESIGN already names it as a later possibility |
| Lua through `mlua` | A known language | C code in the build, against the portable static exe; the sandbox is ours to assemble |
| No scripts, only declared formulas | Nothing to sandbox | An author cannot add a data source, which G4 promises |

**Decision.**

- `rhai` in `zenith-skin` only, with `sync` (the engine goes to a worker
  thread), `no_module` (no `import`) and `no_time` (the clock comes from a
  host function); `eval` disabled as a symbol; the `unchecked` feature
  never enabled, since it removes the limits.
- A script gets only the functions the spec's §4.2 lists. The limits are
  the numbers of its §4.3, and each has a test that hits it.
- Memory is bounded, not capped (owner, 2026-12-25): Rhai does not check
  a map as it gains a key, so one sample is bounded by its operations and
  the string limit, and what is kept between samples by a 256 KiB limit
  on `state` that Zenith counts itself. A counting allocator for the whole
  exe, the only true cap, was offered and not chosen.
- `http_get`'s rules are built now and its fetch in M4 with ADR-006's
  client (owner, 2026-12-25).
- What the user allowed is kept in `ZenithDeskletData/approvals.toml`, by
  skin id, written by the save thread; a skin has what is both asked now
  and approved, so a new ask starts unapproved. It is
  the app's file: a skin cannot bring approvals and a pack never carries
  them.
- Approval is given on Settings → Skins (owner, 2026-12-25).

**Consequences.**

- `cargo deny` must pass with the new crates; the exe grows, and the
  perf-smoke numbers are read again once a script runs.
- A changed script file keeps its skin's approval; a new ask does not
  have one.
- Moved to Accepted when the limits' tests pass and the feature list above
  is confirmed against the crate as built.

## ADR-037 · The `.zdpack` format, read with the `zip` crate under limits, and no hash inside it

**Status:** Accepted 2026-12-26 (built in FEAT-0048; the item's tests pass) · **Milestone:** M3 · **Date:** 2026-12-26

**Context.** FEAT-0048 builds pack export and import
([specs/packs.md](specs/packs.md)). DESIGN §6.6 sketched the file before
skins held the look (ADR-035) and named `sha2` beside `zip` (§2). A pack is
the one thing Zenith reads that a stranger made as a whole archive.

**Options.**

| Option | For | Against |
|---|---|---|
| **`zip` to read as well as write, our own checks before any byte is written, no hash** | The crate is in the tree and reviewed for writing (ADR-032); the zip's CRC of each entry already catches damage; no new package | The checks are ours to get right: the spec lists them and FEAT-0049 fuzzes them |
| The same, with `sha2` and a hash of the contents in `manifest.toml` | What DESIGN §6.6 said | A hash kept inside the file it covers proves nothing about who made it, and whoever changes the file changes the hash; a new dependency for no check a user can rely on. `sha2` comes with the updater (M4), where the hash is published apart from the file |
| The crate's own `extract` into the folder | Least code | It decides the paths; the rules here (device names, extensions, places, sizes) are stricter than its own |

**Decision.**

- The file is the layout of specs/packs.md §4.1: `manifest.toml` with
  `[pack] format = 1`, `skins/<id>/…`, and for a backup `config.toml` and
  `wallpapers/`. It replaces DESIGN §6.6's sketch.
- `zenith-skin` takes `zip` with the line `zenith-log` has (ADR-032) and
  uses it to write and to **read**. No encryption
  and no compression but deflate and stored: the build has no other.
- Nothing is extracted by the crate. Every entry's name passes one check
  function, the sizes pass the limits of §4.3 before anything is written,
  and each entry is read through a counter that does not trust the size the
  zip declares.
- No hash in the manifest and no `sha2` until the updater.
- Extraction goes to `session/import/` and is renamed into `skins/` when
  whole; what a Replace removes goes to `session/before-import/`.
- The host gets no new thread: its save thread does an export and an
  import, so no save runs while a pack is moved in. The settings process
  checks a chosen pack for the review on a `pack-check` thread, which only
  reads, as `log-export` does there.
- A pack never carries approvals (ADR-036), and a skin from a skin pack is
  marked `imported = true` by the importer, never by the pack.

**Consequences.**

- DESIGN §2's packaging row and §6.6 change with this ADR.
- The limits are numbers a user can meet (a 21 MiB picture); the refusal
  names the entry and the limit.
- Moved to Accepted when the tests of the item's Test box pass.

## ADR-038 · Fuzzing on stable with a seeded mutator of our own, in the ordinary tests

**Status:** Accepted 2026-12-26 (the owner chose it; built in FEAT-0049) · **Milestone:** M3 · **Date:** 2026-12-26

**Context.** DESIGN §16 says `cargo fuzz` for the importer, the TOML loader
and the Rhai host functions. This machine, and both CI runners, have the
stable toolchain only; `cargo fuzz` needs nightly and libFuzzer, which is
poorly supported on Windows MSVC, and it would not run in the gate.

**Options.**

| Option | For | Against |
|---|---|---|
| **A seeded mutator in `zenith-skin/tests/fuzz.rs`, no new package** | Runs on stable, on Windows, in `cargo test` on both forges; the same inputs every time, so a failure repeats; nothing for `cargo deny` to review | Not coverage-guided: it finds what a changed corpus reaches, not what a search for new branches would |
| `proptest` | Shrinks a failing input | About ten packages in the lock file; still not coverage-guided |
| `cargo fuzz` on nightly | Coverage-guided, the strongest | A second toolchain; may only run under Linux or WSL; outside the gate, so it would run when somebody remembers |

**Decision.**

- One test file, three targets: the loaders (`load_manifest`,
  `load_widget` and what is made of a widget, and `config::load` and
  `layout::load` for the files a pack brings), the pack importer
  (`inspect` then `import` into a data folder), and the script sandbox
  (compile, then three samples).
- The corpus is the built-in skin's files, `tests/corpus/`, and a pack of
  each kind exported in the test. Inputs are changed as bytes, as TOML (a
  value, a key, a line, a whole table), and for packs by building a zip
  whose entry names are put together from hostile parts.
- A target must do more than not panic: a loader's error names its file
  and a line of it; an import leaves nothing outside the data folder,
  never changes `approvals.toml`, lands files only where a pack's may go,
  and when refused or cancelled leaves the folder as it was; a script's
  sample ends in time and inside the limits on what it publishes.
- A short run of each target is an ordinary test with a fixed seed, and
  asserts that it took some inputs as good and refused some. The timed
  runs are ignored tests (`ZENITH_FUZZ_SECONDS`, `ZENITH_FUZZ_SEED`).
- An input that fails is written to the temp folder and named. It goes
  into `tests/corpus/found/` and `what_was_found_stays_fixed` before its
  fix.

**Consequences.**

- DESIGN §16's fuzzing line changes with this ADR.
- "Fuzzed without a crash" (M3's exit criterion 10) means this fuzzing. A
  coverage-guided run under Linux remains possible later and would be a
  new ADR.

## ADR-039 · Patterns in log filters: `regex-lite`

**Status:** Accepted 2026-12-26 (the owner chose text and patterns) · **Milestone:** M3 · **Date:** 2026-12-26

**Context.** The Log Scroller's filters, highlights and custom line formats
need regular expressions (DESIGN §7.3). Nothing in the workspace has them.

**Options.**

| Option | For | Against |
|---|---|---|
| **`regex-lite`** | No dependencies, small, from the authors of `regex`; matching time is bounded by pattern and text, so a pattern can't hang the feed | Slower than `regex`; case folding and classes are ASCII |
| `regex` | Fast, full Unicode | Several packages and a larger exe |
| Plain text only | No package | No custom line formats |

**Decision.** `regex-lite`, in `zenith-providers` only. Patterns are at most
256 characters and compiled once.

**Consequences.** `\w` and ignoring case know ASCII letters only.

## ADR-040 · Log sources: a feed thread, a size check, and child processes for WSL, SSH and commands

**Status:** Accepted 2026-12-26 (the owner asked for WSL, SSH and the like) · **Milestone:** M3 · **Date:** 2026-12-26

**Context.** Log lines arrive when they arrive, not at an interval, and some
come from another system. DESIGN §7.3 had `command` as later. Windows'
folder notifications were measured: five writes to a file its writer held
open gave none; the same writes flushed to disk, or each with its own open
and close, gave five.

**Options.**

| Option | For | Against |
|---|---|---|
| **A `log-feed` thread; a size check twice a second; `wsl.exe` and `ssh.exe` as children** | Misses nothing; uses the user's own SSH keys, config and known hosts; no SSH code in Zenith | Two small checks a second for each followed file, a poll; needs Windows' OpenSSH client |
| The same with notifications beside the check | Nothing more: the check already sees every write | One more thread and a second way for a line to arrive |
| Notifications only | Nothing at all when idle | Misses live lines from most servers |
| An SSH library | No child process | Keys, passwords and host keys become Zenith's to handle; many packages |
| `\\wsl$\` paths as files | No child | No notifications across it |

**Decision.** The first; one thread a source, each waiting when the feed's
bounded channel is full, so nothing is dropped. A child is started without a shell, hidden, with no
input, in a job that ends its tree with Zenith. SSH runs in batch mode.
Sources are approved by being chosen in Settings and kept in
`approvals.toml`; a pack never brings a `wsl`, `ssh` or `command` source.

**Consequences.**

- `security.md`'s network rule gains SSH to hosts the user added.
- `threads-and-scheduling.md` gains the threads, and the size check as its
  one stated poll.

## ADR-041 · The Code Scroller reads on a thread of its own, and colours code itself

**Status:** Accepted 2026-12-27 · **Milestone:** M3 · **Date:** 2026-12-27

**Context.** DESIGN §7.5 planned a `textfile` provider that the scheduler
wakes when the widget publishes how far it has read. Providers sample at an
interval and are shared; this text has one reader, one place, and is needed
when a page moves.

**Options.**

| Option | For | Against |
|---|---|---|
| **A thread a widget, asleep until its page has moved** | One place for the open file, its decoder and the open comment; no polling; nothing runs while the page stands | One more sleeping thread for each Code Scroller (5 at most) |
| The provider with a `consumed` value | No new thread | A provider that reads what a widget writes, against the rule that neither knows the other; work at an interval |
| `syntect` for the colours | Every language | A large dependency for an effect |

**Decision.** The first, with a small tokeniser in `zenith-providers`.

**Consequences.**

- `threads-and-scheduling.md` gains the thread.
- The tokeniser is for the eye: it does not parse, and an unusual line may be
  coloured wrongly.
- `layout.toml` may hold a `source` and a `place`; packs carry pasted texts
  under `widgets/`; `approvals.toml` gains `[opened_files]`.

## ADR-042 · The Dock is a widget with one element, and its items are the user's

**Status:** Accepted 2026-12-27 · **Milestone:** M3 · **Date:** 2026-12-27

**Context.** A dock needs a place on an edge, room for a label outside its bar,
icons from the shell, and to get out of the way of a full-screen app.

**Options.**

| Option | For | Against |
|---|---|---|
| **A widget type `dock` with one `dock` element** | Theme, backgrounds, entrance, preview, Settings pane and packs come with it; skins can style it | Its window is larger than its bar, so the panel is painted over the bar only |
| A window of its own beside the widgets | Free of the widget rules | A second renderer, pane and preview |
| Polling the window in front for a full-screen app | No app bar | A poll, against the redraw and scheduling rules |

**Decision.** The first. Its items are in the instance's settings, never in a
skin's definition. One `dock` thread fetches icons and keeps them in
`cache/icons/`; each launch has a short-lived thread. The control window
registers as an app bar without a position only to be told of full-screen apps.

**Consequences.**

- `threads-and-scheduling.md` gains the threads.
- `approvals.toml`'s `[opened_files]` also holds what a dock may open.
- `layout.toml` may hold `items`; an export without paths writes them empty.

## ADR-043 · Other calendars come from `icu_calendar`

**Status:** Accepted 2026-12-27 · **Milestone:** M3 · **Date:** 2026-12-27

**Context.** The owner asked for the Islamic, Chinese, Greek, Maya and other
suitable calendars on the Calendar widget. The Chinese, Korean and Umm al-Qura
calendars go by tables or astronomy, not by a formula.

**Options.**

| Option | For | Against |
|---|---|---|
| **`icu_calendar` 2.4 without its default features** | The Unicode project's own; pure Rust; has the tables; Unicode-3.0, already allowed | Ten small packages |
| Windows' `GetCalendarInfoEx` | No package | No Persian, Coptic, Ethiopian or Indian; Windows-only, against the crate rule for a provider that computes |
| Our own formulas | No package | The three above would be tables to keep right |

**Decision.** The first. Month names are ours, in Latin letters. The Maya and
Attic calendars are computed here: the library has neither.

**Consequences.**

- One `calendar` provider publishes every system once a day, so a widget that
  changes its calendar shows it at once. `session/values.bin` keeps only the
  Gregorian one.
- Tables run out centuries from now; the library then calculates.

## ADR-044 · A thread of its own waits for windows that come and go

**Status:** Accepted 2026-12-27 · **Milestone:** M3 · **Date:** 2026-12-27

**Context.** The dock marks the apps that are running and brings their windows
to the front. Windows tells of windows through `SetWinEventHook`, which calls
back on the thread that asked, while that thread takes messages.

**Options.**

| Option | For | Against |
|---|---|---|
| **A thread `app-windows` with a message loop** | Listing windows and asking after their processes is off the UI thread | One more thread, while a dock is shown |
| The hook on the UI thread | No thread | Every window that opens anywhere would have the UI thread open its process |
| A list every second | Simple | A poll |

**Decision.** The first, only while a dock is shown. It hears of windows
destroyed, shown, hidden, cloaked and uncloaked, not of titles or focus, which
change all the time: those are asked for when the user clicks.

**Consequences.**

- `threads-and-scheduling.md` gains the thread.
- A window's program is asked for with the least right there is
  (`PROCESS_QUERY_LIMITED_INFORMATION`); no title or program is logged.
- `windows` gets four more features; no new package.

## ADR-045 · Window effects are drawn from DWM thumbnails in pieces

**Status:** Accepted 2026-12-28 · **Milestone:** M3 · **Date:** 2026-12-28

**Context.** The owner wants an app's window to pour out of its dock icon and
back, as macOS' Genie does (FEAT-0069). Windows lets no program bend another's
window.

**Options.**

| Option | For | Against |
|---|---|---|
| **DWM thumbnails, one a piece** | Documented; drawn by the GPU; works for a minimised window; Zenith need not read the picture | Pieces are upright rectangles only |
| `PrintWindow`, then our own drawing | Any shape | A minimised window has no picture; slow for a large one; Zenith holds what the window shows |
| Windows.Graphics.Capture | Any shape | A yellow border; nothing from a minimised window; a consent matter |

**Decision.** The first. A clear, click-through window over the monitor has up
to 180 thumbnails of the app's window, each showing one piece of it, moved once
a frame. It lives on a thread `window-effect` that ends with the effect. The
app's own minimise animation is switched off with
`DWMWA_TRANSITIONS_FORCEDISABLED` meanwhile, and on again afterwards.

**What the spike found** (Windows 11 26300, a window of another process, both
off-screen, while this PC was building): the attribute was accepted for the
other process' window; registering and moving 60 and 120 thumbnails never
failed, shown or minimised, at 3 to 6.5 ms a frame; with 240 some updates
failed. Measured again with the PC at rest: 120 in 5.9 ms, 200 in 10.1 and 240
in 12.0, none failed, and more than that misses frames. So 180 pieces is the
most, cut close together where a curve needs them. Seen on screen the same day (one picture, on
the owner's word): the curve is right, and a layered, click-through window with
`WS_EX_NOREDIRECTIONBITMAP` is clear between the pieces. A minimised window
keeps its picture, however long ago it was minimised; one that was never drawn,
because its app started minimised, has only a small stand-in with an icon
(200 × 103), told by its size, and goes without an effect.

**Consequences.**

- `threads-and-scheduling.md` gains the thread.
- The live picture shows an app laying itself out when it comes back, which
  flickered with Chrome, Edge and apps built like them. So that part of the
  screen is copied right before, shown still over the window for 0.22 s and
  faded out in 0.14 s, on the owner's word (2026-12-28). That copy is in memory
  only, and is gone with the effect.
- A picture is as large as what is seen of a window, but its parts are counted
  from the corner of the border nobody sees (7 px at the left at normal size, 8
  at the left and top maximised, at 100 percent). Without that the picture sat
  that far off and the window jumped when it took over.
- **What a window showed when it was minimised from the dock is kept, on the
  owner's word (2026-12-28).** Chrome and Edge drop their page once they are
  minimised, at times within the effect, and the live picture went black: seen
  in 2 of 3 runs filmed with a test window. So the way in shows a picture taken
  with `PrintWindow`, and the way out the same one, kept meanwhile. In memory
  only, never in a file or a log, packed (XPRESS), of the last 8 windows; gone
  when the window comes back or closes, when no dock is shown, and with Zenith.
  A window minimised otherwise, one that shows only black to `PrintWindow`
  (protected video) and one whose app doesn't answer within 0.1 s are drawn
  from the live picture.
- Pieces are moved one after the other, so a frame could show some of them
  where they were: rows of up to 164 px were empty. They are put in place in a
  second, cloaked window, which then takes over.
- `GetWindowPlacement` has a snapped window's place from before it was snapped.
  One minimised from the dock is remembered where it was.
- An app that had switched its own animation off has it on after an effect:
  Windows does not say what the attribute was.
- The shapes are plain arithmetic in `zenith-render`, tested without a window.

## ADR-046 · A dock item's own icon is a copy in `icons/`

**Status:** Accepted 2026-12-28 · **Milestone:** M3 · **Date:** 2026-12-28

**Context.** The user can choose a picture for one item on the dock. An item is
also what a pack may bring, and a pack is not trusted.

**Decision.** The chosen picture is decoded, made to fit 256 px, and written to
`ZenithDeskletData/icons/<hash>.png`. The item keeps that file name; anything but
16 hexadecimal digits and `.png` is read as no icon.

**Instead of** the path of the picture: it would stop working when the picture is
moved, would not go along with a portable folder, and would let a pack have Zenith
open a file, or a network share, of the pack's choosing.

**Consequences.** An exported dock has the names without the pictures, so its items
arrive with their apps' own icons. A copy stays when its item goes: at most
256 × 256 pixels each, and another item may use it.

## ADR-047 · Files dropped on the Dock, a carried icon's window, and folders

**Status:** Accepted 2026-12-28 · **Milestone:** M3 · **Date:** 2026-12-28

**Context.** The Dock takes files from File Explorer, lets an icon be dragged off
it, and shows what is in a folder. All three need something a widget's window
does not have: it takes no drops, draws nothing outside itself, and never has the
keyboard.

**Decision.**

- Drops come as `WM_DROPFILES`, which a dock's window alone asks for.
- An icon that left the bar is drawn in one small window that lets every click
  through, made when it leaves and gone when it is let go. The puff is a dozen
  pictures made beforehand, shown by that window's timer.
- An open folder is a widget window like the others, under a key of its own that
  no layout has. It differs in one thing: it may have the keyboard, so Esc and a
  click elsewhere close it as they do a menu.
- Two threads that end by themselves: `dock-drop` looks at what was dropped,
  `folder` reads a folder and fetches its icons.

**Instead of**

- an OLE drop target, which would also take links and show a gap where the drop
  goes. It needs OLE on the UI thread and calls back into it while another
  program waits. Nothing asked for needs it, and it can replace the message
  later;
- a larger window for the Dock, for an icon to be carried in: clear or not, it
  would be drawn whole at every move;
- a system menu for a folder: it can't be a grid or a fan.

**Consequences.** Windows sends no drop from a program without administrator
rights to one with them, so a Zenith started as administrator takes none. Hide
All, Restart Widgets and the like reach an open folder too, and close it.

## ADR-048 · An app's windows are shown as small still pictures

**Status:** Accepted 2026-12-29 · **Milestone:** M3 · **Date:** 2026-12-29

**Context.** The owner wants the windows of an app that has several shown as a
folder's entries are, with a picture of each, in views that turn, tilt and fold
them (FEAT-0075).

**Decision.** Each picture is taken once with `PrintWindow` when the view opens,
shrunk at once and drawn by `zenith-render` like an icon. A thread of its own
(`dock-windows`) takes them, since an app is asked to draw itself and may be
slow; one that doesn't answer within 0.1 s has its app's icon, as has one that
forbids being recorded. A minimised window can't draw itself: it has the picture
kept when it was minimised from the dock (ADR-045), or else the last one Windows
has: a DWM thumbnail of it is drawn in a window of ours off the screen and taken
from there with `PrintWindow` (about 0.1 s; found 2026-12-29, when an app whose
windows were minimised from the taskbar had only icons).

**Instead of** DWM thumbnails, which are live: they are upright rectangles over
our own drawing, so they can't be tilted, turned or cut to a hexagon, nor have a
title over them, and they would lie beside every opening effect.

**Consequences.** The pictures don't change while the view is open. They are in
memory only and gone when it closes, never in a file or a log. Tilted cards are
drawn pixel by pixel in our own code: `tiny-skia` has no perspective.

## ADR-049 · Previews of files come from Windows

**Status:** Accepted 2026-12-29 · **Milestone:** M3 · **Date:** 2026-12-29

**Context.** The owner wants a preview of the files in a folder on the Dock, for
the kinds File Explorer has one for (FEAT-0076). Until now no file in such a
folder was opened.

**Decision.** `IShellItemImageFactory` with `SIIGBF_THUMBNAILONLY`, on the
`folder` thread after the icons and on `dock-preview` for the larger one. A file
that is only in the cloud is asked for with `SIIGBF_INCACHEONLY` too, so that
looking into a folder downloads nothing. Both are switches the user has.

**Instead of** decoding pictures ourselves, which is no help for videos, PDFs
and Office files, and would mean a second set of limits for the same thing.

**Consequences.** What opens a file is Windows or the preview handler of another
program, outside Zenith's own limits, as in File Explorer. Windows keeps the
previews in its cache in the user's profile; Zenith writes none, but this is the
one thing it causes to be written outside its data folder. A handler that hangs
holds up its thread and nothing else.

## ADR-050 · SVG icons are drawn with resvg

**Status:** Accepted 2026-12-29 · **Milestone:** M3 · **Date:** 2026-12-29

**Context.** Most icon packs are SVG files, and the owner asked for PNG, ICO and
SVG (FEAT-0061). Windows draws SVG only through Direct2D, whose support is partial.

**Decision.** `resvg` 0.51 without any of its default features: no text, no
pictures inside a drawing, no packed files. It draws with the `tiny-skia` this
project has already. Its licence is Apache-2.0 or MIT. It is in `zenith-render`,
with these limits, since a pack is someone else's:

- 2 MB a file, 64 groups in one another, 32 parts that repeat another, no
  entities;
- both ways a drawing can name a file are answered with nothing;
- a thread of its own for each, given up after 3 s. A thread can't be ended from
  outside, so after one such drawing no other is begun until Zenith starts again.

**Instead of** Direct2D's SVG, which leaves out much that icons use and would put
drawing into `zenith-platform-win`; or a converter the user runs first.

**Consequences.** Fifteen small crates more in the exe. A drawing with text in it
is shown without the text.

## ADR-051 · A window on the screen's edge, and a bar's space

**Status:** Accepted 2026-12-29 · **Milestone:** M3 · **Date:** 2026-12-29

**Context.** A dock that hides must know when the pointer touches the edge, and
rules/ui.md allows no polling for it. A dock that keeps its space must be one of
the bars Windows arranges (FEAT-0061).

**Decision.**

- A window of its own class (`ZenithEdge`) for each dock that hides, all but
  clear (alpha 1 of 255, because a window that is wholly clear gets no pointer),
  never activated, always on top, two pixels thick where the screen ends.
  `WM_MOUSEMOVE` and `WM_MOUSELEAVE` on it bring the dock out and let it go.
- `SHAppBarMessage` on the dock's own window only while Reserve Space is on, asked
  for anew only when the edge, the monitor or the thickness is another, so that
  the change of the work area that follows does not start it again.
- `EVENT_OBJECT_LOCATIONCHANGE` on the `app-windows` thread only while a dock hides
  When Covered. It comes for every window that moves; those that are not an app's
  are dropped at once, and the rest is told at most every 60 ms.

**Instead of** a mouse hook, which every movement of the pointer in every program
would go through; or `ABM_SETAUTOHIDEBAREX`, which gives an edge to one bar only and
would fail beside a taskbar that hides itself.

**Consequences.** What lies under those two pixels, along the length of the bar,
can't be clicked while the dock may hide. A file dragged to the edge does not
bring the dock out.

## ADR-052 · The host's last note, and the question safe mode asks

**Status:** Accepted 2026-12-29 · **Milestone:** M3 · **Date:** 2026-12-29

**Context.** Safe mode names the widget that kept crashing (ADR-011). A panic has a
report of its own, but a hard crash or a hang leaves nothing that says where the
host was. The answers need three labelled buttons, which neither a tray notice nor
a message box has.

**Decision.**

- 256 bytes of memory without a file, made by the supervisor and written by the
  host's UI thread as it begins and ends its work on a widget. The supervisor
  reads it only after the host has ended. A note costs a copy of 256 bytes and
  wakes nobody.
- The question is Windows' own task dialog (`TaskDialogIndirect`) on a thread of
  its own. Only version 6 of `comctl32.dll` has it, so the exe's manifest asks for
  that version, and the function is looked up instead of linked: the tests' exes
  have no manifest and would not start.
- One more byte on the heartbeat pipe, `R`: the host exits to be started again as
  usual.

**Instead of** a note on the heartbeat pipe, which would wake the supervisor at every
frame; reading spans out of the crash reports, which a hard crash and a hang don't
have; or a window of the settings app, which is more to go wrong when things already
have.

**Consequences.** Windows' message boxes and file dialogs in Zenith take the newer
look of version 6. A crash on a worker thread names no widget.

## ADR-053 · Windows' clipboard in Settings through the toolkit

**Status:** Accepted 2026-12-29 · **Milestone:** M3 · **Date:** 2026-12-29

**Context.** eframe is built without its default features, and the clipboard is one
of them. Without it a window has a clipboard of its own: copying from one field to
another worked, and nothing copied in another program could be pasted (BUG-0010).

**Decision.** eframe's `clipboard` feature, which brings `arboard` and, on Windows,
`clipboard-win`. Everything pasted passes `App::raw_input_hook` first, where signs
nobody sees are taken out.

**Instead of** reading the clipboard in `zenith-platform-win` and handing the text
to the toolkit: more code of ours for what the toolkit does, and copying out would
need the same again.

**Consequences.** Only the settings process touches the clipboard, and only when
the user presses the keys for it. The desktop's process and skins don't: reading it
there stays a sensitive provider that has to be approved (DESIGN §6.5).

## ADR-054 · Console Runner collections are plain TOML, played and never run

**Status:** Accepted 2026-12-30 · **Milestone:** M3 · **Date:** 2026-12-30

**Context.** The Console Runner shows someone typing commands and servers that
answer (FEAT-0077). Users want to write their own, and packs carry them, so the
format is a stranger's text on the user's desktop.

**Decision.**

- A collection is a TOML file with its own `format = 1`: steps with a command and
  an answer made of a fixed set of kinds. Placeholders come from a fixed list, of
  which only the time and the date say anything about this computer.
- The user's are files directly in `consoles/`, named by a plain `.toml` name.
  Only regular files are read, 256 KB at most.
- One thread, `consoles`, makes a whole round at a time and hands it over as a
  `Value::Table`. The `terminal` element does all the timing.
- It needs no approval: there is nothing in the format that could be allowed.

**Instead of** a Rhai script for each collection, which would need its limits and an
approval to print text; or a recording of a real terminal (asciinema), which can't
follow the settings for speed and colour and may hold what was really typed.

**Consequences.** A new kind of answer needs a new Zenith. An older one says which
line it does not know.

## ADR-055 · A panel's shape is one of a fixed set, set as an ordinary setting

**Status:** Accepted 2026-12-30 · **Milestone:** M3 · **Date:** 2026-12-30

**Context.** The owner asked for panels that are circles, hexagons, triangles and
more, with the content following the outline (FEAT-0041), app-wide and per
widget, and for skins to be able to start with one.

**Decision.**

- Zenith has a fixed list of shapes with names. A skin names one with `shape` in
  `[widget]`; it can't draw its own.
- The loader gives every widget but the Dock the settings `panel_shape`,
  `corner_radius`, `flip_across` and `flip_down`, as it does `padding`. They are saved, exported, shown in
  Settings and asked for by `when` like any other setting.
- `[appearance] panel_shape` is the app's choice and part of the skin's look. The
  user's choice always wins over the skin's.
- Layout inside a shape is the renderer's work, from the width the outline has at
  each height. Files stay as they are.

**Instead of** a path in the skin file, which would need limits and a layout that
can deal with any outline, holes and all; and instead of a largest rectangle
inside the shape, which is simple but leaves most of a triangle empty and is not
what the owner asked for.

**Consequences.** A new shape needs a new Zenith; an older one warns and draws the
rounded rectangle. A shape is another size, so choosing one resets a size the user
gave the widget.

## ADR-056 · The Wireframe's lines are our own drawing

**Status:** Accepted 2026-12-30 · **Milestone:** M3 · **Date:** 2026-12-30

**Context.** The Earth and the planet took 1.7 % of a 4-core PC where DESIGN §14
allows 1.5 % (BUG-0013). Nearly all of it was `tiny-skia` making an outline of
each thin line and filling it, four times a pixel's height. The owner: "Write
your own line drawing for wireframe but don't compromise quality."

**Decision.**

- `element/wireframe/lines.rs` works out, for each piece of a line, exactly how
  much of each pixel it covers, and adds that up.
- 64 points in each pixel tell which part was covered already: lines that cross
  count once there, lines side by side each count.
- Quality is a test, not a word: both ways are compared with 256 points a
  pixel, each tried against the pieces and joints as they should be. Ours must
  be the nearer one.
- Only the Wireframe uses it. Everything else stays with `tiny-skia`, as do the
  Wireframe's dot and every filled shape.

**Tried first.** Only the largest part a pixel had of any piece, and parts taken
as independent of each other. Both were quicker still, and worse than
`tiny-skia` where many lines meet (the tiger, the eagle).

**Consequences.** No new dependency. At 200 × 200 and 1.5 pixels wide the
47 shapes are off by 2 to 5 of 255 where `tiny-skia` was by 6 to 12, in a third
to nine tenths of its time. In the app the Earth went from 1.72 % of a 4-core
PC to 0.82 %, the planet from 1.70 % to 0.85 %. Every Wireframe picture changes
a little at its edges, also the one behind Uptime's dial; the golden images were
made again.
---

## ADR-057 · Where the place comes from: Open-Meteo's search, Windows Location, GeoJS

**Status:** Accepted 2026-12-31 (the IP service is the owner's to confirm) · **Milestone:** M4 · **Date:** 2026-12-31

**Context.** FEAT-0102 needs a search for a place by name, and two ways to
find the PC without the user typing: DESIGN §7.4 names the Windows Location
API and "IP geolocation" without choosing a service. The answers are JSON,
and nothing in the workspace read JSON yet.

**Decision.**

- **Search:** Open-Meteo's geocoding (`geocoding-api.open-meteo.com`), as
  DESIGN §7 already says for Weather. No key; free for non-commercial use;
  place names are GeoNames', credited on the page.
- **Windows:** `Windows.Devices.Geolocation`, in `zenith-platform-win`
  (`windows` features `Devices_Geolocation`, `Foundation`). Zenith asks for
  access and reads one position; it never opens or changes Windows' consent.
- **By IP:** GeoJS, `https://get.geojs.io/v1/ip/geo.json`. HTTPS only, no
  key, no rate limit stated, and it says it keeps no access logs. Passed
  over: ip-api.com (its free tier is `http://`, which the fetcher refuses),
  ipapi.co and ipwho.is (limits, and nothing said about logs), services
  that need an account (a key would have to be kept).
- **JSON:** `serde_json` in `zenith-providers`, without default features
  but `std`. MIT or Apache-2.0; `serde` was in the lock file already.
- All three are off until the user chose them; Manual is the default
  ([specs/location.md](specs/location.md)).

**Consequences.** Two more hosts Zenith may ask, each named on Data &
Privacy with its own switch. GeoJS runs behind Cloudflare and takes its
places from MaxMind's GeoLite: right to a city at best. Changing the
service is one address and one parser. Two short-lived threads, `location`
and `place-search` (DESIGN §3).

## ADR-058 · Weather from Open-Meteo's forecast, kept as it came

**Status:** Accepted 2026-12-31 · **Milestone:** M4 · **Date:** 2026-12-31

**Context.** DESIGN §7 names Open-Meteo for the Weather widget (FEAT-0103).
What is asked, how exactly the place is told, and what is kept for a PC
that is offline were open.

**Decision.**

- **One request a sample** to `https://api.open-meteo.com/v1/forecast`:
  the current temperature, apparent temperature, humidity, weather code,
  wind and day or night, and six days of codes, highest and lowest
  temperatures, chance of precipitation, sunrise and sunset, with
  `timezone=auto`. No key; free for non-commercial use; data under
  CC BY 4.0, credited in the README.
- **The place is rounded to two decimals**, about a kilometre, before it is
  sent or used in a key or a file name: the service is not told the house,
  and two widgets in one town share a provider.
- **Every 30 minutes, never under 15**, whatever a widget asks.
- **The last good answer is kept as it came**, in
  `cache/weather/<lat>_<lon>_<units>.json`, and shown with its age for up
  to seven days when a sample fails. It is the service's own JSON, read by
  the same checks as a fresh one: no format of Zenith's own to keep in step.
- **Units are asked of the service** (`temperature_unit`, `wind_speed_unit`)
  and are part of the provider's key, not converted here.
- **An icon may follow a value** (`bind` on the `icon` element,
  specs/elements.md §4.25), so the sky's drawing changes with the weather
  code without a rebuild of the widget.

**Consequences.** One more host, `api.open-meteo.com`, with its own switch
on Data & Privacy. A cache file's name holds the rounded place; `cache/` is
in no pack. No new thread and no new dependency: the scheduler's pool, the
fetcher of ADR-056 and `serde_json` of ADR-057.

## ADR-059 · Haze from Open-Meteo's Air Quality service

**Status:** Accepted 2026-12-31 · **Milestone:** M4 · **Date:** 2026-12-31

**Context.** The owner asked whether haze can be detected and have its own
icon. Open-Meteo's forecast (ADR-058) gives WMO weather codes, and none of
the codes it lists is haze. Its Air Quality service gives fine dust
(PM2.5) and the US air quality index for a place. The owner chose to add
it ("Add haze", 2026-12-31).

**Decision.**

- **A second request after each good forecast**, to
  `https://air-quality-api.open-meteo.com/v1/air-quality` with
  `current=us_aqi,pm2_5` and the same rounded place. No key; the same
  terms and credit as the forecast.
- **Haze is the Weather's own reading, not the service's word:** PM2.5 of
  35.5 µg/m³ or more (the US index over 100), on a sky the forecast calls
  clear, partly cloudy or overcast. What falls, and fog, is said first.
- **Its own service, `air`**, with its own row and switch on Data &
  Privacy, on at first as the Weather is: it tells the same organisation
  the same rounded place.
- **Kept for three hours**, as it came, in `cache/weather/<id>.air.json`.
  Air older than that is not now's. A failed request removes the kept
  file and never fails the weather.

**Consequences.** One more host, `air-quality-api.open-meteo.com`. Two
requests a sample instead of one, on the same worker thread. The line
between hazy and not is one figure of ours and may want tuning. The test
answer is written by hand in the service's documented shape, not
recorded from it.

## ADR-060 · The public IP address from GeoJS, and no endpoint of the user's own

**Status:** Accepted 2027-01-01 · **Milestone:** M4 · **Date:** 2027-01-01

**Context.** FEAT-0106 shows the address the internet sees this PC by.
DESIGN §7 said "an `ipify`-style endpoint, user-configurable" without
choosing one. GeoJS is already asked where the PC is when the user picks
By IP Address (ADR-057). Asked on 2027-01-01, the owner chose "GeoJS" for
the service and "Not now" for an endpoint of the user's own.

**Decision.**

- **One request,** `https://get.geojs.io/v1/ip.json`, whose answer is
  `{"ip":"…"}`. No key. No new host: `get.geojs.io` is in the Services
  table already.
- **Its own service, `public_ip`,** "Public IP Address", with its own row
  and switch, and behind *Look Up My Public IP Address*, which is off at
  first.
- **No typed endpoint.** A URL the user types lets the app ask any host;
  it would need its own checks and is left for its own item.

**Consequences.** GeoJS sees the address it is asked about, as any such
service must. The answer is IPv4 or IPv6, whichever the connection to
GeoJS used; only one is shown. DESIGN §7's row now names GeoJS and the
keys `public_ip.address` and `public_ip.shown`.

## ADR-061 · Feeds read with roxmltree, and Bernama as the first feed

**Status:** Accepted 2027-01-01 · **Milestone:** M4 · **Date:** 2027-01-02

**Context.** FEAT-0107 shows the headlines of RSS and Atom feeds. DESIGN
named `feed-rs` for the parsing. `roxmltree` is in the build already,
through `resvg`. Asked on 2027-01-01, the owner chose "roxmltree" for the
parser, "On each widget" for where the list of feeds lives, "A starter
feed" for what a new Feed Ticker shows, and "Bernama" for which.

**Decision.**

- **`roxmltree` 0.21, and our own reading** of RSS 2.0, RSS 1.0 and Atom:
  a title and a link for each item. No `feed-rs`, so no new crate in the
  lock file. Document types are refused (`allow_dtd: false`) and a
  document is at most 50 000 nodes.
- **A new endpoint, chosen by the user:** any `https://` address typed
  into a Feed Ticker. It is asked through the shared fetcher under the
  service `feed`, "News Feeds", which Data & Privacy can switch off.
- **The first feed is Bernama's English news,**
  `https://www.bernama.com/en/rssfeed.php`, the default of Feed 1. It is
  asked only once the user adds a Feed Ticker; the widget is not on a new
  desktop.
- **A new setting type, `address`,** for a feed's address: longer than a
  text setting, `https://` only, left out of packs like a place.

**Consequences.** Formats and fields `feed-rs` reads and we don't (dates,
authors, summaries, JSON Feed) are not shown. A feed in an encoding other
than UTF-8 or Latin-1 shows wrong letters. Bernama's own terms for its
feed were not read; its links are `http://`, which the browser is given as
they are. A pack never brings feed addresses into use.

## ADR-062 · The updater: the forge's API, minisign and SHA-256, and a trial for the new exe

**Status:** Accepted 2027-01-02 · **Milestone:** M4 · **Date:** 2027-01-02

**Context.** FEAT-0108 builds the updater DESIGN §10 outlines. The owner's
answers stand: each forge's build updates from its own forge (ADR-017), and
the updater is tried against a local signed test release, real releases
staying off (FEAT-0014). DESIGN named `minisign-verify`; it did not say
where the newest release is found, how the hash is made, or when the old
exe is let go.

**Decision.**

- **Three crates in `zenith-supervisor`:** `minisign-verify` 0.3 (verify
  only, Ed25519 as the project's key is), `sha2` 0.11 for the exe's
  SHA-256, and `semver` 1 (in the lock file already) to tell which of two
  versions is the newer, betas included. `serde_json` reads the manifest.
- **A new endpoint: the forge's own API,** as OmniToaster asks it.
  `https://api.github.com/repos/<owner>/<repo>/releases/latest` for a
  GitHub build, `https://<host>/api/v1/repos/<owner>/<repo>/releases/latest`
  for a Forgejo build; with betas, the last five releases. The manifest,
  its signature and the exe are then fetched from the links in the answer,
  which must lie under the repository's address baked into the exe. The
  asker is `update`, **Update Check** in Data & Privacy, with its own
  switch.
- **The signature before anything else.** Nothing of a manifest is read
  until the signature over it is checked with the key compiled into the
  exe. The exe is hashed when it is downloaded and once more by the
  supervisor right before the swap.
- **Nothing is installed without a click.** A check only finds out; the
  download starts from **Install and Restart**.
- **A trial instead of a timer in a file.** While `ZenithDesklet.exe.old`
  exists, the new version is on trial: 30 s of running with a heartbeat
  deletes `.old`; a hang or a crash loop before that takes the update
  back, with no safe mode in between. The failed version is written to
  `update/failed.txt` and not offered again.
- **One more signal on the heartbeat pipe,** `U`: the host exits for its
  update to be put in place. One more thread, `update`, a check or a
  download.
- **Debug builds only:** three environment variables point a debug exe at
  a test release on this PC over `http://127.0.0.1` with a test key
  (updater.md §9). A release build has none of that code.

**Consequences.** Three more crates to keep current (`cargo deny` watches
them). GitHub's API limits anonymous requests to 60 an hour for an
address, far above a weekly check. A forge that is down is a check that
failed, said on the Updates page and tried again at the next one. An exe
that runs for 30 s and then breaks is not taken back by itself: the user
downloads the version before it by hand.
