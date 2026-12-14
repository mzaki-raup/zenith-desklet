# Testing rules

## Definition of done (the gate)

From M0, when the Cargo workspace exists:

```bash
cargo fmt --all --check
```

```bash
cargo clippy --workspace --all-targets --locked -- -D warnings
```

```bash
cargo test --workspace --locked -j 4
```

```bash
cargo deny check
```

```bash
cargo run -p zenith -- --self-test
```

Then the feature exercised in the running app:

```bash
cargo run -p zenith -- --data-dir ./tmp-data
```

All of it, not just the affected test — check the other crates that call the
changed code. `-j 4` is mandatory on this machine; a full parallel build
exhausts the page file.

Before M0 there is nothing to build: say "no code yet" rather than claiming a
gate ran.

`cargo deny check` is in the gate because CI runs it and its result does not
depend on the branch: advisories come from the RustSec database, so a branch
that was green yesterday can fail today with no change of its own. The fix is
usually `cargo update -p <crate>` for a patch bump — but **check whether the
code actually reaches the vulnerable path and say so either way**.

## What this project tests

From [DESIGN §16](../../docs/DESIGN.md#16-testing-strategy). These are the
areas where a regression is expensive because nobody notices until the desktop
is wrong or the CPU fan is loud.

**The bus and the scheduler** (`zenith-core`) — value diffing with epsilons,
dirty-mark merging, scheduler ordering, provider sharing by `(type, params)`,
interval = minimum of subscribers, pause and resume, fault isolation with
backoff.

**Rendering** (`zenith-render`) — golden images of every built-in widget with
fixed values, at 1.0, 1.5 and 2.0 scale; static-layer caching (a value change
must not rebuild the static layer).

**Skins and packs** (`zenith-skin`) — schema validation with helpful errors,
unknown-field warnings, Rhai limits (operations, depth, memory, time), the
permission manifest enforced, zip-slip rejection, export → import round trip
on a different monitor layout. Fuzz the importer and the TOML loader.

**Prayer times** (`zenith-providers`) — against published reference tables for
several cities, methods and both Asr schools, and the high-latitude rules.

**Session and supervisor** — kill the host at random points and compare the
restored layout with what was saved; a test host that panics, hangs or exits
on command to check restart, backoff, hang detection, safe mode after a crash
loop, clean exit and update rollback.

**Autostart** — the Run value written, fixed after the exe moves, removed when
turned off; a missing `Run` key treated as "nothing set".

**Logging** — category routing, runtime level changes, rotation, redaction of
IPs, coordinates and query strings.

**Performance** — the perf-smoke test: a fixed layout for 60 s, private working
set and CPU time sampled, failing when a DESIGN §14 budget is exceeded by more
than 20 %.

## What to write

- Every bug fix **starts** with a test that reproduces it, then the fix that
  makes it pass.
- Every new feature gets unit tests; cross-crate behaviour gets an integration
  test.
- A test that writes a file must assert where it landed, not only that it
  succeeded.
- **A test must never open a window.** CI may run as a service in session 0,
  where a window can't open, and a test blocked on one hangs the run instead
  of failing it. Windows are checked in the running app.
- Tests that claim a process-wide name (the single-instance mutex, a global
  `tracing` subscriber, a `OnceLock`) take turns or build a local instance;
  `cargo test` runs them on threads in one process.

## What never to do

- Never restructure code just to pass a test. Fix the logic. If a test looks
  wrong, explain why and ask before changing it.
- Never weaken, skip or delete a test to get green. Report what you could not
  fix.
- **Never edit a test so it skips itself.** If a test needs a network service
  that is unreachable (Open-Meteo, a feed, an IP lookup), don't run it, and say
  in the report that it was not run and why.
- Never claim the running-app check from a passing test suite.
- A flaky test is a failure you have not localised yet. The first red run was
  the honest one.

## Don't fight the runner

If CI runs on this machine (as it does for OmniToaster), don't run local cargo
commands while a CI job is running. A running `ZenithDesklet.exe` locks its own file
and makes `cargo test` silently test the previous build, so stop it first:

```powershell
Stop-Process -Name ZenithDesklet -Force
```
