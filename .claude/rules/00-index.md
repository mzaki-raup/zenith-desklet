# Rules index

Zenith Desklet is a portable Windows desktop-widget engine in Rust. From
milestone M0 it is a Cargo workspace whose binary crate is `apps/zenith`
(package `zenith`, exe `ZenithDesklet.exe`) and whose library crates each own one
concern ([DESIGN §15](../../docs/DESIGN.md#15-cargo-workspace-layout-proposed)):

| Crate | Owns |
|---|---|
| `zenith-core` | `Value`, the `Provider` trait, the data bus, the scheduler, the config and layout model, widget types and instances. No Windows dependencies. |
| `zenith-render` | `tiny-skia` + `cosmic-text` drawing: elements, static and dynamic layers, animation, theme tokens. No Windows dependencies. |
| `zenith-skin` | TOML schema and validation, the Rhai sandbox, `.zdpack` import and export. No Windows dependencies. |
| `zenith-providers` | Built-in data providers (cpu, network, weather, prayer, event log, ...). Windows calls go through `zenith-platform-win`. |
| `zenith-platform-win` | **All** Windows-only code: HWNDs, present paths, backdrops, z-order, tray, IPC, the HKCU `Run` value, Event Log, Core Audio, shell icons. |
| `zenith-supervisor` | Watchdog, heartbeat, backoff, safe mode, crash reports, applying updates. |
| `zenith-log` | `tracing` setup: category files, rotation, redaction, the log-viewer feed. |
| `zenith-settings` | The egui settings app. |

It ships as one exe that keeps all of its data in `ZenithDeskletData/` beside
itself. [`docs/PROPOSAL.md`](../../docs/PROPOSAL.md) is the product authority;
[`docs/DESIGN.md`](../../docs/DESIGN.md) is the design.

The root [CLAUDE.md](../../CLAUDE.md) holds the behavioural guidelines that
apply to any project. **These files hold Zenith's own rules** — read the one
for the area you are about to change.

| File | Read it before you… |
|---|---|
| [rust.md](rust.md) | write or change any Rust: the shape of a change, language rules, crate boundaries, reuse, performance, build hygiene on this machine |
| [ui.md](ui.md) | touch `zenith-render`, a widget, a skin, the dock, an animation or the settings app |
| [threads-and-scheduling.md](threads-and-scheduling.md) | put work on a thread: a provider, the scheduler, the bus, a network fetch, the supervisor, IPC, any child process |
| [security.md](security.md) | import a skin or pack, run a script, write a file, touch the registry value, launch an app, or handle a log or crash report |
| [testing.md](testing.md) | run the gate, write a test, or decide whether a branch is green |
| [build-and-run.md](build-and-run.md) | build, run or debug the app on this machine |
| [docs-and-release.md](docs-and-release.md) | update the ledger or a spec, or go near a version or a release |
| [git.md](git.md) | commit, branch, merge or push |
| [workflow.md](workflow.md) | start any task: before, during and after coding, the advisor, milestones |

Always also read the matching section of
[docs/GOTCHAS.md](../../docs/GOTCHAS.md).

## The non-negotiables, in one place

- **Portable:** all app data under `ZenithDeskletData/` beside the exe. If it
  isn't writable, say so and exit — never fall back to `%LOCALAPPDATA%`,
  `%APPDATA%`, `%TEMP%` or anywhere else. The one exception is the single HKCU
  `Run` value for "Start with Windows", written only while that option is on.
  Never commit `ZenithDeskletData/` or `tmp-data/`.
- **Redraw only on change.** The host never runs a render loop. A widget
  renders when a bound value changed (past its epsilon) or while an animation
  runs; the frame clock stops when no animation is active. The budgets in
  DESIGN §14 are tested, not hoped for.
- **No async runtime.** Named threads and crossbeam channels; blocking `ureq`
  on worker threads; the UI thread never blocks. No tokio, no `block_on`.
- **Windows-only code lives in `zenith-platform-win`.** Clippy must pass on
  Linux for every other crate.
- **Imported skins and packs are untrusted.** No native code, ever. Scripts run
  in the Rhai sandbox with its limits; sensitive providers, files, hosts and
  launch targets need the user's approval (DESIGN §6.5).
- **No telemetry.** Logs and crash reports stay on the machine, redacted.
- **Specs are requirements.** A design change updates its document in the same
  commit.
