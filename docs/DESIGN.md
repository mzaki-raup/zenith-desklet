# Zenith Desklet — Design

> Status: Draft v0.1 · 2026-12-13
> Read [PROPOSAL.md](PROPOSAL.md) first for goals and scope.
> Items marked **⚗ SPIKE** are assumptions. They must be proven in a prototype before we build on them.

---

## 1. Architecture at a glance

```
┌──────────── ZenithDesklet.exe (supervisor, ~2–3 MB; started at Windows logon if enabled) ────────┐
│ single-instance mutex · spawns/watches host · heartbeat check · restart with backoff · safe mode │
└───────────────┬──────────────────────────────────────────────────────────────────────────────────┘
                │ spawns `ZenithDesklet.exe --host`, waits on process handle + heartbeat pipe
                ▼
┌──────────────────────────── ZenithDesklet.exe --host (widget process, tray-resident) ────────────┐
│                                                                                                  │
│  ┌─────────────┐   values    ┌──────────────┐  dirty widgets  ┌───────────────────────────────┐  │
│  │  Providers  │ ──────────► │   Data Bus   │ ──────────────► │  Widget windows (1 per widget) │  │
│  │ (measures)  │  (changed   │ (latest value│   PostMessage   │  layout → render → present     │  │
│  │ cpu, net,   │   only)     │  per key +   │   WM_APP_DIRTY  │  (UI thread, Win32 msg loop)   │  │
│  │ weather ... │             │  subscribers)│                 └───────────────────────────────┘  │
│  └──────▲──────┘             └──────────────┘                                │                   │
│         │ scheduled by                                                       │ user input        │
│  ┌──────┴──────┐                          ┌───────────────┐          ┌───────▼───────┐           │
│  │  Scheduler  │◄──── config changes ─────│ Config Store  │◄────────►│  Tray menu    │           │
│  │ timer heap +│                          │ (TOML on disk │          └───────────────┘           │
│  │ worker pool │                          │  + file watch)│◄──── IPC (named pipe) ────┐          │
│  └─────────────┘                          └───────────────┘                           │          │
└───────────────────────────────────────────────────────────────────────────────────────┼──────────┘
                                                                                        │
                                          ┌─────────────────────────────────────────────┴──┐
                                          │ ZenithDesklet.exe --settings (on demand,       │
                                          │ exits when closed → zero cost when not in use) │
                                          └────────────────────────────────────────────────┘
```

**Key decisions**

1. **Measures and meters are separate (the Rainmeter model).** *Providers* produce typed values. *Widgets* are made of *elements* that bind to those values. Several widgets can share one provider instance.
2. **Rendering is event-driven, not a game loop.** A widget redraws only when a value it is bound to changes, or while an animation is running. When nothing changes, CPU and GPU stay near zero.
3. **One process with one top-level window per widget.** We don't use a full-screen overlay. Per-widget windows are cheaper and don't block clicks on the desktop, and each window can have its own backdrop (acrylic, Mica) and z-order.
4. **The settings UI runs in a separate process** (`ZenithDesklet.exe --settings`, the same binary). The heavy UI toolkit runs only while settings are open, so the always-on host stays small. The two processes talk over a named pipe.
5. **There is a single portable executable**, plus the `ZenithDeskletData\` folder. The same exe runs in three roles: **supervisor** (the default when launched), **host** (`--host`) and **settings** (`--settings`).
6. **A crash restarts the app instead of losing your desktop.** A tiny supervisor process restarts the host after a crash or hang ([§11](#11-startup-session-restore-and-supervisor)). The last session (skins, widgets and their settings) is restored on every start.
7. **Everything is logged by category**: activity, errors, data fetch, animation, and more ([§12](#12-logging-and-diagnostics)).

---

## 2. Technology stack (recommendation)

| Concern | Recommendation | Alternatives considered | Why |
|---|---|---|---|
| Win32 / WinRT / DWM | `windows` crate (official Microsoft bindings) | `winapi` (unmaintained), `winit` | We need raw window styles, DWM attributes, Core Audio, Event Log and WinRT media and geolocation APIs. `winit` hides too much of this. |
| Widget rendering | **Phase 1: `tiny-skia`** (CPU 2D) into a premultiplied BGRA buffer, presented through the platform layer. **Phase 2 (optional): Direct2D plus DirectComposition** behind the same `Renderer` trait. | `wgpu` (heavy driver memory per window, overkill for 2D), `femtovg`, Skia bindings (large binary) | `tiny-skia` is pure Rust, small and fast enough for small widget surfaces. Redrawing only on change keeps CPU low. D2D/DComp gives GPU composition later if profiling says we need it. **⚗ SPIKE**: the present path, see §5. |
| Text | `cosmic-text` (shaping and layout), drawn into the `tiny-skia` pixmap; bundled fonts embedded in the exe, installed fonts listed through DirectWrite and loaded on demand (§13.2) | DirectWrite rendering (Phase 2 with D2D) | Pure Rust, Unicode and bidi support (Arabic text for prayer times), font fallback. |
| Settings UI | **`egui` / `eframe`** in the separate settings process | Slint (check its licence terms), WinUI through `windows` | Fast to build. Continuous repaint doesn't matter because the process only lives while settings are open. |
| Tray icon | `tray-icon` + `muda` (menus) | raw `Shell_NotifyIconW` | Maintained and small. |
| System metrics | Our own Windows calls in `zenith-platform-win` (ADR-027): PDH counters for CPU, GPU and disk I/O, `GlobalMemoryStatusEx`, `GetDiskFreeSpaceExW`, `GetIfTable2` for network, `GetSystemPowerStatus` for battery, DXGI for the adapter and Core Audio. | `sysinfo` (a second, different CPU figure and a large tree for what a few calls give); WMI everywhere (slow, heavy) | Low overhead. WMI only where nothing else works. |
| Config | `toml_edit` for `config.toml` (ADR-019, amended 2026-12-17); `serde` + `toml` where a file is only read | JSON, RON | Easy for people to edit, and comments are allowed. `toml_edit` writes one key back without losing the user's comments. |
| Scripting | **`rhai`** (sandboxed, pure Rust, operation and memory limits) | `mlua` (Lua, faster, but needs a C dependency and more sandbox work), WASM (later) | Safe by default, no FFI, easy to embed. |
| HTTP | `ureq` (blocking, small) on worker threads | `reqwest` + `tokio` | Avoids pulling a full async runtime into the always-on host. |
| Feeds | `roxmltree` | `feed-rs` | RSS and Atom, read by our own code (ADR-061); in the build already through `resvg`. |
| Packaging | `zip` | `sha2` and a hash inside the pack (ADR-037) | `.zdpack` import and export. |
| Update signature | `minisign-verify` | ed25519 crates directly | Small, auditable, verify-only. |
| Logging | `tracing` + `tracing-subscriber` (one file layer per log category, see §12) + `tracing-appender` for rolling files | `log` + `flexi_logger` | Structured, filterable by category and level, with per-widget spans. |
| Crash capture | `std::panic::set_hook` + `backtrace`; optional minidump through `MiniDumpWriteDump` (`windows` crate) | `sentry` (needs a server, sends data out) | Local only, no telemetry. |

> Crate choices are a starting point. Before M1, confirm each crate's current version, maintenance status and licence.

---

## 3. Process and threading model

**Processes**

| Process | Role | Lifetime |
|---|---|---|
| **Supervisor** (`ZenithDesklet.exe`) | Holds the single-instance mutex, starts and watches the host, restarts it after a crash or hang. Has no UI and no providers, so it stays at ~2–3 MB. | From launch (or Windows logon) until the user chooses **Exit**. |
| **Host** (`ZenithDesklet.exe --host`) | All widgets, tray, providers. | Restarted by the supervisor if it crashes. |
| **Settings** (`ZenithDesklet.exe --settings`) | Settings UI. | Only while the settings window is open. |

**Command line**

| Flag | Does |
|---|---|
| *(none)* | Supervisor: starts and watches the host (§11.3). |
| `--host` | The widget host on its own, without a supervisor. Use while debugging so a panic backtrace isn't swallowed by a restart. |
| `--settings` | The settings window: one per data folder; a second brings the first to the front. A second launch of the exe with no flags while Zenith runs opens it too ([specs/settings-app.md](specs/settings-app.md) §4.1). |
| `--data-dir <path>` | Use this data folder instead of `ZenithDeskletData\` beside the exe. |
| `--autostart` | Started by Windows at logon: waits for the start delay, no window (§11.1). |
| `--safe-mode` | With `--host`: built-in widgets only, scripts off, animations off, nothing saved, and the question what to do (§11.3). |
| `--self-test` | Headless smoke check for CI and the gate: resolve the data folder, start logging, load and validate `config.toml`, the current skin's `look.toml` and `layout.toml` and every built-in skin, run each built-in provider's `sample()` once, render each built-in widget to an off-screen buffer, then exit non-zero on any failure. No window, no tray icon. One flushed line per check, named before its verdict. |
| `--version`, `--help` | Print and exit. |

**Threads inside the host**

| Thread | Responsibility |
|---|---|
| **UI thread** (main) | Win32 message loop, all widget windows, tray, input (drag, resize, lock), layout and render, present. |
| **Scheduler thread** | Keeps each provider instance's next due time and wakes for the earliest (a scan: there are dozens at most, so no heap). Runs cheap providers (CPU, RAM, clock) inline and sends blocking or network work to the pool. Waits at most 60 s before reading the clock again. |
| **Worker pool** (2 threads, started with the first blocking provider) | Network fetches (weather, feeds, public IP, JAKIM prayer times), disk scans, Event Log reads. |
| **Backdrop thread** (`backdrop`) | Makes each widget's acrylic, Mica or picture panel: reads the wallpaper behind it or decodes the picture, blurs or covers and tints it, publishes it on the bus. Only the newest job per widget is done; it waits for jobs and does nothing in between (§5.1, ADR-021). The settings process opens Windows' Open dialog on a short-lived `file-dialog` thread. |
| **Watch thread** (`watch`) | Waits on Windows' change notification for `skins/` and `config.toml` (ADR-034, [specs/hot-reload.md](specs/hot-reload.md)), reads what changed after 200 ms of quiet, and wakes the UI thread. Never polls. |
| **Location threads** (`location`, `place-search`) | One a question: Windows or the IP service asked where the PC is, or a place searched for by name. Each ends with its answer; a newer question drops the one before ([specs/location.md](specs/location.md) §6). Never started while the source is Manual and nothing is searched. |
| **Drives thread** (`drives`) | Asks every drive for its letter, for Disk Space's starting size, and ends. The UI thread uses the letters found last; only its first question waits, 250 ms at most. |
| **IPC threads** (`settings-ipc`, `settings-ipc-out`) | The named-pipe server for the settings process (ADR-031): one waits for the window and reads, one writes what the UI thread queues and the widget snapshots a pacer lets out (at most 10 a second per widget, only the newest kept), so a window that stops reading never stalls the widgets. Config edits, live preview and "identify widget" flashes. The settings process has the same pair: `settings-pipe` reads, and `settings-pipe-out`, one per connection, writes what the window sends. |

**Data flow.** A provider emits a `Value`. The bus compares it with the last value. Only if it changed (taking a per-element epsilon into account), the bus marks the subscribed widgets dirty. Then it sends **one** `PostMessage(WM_APP_DIRTY)` to the UI thread. Several dirty marks are merged into that one message. The UI thread renders every dirty widget in one pass.

**Sharing providers.** Each provider instance is keyed by `(type, params)`, for example `cpu{}` or `weather{lat,lon,units}`; the parameters are text in a sorted map, so equal settings give equal keys. Ten widgets showing CPU means one CPU sampler. The interval used is the *minimum* that any active subscriber asks for, never below the provider's `min_interval()`; a provider tied to the wall clock (`time`) instead names its next due time itself, just past the boundary. A new or resumed subscription samples at once.

**Dirty marks.** Each subscription remembers the value it last made its widget redraw for, so a value creeping up inside the epsilon still redraws once it has moved far enough. The bus notifies the UI thread once and not again until the UI thread has taken the marks (it clears the flag before taking them, so a publish in between is never lost); at most one `WM_APP_DIRTY` is ever waiting. A notification that can't be sent yet (no window) is tried again with the next publish. The notification goes to the host's **control window** (§5), which takes the marks at every notification, whichever widgets are shown, and redraws the marked ones that are; a hidden widget is drawn afresh when it is shown again.

**Fault isolation inside the host.** A crash in one widget's data source must not take the whole app down:

- Every `sample()` call runs inside `catch_unwind`. A provider that panics or returns errors is marked **faulted**, its widgets show an "unavailable" state, and it is retried with backoff (5 s, 30 s, 2 min, 10 min, then every 10 min while it keeps failing). A retry is never sooner than the provider's normal next sample, so a backoff never samples more often than the schedule would. A good sample resets the count and is logged as recovered. Hiding and showing a widget, or a new subscriber, waits for the retry; a resume from sleep or a clock change retries at once (a network often comes back on resume), keeping the count.
- A caught panic writes no crash report (nothing crashed): the panic hook asks the scheduler whether the thread is inside a `sample()` and writes a `provider` log line with the message and location instead, with the data and exe folders replaced by `<data>` and `<app>` as in a report.
- Rhai scripts already run with operation and time limits; a script that exceeds them is stopped and logged, and its widget shows an error badge.
- A provider that takes longer than its timeout (`Provider::timeout()`, default 10 s for a blocking provider, 2 s for a local one) counts as a fault and its widgets show "timed out". A blocking sample on the pool is abandoned when the timeout passes and a new worker takes the stuck one's place; the stuck worker exits once its sample returns, so the pool is its 2 workers plus the ones stuck right now. A sample that never returns keeps its provider instance in the stuck thread, so that provider is not retried and its widgets show "timed out" until the host restarts (there is no way to make a second instance of it). A local sample runs on the scheduler thread and can't be abandoned, only measured when it returns. Either way the slow sample's values are dropped: they were already stale when they arrived, and would stand unchanging until the retry.

Only a failure that escapes all of this (for example a crash in the renderer or a Windows API) ends the host process. The supervisor then restarts it ([§11](#11-startup-session-restore-and-supervisor)).

**Sleeping when hidden.** When a widget is hidden, on a powered-off monitor, or covered by a full-screen app, its subscriptions are paused. Providers with no active subscribers stop sampling but keep their state (a CPU provider needs its last reading to compute the next); the last *unsubscribe* drops the instance. A resume from sleep and a clock or time-zone change sample every provider at once. **Battery saver mode** doubles all intervals and turns off animation.

---

## 4. Core data model

### 4.1 Values

```rust
pub enum Value {
    Number(f64),
    Percent(f32),                 // 0.0..=1.0
    Text(Arc<str>),
    Series(Arc<[f32]>),           // ring buffer snapshot for graphs
    Table(Arc<Table>),            // rows/cols for table/console widgets
    Image(Arc<ImageRef>),
    Geo { lat: f64, lon: f64 },
    Time(Time),                   // { unix_ms, offset_minutes }; no chrono (ADR-019)
    Record(Arc<BTreeMap<Arc<str>, Value>>), // e.g. weather {temp, icon, ...}
    Unavailable(Arc<str>),        // the reason, shown on the widget
}
```

Built so far (`zenith-core::value`): every variant except `Geo`, which arrives with the first widget that needs it. A `Table` is the names of its columns and its rows, a cell per column, 1,000 rows and 16 columns at most ([specs/elements.md](specs/elements.md) §4.13); one value carries the whole list, so a row is never shown half changed. An `Image` is decoded pixels (premultiplied RGBA), made off the UI thread by whoever owns the file. Numbers and percents compare with the subscriber's epsilon; everything else changes when it is no longer equal.

### 4.2 Provider trait

```rust
pub trait Provider: Send {
    fn kind(&self) -> &'static str;                  // "cpu", "weather", ...
    fn permissions(&self) -> Permissions;            // network hosts, location, eventlog...
    fn min_interval(&self) -> Duration;              // hard floor (e.g. weather ≥ 10 min)
    fn sample(&mut self, ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>>;
    fn is_blocking(&self) -> bool { false }          // → worker pool if true
    fn next_due(&self, now: SystemTime, interval: Duration) -> Option<Duration> { None } // wall-clock alignment
}
```

`SampleCtx` carries the wall-clock time read just before the sample. Built so far (`zenith-core::provider`): everything above but `permissions()`, which arrives with M3's permission manifest.

A provider can publish several keys. For example `cpu` publishes `cpu.total`, `cpu.core.0..N` and `cpu.history`.

### 4.3 Widget and elements

A **widget** is one desktop window. It contains a tree of **elements**:

| Element | Purpose | Binds to |
|---|---|---|
| `text` | Formatted string (`"{cpu.total:.0}%"`) | any |
| `bar` | Horizontal or vertical meter | Percent / Number |
| `arc` | Radial or segmented ring meter | Percent / Number |
| `graph` | Line or area history graph | Series |
| `histogram` | Bar history | Series |
| `chart` | Pie or donut, stacked bar; each slice names its own key and colour | Percent / Number, one per slice |
| `table` | Rows and columns under a header: the first rows that fit (scrolling arrives with the Log Scroller) | Table |
| `console` | Monospace lines, newest at the bottom, coloured by severity | Table |
| `image` | Static, tinted or bound image | Image / Text (path) |
| `map` | Equirectangular world map with the day and the night on it and a blinking dot at a place | Time, Series (latitude, longitude) |
| `group` | Layout container (stack, grid, absolute) | — |
| `anim` | A short effect (pulse, sweep, scanline, rotate) that plays once when its value changes, or when the widget appears, and stops | any, or none |

`text`, `bar`, `arc`, `graph`, `histogram`, `image` and `group` are built
(FEAT-0020), and `table`, `console`, `chart` and `anim` (FEAT-0050). What
each one's definition holds, how a group lays its children out, the format
strings (`{key:spec}`) and what is drawn when a value is missing are in
[specs/elements.md](specs/elements.md); `map` arrives with the widget that
needs it. An `anim` never loops: the frame clock runs only while one plays
(owner, 2026-12-26).

### 4.4 Styling and accent system

All colours resolve through **tokens**, so a single accent change restyles everything.

```
theme.accent        → default stroke/fill for meters, graphs, outlines
theme.accent_alt    → secondary series
theme.text          → primary text
theme.text_dim      → labels
theme.warn / theme.crit → threshold colours
theme.info          → the word INFO in a log line
theme.bg            → widget background tint
theme.font_text / theme.font_display / theme.font_mono → font ids per role (§13.2)
```

The order of precedence is: **element style → widget override → skin theme → global user theme**. Each level sets only the tokens it wants; a token nobody sets comes from the global theme, which is the Zenith Nova palette (§13.1) with its `accent` replaced by the user's accent mode. A skin that sets `accent` in its own theme therefore keeps it whatever the user chose. Thresholds such as `warn_at = 0.75` and `crit_at = 0.9` switch an element to the `warn` or `crit` token automatically: a value at or past `crit_at` draws in `crit`, otherwise one at or past `warn_at` draws in `warn`.

Accent modes (`[appearance] accent_mode`, §8.3):

- **Fixed colour** (the default: `accent`, Zenith Nova's cyan).
- **Follow the Windows accent colour**: read through `UISettings` and read again when Windows broadcasts `WM_SETTINGCHANGE` for `ImmersiveColorSet`; widgets are redrawn only if the colour is different. If Windows doesn't answer, the fixed accent is used and the `render` log says so.
- **From Backdrop** (FEAT-0073, owner 2026-12-28): the main colour of the user's backdrop picture, or of Windows' wallpaper on the main monitor when there is none. The picture is squeezed to 128 × 128 on the `backdrop` thread and its hues are counted by how colourful each pixel is (`zenith-core::palette`); the strongest is the accent, made at least 55 % saturated and 90 % bright, and paler where a deep blue would still be under 4.5 to 1 on Nova's panel. A second hue at least 40° away with 15 % of the first one's share is the secondary colour while that is on Auto; without one the harmony makes it. Worked out once when the picture, the wallpaper (a slideshow too) or the mode changes, and kept with the session's values, so the next start begins in them. A picture of greys, or one that can't be read, leaves the colours there were; with none yet, the fixed accent is used. A widget with an accent of its own keeps it, with the harmony beside it.
- **Gradient** between two tokens (with the skin format, M3).
- **Palette cycle**, which gives each series its own colour (with the skin format, M3).

**The secondary colour** (`accent_alt`; `[appearance] secondary_mode`, `harmony`, `secondary`) is set beside the accent (owner, 2026-12-21). **Auto** (the default) works it out from the accent a widget is drawn in by a harmony: *Nova's offset* (the default: the step in hue, saturation and value from Nova's cyan to its violet, so the default accent gives exactly `#B44CFF`), *complementary* (+180° of hue), *split-complementary* (+150°), *triadic* (+120°) or *analogous* (+30°). **Custom** is a colour picked by hand. An instance can have a secondary colour of its own (`secondary` in `layout.toml`); without one, Auto follows that instance's own accent when it has one.

**Text colours** (`text` and `text_dim`; `[appearance] text_mode`, `text`, `label_mode`, `label`; FEAT-0039, owner 2026-12-22). **Main text** — values, figures, day numbers — is the theme's (the default) or **Custom**. **Label text** — units, captions, names, the date under the clock — is **Auto** (the default: the main text colour at 55 % over Nova's dark panel, and the theme's own label colour while the main text is the theme's), **Theme** or **Custom**. An instance can have either of its own (`text`, `label` in `layout.toml`); without its own label, Auto follows that instance's own main text. They reach a widget only through the two tokens (`config::text_colours`), so no widget picks a text colour itself, and text an element draws in the accent, secondary, warn or crit token keeps that token.

