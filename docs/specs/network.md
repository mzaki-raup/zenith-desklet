# Spec — The Network: One Fetcher, One Switch

**Status:** built (FEAT-0101) · **Last updated:** 2026-12-31 · **Source:** docs/DESIGN.md §3, §6.5, §12.1 · **ADR:** ADR-006
**Owner crates:** `zenith-providers` (`net`), `apps/zenith` · **Milestone:** M4

## 1. Purpose

Everything Zenith asks of the internet goes through one piece of code, so
the rules are kept in one place: HTTPS only, a time limit, a size limit, a
switch that turns all of it off, and a log line for each request. Weather,
Prayer Times, feeds, the public IP, the update check and a skin's
`http_get` all use it. It asks nothing by itself: it has no schedule, no
cache and no retry of its own.

## 2. User stories

- As a user, I switch Network off and know nothing leaves my PC.
- As a user, I open `fetch.log` and see which host was asked, when, and
  what came of it, without my place or a private address in it.
- As a skin author, my script's `http_get` fetches from the hosts the user
  approved, and from nowhere else.

## 3. Surfaces

None of its own. The Network switch is on Settings → Data & Privacy
([location.md](location.md) §3) and is `[privacy] allow_network` in
`config.toml`, followed while Zenith runs (hot reload). A widget whose
source could not be asked says so, as for any failed source.

## 4. The fetcher

`zenith_providers::net::Net`, made once by the host and shared.

### 4.1 A request

| Field | Meaning | Default |
|---|---|---|
| `who` | Who asks, for the log: a provider's or a script's name | — |
| `url` | An `https://` address | — |
| `max_bytes` | The largest answer taken | 1 MiB |
| `redirects` | How many redirects are followed | 3 |
| `timeout` | Connecting, sending and reading together | 10 s |

Only `GET`. The User-Agent is `ZenithDesklet/<version>`. No cookies are
kept and none are sent.

### 4.2 What it refuses

In this order, each with its own error:

1. Network is switched off: nothing is resolved, connected or sent.
2. The asker is a service switched off in Data & Privacy (`[privacy] off`,
   [location.md](location.md) §4.4): the same.
3. The request was cancelled.
4. The address is not `https://`.
5. The answer is longer than `max_bytes`: reading stops there and the part
   read is thrown away. A cut answer is never handed on as if it were whole.
6. The time is up.

The fetcher keeps the last request of each asker (the host, when, and
what came of it; 32 askers at most, in memory only) for the Services
table of Data & Privacy.

A redirect to an `http://` address is refused by the client. A status that
is not a success is not an error of the fetcher: the caller gets the status
and the body and decides.

### 4.3 Cancel

A `Cancel` is a flag its clones share. It is looked at before the request
goes out and between every 8 KiB of the answer, so a download stops within
one read; a request waiting for the server's first byte ends with its
timeout.

### 4.4 A script's `http_get`

[scripts-and-permissions.md](scripts-and-permissions.md) §4.5 holds the
rules checked first (HTTPS, port 443, a host both listed and approved).
Then: 64 KiB at most, no redirect followed (a redirect could lead to a host
that was not approved; the script gets "the server answered 302"), 10 s,
and only a 2xx answer is handed to the script, as text.

## 5. Data

`config.toml`:

```toml
[privacy]
allow_network = true     # false: nothing is sent, by anything
```

Nothing is stored. A cache is its user's (`cache/weather/`, `cache/prayer/`).

## 6. Threads and idle cost

A fetch blocks the thread that calls it, which is always a worker of the
scheduler's pool or a thread of its caller's own, never the UI thread and
never the scheduler thread. No thread of its own, no timer: at rest it
costs nothing. No async runtime (ADR-003).

A failed fetch is not tried again here. The provider reports the failure,
and the scheduler's backoff (5 s, 30 s, 2 min, 10 min) is the retry, then
the next scheduled sample.

## 7. Permissions and privacy

- TLS is Windows' own, with Windows' certificate store (ADR-006).
- `fetch.log` has one line a request: who asked, the **host alone**, the
  status, the bytes and the time. Never the path or the query, which can
  hold coordinates or a feed's private token. With `redact` on, the line is
  masked like any other (DESIGN §12.4).
- A proxy is used only if the environment names one.

## 8. Failure and offline behaviour

Every failure is an error value with a plain sentence, and one `fetch` line
at `warn`, which `error.log` gets too. The caller shows its widget's
"unavailable" or stale state; the fetcher shows nothing itself.

## 9. Implementation notes

- `crates/zenith-providers/src/net.rs`. `ureq` 3 with `native-tls` on
  Windows only; on another system the crate still builds, without TLS, so
  the platform-neutral crates stay buildable there.
- The log category `fetch` in `zenith-log`.
- Tests use a server of their own on `127.0.0.1`, reached through a
  constructor that exists only in tests; no test asks an outside service.

## 10. Open questions

1. An approved host whose name resolves to an address in the user's own
   network is fetched like any other. The user approved the name; whether
   private addresses should be refused for scripts is the owner's call.

## What is implemented (2026-12-31)

The fetcher, the switch in `config.toml`, the `fetch` log and `http_get`.
Checked by tests against a local server, and once by hand from a scratch
program: a real HTTPS request answered, an expired certificate was refused
and an `http://` address was refused. Not checked: a request in the
running app, which the first network widget (Weather) brings.
