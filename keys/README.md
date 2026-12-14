# Release signing keys

`minisign.pub` is the public half of the Ed25519 key that signs every release's
`latest.json`. It is committed here so `scripts/verify-release.ps1` can check a
release, and from M4 it is compiled into the app so the updater refuses
anything not signed by it (DESIGN §10).

The private key exists only as the `ZENITH_MINISIGN_KEY` secret on both forges
and in the owner's offline backup. It is never committed: `.gitignore` excludes
every file in this folder except `README.md` and `minisign.pub`, plus `*.key`
and `*.sec` anywhere in the tree.

**Zenith has its own key.** Never reuse OmniToaster's: a leak of one project's
key must not let anyone sign the other's updates.

## Current key

| Key id | Generated | Status |
|---|---|---|
| 6556FCD453C4CF92 | 2026-12-14 | Current |

The key id is the one `rsign`/`minisign` print in the public key's comment line
and embed in every signature. Settings → About in the app will show the same id
so a user can compare it with this file.

## Generating the pair (once, by the owner)

In PowerShell, from the repository root. The secret key goes **outside** the
working tree, so it can never be committed by accident:

```powershell
cargo install rsign2 --locked
```

```powershell
New-Item -ItemType Directory -Force D:\Keys | Out-Null
```

```powershell
rsign generate --unencrypted -p keys/minisign.pub -s D:\Keys\zenith-minisign.key
```

**Use `--unencrypted`, not `-W`.** A key made with `-W` ("passwordless") is still
stored in the encrypted format, and `rsign sign` asks for its empty password on
the console, which a CI job cannot answer. The packaging script kills it after
60 s and points here.

Then:

1. Write the key id (the last word of the first line of `keys/minisign.pub`)
   and today's date into the table above, and commit `keys/minisign.pub` with
   this file.
2. Copy the **whole** secret key file (both lines: `untrusted comment: ...` and
   the base64 line) to the clipboard:

   ```powershell
   Get-Content D:\Keys\zenith-minisign.key -Raw | Set-Clipboard
   ```

3. Paste it as the secret `ZENITH_MINISIGN_KEY` on **both** forges:
   - Forgejo (`git.zacx.net/owner/zenith-desklet`): Settings → Actions →
     Secrets → Add secret.
   - GitHub (`github.com/mzaki-raup/zenith-desklet`): Settings → Secrets and
     variables → Actions → New repository secret.

   The packaging script also accepts the base64 line alone, and CRLF endings.
4. Clear the clipboard (`Set-Clipboard -Value ' '`), copy
   `D:\Keys\zenith-minisign.key` to your offline backup, and delete it from this
   machine.

Check a published release against the key at any time:

```powershell
pwsh -File scripts/verify-release.ps1 -Tag v0.1.0
```

## Rotation

Generate a new pair, add the new public key to `keys/` and to the app's
embedded key list, ship a release signed with the **old** key, then switch
`ZENITH_MINISIGN_KEY` on both forges to the new secret. The app accepts any
embedded key; old keys are dropped two major versions later.

The full setup of both forges, including the GitHub mirror token, is in
[docs/specs/ci-cd-and-releases.md](../docs/specs/ci-cd-and-releases.md) §9.
