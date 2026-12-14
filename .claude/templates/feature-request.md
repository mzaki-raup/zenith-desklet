# Template — feature request

Hand this to `/feat` to build it now, or to `/task-new feat --version v0.0.1`
to schedule it; either way it becomes a `FEAT-dddd` item in
[docs/TASKS.md](../../docs/TASKS.md). Unclear requirements get questions back
before code, not after, so the more of this that is filled in, the less there is
to ask. The **Behaviour** and **Done when** sections below become the item's
checklist, so write them as things someone can check.

```markdown
## What

One or two sentences: the capability, in terms of what the user can then do.

## Where

Area: engine (bus, scheduler, instances) · rendering · a widget (which) ·
dock · log scroller · skins and packs · settings app · tray · startup and
session · supervisor · logging · updater · fonts (or "new area")
Which surface: a widget on the desktop · the dock · a settings page (which) ·
the tray menu · none

## Why

The task it unblocks. Which milestone of `docs/ROADMAP.md` it belongs to, and
whether it is part of that milestone's checklist or extra to it.

## Data

- A new **provider**? Its key(s), value types, interval (and minimum), whether
  it is blocking, and the Windows API or endpoint it reads.
- Event-driven or polled? If polled, why there is no notification to use.
- New `config.toml` or `layout.toml` keys, or per-instance settings? Which, and
  their defaults.
- New skin schema fields? Then they are part of the format shared skins rely on
  — say how older skins without them behave.

## Behaviour

- Normal case: …
- Empty case: what the widget or page shows with nothing to show.
- Error case: what the user sees when the source fails — and which fallback is
  named.
- Offline case: does this work with no network, and is stale data marked?
- Several instances: what two copies of this widget with different settings do,
  and what they share.
- Idle cost: what runs when nothing changes (it should be nothing).

## Privacy and permissions

Does this read a file, reach the network, read location, the clipboard, the
Event Log or input activity, or launch anything? Then which permission gates
it, whether it is off by default, and what is redacted in logs.

## Guards

Anything that needs confirming before it happens: removing a widget instance or
a skin, overwriting an imported skin, clearing logs, changing the autostart
value, resetting settings, launching an app from an imported dock. Each needs a
guard, and a delete that cannot be undone needs to say so.

## Out of scope

What this explicitly does not include, so it doesn't grow.

## Done when

The checks that would convince you: a test asserting …, and this seen working
in the running app on a scratch `--data-dir` — on which background, at which
DPI, and with Task Manager showing what idle CPU.
```

## What `/feat` adds on its own

The ledger item and its four closing boxes, a DESIGN update in the same commit,
reuse of the existing crates rather than new ones, theme tokens and font roles
instead of hard-coded values, the gate, the running-app check, and the
`docs/CHANGELOG.md` / `docs/CHECKLIST.md` / README lines.
