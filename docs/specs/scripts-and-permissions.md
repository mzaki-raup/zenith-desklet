# Scripts and permissions

**Item:** FEAT-0047 · **Milestone:** M3 · **Design:** DESIGN §6.5 ·
**Rules:** `.claude/rules/security.md`, `threads-and-scheduling.md`

## 1. Purpose

A skin can bring a data source of its own: a small script that the
scheduler samples like any provider and that publishes values to the bus. A
skin can also ask for things Zenith does not give unasked: a sensitive
provider, or a host on the network. This spec says what a script can and
cannot do, what a skin must declare, and how the user allows it.

Every skin but Zenith Nova is untrusted, one the user wrote by hand included
(owner, 2026-12-25): Zenith cannot tell a folder the user wrote from one
unzipped from the internet.

## 2. User stories

- As a skin author I write `scripts/uptime.rhai`, name it in `skin.toml`,
  and bind a text element to the value it publishes.
- As a user I add a widget from a skin I downloaded. It shows "needs your
  approval" where its data would be; I open Settings → Skins, read what the
  skin asks for, tick what I accept, and the widget fills in.
- As a user I am not hurt by a bad script: one that loops forever is
  stopped, its widget shows a mark, and every other widget keeps updating.

## 3. Surfaces

- `skin.toml`: `[[provider]]` and `[permissions]` (§5).
- `scripts/*.rhai` in a skin's folder.
- Settings → Skins: a **Permissions** action on a skin's row opens what it
  asks for, each ask with a checkbox, off until ticked (owner, 2026-12-25).
- A tray notification, once a run for each skin, when a skin with a widget
  on the desktop is waiting for an approval.
- A widget whose script was stopped carries the `!` mark hot reload uses,
  with the reason in `logs/skin.log`.
- The import dialog (FEAT-0048) will show the same list before extraction.

## 4. Behaviour

### 4.1 A scripted provider

`skin.toml` names each one:

```toml
[[provider]]
id       = "uptime"               # a-z, 0-9, '-', 1 to 32 characters
script   = "scripts/uptime.rhai"  # inside this skin, a regular file, 64 KiB at most
interval = "5s"                   # the shortest it may be sampled; 1s at least
```

A widget asks for it by `[[source]] type = "<skin id>/<id>"`, the way a
layout names another skin's widget type. The keys it publishes are
`<skin id>.<id>.<name>`; a script cannot publish under any other prefix, so
it cannot overwrite `cpu.total` or another skin's values.

The script is the body of one sample: it is run each time, and its last
expression is a map of name → value. An element shows seconds with the
`{:duration}` format the built-in widgets use, so a script formats nothing
itself:

```rhai
state.samples = (state.samples ?? 0) + 1;
#{ seconds: uptime_seconds(), samples: state.samples }
```

A number becomes `Value::Number`, a string `Value::Text` (4 KiB at most), a
bool the number 1 or 0, an array of numbers `Value::Series` (512 at most),
an array of maps `Value::Table` (each map a row; elements.md §4.13),
`()` `Value::Unavailable("no value")`. `percent(x)` makes a `Value::Percent`
kept inside 0–1. A map holds 32 names at most; a name is `a-z`, `0-9`, `_`,
`.`, 48 characters at most. Anything else in the map is an error of that
sample.

The map `state` is kept from one sample to the next and is gone at a
restart or a reload; every other variable is new at each sample. (A Rhai
function cannot see a variable outside itself, so state cannot live in
top-level `let`s beside a `fn sample()`.) There is no `restore` from the
last run in this item.

The provider is **blocking**: the scheduler runs it on the worker pool, never
inline and never on the UI thread, shared by `(type, params)` like any other.

### 4.2 What a script can call

Rhai's own language and its string, array, map and maths packages, and:

| Function | Gives |
|---|---|
| `now()` | Seconds since 1970-01-01 UTC, a float |
| `uptime_seconds()` | Seconds since Windows started |
| `percent(x)` | A percent value, 0–1 |
| `value(key)` | The bus's current value of a key the skin may read (§4.4): a number, string, array or `()` |
| `read_asset(path)` | The text of a file under this skin's `assets/`, 256 KiB at most |
| `http_get(url)` | The body of an HTTPS GET as text (§4.5) |
| `log(text)` | One line in `logs/skin.log`, 200 characters, 10 a minute for each script |

