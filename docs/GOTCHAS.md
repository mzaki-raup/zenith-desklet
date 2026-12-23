# GOTCHAS.md

Known mistakes and their fixes. Read the section for your area before starting
work, and add new entries under the matching heading.

An entry names the trap in bold, then gives the symptom as it actually
appeared, then the fix. A section with no entries says so; do not invent one to
fill it.

The entries below were carried over from the owner's sibling projects
(OmniToaster and HyperStack) on this same machine and toolchain. They are kept
because they are true of this Windows box, this Rust edition and the kind of
app Zenith is (portable, tray-resident, supervised, egui settings), and because
re-learning any of them costs hours. Entries about code Zenith does not have
(Fluent, SQLite, toasts) were left behind; OmniToaster's JAKIM lessons live in
DESIGN §7.4 and ADR-016 until Zenith's own prayer code earns entries here. Where an entry names an
OmniToaster file or id, that is where it was learned.

## Git, Merges and Releases
- **A `!` after the commit type means a major release.** `docs!: name the executable ZenithDesklet.exe` would have made the first release a major bump for a rename nothing had shipped under. Use `!` or `BREAKING CHANGE:` only for a break an installed copy or a user would feel.
- **Commit gates must check exit codes.** `cargo clippy ... | grep ... ; git commit` committed code with lint errors. Use `cargo clippy ... >/dev/null 2>&1 && git commit`, not a check on printed output.
- **A merge resolution and its commit must be one `&&` chain, and the marker count a hard gate inside it.** A resolution script died, the `;` after it let `git add && git commit && git push` run anyway, and a merge with `<<<<<<<` in `CHANGELOG.md` reached `main`. Shape: `resolve && test "$(grep -c '^<<<<<<<\|^=======\|^>>>>>>>' docs/CHANGELOG.md)" = 0 && git commit …`.
- **Never read a push's result through `| tail -1`.** A push is a gate: check its exit code and `git log -1 origin/main` after it.
- **Never use `--no-verify` or `--no-gpg-sign`.** If GPG signing fails, fix the agent; don't bypass it.
- **Two GnuPG installations share one `~/.gnupg` here.** The MSYS `gpg` on the Git Bash PATH can't read the keyboxd key store and reports `No secret key`, which looks like a lost key and is not. Only `C:\Program Files\GnuPG\bin\gpg.exe` sees the keys, and it is what `gpg.program` points git at. Probe signing with that full path.
- **CHANGELOG conflict markers.** A merge left `<<<<<<<`, `=======` and `>>>>>>>` in the changelog for five releases. Run `grep -n '^<<<<<<<\|^=======\|^>>>>>>>' docs/CHANGELOG.md` before any merge commit. Never keep "both" sides: released sections belong to the release workflow.
- **The commit type decides whether a change ships and whether anyone is told.** `docs`, `chore`, `refactor`, `test`, `ci`, `style` and `build` produce no release-note line; a user-visible change under one of them ships silently. A change to anything a user sees is `fix:` or `feat:`.
- **A subject on a merge commit never reaches the release notes** (they are built with `--no-merges`). Keep a merge commit a plain merge and put the substance in its own commit.

## Release Pipeline and Updater
- **A `version` on a `path` dependency breaks the first minor release and nothing before it.** A caret requirement accepts every patch bump, so `{ version = "0.4.0", path = "…" }` survived until the workspace moved to 0.5.0 and the release build died with `failed to select a version for the requirement`. Never put both on one dependency; a manifest test fails the gate on it (FEAT-0001).
- **A signed fixture must not be line-ending-normalised.** `* text=auto eol=lf` turned a CRLF `manifest.json` into LF and broke its signature on a fresh checkout. Mark signed or hashed fixtures `-text` in `.gitattributes` and check with `git ls-files --eol`.
- **A file a script copies "if it exists" ships without it for as long as nobody notices.** `THIRD_PARTY_NOTICES.md` was missing from 33 releases. A required member of the zip makes the packaging script throw when absent.
- **`cargo install cargo-about` installs nothing unless you ask for its `cli` feature.** It is `cargo install cargo-about --locked --features cli`. Its notices must ignore the workspace's own crates (`private = { ignore = true }`).
- **A pipeline step that "skips when unconfigured" and exits 0 is indistinguishable from one that works.** Make a skip visible in the run summary, and an error once the thing has been configured.
- **Have the signing key and `keys/minisign.pub` in place before the first `feat:` reaches `main`**, or every push re-attempts the same release and fails at signing.
- **An out-of-memory CI failure looks like a code failure** (`could not compile <crate>`, the crate merely unlucky). If CI runs on this machine, check nothing else was building first, and pass `-j 4` in CI too.
- **`Start-Process -ArgumentList` does not quote its entries.** Porting the signing step renamed the trusted comment to `Zenith Desklet-<version>-<channel>`, and the space split it into two arguments, so `rsign sign` would have been handed `Desklet-…` as the file to sign. Quote every path by hand and keep the comment free of spaces (`ZenithDesklet-…`); test the exact call against a scratch file before the first release (FEAT-0010).

