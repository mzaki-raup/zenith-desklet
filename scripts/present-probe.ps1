<#
.SYNOPSIS
  Reports whether this machine's session can show a widget: starts a built
  ZenithDesklet.exe host for a few seconds and reads its first-present line.

.DESCRIPTION
  FEAT-0015 (docs/DESIGN.md §14, §16). Perf-smoke measures a host with real
  widget windows; a CI runner may be a service in session 0, where a window
  cannot be shown. Both forges' ci.yml run this after the smoke test to find
  out, and it never fails the build: it prints one line,
  "present-probe: shown", "present-probe: not shown" or
  "present-probe: no answer", then the evidence from the host's logs.

  The host runs against a scratch data folder, is stopped by its own process
  id, and the folder is deleted afterwards.

.EXAMPLE
  pwsh -File scripts/present-probe.ps1 -Exe target/release/ZenithDesklet.exe
#>
param(
  [Parameter(Mandatory = $true)][string]$Exe,
  [int]$Seconds = 10
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $Exe)) { throw "No executable at $Exe." }
$full = (Resolve-Path $Exe).Path
$data = Join-Path ([System.IO.Path]::GetDirectoryName($full)) ("present-probe-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
$logs = Join-Path $data 'logs'

Write-Host "session $([System.Diagnostics.Process]::GetCurrentProcess().SessionId), user interactive: $([Environment]::UserInteractive)"

$p = Start-Process -FilePath $full -ArgumentList @('--host', '--data-dir', "`"$data`"") -PassThru
try {
  $verdict = 'no answer'
  $deadline = (Get-Date).AddSeconds($Seconds)
  while ((Get-Date) -lt $deadline -and -not $p.HasExited) {
    $perf = Join-Path $logs 'perf.log'
    $render = Join-Path $logs 'render.log'
    if ((Test-Path $perf) -and (Select-String -Path $perf -Pattern 'first widget present' -Quiet)) { $verdict = 'shown'; break }
    if ((Test-Path $render) -and (Select-String -Path $render -Pattern 'could not be presented' -Quiet)) { $verdict = 'not shown'; break }
    Start-Sleep -Milliseconds 250
  }
  if ($p.HasExited) { Write-Host "the host exited with code $($p.ExitCode)" }
  Write-Host "present-probe: $verdict"
} finally {
  if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  $p.WaitForExit()
  foreach ($name in 'perf.log', 'render.log', 'error.log', 'activity.log') {
    $f = Join-Path $logs $name
    if (Test-Path $f) { Get-Content $f | ForEach-Object { Write-Host "  $name | $_" } }
  }
  Remove-Item -LiteralPath $data -Recurse -Force -ErrorAction SilentlyContinue
}
