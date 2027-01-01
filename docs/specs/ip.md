# The IP Addresses widget

**Status:** built (FEAT-0106), not yet looked at in the running app.
**Milestone:** M4, exit criterion 6.

## 1. Purpose

This PC's address on each of its networks, and the address the internet
sees it by. The first is Windows' to tell and costs nothing; the second
must be asked of a service, so it is off until the user says it may be.

## 2. User stories

- As a user, I see the IPv4 and IPv6 address of each connected adapter,
  and it is right again a moment after I plug in a cable or join a Wi-Fi.
- As a user, I see my public address only after I switched it on, and I
  can switch it off again and it is gone.
- As a user with a VPN, I choose whether its adapter is listed too.

## 3. Surfaces

The widget **IP Addresses** (`zenith-nova/ip-addresses`), 480 × 190, at
least 300 × 130. Not on a new desktop.

| Setting | Key | At first | |
|---|---|---|---|
| Icon, Icon Colour, Title, Title Text | `icons`, `icon_color`, `show_title`, `title` | on, accent, on, "IP Addresses" | The heading, as every widget's |
| Adapters | `adapters` | Hardware Only | Hardware Only: Ethernet and Wi-Fi, as the Network widget counts them. All Connected: the virtual ones too (a VPN, WSL, Hyper-V). The owner, 2027-01-01 |
| IPv6 | `ipv6` | on | The IPv6 column |
| Public IP Address | `public` | on | The line under the table |
| Cards, Widget Corner, Corner Outline, Corner Reflection, Halo on Transparent | | | As every widget's |

- **The table:** Adapter, IPv4, IPv6, a row for each connected adapter
  that has an address, from A to Z. The loopback is never listed. An
  adapter without one of the two has an empty cell. The first rows that
  fit are shown.
- **IPv6:** of several addresses the first that is not link-local; a
  link-local one (`fe80::…`) only when there is no other. The column is
  wide enough for the longest address.
- **The public line:** "Public" and the address, or **Off in Data &
  Privacy** until *Look Up My Public IP Address* is on there
  ([location.md](location.md) §3), or `--` while the service cannot be
  reached.
- **Empty state:** no adapter connected — the header alone.

## 4. The sources

### 4.1 `ip`

| Key | Type | |
|---|---|---|
| `ip.local` | Table | `name`, `ipv4`, `ipv6` (texts) of the connected hardware adapters with an address |
| `ip.local.all` | Table | The same of every connected adapter |

From `GetAdaptersAddresses` through `zenith-platform-win`
(`metrics::ip_adapters`). Only addresses Windows has finished checking
(`IpDadStatePreferred`) are taken. Hardware is what `GetIfTable2` marks as
a hardware interface that is not a filter, matched by the adapter's LUID.

**Not polled.** The provider is event-driven: sampled when a widget
subscribes or comes back, when everything is re-planned (resume, a clock
change), and when Windows says an address came, went or changed
(`NotifyUnicastIpAddressChange`, registered once with the control
window). Windows tells of every address of every adapter on a thread of
its own; they are folded into one message to the UI thread
(`AppEvent::NetworkChanged`), which pokes `ip` and `public_ip`.

### 4.2 `public_ip`

| Key | Type | |
|---|---|---|
| `public_ip.address` | Text | The address; unavailable while it is off or not known |
| `public_ip.shown` | Text | The address, or "Off in Data & Privacy": what a widget shows |

A sensitive provider: a skin other than the built-in one must declare it
and be approved ([scripts-and-permissions.md](scripts-and-permissions.md)).

- **Who is asked:** GeoJS, `https://get.geojs.io/v1/ip.json` (ADR-060),
  through the fetcher ([network.md](network.md)), as the service
  `public_ip`, "Public IP Address" on Data & Privacy. No redirect is
  followed and 4 KiB at most is read.
- **Off until enabled:** while `[privacy] public_ip` is false nothing is
  sent, and what was known is forgotten. The switch is looked at again the
  moment it changes.
- **The answer is checked:** it must be JSON with a text `ip` that reads
  as an IPv4 or IPv6 address; it is shown as that address is written, never
  as the service wrote it. Anything else is a fault: the values are
  unavailable and the scheduler tries again with its backoff.
- **How often:** every 30 minutes, never more often than every 5, and
  when an address of this PC changes. An answer less than a minute old is
  given again rather than asked for, so a network that comes and goes asks
  the service once a minute at most.
- **An own endpoint** (DESIGN §7 said "user-configurable"): not built;
  the owner, 2027-01-01: "Not now".

## 5. Threads and idle cost

`ip` is read inline on the scheduler thread (one call, no network).
`public_ip` blocks, so it runs on the worker pool with the fetcher's
10 s limit. Neither has a thread of its own, and neither is sampled while
nothing changes: the widget draws when a value is another.

## 6. Security and privacy

- The public address is kept in memory only: not in the config, not in a
  cache file.
- It never reaches a log: the provider logs nothing of its own, `fetch.log`
  names the host alone, a fault's sentence holds no address, and with
  `redact` on a public address in any log line is masked (DESIGN §12.4).
- Local addresses are private ranges or this PC's own; they are shown on
  the widget and not logged either.

## 7. Tests

- The hardware adapters are one table and all of them another, from A to
  Z; Windows not answering is a fault.
- Only an address is taken from an answer: markup after it, a number, a
  missing field and plain text are refused.
- Switched off nothing is asked and the widget says so; switched on it is
  asked once within a minute; off again the address is forgotten.
- A switched-off service and a switched-off network are faults that name
  no address.
- The adapters Windows has each have a name and an address
  (`zenith-platform-win`, on this PC).
- Golden images: the widget as it is at first, with every adapter, and
  without IPv6 and the public line, at three scales.

## 8. Open

- Not looked at in the running app: a cable pulled, a Wi-Fi joined, the
  public address switched on and off.
- Only the first IPv4 and one IPv6 address of an adapter are shown.
