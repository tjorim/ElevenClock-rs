# Start the real program and use its command bar from the outside.
param([Parameter(Mandatory)][string]$Exe, [switch]$DisposableAccount)
if (!$DisposableAccount) { throw 'Use only on a disposable account. This test changes the clipboard and writes user settings.' }
if (Get-Process notepad, blurt, slickclock -ErrorAction SilentlyContinue) { throw 'Close Notepad and any running command bars before testing.' }
$env:APPDATA = Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
function Send([string]$Line) { Start-Process $Exe -ArgumentList $Line -Wait }
function Wait-Until([string]$What, [scriptblock]$Test) {
    foreach ($i in 1..50) { if (& $Test) { "ok: $What"; return }; Start-Sleep -Milliseconds 200 }
    throw "Failed: $What"
}

# Notes from before version 0.3.
New-Item -ItemType Directory "$env:APPDATA\Blurt" -Force | Out-Null
Set-Content "$env:APPDATA\Blurt\jot.txt" 'old notes'

$app = Start-Process $Exe -PassThru
Wait-Until 'writes its settings' { Test-Path "$env:APPDATA\SlickClock\settings.json" }
Wait-Until 'brings over old notes' { (Get-Content "$env:APPDATA\SlickClock\notes.txt") -eq 'old notes' }
Start-Sleep 1
if ($app.HasExited) { throw "$Exe stopped by itself with code $($app.ExitCode)" }

Set-Clipboard 'before'
Send 'clip hello from a second copy'
Wait-Until 'runs a line sent by a second copy' { (Get-Clipboard -Raw) -eq 'hello from a second copy' }

Send 'np'
Wait-Until 'opens a program' { Get-Process notepad -ErrorAction SilentlyContinue }
Get-Process notepad | Stop-Process -Force

Send 'setup'
Send 'jot'
Start-Sleep 1
if ($app.HasExited) { throw "$Exe stopped while opening its windows" }

Send 'quit'
Wait-Until 'quits when asked' { $app.HasExited }
if ($app.ExitCode -ne 0) { throw "$Exe ended with code $($app.ExitCode)" }