There is nothing else: no `import`, no `eval`, no file write, no process, no
registry, no clipboard, no environment variable. A review that finds a way
to any of them is a must-fix.

`read_asset` takes a relative path with `/`; `..`, a leading `/` or `\`, a
drive letter, a device name and a link are refused, and what it opens must
be a regular file under `skins/<id>/assets/`.

### 4.3 The limits

| Limit | Number | Why this number |
|---|---|---|
| Operations in one sample | 50 000 | A few ms of work; a real sample needs hundreds |
| Call depth | 32 | Recursion a formatter needs, not a stack overflow |
| Expression depth | 64 | Rhai's parser guard |
| String size | 16 KiB | Also the largest `http_get` body a script gets; longer is cut |
| Array size | 4 096 entries | Enforced by Rhai where an array is made or pushed to |
| `state` between samples | 256 KiB | Counted by Zenith after every sample; past it `state` is emptied and the sample is an error |
| Variables | 256 | The same |
| Wall time of one sample | 250 ms; 10 s from its first `http_get`, whatever it fetches after | The scheduler's 2 s local and 10 s network timeouts (DESIGN §3) with room |
| Script file | 64 KiB | |

**Memory is bounded, not capped** (owner, 2026-12-25). Rhai checks the size
of a value where it is made; it does not check a map as it gains a key, which
a test of this item found. So there is no total cap inside one sample: the
operations and the string limit bound it, to about 100 MB for a moment in the
worst script we could write, freed when the sample ends. What a script keeps
is capped by the `state` limit above. A true cap would need a counting
allocator for the whole exe; that was offered and not chosen.

Hitting a limit, a script error or a panic inside the engine stops **that
sample**: the provider's keys go `Unavailable("script stopped: <reason>")`,
the widget is marked, one `skin` log line names the skin, the script and
the line, and the scheduler's backoff (5 s, 30 s, 2 min, 10 min) decides
when it is tried again. A script that does not compile is the same, without
the retries until the file changes (hot reload re-reads it).

### 4.4 Permissions

```toml
[permissions]
network  = ["api.example.com"]     # hosts http_get may reach; exact names, no wildcards
location = true                    # each sensitive provider by name
eventlog = false
providers = ["cpu", "memory"]      # built-in keys a script may read with value()
```

- A **sensitive provider** (`location`, `eventlog`, `public_ip`,
  `clipboard`, `input_activity`, `file_tail`, `folder_tail`) in a
  `[[source]]` must be declared `true` here **and** approved by the user.
  Until both, its values are `Unavailable("needs your approval")` or
  `Unavailable("not declared in skin.toml")`.
- A **network host** must be listed **and** approved.
- **Scripts** themselves need approval: a skin with any `[[provider]]` shows
  "Run its scripts" as an ask. Until ticked no script of that skin is
  compiled or run.
- `value(key)` reads only keys of providers listed in `providers`; a
  sensitive one there also needs its own approval. Reading the bus needs no
  approval of its own for the plain system providers, since any widget file
  can already bind them.

Approvals are kept in `ZenithDeskletData/approvals.toml`, by skin id:

```toml
[skin.night-sky]
scripts   = true
network   = ["api.example.com"]
providers = ["location"]
```

What a skin has is what is **both asked now and approved**. So an ask a
skin adds later (an update, a hand edit) starts unapproved, what was
approved and is still asked stays, and an approval for something no longer
asked gives nothing. No hash of the asks is kept: the rule above does what
one would. A changed script file keeps its skin's approval, or hot reload
would ask again at every save. Deleting a skin removes its entry. Zenith
Nova asks for nothing and is never listed. The file is the app's, not a
skin's, so a skin cannot ship its own approvals and an export never carries
them.

### 4.5 `http_get`

Built in this item (owner, 2026-12-25): the rules. Not built: the fetch,
which arrives in M4 with the HTTP client (ADR-006).

- The URL must parse, be `https`, have no user or password part, use port
  443 or none, and its host must equal a listed and approved host, compared
  in lower case. An IP address is refused unless listed as such.
- A refused URL is a script error of that sample, naming the host.
- An allowed URL answers the error "the network arrives in milestone M4"
  until the client exists. Behind it is a trait (`Fetch`) the host hands
  the sandbox; M4 gives it the real one, with the 10 s timeout, the 64 KiB
  body limit, no redirects to another host, and the `fetch` log category.

### 4.6 Hot reload

A change to a `scripts/*.rhai` file or to `skin.toml` re-reads the skin
(FEAT-0046): running scripted providers of that skin are stopped and
started from the new files. A changed ask goes through §4.4.

## 5. Data

| File | Holds |
|---|---|
| `skins/<id>/skin.toml` | `[[provider]]`, `[permissions]` |
| `skins/<id>/scripts/*.rhai` | The scripts |
| `approvals.toml` | What the user allowed, by skin; and under `[log_sources]` the logs they chose for a Log Scroller ([log-scroller.md](log-scroller.md) §5) |

`approvals.toml` is written by the save thread, newest only, and read at
start. A file that does not read approves nothing and says so in a notice;
it is not written over until the user answers again.

## 6. Threads and idle cost

A script runs on a worker-pool thread, inside `catch_unwind`, and never
more than one sample of a provider at a time. Each scripted provider keeps
its own engine and compiled script, built on the worker at its first
sample, so start-up pays nothing for skins with no widget on the desktop.
A skin with no `[[provider]]` costs nothing. The UI thread never compiles
or runs a script.

## 7. Permissions and privacy

This is that section. In addition: a script's `log` lines go through the
log's redaction; nothing a script returns is written anywhere but the bus
and, like every value, `session/values.bin`.

## 8. Failure

- A script error, a limit or a refusal: §4.3. Never a panic of the host,
  never a stuck scheduler.
- `approvals.toml` unreadable: §5.
- A `[[provider]]` naming a file that is missing, too large, not a regular
  file or outside the skin: an error of `skin.toml` by line; the skin's
  widgets that do not use it still load.

## 9. Implementation notes

- New dependency `rhai` (ADR-036), in `zenith-skin` only: `sync`, since the
  engine crosses to a worker thread; modules (`import`) and `eval` switched
  off; the `unchecked` feature **never**, as it removes the limits. The
  exact feature list is the ADR's. `cargo deny` must pass.
- `zenith-skin::script`: the sandbox — `Script::compile(text, host)` and
  `Script::sample(&mut self) -> Result<Vec<(String, Value)>, ScriptError>`.
  `ScriptHost` gives `now`, `uptime_seconds`, `value`, `read_asset`,
  `http_get` and `log`; `check_url` and `read_asset` hold the rules of
  §4.5 and §4.2. The crate stays free of Windows code.
- `zenith-skin::approvals`: the file, the hash, `allowed(skin, ask)`.
- The host (`apps/zenith`) wraps a `Script` in a `Provider`, registers it
  under `<skin>/<id>`, and answers Settings' asks.
- The pipe: a skin's asks and their state in `SkinInfo`; `SkinAsk::Approve`.

## 10. Open questions

1. Should approving "Run its scripts" be one tick for a skin, as written, or
   one for each script?
2. Should a stopped script be retried with the scheduler's backoff, as
   written, or stay stopped until the file changes or the user asks?

## What is implemented

All of it but the fetch (2026-12-26, FEAT-0047):

- **The sandbox** (`zenith-skin`, `script.rs`): a script compiled and run
  under the limits of §4.3, the host functions of §4.2, `state` kept between
  samples and capped. Each limit has a test with a script written to hit it.
- **The manifest** (`load.rs`, `folder.rs`): `[[provider]]` and
  `[permissions]` read and checked by line; a skin's scripts read with the
  size check; a `[[source]]` may ask for a script of its own skin only.
- **Approvals** (`approvals.rs`, the host): `approvals.toml` read at start
  and written by the save thread; nothing of a skin is compiled or run until
  its scripts are approved; a host or a sensitive provider is given only when
  both asked for and approved; deleting a skin removes its entry.
- **The scripted provider** (`apps/zenith`, `scripts.rs`): sampled by the
  scheduler on the worker pool, publishing only under `<skin id>.<id>.`. A
  stopped script is a failed sample: its values show as unavailable, the
  reason is one `skin` log line, and the scheduler retries it with its
  backoff. There is no mark on the widget besides "unavailable".
- **Settings → Skins:** a Permissions button for each skin that asks for
  something, "Needs Approval" beside one that has not been given all it asks
  for, and a dialog with a checkbox for each ask. A tray notification says
  when a skin on the desktop is waiting.
- **Hot reload:** a changed script or `skin.toml` starts that skin's
  scripted providers again.

Not built: `http_get`'s fetch. Its rules are checked (HTTPS, a host both
listed and approved), and then it answers "the network arrives in milestone
M4" (§4.5).
