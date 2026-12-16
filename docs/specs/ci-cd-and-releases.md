# Spec — CI/CD and Releases

**Status:** draft · **Last updated:** 2026-12-14 · **Source:** docs/DESIGN.md §10 · **ADR:** ADR-017
**Owner crates:** none (workflows and `scripts/`); the updater that reads the releases is M4 · **Milestone:** M0 (CI), M5 (releases)

## 1. Purpose

The gate in [.claude/rules/testing.md](../../.claude/rules/testing.md) runs on
both forges for every push, and once releases are switched on, every
release-worthy merge to `main` publishes a signed, verified release. The shape
is OmniToaster's, which has run it for dozens of releases; the lessons it paid
for are kept in the comments of each script.

Not in scope: code signing (no certificate, ADR-017), an installer, a store
listing.

## 2. User stories

- As the owner, I push a branch and Forgejo tells me whether it passes the
  gate, so I never merge red. GitHub gives the same verdict on a pull request
  and after the merge to `main`.
- As the owner, I merge to `main` and a release appears on both forges without
  my tagging or numbering anything.
- As a user, I download from either forge and the copy updates from the forge
  it came from, and refuses anything not signed by the project's key.

## 3. The two forges

| Remote | Address | Is | Owns |
|---|---|---|---|
| `origin` (fetch, push) | `https://git.zacx.net/owner/zenith-desklet` | Forgejo, authoritative | The version number, `main`, every published release |
| `origin` (second push URL) | `https://github.com/mzaki-raup/zenith-desklet` | Public mirror | Nothing. Fast-forwarded from Forgejo |

GitHub is a second **push URL** on `origin`, so `git push origin <branch>`
updates both forges. A plain push never carries tags, so releases reach GitHub
only through `scripts/push-to-mirror.ps1`, the last step of the Forgejo release.
Changes made on GitHub come back with `scripts/sync-from-github.ps1`
(fast-forward only). Never set a Forgejo push mirror while GitHub is writable:
the two would fight.

## 4. Workflows

| File | Runs on | Trigger | Does |
|---|---|---|---|
| `.forgejo/workflows/ci.yml` | The owner's machine (Forgejo runner) | Push to any branch except `main`/`beta`, pull requests | Script parse, planner tests (Pester), conflict markers, then the gate: fmt, clippy `-D warnings`, tests, `cargo deny`, release build, `scripts/smoke-test.ps1`, `scripts/present-probe.ps1` (reports only), `scripts/perf-smoke.ps1` |
| `.forgejo/workflows/release.yml` | The owner's machine | Push to `main` or `beta` | Plans the version; if one is due **and releases are on**, re-runs the gate, bumps and tags, builds, signs, publishes, verifies as a user would, hands the tag to GitHub |
| `.github/workflows/ci.yml` | GitHub-hosted Windows | Push to `main`/`beta`, pull requests | The same gate, for the public badge and for contributors |
| `.github/workflows/release.yml` | GitHub-hosted Windows | A `v*` tag (pushed or dispatched by the mirror script) | Builds the tag Forgejo made, signs, publishes, verifies. Never computes a version |

Rules that hold for all four:

- **The cargo steps are skipped until `Cargo.toml` exists** (M0). Until then CI
  checks only that the scripts parse and the planner tests pass, so pushes of
  documentation stay green.
