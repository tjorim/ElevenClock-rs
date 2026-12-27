# Automated checks of the Settings experiment on a disposable GitHub desktop (issue #249).
# Starts each candidate and records: does it start, screenshots per theme, control names,
# Tab order, typing, and closing with and without a dialog open.
#
# A candidate that fails a check is a result, so it is recorded and does not stop the run.
# The script itself fails only when the harness cannot work (the Win32 baseline must start).
param(
    [string[]]$Only = @('settings-win32', 'settings-winui', 'settings-gpui'),
    [int]$CloseRuns = 5,
    [string]$OutputDirectory = ''
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This changes display and contrast settings; it only runs on GitHub runners' }
$root = Split-Path -Parent $PSScriptRoot
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $root 'results' }
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Desk {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct DisplayMode {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Device;
        public ushort SpecVersion, DriverVersion, Size, Extra;
        public uint Fields;
        public int X, Y;
        public uint Orientation, FixedOutput;
        public short Color, Duplex, YResolution, TTOption, Collate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Form;
        public ushort LogPixels;
        public uint Bits, Width, Height, Flags, Frequency, IcmMethod, IcmIntent,
            Media, Dither, Reserved1, Reserved2, PanningWidth, PanningHeight;
    }
    [StructLayout(LayoutKind.Sequential)] public struct HighContrast { public uint Size, Flags; public IntPtr Scheme; }
    delegate bool EnumProc(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int w, int h, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettingsW(string device, int index, ref DisplayMode mode);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettingsExW(string device, ref DisplayMode mode, IntPtr window, uint flags, IntPtr parameter);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool SystemParametersInfoW(uint action, uint param, ref HighContrast value, uint flags);
    // The first visible window of a process with this text in its title.
    public static IntPtr Find(int process, string title) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, parameter) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != (uint)process || !IsWindowVisible(window)) return true;
            var text = new StringBuilder(256); GetWindowTextW(window, text, text.Capacity);
            if (text.ToString().Contains(title)) { found = window; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static bool Activate(IntPtr window) {
        // A key press lets this process hand over the foreground.
        keybd_event(0x87, 0, 0, IntPtr.Zero); keybd_event(0x87, 0, 2, IntPtr.Zero); // F24
        SetForegroundWindow(window);
        System.Threading.Thread.Sleep(300);
        return GetForegroundWindow() == window;
    }
    public static string Enlarge() {
        var best = new DisplayMode();
        for (int i = 0; ; i++) {
            var mode = new DisplayMode { Size = (ushort)Marshal.SizeOf(typeof(DisplayMode)) };
            if (!EnumDisplaySettingsW(null, i, ref mode)) break;
            if (mode.Width < 1280 || mode.Height < 1000) continue;
            if (best.Width == 0 || (long)mode.Width * mode.Height < (long)best.Width * best.Height) best = mode;
        }
        if (best.Width == 0) return "unchanged: no larger mode";
        best.Fields = 0x00180000; // DM_PELSWIDTH | DM_PELSHEIGHT
        int result = ChangeDisplaySettingsExW(null, ref best, IntPtr.Zero, 0, IntPtr.Zero);
        return result == 0 ? best.Width + "x" + best.Height : "unchanged: error " + result;
    }
    public static uint ContrastFlags() {
        var value = new HighContrast { Size = (uint)Marshal.SizeOf(typeof(HighContrast)) };
        SystemParametersInfoW(0x42, value.Size, ref value, 0);
        return value.Flags;
    }
    public static bool Contrast(bool on) {
        uint flags = on ? ContrastFlags() | 1u : ContrastFlags() & ~1u;
        var value = new HighContrast { Size = (uint)Marshal.SizeOf(typeof(HighContrast)), Flags = flags,
            Scheme = Marshal.StringToHGlobalUni("High Contrast Black") };
        try { SystemParametersInfoW(0x43, value.Size, ref value, 2); } finally { Marshal.FreeHGlobal(value.Scheme); }
        return (ContrastFlags() & 1) == 1;
    }
}
'@
[Desk]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
$uia = [Windows.Automation.AutomationElement]
$titlePart = 'Settings experiment'

