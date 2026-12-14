# Template — ADR (append to `docs/DECISIONS.md`)

One record per decision that a later reader would otherwise have to guess at: a
new dependency, an external endpoint, a storage or pack format, a thread or
process structure, a platform restriction, a UI structure, a bundled asset.

Numbering continues from the last record in the file; read the file rather
than assuming a count. Status stays *Proposed* until the owner approves it,
then *Accepted*, then *Implemented M<n>* once code lands against it, or
*Superseded by ADR-0NN* — never silently edited.

---

```markdown
---

## ADR-0NN · <Short decision, in the file's voice>

**Status:** Proposed · **Milestone:** M<n> · **Date:** <YYYY-MM-DD>

**Context.** What forced the decision — the requirement, the constraint, the
thing that broke, or what an M0 spike measured. One short paragraph.

**Options.**

| Option | For | Against |
|---|---|---|
| **<chosen>** | … | … |
| <rejected> | … | … |

**Decision.** The option, with the version or crate pinned where that matters
(`ureq` blocking rather than `reqwest`, which pulls in an async runtime the host
does not have; `rhai` rather than `mlua`, because it is pure Rust and sandboxed
by default).

**Consequences.** What this costs: a dependency behind a Cargo feature, a
longer build, a Windows-only API that has to sit in `zenith-platform-win`, a
`cargo deny` exception, an external endpoint whose format can change without
notice, megabytes in the exe, work this now makes necessary elsewhere. Name the
ADRs it interacts with.
```

## Before writing one

- Check `cargo deny check` passes with the dependency (`deny.toml`), and prefer
  pure Rust. Check what its **default features** drag in.
- A dependency that drags in an async runtime needs a very good reason: there
  is no tokio in the host, and `deny.toml` bans it.
- A Windows-only crate means its calls live in `zenith-platform-win` behind an
  interface, so clippy still passes on Linux. Say so in Consequences.
- An external endpoint needs its validation and fallback written into the ADR,
  not left to the implementation.
- A spike's ADR records what was measured (RAM, CPU, what rendered, on which
  Windows build), not only what was chosen.
- Reference the ADR number from DESIGN and from the code comment that
  implements it.