- **The Forgejo workflows use no published actions.** The runner cannot fetch
  them (forgejo#2809) and has no Node; checkout is done by hand with the job
  token sent as a header, never written into `.git/config`.
- **The GitHub workflows are guarded** with
  `if: github.server_url == 'https://github.com'`, because Forgejo Actions also
  reads `.github/workflows/`.
- **`-j 4` on the owner's machine**, and `CARGO_HOME`/`CARGO_TARGET_DIR` under
  `C:\zd-ci\`, apart from OmniToaster's `C:\ot-ci\`. No local cargo command
  runs while a job does.
- **`release.yml` owns `main`.** The single runner empties its working copy on
  entry, so `ci.yml` does not run on `main`; `release.yml` re-runs the gate
  before it publishes anything.

## 5. The release switch

**Releases are off until the owner turns them on.** The Forgejo release plan
publishes nothing unless the repository variable `ZENITH_RELEASES` is `on`, and
says so in a notice on the run. The GitHub release only ever builds a tag that
Forgejo made, so it needs no switch of its own.

Turn it on only when all of these hold, or the first release fails part-way:

1. `ZenithDesklet.exe --version` and `--self-test` exist (FEAT-0004, M0).
2. `THIRD_PARTY_NOTICES.md` is generated and committed
   (`pwsh -File scripts/make-notices.ps1`, needs cargo-about).
3. The updater embeds its update source (M4, DESIGN §10).
   `scripts/verify-release.ps1` refuses an exe without the marker, and it runs
   **after** the release is published, so a release made before M4 would be
   published and then fail its verification.
4. `keys/minisign.pub` is committed and `ZENITH_MINISIGN_KEY` is set on both
   forges (§8).

ROADMAP puts the first release in M5. Turning releases on earlier is the
owner's decision, and requires the four conditions above.

## 6. The release asset contract

The updater reads these exact names, so renaming one breaks every installed
copy (DESIGN §10).

| Asset | What |
|---|---|
| `ZenithDesklet.exe` | The bare executable, downloaded by the updater |
| `ZenithDesklet-<version>-windows-x64.zip` | Manual install or update: the exe, `README.txt`, `LICENSE`, `THIRD_PARTY_NOTICES.md`, `licences/fonts/` and the notes |
| `latest.json` | The manifest: version, channel, tag, notes URL, minimum version that can update in place, data schema, and each asset's URL, size and SHA-256 |
| `latest.json.minisig` | The minisign (Ed25519) signature of `latest.json` |
| `SHA256SUMS.txt` | Every other asset's SHA-256, in `sha256sum` layout |
| `CHANGELOG-<version>.md` | The release notes, also the release body |

Each forge builds its own release. `scripts/build-and-package.ps1` sets
`ZENITH_RELEASE_REPO` to the forge's repository URL before it builds, the
updater bakes it in with the marker `[zenith-update-source=<url>]`, and
`latest.json`'s links point at the same forge. The two releases of one version
are two different exes, with different hashes and manifests, both verified by
the same public key.

## 7. Versioning and notes

`scripts/next-release.ps1` reads the commit subjects since the last `v*` tag:

| Commit | Bump |
|---|---|
| `feat!:` or a `BREAKING CHANGE:` footer | major |
| `feat:` (or a plain "Add …", "Implement …") | minor |
| `fix:`, `perf:`, `security:` (or "Fix …", or anything unrecognised) | patch |
| `docs:`, `chore:`, `refactor:`, `test:`, `ci:`, `style:`, `build:` | none |

- The first release is `0.1.0`. A `release: X.Y.Z` trailer in a commit body
  forces a version (used for `1.0.0` at the end of M5).
- A push to `beta` publishes `vX.Y.Z-beta.N` as a pre-release.
- The version lives once, in `[workspace.package]` of the root `Cargo.toml`;
  `scripts/update-version.ps1` moves it and every member's `Cargo.lock` entry,
  then commits `chore(release): vX.Y.Z [skip ci]` and tags it.
- **`docs/CHANGELOG.md`'s Unreleased lines are replaced at each release** by
  the notes generated from the commit subjects. The hand-written lines are the
  record between releases, not the release notes. Write commit subjects to be
  read by users.
- A tag that no branch carries stops the plan; a version commit that did not
  reach `main` stops the publish. Both guards come from a real incident in
  OmniToaster.

## 8. Secrets and variables

The setup steps are in §9. Names are fixed: the workflows read exactly these.

| Name | Kind | Where | Needed for | Value |
|---|---|---|---|---|
| `ZENITH_MINISIGN_KEY` | Secret | Forgejo **and** GitHub | Every release | The whole two-line unencrypted minisign secret key (`keys/README.md`) |
| `ZENITH_GITHUB_MIRROR_URL` | Secret | Forgejo | Handing releases to GitHub | `https://github.com/mzaki-raup/zenith-desklet.git` |
| `ZENITH_GITHUB_MIRROR_TOKEN` | Secret | Forgejo | Handing releases to GitHub | A GitHub fine-grained personal access token for this repository only: Contents, Workflows and Actions **read and write** |
| `ZENITH_FORGE_UPLOAD_URL` | Secret (optional) | Forgejo only | Uploading assets without Cloudflare | The Forgejo's own LAN address (the same value as OmniToaster's `OT_FORGE_UPLOAD_URL`). Never set it on GitHub |
| `ZENITH_RELEASES` | Variable | Forgejo | Switching releases on (§5) | `on`. Absent or anything else means off |
| `GITHUB_TOKEN` | Automatic | Both | Checkout, tagging, publishing | Provided by each forge for every run; nothing to set |