## Patch Scripts and Text Editing
- **Any double-quoted shell string eats backticks, not only heredocs.** `python -c "...`code`..."` ran each backtick span as a command and blanked it, and the script still printed "updated". Use the Edit or Write tool for anything containing backticks or `$`; if a script is unavoidable, write it to a file and run that.
- **Heredocs.** Use `<<'EOF'` (quoted). An unquoted heredoc expands `` `backticks` `` and `$name`. The Bash tool can also refuse a long quoted heredoc ("unexpected EOF"); write the script to a file instead.
- **Python on Windows writes CRLF.** `open(p, 'w')` turns `\n` into `\r\n`, so a patched LF file comes back with every line changed. Open with `newline=''`; fix a damaged file with `sed -i 's/\r$//'`. (This happened to `docs/*.md` in this repository on 2026-12-13 and was normalised.)
- **Python on Windows reads and writes cp1252 unless told otherwise.** `open(p, 'w', newline='')` wrote a `§` as the single byte `0xA7`, and rustc refused the file ("stream did not contain valid UTF-8"); the text already in the file survived only because every byte happened to round-trip. Pass `encoding='utf-8'` to every `open`, for reading too (FEAT-0018).
- **Unicode escapes in Python.** `\u{b7}` in a Python string is an error. Put the character itself in the text, or use the editing tool.
- **Windows paths in Python and TOML.** Use raw strings in Python (`r"C:\Users\..."`) and single-quoted literal strings in TOML (`path = 'C:\Users\...'`). A double-quoted TOML string processes `\U`, and an invalid escape fails the whole file with only a "TOML parse error". Skins and layouts hold user paths, so this will happen to users too — the loader's error must name the file and line.
- **`grep -c` the markers after any re-run.** Make each patch step idempotent and test for a marker that exists only after that step; re-running a half-applied patch has duplicated whole functions.

## Windows Environment and Build
- **Paging file exhaustion.** `cargo test --workspace` can fail with "the paging file is too small" (os error 1455), then "found invalid metadata files" on every later run. Delete `target/debug` and use `-j 4`.
- **`LNK1140: limit exceeded for program database`.** Usually a full disk or an oversized PDB, not code. Check free space first; delete `target/debug/incremental`. Don't set `CARGO_PROFILE_DEV_DEBUG=0` on the command line — it changes every fingerprint and rebuilds everything.
- **PowerShell variables ignore case, parameters included.** In `perf-smoke.ps1`, `$supervisorMb = ...` overwrote the `-SupervisorMB` budget parameter, so the supervisor was always "within its budget" of itself. Give a measured value a name no parameter has.
- **Release build fails with "Access is denied".** A running exe keeps its own file locked. `Stop-Process -Name ZenithDesklet -Force` first; with the supervisor and settings app there may be several processes.
- **The CI runner (if it is a service) is LocalSystem, whose HKCU has no `Run` subkey.** Registry code that assumes the Run key exists works on every developer account and fails only on CI. Treat a missing key as "nothing set" and create it on write.
- **A settings file that falls back to defaults must not act on them.** `start_with_windows` defaults to false, so a host that synced the `Run` value from a broken `config.toml` (every setting its default) would delete the value on every start, and a typo in an unrelated table would turn Start with Windows off. Act only on a file read as it is; otherwise read the registry and change nothing (FEAT-0027).
- **`StartupApproved\Run` is Task Manager's switch, not ours.** Its value's first byte is 02 when enabled and 03 when turned off (seen on this machine); deleting and rewriting the `Run` value doesn't reset it. Read it and report it; writing it would be turning an app back on behind the user's back.
- **Registry tests don't need the real hive.** `RegLoadAppKey` loads a private hive from a file (made if missing) under any account, session 0 included; closing the last handle unloads it so the file can be deleted (FEAT-0027).
- **PowerShell variable names ignore case.** `$P` and `$p` are one variable; a load script that stored processes in `$hogs` beside a `-Hogs` parameter left 32 busy loops running for an hour. Give variables names that differ by more than case, and check `Get-Process` after any load test.
- **`pwsh -File script.ps1 -At a,b` passes one string, not an array.** Use `-Command` for array parameters.

