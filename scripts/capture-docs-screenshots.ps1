# Development-only: takes the pictures of the documentation and the website from the release
# app on an ephemeral Windows 11 CI desktop. Not installed. It changes the display mode,
# the Windows colors, the wallpaper and the app's settings, hides windows and sends real
# input. The output folder holds the file names of docs/design/images, so that the
# pictures can be copied over it. A privacy screen at desktop startup is handled earlier
# by test-rust-taskbar.ps1 -PrepareHostedDesktop.
param(
    # The release app, as it ships.
    [string]$Executable = 'target/aarch64-pc-windows-msvc/release/elevenclock-rs.exe',
    [string]$OutputDirectory = 'native-evidence/screenshots',
    # Desktop pictures of the pictures that failed.
    [string]$FailureDirectory = 'native-evidence/screenshot-failures'
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This changes display settings and sends real input; it only runs on ephemeral GitHub runners' }
. (Join-Path $PSScriptRoot 'rust-settings-ui.ps1')
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Screenshots {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct DisplayMode {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string Device;
        public ushort Spec, Driver, Size, Extra; public uint Fields;
        public int X, Y; public uint Orientation, FixedOutput;
        public short Color, Duplex, YResolution, TTOption, Collate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string Form;
        public ushort LogPixels; public uint Bits, Width, Height, Flags, Frequency, IcmMethod, IcmIntent, MediaType, DitherType, Reserved1, Reserved2, PanningWidth, PanningHeight;
    }
    delegate bool EnumProc(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr window, int how);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string kind, string title);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] static extern bool SetSysColors(int count, int[] elements, uint[] colors);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SystemParametersInfoW")] static extern bool Wallpaper(uint action, uint size, string value, uint flags);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr wparam, string lparam, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern bool EnumDisplaySettingsW(string device, int mode, ref DisplayMode value);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int ChangeDisplaySettingsExW(string device, ref DisplayMode value, IntPtr window, uint flags, IntPtr parameter);
    [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr window, uint attribute, out Rect value, int size);

    static string Kind(IntPtr window) {
        var name = new StringBuilder(256); GetClassNameW(window, name, name.Capacity); return name.ToString();
    }
    // Hides, without closing, every window that is not the shell's: the runner's console
    // above all. `explorer` keeps its taskbars and desktop; its folder windows go.
    public static void HideOthers(int[] explorer, int[] keep) {
        EnumWindows((window, parameter) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (!IsWindowVisible(window) || Array.IndexOf(keep, (int)owner) >= 0) return true;
            if (Array.IndexOf(explorer, (int)owner) >= 0 && Kind(window) != "CabinetWClass") return true;
            ShowWindow(window, 0);
            return true;
        }, IntPtr.Zero);
    }
    // The icons are a list view inside the shell's view, under Progman or a WorkerW.
    public static void HideDesktopIcons() {
        EnumWindows((window, parameter) => {
            IntPtr view = FindWindowExW(window, IntPtr.Zero, "SHELLDLL_DefView", null);
            if (view != IntPtr.Zero) ShowWindow(FindWindowExW(view, IntPtr.Zero, "SysListView32", null), 0);
            return true;
        }, IntPtr.Zero);
    }
    public static void PlainDesktop(byte red, byte green, byte blue) {
        if (!Wallpaper(20, 0, "", 3)) throw new System.ComponentModel.Win32Exception();
        SetSysColors(1, new [] { 1 }, new [] { (uint)(red | green << 8 | blue << 16) });
    }
    public static bool Hits(int x, int y, IntPtr window) { return WindowFromPoint(new Point { X = x, Y = y }) == window; }

    public static DisplayMode ReadMode(int index) {
        var mode = new DisplayMode { Size = (ushort)Marshal.SizeOf(typeof(DisplayMode)) };
        if (!EnumDisplaySettingsW(null, index, ref mode)) throw new InvalidOperationException("No display mode");
        return mode;
    }
    public static DisplayMode[] Modes() {
        var modes = new System.Collections.Generic.List<DisplayMode>();
        for (int index = 0; ; index++) {
            var mode = new DisplayMode { Size = (ushort)Marshal.SizeOf(typeof(DisplayMode)) };
            if (!EnumDisplaySettingsW(null, index, ref mode)) break;
            modes.Add(mode);
        }
        return modes.ToArray();
    }
    public static void ApplyMode(DisplayMode mode) {
        mode.Fields = 0x00180000;
        if (ChangeDisplaySettingsExW(null, ref mode, IntPtr.Zero, 0, IntPtr.Zero) != 0)
            throw new InvalidOperationException("Display mode change failed");
    }
}
'@

