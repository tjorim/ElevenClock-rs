# Development-only calendar pop-up test on an ephemeral Windows CI desktop. Not installed.
# Drives the calendar_popup example with real keys and clicks. A privacy screen at desktop
# startup is handled earlier by test-rust-taskbar.ps1 -PrepareHostedDesktop.
param(
    [string]$Executable = 'target/x86_64-pc-windows-msvc/debug/examples/calendar_popup.exe',
    [string]$OutputDirectory = 'native-evidence/calendar',
    # Scale: only the views at the display scale that test-rust-calendar-display.ps1
    # has set, which is $Percent.
    [ValidateSet('All', 'Scale')][string]$Part = 'All',
    [int]$Percent = 100
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This sends real keys and clicks; it only runs on ephemeral GitHub runners' }
Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class CalendarEvidence {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct Mouse { public int X, Y; public uint Data, Flags, Time; public IntPtr Extra; }
    [StructLayout(LayoutKind.Explicit, Size=40)] public struct Input { [FieldOffset(0)] public uint Type; [FieldOffset(8)] public Mouse Mouse; }
    delegate bool EnumProc(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr parameter);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr window, int index);
    [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process, uint kind);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(int process);
    [DllImport("user32.dll")] public static extern bool LockSetForegroundWindow(uint code);
    [DllImport("user32.dll")] public static extern bool OpenClipboard(IntPtr window);
    [DllImport("user32.dll")] public static extern bool CloseClipboard();
    [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] inputs, int size);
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
    public static bool Hits(int x, int y, IntPtr window) { return WindowFromPoint(new Point { X = x, Y = y }) == window; }
    static void Button(uint flags) {
        if (SendInput(1, new [] { new Input { Mouse = new Mouse { Flags = flags } } }, Marshal.SizeOf(typeof(Input))) != 1)
            throw new InvalidOperationException("Harness click failed");
    }
    // One message of the wheel; positive is away from the user.
    public static void Wheel(int delta) {
        var input = new Input { Mouse = new Mouse { Data = unchecked((uint)delta), Flags = 0x0800 } };
        if (SendInput(1, new [] { input }, Marshal.SizeOf(typeof(Input))) != 1)
            throw new InvalidOperationException("Harness wheel failed");
    }
    public static void Press() {
        Button(2);
        System.Threading.Thread.Sleep(40);
        Button(4);
    }
}
'@
[CalendarEvidence]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
$exe = (Resolve-Path $Executable).Path
New-Item -ItemType Directory -Force $OutputDirectory | Out-Null
$output = (Resolve-Path $OutputDirectory).Path

$title = 'ElevenClock-rs Calendar'
$today = '2026-12-27' # a Sunday in ISO week 52, with week 53 on the next row
# 96-DPI client units, from CalendarLayout in clock-windows/src/calendar.rs.
$layout = @{
    width = 302; height = 344
    day9December = @(137, 125); previousMonth = @(244, 28); nextMonth = @(276, 28); todayButton = @(252, 282)
    copyButton = @(258, 316)
    todayEdges = @{ left = 214; top = 268; right = 290; bottom = 296 }
    copyEdges = @{ left = 226; top = 302; right = 290; bottom = 330 }
}
# The same for each spacing and hidden parts. Keys of the height are hidden Today and
# hidden selected day; a part that is not shown has no point. Without week numbers their
# column and the gap beside it are gone, and what was right of it is that far left. On
# the 1024 by 768 test display at 100% every spacing fits above the clock: Large needs
# 454 and a gap of 8.
function New-Layout([string]$Spacing, [bool]$NoToday, [bool]$NoDay, [bool]$NoWeeks) {
    $shown = "$([int]!$NoToday)$([int]!$NoDay)"
    if ($Spacing -eq 'compact') {
        $new = @{
            width = 280; height = @{ '11' = 298; '01' = 270; '10' = 262; '00' = 230 }[$shown]
            day9December = @(128, 105); previousMonth = @(232, 24); nextMonth = @(260, 24)
            title = @{ left = 8; top = 8; right = 216; bottom = 40 }
        }
        $todayTop = 230; $copyTop = 262; $copyUp = 28
        $todayLeft = 200; $copyLeft = 216; $right = 272; $button = 24
    } elseif ($Spacing -eq 'large') {
        $new = @{
            width = 392; height = @{ '11' = 454; '01' = 412; '10' = 404; '00' = 358 }[$shown]
            day9December = @(178, 162); previousMonth = @(316, 38); nextMonth = @(358, 38)
            title = @{ left = 16; top = 16; right = 292; bottom = 60 }
        }
        $todayTop = 352; $copyTop = 398; $copyUp = 42
        $todayLeft = 280; $copyLeft = 296; $right = 376; $button = 36
    } else {
        $new = @{
            width = 302; height = @{ '11' = 344; '01' = 312; '10' = 308; '00' = 272 }[$shown]
            day9December = @(137, 125); previousMonth = @(244, 28); nextMonth = @(276, 28)
            title = @{ left = 12; top = 12; right = 226; bottom = 44 }
        }
        $todayTop = 268; $copyTop = 302; $copyUp = 32
        $todayLeft = 214; $copyLeft = 226; $right = 290; $button = 28
    }
    if (!$NoToday) {
        $new.todayButton = @((($todayLeft + $right) / 2), ($todayTop + $button / 2))
        $new.todayEdges = @{ left = $todayLeft; top = $todayTop; right = $right; bottom = $todayTop + $button }
    }
    if (!$NoDay) {
        $top = if ($NoToday) { $copyTop - $copyUp } else { $copyTop }
        $new.copyButton = @((($copyLeft + $right) / 2), ($top + $button / 2))
        $new.copyEdges = @{ left = $copyLeft; top = $top; right = $right; bottom = $top + $button }
    }
    if ($NoWeeks) {
        $column = if ($Spacing -eq 'large') { 52 } else { 40 }
        $new.width -= $column
        foreach ($point in 'day9December', 'previousMonth', 'nextMonth', 'todayButton', 'copyButton') {
            if ($new[$point]) { $new[$point] = @(($new[$point][0] - $column), $new[$point][1]) }
        }
        foreach ($edges in 'todayEdges', 'copyEdges') {
            if ($new[$edges]) { $new[$edges].left -= $column; $new[$edges].right -= $column }
        }
        $new.title.right -= $column
    }
    $new
}
# Three months: the same, side by side with two margins between them. The buttons and
# the footer end at the last month, and only the title of the first one is looked at.
# Where the window does not fit above a clock on the taskbar, one month is shown.
function New-Three([string]$Spacing, [bool]$Bare = $false) {
    $new = New-Layout $Spacing $Bare $Bare $Bare
    $pitch = $new.width
    foreach ($point in 'previousMonth', 'nextMonth', 'todayButton', 'copyButton') {
        if ($new[$point]) { $new[$point] = @(($new[$point][0] + 2 * $pitch), $new[$point][1]) }
    }
    foreach ($edges in 'todayEdges', 'copyEdges') {
        if ($new[$edges]) { $new[$edges].left += 2 * $pitch; $new[$edges].right += 2 * $pitch }
    }
    $new.width += 2 * $pitch
    $new
}
# The tall views have ten rows. Continuous weeks have a strip for the month names at the
# left and two rows above the month's six; stacked months have three heading rows, and
# the 9th of December 2026 is below two of them and November's three rows.
function New-Tall([string]$View, [string]$Spacing, [bool]$Bare = $false) {
    $new = New-Layout $Spacing $Bare $Bare $Bare
    $day, $heading, $strip = @{ compact = @(26, 22, 20); comfortable = @(30, 26, 24); large = @(40, 34, 30) }[$Spacing]
    if ($View -eq 'continuous') {
        $right = $strip; $down = 4 * $day; $cell = 2 * $day
    } else {
        $right = 0; $down = 4 * $day + 3 * $heading; $cell = 3 * $day + 2 * $heading
    }
    $new.width += $right
    $new.height += $down
    $new.title.right += $right
    $new.day9December = @(($new.day9December[0] + $right), ($new.day9December[1] + $cell))
    foreach ($point in 'previousMonth', 'nextMonth') { $new[$point] = @(($new[$point][0] + $right), $new[$point][1]) }
    foreach ($point in 'todayButton', 'copyButton') {
        if ($new[$point]) { $new[$point] = @(($new[$point][0] + $right), ($new[$point][1] + $down)) }
    }
    foreach ($edges in 'todayEdges', 'copyEdges') {
        if (!$new[$edges]) { continue }
        $new[$edges].left += $right; $new[$edges].right += $right
        $new[$edges].top += $down; $new[$edges].bottom += $down
    }
    $new
}
# What a view opens as: itself where it fits above a clock on the taskbar, one month
# where not. One month takes a smaller spacing where the chosen one does not fit.
function Get-Expected([string]$View, [string]$Spacing, [bool]$Bare, [double]$Scale) {
    $work = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    function Test-Fits($Parts) { $Parts.width * $Scale -le $work.Width -and ($Parts.height + 8) * $Scale -le $work.Height }
    if ($View -ne 'month') {
        $parts = if ($View -eq 'side-by-side') { New-Three $Spacing $Bare } else { New-Tall $View $Spacing $Bare }
        if (Test-Fits $parts) { return $parts }
    }
    $smaller = @('large', 'comfortable', 'compact')
    foreach ($next in $smaller[[array]::IndexOf($smaller, $Spacing)..2]) {
        $parts = New-Layout $next $Bare $Bare $Bare
        if (Test-Fits $parts) { return $parts }
    }
    New-Layout 'compact' $Bare $Bare $Bare
}
# A leak of one object per open adds 20 between 2 and 22 opens, so these tolerances still
# catch it. Kernel handles also move with system thread pools; GDI and USER objects do not.
$tolerance = @{ handles = 10; gdi = 4; user = 4 }
# Processor time advances in steps of about 16 ms: 1% of 5 s allows three steps.
$idleSeconds = 5
$idleLimitPercent = 1.0

