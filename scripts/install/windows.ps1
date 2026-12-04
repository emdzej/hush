# Install Hush for the current user from an unpacked release (hush-windows-x86_64\). No administrator rights.
#
#   powershell -ExecutionPolicy Bypass -File install.ps1              install or update, start Hush
#   powershell -ExecutionPolicy Bypass -File install.ps1 -Uninstall   remove it (your data is kept)
#
# What it sets up:
#   %LOCALAPPDATA%\Programs\Hush\{hush-win,hushd,hush}.exe, and that folder on your user PATH (for `hush`)
#   a Start menu shortcut
#   start at sign-in: the same per-user Run entry as "Start Hush when I sign in" in the app's Settings, so you
#     can turn it off there. The app starts hushd itself.
# Your identity, passwords and clips stay in %APPDATA%\Hush; this script never touches them.
param([switch]$Uninstall, [switch]$NoAutostart)
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$dest = Join-Path $env:LOCALAPPDATA "Programs\Hush"
$shortcut = Join-Path ([Environment]::GetFolderPath("Programs")) "Hush.lnk"
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"

function Stop-Hush {
    # Any running copy, including an older hushd started by hand: it would keep answering instead of the new one.
    Get-Process -Name hush-win, hushd -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 800
}

function Set-UserPath([bool]$add) {
    $p = [Environment]::GetEnvironmentVariable("Path", "User")
    $parts = @($p -split ";" | Where-Object { $_ -and ($_.TrimEnd("\") -ne $dest) })
    if ($add) { $parts += $dest }
    [Environment]::SetEnvironmentVariable("Path", ($parts -join ";"), "User")
}

if ($Uninstall) {
    Stop-Hush
    Remove-ItemProperty -Path $run -Name "Hush" -ErrorAction SilentlyContinue
    Remove-Item $shortcut -ErrorAction SilentlyContinue
    Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
    Set-UserPath $false
    Write-Host "Hush removed. Your data is still in $env:APPDATA\Hush."
    return
}

foreach ($f in "hush-win.exe", "hushd.exe", "hush.exe") {
    if (-not (Test-Path (Join-Path $here $f))) { throw "missing $f next to install.ps1: run it from the unpacked release" }
}
Stop-Hush
New-Item -ItemType Directory -Force $dest | Out-Null
foreach ($f in "hush-win.exe", "hushd.exe", "hush.exe", "README.md") {
    $src = Join-Path $here $f
    if (Test-Path $src) {
        Copy-Item $src $dest -Force
        Unblock-File (Join-Path $dest $f) -ErrorAction SilentlyContinue  # drop the "downloaded from the internet" mark
    }
}
$app = Join-Path $dest "hush-win.exe"
Set-UserPath $true

$shell = New-Object -ComObject WScript.Shell
$lnk = $shell.CreateShortcut($shortcut)
$lnk.TargetPath = $app
$lnk.WorkingDirectory = $dest
$lnk.Description = "Clipboard and passwords between your own devices"
$lnk.Save()

if (-not $NoAutostart) {
    New-Item -Path $run -Force | Out-Null
    Set-ItemProperty -Path $run -Name "Hush" -Value "`"$app`" --background"
}

Start-Process $app
Write-Host "Hush is installed in $dest and running in the tray."
Write-Host "Open a new terminal to use the hush command. Ctrl+Alt+Shift+V opens the clips picker, Ctrl+Alt+P the passwords."
