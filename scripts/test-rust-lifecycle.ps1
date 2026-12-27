# Development-only hosted lifecycle harness; never part of the installed app.
#
# Exercises the real elevenclock-rs.exe the way a user's session does: quiet login-style
# start, second launch, close-to-background, Exit, and (optionally) Explorer
# kill/restart while measuring processes, threads and handles. It uses only
# public process/window state: the product has no command suite or debug channel.
# Overlay observation (-ObserveOverlays) is informational evidence: overlay counts
# are recorded but never an acceptance check on their own.
# With it, each Explorer restart also records how long the overlays took to come
# back (#51). -RecoveryBoundSeconds turns that into a check, for a reviewed bound.
# -ClickCalendar chooses the ElevenClock calendar in Settings and opens it from the
# visible clock. It moves the pointer and saves preferences: ephemeral runners only.
param(
    [string]$Executable = 'target/x86_64-pc-windows-msvc/debug/elevenclock-rs.exe',
    [string]$OutputDirectory = 'native-evidence/lifecycle',
    [int]$ExplorerRestarts = 3,
    [int]$IdleSeconds = 20,
    [switch]$ObserveOverlays,
    [switch]$ClickCalendar,
    [int]$RecoveryBoundSeconds = 0
)
$ErrorActionPreference = 'Stop'
if ($ClickCalendar) {
    if ($env:GITHUB_ACTIONS -ne 'true') { throw '-ClickCalendar only runs on ephemeral GitHub runners' }
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms
}
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Lifecycle {
    public delegate bool EnumProc(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr parameter);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string className, string title);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr dialog, int id);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int count);
    // Diagnostic: every top-level window of a process, as "class | title | visible".
    public static string[] Describe(uint process) {
        var found = new List<string>();
        EnumWindows((window, parameter) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != process) return true;
            var cls = new StringBuilder(128); var title = new StringBuilder(256);
            GetClassNameW(window, cls, cls.Capacity); GetWindowTextW(window, title, title.Capacity);
            found.Add(cls + " | " + title + " | " + (IsWindowVisible(window) ? "visible" : "hidden"));
            return true;
        }, IntPtr.Zero);
        return found.ToArray();
    }
    // The process' visible Settings window, found by title. A visible overlay can be
    // the process' MainWindowHandle, so that property cannot identify Settings.
    public static IntPtr Settings(uint process) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, parameter) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != process || !IsWindowVisible(window)) return true;
            var title = new StringBuilder(256); GetWindowTextW(window, title, title.Capacity);
            if (title.ToString() == "ElevenClock-rs Settings") { found = window; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
    public static bool Hits(int x, int y, IntPtr window) { return WindowFromPoint(new Point { X = x, Y = y }) == window; }
    public static void Press() {
        mouse_event(2, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(40);
        mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    }
    // The first visible window of a process with this class or title.
    public static IntPtr Find(uint process, string name) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, parameter) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != process || !IsWindowVisible(window)) return true;
            var cls = new StringBuilder(128); var title = new StringBuilder(256);
            GetClassNameW(window, cls, cls.Capacity); GetWindowTextW(window, title, title.Capacity);
            if (cls.ToString() == name || title.ToString() == name) { found = window; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static int Count(uint process, string className, bool visibleOnly) {
        int count = 0;
        EnumWindows((window, parameter) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != process) return true;
            var text = new StringBuilder(128);
            if (GetClassNameW(window, text, text.Capacity) > 0 && text.ToString() == className && (!visibleOnly || IsWindowVisible(window))) count++;
            return true;
        }, IntPtr.Zero);
        return count;
    }
}
'@
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
$results = [ordered]@{ executable = $Executable; steps = [ordered]@{} }
$exe = (Resolve-Path $Executable).Path
$baseline = @(Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
function Others { @(Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | Where-Object { $_.Id -notin $baseline }) }
function Wait-Until([scriptblock]$Condition, [int]$Seconds, [string]$What) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while (!(& $Condition)) {
        if ([DateTime]::UtcNow -ge $deadline) { throw "Timed out: $What" }
        Start-Sleep -Milliseconds 100
    }
}
function Settings-Open([Diagnostics.Process]$P) {
    $P.Refresh()
    return (!$P.HasExited -and [Lifecycle]::Settings([uint32]$P.Id) -ne [IntPtr]::Zero)
}
function Sample([Diagnostics.Process]$P) {
    $P.Refresh()
    [ordered]@{ threads = $P.Threads.Count; handles = $P.HandleCount; workingSetKiB = [int]($P.WorkingSet64 / 1KB); processes = (Others).Count }
}
function Max-Processes([Diagnostics.Process]$P, [int]$Seconds) {
    $max = 0
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        $max = [Math]::Max($max, (Others).Count)
        if ($P.HasExited) { throw 'Application exited unexpectedly' }
        Start-Sleep -Milliseconds 100
    }
    return $max
}
# Like Max-Processes, but also notes when the visible overlay count first gets
# back to $Expected, in milliseconds from $Since (the Explorer kill).
function Watch-Recovery([Diagnostics.Process]$P, [int]$Seconds, [int]$Expected, [Diagnostics.Stopwatch]$Since) {
    $max = 0; $recovered = $null; $counts = @()
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        $max = [Math]::Max($max, (Others).Count)
        if ($P.HasExited) { throw 'Application exited unexpectedly' }
        $count = Overlay-Count $P
        if ($counts.Count -eq 0 -or $counts[-1].count -ne $count) { $counts += [ordered]@{ ms = $Since.ElapsedMilliseconds; count = $count } }
        if ($null -eq $recovered -and $count -ge $Expected) { $recovered = $Since.ElapsedMilliseconds }
        Start-Sleep -Milliseconds 100
    }
    return [ordered]@{ maxProcesses = $max; recoveredMs = $recovered; overlayCounts = $counts }
}
function Overlay-Count([Diagnostics.Process]$P) { [Lifecycle]::Count([uint32]$P.Id, 'ElevenClock-rs.Overlay', $true) }

