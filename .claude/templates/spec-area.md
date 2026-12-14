# Template — area spec (`docs/specs/<area>.md`)

`docs/DESIGN.md` is the design for the whole app. When an area is about to be
built and its DESIGN section is not enough to work from — the dock, the Log
Scroller, the supervisor, the updater, the settings app, a large widget —
copy this into `docs/specs/<area>.md`, fill it in, and commit it **before** the
code. The spec then refines DESIGN for that area; DESIGN's section gets a
one-line pointer to it. If the implementation later forces a design change,
change this file in the same commit.

Keep the numbered-section shape so specs stay comparable, and add a dated
addendum section for later work rather than rewriting history.

---

```markdown
# Spec — <Display Name>

**Status:** draft · **Last updated:** <YYYY-MM-DD> · **Source:** docs/DESIGN.md §<n> · **ADR:** <ADR-0NN, if any>
**Owner crates:** `zenith-<…>` · **Milestone:** M<n>

## 1. Purpose

What this area is for, in two or three sentences, and what it is explicitly
not for — point at the non-goals in `docs/PROPOSAL.md` rather than restating
them.

## 2. User stories

- As a <desktop customiser / power user / skin author>, I want <…> so that <…>.

## 3. Surfaces

The widget(s), the dock, the settings page(s) or the tray items this area
owns: what each shows and what the user can do there. Name the shared
elements and controls reused rather than describing new ones — and if a new
shared one is needed, say so here, because that is a decision.

## 4. <Domain sections>

One per piece of the area — the providers and their keys, the elements, the
interaction, the settings per instance. What each does, and what it refuses to
do.

## 5. Data

Which `config.toml` and `layout.toml` keys and per-instance settings this area
owns, their defaults, what it stores under `cache/`, and the format version
that changes if they change.

## 6. Threads and idle cost

What the scheduler runs and how often, what is event-driven, what goes on a
worker thread, what crosses into the UI thread, and what runs when nothing
changes (should be nothing).

## 7. Permissions and privacy

What it reads or sends, which permission gates it, its default (on or off),
and what is redacted in logs.

## 8. Failure and offline behaviour

What the user sees when the source fails, the network is down, the response is
malformed, the file is missing or the font isn't installed. Each fallback is
named in the UI, not silent. What is logged, in which category.

## 9. Implementation notes

The crates this area lives in and reuses, the files it owns, the Windows APIs
it calls (in `zenith-platform-win`), and the dependencies it adds — each with
its ADR number.

## 10. Open questions

Numbered, so they can be answered in place later.

## What is implemented (<YYYY-MM-DD>)

The honest state: what works, what is stubbed, what was verified in the running
app (which background, which DPI, which monitor) and what could not be verified
on this machine.
```
