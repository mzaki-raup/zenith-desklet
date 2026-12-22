# Spec — System Providers

**Status:** built (FEAT-0023) · **Last updated:** 2026-12-18 · **Source:** docs/DESIGN.md §4.2, §7 · **ADR:** ADR-027
**Owner crates:** `zenith-providers` (what the figures mean), `zenith-platform-win` (`metrics`: the Windows calls), `zenith-core` (scheduler) · **Milestone:** M1

## 1. Purpose

The providers that read this PC: `cpu`, `memory`, `gpu`, `disks`, `diskio`,
`network`, `battery`, `audio` and `time`. Each publishes values to the bus
under the keys listed here; widgets and skins bind to those keys and never
call a provider. This spec is the list of keys — a skin depends on them, so
renaming one is a breaking change. Processes, uptime, Wi-Fi signal, public
IP and every network-fed provider are not here; they come with their widgets
(DESIGN §7).

## 2. User stories

- As a user, I want the figures on my desktop to match Task Manager, so that
  I can trust them.
- As a skin author, I want one documented name for each value, so that a
  skin I write works on every PC.
- As a user of a desktop PC, I want a battery widget to say "no battery"
  instead of showing an error.

## 3. Surfaces

None of its own. A debug build started with `ZENITH_DEBUG_PROVIDERS=1`
shows a panel with every value in place of the first clock, to compare with
Task Manager until the System Monitor widget exists.

## 4. Providers and their keys

A **Percent** is 0–1 (a text shows it ×100). Sizes are bytes, rates bytes
per second, as **Number**s: the `bytes` and `rate` formats
([elements.md](elements.md) §4.9) write them. A **Series** is the last 60
samples, oldest first.

### 4.1 `cpu`

Windows' `\Processor Information(*)\% Processor Utility` counter, the one
Task Manager shows. It can read past 100 on a processor running above its
base speed; it is shown as 100. At least 1 s between samples.

| Key | Type | Meaning |
|---|---|---|
| `cpu.total` | Percent | All cores together |
| `cpu.history` | Series | `cpu.total`, 0–1 |
| `cpu.cores` | Number | How many logical cores |
| `cpu.core.<n>` | Percent | Core `n`, from 0, ordered by processor group then number |

### 4.2 `memory`

`GlobalMemoryStatusEx`. Used is the total less what is available, which is
Task Manager's "In use" figure.

| Key | Type | Meaning |
|---|---|---|
| `memory.percent` | Percent | Used / total |
| `memory.used`, `memory.total`, `memory.available` | Number | Bytes of physical memory |

### 4.3 `gpu`

The adapter with the most memory of its own (DXGI; software adapters are
left out), and Windows' GPU counters for it. An engine's load is the sum
over the processes using it; the adapter's is its busiest engine's — what
Task Manager's GPU figure is. Runs on a worker: the engine counter has an
instance per process per engine.

| Key | Type | Meaning |
|---|---|---|
| `gpu.percent` | Percent | The busiest engine |
| `gpu.history` | Series | `gpu.percent` |
| `gpu.name` | Text | The adapter's name |
| `gpu.memory.used`, `gpu.memory.total` | Number | Bytes of dedicated memory (`\GPU Adapter Memory(*)\Dedicated Usage`; the total from DXGI) |
| `gpu.memory.percent` | Percent | Used / total; unavailable for an adapter with no memory of its own |

No temperature: Windows has no dependable unprivileged source (DESIGN §7).

### 4.4 `disks`

Every fixed or removable volume with a drive letter that answers
(`GetLogicalDrives`, `GetDriveTypeW`, `GetDiskFreeSpaceExW`). CD drives,
network drives and an empty card reader are left out. Runs on a worker, at
most every 5 s: a sleeping disk can keep the call waiting. `<l>` is the
drive letter in lower case.

| Key | Type | Meaning |
|---|---|---|
| `disks.letters` | Text | The letters present: `C D E` |
| `disks.<l>.percent` | Percent | Used / total |
| `disks.<l>.used`, `.free`, `.total` | Number | Bytes; free is what this user may use |
| `disks.<l>.label` | Text | The volume's label, empty if it has none |

