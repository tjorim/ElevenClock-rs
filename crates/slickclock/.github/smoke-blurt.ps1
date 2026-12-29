# Start the real program and use it from the outside.
param([string]$Exe)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
function Send([string]$Line) { Start-Process $Exe -ArgumentList $Line -Wait }
function Wait-Until([string]$What, [scriptblock]$Test) {
    foreach ($i in 1..50) { if (& $Test) { "ok: $What"; return }; Start-Sleep -Milliseconds 200 }
    throw "Failed: $What"
}

$blurt = Start-Process $Exe -PassThru
Wait-Until 'writes its options file' { Test-Path "$env:APPDATA\Blurt\blurt.ini" }
Start-Sleep 1
if ($blurt.HasExited) { throw "Blurt stopped by itself with code $($blurt.ExitCode)" }

Set-Clipboard 'before'
Send 'clip hello from a second copy'
Wait-Until 'runs a line sent by a second copy' { (Get-Clipboard -Raw) -eq 'hello from a second copy' }

Send 'np'
Wait-Until 'opens a program' { Get-Process notepad -ErrorAction SilentlyContinue }
Get-Process notepad | Stop-Process -Force

Send 'setup'
Send 'jot'
Start-Sleep 1
if ($blurt.HasExited) { throw 'Blurt stopped while opening its windows' }

Send 'quit'
Wait-Until 'quits when asked' { $blurt.HasExited }
if ($blurt.ExitCode -ne 0) { throw "Blurt ended with code $($blurt.ExitCode)" }
