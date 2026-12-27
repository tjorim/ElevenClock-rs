# Compares three builds of the calendar pop-up (issues #239 and #240) on a disposable
# GitHub desktop: the app's own renderer, GPUI and windows-reactor.
#
# A version that fails a check is a result, so it is recorded and does not stop the run.
# The script fails only when no version opened at all, because then the harness is broken.
param(
    [string[]]$Only = @('calendar-custom', 'calendar-gpui', 'calendar-winui'),
    [int]$StartRuns = 7,
    [int]$IdleSeconds = 10,
    [string]$OutputDirectory = ''
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This sends real keys and clicks; it only runs on GitHub runners' }
$root = Split-Path -Parent $PSScriptRoot
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $root 'results-calendar' }
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Cal {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    delegate bool EnumProc(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr window, int index);
    [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process, uint kind);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, uint x, uint y, uint data, IntPtr extra);
    [DllImport("user32.dll")] static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
    public static IntPtr Find(int process, string title) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, parameter) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != (uint)process || !IsWindowVisible(window)) return true;
            var text = new StringBuilder(256); GetWindowTextW(window, text, text.Capacity);
            if (text.ToString() == title) { found = window; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static bool Activate(IntPtr window) {
        keybd_event(0x87, 0, 0, IntPtr.Zero); keybd_event(0x87, 0, 2, IntPtr.Zero); // F24
        SetForegroundWindow(window);
        System.Threading.Thread.Sleep(200);
        return GetForegroundWindow() == window;
    }
    public static void Click(int x, int y) {
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(80);
        mouse_event(2, 0, 0, 0, IntPtr.Zero);
        System.Threading.Thread.Sleep(40);
        mouse_event(4, 0, 0, 0, IntPtr.Zero);
        System.Threading.Thread.Sleep(250);
    }
}
'@
[Cal]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
$uia = [Windows.Automation.AutomationElement]
$title = 'ElevenClock-rs Calendar'
$today = '2026-12-27' # a Sunday in ISO week 52, with week 53 on the next row