**There is no API key.** Zenith uses no service that needs one: Open-Meteo,
JAKIM e-Solat and the IP lookups are keyless. The only credential CI holds is
the mirror token. If a key is ever needed it goes in the Windows Credential
Manager on the user's machine, never in CI, `config.toml` or a skin
([.claude/rules/security.md](../../.claude/rules/security.md)).

## 9. Setting up the two repositories

Done once, by the owner. Nothing here is done by an agent: the private key and
the token must never pass through a transcript.

### 9.1 The Forgejo runner

1. The runner OmniToaster uses (labels include `windows-latest`) must be able
   to run this repository's jobs. If it was registered for the OmniToaster
   repository alone, register it at the user (`owner`) or instance level
   instead: Forgejo → your avatar → Settings → Actions → Runners, or Site
   administration → Actions → Runners.
2. Keep its `capacity: 1` in the runner's `config.yaml`. Two `-j 4` builds at
   once on this machine exhaust the page file.
3. In the repository: Settings → Units (on older versions, Settings → Advanced
   settings) → tick **Actions** → Save. An **Actions** tab appears.

### 9.2 The signing key (both forges)

Follow [keys/README.md](../../keys/README.md): generate a Zenith-only key pair
with `rsign generate --unencrypted`, commit `keys/minisign.pub`, and paste the
secret key into `ZENITH_MINISIGN_KEY` on **both** forges:

- **Forgejo:** repository → Settings → Actions → Secrets → Add secret.
- **GitHub:** repository → Settings → Secrets and variables → Actions → New
  repository secret.

### 9.3 The mirror token (GitHub token, stored on Forgejo)

1. On github.com: your avatar → Settings → Developer settings → Personal access
   tokens → **Fine-grained tokens** → Generate new token.
2. Name `zenith-desklet mirror`; choose an expiry and note the date somewhere
   you will see it (an expired token makes the mirror step fail with a 403).
3. Resource owner `mzaki-raup`; Repository access → **Only select
   repositories** → `zenith-desklet`.
4. Repository permissions → **Contents**: Read and write, **Workflows**: Read
   and write, **Actions**: Read and write. Metadata (read) is added for you.
   - Workflows is needed because the pushed history touches
     `.github/workflows/`.
   - Actions is needed because the release commit carries `[skip ci]`, so the
     script starts GitHub's release run itself.
5. Generate, copy the token once, and on **Forgejo** (repository → Settings →
   Actions → Secrets) add `ZENITH_GITHUB_MIRROR_TOKEN` with it and
   `ZENITH_GITHUB_MIRROR_URL` with
   `https://github.com/mzaki-raup/zenith-desklet.git`.
6. Optionally add `ZENITH_FORGE_UPLOAD_URL` there too (§8).

A separate token per repository means revoking one never breaks the other
project. A 403 on the mirror step means the URL is right and the token lacks a
permission; a 404 means the URL is wrong or the token cannot see the
repository.

### 9.4 GitHub Actions

Settings → Actions → General: **Allow all actions** (the workflows use
`actions/checkout`, `dtolnay/rust-toolchain` and `Swatinem/rust-cache`). The
default workflow permissions can stay **read**: `release.yml` asks for
`contents: write` itself.

