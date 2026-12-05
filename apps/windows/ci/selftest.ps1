# Seeds two real hushd instances with neutral demo data, then runs `hush-win --selftest` against them.
# Used by .github/workflows/windows-app.yml; runnable by hand on a Windows machine (not on your daily desktop:
# the self-test drives the keyboard and the clipboard).
param(
  [string]$Out = "selftest-out",
  [string]$Work = $(Join-Path ($env:RUNNER_TEMP ?? $env:TEMP) "hush-selftest")
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/../../..").Path
$bin = Join-Path $root 'target/release'
$app = Join-Path $root 'apps/windows/target/release/hush-win.exe'
New-Item -ItemType Directory -Force $Work, $Out | Out-Null
$A = Join-Path $Work 'a'
$B = Join-Path $Work 'b'

function Hush([string]$dir) {
  $o = & "$bin/hush.exe" --data-dir $dir @args 2>&1
  if ($LASTEXITCODE -ne 0) { throw "hush $args failed: $o" }
  $o
}

function Start-Daemon($dir, $name, $port, $log) {
  Start-Process -FilePath "$bin/hushd.exe" -WindowStyle Hidden -PassThru `
    -RedirectStandardError (Join-Path $Work "$log.err.log") -RedirectStandardOutput (Join-Path $Work "$log.out.log") `
    -ArgumentList @('--data-dir', $dir, '--name', "`"$name`"", '--listen', "127.0.0.1:$port", '--no-mdns', '--no-clipboard', '--keystore', 'file')
}

function Wait-Up($dir) {
  for ($i = 0; $i -lt 100; $i++) {
    try { Hush $dir status | Out-Null; return } catch { Start-Sleep -Milliseconds 200 }
  }
  throw "hushd for $dir did not come up"
}

$daemons = @()
try {
  $daemons += Start-Daemon $A 'MacBook Pro' 44341 'a'
  $daemons += Start-Daemon $B 'iPad' 44342 'b'
  Wait-Up $A; Wait-Up $B
  Write-Host "daemons are up"

  Hush $A init | Out-Null
  # --json returns at once instead of asking about the code; the joining side confirms it separately.
  Hush $B --json join 127.0.0.1:44341 | Out-Null
  Hush $B confirm yes | Out-Null
  Start-Sleep -Seconds 1
  $pending = @(Hush $A --json pending | ConvertFrom-Json)
  $code = $pending[0].code
  Write-Host "approving join code $code"
  Hush $A approve $code | Out-Null
  Start-Sleep -Seconds 1
  Hush $A peer add 127.0.0.1:44342 | Out-Null
  Hush $B peer add 127.0.0.1:44341 | Out-Null
  for ($i = 0; $i -lt 60; $i++) {
    $peers = @(Hush $A --json peers | ConvertFrom-Json)
    if ($peers.Count -ge 1 -and $peers[0].connected) { break }
    Start-Sleep -Milliseconds 500
  }

  # Neutral demo data only.
  $csv = Join-Path $Work 'demo.csv'
  @'
Title,URL,Username,Password,Notes,OTPAuth
GitHub,https://github.com,alex@example.com,Gh-demo-1,,
GitHub (work),https://github.com,alex.work,Gh-demo-2,,
Gitea,https://git.example.org,alex,Gt-demo-3,,
Fastmail,https://app.fastmail.com,alex@example.com,Fm-demo-4,,
Bank,https://bank.example.com,alex-4821,Bk-demo-5,,
Netflix,https://netflix.com,alex@example.com,Nf-demo-6,,
'@ | Set-Content -Encoding utf8 $csv
  Hush $A vault import $csv | Out-Null
  Set-Content -Path (Join-Path $Work 'invoice-2026-11.pdf') -Value 'Quarterly numbers'
  Hush $A send --file (Join-Path $Work 'invoice-2026-11.pdf') | Out-Null
  Start-Sleep -Milliseconds 300
  Hush $A send 'Remember to renew the domain before the 15th' | Out-Null
  Start-Sleep -Milliseconds 300
  Hush $B send 'Meeting moved to Thursday, see the calendar invite' | Out-Null
  Start-Sleep -Milliseconds 300
  Hush $B send 'https://example.com/pricing' | Out-Null
  Start-Sleep -Seconds 2
  Write-Host (Hush $A clips | Out-String)
  Write-Host (Hush $A vault list | Out-String)

  # The app finds its daemon through HUSH_HOME, exactly like a user's session would.
  $env:HUSH_HOME = $A
  $log = Join-Path $Out 'app.log'
  $p = Start-Process -FilePath $app -ArgumentList @('--selftest', '--out', $Out) -PassThru `
        -RedirectStandardOutput $log -RedirectStandardError (Join-Path $Out 'app.err.log')
  if (-not $p.WaitForExit(300000)) {
    Write-Host "self-test did not finish in 5 minutes; killing it"
    $p.Kill()
    exit 3
  }
  Get-Content $log | ForEach-Object { Write-Host $_ }
  if (Test-Path (Join-Path $Out 'app.err.log')) { Get-Content (Join-Path $Out 'app.err.log') | ForEach-Object { Write-Host "stderr: $_" } }
  Write-Host "self-test exit code: $($p.ExitCode)"
  $selfExit = $p.ExitCode

  # With no hushd running, the app must start one: the hushd.exe next to it, as an install lays them out (a
  # release never looks on PATH, L13).
  $C = Join-Path $Work 'c'
  $env:HUSH_HOME = $C
  Copy-Item (Join-Path $bin 'hushd.exe') (Join-Path (Split-Path $app) 'hushd.exe') -Force
  # Not `-Wait`: that also waits for the hushd the app starts and leaves running, i.e. forever.
  $lp = Start-Process -FilePath $app -ArgumentList @('--launch-test') -PassThru -NoNewWindow `
        -RedirectStandardOutput (Join-Path $Out 'launch-test.txt') -RedirectStandardError (Join-Path $Out 'launch-test.err.txt')
  if (-not $lp.WaitForExit(60000)) { Write-Host "launch test did not finish in 60 s"; $lp.Kill(); exit 5 }
  Get-Content (Join-Path $Out 'launch-test.txt') | ForEach-Object { Write-Host $_ }
  Write-Host "launch test exit code: $($lp.ExitCode)"
  try { Hush $C quit | Out-Null } catch { }
  if ($selfExit -ne 0) { exit $selfExit }
  exit $lp.ExitCode
}
finally {
  foreach ($d in $daemons) { if ($d -and -not $d.HasExited) { $d.Kill() } }
  Copy-Item (Join-Path $Work '*.log') $Out -ErrorAction SilentlyContinue
}
