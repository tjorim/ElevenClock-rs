# Desktop test of the new Settings window on an ephemeral Windows CI desktop. Not installed.
# Drives the settings_window example with real keys and clicks, reads it through UI
# Automation from outside, saves screenshots of every look, and measures it against
# the window the app has today. A privacy screen at desktop startup is handled earlier
# by test-rust-taskbar.ps1 -PrepareHostedDesktop.
param(
    [Parameter(Mandatory)][string]$Executable,
    # Release builds, for the measurement.
    [Parameter(Mandatory)][string]$MeasuredExecutable,
    [Parameter(Mandatory)][string]$AppExecutable,
    [string]$OutputDirectory = 'native-evidence/settings-window',
    [int]$Runs = 5
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This changes display settings and sends real input; it only runs on ephemeral GitHub runners' }
Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class SettingsEvidence {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Mouse { public int X, Y; public uint Data, Flags, Time; public IntPtr Extra; }
    [StructLayout(LayoutKind.Sequential)] public struct Keyboard { public ushort Key, Scan; public uint Flags, Time; public IntPtr Extra; }
    [StructLayout(LayoutKind.Explicit)] public struct Union { [FieldOffset(0)] public Mouse Mouse; [FieldOffset(0)] public Keyboard Keyboard; }
    [StructLayout(LayoutKind.Sequential)] public struct Input { public uint Type; public Union Value; }
    delegate bool EnumProc(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr parameter);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string kind, string title);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string kind, string title);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr wparam, string lparam, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SendMessageW")] static extern IntPtr GetTextMessage(IntPtr window, uint message, IntPtr count, StringBuilder text);
    public static string ControlText(IntPtr control) { // WM_GETTEXT
        var text = new StringBuilder(8192); GetTextMessage(control, 0x000D, (IntPtr)text.Capacity, text); return text.ToString();
    }
    [DllImport("user32.dll", SetLastError=true)] static extern uint SendInput(uint count, Input[] inputs, int size);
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
    // A visible dialog box of the process: the color dialog or a message box.
    public static IntPtr Dialog(int process) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, parameter) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != (uint)process || !IsWindowVisible(window)) return true;
            var kind = new StringBuilder(64); GetClassNameW(window, kind, kind.Capacity);
            if (kind.ToString() == "#32770") { found = window; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    static void Send(Input input) {
        if (SendInput(1, new [] { input }, Marshal.SizeOf(typeof(Input))) != 1)
            throw new InvalidOperationException("Input injection failed: " + Marshal.GetLastWin32Error());
    }
    public static void Key(ushort key, bool down) {
        // Arrows, Home, End and the page keys are extended keys.
        uint flags = (key >= 0x21 && key <= 0x28) ? 1u : 0u;
        if (!down) flags |= 2;
        Send(new Input { Type = 1, Value = new Union { Keyboard = new Keyboard { Key = key, Flags = flags } } });
    }
    public static void Character(char value) {
        foreach (uint flags in new uint[] { 4, 6 })
            Send(new Input { Type = 1, Value = new Union { Keyboard = new Keyboard { Scan = value, Flags = flags } } });
    }
    public static void Click() {
        Send(new Input { Value = new Union { Mouse = new Mouse { Flags = 2 } } });
        System.Threading.Thread.Sleep(40);
        Send(new Input { Value = new Union { Mouse = new Mouse { Flags = 4 } } });
    }
    [StructLayout(LayoutKind.Sequential)] public struct HighContrast { public uint Size, Flags; public IntPtr Scheme; }
    [DllImport("user32.dll", EntryPoint="SystemParametersInfoW", SetLastError=true)]
    static extern bool Parameters(uint action, uint size, ref HighContrast value, uint flags);
    public static HighContrast ReadContrast() {
        var value = new HighContrast { Size = (uint)Marshal.SizeOf(typeof(HighContrast)) };
        if (!Parameters(0x42, value.Size, ref value, 0)) throw new System.ComponentModel.Win32Exception();
        return value;
    }
    public static void Contrast(uint flags, string scheme) {
        var value = new HighContrast { Size = (uint)Marshal.SizeOf(typeof(HighContrast)), Flags = flags,
            Scheme = Marshal.StringToHGlobalUni(scheme) };
        try { if (!Parameters(0x43, value.Size, ref value, 2)) throw new System.ComponentModel.Win32Exception(); }
        finally { Marshal.FreeHGlobal(value.Scheme); }
    }
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct DisplayMode {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string Device;
        public ushort Spec, Driver, Size, Extra; public uint Fields;
        public int X, Y; public uint Orientation, FixedOutput;
        public short Color, Duplex, YResolution, TTOption, Collate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string Form;
        public ushort LogPixels; public uint Bits, Width, Height, Flags, Frequency, IcmMethod, IcmIntent, MediaType, DitherType, Reserved1, Reserved2, PanningWidth, PanningHeight;
    }
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern bool EnumDisplaySettingsW(string device, int mode, ref DisplayMode value);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int ChangeDisplaySettingsExW(string device, ref DisplayMode value, IntPtr window, uint flags, IntPtr parameter);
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
    // The name a screen reader takes for a standard control. Through IDispatch, so
    // that no assembly has to be named.
    [DllImport("oleacc.dll")] static extern int AccessibleObjectFromWindow(IntPtr window, uint id, ref Guid iid, [MarshalAs(UnmanagedType.IDispatch)] out object accessible);
    public static string Name(IntPtr window) {
        var iid = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71");
        object accessible;
        Marshal.ThrowExceptionForHR(AccessibleObjectFromWindow(window, 0xfffffffc, ref iid, out accessible));
        return (string)accessible.GetType().InvokeMember("accName", System.Reflection.BindingFlags.GetProperty, null, accessible, new object[] { 0 });
    }
}
'@
[SettingsEvidence]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
$exe = (Resolve-Path $Executable).Path
$measured = (Resolve-Path $MeasuredExecutable).Path
$app = (Resolve-Path $AppExecutable).Path
New-Item -ItemType Directory -Force $OutputDirectory | Out-Null
$output = (Resolve-Path $OutputDirectory).Path
$title = 'ElevenClock-rs Settings'
$sizeField = 'Maximum font size in points'
$context = [ordered]@{ source = (& git rev-parse HEAD).Trim(); failed = @(); observed = [ordered]@{} }
function Save-Context { $context | ConvertTo-Json -Depth 8 | Set-Content -Encoding utf8 (Join-Path $output 'context.json') }
function Assert-Check([string]$Name, [bool]$Passed, [string]$Observed = '') {
    if ($Passed) { Write-Host "passed: $Name"; return }
    $script:context.failed += "$Name ($Observed)"
    Write-Host "::error::Settings window check failed: $Name ($Observed)"
}
function Wait-Until([scriptblock]$Condition, [string]$What, [int]$Seconds = 10) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while (!(& $Condition)) {
        if ([DateTime]::UtcNow -ge $deadline) { throw "Timed out waiting for $What" }
        Start-Sleep -Milliseconds 50
    }
}

