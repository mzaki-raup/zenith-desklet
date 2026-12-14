# Template — bug report

Hand this to `/bug`, or to `/task-new bug` to file it for a later version
(save it anywhere outside the repo, or paste it). Either way it becomes a
`BUG-dddd` item in [docs/TASKS.md](../../docs/TASKS.md) with its own checklist.
The fields that matter most are the first three: without them the fix is
guesswork.

```markdown
## Symptom

What you saw, in the words the app used. Paste the error text, the screenshot,
the log lines (`ZenithDeskletData/logs/<category>.log` — `error.log` first) or
the crash report under `ZenithDeskletData/crash/`.

## Steps

1. Started with `cargo run -p zenith -- --data-dir ./tmp-data` (or the
   packaged exe — `ZenithDesklet.exe --version`).
2. …
3. …

## Expected / actual

Expected: …
Actual: …

## Where

Widget type and instance name (for example Log Scroller, "Game server"): …
Skin: built-in Zenith Nova · other (which, and its version)
Background: solid · transparent · image · acrylic · Mica
Settings page, if the problem is in the settings app: Desktop · Widgets ·
Skins · Appearance · Data & Privacy · Import/Export · Startup & Recovery ·
Logs · Updates · About
Dock, tray, supervisor or safe mode involved? …
Fonts involved (role and font id)? …

## Environment

- Zenith version (`--version` or the About page):
- Windows version and build (`winver`):
- DPI scaling per monitor, and how many monitors:
- Was the host restarted by the supervisor? Was it in safe mode?
- Reproducible from a clean `--data-dir`? yes / no / didn't try

## Anything already known

Does `docs/GOTCHAS.md` mention it? Did it work in an earlier version — which?
```

## What the fix will do with this

`/bug` turns it into a `BUG` item, then a failing test, then the smallest fix,
then the gate and the running-app check, then a `docs/GOTCHAS.md` entry and a
`docs/CHANGELOG.md` `fix:` line, ticking the item's boxes as each actually
passes. A report that cannot be reproduced gets said so rather than guessed at.