### 9.5 Checking it

1. Push a branch: Forgejo's `ci.yml` runs and passes. Before M0 it reports
   that the Rust checks were skipped. GitHub's `ci.yml` runs on a pull request
   and on `main`, not on branch pushes.
2. Merge to `main`: Forgejo's `release.yml` runs and posts the notice
   "Releases are off". Nothing is published.
3. When the conditions in §5 hold: repository → Settings → Actions → Variables
   → add `ZENITH_RELEASES` = `on`. The next release-worthy merge publishes on
   Forgejo, verifies it, then GitHub builds and verifies its own.

Two things to confirm on your own forges, because they can't be checked from
here:

- **Variables.** Forgejo must show Settings → Actions → **Variables**. If it
  doesn't, this Forgejo version doesn't support `vars`, and the release switch
  would stay off without saying why.
- **Your own push credential.** The first push adds `.github/workflows/`.
  GitHub refuses a push that adds workflow files unless the credential you push
  with has the `workflow` scope (a fine-grained token: Workflows read and
  write). Forgejo would accept its half of the dual push and GitHub would
  refuse its half.

## 10. Failure behaviour

- **Missing signing key:** the build step fails before anything is pushed. No
  unsigned release is ever published.
- **A key made with `-W`:** `rsign` waits for a password; the script kills it
  after 60 s and says to regenerate with `--unencrypted`.
- **Mirror not configured:** the mirror step warns on the run and in the step
  summary, then exits 0, so Forgejo still releases. GitHub gets no tag and
  builds nothing.
- **Assets missing or a hash wrong:** `scripts/verify-release.ps1` downloads the
  release anonymously, as the app does, and fails the job.
- **No branch run appears on Forgejo:** OmniToaster's instance sometimes
  accepts a push without creating a run. Wait, push again once, then merge on
  the strength of the local gate and let `release.yml`'s re-run be the check;
  write in the ledger that branch CI did not run.

## 11. Scripts

| Script | Does |
|---|---|
| `scripts/next-release.ps1` | Plans the version and writes `release/notes.md`; tested by `scripts/tests/next-release.Tests.ps1` |
| `scripts/update-version.ps1` | Sets the workspace version and folds the notes into `docs/CHANGELOG.md` |
| `scripts/changelog-section.ps1` | Reads one version's notes back out of `docs/CHANGELOG.md` (GitHub's release uses it) |
| `scripts/build-and-package.ps1` | Builds, assembles the six assets, signs `latest.json` |
| `scripts/verify-release.ps1` | Checks a published release as the updater would, then runs `--version` and `--self-test` on the downloaded exe |
| `scripts/smoke-test.ps1` | The CI smoke test: GUI subsystem, `--version`, `--self-test`, nothing written outside the data folder |
| `scripts/present-probe.ps1` | Starts the host for a few seconds and reports whether its widget was presented on this runner; never fails the build (FEAT-0015) |
| `scripts/perf-smoke.ps1` | The idle host against the DESIGN §14 budget; fails past the budget plus 20 %; its arithmetic is tested by `scripts/tests/perf-smoke.Tests.ps1` (FEAT-0015) |
| `scripts/push-to-mirror.ps1` | Fast-forwards GitHub and pushes the tag |
| `scripts/sync-from-github.ps1` | Brings commits made on GitHub back, fast-forward only |
| `scripts/make-notices.ps1` | Regenerates `THIRD_PARTY_NOTICES.md` with cargo-about (`about.toml`, `about.hbs`) |

Every script runs locally too; `-SkipSign` packages without a key, for a look
at the output only.

## 12. Open questions

None.

## What is implemented (2026-12-14)

- The four workflows and the scripts are written, adapted from OmniToaster.
  Every script parses.
- The planner's Pester tests were run on this machine; the result is in
  FEAT-0010.
- **Not yet run on either forge:** nothing has been pushed. The secrets,
  the variable and the signing key are the owner's to set (§9).
- The cargo steps, the packaging and the release path cannot run until M0
  creates the workspace. The update-source marker waits for the updater (M4).
