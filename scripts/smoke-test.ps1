<#
.SYNOPSIS
  Smoke-tests a built ZenithDesklet.exe: GUI subsystem, --version, --self-test, and
  the portability rule.

.DESCRIPTION
  Used by both forges' ci.yml after the release build, so the two gates check
  the same things (docs/specs/ci-cd-and-releases.md).

  1. A release exe is a GUI-subsystem program (PE Subsystem field 2), or
     Windows opens a console window behind the widgets. A debug build keeps its
     console; this is only run against a release build.
  2. --version exits 0.
  3. --self-test --data-dir <scratch> exits 0 (DESIGN §3).
  4. Portability (DESIGN §8.1, .claude/rules/security.md): nothing named
     Zenith* appeared under %APPDATA%, %LOCALAPPDATA% or %TEMP%, and no value
     was added to the HKCU Run key, during the run.

.EXAMPLE
  pwsh -File scripts/smoke-test.ps1 -Exe target/release/ZenithDesklet.exe
#>
param(
  [Parameter(Mandatory = $true)][string]$Exe
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $Exe)) { throw "No executable at $Exe." }
$full = (Resolve-Path $Exe).Path

$bytes = [System.IO.File]::ReadAllBytes($full)
$subsystem = [BitConverter]::ToUInt16($bytes, [BitConverter]::ToInt32($bytes, 0x3C) + 0x5C)
if ($subsystem -ne 2) { throw "ZenithDesklet.exe is subsystem $subsystem; a release build must be 2 (GUI) so no console window opens." }

function Get-Names([string]$dir) {
  if (-not $dir -or -not (Test-Path -LiteralPath $dir)) { return @() }
  @(Get-ChildItem -LiteralPath $dir -Filter 'Zenith*' -Force -ErrorAction SilentlyContinue | ForEach-Object Name)
}
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
function Get-RunValues {
  $item = Get-Item -LiteralPath $runKey -ErrorAction SilentlyContinue
  if (-not $item) { return @() }
  @($item.GetValueNames())
}

$watched = @($env:APPDATA, $env:LOCALAPPDATA, [System.IO.Path]::GetTempPath())
$before = @{}
foreach ($d in $watched) { $before[$d] = Get-Names $d }
$runBefore = Get-RunValues

# RUNNER_TEMP is not set by every runner; fall back to the system temp dir.
$base = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [System.IO.Path]::GetTempPath() }
$tmp = Join-Path $base "zd-smoke-$([guid]::NewGuid().ToString('N').Substring(0, 8))"
New-Item -ItemType Directory -Force $tmp | Out-Null
Write-Host "self-test data dir: $tmp"
try {
  # A GUI-subsystem exe: `& $exe` does not wait for it and leaves
  # $LASTEXITCODE empty. Start-Process -Wait gives a real exit code.
  $p = Start-Process -FilePath $full -ArgumentList @('--version') -Wait -PassThru -NoNewWindow
  if ($p.ExitCode -ne 0) { throw "--version exited with $($p.ExitCode)" }
  $p = Start-Process -FilePath $full -ArgumentList @('--self-test', '--data-dir', "`"$tmp`"") -Wait -PassThru -NoNewWindow
  if ($p.ExitCode -ne 0) { throw "--self-test exited with $($p.ExitCode)" }
} finally {
  Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}

foreach ($d in $watched) {
  $new = @(Get-Names $d | Where-Object { $before[$d] -notcontains $_ })
  if ($new.Count -gt 0) { throw "Portability rule broken: the app created $($new -join ', ') under $d during --self-test." }
}
$runNew = @(Get-RunValues | Where-Object { $runBefore -notcontains $_ })
if ($runNew.Count -gt 0) { throw "Portability rule broken: --self-test added the Run value(s) $($runNew -join ', ')." }

Write-Host "ZenithDesklet.exe: GUI subsystem, --version and --self-test OK, nothing written outside the data folder."
exit 0
