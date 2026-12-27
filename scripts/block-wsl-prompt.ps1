# Development-only, for ephemeral Windows 11 CI desktops. Not installed.
# The hosted image opens an offer to install WSL at a random moment, and that terminal takes
# the focus from whatever desktop test is running. Starts a program that shows nothing and
# exits in place of wsl.exe.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This changes how the machine starts wsl.exe; it only runs on ephemeral GitHub runners' }
$substitute = Join-Path $env:SystemRoot 'System32\systray.exe'
if (!(Test-Path $substitute)) { throw "$substitute is missing" }
$key = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\wsl.exe'
New-Item $key -Force | Out-Null
Set-ItemProperty $key -Name Debugger -Value $substitute
# One that is already open.
Get-Process wsl -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