**The app theme** (`[appearance] theme`: `dark`, `light` or `system`; dark by default) is separate from the tokens: it themes Zenith's own menus (the tray menu and a widget's right-click menu) and, from M2, the settings window. Widgets keep their skin's palette. It is chosen from the tray's **Theme** submenu and saved to `config.toml` at once; `system` follows Windows' app mode live. How the menus are themed is ADR-025.

### 4.5 Widget types and instances

**Every widget type can be added up to five times** (`ipc::most_of`; owner, 2026-12-23, CR-0002), a Wireframe up to 15 times (owner, 2026-12-28, CR-0007): hidden instances count, Add and Duplicate both stop at the limit with a notice, and a layout that already holds more is loaded as it is. A widget definition (`.widget.toml`) is a *type*, like a template. What appears on the desktop is an *instance* of that type, with its own id, position, look and settings.

Examples:
- Three **Log Scrollers**: one for the Windows System log, one for Zenith's own error log, one tailing a game server's log file.
- Two **Weather** widgets for two cities, four **World Clocks**, a **Network** widget per network adapter, a **Disk** widget per drive.
- Two **Docks**: apps at the bottom of monitor 1, folders on the left of monitor 2.
- Two **CPU rings** with the same data but different accent colours on different monitors.

**How it works**

- Each instance gets a stable id: `<type>#<n>`, for example `log-scroller#1`, `log-scroller#2`. You can give it a name ("Game server log") that shows in settings and logs.
- Instance settings **override** the type's defaults. Anything not overridden follows the type, so updating a skin still improves every instance.
- Providers are shared by their parameters, not by widget (§3): two Weather widgets for the same city use one fetch, two different cities use two. A second CPU ring costs only its drawing, not another CPU sampler.
- Each instance has its own log span (`[widget=log-scroller#2]`), its own fault state and its own entry in the crash-loop detector, so safe mode can name the exact instance that keeps crashing.
- There is no fixed limit. Each instance costs roughly 0.5–1.5 MB (window, buffers, cached layers). The Settings → About page shows the cost per instance, and adding more than about 30 shows a gentle performance note.

Built so far (`zenith-core::widget`, FEAT-0022):

- The id's name is the part of the type after the skin (`zenith-nova/clock` → `clock`), and its number counts from 1 per name, so two skins' clocks never share an id. A number is never given twice in a run; keeping that across runs comes with `layout.toml` (FEAT-0025).
- An instance holds its name, its overrides (the accent, so far) and only the settings it changes. **Resolving** it is one function: each setting the instance names replaces the type's default of that name whole (a list or a table is not merged into), every other default stands, and the label is the instance's name or, without one, the type's title.
- On the bus and in the scheduler an instance is a number handed out at start (`WidgetId`); the stable id is what the logs show (`[widget=clock#2]`).
- Not yet: a fault state and a crash-loop entry per instance (they come with the widgets that have data of their own, FEAT-0024, and the supervisor, FEAT-0028), and `layout.toml` itself (FEAT-0025). Until then the desktop is one instance of each built-in widget ([specs/widgets.md](specs/widgets.md)), placed in columns.
- Sizes (FEAT-0031): an instance's `size` is in DIPs and the host draws it at that size; a built-in definition declares a minimum size (where nothing overlaps and no label is cut short) and its layout reflows into any size above it, width and height apart. The Desktop page resizes and moves an instance; a move keeps its size in DIPs, so it is larger in pixels on a monitor of higher scale.
- Shapes (FEAT-0041): a panel is a rounded rectangle or one of sixteen other shapes, for all widgets or one, and the content is set out to follow the outline ([specs/panel-shapes.md](specs/panel-shapes.md)). A widget is larger in a shape that has less room. The room a shape leaves at the edge can hold a faint drawing, an edge filler, for all widgets or one (FEAT-0110, [specs/edge-fillers.md](specs/edge-fillers.md)).
- `layout.toml` is read and written (`zenith-core::layout`, FEAT-0025). An instance keeps its id from run to run, and new ids count on from the highest in the file. A desktop without the file starts with one of each built-in widget in columns and writes the file at once. A second clock, or one with an accent of its own, is a Duplicate from the widget's menu or an `[[instance]]` added by hand; the debug switches `ZENITH_DEBUG_CLOCKS` and `ZENITH_DEBUG_CLOCK_ACCENT` are gone.

**In `layout.toml`**

```toml
[[instance]]
id       = "log-scroller#1"
type     = "zenith-nova/log-scroller"
name     = "System events"
monitor  = 0
pos      = ["2%", "60%"]
size     = [420, 220]
locked   = true

[instance.settings]
sources = [{ kind = "eventlog", channel = "System", min_level = "warning" }]

[[instance]]
id       = "log-scroller#2"
type     = "zenith-nova/log-scroller"
name     = "Game server"
monitor  = 1
pos      = ["70%", "5%"]
size     = [480, 300]
accent   = "#2EF2A0"          # per-instance accent override
secondary = "#FFB020"         # per-instance secondary colour override
text     = "#FFE9C2"          # per-instance main text colour override
label    = "#9C8A6B"          # per-instance label text colour override
outline  = "#FF4D9A"          # per-instance frame line: its colour,
outline_width = 2.5           # its thickness in DIPs (0 to 8; 0 is no line)
outline_opacity = 60          # and how much of it shows, in percent (0 to 100)
background_opacity = 85       # how much of a solid panel shows (0 to 100); the text stays whole
entrance = "glitch"           # its own way of coming in (specs/elements.md §4.24); left out, the app's
entrance_easing = "spring"    # and how that moves
font_text = "system:Georgia"  # per-instance fonts, one per role it draws in:
font_mono = "bundled:fira-code-nf"  # font_text, font_display, font_mono (§13.2)

[instance.settings]
sources = [{ kind = "file", path = "D:\\Servers\\mc\\logs\\latest.log", parse = "auto" }]
```

What an `[[instance]]` holds (FEAT-0025):

| Key | Meaning | Default |
|---|---|---|
| `id` | `<name>#<n>`; required, and one id is one widget | |
| `type` | The widget type, `<skin>/<name>`; required. An instance of a type this build doesn't have is not shown and stays in the file | |
| `name` | The user's name for it | the type's title |
| `monitor` | 0 is the primary monitor; the others follow from left to right, then top to bottom. A monitor that isn't there is the primary one | 0 |
| `pos` | The top-left corner as two percentages of that monitor's **work area** (the monitor minus the taskbar and app bars), as text: `["2%", "60%"]` | `["0%", "0%"]` |
| `size` | Width and height in DIPs. Written from the widget as drawn; not applied until widgets can be resized | the widget's own |
| `locked` | Can't be dragged | `false` |
| `click_through` | Clicks pass through it while locked | `false` |
| `visible` | `false` once closed from its menu, until it is shown again | `true` |
| `z_order` | `desktop`, `normal` or `topmost` | `desktop` |
| `accent` | Its own accent, `#RRGGBB` | the theme's |
| `outline` | Its own frame line's colour, `#RRGGBB` (FEAT-0042). Without it the widget has the theme's one-pixel line, and the two keys below are not read. A widget with a Transparent background has no line of the theme's, and shows its own outline around nothing | the theme's line |
| `outline_width` | That line's thickness in DIPs, 0 to 8 in half steps; 0 is no line. Drawn wholly inside the panel's edge, following its corners | 1 |
| `outline_opacity` | How much of that line shows, in percent, 0 to 100; the panel shows through the rest | 100 |
| `[instance.settings]` | What it changes about its type's settings | nothing |

The file is edited in place: comments, keys this build doesn't know and tables it can't read as an instance (no `id`, no `type`) stay where they were. A value that can't be used is its default with a warning under `config` naming the file and the line; so is an unknown key. A file that isn't TOML is reported in a tray notification with the file and the line; Zenith then shows the default widgets and **does not write the file** until it parses again, so a hand edit gone wrong is never replaced.

**In the UI**

- Widgets page: **Add** always creates a new instance, even if one of that type already exists. Instances are listed under their type with their names.
- Right-click a widget → **Duplicate** creates a copy next to it with the same settings, ready to change.
- Desktop page and log viewer: each instance appears separately, by name.

---

## 5. Windows platform layer

Each widget is a top-level `HWND` with:

- `WS_POPUP`, `WS_EX_TOOLWINDOW` (no taskbar button, not in Alt+Tab) and `WS_EX_NOACTIVATE` (doesn't take focus).
- Per-monitor DPI awareness v2. Sizes are stored in DIPs (device-independent pixels) and scaled by the DPI of the widget's monitor.

Each widget window keeps its own state (lock, click-through, z-order, shown or hidden, its drawing surface), so a drag, a lock or a menu choice acts on that widget alone. Behind them is one **control window** (class `ZenithControl`): top-level, zero-sized and never shown. It receives what belongs to no single widget: the tray's commands (Show, Hide, Lock and Unlock go on to every widget; Exit closes them all), a second launch handing over, the bus's dirty notification, and Windows' clock-change and resume broadcasts, each acted on once however many widgets there are. It is top-level rather than message-only because a message-only window gets no broadcasts and is not found by a plain window lookup.

### 5.1 Backgrounds

| Mode | Implementation | OS |
|---|---|---|
| **Transparent** | Per-pixel alpha (see the present-path spike below) | 10, 11 |
| **Solid** | The renderer draws a rounded rectangle in the `bg` token; an instance's `background_opacity` (0–100 %) sets how much of it shows in place of the token's own strength, under text that stays whole. Without one, a Solid panel over a light wallpaper shows less of it, until label text has a contrast of 3 to 1 (owner, 2026-12-30, CR-0014) | 10, 11 |
| **Image** | The renderer draws a picture the user chose, `cover` fit and tinted with `bg` | 10, 11 |
| **Acrylic** | The renderer draws a blurred, darkened crop of the wallpaper behind the widget, cached and rebuilt after a move or a wallpaper change (ADR-021). If the crop fails: a translucent solid, logged and shown in Settings. | 10, 11 |
| **Mica** | As acrylic, with a stronger blur and a lighter tint (ADR-021). Both are darkened further over a light wallpaper, to a brightness ceiling, so text stays readable; the darkening keeps the colours, and over the user's own backdrop picture the tint is lighter, so the picture can be recognised. | 10, 11 |

What acrylic and Mica blur is the **backdrop**: Windows' own wallpaper, or a picture of the user's own (FEAT-0038), copied into `wallpapers/` and drawn filling each monitor's **work area** as Windows' Fill does, over black — the part no taskbar or other app bar reserves, so a bar that keeps its own space (FlexTaskbar, a docked taskbar) never has the picture under it (owner, 2026-12-22). `backdrop_area = "screen"` fills the whole monitor instead. A bar set to hide itself reserves nothing, so the work area is then the whole monitor; when a work area changes (`WM_SETTINGCHANGE` with `SPI_SETWORKAREA`) the desktop picture, the acrylic and Mica panels and the settings preview are made again. Windows' wallpaper itself is never changed. While the user's picture is the backdrop, a change of Windows' wallpaper makes no new crop, and Zenith also shows the picture across the whole desktop: one click-through layered window covering every monitor, owned by `Progman` and kept at the bottom like an on-desktop widget (ADR-022), with each on-desktop widget owned by it so Windows keeps the widgets above it. By default it covers the desktop icons (owner's choice, 2026-12-22; clicks still reach the desktop); with `backdrop_behind_icons` it is instead a child of `Progman` just below the icons, drawn through DirectComposition (ADR-022, amended). It is made on a `desktop-backdrop` thread, and is made again when a monitor changes. The settings window's Desktop page draws the backdrop — the picture, or Windows' wallpaper — under its monitors.