## Build and Dependency Gotchas (Rust)
- **CI runs `cargo deny check`, and its result does not depend on the branch.** A new RustSec advisory can turn yesterday's green branch red. Run it in the gate; the fix is usually `cargo update -p <crate>`, and say whether the code reaches the vulnerable path.
- **A dependency's default features can fail `cargo deny` on a licence.** `egui`'s default `default_fonts` brought the Ubuntu font under a licence not on the allow list. Use `default-features = false` rather than an allow-list entry (ADR-009).
- **Edition 2024 reserved keyword.** `gen` fails to parse; name it `generate`.
- **Items after a test module.** Appending functions after `#[cfg(test)] mod tests` fails clippy. Insert before the test module.
- **A running app makes `cargo test` test the previous build, and it reports green.** The only sign is one `Access is denied (os error 5)` line in the build log. Stop the app before testing, and treat any "Access is denied" from cargo as "these results are from the last build".
- **The `windows` crate has no `LOCALE_NAME_USER_DEFAULT`.** It is a null string in the SDK; pass `PCWSTR::null()` to `GetLocaleInfoEx` for the user's locale.
- **Setting `[workspace.package] version` back to one already built leaves a stale exe**; `touch` the binary's `main.rs` and rebuild.
- **A test must never open a window.** CI as a service in session 0 can't show one, and a test that blocks on it hangs the run until it is cancelled. Every test that runs the exe passes a flag that stops before any window.

## Clippy and Lints
- **`allow-unwrap-in-tests` covers `#[test]` functions and `#[cfg(test)]` modules, not the helper functions of an integration test file.** `clippy::unwrap_used` failed on `fn manifests()` in `apps/zenith/tests/`. Use `expect("what must hold")` in those helpers.
- **A `match` arm naming a constant that isn't imported is a catch-all binding.** `WM_CLOSE => ...` without `WM_CLOSE` in the `use` list compiled as a variable pattern that swallowed every later arm; only clippy's "unreachable pattern" showed it. Read that lint as "missing import" first.
- **Don't let lints pile up.** Fix them, or use a scoped `#[allow(...)]` with a reason. Never a crate-wide allow.
- **Clippy must pass with `-D warnings` on every crate, including Linux.** Only `zenith-platform-win` may hold Windows-only code.