$virtualKeys = @{ Tab = 0x09; Enter = 0x0D; Shift = 0x10; Ctrl = 0x11; Alt = 0x12; Escape = 0x1B; Space = 0x20; Up = 0x26; Down = 0x28; Left = 0x25; Right = 0x27; A = 0x41; B = 0x42; N = 0x4E; R = 0x52; X = 0x58; Y = 0x59 }
# 'Alt+A', 'Ctrl+Tab', 'Shift+Tab' or one key.
function Press([string]$Chord) {
    $keys = @($Chord -split '\+' | ForEach-Object { [uint16]$virtualKeys[$_] })
    foreach ($key in $keys) { [SettingsEvidence]::Key($key, $true) }
    [array]::Reverse($keys)
    foreach ($key in $keys) { [SettingsEvidence]::Key($key, $false) }
    Start-Sleep -Milliseconds 150
}
function Type-Text([string]$Text) {
    foreach ($character in $Text.ToCharArray()) { [SettingsEvidence]::Character($character) }
    Start-Sleep -Milliseconds 300
}

# Windows may keep the Start menu or another app in front of a window that opens;
# a click on the title bar then brings it there, as a user would.
function Show-InFront([IntPtr]$Handle) {
    foreach ($attempt in 1..5) {
        if ([SettingsEvidence]::GetForegroundWindow() -eq $Handle) { return }
        [SettingsEvidence]::SetForegroundWindow($Handle) | Out-Null
        Start-Sleep -Milliseconds 300
        if ([SettingsEvidence]::GetForegroundWindow() -eq $Handle) { return }
        $r = Get-Rect $Handle
        [SettingsEvidence]::SetCursorPos([int]($r.Left + ($r.Right - $r.Left) * 0.6), $r.Top + 16) | Out-Null
        [SettingsEvidence]::Click()
        Start-Sleep -Milliseconds 500
    }
    if ([SettingsEvidence]::GetForegroundWindow() -ne $Handle) { throw 'The Settings window does not come to the front' }
}