function Save-Screen([string]$Name, [IntPtr]$Window) {
    $rect = New-Object Desk+Rect
    $bounds = [Windows.Forms.SystemInformation]::VirtualScreen
    if ($Window -ne [IntPtr]::Zero -and [Desk]::GetWindowRect($Window, [ref]$rect)) {
        $bounds = [Drawing.Rectangle]::Intersect($bounds, [Drawing.Rectangle]::FromLTRB($rect.Left, $rect.Top, $rect.Right, $rect.Bottom))
    }
    if ($bounds.Width -lt 1 -or $bounds.Height -lt 1) { return }
    $bitmap = New-Object Drawing.Bitmap $bounds.Width, $bounds.Height
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($bounds.Location, [Drawing.Point]::Empty, $bounds.Size)
        $bitmap.Save((Join-Path $OutputDirectory "$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
    } finally { $graphics.Dispose(); $bitmap.Dispose() }
}

function Start-Candidate([string]$Name, [string[]]$Arguments) {
    $exe = Join-Path $root "target\release\$Name.exe"
    $start = @{ FilePath = $exe; PassThru = $true }
    if ($Arguments) { $start.ArgumentList = $Arguments }
    $process = Start-Process @start
    $null = $process.Handle # keep the handle, so the exit code stays readable
    $window = [IntPtr]::Zero
    $deadline = [datetime]::UtcNow.AddSeconds(20)
    while ($window -eq [IntPtr]::Zero -and -not $process.HasExited -and [datetime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 50
        $window = [Desk]::Find($process.Id, $titlePart)
    }
    if ($window -ne [IntPtr]::Zero) {
        Start-Sleep -Milliseconds 1200 # let the page load and paint
        [Desk]::SetWindowPos($window, [IntPtr]::Zero, 20, 20, 0, 0, 0x5) | Out-Null # keep size and order
        [Desk]::Activate($window) | Out-Null
    }
    [pscustomobject]@{ Process = $process; Window = $window }
}

function Format-Exit($Process) {
    if ($Process.HasExited) { '0x{0:X8}' -f $Process.ExitCode } else { 'still running' }
}

# Asks the window to close, as its close button does, and returns how the process ended.
function Close-Candidate($Run) {
    if (-not $Run.Process.HasExited -and $Run.Window -ne [IntPtr]::Zero) {
        [Desk]::PostMessageW($Run.Window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        $null = $Run.Process.WaitForExit(6000)
    }
    $ended = Format-Exit $Run.Process
    if (-not $Run.Process.HasExited) { $Run.Process.Kill(); $null = $Run.Process.WaitForExit(3000) }
    $ended
}

function Get-Text($Element) {
    $pattern = $null
    if ($Element.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) { return $pattern.Current.Value }
    if ($Element.TryGetCurrentPattern([Windows.Automation.TextPattern]::Pattern, [ref]$pattern)) { return $pattern.DocumentRange.GetText(4000) }
    return $null
}

function Get-Controls([IntPtr]$Window) {
    $page = $uia::FromHandle($Window)
    foreach ($element in $page.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition)) {
        try {
            [pscustomobject]@{
                Element = $element
                Type = $element.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''
                Name = $element.Current.Name
                Focusable = $element.Current.IsKeyboardFocusable
            }
        } catch [Windows.Automation.ElementNotAvailableException] { }
    }
}

function Test-Keyboard($Run) {
    $result = [ordered]@{ foreground = [Desk]::Activate($Run.Window) }
    $getFont = { ($uia::FromHandle($Run.Window).FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.Name -like 'Font family*' -and $_.Current.ControlType -eq [Windows.Automation.ControlType]::Edit } | ForEach-Object { Get-Text $_ }) -join ' | ' }
    # GPUI builds its accessibility tree only after the first request, so ask until it is there.
    foreach ($i in 1..10) {
        $controls = @(Get-Controls $Run.Window)
        if (@($controls | Where-Object Name).Count -gt 3) { break }
        Start-Sleep -Milliseconds 300
    }
    $result.controls = @($controls | ForEach-Object { "$($_.Type): $($_.Name)" })
    $result.unnamed = @($controls | Where-Object { $_.Focusable -and -not $_.Name } | ForEach-Object { $_.Type })

    $editor = $controls | Where-Object { $_.Type -in 'Edit', 'Document' -and $_.Name -like 'Format*' } | Select-Object -First 1
    if (-not $result.foreground) { $result.typing = 'not tested: the window did not get the keyboard'; return $result }
    if (-not $editor) { $result.typing = 'format editor not found by name'; return $result }
    $editor.Element.SetFocus()
    Start-Sleep -Milliseconds 200
    # SendKeys reads % as Alt, so percent signs are escaped.
    [Windows.Forms.SendKeys]::SendWait('^a')
    [Windows.Forms.SendKeys]::SendWait('{%}Y-{%}m')
    Start-Sleep -Milliseconds 500
    $after = @(Get-Controls $Run.Window)
    $preview = $after | Where-Object { $_.Type -in 'Edit', 'Document' -and $_.Name -like 'Preview*' } | Select-Object -First 1
    $result.previewText = if ($preview) { Get-Text $preview.Element } else { $null }
    $result.typing = $result.previewText -match 'Now: \d{4}-\d\d'

    $order = @()
    $fonts = @()
    $result.fontBeforeTab = & $getFont
    $before = Get-Text $editor.Element
    for ($i = 0; $i -lt 14; $i++) {
        [Windows.Forms.SendKeys]::SendWait('{TAB}')
        Start-Sleep -Milliseconds 120
        $focused = $uia::FocusedElement
        $order += "$($focused.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''): $($focused.Current.Name)"
        $fonts += "$(& $getFont)"
    }
    $result.tabOrder = $order
    $result.fontAfterEachTab = $fonts # shows which step changes the font
    $result.fontAfterTab = & $getFont
    $result.foregroundKept = [Desk]::GetForegroundWindow() -eq $Run.Window
    $result.tabLeavesEditor = @($order | Where-Object { $_ -notlike '*: Format*' }).Count -gt 0 -and (Get-Text $editor.Element) -eq $before

    $editor.Element.SetFocus()
    [Windows.Forms.SendKeys]::SendWait('^a')
    [Windows.Forms.SendKeys]::SendWait('{%}Q')
    Start-Sleep -Milliseconds 500
    $result.errorShown = @(Get-Controls $Run.Window | Where-Object { $_.Name -like '*not a supported token*' -or (Get-Text $_.Element) -like '*not a supported token*' }).Count -gt 0
    $result
}

# The hosted ARM image can start with first-run setup in front of the desktop.
$session = (Get-Process -Id $PID).SessionId
Get-Process -Name UserOOBEBroker, CloudExperienceHostBroker, CloudExperienceHost -ErrorAction SilentlyContinue |
    Where-Object SessionId -eq $session | Stop-Process -Force
Start-Sleep -Seconds 2
$setup = @()
foreach ($i in 1..10) {
    [uint32]$ownerId = 0
    [Desk]::GetWindowThreadProcessId([Desk]::GetForegroundWindow(), [ref]$ownerId) | Out-Null
    $owner = (Get-Process -Id $ownerId -ErrorAction SilentlyContinue).ProcessName
    $setup += "$owner"
    if ($owner -notmatch 'OOBE|Privacy|WWAHost|CloudExperience') { break }
    # Accept the defaults of this throwaway profile; if that is not enough, end the host.
    if ($i -le 6) { [Windows.Forms.SendKeys]::SendWait('{ENTER}') } else { Stop-Process -Id $ownerId -Force }
    Start-Sleep -Milliseconds 1500
}
# Windows opens the Start menu after first-run setup; it would cover every window.
Start-Sleep -Seconds 3
foreach ($i in 1..6) {
    [uint32]$ownerId = 0
    [Desk]::GetWindowThreadProcessId([Desk]::GetForegroundWindow(), [ref]$ownerId) | Out-Null
    $owner = (Get-Process -Id $ownerId -ErrorAction SilentlyContinue).ProcessName
    $setup += "$owner"
    if ($owner -notmatch 'SearchHost|StartMenu|ShellExperience|ShellHost') { break }
    [Windows.Forms.SendKeys]::SendWait('{ESC}')
    Start-Sleep -Milliseconds 1000
}
$os = Get-CimInstance Win32_OperatingSystem
$report = [ordered]@{
    os = "$($os.Caption) $($os.Version) $($os.OSArchitecture)"
    display = [Desk]::Enlarge()
    firstRunSetup = $setup
    candidates = [ordered]@{}
}
Start-Sleep -Seconds 1
Save-Screen 'desktop' ([IntPtr]::Zero)

foreach ($name in $Only) {
    Write-Host "== $name"
    $result = [ordered]@{}
    $report.candidates[$name] = $result
    try {
        $run = Start-Candidate $name @('--theme', 'light')
        $result.starts = $run.Window -ne [IntPtr]::Zero
        if (-not $result.starts) {
            $result.exit = Format-Exit $run.Process
            Save-Screen "$name-did-not-start" ([IntPtr]::Zero)
            $null = Close-Candidate $run
            continue
        }
        Save-Screen "$name-light" $run.Window
        try { $result.keyboard = Test-Keyboard $run } catch { $result.keyboard = [ordered]@{ error = "$_" } }
        Save-Screen "$name-invalid-format" $run.Window
        $result.closeAfterUse = Close-Candidate $run

        $run = Start-Candidate $name @('--theme', 'dark', '--calendar')
        Save-Screen "$name-dark" $run.Window
        $null = Close-Candidate $run

        try {
            $result.highContrastOn = [Desk]::Contrast($true)
            Start-Sleep -Milliseconds 1500
            $run = Start-Candidate $name @('--theme', 'system')
            Save-Screen "$name-high-contrast" $run.Window
            $null = Close-Candidate $run
        } finally {
            [Desk]::Contrast($false) | Out-Null
            Start-Sleep -Milliseconds 1500
        }

        $cases = [ordered]@{ plain = @() }
        if ($name -ne 'settings-win32') { $cases.dialog = @('--dialog') }
        if ($name -eq 'settings-winui') {
            $cases.dialogNoTitleBar = @('--dialog', '--no-title-bar')
            $cases.plainNoTitleBar = @('--no-title-bar')
        }
        $result.close = [ordered]@{}
        $result.closeForeground = [ordered]@{}
        foreach ($case in $cases.Keys) {
            $result.close[$case] = @(for ($i = 0; $i -lt $CloseRuns; $i++) {
                $run = Start-Candidate $name $cases[$case]
                if ([Desk]::GetForegroundWindow() -eq $run.Window) { $result.closeForeground[$case] = 1 + [int]$result.closeForeground[$case] }
                if ($i -eq 0) { Save-Screen "$name-close-$case" $run.Window }
                Close-Candidate $run
            })
        }
    } catch {
        $result.error = "$_"
    } finally {
        Get-Process -Name $name -ErrorAction SilentlyContinue | Stop-Process -Force
        $report | ConvertTo-Json -Depth 8 | Set-Content (Join-Path $OutputDirectory 'checks.json')
    }
}

$lines = @("### Settings experiment checks", "", "$($report.os), display $($report.display)", "",
    '| Candidate | Starts | Typing | Tab leaves editor | Error shown | Unnamed controls | Font after Tab | Close exit codes (in front) |', '| --- | --- | --- | --- | --- | --- | --- | --- |')
foreach ($name in $report.candidates.Keys) {
    $r = $report.candidates[$name]
    $close = if ($r.close) { ($r.close.Keys | ForEach-Object { "${_}: " + (($r.close[$_] | Group-Object | ForEach-Object { "$($_.Name) ×$($_.Count)" }) -join ', ') + " ($([int]$r.closeForeground[$_]) in front)" }) -join '<br>' } else { $r.exit }
    $lines += "| $name | $($r.starts) | $($r.keyboard.typing) | $($r.keyboard.tabLeavesEditor) | $($r.keyboard.errorShown) | $(@($r.keyboard.unnamed) -join ', ') | $($r.keyboard.fontBeforeTab) → $($r.keyboard.fontAfterTab) | $close $($r.error) |"
}
$lines | Tee-Object -FilePath (Join-Path $OutputDirectory 'checks.md')
if ($env:GITHUB_STEP_SUMMARY) { $lines | Add-Content $env:GITHUB_STEP_SUMMARY }
$report | ConvertTo-Json -Depth 8
if ($Only -contains 'settings-win32' -and -not $report.candidates['settings-win32'].starts) { throw 'The Win32 baseline did not start, so this run says nothing about the others' }
