# Exercise both hosts and the command line they share on a disposable Windows account.
param(
    [Parameter(Mandatory)][string]$Blurt,
    [Parameter(Mandatory)][string]$SlickClock,
    [switch]$DisposableAccount
)
$ErrorActionPreference = 'Stop'
if (!$DisposableAccount) { throw 'Use a disposable account. This test changes the clipboard and writes user settings.' }
if (Get-Process notepad, blurt, slickclock, elevenclock-rs -ErrorAction SilentlyContinue) {
    throw 'Close Notepad and any running clocks or command bars before testing.'
}
$Blurt = (Resolve-Path -LiteralPath $Blurt).Path
$SlickClock = (Resolve-Path -LiteralPath $SlickClock).Path
$oldAppData = $env:APPDATA
$testAppData = Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$processes = [System.Collections.Generic.List[System.Diagnostics.Process]]::new()

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class CommandBarSmoke {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindow(string windowClass, string title);
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    public static bool OwnsWindow(int process, string windowClass) {
        GetWindowThreadProcessId(FindWindow(windowClass, null), out int owner);
        return owner == process;
    }
}
'@

function Wait-Until([string]$What, [scriptblock]$Test) {
    foreach ($i in 1..75) {
        if (& $Test) { Write-Host "ok: $What"; return }
        Start-Sleep -Milliseconds 200
    }
    throw "Failed: $What"
}

function Send-Line([string]$Exe, [string]$Line) {
    $sender = Start-Process $Exe -ArgumentList $Line -PassThru
    $processes.Add($sender)
    if (!$sender.WaitForExit(12000) -or $sender.ExitCode -ne 0) {
        throw "$Exe did not forward command '$Line' successfully"
    }
}

function Test-ClipboardLine([string]$Exe, [string]$Text) {
    Set-Clipboard 'before'
    Send-Line $Exe "clip $Text"
    Wait-Until 'the running bar executes the forwarded line' { (Get-Clipboard -Raw) -ceq $Text }
}

function Stop-Bar([string]$Exe, [System.Diagnostics.Process]$App) {
    Send-Line $Exe 'quit'
    Wait-Until 'the host quits on request' { $App.HasExited }
    if ($App.ExitCode -ne 0) { throw "$Exe ended with code $($App.ExitCode)" }
}

try {
    $env:APPDATA = $testAppData
    New-Item -ItemType Directory "$testAppData/Blurt", "$testAppData/SlickClock" -Force | Out-Null
    Set-Content "$testAppData/Blurt/jot.txt" 'old notes'
    Set-Content "$testAppData/SlickClock/slickclock.ini" 'clock=off'

    $app = Start-Process $Blurt -PassThru
    $processes.Add($app)
    Wait-Until 'standalone Blurt owns the bar' { [CommandBarSmoke]::OwnsWindow($app.Id, 'BlurtBar') }
    $settings = Get-Content "$testAppData/SlickClock/settings.json" -Raw | ConvertFrom-Json
    if ($settings.clock) { throw 'The old SlickClock clock switch was not migrated' }
    if ((Get-Content "$testAppData/SlickClock/notes.txt") -ne 'old notes') {
        throw 'Blurt did not migrate the old notes'
    }
    Test-ClipboardLine $Blurt 'from a second standalone Blurt'
    Send-Line $Blurt 'np'
    Wait-Until 'runs a starter word' { Get-Process notepad -ErrorAction SilentlyContinue }
    Get-Process notepad | Stop-Process -Force

    Send-Line $Blurt 'setup'
    Wait-Until 'standalone Blurt opens its own settings' { [CommandBarSmoke]::OwnsWindow($app.Id, 'BlurtOptions') }
    Send-Line $Blurt 'jot'
    Wait-Until 'standalone Blurt opens notes' { [CommandBarSmoke]::OwnsWindow($app.Id, 'BlurtNotes') }
    Stop-Bar $Blurt $app

    # A host change should reuse the migrated files even if the old ones changed.
    Set-Content "$testAppData/Blurt/jot.txt" 'changed legacy notes'
    $app = Start-Process $SlickClock -ArgumentList '--startup' -PassThru
    $processes.Add($app)
    Wait-Until 'SlickClock owns the bar with its clock off' { [CommandBarSmoke]::OwnsWindow($app.Id, 'BlurtBar') }
    if ((Get-Content "$testAppData/SlickClock/notes.txt") -ne 'old notes') {
        throw 'SlickClock re-imported the old notes'
    }
    Test-ClipboardLine $SlickClock 'from another SlickClock invocation'
    Test-ClipboardLine $Blurt 'from Blurt with "a path and 日本語"'
    Send-Line $Blurt 'setup'
    Wait-Until 'the hosted bar opens the shared settings window' {
        [CommandBarSmoke]::OwnsWindow($app.Id, 'ElevenClock-rs.Settings')
    }
    Send-Line $Blurt 'jot'
    Wait-Until 'the hosted bar opens notes' { [CommandBarSmoke]::OwnsWindow($app.Id, 'BlurtNotes') }
    Stop-Bar $Blurt $app
} finally {
    foreach ($process in $processes) {
        if (!$process.HasExited) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
        $process.Dispose()
    }
    Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    $env:APPDATA = $oldAppData
    Remove-Item -LiteralPath $testAppData -Recurse -Force -ErrorAction SilentlyContinue
}
