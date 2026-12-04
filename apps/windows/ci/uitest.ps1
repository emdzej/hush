# Starts five fresh, unrelated hushd instances (no identity yet, loopback only, file key store) and runs
# `hush-win --uitest` against them: the app's own daemon is `c`; d, f, g and h are the other sides of the join,
# restore and deny flows. Used by .github/workflows/windows-ui.yml; runnable by hand on a Windows machine
# (not on your daily desktop: the test drives the keyboard, the clipboard and the autostart registry key).
param(
  [string]$Out = "uitest-out",
  [string]$Work = $(Join-Path ($env:RUNNER_TEMP ?? $env:TEMP) "hush-uitest")
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/../../..").Path
$bin = Join-Path $root 'target/release'
$app = Join-Path $root 'apps/windows/target/release/hush-win.exe'
New-Item -ItemType Directory -Force $Work, $Out | Out-Null

# name -> (device name, port); keep in step with the constants in app/src/uitest.rs
$daemons = [ordered]@{
  c = @('MacBook Pro', 44361)
  d = @('iPad', 44362)
  f = @('Pixel 9', 44363)
  g = @('Surface Laptop', 44364)
  h = @('Spare phone', 44365)
}

function Hush([string]$dir, [string[]]$rest) {
  $o = & "$bin/hush.exe" --data-dir (Join-Path $Work $dir) @rest 2>&1
  if ($LASTEXITCODE -ne 0) { throw "hush $rest failed: $o" }
  $o
}

$procs = @()
try {
  foreach ($k in $daemons.Keys) {
    $name = $daemons[$k][0]; $port = $daemons[$k][1]
    $procs += Start-Process -FilePath "$bin/hushd.exe" -WindowStyle Hidden -PassThru `
      -RedirectStandardError (Join-Path $Work "$k.err.log") -RedirectStandardOutput (Join-Path $Work "$k.out.log") `
      -ArgumentList @('--data-dir', (Join-Path $Work $k), '--name', "`"$name`"", '--listen', "127.0.0.1:$port", '--no-mdns', '--no-clipboard', '--keystore', 'file')
  }
  foreach ($k in $daemons.Keys) {
    $up = $false
    for ($i = 0; $i -lt 100 -and -not $up; $i++) {
      try { Hush $k @('status') | Out-Null; $up = $true } catch { Start-Sleep -Milliseconds 200 }
    }
    if (-not $up) { throw "hushd '$k' did not come up" }
  }
  Write-Host "five fresh daemons are up (none has an identity yet)"

  # The app talks to daemon c, like a user's session would. A short clear time makes the copy-and-clear check quick.
  $env:HUSH_HOME = (Join-Path $Work 'c')
  $env:HUSH_UITEST_ROOT = $Work
  $env:HUSH_UITEST_BIN = $bin
  $env:HUSH_COPY_CLEAR_SECS = '3'
  $log = Join-Path $Out 'app.log'
  $p = Start-Process -FilePath $app -ArgumentList @('--uitest', '--out', $Out) -PassThru `
        -RedirectStandardOutput $log -RedirectStandardError (Join-Path $Out 'app.err.log')
  if (-not $p.WaitForExit(480000)) {
    Write-Host "the UI test did not finish in 8 minutes; killing it"
    $p.Kill()
    exit 3
  }
  Get-Content $log | ForEach-Object { Write-Host $_ }
  if (Test-Path (Join-Path $Out 'app.err.log')) { Get-Content (Join-Path $Out 'app.err.log') | ForEach-Object { Write-Host "stderr: $_" } }
  Write-Host "ui test exit code: $($p.ExitCode)"
  exit $p.ExitCode
}
finally {
  foreach ($d in $procs) { if ($d -and -not $d.HasExited) { $d.Kill() } }
  Copy-Item (Join-Path $Work '*.log') $Out -ErrorAction SilentlyContinue
}
