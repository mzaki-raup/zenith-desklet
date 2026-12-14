# Git rules

The repository exists (2026-12-14): `origin` fetches from Forgejo and pushes to
both forges. Commit, branch and push only when the owner asks.

- Commit as the repository owner. Do not change the local git identity.
- **Conventional Commits**: `feat:`, `fix:`, `perf:`, `security:`, `docs:`,
  `chore:`, `refactor:`, `test:`, `ci:`, `style:`, `build:`. Add `!` or a
  `BREAKING CHANGE:` footer for a major bump. A change to anything a user sees
  is `feat:` or `fix:`, however cosmetic — `docs`, `chore`, `style` and the
  like don't appear in release notes.
- Never `--no-verify`, never `--no-gpg-sign`.
- Reference the ledger item in the footer, so history maps back to
  `docs/TASKS.md`:

```
fix(zenith-core): don't mark a widget dirty when a value moves inside its epsilon

Refs: BUG-0003
```

- One commit per item in a `/dev-task` batch, on one branch
  (`batch/v0.0.1`, after the task version), so the batch gets one CI run and
  one merge. A milestone gets its own branch instead: `feat/m<n>-<slug>`.
- Gate commands must have their exit code checked, not their output eyeballed:

```bash
cargo clippy --workspace --all-targets --locked -- -D warnings >/dev/null 2>&1 && git commit
```

- Before committing a merge, a conflict-marker grep over `docs/CHANGELOG.md`
  must print nothing:

```bash
grep -nE '^(<<<<<<<|=======|>>>>>>>)' docs/CHANGELOG.md
```

## Branch flow

1. Work on a branch.
2. Push it.
3. Wait for CI to go green.
4. Merge into `main` and push.

Never merge while CI is red.

## Remotes

Decided (ADR-017): the same setup as OmniToaster. `origin` is the owner's
Forgejo instance and holds version authority; its release workflow owns
`main` and publishes every release. GitHub is a public mirror, fast-forwarded
by the release job and a push-to-mirror script; changes made on GitHub come
back fast-forward only. Forgejo's runner is this machine, so every
whole-workspace build in CI is `-j 4`, and no local cargo command runs while a
CI job does.

Both repositories exist, created by the owner:

| | URL |
|---|---|
| Forgejo (`origin` fetch and push) | `https://git.zacx.net/owner/zenith-desklet` |
| GitHub mirror (second push URL on `origin`) | `https://github.com/mzaki-raup/zenith-desklet` |

A plain `git push origin <branch>` updates both forges; tags reach GitHub only
through `scripts/push-to-mirror.ps1` in the Forgejo release job. Changes made on
GitHub come back with `scripts/sync-from-github.ps1`. Never set a Forgejo push
mirror while GitHub is writable — the two would fight. The workflows, secrets
and setup are in
[docs/specs/ci-cd-and-releases.md](../../docs/specs/ci-cd-and-releases.md).

If git reports "dubious ownership" for this folder, the owner adds it to
`safe.directory`; an agent never changes global git config.
