<#
.SYNOPSIS
  Writes crates/zenith-render/src/element/wireframe/coast.rs from Natural
  Earth's 1:110m coastline (docs/specs/elements.md, 4.22).
.DESCRIPTION
  Natural Earth is in the public domain. Get ne_110m_coastline.geojson from
  https://github.com/nvkelso/natural-earth-vector (geojson/) and give its path.
  Lines are thinned (Douglas-Peucker) and small islands left out.
.EXAMPLE
  ./scripts/generate-coastline.ps1 -Source ./ne_110m_coastline.geojson
#>
param(
    [Parameter(Mandatory)][string]$Source,
    # How far, in degrees, a thinned line may be from the real one.
    [double]$Tolerance = 0.9,
    # A line that spans less than this many degrees both ways is left out.
    [double]$Smallest = 4
)
$ErrorActionPreference = 'Stop'

function Get-Thinned([object[]]$Points) {
    $keep = [bool[]]::new($Points.Count)
    $keep[0] = $keep[-1] = $true
    $todo = [System.Collections.Generic.Stack[object]]::new()
    $todo.Push(@(0, ($Points.Count - 1)))
    while ($todo.Count) {
        $from, $to = $todo.Pop()
        $ax, $ay = $Points[$from]; $bx, $by = $Points[$to]
        $dx = $bx - $ax; $dy = $by - $ay
        $length = [math]::Sqrt($dx * $dx + $dy * $dy)
        $far = 0.0; $at = -1
        for ($i = $from + 1; $i -lt $to; $i++) {
            $px, $py = $Points[$i]
            $d = if ($length -lt 1e-9) {
                [math]::Sqrt(($px - $ax) * ($px - $ax) + ($py - $ay) * ($py - $ay))
            } else {
                [math]::Abs($dx * ($ay - $py) - ($ax - $px) * $dy) / $length
            }
            if ($d -gt $far) { $far = $d; $at = $i }
        }
        if ($far -gt $Tolerance) {
            $keep[$at] = $true
            $todo.Push(@($from, $at)); $todo.Push(@($at, $to))
        }
    }
    for ($i = 0; $i -lt $Points.Count; $i++) { if ($keep[$i]) { , $Points[$i] } }
}

$map = Get-Content -Raw -LiteralPath $Source | ConvertFrom-Json
$text = [System.Text.StringBuilder]::new()
[void]$text.Append("//! The world's coastline: written by scripts/generate-coastline.ps1 from`n")
[void]$text.Append("//! Natural Earth's 1:110m coastline (public domain). Not edited by hand.`n`n")
[void]$text.Append("/// Lines of points, each its longitude and latitude in tenths of a degree.`n")
[void]$text.Append("#[rustfmt::skip]`npub(super) const COAST: &[&[[i16; 2]]] = &[`n")
$lines = 0; $count = 0
foreach ($feature in $map.features) {
    $points = @($feature.geometry.coordinates | ForEach-Object { , @([double]$_[0], [double]$_[1]) })
    $x = $points | ForEach-Object { $_[0] } | Measure-Object -Minimum -Maximum
    $y = $points | ForEach-Object { $_[1] } | Measure-Object -Minimum -Maximum
    if (($x.Maximum - $x.Minimum) -lt $Smallest -and ($y.Maximum - $y.Minimum) -lt $Smallest) { continue }
    $thin = @(Get-Thinned $points)
    $cells = $thin | ForEach-Object { '[{0}, {1}]' -f [int]($_[0] * 10), [int]($_[1] * 10) }
    [void]$text.Append("    &[$($cells -join ', ')],`n")
    $lines++; $count += $thin.Count
}
[void]$text.Append("];`n")
$target = Join-Path $PSScriptRoot '../crates/zenith-render/src/element/wireframe/coast.rs'
[void](New-Item -ItemType Directory -Force (Split-Path $target))
[System.IO.File]::WriteAllText($target, $text.ToString())
"$lines lines, $count points"
