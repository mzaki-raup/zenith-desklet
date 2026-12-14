# Rust rules

## Shape of a change

- Smallest change that works. No speculative features, no abstractions for
  single-use code, no refactors of working code, no dependency upgrades unless
  the change requires them.
- Surgical edits: don't touch adjacent code, comments or formatting. Match the
  surrounding style. Remove only the imports and functions *your* change made
  unused. Mention unrelated dead code; don't delete it.
- Every changed line must trace to the request.

## Language and crate rules

- Edition 2024: `gen` is a reserved keyword — name the identifier `generate`.
- Return `Result` and propagate with `?`. Avoid `unwrap()`/`expect()` outside
  tests; where unavoidable, `expect("invariant")`. Library errors are typed
  with `thiserror`.
- Avoid `unsafe`; if it is needed (and Win32 calls will need it), keep it in
  `zenith-platform-win` and add a `// SAFETY:` comment to every block.
- No crate-wide allow attributes. Use a scoped `#[allow(...)]` with a reason.
  Clippy must pass with `-D warnings`, including on Linux.
- Insert new functions **before** the `#[cfg(test)] mod tests` block, never
  after it, and never by appending with `cat >>`.
- The version lives once, in `[workspace.package]`. A `path` dependency never
  carries a `version` too.

## Crate boundaries

- One concern per crate — the table in [00-index.md](00-index.md).
  `apps/zenith` is the binary and the only crate that wires them together.
- **All Windows-only code lives in `zenith-platform-win`.** Anything in another
  crate that would not compile without `#[cfg(windows)]` — a `windows` crate
  call, a registry read, an HWND, a shell icon — belongs behind a
  `zenith-platform-win` interface instead. Clippy on Linux is what catches it.
- `zenith-core`, `zenith-render` and `zenith-skin` stay platform-agnostic, so
  they test anywhere and a later macOS or Linux port stays possible.
- **Providers don't know about widgets, and widgets don't call providers.**
  Providers publish `Value`s to the bus; widgets subscribe to keys. A widget
  reaching into a provider, or a provider drawing anything, is a finding.
- The scheduler owns provider timing; `zenith-render` owns drawing;
  `zenith-skin` owns parsing and the sandbox; `zenith-log` owns log setup.
  Don't reimplement any of them elsewhere.

## Reuse before writing

Search first: ripgrep for the function name. If logic is needed twice, extract
a shared function instead of copying. Don't change a public signature without
updating every call site.

## Performance

The performance budget in [DESIGN §14](../../docs/DESIGN.md#14-performance-budget)
is a requirement, measured by the perf-smoke test.

- **Never redraw what didn't change.** Compare a new value with the last one
  (with the element's epsilon) before marking a widget dirty. Merge dirty
  marks into one `PostMessage` per batch.
- **Cache the static layer** (frame, labels, ticks, glow) and rebuild it only on
  resize, theme or DPI change. Redraw only the dirty elements' bounds.
- **Share providers** by `(type, params)`. A second widget instance showing the
  same data must not start a second sampler.
- Don't allocate in hot paths: pre-size with `Vec::with_capacity`, reuse
  buffers (pixmaps, glyph buffers, ring buffers), prefer iterators over
  intermediate vectors.
- Share large data with `Arc`, references or channels, not clones. Anything
  crossing a thread is `Send`; caches shared across threads use `Arc`, never
  `Rc`.
- In the egui settings app, never parse, lay out, decode or compile a regex
  inside `ui()` without caching on a hash of the inputs.
- Measure before optimising (`criterion`, `cargo flamegraph`, the perf-smoke
  numbers).

## Build hygiene on this machine

- Use `cargo test -j 4`. A full parallel build can exhaust the page file and
  corrupt `.rmeta`/`.rlib` files; if that happens, delete `target/debug` and
  rebuild.
- Delete `target/debug/incremental` after long build sessions. Never set
  `CARGO_PROFILE_DEV_DEBUG=0` on the command line.
- Keep `.cargo/config.toml` (`+crt-static`) so the MSVC build stays portable.
- A running `ZenithDesklet.exe` locks its own file, so a build fails with "Access is
  denied" while an instance is open. The supervisor means there may be two or
  three processes. Stop them first:

```powershell
Stop-Process -Name ZenithDesklet -Force
```
