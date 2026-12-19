# Build and run

**Before M0 there is no Cargo workspace**, so none of the commands below work
yet. M0 creates it ([docs/ROADMAP.md](../../docs/ROADMAP.md)); the layout is
[DESIGN §15](../../docs/DESIGN.md#15-cargo-workspace-layout-proposed). The
binary crate is `apps/zenith` (package `zenith`, exe `ZenithDesklet.exe`); the library
crates are listed in [00-index.md](00-index.md).

## Build and run

```bash
cargo build --release -p zenith
```

Produces `target/release/ZenithDesklet.exe`.

```bash
cargo run -p zenith -- --data-dir ./tmp-data
```

Run against a throwaway data folder. **Always pass `--data-dir` with a scratch
folder while developing**, so a real `ZenithDeskletData/` beside the exe is
never touched.

```bash
cargo run -p zenith -- --self-test
```

The CI smoke step and the last gate command: resolve the data folder, start
logging, load and validate the config, layout and built-in skins, sample each
built-in provider once, render each built-in widget off-screen, exit non-zero
on any failure. No window, no tray icon. Defined in
[DESIGN §3](../../docs/DESIGN.md#3-process-and-threading-model).

```bash
cargo test -p zenith-core
```

One library crate at a time while iterating. The gate still runs the whole
workspace — see [testing.md](testing.md).

## The roles of the exe

| Invocation | Role |
|---|---|
| `ZenithDesklet.exe` | **Supervisor**: starts `--host`, watches it, restarts it with backoff, safe mode after a crash loop. |
| `ZenithDesklet.exe --host` | The widgets, the tray and the providers. |
| `ZenithDesklet.exe --settings` | The settings app, started on demand. |
| `ZenithDesklet.exe --self-test` | The headless smoke check. |

While developing, a plain run goes through the supervisor as a user's copy
would. The host it starts gets no console window (`CREATE_NO_WINDOW`); read its logs.
Pass `--host` when you want the widgets in one process, so a debugger or a
panic backtrace isn't swallowed by a restart.

## Running the app while developing

- A running `ZenithDesklet.exe` locks its own file, so a build fails with "Access is
  denied" while an old instance is open — and `cargo test` quietly tests the
  previous build. The supervisor and the settings app mean there may be three
  processes to stop:

```powershell
Stop-Process -Name ZenithDesklet -Force
```

- The app takes a named single-instance mutex (`Local\ZenithDesklet`), so a
  second copy started by hand hands over to the first instead of giving you two
  tray icons. Stop the first one.
- A release build is a GUI-subsystem exe (no console); a debug build keeps its
  console so `cargo run` shows output.
- Tests that need a network service are simply not run when it is unreachable.
  **Don't edit the test to skip itself** — see [testing.md](testing.md).

## Profiling the budget

The numbers in [DESIGN §14](../../docs/DESIGN.md#14-performance-budget) are
checked with the perf-smoke script (`scripts/perf-smoke.ps1`, from M1) and by eye in
Task Manager: private working set and CPU for `ZenithDesklet.exe` with the fixed
layout, after a minute of idling. A release build, never a debug one — a debug
build's numbers mean nothing.

## This machine

- Use `cargo test -j 4`. A full parallel build can exhaust the page file and
  corrupt `.rmeta`/`.rlib` files; if that happens, delete `target/debug` and
  rebuild.
- Watch disk space. Delete `target/debug/incremental` after long sessions.
  Do **not** set `CARGO_PROFILE_DEV_DEBUG=0` on the command line.
- Keep `.cargo/config.toml` (`+crt-static`) so the MSVC build stays portable —
  the point of the project is one exe that runs from a folder.
- If CI runs on this machine, don't run local cargo commands while a CI job is
  running.

## Assets

`assets/` (from M1) holds the app icon, the pre-rendered world map (Natural
Earth, public domain) and the fonts the built-in skin bundles (OFL, each with
its licence file). `assets/fonts/` is already there, copied from HyperStack;
its [README](../../assets/fonts/README.md) lists every font, its licence and
its SHA-256, and how to add one. `skins/zenith-nova/` is the built-in skin source, embedded
into the exe at build time and extracted to `ZenithDeskletData/skins/` on first
run. Generated sizes of an icon are regenerated from the master by a script,
never edited by hand: the app icon's master is `assets/icon/zenithdesklet.png`
(512×512), and `scripts/generate-icons.ps1` writes `assets/icon/ZenithDesklet.ico`
and `assets/icon/png/` from it (ImageMagick 7).