function Save-Screen([string]$Name) {
    $b = [Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = New-Object Drawing.Bitmap $b.Width, $b.Height
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
        $bitmap.Save((Join-Path $OutputDirectory "$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
    } finally { $graphics.Dispose(); $bitmap.Dispose() }
}

function Start-Calendar([string]$Name, [string[]]$Arguments = @()) {
    $resultFile = Join-Path $env:RUNNER_TEMP "calendar-$([guid]::NewGuid()).txt"
    $all = @('--today', $today, '--result-file', $resultFile) + $Arguments
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process (Join-Path $root "target\release\$Name.exe") -ArgumentList $all -PassThru
    $null = $process.Handle # keep the handle, so the exit code stays readable
    $window = [IntPtr]::Zero
    while ($window -eq [IntPtr]::Zero -and -not $process.HasExited -and $watch.ElapsedMilliseconds -lt 15000) {
        $window = [Cal]::Find($process.Id, $title)
        if ($window -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 2 }
    }
    [pscustomobject]@{ Process = $process; Window = $window; Milliseconds = $watch.Elapsed.TotalMilliseconds; ResultFile = $resultFile }
}

function Stop-Calendar($Run) {
    if (-not $Run.Process.HasExited) { $Run.Process.Kill(); $null = $Run.Process.WaitForExit(3000) }
}

# How the process ended by itself, and which day it reported.
function Wait-Result($Run) {
    $closed = $Run.Process.WaitForExit(4000)
    $text = if (Test-Path $Run.ResultFile) { "$(Get-Content $Run.ResultFile -Raw)".Trim() } else { 'no result' }
    $exit = if ($closed) { '0x{0:X8}' -f $Run.Process.ExitCode } else { 'did not close' }
    Stop-Calendar $Run
    [ordered]@{ selected = $text -replace '^selected=', ''; exit = $exit }
}

function Get-Use($Process) {
    $Process.Refresh()
    $counter = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $($Process.Id)"
    [ordered]@{
        privateWorkingSetMiB = [math]::Round($counter.WorkingSetPrivate / 1MB, 2)
        privateCommitMiB = [math]::Round($Process.PrivateMemorySize64 / 1MB, 2)
        handles = $Process.HandleCount
        gdi = [Cal]::GetGuiResources($Process.Handle, 0)
        user = [Cal]::GetGuiResources($Process.Handle, 1)
    }
}

function Read-Named([IntPtr]$Window) {
    foreach ($element in $uia::FromHandle($Window).FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition)) {
        try {
            if ($element.Current.Name) {
                [pscustomobject]@{ Element = $element; Type = $element.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''; Name = $element.Current.Name }
            }
        } catch [Windows.Automation.ElementNotAvailableException] { }
    }
}

# GPUI builds its accessibility tree only after the first request, so ask until it is there.
function Get-Named([IntPtr]$Window) {
    foreach ($i in 1..5) {
        $found = @(Read-Named $Window)
        if ($found.Count -gt 3) { break }
        Start-Sleep -Milliseconds 200
    }
    $found
}

# Clicks a control by its accessible name, or, when it has none, at the place the shared
# layout puts it (96-DPI units from the window's corner).
function Invoke-Click($Run, [string]$Name, [int]$X, [int]$Y) {
    $element = @(Get-Named $Run.Window | Where-Object Name -eq $Name)[0]
    if ($element -and -not $element.Element.Current.BoundingRectangle.IsEmpty) {
        $r = $element.Element.Current.BoundingRectangle
        [Cal]::Click([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2))
        return 'by name'
    }
    $rect = New-Object Cal+Rect
    [Cal]::GetWindowRect($Run.Window, [ref]$rect) | Out-Null
    $scale = [Cal]::GetDpiForWindow($Run.Window) / 96
    [Cal]::Click([int]($rect.Left + $X * $scale), [int]($rect.Top + $Y * $scale))
    'by position'
}

function Get-Stats($Values) {
    $sorted = @($Values | Sort-Object)
    if (-not $sorted) { return $null }
    [ordered]@{ median = [math]::Round($sorted[[int][math]::Floor($sorted.Count / 2)], 1); min = [math]::Round($sorted[0], 1); max = [math]::Round($sorted[-1], 1) }
}

# Runs one named check; an exception becomes its recorded result.
# The parameter names stay distinct, because the check sees this function's variables.
function Add-Check($CheckTarget, [string]$CheckName, [scriptblock]$Check) {
    try { $CheckTarget[$CheckName] = & $Check } catch { $CheckTarget[$CheckName] = "error: $_" }
}

# The hosted ARM image can start with first-run setup in front of the desktop.
$session = (Get-Process -Id $PID).SessionId
Get-Process -Name UserOOBEBroker, CloudExperienceHostBroker, CloudExperienceHost -ErrorAction SilentlyContinue |
    Where-Object SessionId -eq $session | Stop-Process -Force
Start-Sleep -Seconds 2
$setup = @()
foreach ($i in 1..10) {
    [uint32]$ownerId = 0
    [Cal]::GetWindowThreadProcessId([Cal]::GetForegroundWindow(), [ref]$ownerId) | Out-Null
    $owner = (Get-Process -Id $ownerId -ErrorAction SilentlyContinue).ProcessName
    $setup += "$owner"
    if ($owner -notmatch 'OOBE|Privacy|WWAHost|CloudExperience') { break }
    if ($i -le 6) { [Windows.Forms.SendKeys]::SendWait('{ENTER}') } else { Stop-Process -Id $ownerId -Force }
    Start-Sleep -Milliseconds 1500
}
# Windows opens the Start menu after first-run setup; it would cover every window.
Start-Sleep -Seconds 3
foreach ($i in 1..6) {
    [uint32]$ownerId = 0
    [Cal]::GetWindowThreadProcessId([Cal]::GetForegroundWindow(), [ref]$ownerId) | Out-Null
    $owner = (Get-Process -Id $ownerId -ErrorAction SilentlyContinue).ProcessName
    $setup += "$owner"
    if ($owner -notmatch 'SearchHost|StartMenu|ShellExperience|ShellHost') { break }
    [Windows.Forms.SendKeys]::SendWait('{ESC}')
    Start-Sleep -Milliseconds 1000
}
$os = Get-CimInstance Win32_OperatingSystem
$work = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$report = [ordered]@{ os = "$($os.Caption) $($os.Version) $($os.OSArchitecture)"; firstRunSetup = $setup; versions = [ordered]@{} }
Save-Screen 'desktop'

foreach ($name in $Only) {
    Write-Host "== $name"
    $result = [ordered]@{ exeBytes = (Get-Item (Join-Path $root "target\release\$name.exe") -ErrorAction SilentlyContinue).Length }
    $report.versions[$name] = $result

    $run = Start-Calendar $name @('--theme', 'light', '--no-dismiss')
    $result.opens = $run.Window -ne [IntPtr]::Zero
    if (-not $result.opens) {
        $result.exit = if ($run.Process.HasExited) { '0x{0:X8}' -f $run.Process.ExitCode } else { 'running without a window' }
        Save-Screen "$name-did-not-open"
        Stop-Calendar $run
        continue
    }
    Start-Sleep -Milliseconds 800
    Add-Check $result 'window' {
        $rect = New-Object Cal+Rect
        [Cal]::GetWindowRect($run.Window, [ref]$rect) | Out-Null
        $style = [Cal]::GetWindowLongW($run.Window, -16)
        $extended = [Cal]::GetWindowLongW($run.Window, -20)
        [ordered]@{
            hasKeyboardOnOpen = [Cal]::GetForegroundWindow() -eq $run.Window
            borderless = ($style -band 0xC00000) -ne 0xC00000
            topmost = ($extended -band 0x8) -ne 0
            hiddenFromTaskbar = ($extended -band 0x80) -ne 0 -and ($extended -band 0x40000) -eq 0
            insideWorkArea = $rect.Left -ge $work.Left -and $rect.Top -ge $work.Top -and $rect.Right -le $work.Right -and $rect.Bottom -le $work.Bottom
            size = "$($rect.Right - $rect.Left)x$($rect.Bottom - $rect.Top)"
        }
    }
    Save-Screen "$name-light"
    Add-Check $result 'names' { @(Get-Named $run.Window | ForEach-Object { "$($_.Type): $($_.Name)" }) }
    Stop-Calendar $run

    $run = Start-Calendar $name @('--theme', 'dark', '--no-dismiss')
    Start-Sleep -Milliseconds 800
    Save-Screen "$name-dark"
    Stop-Calendar $run

    # 27 Dec, next day 28 Dec, next week 4 Jan, month back 4 Dec, start of week 30 Nov.
    Add-Check $result 'keyboard' {
        $run = Start-Calendar $name @('--no-dismiss')
        Start-Sleep -Milliseconds 600
        $front = [Cal]::Activate($run.Window)
        foreach ($key in '{RIGHT}', '{DOWN}', '{PGUP}', '{HOME}', '{ESC}') {
            [Windows.Forms.SendKeys]::SendWait($key)
            Start-Sleep -Milliseconds 150
        }
        $end = Wait-Result $run
        [ordered]@{ inFront = $front; selected = $end.selected; exit = $end.exit; ok = $end.selected -eq '2026-11-30' -and $end.exit -eq '0x00000000' }
    }
    # 9 December, then the next month: 9 January.
    Add-Check $result 'mouse' {
        $run = Start-Calendar $name @('--no-dismiss')
        Start-Sleep -Milliseconds 600
        $front = [Cal]::Activate($run.Window)
        $day = Invoke-Click $run '9 December 2026' 137 125
        $next = Invoke-Click $run 'Next month' 276 28
        [Windows.Forms.SendKeys]::SendWait('{ESC}')
        $end = Wait-Result $run
        [ordered]@{ inFront = $front; found = "$day, $next"; selected = $end.selected; exit = $end.exit; ok = $end.selected -eq '2027-01-09' -and $end.exit -eq '0x00000000' }
    }
    Add-Check $result 'clickElsewhere' {
        $run = Start-Calendar $name
        Start-Sleep -Milliseconds 600
        $front = [Cal]::Activate($run.Window)
        $alive = -not $run.Process.HasExited
        [Cal]::Click(6, [int]($work.Height / 2))
        $end = Wait-Result $run
        [ordered]@{ openBefore = $alive; inFront = $front; exit = $end.exit; ok = $alive -and $end.exit -eq '0x00000000' }
    }

    # Shared virtual machine: compare the versions with each other only.
    Add-Check $result 'startMs' {
        Get-Stats @(for ($i = 0; $i -lt $StartRuns; $i++) {
            $run = Start-Calendar $name @('--no-dismiss')
            if ($run.Window -ne [IntPtr]::Zero) { $run.Milliseconds }
            Start-Sleep -Milliseconds 300
            Stop-Calendar $run
        })
    }
    Add-Check $result 'open' {
        $run = Start-Calendar $name @('--no-dismiss')
        Start-Sleep -Seconds 2
        $run.Process.Refresh()
        $before = $run.Process.TotalProcessorTime.TotalMilliseconds
        $watch = [Diagnostics.Stopwatch]::StartNew()
        Start-Sleep -Seconds $IdleSeconds
        $run.Process.Refresh()
        $cpu = ($run.Process.TotalProcessorTime.TotalMilliseconds - $before) / $watch.ElapsedMilliseconds * 100
        $use = Get-Use $run.Process
        $use.idleCpuPercentOfOneCore = [math]::Round($cpu, 2)
        Stop-Calendar $run
        $use
    }
    # What stays behind in one process with the calendar closed, after 2 and after 22 more opens.
    foreach ($cycles in 2, 22) {
        Add-Check $result "closedAfter$cycles" {
            $run = Start-Calendar $name @('--no-dismiss', '--cycles', "$cycles")
            $gone = 0
            $watch = [Diagnostics.Stopwatch]::StartNew()
            while ($gone -lt 15 -and -not $run.Process.HasExited -and $watch.Elapsed.TotalSeconds -lt 45) {
                Start-Sleep -Milliseconds 100
                if ([Cal]::Find($run.Process.Id, $title) -eq [IntPtr]::Zero) { $gone++ } else { $gone = 0 }
            }
            if ($run.Process.HasExited) { return "exited 0x$('{0:X8}' -f $run.Process.ExitCode)" }
            if ($gone -lt 15) { Stop-Calendar $run; return 'the window did not stay closed' }
            Start-Sleep -Seconds 1
            $use = Get-Use $run.Process
            Stop-Calendar $run
            $use
        }
    }
    Get-Process -Name $name -ErrorAction SilentlyContinue | Stop-Process -Force
    $report | ConvertTo-Json -Depth 8 | Set-Content (Join-Path $OutputDirectory 'calendars.json')
}

$rows = [ordered]@{
    'Program' = { param($r) '{0:N1} MB' -f ($r.exeBytes / 1MB) }
    'Window visible' = { param($r) "$($r.startMs.median) ms ($($r.startMs.min) to $($r.startMs.max))" }
    'Memory while open (private working set)' = { param($r) "$($r.open.privateWorkingSetMiB) MiB" }
    'Memory while open (private commit)' = { param($r) "$($r.open.privateCommitMiB) MiB" }
    'Idle CPU, % of one core' = { param($r) $r.open.idleCpuPercentOfOneCore }
    'Closed after 2 opens: memory, handles, GDI, USER' = { param($r) $c = $r.closedAfter2; if ($c -is [string]) { $c } else { "$($c.privateWorkingSetMiB) MiB, $($c.handles), $($c.gdi), $($c.user)" } }
    'Closed after 22 opens: memory, handles, GDI, USER' = { param($r) $c = $r.closedAfter22; if ($c -is [string]) { $c } else { "$($c.privateWorkingSetMiB) MiB, $($c.handles), $($c.gdi), $($c.user)" } }
    'Has the keyboard when opened' = { param($r) $r.window.hasKeyboardOnOpen }
    'Borderless, topmost, hidden from taskbar' = { param($r) "$($r.window.borderless), $($r.window.topmost), $($r.window.hiddenFromTaskbar)" }
    'Size, inside work area' = { param($r) "$($r.window.size), $($r.window.insideWorkArea)" }
    'Keyboard' = { param($r) if ($r.keyboard -is [string]) { $r.keyboard } else { "$($r.keyboard.ok) ($($r.keyboard.selected), $($r.keyboard.exit), in front: $($r.keyboard.inFront))" } }
    'Mouse' = { param($r) if ($r.mouse -is [string]) { $r.mouse } else { "$($r.mouse.ok) ($($r.mouse.selected), $($r.mouse.exit), $($r.mouse.found))" } }
    'Closes on a click elsewhere' = { param($r) if ($r.clickElsewhere -is [string]) { $r.clickElsewhere } else { "$($r.clickElsewhere.ok) ($($r.clickElsewhere.exit))" } }
    'Named elements for a screen reader' = { param($r) @($r.names).Count }
}
$names = @($report.versions.Keys)
$lines = @('### Calendar pop-up comparison', '', $report.os, '', "| | $($names -join ' | ') |", "| --- |$(' --- |' * $names.Count)")
foreach ($label in $rows.Keys) {
    $cells = foreach ($name in $names) {
        $r = $report.versions[$name]
        if ($r.opens) { "$(& $rows[$label] $r)" } else { "did not open: $($r.exit)" }
    }
    $lines += "| $label | $($cells -join ' | ') |"
}
$lines | Tee-Object -FilePath (Join-Path $OutputDirectory 'calendars.md')
if ($env:GITHUB_STEP_SUMMARY) { $lines | Add-Content $env:GITHUB_STEP_SUMMARY }
$report | ConvertTo-Json -Depth 8 | Tee-Object -FilePath (Join-Path $OutputDirectory 'calendars.json')
if (-not @($names | Where-Object { $report.versions[$_].opens })) { throw 'No version opened, so this run says nothing about them' }