function Start-Settings([string[]]$Arguments = @()) {
    $report = Join-Path $output 'report.txt'
    Remove-Item $report -ErrorAction SilentlyContinue
    $quoted = @($Arguments + @('--result-file', $report) | ForEach-Object { '"' + $_ + '"' })
    $process = Start-Process $exe -ArgumentList $quoted -PassThru
    $null = $process.Handle
    Wait-Until { [SettingsEvidence]::Find($process.Id, $title) -ne [IntPtr]::Zero } 'the Settings window' 30
    $handle = [SettingsEvidence]::Find($process.Id, $title)
    Start-Sleep -Milliseconds 700
    Show-InFront $handle
    [pscustomobject]@{ Process = $process; Handle = $handle; Report = $report }
}
function Stop-Settings($Window) {
    if ($Window -and !$Window.Process.HasExited) {
        $Window.Process.Kill()
        $Window.Process.WaitForExit(3000) | Out-Null
    }
}
function Read-Report($Window) { @(Get-Content $Window.Report -ErrorAction SilentlyContinue) }
function Assert-Closed($Window, [string]$How) {
    $exited = $Window.Process.WaitForExit(5000)
    Assert-Check "$How ends the window cleanly" ($exited -and $Window.Process.ExitCode -eq 0 -and (Read-Report $Window) -contains 'closed') `
        "exited=$exited report=$((Read-Report $Window) -join '; ')"
}
# -match on a single line gives true or false, not the line: keep it a list.
function Get-Applied($Window) { @(Read-Report $Window) -match '^applied ' }

function Get-Elements($Window) {
    $root = [Windows.Automation.AutomationElement]::FromHandle($Window.Handle)
    @($root.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition))
}
function Find-Element($Window, [string]$Name) {
    # A control rather than the label that shares its name.
    Get-Elements $Window | Where-Object { $_.Current.Name -eq $Name } |
        Sort-Object { -not $_.Current.IsKeyboardFocusable }, { $_.Current.ControlType -eq [Windows.Automation.ControlType]::Text } -Stable |
        Select-Object -First 1
}
function Get-Element($Window, [string]$Name) {
    $found = Find-Element $Window $Name
    if (!$found) { throw "No element named '$Name'" }
    $found
}
# The name of the first color swatch, which also says the color.
function Get-SwatchName($Window) {
    Get-Elements $Window | ForEach-Object { $_.Current.Name } | Where-Object { $_ -like 'Choose the * color*' } | Select-Object -First 1
}
function Click-Element($Window, [string]$Name) {
    $element = Get-Element $Window $Name
    if ($element.Current.IsKeyboardFocusable -and !$element.Current.HasKeyboardFocus) {
        # Also scrolls it into view.
        $element.SetFocus()
        Start-Sleep -Milliseconds 200
        $element = Get-Element $Window $Name
    }
    $bounds = $element.Current.BoundingRectangle
    [SettingsEvidence]::SetCursorPos([int]($bounds.Left + $bounds.Width / 2), [int]($bounds.Top + $bounds.Height / 2)) | Out-Null
    [SettingsEvidence]::Click()
    Start-Sleep -Milliseconds 400
}
# UI Automation in PowerShell gives a standard text field its text for a name; the
# name that screen readers use comes from its label.
function Get-Focused {
    $focused = [Windows.Automation.AutomationElement]::FocusedElement.Current
    if ($focused.ClassName -eq 'Edit') { return [SettingsEvidence]::Name([IntPtr]$focused.NativeWindowHandle) }
    $focused.Name
}
function Get-Edit($Window, [string]$Name) {
    $edit = [IntPtr]::Zero
    while ($true) {
        $edit = [SettingsEvidence]::FindWindowExW($Window.Handle, $edit, 'Edit', [NullString]::Value)
        if ($edit -eq [IntPtr]::Zero) { throw "No text field named '$Name'" }
        if ([SettingsEvidence]::Name($edit) -eq $Name) { return $edit }
    }
}
function Get-EditText([IntPtr]$Edit) { [SettingsEvidence]::ControlText($Edit) }
# The window of an open drop-down list, and which window has the keyboard.
function Get-ListState($Window) {
    $list = [SettingsEvidence]::FindWindowW('ElevenClock-rs.SettingsList', [NullString]::Value)
    $front = [SettingsEvidence]::GetForegroundWindow()
    $where = if ($list -eq [IntPtr]::Zero) { 'closed' } else { $r = Get-Rect $list; "open at $($r.Left),$($r.Top),$($r.Right),$($r.Bottom)" }
    "$where front=$(if ($front -eq $Window.Handle) { 'Settings' } else { [SettingsEvidence]::ControlText($front) })"
}
function Copy-Screen($Area) {
    $bitmap = New-Object Drawing.Bitmap ($Area.Right - $Area.Left), ($Area.Bottom - $Area.Top)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try { $graphics.CopyFromScreen($Area.Left, $Area.Top, 0, 0, $bitmap.Size) } finally { $graphics.Dispose() }
    $bitmap
}
# Open and close the list of the drop-down with the keyboard on it. Returns how much
# of its place on the screen looked different while it was open, in percent.
function Measure-ShownList($Window) {
    Press 'Enter'
    Start-Sleep -Milliseconds 300
    $list = [SettingsEvidence]::FindWindowW('ElevenClock-rs.SettingsList', [NullString]::Value)
    if ($list -eq [IntPtr]::Zero) { throw 'Enter opened no list' }
    $area = Get-Rect $list
    $with = Copy-Screen $area
    Press 'Escape'
    Start-Sleep -Milliseconds 300
    $without = Copy-Screen $area
    try {
        $changed = 0; $total = 0
        for ($y = 0; $y -lt $with.Height; $y += 4) {
            for ($x = 0; $x -lt $with.Width; $x += 4) {
                $total++
                if ($with.GetPixel($x, $y) -ne $without.GetPixel($x, $y)) { $changed++ }
            }
        }
        [Math]::Round(100 * $changed / $total, 1)
    } finally { $with.Dispose(); $without.Dispose() }
}
function Click-Edit($Window, [string]$Name) {
    $edit = Get-Edit $Window $Name
    # UI Automation in PowerShell cannot focus a standard text field, so walk to it
    # with Tab, which also scrolls it into view.
    foreach ($step in 0..40) {
        $focused = [Windows.Automation.AutomationElement]::FocusedElement.Current.NativeWindowHandle
        if ([IntPtr]$focused -eq $edit) { break }
        if ($step -eq 40) { throw "Tab does not reach the field '$Name'" }
        Press 'Tab'
    }
    $rect = New-Object SettingsEvidence+Rect
    [SettingsEvidence]::GetWindowRect($edit, [ref]$rect) | Out-Null
    [SettingsEvidence]::SetCursorPos([int](($rect.Left + $rect.Right) / 2), [int](($rect.Top + $rect.Bottom) / 2)) | Out-Null
    [SettingsEvidence]::Click()
    Start-Sleep -Milliseconds 300
}
function Set-EditText($Window, [string]$Name, [string]$Text) {
    Click-Edit $Window $Name
    Press 'Ctrl+A'
    Type-Text $Text
}

function Get-Rect([IntPtr]$Handle) {
    $rect = New-Object SettingsEvidence+Rect
    if (![SettingsEvidence]::GetWindowRect($Handle, [ref]$rect)) { throw 'The window has no rectangle' }
    $rect
}
# The window and what may reach past it, such as an open list. Returns the mean
# brightness of a strip of its background, from 0 to 255.
function Capture($Window, [string]$Name) {
    Start-Sleep -Milliseconds 500
    $r = Get-Rect $Window.Handle
    $screen = [Windows.Forms.SystemInformation]::VirtualScreen
    $left = [Math]::Max($screen.Left, $r.Left); $top = [Math]::Max($screen.Top, $r.Top)
    $width = [Math]::Min($screen.Right, $r.Right) - $left
    $height = [Math]::Min($screen.Bottom, $r.Bottom) - $top
    $bitmap = New-Object Drawing.Bitmap $width, $height
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($left, $top, 0, 0, $bitmap.Size)
        $bitmap.Save((Join-Path $output "$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
        # The footer between Reset and OK.
        $pixel = $bitmap.GetPixel([int]($width * 0.4), $height - 14)
        [int](($pixel.R + $pixel.G + $pixel.B) / 3)
    } finally { $graphics.Dispose(); $bitmap.Dispose() }
}

function Test-Keyboard {
    $window = Start-Settings @('--format', '%H:%M\n%g%V.%u', '--saved', 'Work=%A %d')
    try {
        $context.observed.dpi = [SettingsEvidence]::GetDpiForWindow($window.Handle)
        $work = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
        $r = Get-Rect $window.Handle
        # The frame's invisible resize border may reach a few pixels past the work area.
        Assert-Check 'the window fits the work area' ($r.Top -ge $work.Top -and $r.Bottom -le $work.Bottom + 10 -and $r.Right - $r.Left -le $work.Width + 20) "$($r.Left),$($r.Top),$($r.Right),$($r.Bottom)"

        $unnamed = @(Get-Elements $window | Where-Object { $_.Current.IsKeyboardFocusable -and !$_.Current.Name } |
            ForEach-Object { "$($_.Current.ControlType.ProgrammaticName) $($_.Current.ClassName)" })
        Assert-Check 'every focusable control has a name' ($unnamed.Count -eq 0) ($unnamed -join ', ')
        $edits = @{ Format = Get-Edit $window 'Format'; Size = Get-Edit $window $sizeField }
        $context.observed.editFields = @($edits.Format, $edits.Size | ForEach-Object {
                $element = [Windows.Automation.AutomationElement]::FromHandle($_)
                "$($element.Current.ControlType.ProgrammaticName): $($element.Current.Name)"
            })

        $before = @((Get-EditText $edits.Format), (Get-EditText $edits.Size))
        $order = @(Get-TabOrder)
        $context.observed.tabOrder = $order
        foreach ($expected in 'Format', 'Start from a preset', 'Insert hour', 'Font family', 'Maximum font size in points', 'Bold', 'Italic', 'Center', 'Custom text color', 'Custom background', 'Name to save this clock under', 'Save', 'Saved clocks', 'Delete', 'Copy share link', 'Website editor', 'Template link', 'Review template', 'Reset to defaults', 'OK', 'Cancel', 'Clock', 'Exit ElevenClock-rs') {
            Assert-Check "Tab reaches $expected" ($order -contains $expected) ($order -join ' > ')
        }
        Assert-ExitLast $window $order 'Clock'
        Assert-Check 'a color that is off has no swatch' (!(Get-SwatchName $window))
        $at = [array]::IndexOf($order, 'Format')
        Assert-Check 'Tab leaves the format editor' ($at -ge 0 -and $order[($at + 1) % $order.Count] -eq 'Start from a preset') ($order -join ' > ')
        $after = @((Get-EditText $edits.Format), (Get-EditText $edits.Size))
        Assert-Check 'Tab changes no field' (($before -join '|') -eq ($after -join '|') -and !(Get-Element $window 'Apply').Current.IsEnabled) ($after -join '|')
        Press 'Shift+Tab'
        Capture $window 'light-keyboard-focus' | Out-Null

        # Editing, the access keys and Apply.
        Set-EditText $window 'Format' '%H:%M'
        Press 'Enter'
        Type-Text '%d'
        Press 'Alt+B'
        Press 'Alt+A'
        Wait-Until { @(Get-Applied $window).Count -gt 0 } 'Apply'
        $applied = @(Get-Applied $window)[-1]
        Assert-Check 'typed text, Enter as a new line, Alt+B and Alt+A are applied' ($applied -like 'applied format=%H:%M\n%d size=*bold=true*') $applied

        Click-Edit $window $sizeField
        $size = [int](Get-EditText $edits.Size)
        Press 'Up'
        Assert-Check 'Up steps the font size' ([int](Get-EditText $edits.Size) -eq $size + 1) (Get-EditText $edits.Size)
        Click-Element $window 'Decrease the font size'
        Assert-Check 'the step button steps the font size' ([int](Get-EditText $edits.Size) -eq $size) (Get-EditText $edits.Size)

        Set-EditText $window 'Format' 'x'
        Click-Element $window 'Insert hour'
        Assert-Check 'a part button inserts its part at the caret' ((Get-EditText $edits.Format) -eq 'x%H') (Get-EditText $edits.Format)

        Click-Element $window 'Center'
        Press 'Right'
        $right = (Get-Element $window 'Right').GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern)
        Assert-Check 'arrows move the alignment' $right.Current.IsSelected

        Click-Element $window 'Font family'
        $state = @(Get-ListState $window)
        Capture $window 'light-open-list' | Out-Null
        $state += Get-ListState $window
        $items = @(Get-Elements $window | Where-Object { $_.Current.ControlType -eq [Windows.Automation.ControlType]::ListItem })
        $state += Get-ListState $window
        Capture $window 'light-open-list-after-reading' | Out-Null
        $state += Get-ListState $window
        $context.observed.openList = $state
        Assert-Check 'a drop-down opens a list' ($state[0] -like 'open*' -and $items.Count -gt 3) "$($items.Count) entries, $($state[0])"
        Assert-Check 'the list stays open while a screen reader reads the window' ($state[3] -like 'open*') ($state -join ' | ')
        Press 'Down'
        Press 'Enter'
        $font = (Get-Element $window 'Font family').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
        Assert-Check 'the list chooses with the arrows and Enter' ($font -ne 'System font') $font
        Click-Element $window 'Font family'
        Press 'Escape'
        Assert-Check 'Escape closes the list, not the window' (!$window.Process.HasExited -and !(Find-Element $window 'Choices'))
        # Windows can lose the first frame of a window, which then stays invisible.
        $shown = @(foreach ($time in 1..5) { Measure-ShownList $window })
        $context.observed.listPixels = $shown
        Assert-Check 'an open list is visible every time' (@($shown | Where-Object { $_ -lt 2 }).Count -eq 0) "changed pixels in percent: $($shown -join ', ')"

        Set-EditText $window 'Format' '%H %Q'
        $message = @(Get-Elements $window | Where-Object { $_.Current.Name -like '*not a supported token*' })
        Assert-Check 'a format error reaches a screen reader' ($message.Count -ge 1)
        Capture $window 'light-invalid-format' | Out-Null
        $count = @(Get-Applied $window).Count
        Press 'Tab'
        Press 'Alt+A'
        Assert-Check 'an invalid draft is not applied and the keyboard goes to it' (@(Get-Applied $window).Count -eq $count -and (Get-Focused) -eq 'Format') (Get-Focused)

        Press 'Ctrl+Tab'
        Assert-Check 'Ctrl+Tab turns the page' ((Get-Focused) -eq 'Position') (Get-Focused)
        Capture $window 'light-other-page' | Out-Null
        Press 'Up'
        Assert-Check 'arrows walk the page list' ((Get-Focused) -eq 'Clock') (Get-Focused)
        Press 'Escape'
        Assert-Closed $window 'Escape'
    } finally { Stop-Settings $window }

    $window = Start-Settings
    try {
        Click-Element $window 'Start from a preset'
        Press 'Escape'
        Press 'Enter'
        Assert-Check 'Enter on a drop-down opens its list' ([bool](Find-Element $window 'Choices'))
        Press 'Escape'
        Press 'Alt+B'
        Click-Element $window 'OK'
        Assert-Closed $window 'OK'
        Assert-Check 'OK applies' (@(Get-Applied $window).Count -eq 1) ((Read-Report $window) -join '; ')
    } finally { Stop-Settings $window }
}

function Test-Dialogs {
    $window = Start-Settings
    try {
        Click-Element $window 'Custom text color'
        Wait-Until { [SettingsEvidence]::Dialog($window.Process.Id) -ne [IntPtr]::Zero } 'the color dialog'
        Press 'Enter'
        Wait-Until { [SettingsEvidence]::Dialog($window.Process.Id) -eq [IntPtr]::Zero } 'the color dialog to close'
        Start-Sleep -Milliseconds 300
        $swatch = Get-SwatchName $window
        Assert-Check 'a chosen color brings its swatch' ($swatch -like 'Choose the text color, now #*') $swatch
        Press 'Alt+A'
        Wait-Until { @(Get-Applied $window).Count -gt 0 } 'Apply'
        Assert-Check 'the chosen color is applied' (@(Get-Applied $window)[-1] -match ' text=#[0-9a-f]{6} ') (@(Get-Applied $window)[-1])
        Click-Element $window $swatch
        Wait-Until { [SettingsEvidence]::Dialog($window.Process.Id) -ne [IntPtr]::Zero } 'the color dialog'
        $dialog = [SettingsEvidence]::Dialog($window.Process.Id)
        # Close while the dialog is open: the request waits for it.
        [SettingsEvidence]::PostMessageW($window.Handle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        Start-Sleep -Milliseconds 500
        if ([SettingsEvidence]::Dialog($window.Process.Id) -ne [IntPtr]::Zero) {
            [SettingsEvidence]::PostMessageW($dialog, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        }
        Assert-Closed $window 'closing with the color dialog open'
    } finally { Stop-Settings $window }

    $window = Start-Settings @('--damaged')
    try {
        Press 'Alt+B'
        Press 'Alt+A'
        Wait-Until { [SettingsEvidence]::Dialog($window.Process.Id) -ne [IntPtr]::Zero } 'the recovery question'
        [SettingsEvidence]::PostMessageW($window.Handle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        Start-Sleep -Milliseconds 500
        Press 'Alt+N'
        Assert-Closed $window 'closing with the recovery question open'
        Assert-Check 'damaged data is not replaced without consent' (!(@(Get-Applied $window).Count -gt 0))
    } finally { Stop-Settings $window }
}

function Set-AppsLight([int]$Value) {
    Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' -Name AppsUseLightTheme -Value $Value -Type DWord
    $result = [IntPtr]::Zero
    [SettingsEvidence]::SendMessageTimeoutW([IntPtr]0xffff, 0x001A, [IntPtr]::Zero, 'ImmersiveColorSet', 2, 2000, [ref]$result) | Out-Null
    Start-Sleep -Milliseconds 800
}

# Light, dark and high contrast, changed while the window is open.
function Test-Looks {
    $personalize = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
    $original = if ($null -eq $personalize.AppsUseLightTheme) { 1 } else { $personalize.AppsUseLightTheme }
    $contrast = [SettingsEvidence]::ReadContrast()
    $scheme = [Runtime.InteropServices.Marshal]::PtrToStringUni($contrast.Scheme)
    Set-AppsLight 1
    $window = Start-Settings @('--format', '%H:%M\n%g%V.%u')
    try {
        $light = Capture $window 'light'
        Set-AppsLight 0
        $dark = Capture $window 'dark'
        Assert-Check 'the Windows mode for apps applies while open' ($light -gt 200 -and $dark -lt 80) "light=$light dark=$dark"
        Press 'Tab'
        Press 'Tab'
        Capture $window 'dark-keyboard-focus' | Out-Null
        Click-Element $window 'Font family'
        Capture $window 'dark-open-list' | Out-Null
        Press 'Escape'
        Set-EditText $window 'Format' '%H %Q'
        Capture $window 'dark-invalid-format' | Out-Null
        [SettingsEvidence]::Contrast(($contrast.Flags -bor 1), 'High Contrast Black')
        Start-Sleep -Seconds 2
        $high = Capture $window 'high-contrast'
        $system = [Drawing.SystemColors]::Window
        $expected = [int](($system.R + $system.G + $system.B) / 3)
        Assert-Check 'high contrast applies while open' ([Math]::Abs($high - $expected) -le 2) "brightness=$high window color=$expected"
        Press 'Tab'
        Capture $window 'high-contrast-keyboard-focus' | Out-Null
        $unnamed = @(Get-Elements $window | Where-Object { $_.Current.IsKeyboardFocusable -and !$_.Current.Name })
        Assert-Check 'high contrast keeps every name' ($unnamed.Count -eq 0) $unnamed.Count
    } finally {
        Stop-Settings $window
        [SettingsEvidence]::Contrast($contrast.Flags, $scheme)
        Set-AppsLight $original
    }
}

# Tab round the page once: the name of every stop.
function Get-TabOrder {
    $order = @()
    foreach ($step in 1..45) {
        Press 'Tab'
        $focused = Get-Focused
        if ($order -contains $focused) { break }
        $order += $focused
    }
    $order
}
# Exit comes after everything else, for Tab and for UI Automation. Windows places
# the standard text fields in that tree itself, so only our own elements count.
function Assert-ExitLast($Window, $Order, [string]$Page) {
    $at = [array]::IndexOf($Order, 'Exit ElevenClock-rs')
    $next = if ($at -ge 0) { $Order[($at + 1) % $Order.Count] }
    Assert-Check "Exit is last in the Tab order of $Page" ($next -eq $Page) ($Order -join ' > ')
    $own = @(Get-Elements $Window | Where-Object { $_.Current.IsKeyboardFocusable -and $_.Current.NativeWindowHandle -eq 0 } |
        ForEach-Object { $_.Current.Name })
    Assert-Check "Exit is last for UI Automation on $Page" ($own.Count -and $own[-1] -eq 'Exit ElevenClock-rs') ($own -join ' > ')
}
function Assert-Page($Window, [string]$Page, [string[]]$Stops) {
    $unnamed = @(Get-Elements $Window | Where-Object { $_.Current.IsKeyboardFocusable -and !$_.Current.Name } |
        ForEach-Object { "$($_.Current.ControlType.ProgrammaticName) $($_.Current.ClassName)" })
    Assert-Check "every focusable control of $Page has a name" ($unnamed.Count -eq 0) ($unnamed -join ', ')
    $order = @(Get-TabOrder)
    $context.observed["tabOrder$Page"] = $order
    $missing = @($Stops | Where-Object { $order -notcontains $_ })
    Assert-Check "Tab reaches the controls of $Page" ($missing.Count -eq 0) "missing $($missing -join ', ') in $($order -join ' > ')"
    Assert-ExitLast $Window $order $Page
}
function Capture-Looks($Window, [string]$Name) {
    $personalize = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
    $original = if ($null -eq $personalize.AppsUseLightTheme) { 1 } else { $personalize.AppsUseLightTheme }
    try {
        Set-AppsLight 1
        Capture $Window "$Name-light" | Out-Null
        Set-AppsLight 0
        Capture $Window "$Name-dark" | Out-Null
    } finally { Set-AppsLight $original }
}
function Assert-Reported($Window, [string]$Pattern, [string]$What) {
    $lines = @(Read-Report $Window)
    Assert-Check $What (@($lines -like $Pattern).Count -gt 0) ($lines -join '; ')
}
# Open a drop-down and take the entry that many places below the chosen one.
function Select-Entry($Window, [string]$Name, [int]$Down) {
    Click-Element $Window $Name
    foreach ($step in 1..$Down) { Press 'Down' }
    Press 'Enter'
}
function Test-Enabled($Window, [string]$Name) { (Get-Element $Window $Name).Current.IsEnabled }
function Invoke-Apply($Window) {
    $count = @(Get-Applied $Window).Count
    Press 'Alt+A'
    Wait-Until { @(Get-Applied $Window).Count -gt $count } 'Apply'
    @(Get-Applied $Window)[-1]
}

# A clock that is too wide is left out of the preview, and nothing keeps drawing.
function Test-TooWide {
    $window = Start-Settings @('--format', ('%A %d %B %Y ' * 6).Trim())
    try {
        Start-Sleep -Seconds 1
        $message = @(Get-Elements $window | Where-Object { $_.Current.Name -like '*not fit*' })
        Assert-Check 'a clock that does not fit is reported' ($message.Count -ge 1)
        Start-Sleep -Seconds 1
        $window.Process.Refresh()
        $before = $window.Process.TotalProcessorTime
        Start-Sleep -Seconds 3
        $window.Process.Refresh()
        $spent = [int]($window.Process.TotalProcessorTime - $before).TotalMilliseconds
        Capture $window 'too-wide' | Out-Null
        Assert-Check 'a clock that does not fit costs nothing while nothing changes' ($spent -le 100) "$spent ms in 3 s"
        Press 'Escape'
        Assert-Closed $window 'Escape with a clock that does not fit'
    } finally { Stop-Settings $window }
}

function Test-Saving {
    $window = Start-Settings @('--format', '%H:%M')
    try {
        Set-EditText $window 'Name to save this clock under' 'Home'
        Click-Element $window 'Save'
        Assert-Reported $window 'saved Home' 'Save keeps the clock under its name'
        Click-Element $window 'Copy share link'
        Assert-Reported $window 'copy *' 'Copy share link copies'
        $link = Get-EditText (Get-Edit $window 'Template link')
        Assert-Check 'the shared link is shown' ($link.Length -gt 10) $link
        Set-EditText $window 'Format' '%d'
        Click-Element $window 'Review template'
        $format = Get-EditText (Get-Edit $window 'Format')
        Assert-Check 'Review template stages the link' ($format -eq '%H:%M') $format
        Click-Element $window 'Website editor'
        Wait-Until { [SettingsEvidence]::Dialog($window.Process.Id) -ne [IntPtr]::Zero } 'the template link question'
        Press 'Alt+N'
        Wait-Until { [SettingsEvidence]::Dialog($window.Process.Id) -eq [IntPtr]::Zero } 'the question to close'
        Start-Sleep -Milliseconds 300
        Assert-Reported $window 'open Website*' 'Website editor opens the website'
        Capture $window 'saving' | Out-Null
        Click-Element $window 'Delete'
        Wait-Until { [SettingsEvidence]::Dialog($window.Process.Id) -ne [IntPtr]::Zero } 'the delete question'
        Press 'Alt+Y'
        Wait-Until { @(@(Read-Report $window) -like 'deleted *').Count -gt 0 } 'the deletion'
        Assert-Reported $window 'deleted Home' 'Delete removes the chosen clock'
        Press 'Escape'
        Assert-Closed $window 'Escape after saving'
    } finally { Stop-Settings $window }
}

function Test-Position {
    $window = Start-Settings @('--page', 'position')
    try {
        Capture-Looks $window 'position'
        Assert-Page $window 'Position' @('Displays', 'Clock on the left', 'Second clock', 'Cover the notification area', 'Clock location', 'Pin to desktop', 'Extra width in pixels', 'Offset in pixels', 'Vertical offset in pixels', 'Reset to defaults', 'OK', 'Cancel')
        Assert-Check 'covering the Windows clock waits for its place to be free' (!(Test-Enabled $window 'Cover the Windows clock'))
        Click-Element $window 'Second clock'
        Assert-Check 'a second clock takes both ends' (!(Test-Enabled $window 'Clock on the left'))
        Click-Element $window 'Second clock'
        Click-Element $window 'Clock on the left'
        Assert-Check 'a free place can be covered' (Test-Enabled $window 'Cover the Windows clock')
        Click-Element $window 'Cover the Windows clock'
        Select-Entry $window 'Displays' 1
        Set-EditText $window 'Offset in pixels' '-12'
        $applied = Invoke-Apply $window
        Assert-Check 'the position is applied' ($applied -like '*monitors=All left=true second=false cover=true *offset=-12 *') $applied
        Press 'Escape'
        Assert-Closed $window 'Escape on Position'
    } finally { Stop-Settings $window }
}

function Test-Calendar {
    $window = Start-Settings @('--page', 'calendar')
    try {
        Assert-Page $window 'Calendar' @('When you click the clock', 'Open themes folder', 'Reset to defaults', 'OK', 'Cancel')
        Assert-Check 'the calendar settings wait for the ElevenClock calendar' (!(Test-Enabled $window 'View'))
        Select-Entry $window 'When you click the clock' 1
        Select-Entry $window 'View' 1
        Click-Element $window 'Show week numbers'
        $pictures = @(Get-Elements $window | Where-Object { $_.Current.Name -like 'Preview of the ElevenClock calendar:*' })
        Assert-Check 'the calendar picture is one named element' ($pictures.Count -eq 1) $pictures.Count
        Capture-Looks $window 'calendar'
        Click-Element $window 'Open themes folder'
        Assert-Reported $window 'open ThemesFolder' 'the themes folder opens'
        $applied = Invoke-Apply $window
        Assert-Check 'the calendar is applied' ($applied -like '*click=AppCalendar view=Continuous *') $applied
        Select-Entry $window 'When you click the clock' 1
        Set-EditText $window 'Program or document path' "$env:WINDIR\notepad.exe"
        Click-Element $window "Browse$([char]0x2026)"
        Wait-Until { [SettingsEvidence]::Dialog($window.Process.Id) -ne [IntPtr]::Zero } 'the file dialog'
        Press 'Escape'
        Wait-Until { [SettingsEvidence]::Dialog($window.Process.Id) -eq [IntPtr]::Zero } 'the file dialog to close'
        Start-Sleep -Milliseconds 300
        Capture $window 'calendar-program' | Out-Null
        $applied = Invoke-Apply $window
        Assert-Check 'a program for clicks is applied' ($applied -like '*click=Launch(*notepad.exe*') $applied
        Press 'Escape'
        Assert-Closed $window 'Escape on Calendar'
    } finally { Stop-Settings $window }
}

function Test-General {
    $whatsNew = "What$([char]0x2019)s new"
    $window = Start-Settings @('--page', 'general', '--startup', 'stale', '--first-run')
    try {
        $welcome = @(Get-Elements $window | Where-Object { $_.Current.Name -like 'Welcome to ElevenClock-rs.*' })
        Assert-Check 'the first start is welcomed' ($welcome.Count -ge 1)
        Capture-Looks $window 'general'
        Assert-Page $window 'General' @('Start with Windows', 'Startup status', 'Repair', 'Open template links', $whatsNew, 'Check for updates automatically')
        Click-Element $window 'Repair'
        Assert-Reported $window 'startup Repair' 'Repair acts at once'
        Click-Element $window 'Start with Windows'
        Assert-Reported $window 'startup Disable' 'the startup switch acts at once'
        Click-Element $window 'Open template links'
        Assert-Reported $window 'links true' 'template links are turned on'
        Click-Element $window $whatsNew
        Assert-Reported $window 'open ReleaseNotes' "What's new opens the notes"
        Click-Element $window 'Check for updates automatically'
        $applied = Invoke-Apply $window
        Assert-Check 'the update choice is applied' ($applied -like '*updates=true') $applied
        Press 'Escape'
        Assert-Closed $window 'Escape on General'
    } finally { Stop-Settings $window }
}

function Test-Support {
    $window = Start-Settings @('--page', 'support', '--status-problem')
    try {
        Capture-Looks $window 'support'
        Assert-Page $window 'Support' @('Status', 'Refresh status', 'Restart ElevenClock-rs', 'Open log folder', 'Report text', 'Copy diagnostics', 'Report a problem', 'Check now', 'GitHub Releases')
        $report = Get-EditText (Get-Edit $window 'Report text')
        Assert-Check 'the report can be read' ($report.Length -gt 100) $report.Length
        foreach ($action in @(
                @('Refresh status', 'refresh'), @('Open log folder', 'open LogFolder'), @('Copy diagnostics', 'copy *'),
                @('Report a problem', 'open ProblemForm'), @('Check now', 'check'), @('GitHub Releases', 'open Releases'),
                @('Restart ElevenClock-rs', 'restart'))) {
            Click-Element $window $action[0]
            Assert-Reported $window $action[1] "$($action[0]) asks the app"
        }
        Assert-Closed $window 'Restart'
    } finally { Stop-Settings $window }

    $window = Start-Settings @('--page', 'support', '--managed', '--updates-off')
    try {
        Capture $window 'support-managed' | Out-Null
        Assert-Check 'a managed copy without updates offers neither reporting nor checking' `
            (!(Find-Element $window 'Report a problem') -and !(Find-Element $window 'Check now'))
        Press 'Escape'
        Assert-Closed $window 'Escape on Support'
    } finally { Stop-Settings $window }
}

