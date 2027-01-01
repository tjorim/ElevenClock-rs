# Development-only test of the ElevenClock calendar in the real app, opened from its clock,
# on an ephemeral Windows CI desktop. Not installed. It writes the app's preferences, sends
# real clicks and, depending on the part, turns on high contrast or auto-hide and restarts
# Explorer. Everything it changes is put back. A privacy screen at desktop startup is
# handled earlier by test-rust-taskbar.ps1 -PrepareHostedDesktop.
param(
    # The release app: the timing is of a release build.
    [Parameter(Mandatory)][string]$Executable,
    # Timing: from the click to a visible calendar, recorded and not judged. HighContrast,
    # Explorer (a restart while the calendar is open) and AutoHide are checks. Clock
    # checks the calendar at the display scale that the caller has set. Tooltip checks what
    # hovering over the clock shows, which needs the same pointer and calendar. SecondZone
    # checks the time of another zone on the clock and in the tooltip.
    # AutoHide goes first: after the timing and high contrast, the taskbar of these
    # desktops stayed on the screen although Windows reported auto-hide as on.
    [ValidateSet('Timing', 'HighContrast', 'Explorer', 'AutoHide', 'Clock', 'Tooltip', 'SecondZone', 'PowerNotifications')]
    [string[]]$Part = @('AutoHide', 'Tooltip', 'SecondZone', 'Timing', 'HighContrast', 'PowerNotifications', 'Explorer'),
    [int]$Percent = 100,
    [string]$OutputDirectory = 'native-evidence/calendar-app',
    # Starts of the app for the timing, and openings of each after the first.
    [int]$Starts = 3,
    [int]$Repeats = 5
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This changes settings and sends real input; it only runs on ephemeral GitHub runners' }
. (Join-Path $PSScriptRoot 'rust-settings-ui.ps1')
Add-Type @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
public static class CalendarApp {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct Mouse { public int X, Y; public uint Data, Flags, Time; public IntPtr Extra; }
    [StructLayout(LayoutKind.Explicit, Size=40)] public struct Input { [FieldOffset(0)] public uint Type; [FieldOffset(8)] public Mouse Mouse; }
    [StructLayout(LayoutKind.Sequential)] struct Appbar { public uint Size; public IntPtr Window; public uint Message, Edge; public Rect Bounds; public IntPtr Param; }
    [StructLayout(LayoutKind.Sequential)] public struct HighContrast { public uint Size, Flags; public IntPtr Scheme; }
    [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] inputs, int size);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowW(string kind, string title);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr window);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr window, IntPtr dc);
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleBitmap(IntPtr dc, int width, int height);
    [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc, IntPtr item);
    [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr to, int x, int y, int width, int height, IntPtr from, int fromX, int fromY, uint operation);
    [DllImport("gdi32.dll")] static extern uint GetPixel(IntPtr dc, int x, int y);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr item);
    [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
    [DllImport("shell32.dll")] static extern UIntPtr SHAppBarMessage(uint message, ref Appbar data);
    [DllImport("user32.dll", EntryPoint="SystemParametersInfoW")] static extern bool WorkAreaParameter(uint action, uint size, ref Rect value, uint flags);
    [DllImport("user32.dll", EntryPoint="SystemParametersInfoW", SetLastError=true)] static extern bool ContrastParameter(uint action, uint size, ref HighContrast value, uint flags);
    [DllImport("user32.dll")] public static extern uint GetSysColor(int index);

    static void Send(uint flags, int x, int y) {
        var input = new Input { Mouse = new Mouse { X = x, Y = y, Flags = flags } };
        if (SendInput(1, new [] { input }, Marshal.SizeOf(typeof(Input))) != 1) throw new InvalidOperationException("Input injection failed");
    }
    // A real pointer move, which is what reveals an auto-hide taskbar.
    public static void Move(int x, int y) {
        int width = GetSystemMetrics(0), height = GetSystemMetrics(1);
        Send(0x8001, (int)((long)x * 65535 / (width - 1)), (int)((long)y * 65535 / (height - 1)));
    }
    public static void Press() { Send(2, 0, 0); Thread.Sleep(40); Send(4, 0, 0); }
    public static bool Hits(int x, int y, IntPtr window) { return WindowFromPoint(new Point { X = x, Y = y }) == window; }
    public static Rect WorkArea() {
        var area = new Rect();
        if (!WorkAreaParameter(0x30, 0, ref area, 0)) throw new InvalidOperationException("No work area");
        return area;
    }
    public static uint TaskbarState() {
        var data = new Appbar { Size = (uint)Marshal.SizeOf(typeof(Appbar)) };
        return SHAppBarMessage(4, ref data).ToUInt32();
    }
    // Only the auto-hide bit, the one Windows still uses.
    public static void TaskbarState(uint state) {
        var data = new Appbar { Size = (uint)Marshal.SizeOf(typeof(Appbar)), Window = FindWindowW("Shell_TrayWnd", null), Param = new IntPtr(state & 1) };
        SHAppBarMessage(10, ref data);
    }
    public static HighContrast ReadContrast() {
        var value = new HighContrast { Size = (uint)Marshal.SizeOf(typeof(HighContrast)) };
        if (!ContrastParameter(0x42, value.Size, ref value, 0)) throw new System.ComponentModel.Win32Exception();
        return value;
    }
    public static void Contrast(uint flags, string scheme) {
        var value = new HighContrast { Size = (uint)Marshal.SizeOf(typeof(HighContrast)), Flags = flags,
            Scheme = Marshal.StringToHGlobalUni(scheme) };
        try { if (!ContrastParameter(0x43, value.Size, ref value, 2)) throw new System.ComponentModel.Win32Exception(); }
        finally { Marshal.FreeHGlobal(value.Scheme); }
    }

    public static uint Pixel(int x, int y) {
        IntPtr screen = GetDC(IntPtr.Zero);
        try { return GetPixel(screen, x, y); } finally { ReleaseDC(IntPtr.Zero, screen); }
    }
    // Waits for the screen to differ from `before` at a point. Reading the screen waits for
    // the compositor, about one refresh, so a time from this is at most that much too long.
    static double WaitForChange(int x, int y, uint before, Stopwatch watch, int timeoutMs, out uint seen) {
        IntPtr screen = GetDC(IntPtr.Zero);
        try {
            do {
                seen = GetPixel(screen, x, y);
                if (seen != before) return watch.Elapsed.TotalMilliseconds;
            } while (watch.Elapsed.TotalMilliseconds < timeoutMs);
            return -1;
        } finally { ReleaseDC(IntPtr.Zero, screen); }
    }
    public static double WaitForChange(int x, int y, uint before, Stopwatch watch, int timeoutMs) {
        uint seen; return WaitForChange(x, y, before, watch, timeoutMs, out seen);
    }
    // Clicks where the pointer is and watches the process' calendar, without sleeping
    // between looks. All times are in milliseconds from just before the button is
    // released, which is when the app acts; -1 means not seen. Returns: window created,
    // visible, in front, a pixel of its left margin changed on the screen, and that
    // pixel's x, y and color. The screen is read on a thread of its own, because each read
    // takes long enough to delay the other times.
    public static double[] TimedClick(int process, int holdMs, int timeoutMs) {
        double created = -1, visible = -1, front = -1, drawn = -1;
        int atX = 0, atY = 0;
        uint color = 0;
        Thread reader = null;
        IntPtr screen = GetDC(IntPtr.Zero);
        int width = GetSystemMetrics(0), height = GetSystemMetrics(1);
        IntPtr memory = CreateCompatibleDC(screen), bitmap = CreateCompatibleBitmap(screen, width, height);
        IntPtr old = SelectObject(memory, bitmap);
        try {
            BitBlt(memory, 0, 0, width, height, screen, 0, 0, 0x00CC0020);
            Send(2, 0, 0);
            Thread.Sleep(holdMs);
            var watch = Stopwatch.StartNew();
            Send(4, 0, 0);
            while (watch.Elapsed.TotalMilliseconds < timeoutMs) {
                IntPtr window = FindWindowW("ElevenClock-rs.CalendarPopup", null);
                uint owner = 0;
                if (window != IntPtr.Zero) GetWindowThreadProcessId(window, out owner);
                if (owner == (uint)process) {
                    double now = watch.Elapsed.TotalMilliseconds;
                    if (created < 0) created = now;
                    if (visible < 0 && IsWindowVisible(window)) visible = now;
                    if (visible >= 0 && front < 0 && GetForegroundWindow() == window) front = now;
                    Rect rect;
                    if (visible >= 0 && reader == null && GetWindowRect(window, out rect)) {
                        atX = rect.Left + 6; atY = (rect.Top + rect.Bottom) / 2;
                        uint before = GetPixel(memory, atX, atY);
                        reader = new Thread(() => { drawn = WaitForChange(atX, atY, before, watch, timeoutMs, out color); });
                        reader.Start();
                    }
                    if (reader != null && (front >= 0 || now > visible + 500)) break;
                }
                Thread.Sleep(0);
            }
            if (reader != null) reader.Join();
        } finally {
            SelectObject(memory, old); DeleteObject(bitmap); DeleteDC(memory); ReleaseDC(IntPtr.Zero, screen);
        }
        return new [] { created, visible, front, drawn, atX, atY, color };
    }
}
'@
$exe = (Resolve-Path $Executable).Path
New-Item -ItemType Directory -Force $OutputDirectory | Out-Null
$output = (Resolve-Path $OutputDirectory).Path
$data = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs'
$preferences = Join-Path $data 'preferences.dat'
$context = [ordered]@{
    source = (& git rev-parse HEAD).Trim()
    executableSha256 = (Get-FileHash $exe -Algorithm SHA256).Hash
    results = [ordered]@{}
    failed = @()
}
function Save-Context { $context | ConvertTo-Json -Depth 8 | Set-Content -Encoding utf8 (Join-Path $output 'context.json') }
function Assert-Check([string]$Name, [bool]$Passed, [string]$Observed = '') {
    if ($Passed) { Write-Host "passed: $Name"; return }
    $script:context.failed += "$Name ($Observed)"
    Write-Host "::error::Calendar check failed: $Name ($Observed)"
    Save-Log
}
# The app's log says why a calendar closed by itself; it goes with the evidence.
function Save-Log {
    Get-ChildItem -LiteralPath $data -Filter '*.log' -ErrorAction SilentlyContinue |
        Copy-Item -Destination $output -Force
}
# Where the clock is and which window has the focus, without any title.
function Get-Scene($App) {
    $clock = Get-Clock $App
    $front = [SettingsUi]::GetForegroundWindow()
    $calendar = Get-Calendar $App
    [ordered]@{
        clock = if ($clock -eq [IntPtr]::Zero) { 'not on the screen' } else { Format-Rect (Get-Rect $clock) }
        front = "$(Get-ForegroundName), window $front"
        calendar = "$calendar"
    }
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
# The window alone, as it is on the screen. The caller disposes the bitmap.
function Capture-Window([IntPtr]$Window, [string]$Name) {
    $r = Get-Rect $Window
    $bitmap = New-Object Drawing.Bitmap ($r.Right - $r.Left), ($r.Bottom - $r.Top)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try { $graphics.CopyFromScreen($r.Left, $r.Top, 0, 0, $bitmap.Size) } finally { $graphics.Dispose() }
    $bitmap.Save((Join-Path $output "$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
    $bitmap
}

function Get-ForegroundName {
    [uint32]$owner = 0
    [SettingsUi]::GetWindowThreadProcessId([SettingsUi]::GetForegroundWindow(), [ref]$owner) | Out-Null
    "$((Get-Process -Id $owner -ErrorAction SilentlyContinue).ProcessName)"
}
function Get-Calendar($App) { [SettingsUi]::WindowOfClass($App.Id, 'ElevenClock-rs.CalendarPopup') }
function Get-Clock($App) { [SettingsUi]::Clock($App.Id) }

# A quiet start with the ElevenClock calendar as the click action. Returns once the
# clock is up and the start has settled.
function Start-App([string]$Theme = '', [hashtable]$More = @{}) {
    Stop-App
    New-Item -ItemType Directory -Force $data | Out-Null
    $document = [ordered]@{
        version = 14; format = "%H:%M`n%g%V.%u"; monitors = 'primary'; font_size_pt = 9; theme = 'system'
        first_run_completed = $true; update_check_enabled = $false; bold = $false; italic = $false
        cover_notifications = $false; cover_windows_clock = $false; app_calendar = $true
        # No banner or notification of an update, which would appear where the calendar does.
        last_seen_version = '999.0.0'; last_notified_notes_version = '999.0.0'
    }
    if ($Theme) { $document.calendar_theme = $Theme }
    foreach ($name in $More.Keys) { $document[$name] = $More[$name] }
    [IO.File]::WriteAllText($preferences, ($document | ConvertTo-Json -Compress))
    $app = Start-Process $exe -ArgumentList '--startup' -PassThru
    $null = $app.Handle
    $script:started = $app
    Wait-Ui { (Get-Clock $app) -ne [IntPtr]::Zero } 'the clock' 60
    Start-Sleep -Seconds 3
    $app
}
function Stop-App {
    if ($script:started -and !$script:started.HasExited) { $script:started.Kill(); $script:started.WaitForExit(5000) | Out-Null }
    Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | Stop-Process -Force
}

# The middle of the visible clock, once nothing covers it.
function Find-Clock($App) {
    $clock = Get-Clock $App
    $rect = Get-Rect $clock
    $x = [int](($rect.Left + $rect.Right) / 2); $y = [int](($rect.Top + $rect.Bottom) / 2)
    # Windows 11 can open Start by itself after an Explorer restart, which keeps the
    # taskbar above the clock. Escape goes only to those shell panels.
    foreach ($attempt in 1..10) {
        if ([CalendarApp]::Hits($x, $y, $clock)) { return $x, $y }
        if ((Get-ForegroundName) -in 'StartMenuExperienceHost', 'SearchHost', 'ShellExperienceHost') { [Windows.Forms.SendKeys]::SendWait('{ESC}') }
        Start-Sleep -Seconds 1
    }
    throw "Another window covers the clock at $x,$y; foreground process: '$(Get-ForegroundName)'"
}
# A small window of an ordinary program, in front of the runner's own console, which moves
# about and can cover any part of the desktop. A click on it stands for normal use: a closed
# shell panel can otherwise keep the foreground, and Windows then refuses the calendar it.
$otherTitle = 'Calendar test: another program'
function Start-Other {
    $code = "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.Text = '$otherTitle'; `$f.StartPosition = 'Manual'; `$f.Location = '40,40'; `$f.Size = '300,160'; `$f.TopMost = `$true; [Windows.Forms.Application]::Run(`$f)"
    $script:other = Start-Process pwsh -NoNewWindow -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -PassThru
    Wait-Ui { [SettingsUi]::FindWindowW([NullString]::Value, $otherTitle) -ne [IntPtr]::Zero } 'the other program' 30
    Start-Sleep -Milliseconds 500
}
function Click-Other {
    $window = [SettingsUi]::FindWindowW([NullString]::Value, $otherTitle)
    foreach ($attempt in 1..10) {
        $r = Get-Rect $window
        [CalendarApp]::Move([int](($r.Left + $r.Right) / 2), [int](($r.Top + $r.Bottom) / 2))
        [CalendarApp]::Press()
        Start-Sleep -Milliseconds 500
        if ([SettingsUi]::GetForegroundWindow() -eq $window) { return }
    }
    throw "A click on the other program did not activate it; foreground process: '$(Get-ForegroundName)'"
}
function Click-Clock($App) {
    $x, $y = Find-Clock $App
    [CalendarApp]::Move($x, $y)
    [CalendarApp]::Press()
}
function Open-FromClock($App) {
    # The app ignores a second click within 400 ms.
    Start-Sleep -Milliseconds 600
    $before = Get-Scene $App
    Click-Clock $App
    $opened = $null
    try {
        Wait-Ui { (Get-Calendar $App) -ne [IntPtr]::Zero } 'a click on the clock to open the calendar' 5
        $opened = Get-Scene $App
        Start-Sleep -Milliseconds 700
    } finally {
        $after = Get-Scene $App
        $opening = [ordered]@{ before = $before; opened = $opened; after = $after }
        $context.results.openings = @($context.results.openings) + @($opening) | Where-Object { $_ }
        if ($after.calendar -eq '0') { Assert-Check 'the calendar is still open after opening' $false ($opening | ConvertTo-Json -Compress) }
    }
    Get-Calendar $App
}
function Close-ByClock($App, [string]$Name) {
    Click-Clock $App
    Wait-Ui { (Get-Calendar $App) -eq [IntPtr]::Zero } "$Name`: a second click on the clock to close the calendar" 5
    Start-Sleep -Milliseconds 600
    Assert-Check "$Name`: the click that closed the calendar leaves it closed" ((Get-Calendar $App) -eq [IntPtr]::Zero) 'it opened again'
}
function Format-Rect($R) { "$($R.Left),$($R.Top),$($R.Right),$($R.Bottom)" }

# 8 DIPs above its clock, the default comfortable month of 302 by 344, on the screen.
function Assert-Placed([IntPtr]$Calendar, [IntPtr]$Clock, [string]$Name, $Area) {
    $r = Get-Rect $Calendar; $c = Get-Rect $Clock
    $scale = [SettingsUi]::GetDpiForWindow($Calendar) / 96
    $observed = "calendar $(Format-Rect $r), clock $(Format-Rect $c), area $(Format-Rect $Area), scale $scale"
    Assert-Check "$Name`: the calendar has its size" ([math]::Abs($r.Right - $r.Left - 302 * $scale) -le 2 -and [math]::Abs($r.Bottom - $r.Top - 344 * $scale) -le 2) $observed
    Assert-Check "$Name`: it is beside its clock" ([math]::Abs($c.Top - 8 * $scale - $r.Bottom) -le 2 -and $r.Left -lt $c.Right -and $r.Right -gt $c.Left) $observed
    Assert-Check "$Name`: it is inside the screen area" ($r.Left -ge $Area.Left -and $r.Top -ge $Area.Top -and $r.Right -le $Area.Right -and $r.Bottom -le $Area.Bottom) $observed
}

function Test-Clock {
    $app = Start-App
    Click-Other
    $calendar = Open-FromClock $app
    $dpi = [SettingsUi]::GetDpiForWindow($calendar)
    Assert-Check "the calendar from the clock has the DPI of $Percent%" ($dpi -eq $Percent * 96 / 100) "$dpi"
    Assert-Placed $calendar (Get-Clock $app) "at $Percent%" ([CalendarApp]::WorkArea())
    Capture-Desktop "desktop-clock-$Percent"
    (Capture-Window $calendar "calendar-clock-$Percent").Dispose()
    Close-ByClock $app "at $Percent%"
}

function Test-HighContrast {
    $contrast = [CalendarApp]::ReadContrast()
    $scheme = [Runtime.InteropServices.Marshal]::PtrToStringUni($contrast.Scheme)
    try {
        # A light theme of its own, which high contrast has to replace. Contrast is
        # turned on while the app runs, as a user would.
        $app = Start-App 'paper'
        [CalendarApp]::Contrast(($contrast.Flags -bor 1), 'High Contrast Black')
        Start-Sleep -Seconds 4
        Assert-Check 'Windows enabled high contrast' (([CalendarApp]::ReadContrast().Flags -band 1) -ne 0)
        Wait-Ui { (Get-Clock $app) -ne [IntPtr]::Zero } 'the clock in high contrast' 30
        Click-Other
        $calendar = Open-FromClock $app
        [SettingsUi]::SetCursorPos(0, 0) | Out-Null
        Start-Sleep -Milliseconds 800
        Capture-Desktop 'desktop-high-contrast'
        $bitmap = Capture-Window $calendar 'calendar-high-contrast'
        try {
            # COLORREF is 0x00BBGGRR.
            $colors = foreach ($index in 5, 8) {
                $value = [CalendarApp]::GetSysColor($index)
                [Drawing.Color]::FromArgb(255, $value -band 0xff, ($value -shr 8) -band 0xff, ($value -shr 16) -band 0xff)
            }
            $window, $text = $colors
            $counts = @{ window = 0; text = 0; total = 0 }
            foreach ($y in 0..($bitmap.Height - 1)) {
                foreach ($x in 0..($bitmap.Width - 1)) {
                    $pixel = $bitmap.GetPixel($x, $y).ToArgb()
                    $counts.total++
                    if ($pixel -eq $window.ToArgb()) { $counts.window++ } elseif ($pixel -eq $text.ToArgb()) { $counts.text++ }
                }
            }
            $scale = [SettingsUi]::GetDpiForWindow($calendar) / 96
            $margin = $bitmap.GetPixel([int](6 * $scale), [int]($bitmap.Height / 2))
            $observed = "window $($window.Name), text $($text.Name), margin $($margin.Name), of $($counts.total) pixels $($counts.window) window and $($counts.text) text"
            $context.results.highContrast = $observed
            Write-Host "High contrast: $observed"
            Assert-Check 'the high contrast colors differ from each other' ($window.ToArgb() -ne $text.ToArgb()) $observed
            Assert-Check 'the background is the system window color' ($margin.ToArgb() -eq $window.ToArgb()) $observed
            # The selected day is filled with the text color; a smoothed edge or letter
            # is a mix of the two and is in neither count.
            Assert-Check 'the selected day is filled with the system text color' ($counts.text -ge 400) $observed
            Assert-Check 'almost all pixels are the two system colors' (($counts.window + $counts.text) -ge 0.9 * $counts.total) $observed
        } finally { $bitmap.Dispose() }
        Close-ByClock $app 'high contrast'
    } finally {
        Stop-App
        [CalendarApp]::Contrast($contrast.Flags, $scheme)
        Start-Sleep -Seconds 3
    }
}

function Test-Explorer {
    $app = Start-App
    Click-Other
    $calendar = Open-FromClock $app
    $oldClock = Get-Clock $app
    try {
        $session = (Get-Process -Id $PID).SessionId
        Get-Process explorer -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session } | Stop-Process -Force
        $since = [Diagnostics.Stopwatch]::StartNew()
        while ((Get-Calendar $app) -ne [IntPtr]::Zero -and $since.ElapsedMilliseconds -lt 15000) { Start-Sleep -Milliseconds 20 }
        $closedMs = $since.ElapsedMilliseconds
        Assert-Check 'an Explorer restart closes the open calendar' ((Get-Calendar $app) -eq [IntPtr]::Zero) "still open after $closedMs ms"
    } finally {
        # Windows normally restarts the shell itself; start it if it did not.
        Start-Sleep -Seconds 3
        if ([SettingsUi]::FindWindowW('Shell_TrayWnd', [NullString]::Value) -eq [IntPtr]::Zero) { Start-Process explorer.exe | Out-Null }
    }
    Wait-Ui { [SettingsUi]::FindWindowW('Shell_TrayWnd', [NullString]::Value) -ne [IntPtr]::Zero } 'the Explorer taskbar' 45
    Wait-Ui { $now = Get-Clock $app; $now -ne [IntPtr]::Zero -and $now -ne $oldClock } 'a new clock after the restart' 90
    Start-Sleep -Seconds 5
    $app.Refresh()
    Assert-Check 'the app survives the restart' (!$app.HasExited)
    Assert-Check 'the calendar does not come back by itself' ((Get-Calendar $app) -eq [IntPtr]::Zero) 'it is open'
    Click-Other
    $calendar = Open-FromClock $app
    Assert-Placed $calendar (Get-Clock $app) 'after the restart' ([CalendarApp]::WorkArea())
    Capture-Desktop 'desktop-after-explorer-restart'
    Close-ByClock $app 'after the restart'
    $context.results.explorer = [ordered]@{ closedMs = $closedMs; reopened = $true }
}

function Get-Tooltip($App) { [SettingsUi]::WindowOfClass($App.Id, 'tooltips_class32') }
# What a screen reader is given for it.
function Get-TooltipText($App) {
    $tooltip = Get-Tooltip $App
    if ($tooltip -ne [IntPtr]::Zero) { [Windows.Automation.AutomationElement]::FromHandle($tooltip).Current.Name }
}
# Onto the clock from elsewhere, as a hover starts.
function Enter-Clock($App) {
    $x, $y = Find-Clock $App
    [CalendarApp]::Move($x, [int]($y / 2))
    Start-Sleep -Milliseconds 300
    [CalendarApp]::Move($x - 2, $y)
    [CalendarApp]::Move($x, $y)
}
function Leave-Clock($App) {
    $screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    [CalendarApp]::Move([int]($screen.Width / 2), [int]($screen.Height / 3))
    Wait-Ui { (Get-Tooltip $App) -eq [IntPtr]::Zero } 'the tooltip to go when the pointer leaves' 5
}
function Test-NoTooltip($App, [string]$Name) {
    $seen = $false
    foreach ($look in 1..20) {
        if ((Get-Tooltip $App) -ne [IntPtr]::Zero) { $seen = $true }
        Start-Sleep -Milliseconds 100
    }
    Assert-Check $Name (!$seen) "it shows '$(Get-TooltipText $App)'"
}
function Get-FullDate { (Get-Date).ToString('dddd d MMMM yyyy', [Globalization.CultureInfo]::InvariantCulture) }

function Test-Tooltip {
    # Nothing about the tooltip in the preferences: it is on, with the full date.
    $app = Start-App
    Click-Other
    $expected = @(Get-FullDate)
    Enter-Clock $app
    Wait-Ui { (Get-Tooltip $app) -ne [IntPtr]::Zero } 'hovering over the clock to show the tooltip' 10
    Start-Sleep -Milliseconds 300
    $text = Get-TooltipText $app
    $expected += Get-FullDate
    Assert-Check 'the tooltip shows the full date' ($text -cin $expected) "'$text', expected '$($expected[0])'"
    $tooltip = Get-Rect (Get-Tooltip $app); $clock = Get-Rect (Get-Clock $app)
    Assert-Check 'the tooltip is above the clock' ($tooltip.Bottom -le $clock.Top -and $tooltip.Left -lt $clock.Right -and $tooltip.Right -gt $clock.Left) "tooltip $(Format-Rect $tooltip), clock $(Format-Rect $clock)"
    Assert-Check 'the tooltip does not take the focus' ([SettingsUi]::GetForegroundWindow() -ne (Get-Tooltip $app)) (Get-ForegroundName)
    Capture-Desktop 'desktop-tooltip'
    Leave-Clock $app

    Enter-Clock $app
    Wait-Ui { (Get-Tooltip $app) -ne [IntPtr]::Zero } 'the tooltip before a click' 10
    [CalendarApp]::Press()
    Wait-Ui { (Get-Calendar $app) -ne [IntPtr]::Zero } 'a click to open the calendar under the tooltip' 5
    Start-Sleep -Milliseconds 500
    Assert-Check 'a click takes the tooltip away' ((Get-Tooltip $app) -eq [IntPtr]::Zero) 'it is still there'
    Capture-Desktop 'desktop-tooltip-clicked'
    Leave-Clock $app
    Enter-Clock $app
    Test-NoTooltip $app 'no tooltip while the calendar is open'
    Close-ByClock $app 'tooltip'
    Leave-Clock $app

    # A format with seconds changes while the tooltip is open.
    $app = Start-App -More @{ tooltip_format = "%A`n%H:%M:%S" }
    Enter-Clock $app
    Wait-Ui { (Get-Tooltip $app) -ne [IntPtr]::Zero } 'the tooltip with seconds' 10
    $first = Get-TooltipText $app
    Start-Sleep -Milliseconds 1500
    $second = Get-TooltipText $app
    Assert-Check 'an open tooltip stays right' ($first -cmatch '\d\d:\d\d:\d\d$' -and $second -cmatch '\d\d:\d\d:\d\d$' -and $first -cne $second) "'$first', then '$second'"
    Capture-Desktop 'desktop-tooltip-seconds'
    Leave-Clock $app

    $app = Start-App -More @{ tooltip = $false }
    Enter-Clock $app
    Test-NoTooltip $app 'no tooltip when it is turned off'
    $context.results.tooltip = [ordered]@{ fullDate = $text; seconds = "$first, then $second" }
}

# India is 5:30 ahead of UTC all year, so no daylight-saving rule of this test is needed.
# Read more than once: the minute can change between the clock and this script.
function Test-SecondZone {
    $app = Start-App -More @{ format = '%H:%M %{%H:%M%}'; tooltip_format = '%{%H:%M%}'; second_time_zone = 'India Standard Time' }
    $invariant = [Globalization.CultureInfo]::InvariantCulture
    function Get-India { [DateTime]::UtcNow.AddMinutes(330).ToString('HH:mm', $invariant) }
    function Get-ClockText { [Windows.Automation.AutomationElement]::FromHandle((Get-Clock $app)).Current.Name }
    $seen = @{}
    try {
        Wait-Ui {
            $expected = "$((Get-Date).ToString('HH:mm', $invariant)) $(Get-India)"
            $seen.clock = Get-ClockText
            $seen.clock -ceq $expected
        } 'the clock with the time in India' 5
    } catch { }
    Assert-Check 'the clock shows the local time and that of India' ($seen.clock -ceq "$((Get-Date).ToString('HH:mm', $invariant)) $(Get-India)") "'$($seen.clock)', India $(Get-India), UTC $([DateTime]::UtcNow.ToString('HH:mm', $invariant))"
    Capture-Desktop 'desktop-second-zone'
    Click-Other
    $expected = @(Get-India)
    Enter-Clock $app
    Wait-Ui { (Get-Tooltip $app) -ne [IntPtr]::Zero } 'the tooltip with the second time' 10
    Start-Sleep -Milliseconds 300
    $text = Get-TooltipText $app
    $expected += Get-India
    Assert-Check 'the tooltip shows the time in India' ($text -cin $expected) "'$text', expected '$($expected[0])'"
    Leave-Clock $app

    # A zone that this PC does not have shows no time rather than a wrong one, and stays saved.
    $app = Start-App -More @{ format = '%{%H:%M%}'; second_time_zone = 'No Such Standard Time' }
    $unknown = Get-ClockText
    Assert-Check 'an unknown zone shows no time' ($unknown -ceq '--:--') "'$unknown'"
    Stop-App
    $kept = (Get-Content -Raw $preferences | ConvertFrom-Json).second_time_zone
    Assert-Check 'an unknown zone stays saved' ($kept -ceq 'No Such Standard Time') "'$kept'"
    $context.results.secondZone = [ordered]@{ clock = $seen.clock; tooltip = $text; unknown = $unknown }
}

function Wait-Parked($App, [bool]$Hidden, [string]$What, [int]$Seconds) {
    Wait-Ui { ((Get-Clock $App) -eq [IntPtr]::Zero) -eq $Hidden } $What $Seconds
}
function Test-AutoHide {
    $original = [CalendarApp]::TaskbarState()
    $screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    try {
        $app = Start-App
        $x, $y = Find-Clock $app
        [CalendarApp]::TaskbarState($original -bor 1)
        if (([CalendarApp]::TaskbarState() -band 1) -eq 0) { throw 'Auto-hide did not turn on' }
        Write-Host "Taskbar state $original, now $([CalendarApp]::TaskbarState())"
        Start-Sleep -Seconds 3
        function Show-Taskbar {
            [CalendarApp]::Move($x, $screen.Bottom - 1)
            Wait-Parked $app $false 'the pointer at the screen edge to show the taskbar and its clock' 20
            Start-Sleep -Milliseconds 800
        }
        function Hide-Taskbar {
            [CalendarApp]::Move([int]($screen.Width / 2), [int]($screen.Height / 3))
            Wait-Parked $app $true 'the taskbar and its clock to slide away' 20
        }
        Click-Other
        Hide-Taskbar
        Capture-Desktop 'desktop-autohide-parked'
        Show-Taskbar
        $calendar = Open-FromClock $app
        Assert-Placed $calendar (Get-Clock $app) 'auto-hide' $screen
        Assert-Check 'auto-hide: the calendar has the keyboard' ([SettingsUi]::GetForegroundWindow() -eq $calendar) "foreground process: '$(Get-ForegroundName)'"
        Capture-Desktop 'desktop-autohide-open'
        (Capture-Window $calendar 'calendar-autohide').Dispose()

        # The pointer leaves for the calendar: the taskbar slides away and the calendar
        # stays where it is.
        $before = Get-Rect $calendar
        [CalendarApp]::Move([int](($before.Left + $before.Right) / 2), [int](($before.Top + $before.Bottom) / 2))
        Wait-Parked $app $true 'the taskbar to slide away under the open calendar' 20
        Start-Sleep -Seconds 2
        $stays = (Get-Calendar $app) -eq $calendar
        Assert-Check 'auto-hide: the calendar stays when the taskbar slides away' $stays 'it closed'
        if ($stays) { Assert-Check 'auto-hide: it does not move' ((Format-Rect (Get-Rect $calendar)) -eq (Format-Rect $before)) (Format-Rect (Get-Rect $calendar)) }
        Capture-Desktop 'desktop-autohide-slid-away'
        Press 'Escape'
        Wait-Ui { (Get-Calendar $app) -eq [IntPtr]::Zero } 'Escape to close the calendar' 5

        # And a click on the clock closes it again.
        Hide-Taskbar
        Show-Taskbar
        Open-FromClock $app | Out-Null
        Close-ByClock $app 'auto-hide'
        $context.results.autoHide = 'opened from the revealed clock, stayed while the taskbar slid away, closed by Escape and by the clock'
    } catch {
        # Before auto-hide is put back, to show what the taskbar did.
        Capture-Desktop 'autohide-stopped'
        throw
    } finally {
        [CalendarApp]::TaskbarState($original)
        [CalendarApp]::Move([int]($screen.Width / 2), [int]($screen.Height / 3))
        Assert-Check 'the auto-hide setting is restored' (([CalendarApp]::TaskbarState() -band 1) -eq ($original -band 1)) "$([CalendarApp]::TaskbarState())"
    }
}

function Test-PowerNotifications {
    $app = Start-App
    Click-Other
    Open-FromClock $app | Out-Null
    $hostWindow = [SettingsUi]::FindWindowW('ElevenClock-rs.Runtime.Host', [NullString]::Value)
    $owner = [uint32]0
    [void][SettingsUi]::GetWindowThreadProcessId($hostWindow, [ref]$owner)
    if ($owner -ne $app.Id) { throw 'Could not find the clock runtime host for power notifications' }

    # Send the same messages the real window procedure receives. The runner
    # stays awake so this covers the notification path and rediscovery.
    $suspended = [Diagnostics.Stopwatch]::StartNew()
    if (![SettingsUi]::PostMessageW($hostWindow, 0x0218, [IntPtr]0x0004, [IntPtr]::Zero)) {
        throw 'Could not send the suspend notification'
    }
    Wait-Ui { (Get-Calendar $app) -eq [IntPtr]::Zero } 'the suspend notification to close the calendar' 5
    $closedMs = $suspended.ElapsedMilliseconds
    # Also exercise a resume delivered with a stale calendar still open.
    Open-FromClock $app | Out-Null
    if (![SettingsUi]::PostMessageW($hostWindow, 0x0218, [IntPtr]0x0012, [IntPtr]::Zero)) {
        throw 'Could not send the resume notification'
    }
    Wait-Ui { (Get-Calendar $app) -eq [IntPtr]::Zero } 'the resume notification to close a stale calendar' 5
    Wait-Ui { (Get-Clock $app) -ne [IntPtr]::Zero } 'the clock after the resume notification' 20
    $calendar = Open-FromClock $app
    Assert-Placed $calendar (Get-Clock $app) 'after resume notification' ([CalendarApp]::WorkArea())
    Close-ByClock $app 'after resume notification'
    $context.results.powerNotifications = [ordered]@{
        suspendToCloseMs = $closedMs; calendarReopened = $true; simulated = $true
    }
}

# Median, minimum and maximum of one time; -1, not seen, is counted apart.
function Get-Summary($Samples, [string]$Key) {
    $seen = @($Samples | ForEach-Object { $_[$Key] } | Where-Object { $_ -ge 0 } | Sort-Object)
    $text = if ($seen.Count) { '{0:N0} ({1:N0} to {2:N0})' -f $seen[[int][Math]::Floor($seen.Count / 2)], $seen[0], $seen[-1] } else { 'not seen' }
    if ($seen.Count -lt $Samples.Count) { $text += ", not seen $($Samples.Count - $seen.Count) of $($Samples.Count)" }
    $text
}
# The time in which this machine shows the simplest window: one that is ready and only has
# to be filled with a color. What the calendar takes beyond it is the app's.
function Get-PlainWindowTimes {
    foreach ($repeat in 1..6) {
        $form = New-Object Windows.Forms.Form
        $form.FormBorderStyle = 'None'; $form.StartPosition = 'Manual'; $form.TopMost = $true; $form.ShowInTaskbar = $false
        $form.Location = '500,300'; $form.Size = '302,344'; $form.BackColor = [Drawing.Color]::Magenta
        $null = $form.Handle
        $before = [CalendarApp]::Pixel(506, 470)
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $form.Show(); [Windows.Forms.Application]::DoEvents()
        $shown = [CalendarApp]::WaitForChange(506, 470, $before, $watch, 1000)
        if ($shown -lt 0) { Capture-Desktop "plain-window-$repeat" } else { [math]::Round($shown, 1) }
        $form.Dispose()
        Start-Sleep -Milliseconds 400
    }
}
function Test-Timing {
    $plain = @(Get-PlainWindowTimes)
    $context.results.plainWindowMs = $plain
    $samples = @()
    foreach ($start in 1..$Starts) {
        $app = Start-App
        Click-Other
        foreach ($opening in 0..$Repeats) {
            Start-Sleep -Milliseconds 600
            $x, $y = Find-Clock $app
            [CalendarApp]::Move($x, $y)
            Start-Sleep -Milliseconds 200
            $times = [CalendarApp]::TimedClick($app.Id, 40, 5000)
            if ($times[1] -lt 0) { throw "Start $start, opening $opening`: a click did not open the calendar" }
            Start-Sleep -Milliseconds 700
            $sample = [ordered]@{
                start = $start; opening = $opening; createdMs = [math]::Round($times[0], 1); visibleMs = [math]::Round($times[1], 1)
                frontMs = [math]::Round($times[2], 1); drawnMs = [math]::Round($times[3], 1)
                # Whether the pixel that was timed is still there once the calendar settled.
                drawnPixelKept = $times[3] -ge 0 -and [CalendarApp]::Pixel([int]$times[4], [int]$times[5]) -eq [uint32]$times[6]
            }
            $samples += $sample
            Write-Host "start $start opening $opening`: created $($sample.createdMs), visible $($sample.visibleMs), in front $($sample.frontMs), drawn $($sample.drawnMs) ms"
            Close-ByClock $app "timing $start.$opening"
        }
        Stop-App
    }
    $context.results.timing = $samples
    $first = @($samples | Where-Object { $_.opening -eq 0 })
    $again = @($samples | Where-Object { $_.opening -gt 0 })
    $table = @(
        "### Click on the clock to the calendar, release build, $env:RUNNER_ARCH",
        '',
        "Milliseconds from the release of the button, which was down for 40 ms before it: median (minimum to maximum). $Starts starts of the app; the design limit is 50 ms and nothing here fails on it.",
        '',
        "| | first opening, $($first.Count) | later openings, $($again.Count) |",
        '| --- | --- | --- |'
    )
    foreach ($row in @(@('Window created', 'createdMs'), @('Window visible', 'visibleMs'), @('Window in front', 'frontMs'), @('Drawn on the screen', 'drawnMs'))) {
        $table += "| $($row[0]) | $(Get-Summary $first $row[1]) | $(Get-Summary $again $row[1]) |"
    }
    $sorted = @($plain | Sort-Object)
    if ($sorted.Count) { $table += '', "For comparison, a plain window filled with one color is on the screen after $($sorted[[int][Math]::Floor($sorted.Count / 2)]) ms ($($sorted[0]) to $($sorted[-1])) on this machine. Reading the screen can add up to one refresh to both." }
    $table | Set-Content -Encoding utf8 (Join-Path $output 'timing.md')
    if ($env:GITHUB_STEP_SUMMARY) { $table | Add-Content $env:GITHUB_STEP_SUMMARY }
    $table | Write-Host
}

$script:started = $null
$saved = if (Test-Path $preferences) { [IO.File]::ReadAllBytes($preferences) }
$script:other = $null
try {
    Start-Other
    foreach ($name in $Part) {
        Write-Host "== $name"
        try { & "Test-$name" }
        catch {
            Assert-Check "$name ran to its end" $false "$($_.Exception.Message)"
            Write-Host $_.ScriptStackTrace
            try { Capture-Desktop "failed-$name" } catch { Write-Host "No screenshot: $_" }
        } finally { Stop-App; Save-Context }
    }
} finally {
    Stop-App
    if ($script:other -and !$script:other.HasExited) { $script:other.Kill() }
    if ($null -ne $saved) { [IO.File]::WriteAllBytes($preferences, $saved) } else { Remove-Item $preferences -ErrorAction SilentlyContinue }
    Save-Context
}
if ($context.failed.Count) { throw "Calendar checks in the app failed: $($context.failed -join '; ')" }