function Capture-Desktop([string]$Name) {
    $bounds = [Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = New-Object Drawing.Bitmap $bounds.Width, $bounds.Height
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bitmap.Size)
        $bitmap.Save((Join-Path (Resolve-Path $OutputDirectory) "$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
    } finally { $graphics.Dispose(); $bitmap.Dispose() }
}
# Choose a click action (a radio button on the Interaction page) in the real Settings.
function Set-ClickAction([Diagnostics.Process]$P, [int]$Radio) {
    $launch = Start-Process $exe -PassThru
    if (!$launch.WaitForExit(15000)) { $launch.Kill(); throw 'Launch to open Settings did not return' }
    Wait-Until { Settings-Open $P } 15 'Settings for the click action'
    $dialog = [Lifecycle]::Settings([uint32]$P.Id)
    $button = [Lifecycle]::GetDlgItem([Lifecycle]::GetDlgItem($dialog, 116), $Radio)
    if ($button -eq [IntPtr]::Zero) { throw "No click action $Radio in Settings" }
    [Lifecycle]::SendMessageW($button, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # BM_CLICK
    foreach ($id in 1312, 1313, 1318) {
        $state = [Lifecycle]::SendMessageW([Lifecycle]::GetDlgItem([Lifecycle]::GetDlgItem($dialog, 116), $id), 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero).ToInt32()
        if ($state -ne [int]($id -eq $Radio)) { throw "Click action $id has state $state after choosing $Radio" }
    }
    # The Interaction tab, for a look at the page (TCM_SETCURFOCUS).
    [Lifecycle]::SendMessageW([Lifecycle]::GetDlgItem($dialog, 1100), 0x1330, [IntPtr]5, [IntPtr]::Zero) | Out-Null
    Start-Sleep -Milliseconds 500
    Capture-Desktop "settings-interaction-$Radio"
    [Lifecycle]::SendMessageW([Lifecycle]::GetDlgItem($dialog, 1), 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # OK
    Wait-Until { !(Settings-Open $P) } 10 'OK to save and close Settings'
}
function Calendar([Diagnostics.Process]$P) { [Lifecycle]::Find([uint32]$P.Id, 'ElevenClock-rs Calendar') }
function Get-ForegroundName {
    [uint32]$owner = 0
    [Lifecycle]::GetWindowThreadProcessId([Lifecycle]::GetForegroundWindow(), [ref]$owner) | Out-Null
    "$((Get-Process -Id $owner -ErrorAction SilentlyContinue).ProcessName)"
}
# The middle of the visible clock, once nothing covers it.
function Find-Clock([Diagnostics.Process]$P) {
    $clock = [Lifecycle]::Find([uint32]$P.Id, 'ElevenClock-rs.Overlay')
    $rect = New-Object Lifecycle+Rect
    if (![Lifecycle]::GetWindowRect($clock, [ref]$rect)) { throw 'No visible clock to click' }
    $x = [int](($rect.Left + $rect.Right) / 2); $y = [int](($rect.Top + $rect.Bottom) / 2)
    # Windows 11 can open Start by itself after an Explorer restart. While it is open,
    # Windows keeps the taskbar above the clock. The clock takes its place again on a
    # later poll. Escape goes only to those shell panels, which can keep the foreground
    # after they have closed.
    foreach ($attempt in 1..10) {
        if ([Lifecycle]::Hits($x, $y, $clock)) { return $x, $y }
        if ((Get-ForegroundName) -in 'StartMenuExperienceHost', 'SearchHost', 'ShellExperienceHost') { [Windows.Forms.SendKeys]::SendWait('{ESC}') }
        Start-Sleep -Seconds 1
    }
    throw "Another window covers the clock at $x,$y; foreground process: '$(Get-ForegroundName)'"
}
# Click an empty spot of the desktop, as in normal use. On a hosted desktop whose Explorer
# was just restarted, a closed search panel can keep the foreground, and Windows can then
# refuse the calendar the focus. The left edge is outside the runner's own console.
function Click-Desktop {
    $y = [int]([Windows.Forms.Screen]::PrimaryScreen.Bounds.Height * 0.8)
    foreach ($attempt in 1..10) {
        [Lifecycle]::SetCursorPos(3, $y) | Out-Null
        [Lifecycle]::Press()
        Start-Sleep -Milliseconds 500
        if ((Get-ForegroundName) -eq 'explorer') { return }
    }
    throw "A click on the desktop did not activate it; foreground process: '$(Get-ForegroundName)'"
}
function Click-Clock([Diagnostics.Process]$P, [Diagnostics.Stopwatch]$Since) {
    $x, $y = Find-Clock $P
    [Lifecycle]::SetCursorPos($x, $y) | Out-Null
    if ($Since) { $Since.Start() }
    [Lifecycle]::Press()
}

$app = $null
try {
    # 1. Quiet (login-style) start: the clock runs without opening Settings.
    $app = Start-Process $exe -ArgumentList '--startup' -PassThru
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    while ([Lifecycle]::FindWindowW('ElevenClock-rs.Runtime.Host', [NullString]::Value) -eq [IntPtr]::Zero -and !$app.HasExited -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 200 }
    Start-Sleep -Seconds 2
    $app.Refresh()
    $results.steps.startupWindows = @([Lifecycle]::Describe([uint32]$app.Id))
    if ($app.HasExited) { throw "Quiet startup exited with code $($app.ExitCode)" }
    if ([Lifecycle]::Settings([uint32]$app.Id) -ne [IntPtr]::Zero) { throw 'Quiet startup must not open Settings' }
    if ([Lifecycle]::FindWindowW('ElevenClock-rs.Runtime.Host', [NullString]::Value) -eq [IntPtr]::Zero) { throw "Runtime host window missing; windows: $($results.steps.startupWindows -join '; ')" }
    $results.steps.quietStart = 'Process running, no Settings window, host window present'

    # 2. Idle: at most the app plus one discovery helper at any time.
    $first = Sample $app
    $results.steps.startupSample = $first
    $results.steps.maxProcessesWhileIdle = Max-Processes $app $IdleSeconds
    if ($results.steps.maxProcessesWhileIdle -gt 2) { throw "More than one helper at a time: $($results.steps.maxProcessesWhileIdle) processes" }
    $idle = Sample $app
    $results.steps.idleSample = $idle
    if ($ObserveOverlays) { $results.steps.overlaysVisibleAtStart = Overlay-Count $app }

    # 3. A second launch shows Settings in the same process and adds no clock.
    $second = Start-Process $exe -PassThru
    if (!$second.WaitForExit(15000)) { $second.Kill(); throw 'Second launch did not exit' }
    if ($second.ExitCode -ne 0) { throw "Second launch exit code $($second.ExitCode)" }
    Wait-Until { Settings-Open $app } 15 'Settings in the first process'
    if (@(Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | Where-Object { [Lifecycle]::Settings([uint32]$_.Id) -ne [IntPtr]::Zero }).Count -ne 1) { throw 'Expected exactly one Settings window' }
    $results.steps.secondLaunch = 'Existing process showed Settings; the duplicate exited with code 0'

    # 4. Closing Settings keeps the clock running.
    $settings = [Lifecycle]::Settings([uint32]$app.Id)
    if ($settings -eq [IntPtr]::Zero) { throw 'Could not find Settings to close' }
    [Lifecycle]::SendMessageW($settings, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_CLOSE
    Wait-Until { !(Settings-Open $app) -or $app.HasExited } 10 'Settings to close'
    $app.Refresh()
    if ($app.HasExited) { throw 'Closing Settings stopped the application' }
    $results.steps.closeToBackground = 'Settings closed; process kept running'

    # 5. Explorer restarts: the process survives, helpers do not accumulate, and
    #    handles/threads return to their steady state.
    $restarts = @()
    for ($i = 1; $i -le $ExplorerRestarts; $i++) {
        $session = (Get-Process -Id $PID).SessionId
        $old = @(Get-Process explorer -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session })
        $old | Stop-Process -Force
        $sinceKill = [Diagnostics.Stopwatch]::StartNew()
        Start-Sleep -Milliseconds 500
        if ($ObserveOverlays) { $lost = Overlay-Count $app }
        if ([Lifecycle]::FindWindowW('Shell_TrayWnd', [NullString]::Value) -eq [IntPtr]::Zero) {
            # Windows normally restarts the shell itself; start it if it did not.
            Start-Sleep -Seconds 3
            if ([Lifecycle]::FindWindowW('Shell_TrayWnd', [NullString]::Value) -eq [IntPtr]::Zero) { Start-Process explorer.exe | Out-Null }
        }
        Wait-Until { [Lifecycle]::FindWindowW('Shell_TrayWnd', [NullString]::Value) -ne [IntPtr]::Zero } 45 'Explorer taskbar to return'
        $explorerBackMs = $sinceKill.ElapsedMilliseconds
        if ($ObserveOverlays) {
            # Watch long enough to reach the bound even when Explorer is slow.
            $watch = Watch-Recovery $app ([Math]::Max(10, $RecoveryBoundSeconds - [int]($explorerBackMs / 1000) + 1)) $results.steps.overlaysVisibleAtStart $sinceKill
            $maxDuring = $watch.maxProcesses
        } else {
            $maxDuring = Max-Processes $app 10
        }
        $app.Refresh()
        if ($app.HasExited) { throw "Application exited during Explorer restart $i" }
        if ($maxDuring -gt 2) { throw "Helper accumulation during restart ${i}: $maxDuring processes" }
        $entry = [ordered]@{ restart = $i; maxProcesses = $maxDuring; after = (Sample $app) }
        if ($ObserveOverlays) {
            $entry.overlaysRightAfterLoss = $lost; $entry.overlaysAfterRecovery = Overlay-Count $app
            $entry.explorerBackMs = $explorerBackMs; $entry.overlaysRecoveredMs = $watch.recoveredMs; $entry.overlayCounts = $watch.overlayCounts
        }
        $restarts += $entry
        if ($ObserveOverlays -and $RecoveryBoundSeconds -gt 0 -and ($null -eq $watch.recoveredMs -or $watch.recoveredMs -gt $RecoveryBoundSeconds * 1000)) {
            $results.steps.explorerRestarts = $restarts
            throw "Overlays did not recover within $RecoveryBoundSeconds s of Explorer restart $i"
        }
    }
    $results.steps.explorerRestarts = $restarts
    if ($ExplorerRestarts -gt 0) {
        Start-Sleep -Seconds 5
        $final = Sample $app
        $results.steps.afterRestartsSample = $final
        # The first recovery recreates overlays and their graphics resources once
        # (+41..+44 handles measured on hosted and desktop Windows 11), then counts
        # plateau. Bound that step, and judge accumulation from the first recovery.
        $settled = $restarts[0].after
        if ($settled.handles -gt $idle.handles + 80) { throw "Handle step at the first Explorer restart: $($idle.handles) -> $($settled.handles)" }
        if ($settled.threads -gt $idle.threads + 8) { throw "Thread step at the first Explorer restart: $($idle.threads) -> $($settled.threads)" }
        if ($final.handles -gt $settled.handles + 40) { throw "Handle growth across Explorer restarts: $($settled.handles) -> $($final.handles)" }
        if ($final.threads -gt $settled.threads + 4) { throw "Thread growth across Explorer restarts: $($settled.threads) -> $($final.threads)" }
        if ($final.processes -gt 1) { throw "Helper processes remain: $($final.processes)" }
    }

    # 6. The ElevenClock calendar, chosen in Settings and opened from the real clock.
    if ($ClickCalendar) {
        [Lifecycle]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
        $preferences = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs/preferences.dat'
        $steps = [ordered]@{}
        $results.steps.calendar = $steps
        try {
            Wait-Until { (Overlay-Count $app) -gt 0 } 20 'a visible clock'
            Find-Clock $app | Out-Null
            Set-ClickAction $app 1318
            if ((Get-Content $preferences -Raw) -notmatch '"app_calendar"\s*:\s*true') { throw 'The chosen calendar was not saved' }

            Click-Desktop
            $since = [Diagnostics.Stopwatch]::new()
            Click-Clock $app $since
            # Includes 40 ms with the button down and polling: evidence, not a limit.
            while ((Calendar $app) -eq [IntPtr]::Zero -and $since.ElapsedMilliseconds -lt 5000) { Start-Sleep -Milliseconds 5 }
            $steps.clickToWindowMs = $since.ElapsedMilliseconds
            $window = Calendar $app
            if ($window -eq [IntPtr]::Zero) { throw 'A click on the clock did not open the calendar' }
            Start-Sleep -Milliseconds 500
            if ([Lifecycle]::GetForegroundWindow() -ne $window) { throw "The calendar did not get the focus after a click on the clock; foreground process: '$(Get-ForegroundName)'" }
            Capture-Desktop 'calendar-from-clock'
            Click-Clock $app
            Wait-Until { (Calendar $app) -eq [IntPtr]::Zero } 5 'a second click on the clock to close the calendar'
            Start-Sleep -Milliseconds 600
            if ((Calendar $app) -ne [IntPtr]::Zero) { throw 'The click that closed the calendar opened it again' }

            # One click can be slow for reasons outside the app, so more are timed.
            $steps.moreClicksToWindowMs = @(foreach ($click in 1..6) {
                $since = [Diagnostics.Stopwatch]::new()
                Click-Clock $app $since
                while ((Calendar $app) -eq [IntPtr]::Zero -and $since.ElapsedMilliseconds -lt 5000) { Start-Sleep -Milliseconds 5 }
                $since.ElapsedMilliseconds
                if ((Calendar $app) -eq [IntPtr]::Zero) { throw "Click $click on the clock did not open the calendar again" }
                Start-Sleep -Milliseconds 500
                Click-Clock $app
                Wait-Until { (Calendar $app) -eq [IntPtr]::Zero } 5 "click $click to close the calendar"
                Start-Sleep -Milliseconds 600
            })

            $element = [Windows.Automation.AutomationElement]::FromHandle([Lifecycle]::Find([uint32]$app.Id, 'ElevenClock-rs.Overlay'))
            $id = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::AutomationIdProperty, 'ElevenClock-rs.Clock')
            $element = $element.FindFirst([Windows.Automation.TreeScope]::Subtree, $id)
            if (!$element) { throw 'UI Automation does not find the clock' }
            if ($element.Current.HelpText -ne 'Opens the ElevenClock calendar') { throw "Help text is '$($element.Current.HelpText)'" }
            $element.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
            Wait-Until { (Calendar $app) -ne [IntPtr]::Zero } 5 'Invoke to open the calendar'
            Start-Sleep -Milliseconds 500
            $steps.focusAfterInvoke = [Lifecycle]::GetForegroundWindow() -eq (Calendar $app) # Windows may refuse it
            if ((Calendar $app) -eq [IntPtr]::Zero) { throw 'The calendar opened by Invoke did not stay' }
            Click-Clock $app
            Wait-Until { (Calendar $app) -eq [IntPtr]::Zero } 5 'a click on the clock to close the calendar opened by Invoke'

            Set-ClickAction $app 1312
            if ((Get-Content $preferences -Raw) -match 'app_calendar') { throw 'The Windows calendar was not saved' }
            if ($element.Current.HelpText -ne 'Opens the Windows calendar and notifications') { throw "Help text is '$($element.Current.HelpText)' after going back" }
        } catch {
            $steps.windows = @([Lifecycle]::Describe([uint32]$app.Id))
            Capture-Desktop 'calendar-failure'
            throw
        }
        Write-Host "Calendar from the clock: $($steps.clickToWindowMs) ms from click to window, then $($steps.moreClicksToWindowMs -join ', ') ms, focus after Invoke: $($steps.focusAfterInvoke)"
    }

    # 7. Exit through Settings stops the application and everything it started.
    $third = Start-Process $exe -PassThru
    if (!$third.WaitForExit(15000)) { $third.Kill(); throw 'Launch before Exit did not return' }
    Wait-Until { Settings-Open $app } 15 'Settings before Exit'
    [Lifecycle]::SendMessageW([Lifecycle]::GetDlgItem([Lifecycle]::Settings([uint32]$app.Id), 1003), 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    if (!$app.WaitForExit(15000)) { throw 'Exit did not stop the application' }
    if ($app.ExitCode -ne 0) { throw "Exit code $($app.ExitCode)" }
    Wait-Until { (Others).Count -eq 0 } 10 'all helper processes to be gone'
    $results.steps.exit = 'Exit code 0; no elevenclock-rs process remained'
    if ([Lifecycle]::FindWindowW('Shell_TrayWnd', [NullString]::Value) -eq [IntPtr]::Zero) { throw 'Explorer taskbar missing after Exit' }
} finally {
    if ($app -and !$app.HasExited) { $app.Kill() }
    Others | ForEach-Object { try { $_.Kill() } catch { } }
    $results | ConvertTo-Json -Depth 8 | Set-Content -Encoding UTF8 (Join-Path $OutputDirectory 'lifecycle.json')
}