function Get-PrivateWorkingSet([int]$ProcessId) {
    [long](Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess = $ProcessId").WorkingSetPrivate
}
function Sample([Diagnostics.Process]$Process) {
    $Process.Refresh()
    [ordered]@{ workingSet = Get-PrivateWorkingSet $Process.Id; commit = $Process.PrivateMemorySize64; gdi = $Process.HandleCount }
}
function Median($Values) {
    $sorted = @($Values | Sort-Object)
    $sorted[[int][Math]::Floor($sorted.Count / 2)]
}
# Open, look and close once, from the same idle process state for both windows:
# $Ask asks an idle process to show Settings.
function Measure-Window([Diagnostics.Process]$Process, [scriptblock]$Ask) {
    Start-Sleep -Seconds 3
    $idle = Sample $Process
    $watch = [Diagnostics.Stopwatch]::StartNew()
    & $Ask
    while ([SettingsEvidence]::Find($Process.Id, $title) -eq [IntPtr]::Zero) {
        if ($watch.Elapsed.TotalSeconds -gt 30) { throw 'Settings did not open' }
        Start-Sleep -Milliseconds 2
    }
    $milliseconds = $watch.Elapsed.TotalMilliseconds
    Start-Sleep -Seconds 3
    $open = Sample $Process
    $Process.Refresh()
    $cpu = $Process.TotalProcessorTime
    Start-Sleep -Seconds 5
    $Process.Refresh()
    $spent = ($Process.TotalProcessorTime - $cpu).TotalMilliseconds
    [SettingsEvidence]::PostMessageW([SettingsEvidence]::Find($Process.Id, $title), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    Wait-Until { [SettingsEvidence]::Find($Process.Id, $title) -eq [IntPtr]::Zero } 'Settings to close'
    Start-Sleep -Seconds 3
    $closed = Sample $Process
    [ordered]@{
        openMs = $milliseconds
        openWorkingSet = $open.workingSet - $idle.workingSet
        openCommit = $open.commit - $idle.commit
        closedWorkingSet = $closed.workingSet - $idle.workingSet
        closedCommit = $closed.commit - $idle.commit
        idleCpuMs = $spent
    }
}
function Test-Measurement {
    $current = @(); $new = @()
    foreach ($run in 1..$Runs) {
        $process = Start-Process $app -ArgumentList '--startup' -PassThru
        try {
            Wait-Until { [SettingsEvidence]::FindWindowW('ElevenClock-rs.Runtime.Host', [NullString]::Value) -ne [IntPtr]::Zero } 'the app' 30
            Start-Sleep -Seconds 5
            # A first start may show Settings by itself.
            $shown = [SettingsEvidence]::Find($process.Id, $title)
            if ($shown -ne [IntPtr]::Zero) {
                [SettingsEvidence]::PostMessageW($shown, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
                Wait-Until { [SettingsEvidence]::Find($process.Id, $title) -eq [IntPtr]::Zero } 'the first Settings window to close'
            }
            $hostWindow = [SettingsEvidence]::FindWindowW('ElevenClock-rs.Runtime.Host', [NullString]::Value)
            $current += Measure-Window $process { [SettingsEvidence]::PostMessageW($hostWindow, 0x8002, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }
        } finally {
            $process.Kill(); $process.WaitForExit(5000) | Out-Null
            Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | Stop-Process -Force
        }
        $start = New-Object Diagnostics.ProcessStartInfo $measured
        $start.ArgumentList.Add('--wait')
        $start.ArgumentList.Add('--result-file')
        $report = Join-Path $output 'measured.txt'
        Remove-Item $report -ErrorAction SilentlyContinue
        $start.ArgumentList.Add($report)
        $start.UseShellExecute = $false
        $start.RedirectStandardInput = $true
        $process = [Diagnostics.Process]::Start($start)
        try {
            Wait-Until { (Get-Content $report -ErrorAction SilentlyContinue) -contains 'ready' } 'the example' 30
            $new += Measure-Window $process { $process.StandardInput.WriteLine(); $process.StandardInput.Flush() }
        } finally { $process.Kill(); $process.WaitForExit(5000) | Out-Null }
    }
    $context.observed.measurement = [ordered]@{ current = $current; new = $new }
    $mib = { param($bytes) '{0:N1}' -f ($bytes / 1MB) }
    $table = @(
        "### Settings window, $env:RUNNER_ARCH, median of $Runs (change from the idle process)",
        '',
        '| | Visible | Private working set, open | Private commit, open | Working set after closing | Commit after closing | CPU in 5 s open |',
        '| --- | --- | --- | --- | --- | --- | --- |'
    )
    foreach ($row in @(@('Current window', $current), @('New window', $new))) {
        $values = $row[1]
        $median = { param($key) Median ($values | ForEach-Object { $_[$key] }) }
        $table += '| {0} | {1:N0} ms | {2} MiB | {3} MiB | {4} MiB | {5} MiB | {6:N0} ms |' -f $row[0], (& $median 'openMs'),
        (& $mib (& $median 'openWorkingSet')), (& $mib (& $median 'openCommit')),
        (& $mib (& $median 'closedWorkingSet')), (& $mib (& $median 'closedCommit')), (& $median 'idleCpuMs')
    }
    $table | Set-Content -Encoding utf8 (Join-Path $output 'measurement.md')
    $table | Add-Content $env:GITHUB_STEP_SUMMARY
    $table | Write-Host
}

# The display's scale, chosen in the real Windows Settings.
$root = [Windows.Automation.AutomationElement]::RootElement
function Property([Windows.Automation.AutomationProperty]$Property, $Value) { [Windows.Automation.PropertyCondition]::new($Property, $Value) }
function Get-DisplaySettings {
    $root.FindFirst([Windows.Automation.TreeScope]::Children, (Property ([Windows.Automation.AutomationElement]::NameProperty) 'Settings'))
}
function Get-ScaleBox {
    $settings = Get-DisplaySettings
    if (!$settings) { return }
    $settings.FindAll([Windows.Automation.TreeScope]::Descendants, (Property ([Windows.Automation.AutomationElement]::ControlTypeProperty) ([Windows.Automation.ControlType]::ComboBox))) |
        Where-Object { $_.Current.Name -match 'Scale|size of text' -or $_.Current.AutomationId -match 'Scale|Dpi' } | Select-Object -First 1
}
function Set-Scale([string]$Label) {
    $settings = Get-DisplaySettings
    [SettingsEvidence]::SetForegroundWindow([IntPtr]$settings.Current.NativeWindowHandle) | Out-Null
    $scale = Get-ScaleBox
    $scale.SetFocus()
    $scale.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    Start-Sleep -Milliseconds 300
    $item = $root.FindAll([Windows.Automation.TreeScope]::Descendants, (Property ([Windows.Automation.AutomationElement]::ControlTypeProperty) ([Windows.Automation.ControlType]::ListItem))) |
        Where-Object { $_.Current.Name -eq $Label -or $_.Current.Name -like "$Label *" } | Select-Object -First 1
    if (!$item) { throw "Display scale $Label is not offered" }
    $item.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select()
    Start-Sleep -Seconds 2
}
function Test-Scaling {
    $mode = [SettingsEvidence]::ReadMode(-1)
    $large = [SettingsEvidence]::Modes() | Where-Object { $_.Width -ge 1600 -and $_.Height -ge 1200 -and $_.Bits -eq $mode.Bits } |
        Sort-Object { [long]$_.Width * $_.Height } | Select-Object -First 1
    if (!$large) { throw 'No display mode large enough for 200% scaling' }
    $originalScale = $null
    try {
        [SettingsEvidence]::ApplyMode($large)
        Start-Sleep -Seconds 2
        Start-Process 'ms-settings:display'
        Wait-Until { [bool](Get-ScaleBox) } 'the display scale selector' 30
        $originalScale = (Get-ScaleBox).GetCurrentPattern([Windows.Automation.SelectionPattern]::Pattern).Current.GetSelection()[0].Current.Name
        foreach ($percent in 100, 150, 200) {
            Set-Scale "$percent%"
            $window = Start-Settings @('--format', '%H:%M\n%g%V.%u')
            try {
                $dpi = [SettingsEvidence]::GetDpiForWindow($window.Handle)
                Assert-Check "the window has the DPI of $percent%" ($dpi -eq $percent * 96 / 100) $dpi
                Capture $window "scale-$percent" | Out-Null
                Press 'Tab'
                foreach ($step in 1..14) { Press 'Tab' }
                Capture $window "scale-$percent-scrolled" | Out-Null
            } finally { Stop-Settings $window }
        }
        # A change of scale while the window is open.
        Set-Scale '100%'
        $window = Start-Settings
        try {
            $width = (Get-Rect $window.Handle).Right - (Get-Rect $window.Handle).Left
            Set-Scale '150%'
            $dpi = [SettingsEvidence]::GetDpiForWindow($window.Handle)
            $wider = (Get-Rect $window.Handle).Right - (Get-Rect $window.Handle).Left
            Assert-Check 'an open window follows a change of scale' ($dpi -eq 144 -and $wider -gt $width) "dpi=$dpi width=$width then $wider"
            [SettingsEvidence]::SetForegroundWindow($window.Handle) | Out-Null
            Capture $window 'scale-changed-while-open' | Out-Null
        } finally { Stop-Settings $window }
    } finally {
        try { if ($originalScale) { Set-Scale $originalScale } }
        finally {
            [SettingsEvidence]::ApplyMode($mode)
            Get-Process SystemSettings -ErrorAction SilentlyContinue | Stop-Process -Force
        }
    }
}

# Measured first, on the desktop as it was found. Each part runs even if one
# before it failed.
foreach ($part in 'Test-Measurement', 'Test-Keyboard', 'Test-Dialogs', 'Test-TooWide', 'Test-Saving', 'Test-Position', 'Test-Calendar', 'Test-General', 'Test-Support', 'Test-Looks', 'Test-Scaling') {
    try { & $part } catch {
        $context.failed += "$part stopped: $_"
        Write-Host "::error::$part stopped: $_`n$($_.ScriptStackTrace)"
    }
    Save-Context
}
if ($context.failed.Count) { throw "Settings window checks failed: $($context.failed -join '; ')" }
