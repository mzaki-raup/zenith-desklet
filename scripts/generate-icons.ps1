<#
.SYNOPSIS
  Regenerates every size of the app icon from its master,
  assets/icon/zenithdesklet.png.

.DESCRIPTION
  Generated sizes are never edited by hand (.claude/rules/build-and-run.md):
  change the master and run this again.

  - assets/icon/ZenithDesklet.ico: 16, 20, 24, 32, 40, 48, 64, 96, 128, 256.
    The exe icon and the tray icon. Explorer, the taskbar and Alt+Tab use 16-256;
    the tray takes 16 DIP at 100-250 % scaling (16, 20, 24, 32, 40), so the
    same file serves both. 256 is stored as PNG inside the ICO.
  - assets/icon/png/zenithdesklet-<n>.png: 16 to 512. The settings window's
    icon, the README (128) and anything else that wants a PNG.

  Downscaling is Lanczos in linear light, so the colours don't darken, with a
  light sharpen at 64 px and below, where the detail would otherwise blur.

  Needs ImageMagick 7 (magick on PATH).

.EXAMPLE
  pwsh -File scripts/generate-icons.ps1
#>
$ErrorActionPreference = "Stop"

$root = Split-Path $PSScriptRoot -Parent
$master = Join-Path $root "assets/icon/zenithdesklet.png"
$pngDir = Join-Path $root "assets/icon/png"
$ico = Join-Path $root "assets/icon/ZenithDesklet.ico"

if (-not (Get-Command magick -ErrorAction SilentlyContinue)) { throw "ImageMagick 7 (magick) is not on PATH." }
if (-not (Test-Path $master)) { throw "No master icon at $master." }
$size = (& magick identify -format "%w %h" $master).Trim()
if ($size -ne "512 512") { throw "The master must be 512x512 pixels; it is $size." }

New-Item -ItemType Directory -Force $pngDir | Out-Null
$sizes = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256, 512
foreach ($n in $sizes) {
  $out = Join-Path $pngDir "zenithdesklet-$n.png"
  $sharpen = if ($n -le 64) { @("-unsharp", "0x0.6+0.6+0") } else { @() }
  & magick $master -colorspace RGB -filter Lanczos -resize "${n}x${n}" -colorspace sRGB @sharpen `
    -strip -define png:compression-level=9 "PNG32:$out"
  if ($LASTEXITCODE -ne 0) { throw "magick failed on size $n." }
}

$icoSizes = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256
$inputs = $icoSizes | ForEach-Object { Join-Path $pngDir "zenithdesklet-$_.png" }
& magick @inputs $ico
if ($LASTEXITCODE -ne 0) { throw "magick failed writing the ICO." }

Write-Host "Icons written: $($sizes.Count) PNGs in assets/icon/png, ZenithDesklet.ico with $($icoSizes -join ', ')."