Acrylic, Mica and Image panels are made on the host's `backdrop` thread and reach the widget through the bus as an image, which becomes part of its cached static layer ([specs/settings-app.md](specs/settings-app.md) §4.3). Opacity (10–100 %) applies to every mode when the window is shown (`UpdateLayeredWindow`'s constant alpha), so changing it draws nothing again.

DWM system backdrops are not used on widgets: they don't apply to layered windows, and a never-activated popup showed them as a flat fill (FEAT-0006). The renderer draws the panel's outline, whatever its shape ([specs/panel-shapes.md](specs/panel-shapes.md) §2), since `DWMWA_WINDOW_CORNER_PREFERENCE` doesn't apply to layered windows either.

### 5.2 Prototype spikes (M0), all **⚗ SPIKE**

1. **Present path for per-pixel alpha.** Compare:
   - (a) `WS_EX_LAYERED` + `UpdateLayeredWindow` with a DIB section. Simple and CPU-only, but DWM backdrops don't apply to layered windows.
   - (b) `WS_EX_NOREDIRECTIONBITMAP` + DirectComposition with a swap chain or `IDCompositionSurface` uploaded from the tiny-skia buffer. Needed for GPU composition, and possibly compatible with system backdrops.

   *Expected outcome:* (a) for transparent, solid and image widgets, and (b) or a plain DWM-backdrop window for acrylic and Mica widgets. Pick per widget based on the background mode.

   *Result (FEAT-0005, ADR-020):* (a). One widget costs 1.4 MB with (a) and 16.7 MB with (b), and the two look the same. Acrylic and Mica are left to spike 2.
