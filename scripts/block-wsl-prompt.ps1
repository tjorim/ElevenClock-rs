# Development-only, for ephemeral Windows 11 CI desktops. Not installed.
# The hosted image can open a WSL terminal or OneDrive setup during an input test.
# Start a program that quietly exits in place of those programs on this runner.
param([switch]$OneDrive)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This changes startup of desktop prompts; it only runs on ephemeral GitHub runners' }
$substitute = Join-Path $env:SystemRoot 'System32\systray.exe'
if (!(Test-Path $substitute)) { throw "$substitute is missing" }
$programs = @('wsl')
if ($OneDrive) { $programs += 'OneDrive', 'OneDriveSetup' }
foreach ($program in $programs) {
    $key = "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\$program.exe"
    New-Item $key -Force | Out-Null
    Set-ItemProperty $key -Name Debugger -Value $substitute
}
$session = (Get-Process -Id $PID).SessionId
Get-Process -Name $programs -ErrorAction SilentlyContinue |
    Where-Object { $_.SessionId -eq $session } | Stop-Process -Force -ErrorAction SilentlyContinue