$exe = (Resolve-Path $Executable).Path
foreach ($folder in "$OutputDirectory/settings", "$OutputDirectory/calendar", "$OutputDirectory/taskbar", $FailureDirectory) {
    New-Item -ItemType Directory -Force $folder | Out-Null
}
$output = (Resolve-Path $OutputDirectory).Path
$failures = (Resolve-Path $FailureDirectory).Path
$data = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs'
$preferences = Join-Path $data 'preferences.dat'

# The Settings window's client size at 100%. Every picture of it is 2 wider and 32 taller:
# the frame and the title bar. The website states these sizes.
$clientWidth = 760
$clientHeight = 800

function Get-ForegroundName {
    [uint32]$owner = 0
    [SettingsUi]::GetWindowThreadProcessId([SettingsUi]::GetForegroundWindow(), [ref]$owner) | Out-Null
    "$((Get-Process -Id $owner -ErrorAction SilentlyContinue).ProcessName)"
}
function Clear-Desktop {
    $explorer = @(Get-Process explorer -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
    $keep = @(Get-Process elevenclock-rs -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
    if ($script:other) { $keep += $script:other.Id }
    [Screenshots]::HideOthers([int[]]$explorer, [int[]]$keep)
    [Screenshots]::HideDesktopIcons()
}
# Out of the way of hover effects and of every picture.
function Move-Pointer {
    $screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    [SettingsUi]::SetCursorPos([int]($screen.Width / 8), [int]($screen.Height / 2)) | Out-Null
}
# Apps and taskbar alike.
function Set-Light([bool]$Light) {
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
    foreach ($name in 'AppsUseLightTheme', 'SystemUsesLightTheme') {
        Set-ItemProperty $key -Name $name -Value ([int]$Light) -Type DWord
    }
    $result = [IntPtr]::Zero
    [Screenshots]::SendMessageTimeoutW([IntPtr]0xffff, 0x001A, [IntPtr]::Zero, 'ImmersiveColorSet', 2, 5000, [ref]$result) | Out-Null
    Start-Sleep -Seconds 3
}

function Stop-App {
    Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | ForEach-Object {
        $_.Kill(); $_.WaitForExit(5000) | Out-Null
    }
}
# A fresh start with these settings over the standard ones. Returns once the clock is up:
# with Settings open, or quietly as at sign-in.
function Start-App([hashtable]$Settings = @{}, [switch]$Quiet) {
    Stop-App
    New-Item -ItemType Directory -Force $data | Out-Null
    $document = [ordered]@{
        version = 14; format = "%H:%M`n%g%V.%u"; monitors = 'primary'; font_size_pt = 9; theme = 'system'
        first_run_completed = $true; update_check_enabled = $false; bold = $false; italic = $false
        cover_notifications = $false; cover_windows_clock = $false
        # No banner or notification of an update.
        last_seen_version = '999.0.0'; last_notified_notes_version = '999.0.0'
    }
    foreach ($key in $Settings.Keys) { $document[$key] = $Settings[$key] }
    [IO.File]::WriteAllText($preferences, ($document | ConvertTo-Json -Compress))
    $app = if ($Quiet) { Start-Process $exe -ArgumentList '--startup' -PassThru } else { Start-Process $exe -PassThru }
    $null = $app.Handle
    Wait-Ui { [SettingsUi]::Clock($app.Id) -ne [IntPtr]::Zero } 'the clock' 60
    Start-Sleep -Seconds 3
    Clear-Desktop
    $app
}

function Save-Screen([int]$Left, [int]$Top, [int]$Width, [int]$Height, [string]$Path, [int]$Corner = 0) {
    $bitmap = New-Object Drawing.Bitmap $Width, $Height, ([Drawing.Imaging.PixelFormat]::Format32bppArgb)
    try {
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        try { $graphics.CopyFromScreen($Left, $Top, 0, 0, $bitmap.Size) } finally { $graphics.Dispose() }
        # Transparent outside rounded corners, so that nothing behind the window shows.
        for ($y = 0; $y -lt $Corner; $y++) {
            for ($x = 0; $x -lt $Corner; $x++) {
                $inside = 0
                foreach ($dy in 0.125, 0.375, 0.625, 0.875) {
                    foreach ($dx in 0.125, 0.375, 0.625, 0.875) {
                        if ([Math]::Pow($Corner - $x - $dx, 2) + [Math]::Pow($Corner - $y - $dy, 2) -le $Corner * $Corner) { $inside++ }
                    }
                }
                if ($inside -eq 16) { continue }
                foreach ($px in $x, ($Width - 1 - $x)) {
                    foreach ($py in $y, ($Height - 1 - $y)) {
                        $pixel = $bitmap.GetPixel($px, $py)
                        $bitmap.SetPixel($px, $py, [Drawing.Color]::FromArgb([int](255 * $inside / 16), $pixel))
                    }
                }
            }
        }
        $bitmap.Save($Path, [Drawing.Imaging.ImageFormat]::Png)
    } finally { $bitmap.Dispose() }
}
# The documentation states each picture's size: a different one is saved and reported.
function Assert-Size([int]$Width, [int]$Height, [int]$ExpectedWidth, [int]$ExpectedHeight, [string]$Name) {
    if ($Width -ne $ExpectedWidth -or $Height -ne $ExpectedHeight) {
        throw "$Name is $Width x $Height, not $ExpectedWidth x $ExpectedHeight"
    }
}

# ---- Settings ------------------------------------------------------------------

function Open-SettingsWindow([Diagnostics.Process]$App) {
    $window = Wait-Settings $App
    $outer = Get-Rect $window
    $client = New-Object Screenshots+Rect
    [Screenshots]::GetClientRect($window, [ref]$client) | Out-Null
    $width = $clientWidth + ($outer.Right - $outer.Left) - $client.Right
    $height = $clientHeight + ($outer.Bottom - $outer.Top) - $client.Bottom
    $screen = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    if ($height -gt $screen.Height + 10) { throw "The work area ($($screen.Height)) is too low for a window of $height" }
    $x = [int](($screen.Width - $width) / 2); $y = [Math]::Max(0, [int](($screen.Height - $height) / 2))
    [Screenshots]::SetWindowPos($window, [IntPtr]::Zero, $x, $y, $width, $height, 0x14) | Out-Null
    Start-Sleep -Milliseconds 700
    Show-InFront $window
    $window
}
# The window as it is on the screen, without its shadow.
function Save-Settings([IntPtr]$Window, [string]$Name) {
    Show-InFront $Window
    Move-Pointer
    Start-Sleep -Milliseconds 700
    $frame = New-Object Screenshots+Rect
    if ([Screenshots]::DwmGetWindowAttribute($Window, 9, [ref]$frame, 16) -ne 0) { throw 'No frame bounds' }
    $width = $frame.Right - $frame.Left; $height = $frame.Bottom - $frame.Top
    Save-Screen $frame.Left $frame.Top $width $height (Join-Path $output "$Name.png") 8
    Assert-Size $width $height ($clientWidth + 2) ($clientHeight + 32) $Name
}
function Capture-Page([string]$Name, [string]$Page, [hashtable]$Settings = @{}, [scriptblock]$Prepare = $null) {
    $app = Start-App $Settings
    $window = Open-SettingsWindow $app
    if ($Page -ne 'Clock') { Show-Page $window $Page }
    if ($Prepare) { & $Prepare $window }
    Save-Settings $window $Name
}

# Turns a switch of the General page on or off; it acts at once.
function Set-Switch([IntPtr]$Window, [string]$Name, [bool]$On) {
    if ((Test-On $Window $Name) -ne $On) {
        Click-Element $Window $Name
        Wait-Ui { (Test-On $Window $Name) -eq $On } "'$Name' to be $On"
    }
}
function Set-Registrations([bool]$On) {
    $app = Start-App
    $window = Open-SettingsWindow $app
    Show-Page $window 'General'
    Set-Switch $window 'Start with Windows' $On
    Set-Switch $window 'Open template links' $On
}

# The report starts with the build's commit and the processor. Show what a user reads
# it for instead: whether the clock is showing, and the taskbars.
function Show-ReportStatus([IntPtr]$Window) {
    $edit = Get-Edit $Window 'Report text'
    $text = Get-EditText $edit
    $at = $text.IndexOf('Clock replacement:')
    if ($at -lt 0) { throw "The report has no clock status: $text" }
    # The control counts a line break as two characters.
    $at += @($text.Substring(0, $at).ToCharArray() | Where-Object { $_ -eq "`n" }).Count
    $line = [SettingsUi]::SendMessageW($edit, 0x00C9, [IntPtr]$at, [IntPtr]::Zero).ToInt32() # EM_LINEFROMCHAR
    $first = [SettingsUi]::SendMessageW($edit, 0x00CE, [IntPtr]::Zero, [IntPtr]::Zero).ToInt32() # EM_GETFIRSTVISIBLELINE
    [SettingsUi]::SendMessageW($edit, 0x00B6, [IntPtr]::Zero, [IntPtr]($line - $first)) | Out-Null # EM_LINESCROLL
    Start-Sleep -Milliseconds 300
}

# ---- taskbar and calendar ------------------------------------------------------

# A plain, shaded window over the desktop, down to the taskbar. It hides what Windows
# writes on the desktop of such a machine. A click on it stands for normal use: a closed
# shell panel can otherwise keep the foreground, and Windows then refuses the calendar it.
$otherTitle = 'Screenshots: another program'
function Start-Other {
    $code = "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.Text = '$otherTitle'; `$f.ShowInTaskbar = `$false; `$f.StartPosition = 'Manual'; `$f.FormBorderStyle = 'None'; `$f.Bounds = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea; `$f.add_Paint({ param(`$s, `$e) `$b = New-Object Drawing.Drawing2D.LinearGradientBrush(`$s.ClientRectangle, [Drawing.Color]::FromArgb(59, 110, 168), [Drawing.Color]::FromArgb(122, 166, 201), 0.0); `$e.Graphics.FillRectangle(`$b, `$s.ClientRectangle) }); [Windows.Forms.Application]::Run(`$f)"
    $script:other = Start-Process pwsh -NoNewWindow -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -PassThru
    Wait-Ui { [SettingsUi]::FindWindowW([NullString]::Value, $otherTitle) -ne [IntPtr]::Zero } 'the other program' 30
    Start-Sleep -Milliseconds 500
}
function Click-Other {
    $window = [SettingsUi]::FindWindowW([NullString]::Value, $otherTitle)
    foreach ($attempt in 1..10) {
        $r = Get-Rect $window
        [SettingsUi]::SetCursorPos([int](($r.Left + $r.Right) / 2), [int](($r.Top + $r.Bottom) / 2)) | Out-Null
        [SettingsUi]::Click()
        Start-Sleep -Milliseconds 500
        if ([SettingsUi]::GetForegroundWindow() -eq $window) { return }
    }
    throw "A click on the other program did not activate it; foreground process: '$(Get-ForegroundName)'"
}
# The middle of the visible clock, once nothing covers it.
function Find-Clock([Diagnostics.Process]$App) {
    $clock = [SettingsUi]::Clock($App.Id)
    $rect = Get-Rect $clock
    $x = [int](($rect.Left + $rect.Right) / 2); $y = [int](($rect.Top + $rect.Bottom) / 2)
    foreach ($attempt in 1..10) {
        if ([Screenshots]::Hits($x, $y, $clock)) { return $x, $y }
        if ((Get-ForegroundName) -in 'StartMenuExperienceHost', 'SearchHost', 'ShellExperienceHost') { Press 'Escape' }
        Start-Sleep -Seconds 1
    }
    throw "Another window covers the clock at $x,$y; foreground process: '$(Get-ForegroundName)'"
}
function Open-Calendar([Diagnostics.Process]$App) {
    Click-Other
    $x, $y = Find-Clock $App
    [SettingsUi]::SetCursorPos($x, $y) | Out-Null
    [SettingsUi]::Click()
    Wait-Ui { [SettingsUi]::WindowOfClass($App.Id, 'ElevenClock-rs.CalendarPopup') -ne [IntPtr]::Zero } 'a click on the clock to open the calendar' 5
    Move-Pointer
    Start-Sleep -Seconds 1
    [SettingsUi]::WindowOfClass($App.Id, 'ElevenClock-rs.CalendarPopup')
}
function Capture-Calendar([string]$Name, [int]$Width, [int]$Height, [hashtable]$Settings = @{}) {
    $app = Start-App ($Settings + @{ app_calendar = $true }) -Quiet
    $rect = Get-Rect (Open-Calendar $app)
    Save-Screen $rect.Left $rect.Top ($rect.Right - $rect.Left) ($rect.Bottom - $rect.Top) (Join-Path $output "calendar/$Name.png")
    Assert-Size ($rect.Right - $rect.Left) ($rect.Bottom - $rect.Top) $Width $Height "calendar/$Name"
}

function Get-Taskbar {
    $taskbar = [SettingsUi]::FindWindowW('Shell_TrayWnd', [NullString]::Value)
    if ($taskbar -eq [IntPtr]::Zero) { throw 'No taskbar' }
    Get-Rect $taskbar
}
# The right end of the taskbar, with the clock.
function Capture-Taskbar {
    $app = Start-App -Quiet
    Find-Clock $app | Out-Null
    Move-Pointer
    Start-Sleep -Seconds 1
    $bar = Get-Taskbar
    $clock = Get-Rect ([SettingsUi]::Clock($app.Id))
    if ($clock.Left -lt $bar.Right - 320) { throw "The clock at $($clock.Left) is not within 320 pixels of the right end" }
    Save-Screen ($bar.Right - 320) $bar.Top 320 ($bar.Bottom - $bar.Top) (Join-Path $output 'taskbar/taskbar.png')
    Assert-Size 320 ($bar.Bottom - $bar.Top) 320 48 'taskbar/taskbar'
}
# The tooltip above the clock, with the pointer on it, which a picture leaves out.
function Capture-Tooltip {
    $width = 320; $height = 104
    $app = Start-App -Quiet
    Click-Other
    $x, $y = Find-Clock $app
    [SettingsUi]::SetCursorPos($x - 2, $y) | Out-Null
    Start-Sleep -Milliseconds 100
    [SettingsUi]::SetCursorPos($x, $y) | Out-Null
    Wait-Ui { [SettingsUi]::WindowOfClass($app.Id, 'tooltips_class32') -ne [IntPtr]::Zero } 'the tooltip' 10
    Start-Sleep -Milliseconds 700
    $bar = Get-Taskbar
    $left = $bar.Right - $width; $top = $bar.Bottom - $height
    $tooltip = Get-Rect ([SettingsUi]::WindowOfClass($app.Id, 'tooltips_class32'))
    if ($tooltip.Left -lt $left -or $tooltip.Top -lt $top) { throw "The tooltip at $($tooltip.Left),$($tooltip.Top) does not fit the picture" }
    Save-Screen $left $top $width $height (Join-Path $output 'taskbar/tooltip.png')
}
# The calendar open above the clock on a bare desktop.
function Capture-DesktopCorner {
    $width = 480; $height = 416
    $app = Start-App @{ app_calendar = $true } -Quiet
    $calendar = Get-Rect (Open-Calendar $app)
    $bar = Get-Taskbar
    $left = $bar.Right - $width; $top = $bar.Bottom - $height
    if ($calendar.Left -lt $left -or $calendar.Top -lt $top) { throw "The calendar at $($calendar.Left),$($calendar.Top) does not fit the picture" }
    Save-Screen $left $top $width $height (Join-Path $output 'taskbar/calendar.png')
}

# ---- the set -------------------------------------------------------------------

$failed = @()
# One picture that fails does not lose the others.
function Take([string]$Name, [scriptblock]$Capture) {
    Write-Host "== $Name"
    try { & $Capture }
    catch {
        $script:failed += "$Name ($($_.Exception.Message))"
        Write-Host "::error::Screenshot $Name failed: $($_.Exception.Message)`n$($_.ScriptStackTrace)"
        try {
            $screen = [Windows.Forms.SystemInformation]::VirtualScreen
            Save-Screen $screen.Left $screen.Top $screen.Width $screen.Height (Join-Path $failures "$($Name -replace '/', '-').png")
        } catch { Write-Host "No desktop picture: $_" }
    } finally { Stop-App }
}

$original = [Screenshots]::ReadMode(-1)
$saved = if (Test-Path $preferences) { [IO.File]::ReadAllBytes($preferences) }
$script:other = $null
try {
    # A screen with room for the Settings window and three months side by side.
    $mode = [Screenshots]::Modes() | Where-Object { $_.Width -ge 1600 -and $_.Height -ge 1000 -and $_.Bits -eq $original.Bits } |
        Sort-Object { [long]$_.Width * $_.Height } | Select-Object -First 1
    if (!$mode) { throw 'No display mode of at least 1600 by 1000' }
    [Screenshots]::ApplyMode($mode)
    Start-Sleep -Seconds 3
    # No notification over a picture.
    $notifications = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\PushNotifications'
    if (!(Test-Path $notifications)) { New-Item $notifications -Force | Out-Null }
    Set-ItemProperty $notifications -Name ToastEnabled -Value 0 -Type DWord
    [Screenshots]::PlainDesktop(58, 90, 120)
    Start-Other

    Set-Light $true
    Take 'settings/clock' { Capture-Page 'settings/clock' 'Clock' }
    Take 'settings/position' { Capture-Page 'settings/position' 'Position' @{ second_clock = $true } }
    Take 'settings/calendar' { Capture-Page 'settings/calendar' 'Calendar' @{ app_calendar = $true } }
    Take 'settings/general' {
        try {
            Set-Registrations $true
            Capture-Page 'settings/general' 'General'
        } finally { Set-Registrations $false }
    }
    Take 'settings/support' { Capture-Page 'settings/support' 'Support' @{} { param($window) Show-ReportStatus $window } }
    Take 'taskbar/taskbar' { Capture-Taskbar }
    Take 'taskbar/tooltip' { Capture-Tooltip }
    Take 'taskbar/calendar' { Capture-DesktopCorner }
    Take 'calendar/paper' { Capture-Calendar 'paper' 302 344 @{ calendar_theme = 'paper' } }
    Take 'calendar/harbor' { Capture-Calendar 'harbor' 302 344 @{ calendar_theme = 'harbor' } }

    Set-Light $false
    Take 'settings/clock-dark' { Capture-Page 'settings/clock-dark' 'Clock' }
    Take 'calendar/dark' { Capture-Calendar 'dark' 302 344 }
    Take 'calendar/continuous' { Capture-Calendar 'continuous' 326 464 @{ calendar_view = 'continuous' } }
    Take 'calendar/stacked' { Capture-Calendar 'stacked' 302 542 @{ calendar_view = 'stacked' } }
    Take 'calendar/side-by-side' { Capture-Calendar 'side-by-side' 906 344 @{ calendar_view = 'side_by_side' } }
} finally {
    Stop-App
    if ($script:other -and !$script:other.HasExited) { $script:other.Kill() }
    if ($null -ne $saved) { [IO.File]::WriteAllBytes($preferences, $saved) } else { Remove-Item $preferences -ErrorAction SilentlyContinue }
    [Screenshots]::ApplyMode($original)
}
if ($failed.Count) { throw "Screenshots failed: $($failed -join '; ')" }