$context = [ordered]@{
    source = (& git rev-parse HEAD).Trim()
    executableSha256 = (Get-FileHash $exe -Algorithm SHA256).Hash
    results = [ordered]@{}
    failed = @()
}
function Save-Context { $context | ConvertTo-Json -Depth 8 | Set-Content -Encoding utf8 (Join-Path $output 'context.json') }
function Add-Failure([string]$Message) {
    $context.failed += $Message
    Write-Host "::error::Calendar check failed: $Message"
}
function Assert-Check([string]$Name, [bool]$Passed, [string]$Observed = '') {
    if ($Passed) { Write-Host "passed: $Name" } else { Add-Failure "$Name ($Observed)" }
}

function Get-ForegroundName {
    [uint32]$ownerId = 0
    [CalendarEvidence]::GetWindowThreadProcessId([CalendarEvidence]::GetForegroundWindow(), [ref]$ownerId) | Out-Null
    "$((Get-Process -Id $ownerId -ErrorAction SilentlyContinue).ProcessName)"
}
function Capture-Desktop([string]$Name) {
    $b = [Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = New-Object Drawing.Bitmap $b.Width, $b.Height
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($b.Left, $b.Top, 0, 0, $bitmap.Size)
        $bitmap.Save((Join-Path $output "$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
    } finally { $graphics.Dispose(); $bitmap.Dispose() }
}
function Get-WindowRectangle([IntPtr]$Window) {
    $rect = New-Object CalendarEvidence+Rect
    if (![CalendarEvidence]::GetWindowRect($Window, [ref]$rect)) { throw 'The calendar window has no rectangle' }
    $rect
}

# Stands in for the clock: the app opens the calendar on a user's click on its own window,
# and Windows gives the right to take the foreground to the process that got the click.
# Without one, the search panel of a fresh hosted profile keeps the foreground.
$fixture = New-Object Windows.Forms.Form
$fixture.Text = 'Calendar foreground fixture'
$fixture.StartPosition = 'Manual'
$fixture.TopMost = $true
$fixture.Bounds = New-Object Drawing.Rectangle(100, 100, 400, 240)
function Click-Fixture([switch]$RefuseFocus) {
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    do {
        [Windows.Forms.Application]::DoEvents()
        $point = $fixture.PointToScreen([Drawing.Point]::new(60, 80))
        [CalendarEvidence]::SetCursorPos($point.X, $point.Y) | Out-Null
        [CalendarEvidence]::Press()
        foreach ($wait in 1..10) {
            [Windows.Forms.Application]::DoEvents()
            if ([CalendarEvidence]::GetForegroundWindow() -eq $fixture.Handle) {
                if ($RefuseFocus) {
                    if (![CalendarEvidence]::LockSetForegroundWindow(1)) { throw 'Locking the foreground failed' }
                } else { [CalendarEvidence]::AllowSetForegroundWindow(-1) | Out-Null }
                return
            }
            Start-Sleep -Milliseconds 50
        }
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "the test's own window did not come to the front after a click; foreground process: '$(Get-ForegroundName)'"
}

$started = New-Object Collections.Generic.List[Diagnostics.Process]
function Start-Calendar([string]$Name, [string[]]$Extra = @(), [switch]$RefuseFocus, [string]$FixtureDate = $today) {
    $resultFile = Join-Path $output "$Name.result.txt"
    $arguments = @('--today', $FixtureDate, '--result-file', "`"$resultFile`"") + $Extra
    Click-Fixture -RefuseFocus:$RefuseFocus
    $watch = [Diagnostics.Stopwatch]::StartNew()
    # No new window: a console of its own would compete for the foreground.
    $process = Start-Process $exe -ArgumentList $arguments -PassThru -NoNewWindow `
        -RedirectStandardError (Join-Path $output "$Name.stderr.txt")
    $null = $process.Handle # keep the handle, so the exit code stays readable
    $started.Add($process)
    [pscustomobject]@{ Name = $Name; Process = $process; Window = [IntPtr]::Zero; Watch = $watch; ResultFile = $resultFile }
}
function Open-Calendar([string]$Name, [string[]]$Extra = @(), [switch]$RefuseFocus, [string]$FixtureDate = $today) {
    $run = Start-Calendar $Name $Extra -RefuseFocus:$RefuseFocus -FixtureDate $FixtureDate
    while ($run.Window -eq [IntPtr]::Zero -and !$run.Process.HasExited -and $run.Watch.ElapsedMilliseconds -lt 20000) {
        $run.Window = [CalendarEvidence]::Find($run.Process.Id, $title)
        if ($run.Window -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 2 }
    }
    $run.Watch.Stop()
    if ($run.Window -eq [IntPtr]::Zero) {
        $state = if ($run.Process.HasExited) { "exited with code $($run.Process.ExitCode)" } else { 'still running' }
        throw "no visible window titled '$title'; the process is $state"
    }
    $run
}
function Stop-Calendar([Diagnostics.Process]$Process) {
    if (!$Process.HasExited) { $Process.Kill(); if (!$Process.WaitForExit(3000)) { throw 'The calendar example did not terminate' } }
}

# The pop-up gives the focus back to the window that had it: here the fixture.
function Test-FixtureInFront {
    $deadline = [DateTime]::UtcNow.AddSeconds(2)
    do {
        [Windows.Forms.Application]::DoEvents()
        if ([CalendarEvidence]::GetForegroundWindow() -eq $fixture.Handle) { return $true }
        Start-Sleep -Milliseconds 50
    } while ([DateTime]::UtcNow -lt $deadline)
    $false
}

function Find-Elements($From, [Windows.Automation.ControlType]$Type) {
    $condition = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ControlTypeProperty, $Type)
    @($From.FindAll([Windows.Automation.TreeScope]::Descendants, $condition))
}
function Get-Pattern($Element, $Pattern) { $Element.GetCurrentPattern($Pattern::Pattern) }
function Get-SelectedNames($Grid) {
    @((Get-Pattern $Grid ([Windows.Automation.SelectionPattern])).Current.GetSelection() | ForEach-Object { $_.Current.Name })
}
function Get-FocusedName { [Windows.Automation.AutomationElement]::FocusedElement.Current.Name }
# Actions are posted to the window, so their effect arrives shortly after.
function Wait-Name($Element, [string]$Expected) {
    $deadline = [DateTime]::UtcNow.AddSeconds(3)
    while ($Element.Current.Name -ne $Expected -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 50 }
    $Element.Current.Name
}

# Keys and clicks say nothing about the calendar unless it is the window receiving them.
function Assert-InFront($Run, [string]$Before) {
    if ([CalendarEvidence]::GetForegroundWindow() -ne $Run.Window) {
        throw "the calendar was not in front before $Before; foreground process: '$(Get-ForegroundName)'"
    }
}
function Send-Key($Run, [string]$Key) {
    Assert-InFront $Run "key $Key"
    [Windows.Forms.SendKeys]::SendWait($Key)
    Start-Sleep -Milliseconds 150
}
function Send-Click($Run, [int[]]$At, [string]$What, [switch]$Unfocused) {
    if (!$Unfocused) { Assert-InFront $Run "the click on $What" }
    $rect = Get-WindowRectangle $Run.Window
    $scale = [CalendarEvidence]::GetDpiForWindow($Run.Window) / 96
    $x = [int]($rect.Left + $At[0] * $scale); $y = [int]($rect.Top + $At[1] * $scale)
    if (![CalendarEvidence]::SetCursorPos($x, $y)) { throw 'Cursor failed' }
    Start-Sleep -Milliseconds 80
    if (![CalendarEvidence]::Hits($x, $y, $Run.Window)) { throw "another window covers $What" }
    [CalendarEvidence]::Press()
    Start-Sleep -Milliseconds 250
}
# Turns the wheel over the month title. Ctrl+C after it, queued behind the turn, tells
# that it left the selected day alone.
function Send-Wheel($Run, [int]$Delta) {
    Assert-InFront $Run "the wheel"
    $rect = Get-WindowRectangle $Run.Window
    $scale = [CalendarEvidence]::GetDpiForWindow($Run.Window) / 96
    $x = [int]($rect.Left + 40 * $scale); $y = [int]($rect.Top + 24 * $scale)
    if (![CalendarEvidence]::SetCursorPos($x, $y)) { throw 'Cursor failed' }
    Start-Sleep -Milliseconds 80
    if (![CalendarEvidence]::Hits($x, $y, $Run.Window)) { throw 'another window covers the calendar' }
    [CalendarEvidence]::Wheel($Delta)
    Start-Sleep -Milliseconds 100
}
function Assert-Selected($Run, [string]$Name, [string]$Expected) {
    Set-Clipboard -Value $untouched
    Send-Key $Run '^c'
    Assert-Clipboard $Name $Expected
}

# The month buttons and the wheel leave the selected day; the title tells the month.
function Assert-Month($Run, [string]$Name, [string]$Expected) {
    $title = Wait-Name (Find-Id $Run 'Month') $Expected
    Assert-Check $Name ($title -eq $Expected) $title
}

# The process must end by itself with code 0 and report the expected day.
function Assert-Closed($Run, [string]$CloseCheck, [string]$DateCheck, [string]$Expected) {
    $closed = $Run.Process.WaitForExit(5000)
    $code = if ($closed) { $Run.Process.ExitCode } else { 'still running' }
    Assert-Check $CloseCheck ($closed -and $code -eq 0) "exit code: $code"
    if (!$closed) { Stop-Calendar $Run.Process; return }
    $text = try { [IO.File]::ReadAllText($Run.ResultFile).Trim() } catch { 'no result file' }
    Assert-Check $DateCheck ($text -eq "selected=$Expected") "expected selected=$Expected, got '$text'"
}

# Stands for whatever the user had copied before.
$untouched = 'untouched by the calendar'
# Copies are posted to the window, so they arrive shortly after the input.
function Assert-Clipboard([string]$Name, [string]$Expected) {
    $deadline = [DateTime]::UtcNow.AddSeconds(3)
    do {
        $text = Get-Clipboard -Raw
        if ($text -ceq $Expected) { break }
        Start-Sleep -Milliseconds 50
    } while ([DateTime]::UtcNow -lt $deadline)
    Assert-Check $Name ($text -ceq $Expected) "expected '$Expected', got '$text'"
}

# Whether a button's outline is complete: along each side, away from the rounded
# corners, a pixel within one step of the edge must differ from the window's background.
# Returns the sides with gaps, which means a cut off or misplaced button.
function Get-BrokenEdges($Bitmap, $Edges, [double]$Scale) {
    $left = [int]($Edges.left * $Scale); $top = [int]($Edges.top * $Scale)
    $right = [int]($Edges.right * $Scale); $bottom = [int]($Edges.bottom * $Scale)
    $inset = [int](8 * $Scale)
    $reach = [int][math]::Ceiling($Scale)
    $background = $Bitmap.GetPixel([int]($left - 20 * $Scale), [int](($top + $bottom) / 2))
    $sides = [ordered]@{
        top = @($true, $top); bottom = @($true, $bottom)
        left = @($false, $left); right = @($false, $right)
    }
    foreach ($side in $sides.Keys) {
        $horizontal, $line = $sides[$side]
        $from, $to = if ($horizontal) { ($left + $inset), ($right - $inset) } else { ($top + $inset), ($bottom - $inset) }
        foreach ($along in $from..$to) {
            $drawn = $false
            foreach ($across in ($line - $reach)..($line + $reach)) {
                $x, $y = if ($horizontal) { $along, $across } else { $across, $along }
                if ($x -lt 0 -or $y -lt 0 -or $x -ge $Bitmap.Width -or $y -ge $Bitmap.Height) { continue }
                $pixel = $Bitmap.GetPixel($x, $y)
                if ([math]::Abs($pixel.R - $background.R) -gt 8 -or [math]::Abs($pixel.G - $background.G) -gt 8 -or
                    [math]::Abs($pixel.B - $background.B) -gt 8) { $drawn = $true; break }
            }
            if (!$drawn) { $side; break }
        }
    }
}

# Saves the desktop and the calendar alone, and checks what was painted.
# A theme's own background is also compared with the pixel that was painted.
function Assert-Painted($Run, [string]$Theme, [string]$Background = '', $Parts = $layout, [string]$Name = $Theme) {
    # Keep the pointer off the buttons and let the opening animation finish.
    [CalendarEvidence]::SetCursorPos(0, 0) | Out-Null
    Start-Sleep -Milliseconds 800
    Assert-InFront $Run "the $Name screenshot"
    Capture-Desktop "desktop-$Name"
    $rect = Get-WindowRectangle $Run.Window
    $bitmap = New-Object Drawing.Bitmap ($rect.Right - $rect.Left), ($rect.Bottom - $rect.Top)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
        $bitmap.Save((Join-Path $output "calendar-$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
        $scale = [CalendarEvidence]::GetDpiForWindow($Run.Window) / 96
        $pixel = $bitmap.GetPixel([int](6 * $scale), [int]($bitmap.Height / 2))
        $brightness = $pixel.GetBrightness()
        Assert-Check "$Name theme is drawn" $(if ($Theme -in 'light', 'paper') { $brightness -gt 0.5 } else { $brightness -lt 0.5 }) "background brightness $brightness"
        if ($Background) {
            $wanted = [Drawing.ColorTranslator]::FromHtml($Background)
            $same = [math]::Abs($pixel.R - $wanted.R) -le 3 -and [math]::Abs($pixel.G - $wanted.G) -le 3 -and [math]::Abs($pixel.B - $wanted.B) -le 3
            Assert-Check "$Name theme has its background color" $same ('expected {0}, got #{1:X2}{2:X2}{3:X2}' -f $Background, $pixel.R, $pixel.G, $pixel.B)
        }
        foreach ($button in 'Today', 'Copy') {
            $edges = $Parts["$($button.ToLower())Edges"]
            if (!$edges) { continue }
            $broken = @(Get-BrokenEdges $bitmap $edges $scale)
            Assert-Check "$Name $button button is not cut off" (!$broken.Count) "no outline along: $($broken -join ', ')"
        }
    } finally { $graphics.Dispose(); $bitmap.Dispose() }
}

function Assert-Window($Run) {
    Assert-Check 'takes the keyboard on open' ([CalendarEvidence]::GetForegroundWindow() -eq $Run.Window) "foreground process: '$(Get-ForegroundName)'"
    $style = [CalendarEvidence]::GetWindowLongW($Run.Window, -16)
    $extended = [CalendarEvidence]::GetWindowLongW($Run.Window, -20)
    # WS_BORDER, WS_DLGFRAME, WS_THICKFRAME
    Assert-Check 'borderless' (($style -band 0x00C40000) -eq 0) ('style 0x{0:X8}' -f $style)
    Assert-Check 'topmost' (($extended -band 0x8) -ne 0) ('extended style 0x{0:X8}' -f $extended)
    # WS_EX_TOOLWINDOW without WS_EX_APPWINDOW
    Assert-Check 'no taskbar button' (($extended -band 0x80) -ne 0 -and ($extended -band 0x40000) -eq 0) ('extended style 0x{0:X8}' -f $extended)
    $rect = Get-WindowRectangle $Run.Window
    $work = [Windows.Forms.Screen]::FromHandle($Run.Window).WorkingArea
    $inside = $rect.Left -ge $work.Left -and $rect.Top -ge $work.Top -and $rect.Right -le $work.Right -and $rect.Bottom -le $work.Bottom
    Assert-Check 'inside the work area' $inside "window $($rect.Left),$($rect.Top),$($rect.Right),$($rect.Bottom); work area $work"
    $scale = [CalendarEvidence]::GetDpiForWindow($Run.Window) / 96
    $width = $rect.Right - $rect.Left; $height = $rect.Bottom - $rect.Top
    $asExpected = [math]::Abs($width - $layout.width * $scale) -le 2 -and [math]::Abs($height - $layout.height * $scale) -le 2
    Assert-Check 'window size matches the layout the click points assume' $asExpected "${width}x$height at scale $scale"
    $context.results.window = [ordered]@{ width = $width; height = $height; scale = $scale }
}

# Waits for the window to have the layout's size, then checks that it stands above
# the clock it opened beside, whose top is the bottom of the work area.
function Assert-Placed($Run, $Parts, [string]$Name, $AnchorTop = $null) {
    $scale = [CalendarEvidence]::GetDpiForWindow($Run.Window) / 96
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        $rect = Get-WindowRectangle $Run.Window
        $width = $rect.Right - $rect.Left; $height = $rect.Bottom - $rect.Top
        $sized = [math]::Abs($width - $Parts.width * $scale) -le 2 -and [math]::Abs($height - $Parts.height * $scale) -le 2
        if ($sized) { break }
        Start-Sleep -Milliseconds 50
    } while ([DateTime]::UtcNow -lt $deadline)
    Assert-Check "$Name has its size" $sized "${width}x$height at scale $scale"
    $work = [Windows.Forms.Screen]::FromHandle($Run.Window).WorkingArea
    $clockTop = if ($null -ne $AnchorTop) { $AnchorTop } else { $work.Bottom }
    $beside = [math]::Abs($clockTop - 8 * $scale - $rect.Bottom) -le 2 -and
        $rect.Left -ge $work.Left -and $rect.Top -ge $work.Top -and $rect.Right -le $work.Right
    Assert-Check "$Name stays beside the clock, inside the work area" $beside "window $($rect.Left),$($rect.Top),$($rect.Right),$($rect.Bottom); work area $work"
}

# The pixels of the month title, to see whether something else is written there.
function Get-TitlePixels($Run, $Parts) {
    $rect = Get-WindowRectangle $Run.Window
    $scale = [CalendarEvidence]::GetDpiForWindow($Run.Window) / 96
    $area = $Parts.title
    $size = [Drawing.Size]::new([int](($area.right - $area.left) * $scale), [int](($area.bottom - $area.top) * $scale))
    $bitmap = New-Object Drawing.Bitmap $size.Width, $size.Height
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $stream = New-Object IO.MemoryStream
    try {
        $graphics.CopyFromScreen([int]($rect.Left + $area.left * $scale), [int]($rect.Top + $area.top * $scale), 0, 0, $size)
        $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Bmp)
        [Convert]::ToBase64String($stream.ToArray())
    } finally { $graphics.Dispose(); $bitmap.Dispose(); $stream.Dispose() }
}
function Wait-Title($Run, $Parts, [string]$Before, [bool]$Same) {
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    do {
        if (((Get-TitlePixels $Run $Parts) -ceq $Before) -eq $Same) { return $true }
        Start-Sleep -Milliseconds 50
    } while ([DateTime]::UtcNow -lt $deadline)
    $false
}

# The automation ids of the pop-up's children, in order, as a client lists them.
function Get-PartIds($Run) {
    $root = [Windows.Automation.AutomationElement]::FromHandle($Run.Window)
    @($root.FindAll([Windows.Automation.TreeScope]::Children, [Windows.Automation.Automation]::ControlViewCondition) |
        ForEach-Object { $_.Current.AutomationId }) -join ' '
}
function Find-Id($Run, [string]$Id) {
    $condition = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::AutomationIdProperty, $Id)
    [Windows.Automation.AutomationElement]::FromHandle($Run.Window).FindFirst([Windows.Automation.TreeScope]::Descendants, $condition)
}

# Handles and objects of one process after its calendar was opened and closed repeatedly.
function Measure-Closed([int]$Cycles) {
    $run = Start-Calendar "cycles-$Cycles" @('--no-dismiss', '--cycles', "$Cycles")
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $first = $null; $last = $null
    while ($watch.Elapsed.TotalSeconds -lt 30) {
        if ($run.Process.HasExited) { throw "the example exited with code $($run.Process.ExitCode) instead of staying closed" }
        $now = $watch.Elapsed.TotalMilliseconds
        if ([CalendarEvidence]::Find($run.Process.Id, $title) -ne [IntPtr]::Zero) {
            if ($null -eq $first) { $first = $now }
            $last = $now
        } elseif ($null -ne $last -and $now - $last -gt 1500) { break }
        Start-Sleep -Milliseconds 10
    }
    if ($null -eq $first) { throw 'no window was seen' }
    if ([CalendarEvidence]::Find($run.Process.Id, $title) -ne [IntPtr]::Zero) { throw 'the window did not stay closed' }
    # Each open lasts about 100 ms, so a much shorter span means the cycles did not happen.
    if ($last - $first -lt $Cycles * 80) { throw "the window was only seen for $([int]($last - $first)) ms" }
    $run.Process.Refresh()
    $counter = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $($run.Process.Id)"
    $use = [ordered]@{
        handles = $run.Process.HandleCount
        gdi = [CalendarEvidence]::GetGuiResources($run.Process.Handle, 0)
        user = [CalendarEvidence]::GetGuiResources($run.Process.Handle, 1)
        privateWorkingSetMiB = [math]::Round($counter.WorkingSetPrivate / 1MB, 2)
        privateCommitMiB = [math]::Round($run.Process.PrivateMemorySize64 / 1MB, 2)
    }
    Stop-Calendar $run.Process
    $use
}

# Closes the terminals of wsl.exe. Only on Windows 11: a hosted Windows Server 2025 runner
# shut down when every Windows Terminal was closed, probably because it runs in one.
$isWindows11 = (Get-CimInstance Win32_OperatingSystem).ProductType -eq 1
$wslBlock = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\wsl.exe'
function Stop-Terminals {
    if (!$isWindows11) { return }
    Get-Process wsl, WindowsTerminal -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}

# Runs one group of checks. An error fails the group by name and the others still run.
function Invoke-Scenario([string]$Name, [scriptblock]$Body) {
    if (($Part -eq 'Scale') -ne $Name.StartsWith('scale ')) { return }
    Write-Host "== $Name"
    try { & $Body }
    catch {
        Add-Failure "${Name}: $($_.Exception.Message)"
        try { Capture-Desktop "failed-$($Name -replace '[^A-Za-z0-9]+', '-')" } catch { Write-Host "No screenshot: $_" }
    } finally {
        foreach ($process in $started) { Stop-Calendar $process }
        Save-Context
    }
}

try {
    $context.results.foregroundBefore = Get-ForegroundName
    $fixture.Show()

    # Month and the other views at the display's real scale. What does not fit above
    # the clock opens as a smaller view, which Get-Expected works out.
    foreach ($case in @(@('month', 'comfortable'), @('month', 'large'), @('side-by-side', 'comfortable'),
            @('continuous', 'comfortable'), @('stacked', 'comfortable'))) {
        $view, $spacing = $case
        # Not $name: Invoke-Scenario has a parameter of that name.
        $id = "$Percent-$view-$spacing"
        Invoke-Scenario "scale $id" {
            $scale = $Percent / 100
            $parts = Get-Expected $view $spacing $false $scale
            $run = Open-Calendar "scale-$id" @('--no-dismiss', '--view', $view, '--spacing', $spacing)
            $dpi = [CalendarEvidence]::GetDpiForWindow($run.Window)
            Assert-Check "$id has the DPI of $Percent%" ($dpi -eq $Percent * 96 / 100) "$dpi"
            Assert-Placed $run $parts $id
            Assert-Painted $run 'dark' '' $parts "scale-$id"
            $rect = Get-WindowRectangle $run.Window
            $context.results[$id] = [ordered]@{ window = "$($rect.Left),$($rect.Top),$($rect.Right),$($rect.Bottom)"; expected = "$($parts.width)x$($parts.height) at $scale" }
        }
    }

    Invoke-Scenario 'window and light theme' {
        $run = Open-Calendar 'light' @('--theme', 'light', '--no-dismiss')
        Start-Sleep -Milliseconds 500
        Assert-Window $run
        Assert-Painted $run 'light'
    }
    Invoke-Scenario 'dark theme' {
        $run = Open-Calendar 'dark' @('--theme', 'dark', '--no-dismiss')
        Assert-Painted $run 'dark'
    }
    # The colors of `built_in` in clock-windows/src/calendar/themes.rs.
    foreach ($builtIn in @(@('harbor', '#14213D'), @('paper', '#FAF6EE'), @('forest', '#14261C'), @('plum', '#231A2E'))) {
        Invoke-Scenario "$($builtIn[0]) theme" {
            $run = Open-Calendar $builtIn[0] @('--theme', $builtIn[0], '--no-dismiss')
            Assert-Painted $run $builtIn[0] $builtIn[1]
        }
    }
    Invoke-Scenario 'theme file' {
        $file = Join-Path $output 'custom-theme.json'
        [IO.File]::WriteAllText($file, ([ordered]@{
            version = 1; name = 'Harness theme'; background = '#40101A'; text = '#FFFFFF'
            muted_text = '#D0B8C0'; week_numbers = '#90E0C0'; today = '#FFC060'
            selected = '#803040'; border = '#A06070'; font = 'Georgia'; corner_radius = 12
        } | ConvertTo-Json))
        $run = Open-Calendar 'file' @('--theme-file', "`"$file`"", '--no-dismiss')
        Assert-Painted $run 'file' '#40101A'
    }
    Invoke-Scenario 'broken theme file' {
        $file = Join-Path $output 'broken-theme.json'
        [IO.File]::WriteAllText($file, '{ "version": 1')
        $run = Open-Calendar 'broken' @('--theme', 'dark', '--theme-file', "`"$file`"", '--no-dismiss')
        Assert-Painted $run 'broken'
        $errors = Join-Path $output 'broken.stderr.txt'
        $deadline = [DateTime]::UtcNow.AddSeconds(3)
        do {
            $said = "$(Get-Content -LiteralPath $errors -Raw -ErrorAction SilentlyContinue)"
            if ($said -like '*theme not used*') { break }
            Start-Sleep -Milliseconds 50
        } while ([DateTime]::UtcNow -lt $deadline)
        Assert-Check 'a broken theme file is reported' ($said -like '*theme not used*') $said
    }
    # Every spacing and choice of parts, as screenshots and sizes; the default is above.
    foreach ($spacing in 'compact', 'comfortable', 'large') {
        foreach ($bits in 0..3) {
            if ($spacing -eq 'comfortable' -and $bits -eq 0) { continue }
            $noToday = [bool]($bits -band 1); $noDay = [bool]($bits -band 2)
            $flags = @(if ($noToday) { '--hide-today' }; if ($noDay) { '--hide-selected-day' })
            $name = "layout-$spacing$(($flags -join '') -replace '--', '-')"
            Invoke-Scenario $name {
                $parts = New-Layout $spacing $noToday $noDay
                $run = Open-Calendar $name (@('--no-dismiss', '--spacing', $spacing) + $flags)
                Assert-Placed $run $parts $name
                Assert-Painted $run 'dark' '' $parts $name
            }
        }
    }
    # Without week numbers: each spacing with the other parts, and one with nothing else hidden too.
    foreach ($case in @(@('compact', $false), @('comfortable', $false), @('large', $false), @('compact', $true))) {
        $spacing, $bare = $case
        $flags = @('--hide-week-numbers') + @(if ($bare) { '--hide-today'; '--hide-selected-day' })
        $name = "layout-$spacing$(($flags -join '') -replace '--', '-')"
        Invoke-Scenario $name {
            $parts = New-Layout $spacing $bare $bare $true
            $run = Open-Calendar $name (@('--no-dismiss', '--spacing', $spacing) + $flags)
            Assert-Placed $run $parts $name
            Assert-Painted $run 'dark' '' $parts $name
        }
    }
    # Three months: each spacing, and one with everything hidden. Where the display is too
    # narrow or low for them, the same checks see one month in that spacing.
    $screenScale = [CalendarEvidence]::GetDpiForWindow($fixture.Handle) / 96
    foreach ($case in @(@('compact', $false), @('comfortable', $false), @('large', $false), @('compact', $true))) {
        $spacing, $bare = $case
        $flags = @('--view', 'side-by-side') + @(if ($bare) { '--hide-week-numbers'; '--hide-today'; '--hide-selected-day' })
        $name = "three-$spacing$(if ($bare) { '-bare' })"
        Invoke-Scenario $name {
            $parts = Get-Expected 'side-by-side' $spacing $bare $screenScale
            $run = Open-Calendar $name (@('--no-dismiss', '--spacing', $spacing) + $flags)
            Assert-Placed $run $parts $name
            Assert-Painted $run 'dark' '' $parts $name
        }
    }
    # The tall views in the same way, and each with everything hidden.
    foreach ($view in 'continuous', 'stacked') {
        foreach ($case in @(@('compact', $false), @('comfortable', $false), @('large', $false), @('compact', $true))) {
            $spacing, $bare = $case
            $flags = @('--view', $view) + @(if ($bare) { '--hide-week-numbers'; '--hide-today'; '--hide-selected-day' })
            $name = "$view-$spacing$(if ($bare) { '-bare' })"
            Invoke-Scenario $name {
                $parts = Get-Expected $view $spacing $bare $screenScale
                $run = Open-Calendar $name (@('--no-dismiss', '--spacing', $spacing) + $flags)
                Assert-Placed $run $parts $name
                Assert-Painted $run 'dark' '' $parts $name
            }
        }
    }
    # A clock that leaves 850 pixels to its left and nothing elsewhere: room for one
    # comfortable month (302 and the gap) but not for three (906), on any display.
    $work = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $narrowLeft = $work.Left + [int](850 * $screenScale)
    Invoke-Scenario 'three months do not fit' {
        $narrow = "$narrowLeft,$($work.Top),$($work.Right - $narrowLeft),$($work.Height)"
        $run = Open-Calendar 'three-fallback' @('--no-dismiss', '--view', 'side-by-side', '--anchor', $narrow)
        $scale = [CalendarEvidence]::GetDpiForWindow($run.Window) / 96
        $rect = Get-WindowRectangle $run.Window
        $width = $rect.Right - $rect.Left
        Assert-Check 'one month where three do not fit' ([math]::Abs($width - 302 * $scale) -le 2 -and $rect.Right -le $narrowLeft) "width $width at scale $scale, right edge $($rect.Right), clock from $narrowLeft"
        Stop-Calendar $run.Process
    }
    # Three comfortable months fit the 1024 pixel wide test display.
    $sideBySide = Get-Expected 'side-by-side' 'comfortable' $false $screenScale
    if ($sideBySide.width -gt $layout.width) {
        Invoke-Scenario 'three months' {
            $run = Open-Calendar 'three-months' @('--no-dismiss', '--view', 'side-by-side')
            Start-Sleep -Milliseconds 500
            $grids = @(Find-Elements ([Windows.Automation.AutomationElement]::FromHandle($run.Window)) ([Windows.Automation.ControlType]::Calendar))
            $names = @($grids | ForEach-Object { $_.Current.Name }) -join ', '
            Assert-Check 'a grid for each of three months' ($names -eq 'November 2026, December 2026, January 2027') $names
            $days = @($grids | ForEach-Object { Find-Elements $_ ([Windows.Automation.ControlType]::DataItem) })
            Assert-Check 'every date of the three months once' ($days.Count -eq 92 -and @($days | ForEach-Object { $_.Current.Name } | Sort-Object -Unique).Count -eq 92) "$($days.Count) days"
            # Monday 2 November, in the left month, and on from there by keys: no month moves.
            Send-Click $run @(69, 125) '2 November'
            Send-Key $run '{LEFT}'
            Set-Clipboard -Value $untouched
            Send-Key $run '^c'
            Assert-Clipboard 'three months: a day of the first month is reached' '2644.7'
            Assert-Check 'the months stay while the day is on screen' ((Get-PartIds $run) -like 'Month-2026-11 *') (Get-PartIds $run)
            # One day before the first month: everything moves back by one.
            Send-Key $run '{LEFT}'
            Assert-Check 'the months follow a day past the first' ((Get-PartIds $run) -like 'Month-2026-10 *') (Get-PartIds $run)
            Send-Click $run $sideBySide.nextMonth 'Next month'
            Assert-Check 'Next month moves all three by one' ((Get-PartIds $run) -like 'Month-2026-11 *') (Get-PartIds $run)
            Send-Key $run '{ESC}'
            Assert-Closed $run 'three months close with exit code 0' 'keys and clicks across months select the expected date' '2026-10-31'
        }
    }
    # A notch is a month, away from the user the previous one; so is a swipe on a touchpad.
    Invoke-Scenario 'wheel' {
        $run = Open-Calendar 'wheel' @('--no-dismiss')
        Start-Sleep -Milliseconds 500
        Send-Wheel $run -120
        Assert-Month $run 'a notch towards the user is the next month' 'January 2027'
        Assert-Selected $run 'the wheel leaves the selected day' '2652.7'
        Send-Wheel $run 120
        Send-Wheel $run 120
        Assert-Month $run 'two notches away are two months back' 'November 2026'
        # Small parts, as a touchpad sends them, until a swipe is far enough.
        Send-Wheel $run -30
        Assert-Month $run 'a touch moves nothing' 'November 2026'
        Send-Wheel $run -30
        Assert-Month $run 'a swipe is a month' 'December 2026'
        Start-Sleep -Milliseconds 300
        Send-Wheel $run -240
        Assert-Month $run 'two notches in one message move two months' 'February 2027'
        # From 27 February, the same day of the month on screen.
        Send-Key $run '{RIGHT}'
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar closes after the wheel with exit code 0' 'the keys go on from the month on screen' '2027-02-28'
    }
    # Each tall view where comfortable fits: its grids, clicks on a day of the current
    # month and of another, the buttons and the wheel.
    foreach ($view in 'continuous', 'stacked') {
        $tall = Get-Expected $view 'comfortable' $false $screenScale
        if ($tall.height -le $layout.height) { continue }
        Invoke-Scenario "$view grids and clicks" {
            $run = Open-Calendar "$view-clicks" @('--no-dismiss', '--view', $view)
            Start-Sleep -Milliseconds 500
            $root = [Windows.Automation.AutomationElement]::FromHandle($run.Window)
            $grids = @(Find-Elements $root ([Windows.Automation.ControlType]::Calendar))
            $names = @($grids | ForEach-Object { $_.Current.Name }) -join ', '
            $rows = @($grids | ForEach-Object { (Get-Pattern $_ ([Windows.Automation.GridPattern])).Current.RowCount }) -join ' '
            $days = @($grids | ForEach-Object { Find-Elements $_ ([Windows.Automation.ControlType]::DataItem) })
            $unique = @($days | ForEach-Object { $_.Current.Name } | Sort-Object -Unique).Count
            if ($view -eq 'continuous') {
                Assert-Check "${view}: one grid of ten rows" ($names -eq 'December 2026' -and $rows -eq '10') "$names; rows $rows"
                Assert-Check "${view}: 70 days, each once" ($days.Count -eq 70 -and $unique -eq 70) "$($days.Count) days"
                $months = @(Find-Elements $grids[0] ([Windows.Automation.ControlType]::Text) | ForEach-Object { $_.Current.Name }) -join ', '
                Assert-Check "${view}: the strip names its months" ($months -eq 'November 2026, December 2026, January 2027') $months
                # Monday 23 November, in the second row.
                $november = @(93, 125)
            } else {
                Assert-Check "${view}: a grid for each of three months" ($names -eq 'November 2026, December 2026, January 2027' -and $rows -eq '3 5 2') "$names; rows $rows"
                Assert-Check "${view}: 56 days, each once" ($days.Count -eq 56 -and $unique -eq 56) "$($days.Count) days"
                # Monday 23 November, in the second row under November's heading.
                $november = @(69, 151)
            }
            Send-Click $run $tall.day9December '9 December'
            Set-Clipboard -Value $untouched
            Send-Click $run $tall.copyButton 'Copy'
            Assert-Clipboard "${view}: Copy copies the clicked day" '2650.3'
            Send-Click $run $november '23 November'
            Assert-Selected $run "${view}: a day of another month is selected" '2648.1'
            $title = (Find-Id $run 'Month').Current.Name
            Assert-Check "${view}: its month becomes the current one" ($title -eq 'November 2026') $title
            Send-Click $run $tall.nextMonth 'Next month'
            Assert-Month $run "${view}: Next month" 'December 2026'
            Assert-Selected $run "${view}: Next month leaves the selected day" '2648.1'
            Send-Click $run $tall.previousMonth 'Previous month'
            Assert-Month $run "${view}: Previous month" 'November 2026'
            Send-Click $run $tall.todayButton 'Today'
            Assert-Selected $run "${view}: Today" '2652.7'
            Send-Wheel $run -120
            Assert-Month $run "${view}: the wheel moves a month" 'January 2027'
            Send-Key $run '{ESC}'
            Assert-Closed $run "$view calendar closes with exit code 0" "${view}: the wheel leaves the selected day" '2026-12-27'
        }
    }
    foreach ($spacing in 'compact', 'large') {
        Invoke-Scenario "$spacing clicks" {
            $parts = New-Layout $spacing $false $false
            $run = Open-Calendar "$spacing-clicks" @('--no-dismiss', '--spacing', $spacing)
            Start-Sleep -Milliseconds 500
            Set-Clipboard -Value $untouched
            Send-Click $run $parts.day9December '9 December'
            Send-Click $run $parts.copyButton 'Copy'
            Assert-Clipboard "${spacing}: Copy copies the clicked day" '2650.3'
            Send-Click $run $parts.nextMonth 'Next month'
            Send-Click $run $parts.todayButton 'Today'
            Send-Click $run $parts.previousMonth 'Previous month'
            Assert-Month $run "${spacing}: Previous month" 'November 2026'
            Send-Key $run '{ESC}'
            Assert-Closed $run "$spacing calendar closes with exit code 0" "$spacing clicks select the expected date" '2026-12-27'
        }
    }
    Invoke-Scenario 'large keys' {
        $run = Open-Calendar 'large-keys' @('--no-dismiss', '--spacing', 'large')
        Start-Sleep -Milliseconds 500
        Set-Clipboard -Value $untouched
        foreach ($key in '{RIGHT}', '{DOWN}', '{PGUP}', '{HOME}', '^c') { Send-Key $run $key }
        Assert-Clipboard 'large: Ctrl+C copies the day reached by keys' '2649.1'
        Send-Key $run '{ESC}'
        Assert-Closed $run 'large calendar closes by Escape with exit code 0' 'large keyboard navigation selects the expected date' '2026-11-30'
    }
    # A clock as wide as the screen that reaches up to 400 pixels below its top: Large,
    # which needs 462 there, would cover it, and comfortable (352) is used instead.
    $work = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $fit = [CalendarEvidence]::GetDpiForWindow($fixture.Handle) / 96
    $anchorTop = $work.Top + [int](400 * $fit)
    $tall = "$($work.Left),$anchorTop,$($work.Width),$($work.Bottom - $anchorTop)"
    Invoke-Scenario 'large does not fit' {
        $run = Open-Calendar 'large-fallback' @('--no-dismiss', '--spacing', 'large', '--anchor', $tall)
        Assert-Placed $run $layout 'large without room' $anchorTop
        Start-Sleep -Milliseconds 500
        Send-Click $run $layout.day9December '9 December'
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar without room for Large closes with exit code 0' 'it is clicked as comfortable' '2026-12-09'
    }
    Invoke-Scenario 'large applied without room' {
        $run = Open-Calendar 'applied-fallback' @('--no-dismiss', '--spacing', 'large', '--hide-today', '--anchor', $tall, '--apply-after', '8000')
        Assert-Placed $run $layout 'before applying without room' $anchorTop
        # The window losing the button shows that the choice was applied.
        Assert-Placed $run (New-Layout 'comfortable' $true $false) 'Large applied without room' $anchorTop
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar closes after applying without room with exit code 0' 'applying without room keeps the date' $today
    }
    Invoke-Scenario 'T and Ctrl+C with hidden parts' {
        $run = Open-Calendar 'hidden-keys' @('--no-dismiss', '--hide-today', '--hide-selected-day')
        Start-Sleep -Milliseconds 500
        Set-Clipboard -Value $untouched
        Send-Key $run '{RIGHT}'
        Send-Key $run '^c'
        Assert-Clipboard 'Ctrl+C copies without the selected day shown' '2653.1'
        Send-Key $run 't'
        Send-Key $run '^c'
        Assert-Clipboard 'T goes to today without the Today button' '2652.7'
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar with hidden parts closes with exit code 0' 'T returns to today' $today
    }
    Invoke-Scenario 'keyboard' {
        $run = Open-Calendar 'keyboard' @('--no-dismiss')
        Start-Sleep -Milliseconds 500
        # 28 December, 4 January, 4 December, then Monday 30 November.
        foreach ($key in '{RIGHT}', '{DOWN}', '{PGUP}', '{HOME}', '{ESC}') { Send-Key $run $key }
        Assert-Closed $run 'Escape closes with exit code 0' 'keyboard navigation selects the expected date' '2026-11-30'
        Assert-Check 'Escape returns the focus' (Test-FixtureInFront) "foreground process: '$(Get-ForegroundName)'"
    }
    Invoke-Scenario 'mouse: day and next month' {
        $run = Open-Calendar 'mouse-next' @('--no-dismiss')
        Start-Sleep -Milliseconds 500
        Send-Click $run $layout.day9December '9 December'
        Send-Click $run $layout.nextMonth 'Next month'
        Assert-Month $run 'a click on Next month shows it' 'January 2027'
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar closes after clicks with exit code 0' 'Next month leaves the clicked day selected' '2026-12-09'
    }
    Invoke-Scenario 'mouse: Today and previous month' {
        $run = Open-Calendar 'mouse-today' @('--no-dismiss')
        Start-Sleep -Milliseconds 500
        Send-Click $run $layout.day9December '9 December'
        Send-Click $run $layout.todayButton 'Today'
        Send-Click $run $layout.previousMonth 'Previous month'
        Assert-Month $run 'a click on Previous month shows it' 'November 2026'
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar closes after Today with exit code 0' 'Previous month leaves today selected' '2026-12-27'
    }
    # The example's format is the app's default, "%H:%M\n%g%V.%u": the time is left out.
    Invoke-Scenario 'copy by click and keys' {
        $run = Open-Calendar 'copy' @('--no-dismiss')
        Start-Sleep -Milliseconds 500
        Set-Clipboard -Value $untouched
        Send-Click $run $layout.day9December '9 December'
        Assert-Check 'selecting a day copies nothing' ((Get-Clipboard -Raw) -ceq $untouched) "$(Get-Clipboard -Raw)"
        Send-Click $run $layout.copyButton 'Copy'
        Assert-Clipboard 'a click on Copy copies the selected day' '2650.3'
        # The click left the keyboard on Copy; a click on the day returns it to the grid.
        Send-Click $run $layout.day9December '9 December'
        Set-Clipboard -Value $untouched
        Send-Key $run '{RIGHT}'
        Assert-Check 'the arrow keys copy nothing' ((Get-Clipboard -Raw) -ceq $untouched) "$(Get-Clipboard -Raw)"
        Send-Key $run '^c'
        Assert-Clipboard 'Ctrl+C copies the selected day' '2650.4'
        foreach ($key in 'Enter', 'Space') {
            Set-Clipboard -Value $untouched
            if ($key -eq 'Enter') { Send-Key $run '{TAB}'; Send-Key $run '{TAB}'; Send-Key $run '{ENTER}' }
            else { Send-Key $run ' ' }
            Assert-Clipboard "$key on Copy copies the selected day" '2650.4'
        }
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar closes after copying with exit code 0' 'copying keeps the date' '2026-12-10'
    }
    Invoke-Scenario 'copy several lines' {
        $run = Open-Calendar 'copy-lines' @('--no-dismiss', '--format', '"%A\n%d %B\n%H:%M\n%Y"')
        Start-Sleep -Milliseconds 500
        Set-Clipboard -Value $untouched
        Send-Key $run '^c'
        # All of it, although the pop-up shows two lines.
        Assert-Clipboard 'every line without a time is copied' "Sunday`r`n27 December`r`n2026"
        Capture-Desktop 'copy-lines'
    }
    Invoke-Scenario 'click elsewhere' {
        $run = Open-Calendar 'elsewhere'
        Start-Sleep -Milliseconds 500
        Assert-InFront $run 'the click elsewhere'
        $work = [Windows.Forms.Screen]::FromHandle($run.Window).WorkingArea
        $x = $work.Left + 6; $y = $work.Top + [int]($work.Height / 2)
        if (![CalendarEvidence]::SetCursorPos($x, $y)) { throw 'Cursor failed' }
        Start-Sleep -Milliseconds 80
        if ([CalendarEvidence]::Hits($x, $y, $run.Window)) { throw 'the point meant to be outside is on the calendar' }
        [CalendarEvidence]::Press()
        Assert-Closed $run 'a click elsewhere closes with exit code 0' 'closing by a click elsewhere keeps the date' $today
        Assert-Check 'a click elsewhere keeps the focus there' ([CalendarEvidence]::GetForegroundWindow() -ne $fixture.Handle) 'the focus went back'
    }
    Invoke-Scenario 'focus refused' {
        $run = Open-Calendar 'refused' -RefuseFocus
        Start-Sleep -Milliseconds 1000
        [Windows.Forms.Application]::DoEvents()
        $kept = [CalendarEvidence]::GetForegroundWindow() -eq $fixture.Handle
        [CalendarEvidence]::LockSetForegroundWindow(2) | Out-Null
        if (!$kept) { throw "the focus was not refused; foreground process: '$(Get-ForegroundName)'" }
        Assert-Check 'stays open without the focus' ([CalendarEvidence]::Find($run.Process.Id, $title) -eq $run.Window) 'the calendar is gone'
        Send-Click $run $layout.day9December '9 December' -Unfocused
        Assert-Check 'a click gives it the focus' ([CalendarEvidence]::GetForegroundWindow() -eq $run.Window) "foreground process: '$(Get-ForegroundName)'"
        Send-Key $run '{RIGHT}'
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar without focus closes with exit code 0' 'the click and the keys select the expected date' '2026-12-10'
    }
    Invoke-Scenario 'idle CPU' {
        $run = Open-Calendar 'idle' @('--no-dismiss')
        Start-Sleep -Seconds 2 # let startup work finish
        $run.Process.Refresh()
        $before = $run.Process.TotalProcessorTime.TotalMilliseconds
        $watch = [Diagnostics.Stopwatch]::StartNew()
        Start-Sleep -Seconds $idleSeconds
        $run.Process.Refresh()
        if ($run.Process.HasExited) { throw 'the calendar exited while idle' }
        $percent = [math]::Round(($run.Process.TotalProcessorTime.TotalMilliseconds - $before) / $watch.Elapsed.TotalMilliseconds * 100, 2)
        $context.results.idleCpuPercentOfOneCore = $percent
        Assert-Check 'idle CPU is about zero' ($percent -le $idleLimitPercent) "$percent% of one core, limit $idleLimitPercent%"
    }
    Invoke-Scenario 'handles and objects after repeated opens' {
        $few = Measure-Closed 2
        $many = Measure-Closed 22
        $context.results.closedAfter2 = $few
        $context.results.closedAfter22 = $many
        foreach ($kind in 'handles', 'gdi', 'user') {
            $growth = [int]$many[$kind] - [int]$few[$kind]
            Assert-Check "$kind stay flat between 2 and 22 opens" ($growth -le $tolerance[$kind]) "$($few[$kind]) then $($many[$kind]), tolerance $($tolerance[$kind])"
        }
    }
    # After the resource checks: this process stays a UI Automation client.
    Invoke-Scenario 'UI Automation' {
        $run = Open-Calendar 'automation' @('--no-dismiss')
        Start-Sleep -Milliseconds 500
        $selected = 'Sunday 27 December 2026, week 52, today'
        $root = [Windows.Automation.AutomationElement]::FromHandle($run.Window)
        $grids = @(Find-Elements $root ([Windows.Automation.ControlType]::Calendar))
        if ($grids.Count -ne 1) { throw "expected one grid, found $($grids.Count)" }
        $grid = $grids[0]
        Assert-Check 'the grid is named by its month' ($grid.Current.Name -eq 'December 2026') $grid.Current.Name
        $size = (Get-Pattern $grid ([Windows.Automation.GridPattern])).Current
        Assert-Check 'the grid has 6 rows and 7 columns' ($size.RowCount -eq 6 -and $size.ColumnCount -eq 7) "$($size.RowCount) by $($size.ColumnCount)"
        $table = (Get-Pattern $grid ([Windows.Automation.TablePattern])).Current
        $columns = @($table.GetColumnHeaders() | ForEach-Object { $_.Current.Name }) -join ' '
        Assert-Check 'weekday column headers' ($columns -eq 'Monday Tuesday Wednesday Thursday Friday Saturday Sunday') $columns
        $rows = @($table.GetRowHeaders() | ForEach-Object { $_.Current.Name }) -join ', '
        Assert-Check 'week row headers' ($rows -eq 'Week 49, Week 50, Week 51, Week 52, Week 53, Week 1') $rows
        $days = @(Find-Elements $grid ([Windows.Automation.ControlType]::DataItem))
        Assert-Check '42 days' ($days.Count -eq 42) "$($days.Count)"
        $marked = @($days | Where-Object { (Get-Pattern $_ ([Windows.Automation.SelectionItemPattern])).Current.IsSelected })
        $chosen = @(Get-SelectedNames $grid)
        Assert-Check 'exactly one day is selected' ($marked.Count -eq 1 -and $chosen.Count -eq 1 -and $chosen[0] -eq $selected) "$($marked.Count) marked; selection: $($chosen -join ', ')"
        $ends = "$($days[0].Current.Name); $($days[-1].Current.Name)"
        Assert-Check 'days are named by date and week' ($ends -eq 'Monday 30 November 2026, week 49; Sunday 10 January 2027, week 1') $ends
        Assert-Check 'the selected day has the focus' ((Get-FocusedName) -eq $selected) (Get-FocusedName)
        foreach ($step in @(
                @('{TAB}', 'Today'), @('{TAB}', 'Copy'), @('{TAB}', 'Previous month'), @('{TAB}', 'Next month'),
                @('{TAB}', $selected), @('+{TAB}', 'Next month'))) {
            Send-Key $run $step[0]
            Assert-Check "$($step[0]) reaches '$($step[1])'" ((Get-FocusedName) -eq $step[1]) (Get-FocusedName)
        }
        $chosen = @(Get-SelectedNames $grid) -join ', '
        Assert-Check 'Tab keeps the date' ($chosen -eq $selected) $chosen
        Send-Key $run ' '
        $name = Wait-Name $grid 'January 2027'
        Assert-Check 'Space presses Next month' ($name -eq 'January 2027') $name
        Send-Key $run '+{TAB}'
        Send-Key $run '{ENTER}'
        $name = Wait-Name $grid 'December 2026'
        Assert-Check 'Enter presses Previous month' ($name -eq 'December 2026') $name
        $next = @(Find-Elements $root ([Windows.Automation.ControlType]::Button) | Where-Object { $_.Current.Name -eq 'Next month' })
        if ($next.Count -ne 1) { throw "expected one Next month button, found $($next.Count)" }
        (Get-Pattern $next[0] ([Windows.Automation.InvokePattern])).Invoke()
        $name = Wait-Name $grid 'January 2027'
        Assert-Check 'Invoke on Next month shows January' ($name -eq 'January 2027') $name
        $chosen = @(Get-SelectedNames $grid) -join ', '
        Assert-Check 'no day of the other month is selected' ($chosen -eq '') $chosen
        # The client does this: by default UI Automation calls SetFocus before Invoke
        # (IUIAutomation2::AutoSetFocus). The pop-up's own Invoke leaves the focus alone.
        Assert-Check 'the client focuses the button it invokes' ((Get-FocusedName) -eq 'Next month') (Get-FocusedName)
        $day = (Find-Id $run 'SelectedDay').Current.Name
        Assert-Check 'the selected day is read in the clock format' ($day -eq '2652.7') $day
        Assert-Check 'no copy status before a copy' ($null -eq (Find-Id $run 'CopyStatus')) 'it is listed'
        $copy = Get-Pattern (Find-Id $run 'Copy') ([Windows.Automation.InvokePattern])
        Set-Clipboard -Value $untouched
        $copy.Invoke()
        Assert-Clipboard 'Invoke on Copy copies what is read' $day
        # The status follows the clipboard a moment later, and is not listed before that.
        $deadline = [DateTime]::UtcNow.AddSeconds(3)
        while (!($confirmation = Find-Id $run 'CopyStatus') -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 50 }
        if (!$confirmation) { throw 'No copy status after a copy' }
        $status = $confirmation.Current.Name
        Assert-Check 'the copy is confirmed' ($status -eq 'Copied to the clipboard.') $status
        # Held by this script, the clipboard cannot be opened by the calendar.
        Set-Clipboard -Value $untouched
        if (![CalendarEvidence]::OpenClipboard([IntPtr]::Zero)) { throw 'The harness could not hold the clipboard' }
        try {
            $copy.Invoke()
            $status = Wait-Name $confirmation 'The clipboard is in use. Nothing was copied.'
            Assert-Check 'a busy clipboard is reported' ($status -eq 'The clipboard is in use. Nothing was copied.') $status
            Capture-Desktop 'copy-busy'
        } finally { [CalendarEvidence]::CloseClipboard() | Out-Null }
        Assert-Clipboard 'a busy clipboard is left as it was' $untouched
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar closes after UI Automation with exit code 0' 'UI Automation checks end on the expected date' '2026-12-27'
    }
    Invoke-Scenario 'ISO week dates around New Year' {
        foreach ($case in @(
                @{ date = '2021-01-01'; monday = '2020-12-28'; week = 53; text = '2053.5' },
                @{ date = '2021-01-04'; monday = '2021-01-04'; week = 1; text = '2101.1' },
                @{ date = '2022-01-02'; monday = '2021-12-27'; week = 52; text = '2152.7' },
                @{ date = '2022-01-03'; monday = '2022-01-03'; week = 1; text = '2201.1' })) {
            $date = $case.date
            $run = Open-Calendar "iso-$date" @('--no-dismiss', '--format', '%g%V.%u') -FixtureDate $date
            try {
                $day = (Find-Id $run 'SelectedDay').Current.Name
                $week = (Find-Id $run "Week-$($case.monday)").Current.Name
                Assert-Check "ISO week label on $date" ($week -ceq "Week $($case.week)") $week
                Assert-Check "selected ISO date on $date" ($day -ceq $case.text) $day
                Assert-Selected $run "copied ISO date on $date" $case.text
            } finally { Stop-Calendar $run.Process }
        }
    }
    # Also a UI Automation client, so after the resource checks too.
    Invoke-Scenario 'UI Automation with hidden parts' {
        foreach ($case in @(
                @{ name = 'no-today'; flags = @('--hide-today'); ids = 'Month PreviousMonth NextMonth Grid SelectedDay Copy'; tab = @('Copy', 'Previous month') },
                @{ name = 'no-day'; flags = @('--hide-selected-day'); ids = 'Month PreviousMonth NextMonth Grid Today'; tab = @('Today', 'Previous month') },
                @{ name = 'neither'; flags = @('--hide-today', '--hide-selected-day'); ids = 'Month PreviousMonth NextMonth Grid'; tab = @('Previous month', 'Next month') })) {
            $run = Open-Calendar "automation-$($case.name)" (@('--no-dismiss') + $case.flags)
            Start-Sleep -Milliseconds 500
            $ids = Get-PartIds $run
            Assert-Check "$($case.name): only the shown parts are listed" ($ids -eq $case.ids) $ids
            foreach ($expected in $case.tab) {
                Send-Key $run '{TAB}'
                Assert-Check "$($case.name): Tab reaches $expected" ((Get-FocusedName) -eq $expected) (Get-FocusedName)
            }
            Stop-Calendar $run.Process
        }
        # Without the selected day a copy is still confirmed, and a failure is also
        # written where the month was.
        $parts = New-Layout 'comfortable' $false $true
        $run = Open-Calendar 'automation-copy' @('--no-dismiss', '--hide-selected-day')
        [CalendarEvidence]::SetCursorPos(0, 0) | Out-Null
        Start-Sleep -Milliseconds 800
        $month = Get-TitlePixels $run $parts
        Set-Clipboard -Value $untouched
        Send-Key $run '^c'
        Assert-Clipboard 'Ctrl+C copies with the selected day hidden' '2652.7'
        $deadline = [DateTime]::UtcNow.AddSeconds(3)
        while (!($confirmation = Find-Id $run 'CopyStatus') -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 50 }
        if (!$confirmation) { throw 'No copy status after a copy' }
        Assert-Check 'a hidden day: the copy is confirmed' ($confirmation.Current.Name -eq 'Copied to the clipboard.') $confirmation.Current.Name
        Assert-Check 'a hidden day: a copy that worked keeps the month' (Wait-Title $run $parts $month $true) 'the title changed'
        Set-Clipboard -Value $untouched
        if (![CalendarEvidence]::OpenClipboard([IntPtr]::Zero)) { throw 'The harness could not hold the clipboard' }
        try {
            Send-Key $run '^c'
            $status = Wait-Name $confirmation 'The clipboard is in use. Nothing was copied.'
            Assert-Check 'a hidden day: a busy clipboard is reported' ($status -eq 'The clipboard is in use. Nothing was copied.') $status
            Assert-Check 'a hidden day: the failure is visible' (Wait-Title $run $parts $month $false) 'the title did not change'
            Capture-Desktop 'copy-busy-hidden-day'
        } finally { [CalendarEvidence]::CloseClipboard() | Out-Null }
        Send-Key $run '{RIGHT}'
        Assert-Check 'a hidden day: another day brings the month back' (Wait-Title $run $parts $month $true) 'the title stayed changed'
    }
    # After the resource checks, for the copy status it reads.
    Invoke-Scenario 'clicks without week numbers' {
        $parts = New-Layout 'compact' $false $false $true
        $run = Open-Calendar 'weeks-clicks' @('--no-dismiss', '--spacing', 'compact', '--hide-week-numbers')
        Start-Sleep -Milliseconds 500
        Set-Clipboard -Value $untouched
        Send-Click $run $parts.day9December '9 December'
        Send-Click $run $parts.copyButton 'Copy'
        Assert-Clipboard 'no week numbers: Copy copies the clicked day' '2650.3'
        Send-Click $run $parts.nextMonth 'Next month'
        Send-Click $run $parts.todayButton 'Today'
        Send-Click $run $parts.previousMonth 'Previous month'
        # The longest kind of message, in the narrowest window.
        if (![CalendarEvidence]::OpenClipboard([IntPtr]::Zero)) { throw 'The harness could not hold the clipboard' }
        try {
            Send-Key $run '^c'
            $deadline = [DateTime]::UtcNow.AddSeconds(5)
            while (!($failed = Find-Id $run 'CopyStatus') -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 50 }
            if (!$failed) { throw 'No copy status after a copy' }
            $status = Wait-Name $failed 'The clipboard is in use. Nothing was copied.'
            Assert-Check 'no week numbers: a busy clipboard is reported' ($status -eq 'The clipboard is in use. Nothing was copied.') $status
            Capture-Desktop 'copy-busy-no-week-numbers'
        } finally { [CalendarEvidence]::CloseClipboard() | Out-Null }
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar without week numbers closes with exit code 0' 'clicks without week numbers select the expected date' '2026-12-27'
    }
    # A UI Automation client too: what it sees without week numbers, and what becomes of
    # a week header it holds while the choice is applied.
    Invoke-Scenario 'week numbers hidden while open' {
        $run = Open-Calendar 'applied-weeks' @('--no-dismiss', '--hide-week-numbers', '--apply-after', '8000')
        Assert-Placed $run (New-Layout 'comfortable' $false $false) 'before hiding week numbers'
        $held = Find-Id $run 'Week-2026-11-30'
        Assert-Check 'a week header before hiding' ($null -ne $held) 'none found'
        Assert-Placed $run (New-Layout 'comfortable' $false $false $true) 'after hiding week numbers'
        $root = [Windows.Automation.AutomationElement]::FromHandle($run.Window)
        $grid = @(Find-Elements $root ([Windows.Automation.ControlType]::Calendar))[0]
        $deadline = [DateTime]::UtcNow.AddSeconds(5)
        do {
            $headers = @(Find-Elements $grid ([Windows.Automation.ControlType]::HeaderItem) | ForEach-Object { $_.Current.Name }) -join ' '
            if ($headers -notlike '*Week *') { break }
            Start-Sleep -Milliseconds 50
        } while ([DateTime]::UtcNow -lt $deadline)
        Assert-Check 'only weekday headers are listed' ($headers -eq 'Monday Tuesday Wednesday Thursday Friday Saturday Sunday') $headers
        $table = (Get-Pattern $grid ([Windows.Automation.TablePattern])).Current
        $rows = @($table.GetRowHeaders())
        Assert-Check 'the table has no row headers' (!$rows.Count) "$($rows.Count)"
        $days = @(Find-Elements $grid ([Windows.Automation.ControlType]::DataItem))
        Assert-Check 'still 42 days' ($days.Count -eq 42) "$($days.Count)"
        $item = (Get-Pattern $days[0] ([Windows.Automation.TableItemPattern])).Current
        $of = "$(@($item.GetRowHeaderItems()).Count) row and $(@($item.GetColumnHeaderItems() | ForEach-Object { $_.Current.Name }) -join ' ') column headers"
        Assert-Check 'a day has a weekday header and no week header' ($of -eq '0 row and Monday column headers') $of
        Assert-Check 'days are named without their week' ($days[0].Current.Name -eq 'Monday 30 November 2026') $days[0].Current.Name
        # A method, not .Current: PowerShell hides what a property throws.
        $deadline = [DateTime]::UtcNow.AddSeconds(5)
        do {
            $said = $null
            try { if ($held) { $said = $held.GetCurrentPropertyValue([Windows.Automation.AutomationElement]::NameProperty) } } catch {}
            if (!$said) { break }
            Start-Sleep -Milliseconds 50
        } while ([DateTime]::UtcNow -lt $deadline)
        Assert-Check 'a held week header is gone' (!$said) "it still says '$said'"
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar closes after hiding week numbers with exit code 0' 'hiding week numbers keeps the date' $today
    }
    # The example starts with the default layout and then applies the flags, as the
    # app does when Settings are applied while the calendar is open.
    Invoke-Scenario 'applied while open' {
        $run = Open-Calendar 'applied' @('--no-dismiss', '--spacing', 'compact', '--hide-today', '--hide-selected-day', '--apply-after', '8000')
        Assert-Placed $run (New-Layout 'comfortable' $false $false) 'before applying'
        Send-Key $run '{TAB}'
        Assert-Check 'Today has the focus before applying' ((Get-FocusedName) -eq 'Today') (Get-FocusedName)
        Assert-Placed $run (New-Layout 'compact' $true $true) 'after applying'
        $selected = 'Sunday 27 December 2026, week 52, today'
        $name = Get-FocusedName
        Assert-Check 'the focus moves from the hidden part to the day' ($name -eq $selected) $name
        $ids = Get-PartIds $run
        Assert-Check 'the applied parts leave the tree' ($ids -eq 'Month PreviousMonth NextMonth Grid') $ids
        Send-Key $run '{RIGHT}'
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar closes after applying with exit code 0' 'the keys still work after applying' '2026-12-28'
    }
    # The open window grows, its text with it, and is clicked where Large has things.
    Invoke-Scenario 'large applied while open' {
        $parts = New-Layout 'large' $false $false
        $run = Open-Calendar 'applied-large' @('--no-dismiss', '--spacing', 'large', '--apply-after', '8000')
        Assert-Placed $run (New-Layout 'comfortable' $false $false) 'before applying Large'
        Assert-Placed $run $parts 'after applying Large'
        Assert-Painted $run 'dark' '' $parts 'applied-large'
        Set-Clipboard -Value $untouched
        Send-Click $run $parts.day9December '9 December'
        Send-Click $run $parts.copyButton 'Copy'
        Assert-Clipboard 'applied Large: Copy copies the clicked day' '2650.3'
        Send-Key $run '{ESC}'
        Assert-Closed $run 'calendar closes after applying Large with exit code 0' 'clicks reach the Large parts' '2026-12-09'
    }
    # A frame drawn right after the window is shown can be lost while other windows appear,
    # which leaves the calendar open, focused and invisible. The terminal of wsl.exe and a
    # busy desktop are both needed: without the DwmFlush in CalendarPopup, Windows 11 ARM64
    # lost 58 of 240 calendars this way, and none of 90 without the constant screen copies.
    Invoke-Scenario 'drawn while other windows appear' {
        $b = [Windows.Forms.SystemInformation]::VirtualScreen
        $desktop = New-Object Drawing.Bitmap $b.Width, $b.Height
        $copier = [Drawing.Graphics]::FromImage($desktop)
        $opened = 0; $missing = 0
        # The workflow keeps wsl.exe from starting; this group needs its terminal.
        Remove-Item $wslBlock -Recurse -ErrorAction SilentlyContinue
        foreach ($round in 1..10) {
            # The click also closes a Start menu, which would cover the calendars.
            $fixture.Show()
            Click-Fixture
            $fixture.Hide()
            [CalendarEvidence]::SetCursorPos(0, 0) | Out-Null
            $runs = @(foreach ($place in 0..5) {
                    if ($place -eq $round % 6) {
                        if ($isWindows11) { Start-Process wsl.exe }
                        else { Start-Process cmd.exe -ArgumentList '/c ping -n 3 127.0.0.1 >nul' }
                    }
                    # Three open downwards from the top edge, three upwards from the taskbar.
                    $anchor = "$(5 + 335 * ($place % 3)),$(if ($place -lt 3) { 5 } else { 714 }),302,4"
                    $name = "crowd-$round-$place"
                    $process = Start-Process $exe -PassThru -NoNewWindow -RedirectStandardError (Join-Path $output "$name.stderr.txt") `
                        -ArgumentList @('--today', $today, '--no-dismiss', '--anchor', $anchor)
                    $started.Add($process)
                    [pscustomobject]@{ Name = $name; Process = $process; Window = [IntPtr]::Zero }
                })
            $watch = [Diagnostics.Stopwatch]::StartNew()
            do {
                $copier.CopyFromScreen($b.Left, $b.Top, 0, 0, $desktop.Size)
                Start-Sleep -Milliseconds 10
                foreach ($run in $runs) { if ($run.Window -eq [IntPtr]::Zero) { $run.Window = [CalendarEvidence]::Find($run.Process.Id, $title) } }
                $waiting = @($runs | Where-Object { $_.Window -eq [IntPtr]::Zero }).Count
            } while ($waiting -and $watch.Elapsed.TotalSeconds -lt 20)
            if ($waiting) { throw "$waiting of 6 calendars did not open" }
            $watch.Restart()
            while ($watch.ElapsedMilliseconds -lt 1400) {
                $copier.CopyFromScreen($b.Left, $b.Top, 0, 0, $desktop.Size)
                Start-Sleep -Milliseconds 10
            }
            $areas = @(foreach ($run in $runs) {
                    $rect = Get-WindowRectangle $run.Window
                    [Drawing.Rectangle]::FromLTRB($rect.Left, $rect.Top, $rect.Right, $rect.Bottom)
                })
            foreach ($i in 0..4) { foreach ($j in ($i + 1)..5) { if ($areas[$i].IntersectsWith($areas[$j])) { throw 'the calendars overlap, so nothing can be said about them' } } }
            $before = $missing
            foreach ($i in 0..5) {
                $bitmap = New-Object Drawing.Bitmap $areas[$i].Width, $areas[$i].Height
                $graphics = [Drawing.Graphics]::FromImage($bitmap)
                try {
                    $graphics.CopyFromScreen($areas[$i].Location, [Drawing.Point]::Empty, $bitmap.Size)
                    $scale = [CalendarEvidence]::GetDpiForWindow($runs[$i].Window) / 96
                    # The window takes the hit even when nothing of it was drawn.
                    foreach ($point in @(20, 20), $layout.nextMonth, $layout.todayButton) {
                        $x = [int]($areas[$i].Left + $point[0] * $scale); $y = [int]($areas[$i].Top + $point[1] * $scale)
                        if (![CalendarEvidence]::Hits($x, $y, $runs[$i].Window)) { throw 'another window covers a calendar' }
                    }
                    $opened++
                    if (@(Get-BrokenEdges $bitmap $layout.todayEdges $scale).Count) { $missing++ }
                } finally { $graphics.Dispose(); $bitmap.Dispose() }
            }
            if ($missing -gt $before) { Capture-Desktop "crowd-$round" }
            foreach ($run in $runs) { Stop-Calendar $run.Process; Remove-Item (Join-Path $output "$($run.Name).stderr.txt") -ErrorAction SilentlyContinue }
            Stop-Terminals
        }
        $copier.Dispose(); $desktop.Dispose()
        if ($isWindows11) { & "$PSScriptRoot/block-wsl-prompt.ps1" }
        $fixture.Show()
        Assert-Check 'every calendar is drawn while other windows appear' ($missing -eq 0) "$missing of $opened were invisible"
    }
    # Recorded only: hosted runners are shared virtual machines and timings vary.
    Invoke-Scenario 'opening time' {
        # Comfortable, then Large, which draws more pixels.
        # And three comfortable months, which are three times as many days.
        $cases = @(@('openMilliseconds', 'comfortable'), @('openMillisecondsLarge', 'large'),
            @('openMillisecondsThreeMonths', 'comfortable', '--view', 'side-by-side'),
            @('openMillisecondsContinuous', 'comfortable', '--view', 'continuous'),
            @('openMillisecondsStacked', 'comfortable', '--view', 'stacked'))
        foreach ($case in $cases) {
            $times = @(foreach ($i in 1..5) {
                $run = Open-Calendar 'timing' (@('--no-dismiss', '--spacing', $case[1]) + @($case | Select-Object -Skip 2))
                $run.Watch.Elapsed.TotalMilliseconds
                Stop-Calendar $run.Process
            }) | Sort-Object
            $context.results[$case[0]] = [ordered]@{ median = [int]$times[2]; min = [int]$times[0]; max = [int]$times[-1] }
        }
    }
} finally {
    foreach ($process in $started) { Stop-Calendar $process }
    $fixture.Dispose()
    Save-Context
}

if ($Part -eq 'Scale') {
    if ($context.failed.Count) { throw "Calendar checks at $Percent% failed: $($context.failed -join '; ')" }
    return
}

$summary = "Calendar pop-up: open median $($context.results.openMilliseconds.median) ms (process start to visible window), " +
    "three months $($context.results.openMillisecondsThreeMonths.median) ms, " +
    "continuous weeks $($context.results.openMillisecondsContinuous.median) ms, " +
    "stacked months $($context.results.openMillisecondsStacked.median) ms, " +
    "closed after 22 opens $($context.results.closedAfter22.privateWorkingSetMiB) MiB private working set, " +
    "idle CPU $($context.results.idleCpuPercentOfOneCore)%, $($context.failed.Count) failed checks."
Write-Host $summary
if ($env:GITHUB_STEP_SUMMARY) { $summary | Add-Content $env:GITHUB_STEP_SUMMARY }
if ($context.failed.Count) { throw "Calendar checks failed: $($context.failed -join '; ')" }