A volume that goes away has its five values marked unavailable ("not
connected") once.

### 4.5 `diskio`

`\PhysicalDisk(_Total)\Disk Read Bytes/sec` and `Disk Write Bytes/sec`.

| Key | Type | Meaning |
|---|---|---|
| `diskio.read`, `diskio.write` | Number | Bytes per second, all physical disks |
| `diskio.read.history`, `diskio.write.history` | Series | The same, bytes per second |

### 4.6 `network`

`GetIfTable2`: the connected hardware adapters added together. Filter
drivers and virtual adapters are left out, so nothing is counted twice. A
rate is the change between two samples over the time between them; a
counter that goes back (an adapter reset or unplugged) or a clock set back
gives no rate for that sample rather than a wrong one.

| Key | Type | Meaning |
|---|---|---|
| `network.down`, `network.up` | Number | Bytes per second received and sent |
| `network.down.history`, `network.up.history` | Series | The same |
| `network.received`, `network.sent` | Number | Bytes since the provider started |
| `network.adapters` | Text | The adapters counted, by their Windows names |

Choosing one adapter is a parameter that arrives with the Network Monitor
widget's settings (M2).

### 4.7 `battery`

`GetSystemPowerStatus`, sampled when Windows reports a change and not on a
timer (§6).

| Key | Type | Meaning |
|---|---|---|
| `battery.percent` | Percent | Charge |
| `battery.state` | Text | `charging`, `plugged in` or `on battery` |
| `battery.seconds` | Number | Seconds left on battery; unavailable while plugged in or while Windows is still estimating |

### 4.8 `audio`

The default output device, through Core Audio. At least 50 ms between
samples, for a level meter; a widget showing only the volume asks for far
less.

| Key | Type | Meaning |
|---|---|---|
| `audio.volume` | Percent | The master volume |
| `audio.muted` | Number | 1 when muted, 0 when not |
| `audio.peak` | Percent | The peak level of what is playing now |
| `audio.state` | Text | `muted` when muted, else empty |

The provider also takes requests (`audio::Control`): wheel notches and a
mute toggle, kept until its next sample, done there on the sampling thread
and published with that sample ([widgets.md](widgets.md) §6). While the last
peak was above zero it is due at the interval asked for; otherwise no sooner
than 500 ms. After a wheel change it is due within 250 ms, to play the
sound that lets the new volume be heard.

### 4.9 `time`

| Key | Type | Meaning |
|---|---|---|
| `time.now` | Time | Now, with the local offset; ticks on the second |
| `time.second` | Number | The second of the local minute, 0–59, published with `time.now`: what the clock's Neon Ring face is a meter of (FEAT-0040) |

### 4.10 `calendar`

The month the local date is in. At least 60 s between samples; due just
past the next local midnight or after its interval, whichever is sooner.

| Key | Type | Meaning |
|---|---|---|
| `calendar.title` | Text | Month and year: `December 2026` |
| `calendar.weekday.<0–6>` | Text | The two-letter heads, from the first day of the week Windows gives |
| `calendar.day.<0–41>` | Text | The day number in that cell of a 6 × 7 grid; empty outside the month and for today |
| `calendar.today.<0–41>` | Text | Today's number in today's cell, empty elsewhere |

## 5. Data

Nothing is stored. Histories live in the provider and start empty at each
run.

## 6. Threads and idle cost

- The scheduler alone decides when a provider samples
  (`.claude/rules/threads-and-scheduling.md`). `disks` and `gpu` are
  blocking and run on the worker pool; the others are a call or two and run
  on the scheduler thread.
- **`battery` is event-driven.** The control window registers for
  `GUID_BATTERY_PERCENTAGE_REMAINING` and also takes
  `PBT_APMPOWERSTATUSCHANGE`; either pokes the provider
  (`Scheduler::poke`). After a good sample an event-driven provider
  (`Provider::event_driven`) is not due again until it is poked, a
  subscriber arrives or resumes, or everything is re-planned (resume, clock
  change). A fault is still retried with the usual backoff.
- `audio` is polled, because a peak level has no notification. Volume and
  mute do (`IAudioEndpointVolumeCallback`); it is not used: the Volume
  widget pokes the provider when it changes the volume itself, and a change
  made elsewhere shows at the next sample. The default device is asked for again every
  5 s and after any failed call.
- Performance counters are opened on the sampling thread at the first
  sample, which publishes nothing: a rate needs two readings.
- A provider nobody subscribes to is dropped, and its counters closed.

## 7. Permissions and privacy

None of these is a sensitive provider (DESIGN §6.5): no location, no file
contents, no network request. `network.adapters` holds adapter names, which
stay on this PC like every value.

## 8. Failure and offline behaviour

| Situation | What is published |
|---|---|
| No battery (a desktop PC) | The three `battery.*` values unavailable: "no battery" |
| No graphics adapter | Every `gpu.*` value unavailable: "no graphics adapter" |
| An adapter Windows keeps no counters for | `gpu.percent`, `gpu.history` and the memory figures unavailable, each with its reason; the name and total still shown |
| No connected adapter | Every `network.*` value unavailable: "no network connection" |
| No output device | The four `audio.*` values unavailable: "no audio device" |
| A Windows with no processor or disk counters | The provider's values unavailable from its second sample |
| A Windows call that fails | A fault: the scheduler marks the values unavailable and retries with backoff (DESIGN §3) |

Absent hardware is never an error and never logged as one.

## 9. Implementation notes

- No `sysinfo` (ADR-027). `zenith-platform-win::metrics` holds every Windows
  call and returns plain data; the providers take those functions as
  arguments, so `zenith-providers` builds and is tested on any platform
  with made-up readings.
- Counter paths are English names added with `PdhAddEnglishCounterW`, so
  they work on a Windows in any language.
- `apps/zenith/src/providers.rs` joins the two and is what the self-test
  samples: every provider twice, a second apart, failing if one errors or
  never publishes a key it promises.

## 10. Open questions

None.

## What is implemented (2026-12-18)

Everything above (`calendar`, `audio.state` and the audio requests with
FEAT-0024, 2026-12-19). Not yet: a per-adapter `network` parameter, volume
notifications, processes and uptime.
