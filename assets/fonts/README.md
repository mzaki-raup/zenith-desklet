# Bundled fonts

These fonts are compiled into `ZenithDesklet.exe` (from M1, through `zenith-render`)
and offered in Settings → Appearance → Fonts next to the fonts installed on
the machine. Each one is redistributable under its own licence, reproduced
here verbatim as the licences require. The Nerd Fonts and emoji fonts are the
same files the owner's sibling project HyperStack bundles, copied unchanged on
2026-12-13; Orbitron was downloaded the same day for the built-in skin.

How fonts are chosen, per role and per widget, and how a missing installed
font falls back: [docs/DESIGN.md §13.2](../../docs/DESIGN.md#132-fonts).

| Font | File | Licence | Role in Zenith |
|---|---|---|---|
| JetBrainsMono Nerd Font Mono | `JetBrainsMonoNerdFontMono-Regular.ttf` | SIL OFL 1.1 (`JetBrainsMono-OFL.txt`) + Nerd Fonts patches, MIT (`NerdFonts-LICENSE.txt`) | Default mono font (console, Log Scroller, tables, IPs) and the icon glyphs |
| Fira Code Nerd Font Mono | `FiraCodeNerdFontMono-Regular.ttf` | SIL OFL 1.1 (`FiraCode-OFL.txt`) + Nerd Fonts patches, MIT | Optional |
| BitstromWera Nerd Font Mono (Bitstream Vera Sans Mono) | `BitstromWeraNerdFontMono-Regular.ttf` | Bitstream Vera licence (`BitstreamVera-LICENSE.txt`, permissive, redistributable) + Nerd Fonts patches, MIT | Optional |
| Noto Color Emoji | `NotoColorEmoji.ttf` | SIL OFL 1.1 (`NotoColorEmoji-OFL.txt`) | Colour emoji, the default style |
| Twemoji (Mozilla's COLR build) | `TwemojiMozilla.ttf` | Graphics CC-BY 4.0, font build Apache-2.0 (`Twemoji-LICENSE.md`) | Colour emoji, the other style |
| Orbitron (variable, weight 400–900) | `Orbitron-VariableFont_wght.ttf` | SIL OFL 1.1, Reserved Font Name "Orbitron" (`Orbitron-OFL.txt`) | Display font of the built-in skin Zenith Nova: large numerals and titles |

Not bundled: any font installed on the user's machine. Those appear in the
font pickers as `system:<Family Name>` and are used in place, never copied into
the data folder or into an exported `.zdpack`.

Source of the Nerd Fonts: the `patched-fonts/` tree of
<https://github.com/ryanoasis/nerd-fonts> (regular weight, "Mono" variant with
the Nerd Font glyphs squeezed to one cell). The OFL forbids selling the fonts
on their own and requires derived fonts to drop the reserved names; both are
satisfied by embedding unchanged files.

## Files and checksums

Check with `sha256sum assets/fonts/*.ttf`. A file whose sum no longer matches
was changed and needs a reviewed commit that updates this table.

| File | Bytes | SHA-256 |
|---|---|---|
| `JetBrainsMonoNerdFontMono-Regular.ttf` | 2,573,248 | `f2a5ea6cfab397445ffab00c0370927b66d61e560a05db5db271b42006381c1a` |
| `FiraCodeNerdFontMono-Regular.ttf` | 2,757,772 | `53eebbaaa09c483ebb27fdd5cf21073cc4b760308e5d666728e9db2f41616c00` |
| `BitstromWeraNerdFontMono-Regular.ttf` | 2,527,648 | `60e2b4dbc3b5e9bc7676657412a5db4c19177526bdd1acc6605fbfbeb5007253` |
| `NotoColorEmoji.ttf` | 10,730,124 | `15671215ab769fdc7162a045d56fd7d7e477c51b04e6b3c761d914d8fdd6cc44` |
| `TwemojiMozilla.ttf` | 1,474,284 | `6d90152ee0d29e82fe2a87793af5aa4b7ad13e6538360889e141e81ed299ee8e` |
| `Orbitron-VariableFont_wght.ttf` | 38,576 | `f42db2dd16e642258e35782916eceb1dcdbea06fb958d77ad71dc5963587e8fd` |

`Orbitron-OFL.txt` (4,426 bytes as downloaded, CRLF converted to LF here) is
the licence from the same folder.

## The emoji fonts

Both are embedded unchanged and are never offered as a text font: Zenith
draws their pictures for the emoji inside any text. Settings → Appearance →
Emoji picks one, or plain single-colour text.

| File | Source |
|---|---|
| `NotoColorEmoji.ttf` | <https://github.com/googlefonts/noto-emoji>, tag `v2026-09-24-unicode18_0`, `2D/fonts/NotoColorEmoji.ttf` (bitmap strikes, CBDT) |
| `TwemojiMozilla.ttf` | <https://github.com/mozilla/twemoji-colr>, release `v0.7.0`, `Twemoji.Mozilla.ttf` (colour layers, COLR version 0) |

Twemoji's graphics are © Twitter, Inc and other contributors, licensed
CC-BY 4.0 (<https://creativecommons.org/licenses/by/4.0/>). The attribution
must be shown in Settings → About and in the README, as the licence asks.
Noto Color Emoji is © Google LLC under the SIL Open Font License 1.1.

## Orbitron

Source: Google Fonts' repository, <https://github.com/google/fonts/tree/8b0a1d0f5983c89bc2b93f1b5fb55f9e252744b5/ofl/orbitron>, file `Orbitron[wght].ttf`,
renamed only (square brackets are awkward in paths and `include_bytes!`); the
bytes are unchanged. Designed by Matt McInerney; © 2018 The Orbitron Project
Authors (<https://github.com/theleagueof/orbitron>); the variable build comes
from <https://github.com/googlefonts/orbitron-vf>.

- **Reserved Font Name.** "Orbitron" is reserved under the OFL, so a modified
  copy — including a subset made to save space — must not be called Orbitron.
  Embed the file unchanged.
- **Latin only.** It has the digits, Latin letters and common punctuation a
  display face needs. Anything else falls back through the chain in DESIGN
  §13.2.
- **Variable font.** One file holds every weight from 400 to 900 on the `wght`
  axis. `cosmic-text` selects them: the same text inks more pixels at 700
  than at 400 and more again at 900 (a test in `zenith-render`, FEAT-0019;
  ADR-015).
- **Digits are not tabular.** Its 1 is about half as wide as its 0 and the
  font has no `tnum` feature, so the renderer puts each digit of a changing
  number in a cell of the widest digit's width (DESIGN §13.2).

## Adding a font

1. Only fonts whose licence allows bundling with software (OFL, Apache-2.0,
   the Bitstream Vera licence, or similar). Never a font that is only
   licensed for installation, and never a font copied out of
   `C:\Windows\Fonts`.
2. The official release file, unchanged, plus its licence file beside it.
3. A row in both tables above, with the source, size and SHA-256.
4. An ADR in [docs/DECISIONS.md](../../docs/DECISIONS.md) and a
   `docs/CHANGELOG.md` line.
