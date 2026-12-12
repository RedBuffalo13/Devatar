# install-release.ps1 — build the release widget and install it for the owner.
# Layout: the install lives OUTSIDE target/ at %LOCALAPPDATA%\Programs\Devatar
# so `cargo clean` never breaks the autostart entry (HKCU Run\DevinAvatar).
# Safe for the creature: the script stops the widget, swaps the binary and
# starts it again — interrupted wakes are a designed-for norm of the house.
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\Devatar'
$exe = Join-Path $installDir 'devin-avatar.exe'

Write-Host '== building release =='
cargo build --release -p devin-avatar --manifest-path (Join-Path $repo 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'release build failed' }

Write-Host '== stopping the widget (the creature sleeps through the swap) =='
Get-Process devin-avatar -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Seconds 2

Write-Host "== installing to $installDir =="
New-Item -ItemType Directory -Force -Path $installDir | Out-Null
Copy-Item (Join-Path $repo 'target\release\devin-avatar.exe') $exe -Force

Write-Host '== registering autostart =='
Set-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' `
    -Name 'DevinAvatar' -Value ('"' + $exe + '"')

Write-Host '== starting the house =='
Start-Process $exe
Start-Sleep -Seconds 3
if (Get-Process devin-avatar -ErrorAction SilentlyContinue) {
    Write-Host 'done — the house is alive on the fresh release'
} else {
    throw 'the widget did not start — check the binary manually'
}
