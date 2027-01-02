# Threads, scheduling and subprocess rules

There is **no tokio** in this project and no async runtime
([ADR-003](../../docs/DECISIONS.md)). The concurrency model is a small set of
named threads talking over crossbeam channels, described in
[DESIGN §3](../../docs/DESIGN.md#3-process-and-threading-model). Don't add an
async runtime, and don't add `async fn` to a library crate to make a single
HTTP call look tidier. `deny.toml` bans `tokio` outright.

## The threads in the host

| Thread | Owns |
|---|---|
| **UI thread** (main) | The Win32 message loop, every widget window, the tray, input, layout, render and present. Never blocks. |
| **Scheduler thread** | Each provider instance's next due time, earliest first (DESIGN §3). Runs cheap providers inline, sends blocking ones to the pool. |
| **Worker pool** (2–4) | Network fetches, disk scans, Event Log reads, file tails, icon extraction, image decode. |
| **IPC thread** | The named-pipe server for the settings process and the supervisor heartbeat. |
| **Log thread** | Writes log lines from a bounded channel (DESIGN §12.3). |
| **`log-feed`**, and one thread a source | A Log Scroller's lines (ADR-040). The sources wait when its bounded channel is full; they stop while the widget is hidden. |
| **`code-<id>`**, one a Code Scroller | Reads its text ahead of the page (ADR-041). Asleep until the page has moved on. |
| **`consoles`** | Reads the collections of every Console Runner and makes their rounds (ADR-054). Asleep until the next round. |
| **`dock`**, and one `launch` a click | Every dock's icons, fetched and cached; a launch ends its thread (ADR-042). |
| **`drives`**, one a question | Asks every drive for its letter, for Disk Space's starting size, and ends; never two at once (BUG-0014). |
| **`dock-windows`**, one a view | Takes the small pictures of an app's windows when the Dock shows them, and ends (ADR-048). |
| **`dock-preview`**, one a view | Waits for the pointer to rest on an entry, makes its larger preview, and ends with the view (ADR-049). |
| **`window-effect`**, one an effect, and `force-close` | Draws an app's window on its way into its dock icon or out of it, and ends (ADR-045); ends an app's processes once the user said yes. |
| **`app-windows`** | While a dock is shown: waits for windows that come and go, and lists them (ADR-044); for one that hides When Covered also where they are (ADR-051). |
| **`location`** and **`place-search`**, one a question | Asks Windows or the IP service where the PC is, or the search for a place by name, and ends; a newer question drops the one before (ADR-057). |
| **`update`**, one a check or a download | Asks the forge for its newest release, or downloads and checks the exe, and ends; never two at once (ADR-062). |
| **`svg`**, one a drawing | Draws an icon pack's SVG and ends; given up after 3 s (ADR-050). |

## The scheduler owns provider timing

- Only the scheduler decides when a provider samples. A provider never sleeps
  in a loop of its own.
- The interval for a shared provider is the **minimum** any subscriber asks
  for, never below the provider's `min_interval()` (weather ≥ 15 min).
- **Never rely on a long sleep.** Wait on a condition variable with a bounded
  timeout and re-check the clock when it wakes, so a laptop that slept or a
  clock change doesn't leave a widget hours stale. Re-plan after system resume,
  a clock or time-zone change, and midnight (clock, calendar, prayer times).
- Providers with no active subscribers stop. Hidden widgets, a powered-off
  monitor and a full-screen app pause their subscriptions. Battery saver
  doubles intervals.
- Event-driven sources (Event Log subscriptions, file tails, power and audio
  notifications, window events for the dock) are **not** polled. Use the
  Windows notification, and log if one has to fall back to polling. A followed
  log file is the exception: its size is asked twice a second, because Windows
  doesn't report writes to a file its writer keeps open (ADR-040).

## Into the UI thread

- Values reach widgets through the data bus. The bus compares each new value
  with the last one and marks subscribed widgets dirty only on a real change.
- Dirty marks are merged: **one** `PostMessage(WM_APP_DIRTY)` per batch, not
  one per value. The UI thread renders every dirty widget in one pass.
- Any channel into the UI thread is **bounded**. Decide and state what happens
  when it is full: values coalesce (only the latest matters); log lines for a
  Log Scroller are batched and rate-limited (DESIGN §7.3).

## HTTP and other blocking work

- HTTP is blocking `ureq` on a **worker thread**, never on the UI thread and
  never on the scheduler thread. HTTPS only, a timeout (10 s default), a
  User-Agent of `ZenithDesklet/<version>`, TLS through Windows' SChannel
  ([ADR-006](../../docs/DECISIONS.md)).
- Decoding an image, extracting an icon, reading a large file and hashing an
  import are all blocking work: off the UI thread, result back over a channel.
- Never `block_on` anything, and never sleep on the UI thread.
- Retry with backoff and then wait for the next scheduled sample. **No polling
  loop.** Each fetch is logged in the `fetch` category.

## Fault isolation

- Every `sample()` runs inside `catch_unwind`. A provider that panics or keeps
  failing is marked faulted, its widgets show "unavailable", and it is retried
  with backoff (5 s, 30 s, 2 min, 10 min) — DESIGN §3.
- A provider that overruns its timeout (10 s network, 2 s local) is abandoned
  and logged as slow.
- Rhai scripts run with operation, call-depth, memory and time limits; hitting
  one stops that script and badges its widget, nothing more.

## Processes

- `ZenithDesklet.exe` with no flags is the **supervisor**. It spawns `--host`, watches
  its process handle and its heartbeat, and restarts it after a crash or hang
  with backoff (1 s, 2 s, 5 s, 10 s, 30 s). Three crashes in two minutes means
  **safe mode**, not another restart (DESIGN §11.3, ADR-011).
- The supervisor does nothing else. It owns no widget, no tray icon, no
  provider, no network and no scripts.
- The settings app is its own process (`--settings`), started on demand, and
  talks to the host only over the named pipe.
- Every child process is spawned with `CREATE_NO_WINDOW` so no console flashes,
  through the helper in `zenith-platform-win`, never a bare
  `std::process::Command::new` for an internal command.
- Never set the `PATH` environment variable from inside the process.

## Cancellation and errors

- Network fetches, update checks, pack imports and icon-pack scans must be
  cancellable, and cancel must actually stop the work — a settings window
  closed mid-import must not leave a thread writing into `skins/`.
- Surface a failure where the user will see it: the widget's "unavailable" or
  error badge, the settings page's status line, and the `error` log. A silent
  fallback is a defect.