2. **Acrylic and Mica on a small, borderless, non-activated popup.** Check whether DWM backdrops render on windows without a caption that never become active. Acrylic may only show while active. Fallback: Win 10-style translucent solid, or a blurred wallpaper crop rendered by us (a cached snapshot of the wallpaper behind the widget's rectangle).

   *Result (FEAT-0006, ADR-021):* the system backdrops showed as a flat fill on the popup, active or not; the blurred wallpaper crop works, costs 1.7 MB and is chosen for both modes on Windows 10 and 11.
3. **Z-order modes.**
   - *Normal.*
   - *Always on Top* (topmost).
   - *On desktop.* Bottom-most, and must survive **Win+D** and `Explorer.exe` restarts. Candidates: reparent into the `WorkerW` / `Progman` layer, or handle `WM_WINDOWPOSCHANGING` to stay at `HWND_BOTTOM` and re-show on the shell-hook "show desktop" event.

   *Result (FEAT-0007, ADR-022):* a top-level window owned by `Progman` and kept at `HWND_BOTTOM` through `WM_WINDOWPOSCHANGING` stays under app windows, stays visible through Win+D and Win+M, shows on every virtual desktop and survives an Explorer restart (re-owned on `TaskbarCreated`). Without the owner, `HWND_BOTTOM` once put a widget below `Progman`, out of sight. Our layered child of `Progman` or the wallpaper `WorkerW` never drew, so widgets sit above the desktop icons. No show-desktop hook is needed.
4. **Click-through when locked.** Combine `WS_EX_TRANSPARENT` and `WS_EX_LAYERED`, or return `HTTRANSPARENT` from `WM_NCHITTEST`. Locked widgets ignore the mouse unless **Ctrl** is held, which still allows hover tooltips.

   *Result (FEAT-0008, ADR-023):* `WS_EX_TRANSPARENT` on the layered window, set while the widget is locked and click-through. A low-level mouse hook, installed only while some widget is click-through, clears it while the pointer is over the widget with Ctrl down. `HTTRANSPARENT` was not used: it only passes clicks to windows of the same thread, never to the desktop. Hover tooltips on a click-through widget need Ctrl.
5. **Multi-monitor and DPI.** Handle `WM_DPICHANGED` when a widget is dragged across monitors. If a monitor disappears, bring the widget back onto a visible monitor.

   *Result (FEAT-0008, ADR-024):* per-monitor v2 DPI awareness; on `WM_DPICHANGED` the widget is drawn again at the new DPI and moved to the suggested rectangle. At start and on `WM_DISPLAYCHANGE`, a widget on no monitor is moved into the nearest monitor's work area. Checked with a 150 % scaling change and an off-screen start on one monitor; a drag across monitors and an unplugged monitor were not checked.
6. **Full-screen detection.** Use `SHQueryUserNotificationState` to pause rendering while a game or presentation is running.

   *Result:* not run in M0. The owner deferred it on 2026-12-16 to M5, which builds the pause it serves (ROADMAP M5); its ADR comes with that work.

### 5.3 Interaction

- **Drag:** left-drag anywhere when unlocked. Three kinds of snapping, each on or off (`[snap]`, §8.3):
  - **Grid:** 8 DIP by default, counted from the top-left of the monitor's work area.
  - **Screen edges:** the edges of the monitor's work area (the monitor minus the taskbar and app bars), kept `edge_gap` away.
  - **Other widgets:** side by side with a neighbour, `widget_gap` apart, or lined up with the edges of a neighbour above or below.

  A gap of 0 is flush. Edge and widget snaps apply only within `threshold` (10 DIP) and win over the grid; each axis takes its nearest snap on its own. Everything off is freeform, and holding **Alt** makes one drag freeform. Sizes are DIPs, scaled by the monitor's DPI.
- **Resize:** unlocked, a click on a widget **selects** it (FEAT-0114; owner, 2026-12-31): it is framed in the accent colour with eight grips, one at each corner and at the middle of each edge. Held within 8 DIP of an edge it is resized by that edge, and within 16 DIP of two by their corner; held anywhere else it is moved as before. It is never made smaller than its `min_size`: the edge across stays where it is. A button pressed anywhere off every widget unselects it (the low-level mouse hook of spike 4 is installed while a widget is selected, too, and sees only where a button went down); selecting another widget, locking it or hiding it does as well. A locked widget, a click-through one and the Dock are not selected. The new size and place are saved as a drag's end is. Or set the size numerically in settings. Elements lay out relative to the widget size, or scale uniformly when `scale_mode = "uniform"`.
- **Context menu** (right-click on a widget):
  - Lock / Unlock
  - Click-through
  - Z-order ▸
  - Opacity ▸
  - Edit in Settings…
  - Duplicate (new instance with the same settings)
  - Rename
  - Show logs
  - Refresh
  - Hide
  - Remove

  A widget whose type has several looks has a submenu for them under Z-Order, the current one ticked: a clock's **Face ▸** Digital, Analog, Neon Ring (FEAT-0040, [specs/widgets.md](specs/widgets.md) §5). The choice is saved in the instance's `[instance.settings]`.

  Built so far (FEAT-0025): Lock, Click-Through, Z-Order, Duplicate, Remove... and Close. **Close** is the list's Hide (owner, 2026-12-19): it hides that one widget and is remembered (`visible = false`), so the widget stays away after a restart; its settings are kept, and the tray's Show All brings it back. **Remove...** asks first (No is the default) and deletes the instance. **Duplicate** puts an unlocked copy 24 DIP down and across. Every change, and the end of a drag, is written to `layout.toml`.
- **Tray menu:**
  - Show / Hide all
  - Restart Widgets: plays the widgets that are shown in again, one after the other, as at the start (FEAT-0072)
  - Lock / Unlock all (Unlock once every widget is locked)
  - Theme ▸ Dark / Light / System (§4.4)
  - Skins ▸ (toggle)
  - Settings…
  - Pause updates
  - Start with Windows ✓
  - Restart Zenith
  - Open logs folder
  - Check for updates
  - Exit (stops the supervisor too, so nothing restarts)

---

## 6. Skins, plugins and packages

### 6.1 Terminology

- **Widget**: one desktop window, defined in a `.widget.toml`.
- **Skin**: a folder of widgets plus a shared theme, assets and an optional script. It's the unit you share. Since CR-0003 a skin also holds the **look** (colours, backgrounds, backdrop, widget fonts) and the layout; one skin is **current**, and a change made in Settings or on the desktop is saved to it ([specs/skins-hold-the-look.md](specs/skins-hold-the-look.md), ADR-035). Zenith Nova, the skin that comes with the app, is read-only: the first change makes a copy of the user's own.
- **Plugin**: a *provider* that adds a new data source. Built-in providers are Rust. Third-party providers are **Rhai scripts** in v1, with WASM possible later.
- **Instance**: one copy of a widget on the desktop. Any widget can have many instances, each with its own settings (§4.5).
- **Layout**: which widget instances exist, plus their position, size, lock state and overrides. It is kept in the current skin's folder (`layout.toml`), so making another skin current rearranges the desktop unless the user keeps their layout (CR-0003).

### 6.2 Skin folder layout

```
ZenithDeskletData/skins/zenith-nova/
├── skin.toml              # manifest: id, name, version, author, permissions, theme
├── theme.toml             # tokens (accent, text, bg...), fonts
├── look.toml              # a skin of the user's: the look set in Settings (CR-0003); not in the built-in skin
├── layout.toml            # a skin of the user's: the widgets, their places and own settings (CR-0003)
├── widgets/
│   ├── cpu-ring.widget.toml
│   ├── clock.widget.toml
│   └── ...
├── scripts/
│   └── uptime.rhai        # optional custom provider
└── assets/
    ├── fonts/  (OFL-licensed only)
    └── images/
```

### 6.3 Example `skin.toml`

```toml
[skin]
id       = "zenith-nova"
name     = "Zenith Nova"
version  = "1.0.0"
author   = "Zenith Desklet"
engine   = ">=0.3"            # min app version

[[provider]]                  # a data source of its own, from a script
id       = "uptime"
script   = "scripts/uptime.rhai"
interval = "5s"

[permissions]                 # asked of the user, each one off until ticked
network   = ["api.open-meteo.com"]
providers = ["cpu"]           # built-in values its scripts may read
location  = false             # a sensitive provider, by name
```

### 6.4 Example widget: CPU ring

The format is [specs/skin-format.md](specs/skin-format.md): elements are a
tree written flat (`in` names the group an element is inside), colours are
theme tokens by name, and a widget's settings, `when`, `repeat` and sizes
are declared, never scripted.

```toml
[widget]
name     = "CPU"
size     = [180, 180]         # DIPs

[[source]]
type     = "cpu"
interval = "1s"

[[element]]
id   = "ring"
type = "layers"
padding = 12

[[element]]
in        = "ring"
type      = "arc"
bind      = "cpu.total"
thickness = 8
segments  = 48                # neon segmented look
start_angle = 135
sweep     = 270
color     = "accent"
warn_at   = 0.75
crit_at   = 0.90
glow      = { radius = 6, strength = 0.6 }
animate   = { ease = "out-cubic", ms = 400 }

[[element]]
in     = "ring"
type   = "text"
bind   = "cpu.total"
format = "{:.0}%"
role   = "widget_display"
size   = 32
align  = "center"
x = "0%"
y = "0%"
w = "100%"
h = "100%"
```

### 6.5 Security model

Imported skins are **untrusted**.

- **No native code.** Skins can't load DLLs, run executables or open shells.
- **The Rhai sandbox** has:
  - Operation, call-depth, size and time limits, and a cap on what a script keeps between samples. Memory inside one sample is bounded by those, not capped as a total ([specs/scripts-and-permissions.md](specs/scripts-and-permissions.md) §4.3, ADR-036).
  - No file system access except `assets/` inside its own skin, read-only.
  - Network access only through a host function `http_get(url)`, and only to hosts listed under `[permissions].network`.
- **Sensitive providers** (`location`, `eventlog`, `public_ip`, `clipboard`, `input_activity`) must be declared, and the user must approve them.
- **Approval** is given in Settings → Skins → Permissions, one checkbox for each ask, and kept in `approvals.toml` in the data folder, never in the skin. Every skin but the built-in one needs it before any of its scripts is compiled or run.
- **Actions** such as "launch app" or "open URL" go through host functions that show a **one-time confirmation** for each new target.
- **The import dialog** shows the manifest, the permission list and a file list before anything is extracted. Archive paths are normalised to block zip-slip (`..`, absolute paths).
- **Unknown fields** in TOML produce a warning, not a silent pass.
- **Fonts in a skin** (`assets/fonts/`) are accepted only with a licence file beside them, checked by magic bytes (TrueType, OpenType, collections), limited to 20 MB each, and parsed on a worker thread before use. A pack never carries a font copied from Windows (§13.2).

### 6.6 Export and import (`.zdpack`)

[specs/packs.md](specs/packs.md) is the spec (FEAT-0048, ADR-037). In short,
a `.zdpack` is a zip:

```
manifest.toml        # [pack] format = 1, kind (skin | skin-layout | settings), app version, created
consoles/<name>.toml # the collections of the user's that its Console Runners play
skins/<id>/...       # one skin, or every skin of the user's: skin.toml, look.toml, layout.toml, widgets/, scripts/, assets/
config.toml          # kind settings only
wallpapers/...       # backdrop pictures, when the user included them
```

- **Export options**, written to `exports/`:
  - *Skin only*: for sharing.
  - *Skin + my layout*: "my desktop".
  - *All settings*: backup and migration.
  The backdrop picture and paths outside the data folder are left out unless ticked. Approvals and fonts from Windows are never in a pack.
- **Import:** the pack is checked whole before anything is written (sizes, every entry's name, only the places above), then the review dialog shows what it is, what it asks for and every file. A skin with an id the user has is replaced or kept beside it, as the user chooses; a backup is merged or restores `config.toml` too. Nothing is approved by importing.
- **Positions** are stored as a **monitor index plus a percentage**, so they map sensibly onto a different screen setup.
- **Versioning:** `[pack] format = 1`. The importer migrates older formats forward and refuses a newer one.

---

## 7. Widget catalogue

Every widget is a built-in skin widget backed by one or more providers. 🌐 means a network call. 🔒 means opt-in or permission-gated. The system providers and every key they publish are in [specs/providers.md](specs/providers.md).

Every widget is a **live, multi-source, interactive card** (the idea taken from SitDeck, PROPOSAL §8): it binds keys from as many providers as it needs, updates the moment one of them changes, and opens a detail view or runs its action on click (§5.3). A widget with one source is the simple case of the same thing, not a different kind.

| Widget | Provider(s) and data source | Default display | Notes |
|---|---|---|---|
| **System Monitor** | `cpu` (PDH `% Processor Utility`, as Task Manager), `memory`, `gpu` (PDH `\GPU Engine(*)\Utilization Percentage`; memory in use from `\GPU Adapter Memory(*)\Dedicated Usage`, since DXGI's `QueryVideoMemoryInfo` counts only our own process) | Segmented arcs and mini graphs | Temperatures are a *stretch goal*: Windows has no reliable unprivileged API (WMI thermal zones are often missing or need admin). |
| **Log Scroller** 🔒 | `eventlog`, `zenith`, `file`, `folder` (see [§7.3](#73-log-scroller-multi-source)) | `console` with colour by level | Any number of instances, each with its own sources. Event-driven, no polling. |
| **Code Scroller** | `code`: a file, a folder of files, pasted text or the built-in sample (see [§7.5](#75-code-scroller)) | Smooth-scrolling code with line numbers and syntax colours | Continuous or One Round; speed set per instance. Streams huge files; any non-text file is shown as a hex dump. Animated only while visibly scrolling. |
| **Weather** 🌐 | `weather`: **Open-Meteo** (no API key) | The sky as a line drawing, temperature, feels-like, humidity, wind, chance of rain, sunrise and sunset, 5-day strip ([specs/weather.md](specs/weather.md)) | The shared place of Data & Privacy (manual city search by Open-Meteo geocoding, Windows Location API 🔒, or IP-based 🌐🔒), or a town of the widget's own. Units once, on Data & Privacy. Minimum interval 15 min. Offline cache with its age (ADR-058). Haze from Open-Meteo's Air Quality service, with its own switch (ADR-059). |
| **Prayer Times** 🌐 | `prayer`: inside Malaysia, **JAKIM e-Solat** times for the zone, with OmniToaster's fallback order; elsewhere, or when JAKIM can't be had, **computed locally** with the standard astronomical algorithm (§7.4). Methods: JAKIM (default), MWL, ISNA, Egypt, Umm al-Qura, Karachi, Kemenag, etc. Asr: **Shafi'i (default)** or Hanafi. High-latitude rules. | Next prayer countdown and a list of today's times, with the source shown | **No audio alert** (owner's decision); the prayer whose time has come is highlighted. The Hijri date is JAKIM's when JAKIM is the source, otherwise computed locally. |
| **Disk Space** | `disks` (`GetDiskFreeSpaceExW`) plus `diskio` (PDH) | Bar per volume and read/write graph | Hot-plug aware. |
| **News / Feed Ticker** 🌐 | `feed` (`roxmltree`, ADR-061; up to ten `https://` RSS and Atom addresses on each widget, the first starting as Bernama's English news) | Horizontal ticker or list | Click opens the link in the browser (confirmed once per site; only `http` and `https`). Respects caching headers; an address is asked once whatever widgets show it. Spec: [specs/feed.md](specs/feed.md). |
| **Clock** | `time` (ticks aligned to the second or minute boundary) | Digital, analog, neon-ring seconds, or two of them one over the other in the order the user chose; per clock, the date under it on or off, and for the analog face hour numbers, hour marks and the second hand (FEAT-0043) | A minute-only clock wakes once a minute. |
| **Calendar** | `calendar` (the month grid, due again just past local midnight) plus optional local `.ics` file | Today's date as the title and the month grid with today highlighted, in any of seventeen calendars (FEAT-0064, CR-0029) | A second calendar's date beside it: Hijri and Gregorian, or any two. JAKIM's Hijri date comes with Prayer Times: while a month of JAKIM's is kept, the Hijri calendar follows it ([prayer-times.md](specs/prayer-times.md) §8). |
| **Battery** | `battery` (`GetSystemPowerStatus` plus `RegisterPowerSettingNotification`) | Arc, time remaining, charging glyph | Event-driven. On a PC without a battery it stays and says it is on AC. |
| **Volume** | `audio` (Core Audio `IAudioEndpointVolume` plus `IAudioMeterInformation` for peaks) | Volume level and live VU meter | Scroll to change volume, click to mute. The VU meter animates only while audio plays. |
| **Wireframe** | none | An outline shape that keeps turning, one of 47: solids, planets and spacecraft, buildings, landmarks and emblems of Malaysia, heads, animals and objects ([specs/elements.md](specs/elements.md) §4.22) | Speed per shape; on the planet and the earth a blinking dot at the coordinates the user sets; a title under it, off at first. Not on a new desktop: it never rests while shown (§14). |
| **Network Monitor** | `network` (`GetIfTable2` deltas; per interface) | Up/down graphs and totals | Selectable interface or auto (default route). |
| **World Map Location** 🔒🌐 | `geo` (Windows Location API, or IP geolocation as fallback) | Equirectangular map with a blinking dot in the secondary colour where you are, rings going out from it like a signal (owner, 2026-12-28), and the day/night terminator | Map asset: **Natural Earth** (public domain), the 1:110m coastline as points in the exe, the same the Earth wireframe has. The place is the shared one or a town of its own; the widget asks nobody ([specs/world-map.md](specs/world-map.md)). |
| **Local and Public IP** 🌐(public) | `ip.local` and `ip.local.all` (`GetAdaptersAddresses`), and `public_ip.address` 🔒 (GeoJS, ADR-060; [specs/ip.md](specs/ip.md)) | Table: adapter, IPv4, IPv6; the public IP in a line under it | Public IP is off until enabled. Refreshes on network change, not on a timer. |

### 7.1 Suggested extra widgets (Claude's suggestions)

| Widget | Data source | Why it fits |
|---|---|---|
| **Now Playing** | WinRT `GlobalSystemMediaTransportControlsSessionManager` | Album art, title, play/pause/next. Works with Spotify, browsers and anything else that reports to Windows media controls. |
| **Top Processes** | `processes` (our own Windows calls, with the widget) | Table of the top 5 by CPU or RAM. A good companion to System Monitor. |
| **Pomodoro / Focus Timer** | local | A ring countdown with a session counter. |
| **World Clocks** | `time` plus the `chrono-tz` database | Several cities, with day/night shading. |
| **Ping / Latency** | ICMP (`IcmpSendEcho2`) to a host the user chooses | A latency sparkline with jitter. Useful for gamers. |
| **Sunrise / Sunset / Moon phase** | computed locally | Shares the astronomy code with Prayer Times. |
| **Countdown** | local | Days or hours until a named event. |
| **Sticky Note** | local, Markdown-lite | Quick notes kept on the desktop. |
| **Clipboard History** 🔒 | `AddClipboardFormatListener` | The last N text clips, click to copy again. Opt-in for privacy. |
| **Uptime and Session** | `GetTickCount64`, last boot time | Built in M3 as **Uptime** (FEAT-0065): rings, days, since when and the next milestone. The session's start is not shown. |
| **Audio Visualiser** | WASAPI loopback, FFT | Neon spectrum bars, active only while audio plays. Gated by a CPU budget. |
| **HUD "Cockpit" Composite** | several providers | A large sci-fi panel that combines CPU, RAM, network and the clock. It's the built-in skin's showpiece. |
| **Matrix Rain** | `cpu` | A scene of the Animation widget, not a widget of its own: falling glyphs in the accent colour, heavier when the CPU is busy while Follow CPU is on. FEAT-0078. |
| **Radar** | `processes` (comes with Top Processes) | A sweeping beam; each blip is a running app, sized by the memory it uses. FEAT-0079. |
| **Reactor Core** | `cpu`, `gpu` | A glowing core that spins faster and gets hotter with the CPU's and GPU's load. FEAT-0080. |
| **Desktop Pet** | `cpu`, `time`, and how long there was no input | A small neon robot or cat that sleeps when the PC is idle, sweats under load and yawns late at night. FEAT-0081. |
| **Star Map** | `time` and a place, worked out on the PC from a small star catalogue | The night sky above the user's place now. FEAT-0082. |
| **Orrery** | `time`, worked out on the PC | The planets where they are today, turning slowly around the sun. FEAT-0083. |
| **Git Pulse** | the folders' Git data, read only | Branch, uncommitted files and a year of commits as a heat map, for project folders the user chose. FEAT-0084. |
| **Build Status** | the forges' APIs, HTTPS only | CI runs on Forgejo and GitHub as lights, flashing when one fails. FEAT-0085. |
| **Service Watch** | HTTPS requests and ICMP (with Ping) | Up or down lights and answer times for servers and sites the user chose. FEAT-0086. |
| **Habit Grid** | local, kept in the data folder | Daily habits as a coloured year grid, with streaks; a click marks today. FEAT-0087. |
| **Year Progress** | `time` | How much of the day, week, month and year has gone, in rings. FEAT-0088. |

### 7.2 Dock (macOS-style app launcher)

[specs/dock.md](specs/dock.md) is the spec and refines this section (FEAT-0053, 2026-12-27): it is built in four parts, with the hover and click effects and rearranging by hold and drag brought into the first, and running a skin's script from the dock is left out.

A dock is a special widget: a bar of app icons on a screen edge, with hover magnification, running-app indicators and custom icons. You can have several docks (for example one per monitor, or one for apps and one for folders).

```
            ╭──────────────────────────────────────────────────────────╮
            │  ▢   ▢   ▣  ▇▇  ▣   ▢  │  ▢   ▢  │  ▤   🗑              │   ← icons grow under the cursor
            │  •       •       •                                       │   ← dot = app is running
            ╰──────────────────────────────────────────────────────────╯
              apps ……………………………………   separator   folders/stacks
```

**Items**

| Item type | What it does |
|---|---|
| **App** | A `.exe`, a `.lnk` shortcut, or a Store/UWP app (launched as `shell:AppsFolder\<AppUserModelID>`). Optional arguments and working folder. Option: *Run as administrator*. Picked from the list of installed apps, which has web apps from Chrome and Edge too (dock.md §4.7), or as a file. |
| **Command** | What Windows' Run box takes: a `shell:` name, `ms-settings:display` or another program's own address (dock.md §4.7). |
| **Folder / Stack** | Click opens a fan or grid of the folder's contents, like macOS stacks (sorted by name, date or kind; 200 entries in a grid, 9 in a fan), or one of six more views: carousel, Cover Flow, orbit, spiral, cards, honeycomb. An app's windows can be shown the same way, and there are seven ways to open (dock.md §4.12, ADR-048). Files have the preview File Explorer shows, and a larger one shows beside the view while the pointer rests on an entry; both can be switched off (dock.md §4.13, ADR-049). Or opens it in Explorer (dock.md §4.11). |
| **File / URL** | Opens with its default app. URLs show the site's favicon if one is cached, otherwise a globe icon. |
| **Action** | Built-in actions: Show desktop, Lock PC, Sleep, Recycle Bin (shows full/empty), Zenith Settings, Run a script from the skin (sandboxed). |
| **Separator** | Splits groups. |

**Custom icons**

- By default, the icon is extracted from the app itself: `IShellItemImageFactory::GetImage` at 256 px, which also works for `.lnk` and Store apps. It's cached in `cache/icons/`.
- One look for the whole dock, made from each app's own icon: Monochrome, Wireframe, Shaded, Hatched, Neon, Blueprint, Hologram, Duotone, Halftone, Glass, Metal or Pixel (dock.md §4.9).
- Right-click → **Change icon…**: choose a PNG, ICO, BMP, GIF or JPG, copied into `icons/` (ADR-046). Also an SVG. **Icon packs** are folders of images (`ZenithDeskletData/iconpacks/<pack>/`) matched to apps by their names, so a whole dock can be re-themed at once (dock.md §4.16). SVG is rendered with `resvg` (ADR-050).
- Per-icon options: tint with the accent colour (for monochrome icon packs), custom label, badge.

**Look and behaviour**

| Setting | Options |
|---|---|
| Position | Bottom, top, left, right; per monitor; offset along the edge |
| Icon size | 24–128 DIP |
| Magnification | Off, or up to 2.5×, with adjustable spread (how many neighbours grow) |
| Background | Same modes as every widget: solid, transparent, acrylic, Mica, image. Corner radius and outline in the accent colour. |
| Indicators | Dots (one a window, up to three), a line or a glow under running apps |
| Labels | Tooltip-style label above the hovered icon |
| Auto-hide | Never, always, or only while a window covers it; it slides away, fades, shrinks or goes icon by icon (dock.md §4.14). It reappears when the mouse touches that screen edge (a thin invisible trigger window along the edge, so no mouse polling) |
| Reserve space | Optional: register as an AppBar (`SHAppBarMessage`) so maximised windows stop above the dock, like the taskbar. It shares the edge with the other bars; see *Alongside the taskbars* below |
| Animations | Launch bounce, magnification, smooth reorder; all respect the global animation toggle and battery saver |

**Interaction**

- **Click** an app: launch it, or bring its window to the front if it is already running. Click again: minimise it. A minimised window pours out of its icon and back in, by one of ten effects (dock.md §4.8, ADR-045). Several windows: show a small window list, or a picture of each in one of eight views (dock.md §4.12).
- **Middle-click or Ctrl+click:** start a new instance.
- **Drag in** an exe, shortcut, folder or file from Explorer to add it. **Drag** icons to reorder. **Drag out** of the dock to remove (with a "poof" animation and Undo; dock.md §4.10, ADR-047).
- **Right-click:** Open, Open as administrator, Show in folder, Close window, Force close (dock.md §4.6), Change icon…, Rename, Remove from dock, Dock settings…
- **Scroll** over an icon (optional): switch between that app's windows.
- **Running apps not pinned** can optionally appear at the end of the dock, like macOS, with Keep on Dock in their menu (dock.md §4.17).

**How it works (Windows)**

- Launch through `ShellExecuteExW`, so shortcuts, Store apps and file associations all behave as in Explorer.
- Running indicators: a `SetWinEventHook` for window create/destroy/show, matched to dock items by process image path (`QueryFullProcessImageNameW`) or AppUserModelID. Event-driven, no polling, on a thread of its own (ADR-044).
- Activate a window with `SetForegroundWindow` (allowed because the click on the dock gives us the foreground right).
- Magnification is the only continuous animation: it runs on the frame clock only while the mouse is over the dock, and stops when it leaves.

**Alongside the taskbars**

The dock lives **alongside** the Windows taskbar and the owner's own FlexTaskbar (a sibling project, itself an AppBar); there is no option to hide or replace the Windows taskbar (owner's decision).

- With *Reserve space* on, the dock registers with `ABM_NEW`, proposes its rectangle with `ABM_QUERYPOS` and takes the one the shell hands back with `ABM_SETPOS`, so on an edge it shares with the taskbar or FlexTaskbar it stacks beside them instead of overlapping.
- With it off, the dock places itself inside the monitor's **work area**, which already excludes every AppBar, so it never sits under either bar.
- It re-plans on `ABN_POSCHANGED` (another bar moved or resized), hides for a full-screen app on `ABN_FULLSCREENAPP` like the bars do, and registers again when Explorer restarts (`TaskbarCreated`), because Explorer forgets every AppBar.
- AppBar messages and `SetWindowPos` call back into window procedures, including another bar's in the same process: nothing borrowed may be held across them, and a dock is named by its id while docking, never by "the active one" (a lesson from FlexTaskbar; GOTCHAS → Dock).
- Default position: the bottom of the primary monitor, above whatever bars are already there.

**Saving, sharing and security**

- Dock items, icon choices and settings are part of the session (`layout.toml`), so they are restored at startup like every other widget.
- In a `.zdpack` export, a dock's **look** (size, background, magnification, icon pack) is always included. **Items** are included only if the user ticks "Include Paths Outside the Data Folder", because paths are specific to one PC. On import, items whose app isn't found are shown greyed out with "Locate…".
- An imported dock never launches anything by itself. The first launch of each item from an imported pack asks for confirmation.
- Activity log: items added, removed and launched. Errors (missing exe, failed launch) go to the error log.

### 7.3 Log Scroller (multi-source)

[specs/log-scroller.md](specs/log-scroller.md) is the spec and refines this section (FEAT-0052, 2026-12-26): choosing a source in Settings approves it, and notifications, the ticker, line wrap and opening Event Viewer come later.

A live, auto-scrolling log view. Add as many as you like, each with its **own sources, filters and look** (see §4.5). One instance can also **merge several sources** into one timeline, with a coloured tag showing where each line came from.

**Sources**

| Source kind | What it reads | How | Permission |
|---|---|---|---|
| `eventlog` | Any Windows Event Log channel: System, Application, Setup, Windows PowerShell, `Microsoft-Windows-*/Operational` channels, and others | `EvtSubscribe` live subscription, optional XPath query | 🔒 approved once per channel. The Security channel needs Zenith to run as admin, so it's shown as unavailable otherwise. |
| `zenith` | Zenith's own log categories (activity, error, fetch, animation, ...) | Directly from the in-process log feed, not by reading files | None |
| `file` | Any text log file chosen by the user (game servers, web servers, app logs) | Its size asked twice a second through the open handle (ADR-040); follows log rotation (file truncated or replaced) | 🔒 The file path is chosen by the user in Settings. Skins can't pick files themselves. |
| `folder` | The newest file in a folder matching a pattern (`*.log`) | Same as `file`, switches when a newer file appears | 🔒 as above |
| `wsl` | A file inside a WSL distro | `wsl.exe` running `tail -F` | 🔒 as `file`; never from a pack |
| `ssh` | A file on another machine | Windows' `ssh.exe` running `tail -F`, with the user's own keys and config, never a password | 🔒 as `file`; never from a pack |
| `command` | What any program prints, for example `docker logs -f web` | Child process without a shell, stdout and stderr | 🔒 as `file`; never from a pack |

**Per-instance settings**

- **Sources:** one or more, each with an optional label and colour tag.
- **Filters:** minimum level, include/exclude text or regex, event IDs or providers (Event Log), and per-source rules.
- **Parsing:** `auto` (detects common timestamp + level formats), `plain`, `json` lines, or a custom regex with named groups `time`, `level`, `source`, `message`.
- **Display:**
  - Only the level's word is coloured, using the theme's `text_dim`, `info`, `warn` and `crit` tokens (elements.md §4.15).
  - Columns: time, level, source, message, with time format and line wrap options.
  - Max lines kept (default 500).
  - Scroll mode: newest at the bottom (console), newest at the top (feed), or ticker.
  - Highlight rules: for example "lines containing `ERROR` glow red".
- **Behaviour:**
  - Auto-scroll pauses while the mouse is over the widget and resumes on leave, or with a "jump to latest" button.
  - Click a line to copy it. Double-click an Event Log entry to open it in Event Viewer.
  - Optional notification for lines matching a rule (rate-limited).
  - Start position: last N lines, or only new lines.

**Cost**

Every source is event-driven, but for a size check twice a second on each followed file, because Windows does not report writes to a file its writer keeps open (ADR-040). A quiet log uses next to no CPU. A very busy source is rate-limited to a set number of redraws per second (default 10), with lines batched between redraws, so a noisy server log can't make the widget expensive.

### 7.4 Prayer Times: sources and fallback

Prayer Times follows the sibling project OmniToaster's prayer spec, whose choices were checked against JAKIM's own published tables; the differences are listed at the end. Owner's decisions: the JAKIM method and Shafi'i Asr by default, JAKIM e-Solat inside Malaysia with OmniToaster's fallback order, and no audio alert.

**Source setting** (per instance): *Auto* (default) · *JAKIM* · *Calculated*. Auto asks JAKIM only when the location is in Malaysia, mapped to one of JAKIM's zones (about 60); Calculated never asks.

**Where the location comes from.** Each instance has a place: a city from the search, or a JAKIM zone picked from the list. With none set it uses the global `location` setting (§8.3), which is `manual` by default, so a default install never asks Windows or an IP service where it is. The Windows Location API and IP geolocation are used only when the user has turned them on (§6.5, Settings → Data & Privacy). A city in Malaysia is mapped to its JAKIM zone; a JAKIM zone needs no coordinates for JAKIM times, and uses its reference point when it has to fall back to calculation.

**JAKIM e-Solat.** The `takwimsolat` endpoint of `e-solat.gov.my`, one zone a month at a time, on a worker thread, HTTPS with the usual timeout, logged in the `fetch` category (ADR-016). It is **not a documented public API**, so its path and shape can change without notice:

- every field is validated, and a response without today's date is a miss, not a success;
- a request range never crosses 31 December — JAKIM answers HTTP 500 to that once the next year is published;
- recorded responses are kept as test fixtures, so a change of shape fails a test rather than a user's widget.

**Fallback order** — one function, the only place it lives, each step logged:

1. A fresh cache entry for this zone and date → use it.
2. A live fetch succeeds → use it and update the cache.
3. A cache entry for today older than 30 days → use it, labelled with when it was fetched (JAKIM's published times beat a calculation).
4. A bundled dataset has the date → use it ("Offline data"). Only if JAKIM's terms allow bundling; until that is checked nothing is bundled and this step finds nothing. If data is ever bundled, the widget warns 30 days before its last date.
5. Calculated → use it, labelled "Calculated (fallback)".
6. Nothing → keep the last known times, marked stale, with one `error` log line a day.

**Calculated mode.** The JAKIM preset uses Fajr 18.0° and Isha 18.0°: OmniToaster found that the often-quoted 20.0° puts Fajr about ten minutes early against JAKIM's tables, and 18.0° keeps every time within three minutes. Asr is Shafi'i by default, shown and documented because a mismatch silently moves Asr by about 55 minutes. Imsak is ten minutes before Fajr and Dhuha twenty-five minutes after sunrise (JAKIM's own offsets); where JAKIM is the source, its published Imsak and Dhuha are used. In Malaysia without JAKIM, times are labelled **approximate**. Outside the polar circles nothing is invented; inside them the high-latitude rule the user picked applies, and with none picked a missing time is shown as missing.

**What the widget shows:** its source — "JAKIM e-Solat", "JAKIM (fetched <date>)", "Offline data", "Calculated", "Calculated (fallback)", plus "approximate" where it applies — so a fallback is never silent. The zone's code stands under the source, with "approximate" beside it ([prayer-times.md](specs/prayer-times.md) §6, §8).

**Cache:** `cache/prayer/`, one file per zone and month.

**Differences from OmniToaster:** no azan and no sound at all; no toasts (failures show on the widget and in the log); English labels only; one widget per location, any number of instances.

---

### 7.5 Code Scroller

A window that scrolls through long text, source code or any file, line after line, like someone reviewing code on a hacker's screen. Unlike the Log Scroller (§7.3), which shows **new** lines as they arrive, the Code Scroller reads **existing** content from top to bottom. Add as many as you like, each with its own source, motion and speed (§4.5).

**Sources** (one per instance)

| Source | What it reads | Notes |
|---|---|---|
| `file` | Any file the user picks in Settings: source code, text, Markdown, config, a log | Opened read-only and shared (`FILE_SHARE_READ \| FILE_SHARE_WRITE \| FILE_SHARE_DELETE`), so the file is never locked. Changes on disk are picked up at the start of the next pass. |
| `folder` | Every file in a folder matching a pattern (`*.rs;*.toml`), optionally recursive, in name or random order | Plays the files one after another, with a header line naming each one. Binary and oversized files are skipped unless hex view is on. |
| `text` | Text pasted into the instance's settings | Stored as `ZenithDeskletData/widgets/<hash>.txt` (limit 48 KB: what one message from Settings holds; a longer text is a file), named in `layout.toml`, so moving the widget never rewrites it. An export of the layout carries it. |
| `sample` | A built-in demo text shipped with the skin | The default, so a new instance moves at once without asking for a file. |

The user chooses files and folders in Settings, never a skin, as for the Log Scroller (§6.5). No extra permission prompt is needed, because the user picked the source. A path outside the data folder is absolute and is dropped from exports unless "include" is ticked (§6.6).

**Huge files.** A file is **never read whole**. A thread of its own streams it into a bounded read-ahead buffer (400 lines) and refills the buffer as lines scroll off, so a multi-gigabyte file costs the same memory as a small one. A line longer than the limit (default 1 000 characters) is truncated with an ellipsis, or wrapped if wrapping is on. Text is decoded as UTF-8, or UTF-16 when it has a BOM; invalid bytes show as `U+FFFD` instead of failing the file.

**Any file.** A file that isn't text (a NUL byte or a binary magic number in its first 8 KB) is shown as a **hex dump**: offset, 16 bytes in hex and their ASCII, in `xxd` style. The `Hex View` setting is Auto (the default), Always or Never; with Never, a binary file shows "Not a text file" and a folder skips it.

**Per-instance settings**

| Setting | Choices | Default |
|---|---|---|
| **Mode** | **Continuous**: at the end, start again from the top (or the next file in the folder) after a short gap. **One Round**: scroll to the end once and stop there. | Continuous |
| **Motion** | **Type and Scroll** (owner, 2026-12-27: both at once): each line is typed while the page glides up. **Smooth Scroll**: lines glide up at an even pace. **Typewriter**: each line is typed out character by character, with a blinking cursor, then the view moves up a line. | Type and Scroll |
| **Speed** | Scrolling: 30 to 1 800 lines a minute. Typing: 10 to 400 characters a second. A slider each with a number field. | 180 lines/min · 60 chars/s |
| **Cursor** | Where it types: Block, Bar, Underline, Outline or Hidden (CR-0010) | Block |
| **Review Pauses** | Off, or "human-like": dwell for a moment at blank lines, function and block starts and comments, as if reading; a small random variation in pace | Off |
| **Start At** | Top, a random line, or where it stopped last time (saved with the instance when it pauses and when Zenith exits, not on every line) | Top |
| **Language** | Auto (from the file's extension or name; without a known one, and for pasted text, from its first lines: a `#!` line, `<?xml`, or the words and marks a language is known by), a named language, or Plain | Auto |
| **Display** | Line numbers, current-line highlight band, wrap or truncate, top and bottom fade, font size, tab width | Line numbers and fade on |
| **When Hovered** | Keep scrolling, or pause until the mouse leaves | Pause |
| **Frame Rate** | 10 to 60 fps | 30 fps |

The speed is set in Settings → Widgets → the instance, and also live on the widget: **Ctrl + mouse wheel** changes it in steps and shows the new value briefly. A change made either way is saved to the instance.

**One Round.** At the end the widget stops on the last screen and shows an end marker (`-- end of file --`, `theme.text_dim`). A click starts it again from the top. Nothing runs while it waits.

**Interaction.** A click pauses and resumes. The mouse wheel scrolls by hand while paused. A double-click opens the file in its default app through the confirmed-action host function (§6.5). The context menu has Pause, Restart, Faster, Slower and Open File.

**Syntax highlighting.** A small built-in highlighter, with no new dependency, colours keywords, types, functions, strings, numbers and comments for the common languages:

- Rust, C and C++, C#, Go, JavaScript and TypeScript, Python, PowerShell and shell
- SQL, JSON, TOML, YAML, INI, XML and HTML, Markdown, and log lines (by level)

Every other file is plain text. Colours come only from theme tokens:

| Token | Used for |
|---|---|
| `theme.code_keyword`, `theme.code_type`, `theme.code_function` | Keywords, types, functions |
| `theme.code_string`, `theme.code_number` | Strings, numbers |
| `theme.code_comment` | Comments and line numbers |
| `theme.console_green`, `theme.console_amber` | A Console Runner's Green Screen and Amber Screen (§7.6) |
| `theme.text` | Everything else |

They are an editor's colours and do not follow the accent (owner, 2026-12-27).

Lines are tokenised once on the worker thread as they are read, never per frame. `syntect` was considered and rejected: it is a large dependency for a decorative effect, and it would eat into the binary budget (§14).

**Look.** The font is the **Widget mono** role (§13.2), so the digits and columns stay aligned. Optional extras: a scanline overlay, and the static layer's cached glow (§13). With animations off (the toggle, battery saver or the Windows "Show animations" setting), the widget **turns a page** every few seconds instead of scrolling, so it still reads as alive without a frame clock.

**Cost.** This is the one widget whose whole purpose is an animation, so it gets its own rules:

- The frame clock runs only while the widget is visibly scrolling. It stops when the widget is paused, waiting at the end of a round, hidden, on a powered-off monitor, or behind a full-screen app.
- Battery saver halves the frame rate.
- Visible lines are laid out once and kept in a strip a little taller than the window. A frame only shifts the strip and draws the one new line coming in, so the cost of a frame doesn't grow with the file or the window height.
- Budget (§14): one 400×300 instance at 30 fps stays under 1.5 % CPU, and 0 % while paused.

There is no provider: each widget has a feed thread that reads into its own buffer and sleeps until the widget says how far it has got (ADR-041), so two on the same file each have their own place. It never draws; the widget never opens the file. Motion, speed and pauses belong to `zenith-render`. How it is built: [specs/code-scroller.md](specs/code-scroller.md).

### 7.6 Console Runner

A make-believe hacker's console: commands are typed and servers that do not exist answer, from built-in collections or the user's own text files. It only plays text: nothing in it is ever run, sent or looked up. A `terminal` element types and answers; nine collections are in the exe, and the user's own are TOML files in `consoles/` (ADR-054). The spec is [specs/console-runner.md](specs/console-runner.md); how to write a collection is [guides/console-collections.md](guides/console-collections.md).

## 8. Data folder and configuration

### 8.1 Location resolution (at startup)

1. If `<exe_dir>\ZenithDeskletData\` exists **and is writable**, use it (portable mode).
2. Otherwise, if `<exe_dir>` is writable (for example the exe was just unzipped), create the folder there.
3. Otherwise (for example the exe sits under `Program Files`), show a clear error that names the folder and says to move Zenith somewhere writable, then **exit without touching anything**. There is **no fallback** to `%LOCALAPPDATA%` or any other location: a silent fallback would break portability without the user noticing. This matches the sibling project OmniToaster.
4. Writability is proven by writing and deleting a probe file with a unique name (`.zenith-write-probe-<pid>-<counter>`), not by reading permissions.
5. A `--data-dir <path>` command-line override exists for development and tests. Every development run uses a scratch folder: `--data-dir ./tmp-data`.

The one thing Zenith writes outside its data folder is the single HKCU `Run` value for *Start with Windows* (§11.1), and only while that option is on.

### 8.2 Layout

```
ZenithDeskletData/
├── config.toml          # the app's own: which skin is current, the Settings and menu theme, behaviours, startup, logging, privacy, update channel
├── session/
│   ├── last-good/       # copy of config + layout from the last run that stayed up ≥ 5 min
│   ├── values.bin       # last known provider values (graph history, weather) for instant display on start
│   ├── state.toml       # run state: clean_exit flag, crash counter, safe-mode flag
│   └── tray.toml        # the tray icon's window and id while running, so a killed run's icon is removed on the next start
├── skins/               # one folder a skin (ADR-035). A skin of the user's holds look.toml (colours, backgrounds, backdrop, widget fonts) and layout.toml (the widgets, their places and own styles); the built-in skin is written here at start as a reference, and put back when a file differs (ADR-033)
├── cache/               # weather/feeds/ip/geo cache, map tiles (safe to delete)
├── packs/               # imported .zdpack originals
├── icons/               # the user's own icons for dock items, each named by a hash of what it holds (ADR-046)
├── iconpacks/           # custom icon packs for docks (one folder of PNG/ICO/SVG per pack)
├── consoles/            # the user's Console Runner collections, a TOML file each (§7.6)
├── widgets/             # pasted texts, each named by a hash of what it holds (§7.5)
├── wallpapers/          # the backdrop picture acrylic and Mica blur (§5.1), one at a time: choosing another replaces it
├── logs/                # one folder of rolling files per category (see §12)
├── crash/               # crash reports (panic message, backtrace, last 200 log lines, optional minidump)
└── update/              # staging for downloaded updates
```

- All writes are **atomic**: write to `*.tmp`, then rename.
- The host watches `config.toml` and `skins/` and hot-reloads them: a hand edit applies live ([specs/hot-reload.md](specs/hot-reload.md), FEAT-0046). A skin's `layout.toml` and `look.toml` are not hot-reloaded, because Zenith writes them at every change: a hand edit is read at the next start, and one made while Zenith runs is kept only for keys and tables Zenith doesn't write.

### 8.3 `config.toml` (excerpt)

Since CR-0003 the look is the current skin's ([specs/skins-hold-the-look.md](specs/skins-hold-the-look.md), ADR-035): of the tables below, `[appearance]` but for `theme` and `animations`, and `[fonts]` but for `settings` and `use_my_fonts_in_every_skin`, are written in `skins/<id>/look.toml`, in this format, and `config.toml` names the skin with `[skin] current`. A data folder from an earlier build is moved once, at its first start, with the old files kept in `session/before-skins/`.

```toml
[fonts]                        # font ids: default | bundled:<id> | skin:<file> | system:<Family> (§13.2)
settings        = "default"
widget_text     = "default"
widget_display  = "default"
widget_mono     = "bundled:jetbrains-mono-nf"
dock_labels     = "default"
emoji           = "emoji:noto-color"   # emoji:noto-color | emoji:twemoji | plain
use_my_fonts_in_every_skin = false

[appearance]
accent_mode = "fixed"          # fixed | windows | backdrop | gradient | palette (the last two with the skin format, M3)
accent      = "#00E5FF"        # the accent in fixed mode
secondary_mode = "auto"        # auto | custom: where the secondary colour (accent_alt) comes from (§4.4)
harmony     = "nova"           # nova | complementary | split | triadic | analogous: how auto works it out from the accent
secondary   = "#B44CFF"        # the secondary colour in custom mode
text_mode   = "theme"          # theme | custom: widgets' main text (the text token, §4.4)
text        = "#E6F1FF"        # the main text colour in custom mode
label_mode  = "auto"           # auto | theme | custom: labels, units and captions (text_dim); auto is the main text dimmed
label       = "#7A8BA8"        # the label text colour in custom mode
panel_shape = "default"        # default (each skin's own) | rounded | circle | oval | hexagon | ... (specs/panel-shapes.md §1)
edge_filler = "none"           # none | dots | honeycomb | rings | wire-cubes | binary | circuit | ... (specs/edge-fillers.md §1)
widget_icons = "simple"        # simple | detailed | shaded | neon | hologram | duotone | glass | metal | mono (specs/elements.md §4.25)
theme       = "dark"           # dark | light | system: Zenith's menus and the settings window; widgets keep their skin's palette
animations  = true             # false: nothing moves. Windows' "Animation effects" off does the same
animate_meters  = true         # false: meters jump to their values
animate_appear  = true         # false: a widget is complete when it appears, with no play-in
animate_shapes  = true         # false: outline shapes stand still (specs/elements.md §4.22)
animate_code    = true         # false: a Code Scroller turns pages (specs/elements.md §4.23)
entrance        = "tv-horizontal"   # how widgets come in, and go backwards: the list in specs/elements.md §4.24
entrance_easing = "braking"    # smooth | steady | braking | speeding-up | spring | overshoot | bounce | ticking
entrance_in_turn = true        # false: widgets that come together start at the same moment
animate_effects = true         # false: no scanline and no other one-shot effect (specs/elements.md §4.21)
backdrop    = "windows"        # windows | picture: what acrylic and Mica blur (§5.1); Windows' wallpaper is never changed
backdrop_picture = "wallpapers/dunes.jpg"   # the picture, relative to the data folder; only a file in wallpapers/ is read
backdrop_behind_icons = false  # true: the picture across the desktop goes behind the desktop icons, not in front of them (ADR-022)
backdrop_area = "work"         # work | screen: the picture fills each monitor's work area (clear of a taskbar that reserves space) or the whole monitor

[behaviour]
pause_fullscreen = true
battery_saver    = "auto"

[snap]                         # dragging a widget (§5.3); everything off = freeform
grid       = true
grid_size  = 8                 # DIP
edges      = true              # the monitor's work area
edge_gap   = 8                 # DIP; 0 = flush
widgets    = true
widget_gap = 8                 # DIP; 0 = flush
threshold  = 10                # DIP; how close an edge or widget pulls

[startup]                      # see §11
start_with_windows = false     # HKCU Run key, written only when enabled (still no install)
start_delay        = "5s"      # wait after logon so Windows can settle
restore_session    = true      # reload last skins/widgets/settings
show_cached_values = true      # show last known values until fresh data arrives

[recovery]
auto_restart       = true
max_restarts       = 3         # within crash_window, then safe mode
crash_window       = "2m"
hang_timeout       = "30s"     # no heartbeat for this long = hang → restart
write_minidump     = false

[logging]                      # see §12
level      = "info"            # default for all categories
max_file   = "2MB"
keep_files = 5
keep_days  = 14
redact     = true              # mask public IP, coordinates, URL query strings

[logging.categories]           # per-category overrides; "off" disables the file
activity  = "info"
error     = "warn"
fetch     = "info"
animation = "off"              # very chatty: turn on only while debugging
perf      = "info"

[privacy]
allow_network    = true
public_ip        = false
location         = "manual"    # manual | windows | ip
manual_location  = { name = "Kuala Lumpur", lat = 3.139, lon = 101.687 }   # absent until set
off              = []          # services switched off, by name (specs/location.md §4.4)
weather_units    = "metric"    # metric | imperial: every Weather widget (specs/weather.md)

[update]
channel   = "stable"           # stable | beta
check     = "weekly"           # never | startup | daily | weekly
```

What is read so far (`zenith-core::config`, FEAT-0025): `[fonts]`, `[appearance]`, `[snap]`, `[startup]`, `[recovery]`, `[logging]` with `[logging.categories]`, `[update]` (FEAT-0108, [specs/updater.md](specs/updater.md) §3), and `[privacy]` (FEAT-0101, [specs/network.md](specs/network.md); FEAT-0102, [specs/location.md](specs/location.md)). `[snap]` is used at once; the other three are read and checked, and acted on by start-with-Windows, the supervisor and logging as each is built. `[behaviour]` and `[update]` are known names, read when what uses them is built.

- A time is a whole number and a unit: `"500ms"`, `"5s"`, `"2m"`, `"1h"`. A size likewise: `"512KB"`, `"2MB"`.
- Limits: `grid_size` 1–256 DIP; the gaps and `threshold` 0–256; `start_delay` up to 10 minutes; `max_restarts` 1–20; `crash_window` 10 s to 1 h; `hang_timeout` 5 s to 10 min; `max_file` 64 KB to 100 MB; `keep_files` 1–50; `keep_days` 1–365.
- A value that can't be used keeps its default and is a warning under `config` naming the file and the line. So is a key Zenith doesn't know in a table it reads, and a table it doesn't know. Nothing is removed from the file.
- A file that isn't TOML is reported in a tray notification with the file and the line; every setting is then its default, and the file is left alone.

---

## 9. Settings application

It's started from the tray or with a double-click on the exe while the host is already running. It is a separate process, uses `egui` and exits when closed.

```
┌ Zenith Desklet — Settings ───────────────────────────────────────────────────────────┐
│ ◉ Desktop      │  ┌───────────── Desktop preview (all monitors, scaled) ───────────┐ │
│ ▢ Widgets      │  │ ┌Monitor 1──────────────────────┐ ┌Monitor 2─────────────┐    │ │
│ ▢ Skins        │  │ │ [CPU◔] [Clock]                │ │        [Weather ☁]   │    │ │
│ ▢ Appearance   │  │ │                [Net ▁▃▅]      │ │                      │    │ │
│ ▢ Data & Privacy│ │ │ [Prayer ☾]         [Disk ▮▮▯] │ │ [Feed ▸▸▸▸▸▸▸▸▸▸▸]   │    │ │
│ ▢ Import/Export│  │ └───────────────────────────────┘ └──────────────────────┘    │ │
│ ▢ Updates      │  └────────────────────────────────────────────────────────────────┘ │
│ ▢ About        │  Selected: CPU ring                                                 │
│                │  Size [180]×[180]  Lock ☐  Click-through ☐  Z-order [On desktop ▾]  │
│                │  Background [Acrylic ▾]  Opacity ━━━●━━ 55%  Accent [● theme ▾]     │
│                │  [Identify on desktop]  [Edit widget…]  [Duplicate]  [Remove]        │
└────────────────┴─────────────────────────────────────────────────────────────────────┘
```

| Page | Contents |
|---|---|
| **Desktop** | A scaled live preview of every monitor, made of **real widget snapshots** streamed from the host over IPC. Drag to move and resize. Changes apply live. "Identify" flashes the real widget. |
| **Widgets** | A gallery of available widget types grouped by skin, with a thumbnail and description. "Add" always places a new instance. Existing instances are listed under each type by name, with Duplicate, Rename and Remove. Selecting an instance opens its own settings (for a Log Scroller: its sources, filters and display). |
| **Skins** | The skins, with the current one marked: New Skin, Duplicate, Rename, Delete and Make Current, which asks whether the skin's layout is used or the present one kept ([specs/skins-hold-the-look.md](specs/skins-hold-the-look.md), CR-0003). The skin that comes with the app is never renamed or deleted. Still to come with packs (FEAT-0047, FEAT-0048): a skin's permissions and version, and "Open skin folder". |
| **Appearance** | Global accent (colour wheel, hex, Windows-accent toggle, presets), theme tokens, default background mode, animation toggle, glow strength. **Fonts:** one picker per role (Settings, Widget text, Widget display, Widget mono, Dock labels) listing bundled and installed fonts with a live preview, the emoji style, and "Use my fonts in every skin" (§13.2). |
| **Data & Privacy** | Network on/off, public IP, location source, feed list, weather units, prayer source and calculation method, default Event Log channels and approved log files (per-instance sources are set on the instance). |
| **Import / Export** | Export (skin, skin + layout, or all settings) and import with the permission review dialog. |
| **Startup & Recovery** | Start with Windows, start delay, restore last session, auto-restart on crash, crash history with "Open report", "Leave safe mode", "Restore last good session". |
| **Logs** | Live log viewer: filter by category, level, widget and text; pause/tail; "Open folder"; "Export logs" as a zip for bug reports (redacted). Per-category level dropdowns. |
| **Updates** | This copy's version and where it updates from, when it was last checked, what was found; Check Now, Install and Restart, Release Notes (the release's page, in the browser), Cancel; how often to check and the channel ([specs/updater.md](specs/updater.md)). |
| **About** | Versions, licences (third-party notices), log folder, perf stats (RAM/CPU of the host, per-provider timings). |

Built so far (FEAT-0031): the Desktop page draws every monitor's work area to scale with its number and scale, each shown widget from its snapshot; drag moves the real widget, its edges and corners resize it, and the drop is saved as monitor + percentage. The selected widget's row has its size, Lock, Click-Through (while locked), Z-Order, its own accent, Identify (three flashes of the accent frame), Edit Widget…, Duplicate and Remove (asks, No by default). Background and Opacity join the row with FEAT-0032. A move in the preview snaps as one on the desktop does, Alt for freeform. The row became one framed panel in two labelled columns (owner, 2026-12-21). The Logs page (FEAT-0037) follows the files under `logs/` itself — the newest 500 lines, then each new one, through a rollover — with filters by category, lowest level, widget and text, Pause, a level per category that Zenith applies at once and saves, and Export Logs, a redacted zip in `exports/` (ADR-032). The Startup & Recovery page (FEAT-0036) has Start with Windows through the tray item's own code path, with Windows' "disabled" state and the reason a write was refused; the start delay, Restore Last Session and Show Cached Values at Start; Auto-Restart, the restarts before giving up and the hang timeout; and the crash reports newest first, each to open, with their folder. The Widgets page (FEAT-0035) has a gallery of the types to add, each drawn by the host with made-up values, the instances under their types with Rename, Duplicate, Remove and Show, and the same pane for the selected one, with the type's own switches (Volume's beep). It then moved to a pane on the right of the drawing, a label and a control a row under the sections Behaviour, Colours and Fonts, scrolling when the window is short, so a widget's later settings have room (owner, 2026-12-23).

Built so far (FEAT-0033): the Appearance page — the accent, Fixed with the shared colour picker (a hue ring around a saturation and brightness square, a hex field, six Zenith Nova presets) or Follow Windows; the secondary colour, Auto by a harmony or Custom (§4.4); the default background and opacity; and Dark, Light or System, kept in step with the tray. Each change reaches every widget without its own at once and is saved to `config.toml` through the `config-save` thread, newest only. The font pickers are FEAT-0034. The Settings window shows Zenith Desklet's icon.

**M2's spec** is [specs/settings-app.md](specs/settings-app.md): the pipe and its messages, the pages M2 builds (Desktop, Widgets, Appearance with the font pickers, Startup & Recovery, Logs), the widget background modes, and what the other pages show until their milestone.

---

## 10. Updater

1. **Check.** The app fetches a release manifest (JSON), the `latest.json` asset of the latest release on the forge this exe was built for — Forgejo or the GitHub mirror (ADR-017). The release build bakes that forge into the exe (`ZENITH_RELEASE_REPO`, read with `option_env!`, with the marker `[zenith-update-source=<url>]` that the release verification looks for), so each copy updates from where it came from. The manifest lists the version, channel, notes URL, minimum version that can update in place, and each asset's URL, size and SHA-256; its **minisign signature** is the separate asset `latest.json.minisig`. The full asset contract and the pipeline that produces it are in [specs/ci-cd-and-releases.md](specs/ci-cd-and-releases.md).
2. **Download** to `ZenithDeskletData\update\`. Then verify the SHA-256 **and** the signature against the public key compiled into the binary. If either check fails, the update is rejected.
3. **Apply.** The **supervisor** performs the update, so the restart logic in §11 never fights it. A running exe can't be overwritten, but it *can* be renamed:
   1. The host asks the supervisor to apply the update, then saves the session and exits cleanly.
   2. The supervisor renames `ZenithDesklet.exe` to `ZenithDesklet.exe.old` and moves the new exe into place.
   3. It starts the new exe (a new supervisor) with `--post-update` and exits.
   4. The new supervisor deletes `.old` once the new host has sent heartbeats for 30 s.
4. **Rollback.** If the new host crash-loops (§11.3) or never sends a heartbeat, the new supervisor puts `ZenithDesklet.exe.old` back, starts it and records the failed version so it isn't offered again.
5. **Migrations.** `config.format` and `layout.format` numbers trigger forward migrations. A backup is taken first (`config.toml.bak-<version>`).
**As built (FEAT-0108, ADR-062):** [specs/updater.md](specs/updater.md). The newest release is asked of the forge's own API; nothing is installed without the user's click; while `ZenithDesklet.exe.old` exists the new version is on trial (30 s with a heartbeat), and a hang or a crash loop in that time takes it back without safe mode. Real releases stay off until FEAT-0014.

6. **Built-in skins update** with the exe: since CR-0003 Zenith Nova is read-only and the user's changes are in a skin of their own ([specs/skins-hold-the-look.md](specs/skins-hold-the-look.md) §4.3), so an update replaces the built-in skin and touches no skin of the user's. A copy keeps using the built-in widget types, so it draws them as the new version has them.

---

## 11. Startup, session restore and supervisor

### 11.1 Start with Windows

- **Option:** *Start with Windows* (off by default), in the tray menu and in Settings → Startup & Recovery.
- **Mechanism:** a value in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` pointing at the exe, with `--autostart`. It's per-user, needs no admin rights and is written only when the user turns the option on. Turning it off deletes the value, so the app still leaves nothing behind.
- **Portable exe moved?** On every start, the app compares the Run value with its own path. If the option is on and the path differs, it updates the value. If the old path no longer exists, Windows just skips it, so nothing breaks.
- **Disabled in Task Manager?** Windows records that under `...\Explorer\StartupApproved\Run`. The settings page reads it and shows "Disabled by Windows Startup settings" instead of silently re-enabling it.
- **Start delay** (default 5 s) after logon so Zenith doesn't compete with Explorer and other startup apps. With `--autostart` the app starts straight to the tray, with no window and no splash.
- **Alternative evaluated in M1:** a Task Scheduler logon task allows a built-in delay and "run only on AC power", but it is harder to clean up and Task Manager's startup apps doesn't list it. The Run key stays (ADR-029).

**As built (FEAT-0027).** `zenith-platform-win::autostart`; the switch is the tray's *Start with Windows* item until Settings arrives (M2).

- The value is named `ZenithDesklet` and holds `"<exe>" --autostart`, plus `--data-dir "<folder>"` when the data folder was given on the command line, so the copy Windows starts reads the same settings.
- Each start compares the value with that command: with the option on, a missing or different value is written; with it off, a value that starts this exe is deleted and one that starts another copy is left to that copy.
- A `config.toml` that could not be read as it is (defaults or the last-good copy in use) never changes the value: a broken hand edit can't turn the option off.
- A click on the tray item writes or deletes the value first and then saves `[startup] start_with_windows`; if the registry refuses, nothing is saved and a notification says why.
- `StartupApproved\Run` is read, never written: a first byte with the low bit set means turned off in Task Manager. The tray item then reads *Start with Windows (Disabled by Windows)*, and a notification says so at start and when the option is turned on.
- `--autostart` waits `start_delay` before any window is made; then the widgets and the tray appear as on any other start (there is no splash or settings window to skip). A copy started by hand during the wait exits without handing over.

### 11.2 Restore the last session

The session is everything needed to rebuild the desktop exactly as it was:

| Saved | Where |
|---|---|
| Enabled skins and which of their widgets are active | `layout.toml` |
| Each widget's position (monitor + %), size, lock, click-through, z-order, opacity, background, accent and per-widget overrides | `layout.toml` |
| Each widget instance's own settings (log sources, feed URLs, city, prayer method, network interface, ...) | `layout.toml` (per-instance `[instance.settings]` table, see §4.5) |
| Provider/plugin settings shared by several widgets | `config.toml` (`[providers.<key>]`) |
| Last known values: graph histories, weather, feed items, public IP | `session/values.bin` (optional) |

**When it's saved:**
- Every change is written within 1 s (debounced, atomic write), so even a hard crash loses at most a second of changes.
- A clean exit writes `clean_exit = true` to `session/state.toml`.
- After the host has run for 5 minutes without a crash, `config.toml` and `layout.toml` are copied to `session/last-good/`.

**On start:**
1. Load `config.toml` and `layout.toml`. If either fails to parse, use `session/last-good/` and log an error.
2. Create every widget window at its saved position (moved onto a visible monitor if needed) and draw it straight away with the **cached values**, dimmed slightly until fresh data arrives. The desktop looks "back" almost instantly.
3. Start the providers. Fresh values replace the cached ones.

`restore_session = false` starts with the default layout instead. The previous session stays on disk.

**As built (FEAT-0026):**

- One thread, `config-save`, does all of it, so the UI thread never waits for the disk. A layout change is written once changes have stopped for 0.4 s and never later than 0.9 s after the first; only the newest layout is written. Each write is a file beside the target, then a rename.
- `session/values.bin` ([ADR-028](DECISIONS.md)) is written every 30 s and at a clean exit, so a host that is killed loses at most 30 s of a graph. It holds numbers, percentages, text and series; not times (an old time is wrong, not stale), pictures or "unavailable".
- At start the saved values go on the bus before any widget subscribes. A widget showing any of them is drawn at 60 % opacity until every value it shows has been published fresh; the fresh value redraws it even when it is the same number.
- A graph carries on from the saved history only if the file was written in the last 2 minutes (a crash and restart). Older values are still shown dimmed, but the history starts again: a minute of last night is not the last minute.
- A `values.bin` that is damaged, cut short, larger than 1 MB or not ours is ignored with a warning under `config`; the widgets start empty.
- Five minutes after start, `config.toml` and `layout.toml` are copied to `session/last-good/`, each only if it was read as it is at start and still reads then.
- A `config.toml` or `layout.toml` that isn't TOML: the copy in `session/last-good/` is used if there is one, else the defaults. Either way the user is told in a tray notification, and a broken `layout.toml` is **not written** until it parses again (§4.5).
- `restore_session = false`: the default widgets; `layout.toml` and `values.bin` are neither read nor written.
- `session/state.toml` holds `clean_exit` (false while the host runs, true after tray Exit or a logoff) and when the restart notice was last shown (FEAT-0028).
- Not yet: `[providers.<key>]`.

### 11.3 Supervisor

```
          ┌──────────────┐  spawn --host   ┌──────────────┐
 launch ─►│  Supervisor  │ ──────────────► │     Host     │
          │ (no UI)      │ ◄── heartbeat ── │              │
          └──────┬───────┘  every 5 s      └──────┬───────┘
                 │  exit code / no heartbeat      │
                 ▼                                │ clean exit (user chose Exit) → supervisor exits too
        ┌──────────────────┐                      │
        │ crash or hang?   │── yes ──► write crash report ─► wait backoff ─► respawn host
        └──────────────────┘
                 │ 3 crashes within 2 min
                 ▼
            SAFE MODE (see below)
```

**What it does:**
- **Single instance.** A named mutex `Local\ZenithDesklet` stops a second copy. Launching the exe again just tells the running host to open Settings. The supervisor holds the mutex, claimed before logging starts; until there is a Settings app (M2) a second launch shows the widgets instead.
- **Watches the host** through its process handle (`WaitForSingleObject`) and a heartbeat over a named pipe every 5 s.
- **Crash:** the host exits with a non-zero code, or without the clean-exit message. The supervisor waits (1 s, 2 s, 5 s, 10 s, 30 s backoff) and starts it again with the same session.
- **Hang:** no heartbeat for `hang_timeout` (30 s). The UI thread sends the heartbeat, so a frozen message loop counts as a hang. The supervisor terminates the host, writes a report and restarts it.
- **The user is told**, without being nagged: a tray balloon "Zenith restarted after a problem — View report". At most one per 10 minutes.
- **Clean exit:** *Exit* from the tray tells the supervisor first, so it doesn't restart anything. Windows logoff and shutdown (`WM_QUERYENDSESSION`) also count as clean exits.

**Safe mode** stops a crash loop. If the host crashes `max_restarts` times within `crash_window` (default 3 in 2 min):
1. The supervisor restarts the host with `--safe-mode`: built-in skin only, user skins and scripts disabled, animations off.
2. The likely culprit is the widget the host was working on in more than half of those crashes.
3. A window says "Zenith is in safe mode" and which widget kept crashing, with buttons **Disable It**, **Restore Last Good** and **Try Again**; a tray notice says it too.
4. Safe mode ends when the user picks one of those, or after a clean restart.

**Safe mode as built (FEAT-0054, ADR-052).**

- **The suspect.** The host's UI thread notes the widget it is making, drawing or handling a message for in 256 bytes of memory it shares with the supervisor (`Local\ZenithDesklet.Doing.<pid>`, named in `ZENITH_DOING`). The supervisor reads the note once the host is gone, so a hard crash and a hang name a widget as a panic does. A crash on another thread, or outside any widget, names none. Each report and `supervisor.log` say what the host was working on.
- **What is shown.** The layout of the current skin, only its built-in widgets and without the suspect; no widgets at all when none is suspected. Zenith Nova's look, no animations, no backdrop picture, no hot reload. Other skins and their scripts are not read.
- **Nothing of the user's is written** until a button is chosen: not the layout, the look, the last values or the last good copies. Settings can't be opened: choosing it in the tray menu brings the question back. The tray's own switches (theme, Start with Windows) still save.
- **Disable It** hides the suspect in the current skin's layout; it can be shown again on the Widgets page. One that was hidden already and crashed all the same is taken off the layout. An imported skin is not written: the user's own copy is made and becomes current, as at any change. With no suspect the button is **Disable Your Skin**: Zenith Nova becomes current and the skin is kept.
- **Restore Last Good** puts back `session/last-good/config.toml`, and `layout.toml` if it is of the skin those settings name (`layout-of.txt`), after copying what they replace to `session/before-restore/`. A skin's look is not kept as last good, so it stays. The button is there only when a file would change.
- **Try Again** changes nothing. Closing the window stays in safe mode.
- A button makes the host exit with `R` on the heartbeat pipe; the supervisor then starts it as usual and counts from none.
- Safe mode that crashes `max_restarts` times within `crash_window` stops the supervisor, with a report and one message box.

**Crash reports** (`crash/<date>-<time>.txt`):
- App version, Windows version, uptime.
- The panic message and backtrace (from the panic hook in the host) or "hang" / exit code (from the supervisor).
- The active skin, widget and provider at the time of the crash (from `tracing` spans).
- The last 200 lines of the error and activity logs.
- Optionally a minidump (`write_minidump = true`), written by the supervisor through `MiniDumpWriteDump` for hard crashes and hangs.
- Kept: the newest 20 reports. Nothing is sent anywhere.

The supervisor is deliberately tiny: no rendering, no network, no scripts, no TOML beyond `[recovery]`. It is the part of the app least likely to crash.

**As built (FEAT-0028, ADR-030).** The decisions are in `zenith-supervisor`, which has no Windows code; the process and the pipe are in `zenith-platform-win` (`process`, `heartbeat`), wired in `apps/zenith/src/supervise.rs`.

- The supervisor starts `--host` (plus `--data-dir` when it was given) with `CREATE_NO_WINDOW`. It hands over the pipe `\\.\pipe\ZenithDesklet.Supervisor.<pid>` in `ZENITH_SUPERVISOR_PIPE`, and on a restart `ZENITH_RESTARTED=<n>`. A host with the pipe variable doesn't claim the mutex. A `--host` started by hand claims it, or hands over to the copy running.
- The pipe is inbound only, one instance, and local only. The host's UI thread writes `H` every 5 s from a timer on its control window. It writes `X` before tray Exit, on `WM_CLOSE` (to the control window or any widget, as `taskkill` without `/F` sends it), and at `WM_ENDSESSION` for a logoff or shutdown, which also writes `clean_exit` at once.
- The supervisor waits on the host's process handle until the next heartbeat is due, never polling. An exit after `X` is clean. Any other exit, code 0 included, is a crash. A hang is terminated. Crashes and hangs count alike toward `max_restarts` within `crash_window`.
- A crash loop writes a report naming the loop and the suspect, and starts safe mode (above).
- Reports: the supervisor writes one for a hang or a hard crash, with the host's uptime, its exit code and the last 200 lines of `error.log` and `activity.log`, redacted. A panic (exit code 101) has the host's own report. The newest 20 are kept.
- The restarted host's notice says "Zenith restarted after a problem. The report is in the crash folder.", at most once per 10 minutes (`session/state.toml`). It has no "View report" button yet.
- `--autostart` waits `start_delay` in the supervisor, before the first start only. `auto_restart = false` lets the supervisor end with the host.
- The supervisor logs under `supervisor`; the host never does.
- Not yet: minidumps (`write_minidump`).

---

## 12. Logging and diagnostics

### 12.1 Log categories

Every log line belongs to one category, written to its own rolling file in `logs/`. Each category has its own level, so you can turn on a noisy one (like animation) without drowning the rest.

| Category | File | What it records | Default level |
|---|---|---|---|
| **activity** | `activity.log` | What the user and app did: app start/stop, session restored, widget added/moved/resized/locked/removed, skin enabled/imported/exported, settings changed (setting name, old → new), autostart toggled, update installed | info |
| **error** | `error.log` | Every warning and error from all categories, in one place | warn |
| **fetch** | `fetch.log` | Data fetches: provider, URL host (query redacted), status, bytes, duration, cache hit/miss, retries, timeouts, parse errors | info |
| **provider** | `provider.log` | Local data sampling: provider start/stop, interval changes, slow samples, faulted/recovered | info |
| **animation** | `animation.log` | Animation start/end, frame clock start/stop, dropped frames, frame time per widget | off |
| **render** | `render.log` | Redraws per widget, dirty-region size, static layer rebuilds, DPI/backdrop changes, present-path fallbacks | warn |
| **skin** | `skin.log` | Skin and widget TOML loading, validation warnings, Rhai script output (`print`), script errors and limit hits | info |
| **config** | `config.log` | Config/layout loads, migrations, hot reloads, fallbacks to last-good | info |
| **supervisor** | `supervisor.log` | Host spawned/exited, exit codes, heartbeat misses, restarts, safe mode, update apply/rollback | info |
| **update** | `update.log` | Update checks, downloads, checksum/signature results | info |
| **ipc** | `ipc.log` | Settings ↔ host messages | warn |
| **perf** | `perf.log` | Every 5 min: host RAM, CPU %, handle count, top 5 providers and widgets by time | info |

**As built (FEAT-0029).**

- Categories built: activity, error, render, config, supervisor, perf, provider and animation (FEAT-0029), skin (M3) and fetch (FEAT-0101: one line a request, with the host alone, [specs/network.md](specs/network.md) §7). update (FEAT-0108: each check, download and refusal). ipc arrives with what it logs.
- `[logging]` levels apply as soon as `config.toml` is read, in the host and the supervisor; logging starts with the defaults above until then. A category's own entry in `[logging.categories]` wins, then `level` if it is written, then the default. `level` never turns the animation log on; it needs `animation = "info"` or `"debug"`. A name of a category not built yet is ignored, with a `config` line. A change to the file needs a restart until Settings (M2) changes levels at runtime through the same call.
- The animation log, per widget instance: the frame clock's start (info); each frame and its draw time (debug); its stop with the frame count, time, frames slower than a frame, the longest and average draw (info). It runs only while something animates, and writes nothing while off: no file appears.

### 12.2 Format

Plain text, one line per event, easy to read in Notepad and easy to parse:

```
2026-12-13T21:04:05.123+08:00 INFO  fetch  [widget=weather#1 provider=weather] GET api.open-meteo.com 200 3.2KB 184ms cache=miss
2026-12-13T21:04:05.130+08:00 WARN  fetch  [widget=feed#1 provider=feed] GET news.example.com timeout after 10s (retry 1/3 in 30s)
2026-12-13T21:04:06.002+08:00 INFO  activity  widget moved: cpu-ring → monitor 1 (12.5%, 8.0%)
2026-12-13T21:04:07.441+08:00 DEBUG animation [widget=cpu-ring#1] value tween 400ms, 24 frames, 0 dropped, avg 0.6ms
```

- Each line carries the `widget` and `provider` it came from, through `tracing` spans. That makes it possible to filter "everything about the weather widget" across categories.
- A JSON-lines format can be turned on (`format = "json"`) for tools.

### 12.3 Rotation, retention and cost

- Each file rolls at `max_file` (default 2 MB) and keeps `keep_files` (default 5) old files. Files older than `keep_days` (default 14) are deleted at startup.
- Worst case on disk with every category on: about 12 × 5 × 2 MB = 120 MB. With defaults (animation off), real use is far below that.
- Writing is done by a **background log thread** through a bounded channel. If logging can't keep up, lines are dropped and a "N lines dropped" note is written, instead of slowing down widgets.
- Hot paths (render, animation) check the level before formatting anything, so a disabled category costs almost nothing.

### 12.4 Privacy

With `redact = true` (default), log lines mask public IP addresses, coordinates (rounded to 1 decimal), URL query strings and anything a provider marks as sensitive. Nothing is ever uploaded. "Export logs" builds a zip of the redacted files for the user to attach to a bug report.

**As built (FEAT-0037).** Export Logs redacts every line on its way into the zip, whatever `redact` is set to (`zenith_log::redact_line`, then the data folder, the exe's folder and the user's profile folder). Since BUG-0002 the log files are masked too while `redact` is on: the log thread passes each line through `redact_line` on its way into its file, so no caller pays for it. The lines a crash report carries are kept as logged and masked when the report is written, and a Log Scroller that shows Zenith's own log masks what it shows. `redact = false` leaves all three as they were logged; a change to it in `config.toml` counts from the next line.

### 12.5 Viewing logs

- **Settings → Logs:** a live view that tails all categories, with filters for category, level, widget and text, a pause button, and level dropdowns per category that apply immediately.
- **Tray → Open logs folder.**
- **Widget context menu → Show logs** opens the viewer filtered to that widget.
- A **"Diagnostics" widget** (optional, built in) shows the host's own RAM, CPU, error count in the last hour and the time of the last restart.

---

## 13. Visual design — built-in skin "Zenith Nova"

An **original** neon/HUD aesthetic in the spirit of sci-fi Rainmeter suites. It copies no assets, names or layouts from any existing skin.

### 13.1 Palette (dark)

| Token | Value | Use |
|---|---|---|
| `bg` | `#0A0E1A` @ 55 % | Panel tint over acrylic |
| `panel_line` | `#1E2A44` | Frame lines, grid |
| `accent` | `#00E5FF` (cyan) | Primary meters and text highlights |
| `accent_alt` | `#B44CFF` (violet) | Secondary series |
| `accent_3` | `#FF3EA5` (magenta) | Tertiary and alerts in charts |
| `text` | `#E6F1FF` | Primary text |
| `text_dim` | `#7A8BA8` | Labels and units |
| `warn` | `#FFB020` | Thresholds |
| `crit` | `#FF4D4D` | Thresholds |
| `ok` | `#2EF2A0` | Healthy status |
| `info` | `#4FA3F7` (blue; `#1A66C2` on light) | The word of an information line in a log |
| `code_keyword` | `#C792EA` (`#8E24AA` on light) | Code Scroller: keywords |
| `code_type` | `#4EC9B0` (`#00796B` on light) | Types |
| `code_function` | `#82AAFF` (`#1E5BC6` on light) | Functions |
| `code_string` | `#A5D66F` (`#3E7B1F` on light) | Strings |
| `code_number` | `#F78C6C` (`#B5490B` on light) | Numbers |
| `code_comment` | `#6F7F9C` (`#68758B` on light) | Comments and line numbers |
| `console_green` | `#4DF58A` (`#1B7A3D` on light) | Console Runner: Green Screen |
| `console_amber` | `#FFA534` (`#9A5A00` on light) | Console Runner: Amber Screen |

Preset accent swaps: **Cyan** (default) · **Plasma Violet** · **Solar Amber** · **Matrix Green** · **Crimson** · **Ice White** · **Follow Windows**.

### 13.2 Fonts

Zenith ships a set of **bundled fonts** inside the exe, the same set as the
owner's sibling project HyperStack, and also lets the user pick **any font
installed in Windows**, separately for each place text appears.

**Bundled fonts** (`assets/fonts/`, each with its licence file;
[assets/fonts/README.md](../assets/fonts/README.md) has the files, licences
and SHA-256 sums):

| Font id | Font | Licence | Default role |
|---|---|---|---|
| `bundled:jetbrains-mono-nf` | JetBrainsMono Nerd Font Mono | SIL OFL 1.1 + Nerd Fonts patches (MIT) | Mono: console, Log Scroller, IP table, tables |
| `bundled:fira-code-nf` | Fira Code Nerd Font Mono | SIL OFL 1.1 + Nerd Fonts patches (MIT) | Optional |
| `bundled:bitstrom-wera-nf` | BitstromWera Nerd Font Mono | Bitstream Vera licence + Nerd Fonts patches (MIT) | Optional |
| `emoji:noto-color` | Noto Color Emoji | SIL OFL 1.1 | Colour emoji (default style) |
| `emoji:twemoji` | Twemoji (Mozilla COLR build) | Graphics CC-BY 4.0, font build Apache-2.0 | Colour emoji (other style) |
| `bundled:orbitron` | Orbitron (variable, weight 400–900, Latin) | SIL OFL 1.1, Reserved Font Name | Widget display in the built-in skin Zenith Nova; selectable anywhere |

The Nerd Font variants also carry thousands of icon glyphs (weather, battery,
network, devices, brands). Built-in widgets use them for small icons, so most
icons need no image files. Every icon glyph used is checked on screen, not
assumed (`.claude/rules/ui.md`).

The emoji fonts are never offered as text fonts: they draw the emoji inside
any text (feed titles, log lines, sticky notes). Settings → Appearance →
Emoji picks Noto, Twemoji or plain (single-colour).

**Font ids** stored in config, layouts and skins:

| Id | Means |
|---|---|
| `default` | The role's default (below) |
| `bundled:<id>` | One of the bundled fonts |
| `skin:<file>` | A font shipped in the skin's own `assets/fonts/` (OFL or similar, with its licence file) |
| `system:<Family Name>` | A font installed in Windows, by its typographic family name (the one a font picker shows), for example `system:Segoe UI Variable` |

`[fonts]` in `config.toml` (§8.3) takes `default`, `bundled:` and `system:`
ids; a `skin:` id belongs to a skin and is refused there with a warning.

**Font roles**, each set on its own in Settings → Appearance → Fonts:

| Role | Used for | Default |
|---|---|---|
| **Settings** | The settings app's interface | `system:Segoe UI Variable` (falls back to `system:Segoe UI`) |
| **Widget text** | Labels and body text in widgets | `system:Segoe UI Variable` (falls back to `system:Segoe UI`) |
| **Widget display** | Large numerals and titles (clock, meters) | the skin's display font; Zenith Nova's is `bundled:orbitron` |
| **Widget mono** | Console, Log Scroller, tables, IP addresses | `bundled:jetbrains-mono-nf` |
| **Dock labels** | The dock's hover labels | same as Widget text |
| **Emoji** | Emoji inside any text | `emoji:noto-color` |

**Where a font choice can be made, most specific wins:**

1. An element's `font` in the skin TOML (for example `font = { family = "theme.font_display", size = 32 }`).
2. A widget instance's own font override (Settings → the widget's panel → Fonts), per role: `font_text`, `font_display`, `font_mono` in `layout.toml`. Never a `skin:` font.
3. The skin's theme (`theme.font_text`, `theme.font_display`, `theme.font_mono`).
4. The user's global fonts per role.

The global setting **"Use my fonts in every skin"** flips 3 and 4, so a user's
choice wins over a skin's design when they want it to.

**Installed fonts**

- Listed through DirectWrite's system font collection (`zenith-platform-win`),
  which includes fonts installed for the current user only, by typographic
  family: `Segoe UI Variable` is one family, not the `Display`, `Text` and
  `Small` the older naming splits it into (before Windows 10 1803 only the
  older naming exists, and is used). The scan runs once on a worker thread
  (`font-list`) when Settings opens a font picker; until it finishes, the
  bundled fonts are offered.
- A chosen system font's files are found by family name through DirectWrite
  and loaded into the `cosmic-text` font database only when something uses
  the font: the lookup is one family, not a scan (about 1 ms measured), and
  it happens when a widget is built, before its window exists. Nothing scans
  or loads every installed font at start-up.
- The font picker is a searchable list with each family previewed in its own
  face, bundled fonts first, then installed fonts, with weight and size next
  to it.

**Fallback (portable copies move between PCs):**

- If a `system:` font isn't installed on this PC, the role's default is used.
  The widget still renders; a notification from the tray icon says "*X*
  isn't installed on this PC. Using *Y* instead." once per missing font per
  start (owner, 2026-12-17), Settings shows the same beside the font (M2),
  and the `render` log records it once. The choice is kept, so the font
  comes back when it is installed. A role's own default that is missing
  (`Segoe UI Variable` on Windows 10) moves to the next one silently: nobody
  chose it.
- Missing glyphs fall back in this order: the chosen font → the bundled
  default, JetBrainsMono Nerd Font Mono (its icon glyphs, and the Latin,
  Greek and Cyrillic a display font may lack) → Segoe UI Variable, then
  Segoe UI (which has the Arabic and Hebrew the Variable font lacks) → the
  emoji font for emoji
  (Segoe UI Symbol with the `plain` style). These fonts are loaded when the
  first glyph is missing, not before.
- **Tabular digits.** Text that shows a changing number is laid out with
  every digit centred in a cell as wide as the font's widest digit, by the
  renderer, whatever the font: Orbitron's digits are not of one width (its
  1 is about half its 0) and it has no `tnum` feature, and an installed font
  may be the same.
- Arabic prayer names and the Hijri date shape right-to-left through
  `cosmic-text` with whatever font covers Arabic; Segoe UI does.

**Sharing:**

- A `.zdpack` stores font **ids**, never system font files: an installed font
  usually isn't licensed for redistribution. Export warns when a skin or
  layout refers to `system:` fonts that the other PC may not have.
- A skin may bundle its own fonts under `assets/fonts/` only with their
  licence files. Import checks each font by magic bytes (TrueType, OpenType,
  collections), a size limit (20 MB per file) and a parse on a worker thread
  before accepting it (§6.5).

**Memory:** bundled fonts are embedded in the exe, so their bytes are part of
the mapped image, not the host's private working set, and each font is parsed
only when first used. The emoji fonts are parsed only when an emoji is drawn.

**The built-in skin's display font:** Zenith Nova's display face for numerals
and headings is *Orbitron* (`bundled:orbitron`, OFL, confirmed by the owner
2026-12-13), embedded like the other bundled fonts and set as the skin's
`theme.font_display`. The user's font choices still override it (the
precedence above). It is Latin only, so anything else falls back through the
chain above, and it is a variable font whose weights `cosmic-text` selects
from the one file (checked 2026-12-17, ADR-015;
[assets/fonts/README.md](../assets/fonts/README.md#orbitron)). There is
no separate Arabic face: the app is English only, and Segoe UI covers any
Arabic a skin chooses to show.

### 13.3 Motifs

- 1–2 px strokes with a soft glow. A glow is blurred once and cached, so it isn't recomputed every frame: a label's is part of the static layer, and a meter's is the cached blur of its whole shape, of which each draw shows the share along the lit part ([specs/elements.md](specs/elements.md) §4.10).
- **Segmented arcs** (gaps every 7.5°) and corner-bracket frames `⌜ ⌝ ⌞ ⌟`.
- Thin scanline sweep on update. It's subtle and runs at most once per value change, and only in widgets whose value changes now and then (battery, volume, disk space, the calendar's day): one that changes every second would keep the frame clock running most of the time (§14), so System Monitor, Network and the clock have none (FEAT-0051).
- Tabular numerals, so digits don't jitter.
- A boot animation when a widget first appears: the corner brackets draw in, numbers count up and meters fill (450 ms; off with the animation switches). Built in the renderer for every skin ([specs/elements.md](specs/elements.md) §4.19).
- A panel may have another shape: hexagons, cut corners, a notched top edge and more ([specs/panel-shapes.md](specs/panel-shapes.md)). Its brackets bend along the outline.
- With no panel (the Transparent background) everything gets a soft dark halo, so the look stays readable over a light wallpaper ([specs/elements.md](specs/elements.md) §4.20).

### 13.4 Rendering optimisations that the look relies on

- Each widget has a **static layer** (frame, labels, tick marks, glow) rendered once and cached. It is rebuilt only on resize, theme or DPI change — and when a layout moves one of its parts, which a value growing wider can do.
- Each **dynamic layer** redraws only the dirty elements' bounding boxes. The cached static layer is composited underneath.
- Animations run on a shared **frame clock** that starts only while at least one animation is active, capped at 60 fps (30 fps in battery saver).

Built in FEAT-0021 for the elements; how a change is told, what is painted again and when the clock runs are in [specs/elements.md](specs/elements.md) §4.11. Until widgets share one control window (FEAT-0022) the clock belongs to the one widget, and its frames come from the window's timer, which Windows fires on its 15.6 ms tick: about 64 a second in practice, which the owner accepted as the cap (2026-12-18). Battery saver's 30 arrives with the battery provider. A widget in which only a wireframe turns (FEAT-0056) is drawn 30 times a second, and is the one thing that keeps the clock running for as long as it is shown.

---

## 14. Performance budget

| Item | Budget |
|---|---|
| Host idle RAM (6 widgets) | < 40 MB private working set |
| Host idle CPU | < 0.5 % (4-core); the clock ticks once per second, CPU once per second |
| Per-widget redraw (180×180) | < 1 ms CPU |
| Code Scroller while scrolling (one 400×300 instance, 30 fps) | < 1.5 % CPU (4-core); 0 % when paused, hidden or at the end of One Round (§7.5) |
| Wireframe while turning (one 200×200 instance, 30 fps) | < 1.5 % CPU (4-core), as the Code Scroller; 0 % when hidden or standing still ([specs/elements.md](specs/elements.md) §4.22) |
| Log Scroller (one 420×220 instance) | < 0.5 % CPU (4-core) however fast lines come; ~0 % when none do ([specs/log-scroller.md](specs/log-scroller.md) §6) |
| Settings process RAM (while open) | < 120 MB; 0 when closed |
| Startup to widgets visible | < 300 ms (cached layouts and cached values) |
| Supervisor RAM | < 3 MB, ~0 % CPU |
| Restart after a crash | widgets back on screen in < 2 s (first attempt) |
| Binary size | < 15 MB of code (release, LTO, `opt-level = "s"` evaluated, `strip = true`), plus about 20 MB of embedded bundled fonts (§13.2) |

The idle figures are for widgets that are not visibly animating. A widget whose purpose is an animation, such as a scrolling Code Scroller, has its own row above and is measured on its own, never inside the idle layout.

**Measuring it.** `scripts/perf-smoke.ps1` starts the release host with a fixed layout, lets it settle for 10 s and measures for 60 s (with no Code Scroller in the layout; a second run measures one scrolling instance against its row): private working set (the figure Task Manager shows), the processor cycles the process used, expressed as time on a 4-core basis whatever the machine has, and startup to the first widget present from the host's `perf` log. Over a budget is a warning; CI fails if a budget is exceeded by more than 20 %. Windows' own CPU time grows in steps of 15.6 ms and misses or doubles work done a millisecond at a time, so it is not used (BUG-0012). Both forges' runners can present a widget window, Forgejo's in session 0 too (FEAT-0015), so CI runs the host windowed; only a local run shows what a user actually sees. The About page shows timings for each provider.

---

## 15. Cargo workspace layout (proposed)

```
zenith-desklet/
├── Cargo.toml                 # [workspace]
├── crates/
│   ├── zenith-core/           # Value, Provider trait, Bus, Scheduler, config model (no Windows deps)
│   ├── zenith-render/         # tiny-skia + cosmic-text: elements, layers, animation, theme tokens
│   ├── zenith-skin/           # TOML schema, validation, Rhai sandbox, .zdpack import/export
│   ├── zenith-providers/      # built-in providers (cpu, net, weather, prayer, ...)
│   ├── zenith-platform-win/   # HWND, present paths, backdrops, z-order, tray, IPC, autostart (Run key)
│   ├── zenith-supervisor/     # watchdog, heartbeat, backoff, safe mode, crash reports, updater apply
│   ├── zenith-log/            # tracing setup: category files, rotation, redaction, log-viewer feed
│   └── zenith-settings/       # egui settings app (library)
├── apps/
│   └── zenith/                # single binary: supervisor by default, `--host` → widgets, `--settings` → settings UI
├── skins/zenith-nova/         # built-in skin source (embedded with include_str! by zenith-skin)
├── assets/                    # map data, fonts, icons
├── docs/                      # PROPOSAL, DESIGN, ROADMAP
└── tools/                     # map pre-render, pack signer (perf-smoke is scripts/perf-smoke.ps1)
```

`zenith-core`, `zenith-render` and `zenith-skin` stay platform-agnostic. That keeps them unit-testable everywhere, and a future macOS or Linux port possible.

---

## 16. Testing strategy

- **Unit tests:**
  - Value diffing and epsilon checks
  - Scheduler ordering
  - Prayer-time calculations against published reference tables for several cities and methods
  - TOML schema validation
  - Zip-slip rejection
- **Golden image tests:** render each built-in widget with fixed values to PNG and compare against stored goldens, within a tolerance.
- **Platform integration tests (Windows CI runner):**
  - Create, move and destroy windows
  - DPI change simulation
  - Tray lifecycle
  - Autostart: Run key written, path fixed after the exe moves, removed when turned off
  - Session restore: kill the host at random points, restart, compare layout with what was saved
- **Supervisor tests:** a test host that panics, hangs or exits on command, to check restart, backoff, hang detection, safe mode after a crash loop, clean exit, and update rollback.
- **Logging tests:** category routing, level changes at runtime, rotation, and redaction of IPs, coordinates and query strings.
- **Perf smoke test:** see §14.
- **Fuzzing** (a seeded mutator on stable, in the ordinary tests; ADR-038, `crates/zenith-skin/tests/fuzz.rs`):
  - The `.zdpack` importer
  - The TOML loaders: a skin's manifest and widgets, `config.toml`, a look and a layout
  - The script sandbox and its host functions
  - A timed run of each is an ignored test: `ZENITH_FUZZ_SECONDS=300 cargo test -p zenith-skin --test fuzz -- --ignored`
