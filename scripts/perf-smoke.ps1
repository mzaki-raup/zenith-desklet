<#
.SYNOPSIS
  Measures an idle ZenithDesklet.exe, host and supervisor, against the
  DESIGN §14 budget.

.DESCRIPTION
  FEAT-0015 (docs/DESIGN.md §14). Starts the app (the supervisor, which
  starts the host) on a scratch data folder
  holding the fixed six-widget layout of M1's exit criteria (System Monitor,
  Clock, Calendar, Disk Space, Network, Volume), lets it settle, then over
  the measuring window samples:

    - private working set (the figure Task Manager shows as Memory),
    - CPU time, as a percentage of a 4-core machine whatever this machine
      has (§14's basis), and
    - startup to the first widget present, from the host's perf log, and
    - the supervisor's private working set on its own (FEAT-0028).

  Each figure is printed beside its budget. Over the budget is a warning;
  over the budget plus the margin (20 %) fails the run with exit code 1.
  The exit criteria of a milestone are the budget itself, not the margin.

  The supervisor, then the host, are stopped by their own process ids and
  the scratch folder deleted.
  Run against a release build only: a debug build's numbers mean nothing.

.EXAMPLE
  pwsh -File scripts/perf-smoke.ps1 -Exe target/release/ZenithDesklet.exe
#>
param(
  [string]$Exe,
  [int]$Warm = 10,
  [int]$Seconds = 60,
  [double]$RamMB = 40,
  [double]$CpuPercent = 0.5,
  [double]$StartupMs = 300,
  [double]$SupervisorMB = 3,
  [double]$Margin = 0.2
)

$ErrorActionPreference = "Stop"

# One figure against its budget: 'ok', 'over' (past the budget, inside the
# margin) or 'fail' (past the budget plus the margin).
function Test-PerfBudget([double]$Value, [double]$Budget, [double]$Margin) {
  if ($Value -le $Budget) { return 'ok' }
  if ($Value -le $Budget * (1 + $Margin)) { return 'over' }
  'fail'
}

# CPU time spent over a wall-clock span, as a percentage of a 4-core machine.
function ConvertTo-FourCorePercent([double]$CpuSeconds, [double]$WallSeconds) {
  $CpuSeconds / $WallSeconds / 4 * 100
}

# The layout every run is measured with, so two runs measure the same thing
# whatever the machine: no Battery widget, with or without a battery.
$FixedLayout = @'
[[instance]]
id = "clock#1"
type = "zenith-nova/clock"
monitor = 0
pos = ["3%", "6%"]
locked = false

[[instance]]
id = "calendar#1"
type = "zenith-nova/calendar"
monitor = 0
pos = ["3%", "16%"]
locked = false

[[instance]]
id = "volume#1"
type = "zenith-nova/volume"
monitor = 0
pos = ["3%", "40%"]
locked = false

[[instance]]
id = "system-monitor#1"
type = "zenith-nova/system-monitor"
monitor = 0
pos = ["20%", "6%"]
locked = false

[[instance]]
id = "disk-space#1"
type = "zenith-nova/disk-space"
monitor = 0
pos = ["20%", "28%"]
locked = false

[[instance]]
id = "network#1"
type = "zenith-nova/network"
monitor = 0
pos = ["20%", "50%"]
locked = false
'@

function Invoke-PerfSmoke {
  if (-not $Exe -or -not (Test-Path $Exe)) { throw "No executable at '$Exe'." }
  $full = (Resolve-Path $Exe).Path
  $data = Join-Path ([System.IO.Path]::GetDirectoryName($full)) ("perf-smoke-" + [guid]::NewGuid().ToString('N').Substring(0, 8))

  New-Item -ItemType Directory -Path $data | Out-Null
  [System.IO.File]::WriteAllText((Join-Path $data 'layout.toml'), $FixedLayout)

  $sup = Start-Process -FilePath $full -ArgumentList @('--data-dir', "`"$data`"") -PassThru
  $p = $null
  try {
    # The host is the supervisor's child.
    for ($i = 0; $i -lt 50 -and -not $p; $i++) {
      Start-Sleep -Milliseconds 100
      if ($sup.HasExited) { throw "The supervisor exited with code $($sup.ExitCode); is another copy running?" }
      $child = Get-CimInstance Win32_Process -Filter "ParentProcessId = $($sup.Id) AND Name = 'ZenithDesklet.exe'" | Select-Object -First 1
      if ($child) { $p = Get-Process -Id $child.ProcessId }
    }
    if (-not $p) { throw "The supervisor started no host within 5 s." }
    Start-Sleep -Seconds $Warm
    if ($p.HasExited) { throw "The host exited with code $($p.ExitCode) while settling." }
    $p.Refresh(); $cpu0 = $p.TotalProcessorTime; $t0 = Get-Date
    Start-Sleep -Seconds $Seconds
    if ($p.HasExited) { throw "The host exited with code $($p.ExitCode) while being measured." }
    $p.Refresh(); $cpu1 = $p.TotalProcessorTime; $t1 = Get-Date

    $proc = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $($p.Id)"
    $privateMb = [double]$proc.WorkingSetPrivate / 1MB
    $supProc = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $($sup.Id)"
    $supervisorPrivate = [double]$supProc.WorkingSetPrivate / 1MB
    $cpuSeconds = ($cpu1 - $cpu0).TotalSeconds
    $cpuPct = ConvertTo-FourCorePercent $cpuSeconds ($t1 - $t0).TotalSeconds

    $startup = $null
    $perf = Join-Path $data 'logs/perf.log'
    if (Test-Path $perf) {
      $m = Select-String -Path $perf -Pattern 'first widget present (\d+) ms' | Select-Object -First 1
      if ($m) { $startup = [double]$m.Matches[0].Groups[1].Value }
    }
  } finally {
    # The supervisor first, so it doesn't start the host again.
    if (-not $sup.HasExited) { Stop-Process -Id $sup.Id -Force }
    $sup.WaitForExit()
    if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force }
    if ($p) { $p.WaitForExit() }
    Remove-Item -LiteralPath $data -Recurse -Force -ErrorAction SilentlyContinue
  }

  $rows = @(
    [pscustomobject]@{ Name = 'private working set'; Value = $privateMb; Budget = $RamMB; Unit = 'MB' }
    [pscustomobject]@{ Name = 'CPU (4-core basis)'; Value = $cpuPct; Budget = $CpuPercent; Unit = '%' }
    [pscustomobject]@{ Name = 'supervisor private set'; Value = $supervisorPrivate; Budget = $SupervisorMB; Unit = 'MB' }
  )
  if ($null -ne $startup) {
    $rows += [pscustomobject]@{ Name = 'startup to first present'; Value = $startup; Budget = $StartupMs; Unit = 'ms' }
  } else {
    Write-Host "::warning::perf-smoke: the host logged no first present, so startup was not measured."
  }

  Write-Host ("perf-smoke: {0:N0} ms of CPU in {1} s, {2} logical processors here (Windows counts CPU time in 15.6 ms steps)" -f ($cpuSeconds * 1000), $Seconds, [Environment]::ProcessorCount)
  $failed = $false
  foreach ($r in $rows) {
    $verdict = Test-PerfBudget $r.Value $r.Budget $Margin
    Write-Host ("perf-smoke: {0,-26} {1,8:N3} {2,-2} budget {3} {2}  {4}" -f $r.Name, $r.Value, $r.Unit, $r.Budget, $verdict)
    if ($verdict -eq 'over') { Write-Host "::warning::perf-smoke: $($r.Name) is over its budget, inside the $([int]($Margin * 100)) % CI margin." }
    if ($verdict -eq 'fail') { $failed = $true }
  }
  if ($failed) {
    Write-Host "perf-smoke: over budget by more than the margin."
    exit 1
  }
  Write-Host "perf-smoke: within the CI margin."
}

if ($MyInvocation.InvocationName -ne '.') { Invoke-PerfSmoke }