## Widget Windows and Rendering
- **A window larger than 16,384 pixels in either direction can crash in the graphics driver** (`0xc000041d` in the Intel OpenGL driver, seen in OmniToaster's egui window). Clamp any size that comes from outside — a skin, a layout file, a resize message.
- **Broadcast messages never reach a message-only window.** `WM_TIMECHANGE`, `WM_POWERBROADCAST` and `WM_SETTINGCHANGE` go to top-level windows; an `HWND_MESSAGE` window waits for ever without an error. Use a hidden zero-sized `WS_POPUP` top-level window on its own thread for system events.
- **A Rust exe is a console program unless it says otherwise.** Set `#![windows_subsystem = "windows"]` for release builds only, attach to the parent console for `--version`/`--help`/`--self-test`, and show startup failures in a message box when there is no console.
- **`HWND_BOTTOM` can put a widget below `Progman`, which covers the whole screen.** Seen once, right after an Explorer restart. Make an "on desktop" widget owned by `Progman` (an owned window stays above its owner) and re-own it on `TaskbarCreated` (ADR-022).
- **Since Windows 11 24H2 a layered window inside `Progman` is never drawn.** `Progman` has `WS_EX_NOREDIRECTIONBITMAP`, so a child of it, or of its `WorkerW`, is placed right, visible and still invisible on screen. Draw it through DirectComposition, which DWM composes whatever the parent (ADR-022). A layered *child* also needs the exe's manifest to declare Windows 8 or later.
- **A new appearance option that widgets draw in must also tell them to draw.** A widget whose values are still (the calendar, the volume) draws only when told to, so a colour added to `[appearance]` without a `Change::Redraw` showed on the clock and the charts and not on those two. `draws_again` in the host names every `AppearanceChange`, so the compiler asks.
- **`TaskbarCreated` also arrives when the display mode changes**, not only after an Explorer restart (seen when the screen went from 3840×2160 to 1920×1080). Name the event after the message; re-owning and re-pinning is right for both.
- **Our layered child windows of `Progman` and the wallpaper `WorkerW` were never drawn** on Windows 11 26300, though `SetParent` succeeded, the style was `WS_CHILD`, the manifest was loaded and the window reported itself visible. The cause wasn't found; widgets stay top-level (ADR-022).
- **The computer-use screenshot tool hides or minimizes windows of programs it isn't allowed to show.** Allow a spike's exe before the first screenshot, and check a window's state with `IsWindowVisible`/`IsIconic`/`DWMWA_CLOAKED` and a capture of your own before calling it a failure.
- **An on-desktop widget can't be seen by a screen capture while any window covers it**, and the computer-use screenshot is grey under a maximized Claude window. `PrintWindow(hwnd, PW_RENDERFULLCONTENT)` reads a layered widget's own pixels whatever covers it; in PowerShell, pass `[NullString]::Value`, not `$null`, as `FindWindowW`'s window name, or the lookup fails.
- **The computer-use screenshot minimises a widget it isn't allowed to show, and can't show Windows Settings at all.** The widget came back `IsIconic` and parked at another position (`WM_SYSCOMMAND` is never sent, so swallowing `SC_MINIMIZE` doesn't stop it); restart the app after allowing its exe. Settings stays a blank rectangle even when allowed, because its frame belongs to `ApplicationFrameHost.exe`, which can't be requested. To change the Windows accent for a check, call `uxtheme.dll` ordinal 120 (`GetUserColorPreference`) and 122 (`SetUserColorPreference`, two ABGR colours, commit = true) from PowerShell, and set the values read first back afterwards (FEAT-0018).
- **`GetKeyState` in a widget never sees Alt.** A widget window never takes the keyboard focus, so its thread's key state never changes; read a modifier during a drag with `GetAsyncKeyState` (FEAT-0013).
- **A fixed tint isn't enough over a light wallpaper.** Acrylic at 62 % and Mica at 42 % of the dark `bg` token gave a mid-grey panel under white text, unreadable over a light picture though fine over a dark one. Darken to a brightness ceiling (average luma) as well as by the tint (FEAT-0032).
- **Reach a brightness ceiling by scaling brightness, not by more tint.** Growing the navy tint up to 95 % made every light wallpaper or picture the same dark grey-blue, so the owner's own backdrop picture "did nothing" — it was drawn, just unrecognisable. Scale the tinted pixels toward black instead, which keeps their colour, and check a backdrop with a picture whose colours differ from the wallpaper's at that spot (FEAT-0038).
- **Don't key a cache on a pointer you don't hold.** The static layer first remembered a backdrop picture by its address; once the bus drops the old `Arc`, a new picture can be allocated at the same address and the layer would be kept with the old panel. The layer holds the `Arc` and compares with `Arc::ptr_eq` (FEAT-0032).
- **A widget must have its real size before it is placed.** Once the clock waited for its first value from the bus, its first present came after bring-back had placed a 1×1 window, and `UpdateLayeredWindow` then grew it right and down: started at (5000, −400) on a 3840-wide screen, it came back at (3839, 0) with 208 of its 209 pixels off-screen. A widget with no value yet draws a placeholder of its full size (dashes in its widest text), the same path cached values use (FEAT-0016).
- **Orbitron's digits are not tabular, and `tnum` does nothing in it.** "1111" measured 62.6 px against 133.4 px for "0000" at the same size. Don't trust a font feature for aligned numbers: lay digits out in equal cells in the renderer, which also covers whatever installed font the user picks (FEAT-0019).
- **DirectWrite's ordinary font collection has no family called `Segoe UI Variable`.** It lists `Segoe UI Variable Display`, `Text` and `Small` (weight-stretch-style families). Ask `IDWriteFactory6` for the collection with `DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC` to get the names people and font pickers use (FEAT-0019).
- **Segoe UI Variable has no Arabic or Hebrew; Segoe UI does.** Loading "Segoe UI Variable, or Segoe UI if it is missing" as the glyph fallback drew Arabic as empty boxes on Windows 11 and correctly on a PC without the Variable font. Load both, and test the script with the fonts Windows really has (`apps/zenith`'s clock tests), not only with bundled ones (FEAT-0019).
- **cosmic-text's `Fallback` trait takes `unicode_script::Script`, which cosmic-text doesn't re-export.** Depend on `unicode-script` at the version already in `Cargo.lock`. A font added to the database after a text was shaped is not used until the line's shaping is reset (`BufferLine::reset_shaping`) and shaped again; `db_mut()` clears only the font-match cache (FEAT-0019).
- **`SetTimer` can't give 60 frames a second.** It fires on the system's 15.6 ms tick: a 15 ms wait is 64 a second and a 17 ms wait is 32. The frame clock asks for a sixtieth and gets about 64 (26 frames in 403 ms). A true 60 needs another timer; the owner accepted 64 (FEAT-0021).
- **Painting a meter's lit part over its track changes its edge pixels.** Splitting an arc into a cached track and a lit part moved 0.7–1.3 % of the golden's pixels by more than the tolerance, all on segment edges. Look at the difference picture (`magick compare`) before redrawing a golden (FEAT-0021).
- **A value can move a label.** A number in a row takes its text's width, so "9" becoming "10" pushes what follows. A static layer keyed on size, theme and DPI alone would keep the label in the old place; compare each static part's rectangle too (FEAT-0021).
- **The no-colour-outside-the-theme test also catches a mask drawn in white.** A glow needs only coverage; draw the shape in the element's own colour made opaque instead of weakening the test (FEAT-0021).
- **An `f32` can't tell one second since 1970 from the next.** A debug sine wave fed `unix_seconds as f32` drew a flat line: at 1.8 × 10⁹ an `f32` steps in 128s. Take the remainder (the second of the hour) before converting (FEAT-0020).
- **A mitred line join pokes outside the area a graph was inset for.** A sharp peak's mitre reaches up to four line widths past the point. Stroke histories with round joins (FEAT-0020).
- **A column that needs more room than it has pushes its last child off the widget, silently.** The first text golden had three lines where four were defined; only looking at the picture showed it. Look at every new golden before committing it (FEAT-0020).
- **Finding "the widget window" by class picks an arbitrary one once there are several.** M0 posted tray commands and the second launch's hand-over to `FindWindowW("ZenithWidget")`. Give app-wide messages a window of their own (the control window) and keep per-widget state per window, not in thread-locals (FEAT-0022).
- **Whoever takes the bus's dirty marks must do it whatever is shown.** The clock took them inside its own draw, which a hidden widget never reaches; the bus's "notified" flag then stays set and no widget is told again. The control window takes them at every notification (FEAT-0022).
- **A script can't broadcast `WM_TIMECHANGE`.** `PostMessage(HWND_BROADCAST, WM_TIMECHANGE)` returned true and reached nothing, while a registered message broadcast the same way arrived. To check a clock-change handler without changing the clock, post the message to the window itself, and say the real broadcast was not made (FEAT-0022).
- **A popup menu can be driven without the mouse.** Post `WM_RBUTTONUP` to the widget, then `WM_KEYDOWN`/`WM_KEYUP` for Down, Right and Enter to the same window: the menu's own loop reads them. A submenu opens with nothing selected, so its first item is one Down away (FEAT-0022).
- **A picture with transparent parts leaves holes in a panel made from it.** The backdrop crop copies the decoded pixels over its fill rather than blending, so the icon PNG used in a test gave a crop that wasn't opaque. Composite a user's picture over its fill: over black a premultiplied pixel only needs its alpha set to 255 (FEAT-0038). Windows' own wallpaper goes the same way and is not composited yet; a PNG wallpaper with transparency would show the same holes.
- **`egui_kittest` reports bounds in physical pixels; panes are in points.** Divide by the scale before comparing, and prove a layout test can fail.
- **Place a widget by the size it will have, not the size of its template.** Disk Space was laid out as a one-volume widget, then grew to three volumes with its first sample and covered the widget under it. A definition that follows a value (`Shape`) is built from the real value before positions are worked out; `Definition::keys()` likewise holds every key such a widget may come to show, so a test about what is drawn asks `root.keys()`.

## Settings App (egui)
- **egui fixes a horizontal row's height when the row opens.** Set the field height before the row, or the label sits high.
- **A `Label`'s text is its accesskit value, not its label.** Read `value()` for labels and `label()` for buttons in tests.
- **egui can be driven through AccessKit / UI Automation** (Invoke, Toggle, RangeValue) for checks, but it can't scroll that way; use the real mouse wheel, arriving from a few pixels away each time.
- **A rectangle in pixels means a different size in DIPs on each monitor.** The host turns a `Place` into DIPs at the scale of the monitor it lands on, so a widget dragged from a 150 % monitor to a 100 % one at the same pixel size would shrink by a third. The Desktop page scales a moved rectangle by the ratio of the two monitors' DPIs before it sends it; only a resize changes the size in DIPs (FEAT-0031).
- **A held pointer reports itself every frame, and Zenith's answer lags a frame or more.** The colour picker took `interact_pointer_pos()` as a new pick on every frame the button was down, and reset itself whenever the colour shown wasn't the one it had just picked (Zenith hadn't answered yet), so a still mouse sent the same accent ten times a drag. Keep what was last sent, pick only a different colour, and don't reset while a drag is under way or when the shown colour is the one sent (FEAT-0033). A headless `Context::run_ui` with pointer events tests it without a window.
- **A widget moved by `Place` skips the `[snap]` rules.** Snapping runs in the widget window's `WM_MOVING`, which only a drag on the desktop sends; a `SetWindowPos` from the host doesn't. The Desktop page snaps a move itself with the same `zenith_core::snap` and `[snap]` from `State`, so the preview and the widget land in one place (FEAT-0031).
- **eframe doesn't run `ui()` while the window is minimised**, so a `ViewportCommand` sent from `ui()` in answer to an outside request (come to the front, close) never goes out, and a minimised Settings window stayed minimised. Act on the window from the thread that heard the request, through `zenith-platform-win` (`bring_to_front`, `close_window`), not through `ui()` (FEAT-0030).

## Providers and Data Sources
- **A test's HTTP server that serves one connection at a time can time out the next request**, only sometimes, when the client holds a keep-alive connection. Serve each connection on its own thread.
- **A pane (or widget) that builds its rows once must rebuild them when a setting changes which rows exist**, not only when the data changes.
- **Don't publish a slow sample's values.** A time sample that hung for 4 s came back with the second it started at, and the clock showed that stale time, unchanging, until the 30 s retry (4:17:02 at 4:17:05). A sample past its timeout publishes "timed out" instead (FEAT-0017).
- **The panic hook runs before `catch_unwind` catches anything**, so every caught provider panic wrote a crash report. Ask the scheduler whether the thread is inside `sample()` (`scheduler::sampling`) and log instead (FEAT-0017).
- **A worker started in place of a stuck one must retire when its sample returns**, or the pool grows by one thread at every timeout. Retire the worker that ran the abandoned job (a flag on the job), not "any worker" by a shared count: if the stuck sample never returns, a count retires a healthy worker and the pool shrinks (FEAT-0017).
- **DXGI's `QueryVideoMemoryInfo` is this process's video memory, not the PC's.** For the figure Task Manager shows, read the `\GPU Adapter Memory(*)\Dedicated Usage` counter and match the instance by the adapter's LUID.
- **`% Processor Time` is not Task Manager's CPU figure; `% Processor Utility` is**, and it can read past 100 on a processor above its base speed. Clamp it. A test of the raw counter must not assert 100 as its ceiling either: one did, and failed in CI at 146.9 only when the processor happened to be boosted (BUG-0001).
- **A PDH rate counter has nothing at its first collect.** Publish nothing for that sample rather than a zero, and tell "no data yet" from "no such counter" by whether a first reading has already been taken.
- **Add PDH counters with `PdhAddEnglishCounterW`.** `PdhAddCounterW` wants the names in Windows' display language and fails on a non-English Windows.
- **`IMMDevice::Activate` is missing from the `windows` crate until `Win32_System_Com_StructuredStorage` and `Win32_System_Variant` are on**, though no PROPVARIANT is passed. The error is "no method named `Activate`", with no hint about features.
- **`panic = "abort"` in a profile would silently end fault isolation**: `catch_unwind` catches nothing then. The release profile must not set it.

## Skins, Scripts and Packs
- **serde reads a struct from a JSON array as well as from an object**, and `deny_unknown_fields` doesn't stop it. Where a field must be a table or object, check the shape first.
- Nothing else recorded yet.

## Dock
- **AppBar messages and `SetWindowPos` re-enter window procedures, including another bar's.** In FlexTaskbar, putting one bar on screen ran the other bar's proc inside the call; state borrowed across it panicked (`RefCell already borrowed`) and the process died before a bar appeared. Copy out what you need and release every borrow before `SHAppBarMessage`, `SetWindowPos` or `UpdateLayeredWindow`.
- **"The active bar" is whichever one last got a message.** FlexTaskbar's docking read and wrote it, and the AppBar messages mid-dock made another bar active, so one screen's rectangle was written onto another's. Name the dock being positioned by its id, never by "the active one".
- **Explorer forgets every AppBar when it restarts.** Register again on `TaskbarCreated`, or maximised windows start covering the dock.

## Tray, Startup and Supervisor
- **`taskkill` without `/F` sends `WM_CLOSE` to one visible top-level window, here a widget, never the hidden control window.** Left to `DefWindowProc`, that destroyed the widget alone and unsaved and the host ran on. A widget passes `WM_CLOSE` to the control window, which exits cleanly.
- **Exit code 0 is not a clean exit under a supervisor.** A host can return 0 from a path nobody meant to be an exit. Only the `X` byte on the heartbeat pipe before the exit counts as one; everything else is a crash.
- **`tray-icon` 0.24 gives its first icon id 2, not 1.** `TrayIconBuilder::new()` spends the first value of the same counter on a default `TrayIconId`, so a `NIM_DELETE` for id 1 finds nothing. Find the id with `NIM_MODIFY` (no flags) on the icon's own window instead of assuming it.
- **`Shell_NotifyIconW` from another process works** for a live icon when the window and id are right; a wrong id looks exactly like Explorer refusing the call. Probe with ids 1..n before concluding anything.
- **`tray-icon` and `muda` queue every event on an unbounded channel until a handler is set**, and the icon sends one per pointer move over it. Set `TrayIconEvent::set_event_handler` and `MenuEvent::set_event_handler`, even to a no-op.
- **A tray GUID is tied to the exe's path, which a portable app does not keep.** Windows refuses the GUID from a moved exe. Record the icon's window instead and delete that window's icons on the next start, checking `IsWindow` first.
- **A killed process's icon may vanish by itself.** On this machine (Windows 11 26300 with Windhawk) Explorer dropped it within a second, so a kill-and-restart check can pass without the cleanup running. Log the cleanup's outcome (removed, already gone, window alive) and judge by that.
- **Tests that claim a process-wide name must take turns.** Two tests claiming the single-instance mutex collide about one run in twenty. Serialise them; don't retry the run.
- **Redacting one folder is not redacting the user's paths.** A crash report replaced the data folder but the supervisor's log line held the exe's full path, which is the data folder's parent. Redact both, and test with the real exe path.
- **A popup menu that is already dark proves nothing about dark menus.** On this machine (Windows 11 26300 with Windhawk) an untouched Win32 popup menu is `#2B2B2B` before any theming call, where stock Windows draws it light. Prove a menu theme by switching to Light (`#F9F9F9`) and back, and read the colour off the open menu (window class `#32768`) rather than trusting the call's return (FEAT-0018, ADR-025).
- **`muda`'s `MenuTheme` is for menu bars only.** Its tray and context menus are plain `TrackPopupMenu` and ignore it; they follow `uxtheme`'s process-wide app mode (ADR-025).
- **A `muda` `CheckMenuItem` ticks and unticks itself when clicked.** For a pick-one group, set all of them after every choice, or clicking the ticked item leaves none ticked.
- **An overlapped pipe server can see `ERROR_NO_DATA` (232) from `ConnectNamedPipe` and from a read**: a client that connected and closed before the server got there. It is not a failure of the pipe: disconnect and wait for the next client; a read treats it as end of stream, like `ERROR_BROKEN_PIPE` (FEAT-0030).
- **A named pipe's default security lets Everyone read it.** On an inbound pipe nothing can be read, but on a duplex one another user could connect first and take its one instance. Give a duplex pipe an explicit DACL (this user and SYSTEM) and check the image at the other end (ADR-031).
- **A hidden window may still be "visible".** A window parked off-screen at -32000 reads true from `IsWindowVisible`; check its rect.

- **A setting read from `config.toml` is not a setting that does anything.** `[startup] show_cached_values` was parsed, defaulted and round-trip tested from M1 on, and nothing read it: the cached values were restored whenever `restore_session` was on. It surfaced only when the Startup & Recovery page was about to offer it as a switch (FEAT-0036). Before a page exposes a key, grep for where the key *acts*, not where it is parsed.

## Logging
- **`error.log` repeats every warning and error its category's file already has.** Anything that reads all the logs together — the Logs page, a count of errors — sees each twice unless it drops the second copy. The Logs page tells a copy by its time, category and text (FEAT-0037).
- **A log file's size and time in a folder listing stand still while the app has it open.** `perf.log` showed an hour-old time with fresh lines in it. Read the file, don't judge by `LastWriteTime` (FEAT-0022).
- **Dropping a `tracing-appender` guard is not a flush you can rely on.** It waits about 1.1 s and returns silently; a self-test that read the log right after failed 4 runs in 20 under load. Wait for the line with a bounded loop.
- **`tracing` remembers each log call's yes or no.** A layer's `enabled()` is asked once per call site and cached, so changing a level only in the layer's own state leaves calls that were off still off. Call `tracing::callsite::rebuild_interest_cache()` after a level change (`LogHandle::set_levels`).
- **A `[logging] level` with a default of `info` turned every category to `info`.** Render's default is `warn` and animation's is off; an unwritten `level` must leave them alone, so it is an `Option`.
- **A test that unwraps a process-wide `init()` is order-dependent.** `tracing`'s global subscriber and any `OnceLock` are claimed by one test thread; the others get "already initialised". Tolerate a sibling having initialised first and assert the resulting state, or build a local instance.

## Storage and Config
- **`fs::canonicalize` on Windows returns a `\\?\` path, and it leaks** into logs and error messages. Strip it for anything stored or shown, but keep it past the 260-character limit.
- **Stripping `\\?\` breaks every `starts_with` against a canonicalized path.** Strip both sides or neither; a test must cover a path that already exists, not only one that doesn't.
- **Prove a folder writable by writing to it, with a probe name unique per call.** A fixed probe name made two threads resolving at once report "Access is denied" (os error 5) as "not writable". Use `<name>-<pid>-<counter>` and delete it on success.

## Testing
- **A flaky test is a failure you have not localised yet.** The first red run was the honest one.
- **Clippy denies a float literal close to π or e, in tests too** (`approx_constant`): `3.14159` and `2.71828` as sample numbers fail the gate. Pick another number (FEAT-0020).
- **`tracing` remembers per call site whether anyone listens, for the whole process.** A test counting log lines under `with_default` saw 0 when another test's thread reached the same `warn!` first with no subscriber. Tests that reach a counted log line take turns on one mutex (`zenith-render` text tests, FEAT-0019).
- **Git Bash's `$'\U0001F600'` is not expanded.** The text reached the app as a literal backslash-U. Build a non-BMP character from its UTF-8 bytes with `printf '\xF0\x9F\x98\x80'` (FEAT-0019).
- **`cargo test --workspace` stops at the first failing test binary**, hiding every later one. Re-run with `--no-fail-fast` before reading the summary.
- **A finding made with a broken tool is a finding about the tool.** A resize script that reused a variable (PowerShell ignores case) asked for 65,535-pixel windows and "found" a crash. Print what the tool actually did before reporting what the app did.
- **The CI runner sees different monitors from the desk.** Assert what Windows guarantees in every session, not what this desk shows.
- **`no_built_in_widget_makes_a_colour_of_its_own` reads the sources for `0x`, so any hex literal in `zenith-render` outside its tests fails it**, colour or not (the acrylic noise's hash constants did). Write such constants in decimal rather than loosening the check (FEAT-0032).
- **A blur test must measure away from the edges.** Clamped edges repeat the edge pixel for about three radii, which on a 96-pixel strip was most of it, so stripes "survived" a blur that was right. Use a strip several times wider than the blur and read its middle (FEAT-0032).
- **Record animations from a release build.** A debug build with a capture loop beside it drops frames and triggers fallbacks, so the recording shows the fallback.
