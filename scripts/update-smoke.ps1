<#
.SYNOPSIS
  Tries the updater against a signed test release served from this PC.

.DESCRIPTION
  FEAT-0108 (docs/specs/updater.md §9). Real releases are switched off, so
  this makes one: a copy of a debug ZenithDesklet.exe as "version 9.9.9",
  its latest.json signed with a test key, laid out as a Forgejo would serve
  it and served on 127.0.0.1. A second copy of the exe is started on a
  scratch data folder, told by the debug-only ZENITH_DEBUG_UPDATE_* variables
  to update from there, with that key, as version 0.0.1.

  The copy checks by itself a minute after it starts and says in a
  notification what it found. The script then waits for you: open Settings →
  Updates and press Install and Restart. It passes when the copy's exe has become the
  new one and, after the 30 s trial, the old one beside it is gone.

  Needs a debug build (a release build has no test hooks), rsign2, Python,
  and a test key made with `rsign generate -E -W`. Never the
  project's own key. Everything it makes is under -Work, which it deletes
  first; the processes it started are stopped by their own ids.

.EXAMPLE
  pwsh -File scripts/update-smoke.ps1 -SecretKey C:\keys\test.key -PublicKey C:\keys\test.pub
#>
param(
  [Parameter(Mandatory)][string]$SecretKey,
  [Parameter(Mandatory)][string]$PublicKey,
  [string]$Exe = "target/debug/ZenithDesklet.exe",
  [string]$Work = "tmp-data/update-smoke",
  [int]$Port = 47613,
  [int]$WaitMinutes = 10
)
$ErrorActionPreference = "Stop"

foreach ($tool in "rsign", "python") {
  if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "$tool is not on the PATH." }
}
foreach ($file in $Exe, $SecretKey, $PublicKey) {
  if (-not (Test-Path $file)) { throw "$file is missing." }
}
$version = "9.9.9"
$repo = "http://127.0.0.1:$Port/test/zenith-desklet"

if (Test-Path $Work) { Remove-Item $Work -Recurse -Force }
$work = (New-Item -ItemType Directory -Force $Work).FullName
$app = (New-Item -ItemType Directory "$work/app").FullName
$site = (New-Item -ItemType Directory "$work/site").FullName
$download = (New-Item -ItemType Directory "$site/test/zenith-desklet/releases/download/v$version").FullName
$api = (New-Item -ItemType Directory "$site/api/v1/repos/test/zenith-desklet/releases").FullName

# The copy that runs, and the "new version": the same exe and one more byte.
$running = "$app/ZenithDesklet.exe"
Copy-Item $Exe $running
$new = "$download/ZenithDesklet.exe"
Copy-Item $Exe $new
$stream = [System.IO.File]::Open($new, "Append")
$stream.WriteByte(0)
$stream.Close()
$newHash = (Get-FileHash $new -Algorithm SHA256).Hash.ToLower()

$manifest = [ordered]@{
  schema = 1; product = "ZenithDesklet"; version = $version; channel = "stable"
  notes_url = "$repo/releases/tag/v$version"; min_supported_version = "0.0.0"; data_schema = 1
  assets = @{ "windows-x64" = [ordered]@{
      name = "ZenithDesklet.exe"; url = "$repo/releases/download/v$version/ZenithDesklet.exe"
      size = (Get-Item $new).Length; sha256 = $newHash
    }
  }
}
[System.IO.File]::WriteAllText("$download/latest.json", ($manifest | ConvertTo-Json -Depth 5))
rsign sign -W -s $SecretKey -x "$download/latest.json.minisig" -t "ZenithDesklet-$version-stable" "$download/latest.json"
if ($LASTEXITCODE -ne 0) { throw "rsign sign failed." }

# What the forge's API says of its newest release.
$assets = "latest.json", "latest.json.minisig" | ForEach-Object {
  @{ name = $_; browser_download_url = "$repo/releases/download/v$version/$_" }
}
[System.IO.File]::WriteAllText("$api/latest", (@{ tag_name = "v$version"; draft = $false; assets = @($assets) } | ConvertTo-Json -Depth 5))

$server = Start-Process python -ArgumentList "-m", "http.server", $Port, "--bind", "127.0.0.1", "--directory", "`"$site`"" `
  -PassThru -WindowStyle Hidden
$mine = { Get-CimInstance Win32_Process -Filter "Name='ZenithDesklet.exe'" | Where-Object { $_.ExecutablePath -like "$app*" } }
try {
  $env:ZENITH_DEBUG_UPDATE_SOURCE = $repo
  $env:ZENITH_DEBUG_UPDATE_KEY = (Get-Content $PublicKey -Raw).Trim() -replace "`r?`n", '\n'
  $env:ZENITH_DEBUG_UPDATE_VERSION = "0.0.1"
  $env:ZENITH_DEBUG_MUTEX = "Local\ZenithDesklet.UpdateSmoke"
  # A check by itself, a minute after the start: the log shows it found.
  New-Item -ItemType Directory "$work/data" | Out-Null
  [System.IO.File]::WriteAllText("$work/data/config.toml", "[update]`ncheck = `"startup`"`n")
  Start-Process $running -ArgumentList "--data-dir", "`"$work/data`"" | Out-Null
  Write-Host "Started $running as version 0.0.1."
  Write-Host "It checks by itself in a minute. Then open Settings → Updates and press Install and Restart."

  $deadline = (Get-Date).AddMinutes($WaitMinutes)
  $swapped = $false
  $result = "FAIL: nothing was installed in $WaitMinutes minutes."
  while ((Get-Date) -lt $deadline) {
    Start-Sleep -Seconds 2
    $running_now = @(& $mine)
    $old = Test-Path "$running.old"
    if (-not $swapped -and $old) {
      $swapped = $true
      Write-Host "The new exe is in place; waiting for the trial to end."
    }
    if ($swapped -and -not $old) {
      $now = (Get-FileHash $running -Algorithm SHA256).Hash.ToLower()
      $result = if ($now -eq $newHash -and $running_now.Count -ge 2) { "PASS: version $version is in place and running, and the old exe is gone." }
      elseif ($now -eq $newHash) { "FAIL: the new exe is in place but is not running." }
      else { "ROLLED BACK: the exe is the old one again; see data/logs/supervisor.log." }
      break
    }
  }
  Write-Host $result
  Write-Host "--- update.log"
  Get-Content "$work/data/logs/update.log" -ErrorAction SilentlyContinue | Select-Object -Last 15
  Write-Host "--- supervisor.log"
  Get-Content "$work/data/logs/supervisor.log" -ErrorAction SilentlyContinue | Select-Object -Last 15
  if (-not $result.StartsWith("PASS")) { exit 1 }
} finally {
  foreach ($p in @(& $mine)) { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue }
  Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
}
