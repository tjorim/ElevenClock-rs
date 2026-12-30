# Development-only calendar test at 150% and 200% on an ephemeral Windows CI desktop. Not
# installed. It sets a display mode large enough for 200% and chooses the scale in the real
# Windows Settings, then opens the calendar_popup example in each view and the real app's
# calendar from its clock. Both check the window's real DPI: a chosen scale alone never
# passes. A privacy screen at desktop startup is handled earlier by
# test-rust-taskbar.ps1 -PrepareHostedDesktop.
param(
    [Parameter(Mandatory)][string]$Executable,
    # The release app, for the calendar opened from the real clock.
    [Parameter(Mandatory)][string]$AppExecutable,
    [string]$OutputDirectory = 'native-evidence/calendar-display'
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This changes display settings and sends real input; it only runs on ephemeral GitHub runners' }
. (Join-Path $PSScriptRoot 'rust-settings-ui.ps1')
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class CalendarDisplay {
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
        for (int index = 0; index < 512; index++) {
            var mode = new DisplayMode { Size = (ushort)Marshal.SizeOf(typeof(DisplayMode)) };
            if (!EnumDisplaySettingsW(null, index, ref mode)) break;
            modes.Add(mode);
        }
        return modes.ToArray();
    }
    public static void ApplyMode(DisplayMode mode) {
        mode.Fields = 0x00180000; // DM_PELSWIDTH | DM_PELSHEIGHT
        if (ChangeDisplaySettingsExW(null, ref mode, IntPtr.Zero, 0, IntPtr.Zero) != 0)
            throw new InvalidOperationException("Display mode change failed");
    }
}
'@
$exe = (Resolve-Path $Executable).Path
$app = (Resolve-Path $AppExecutable).Path
New-Item -ItemType Directory -Force $OutputDirectory | Out-Null
$output = (Resolve-Path $OutputDirectory).Path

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
# Settings is closed again afterwards, so that it is in no picture. Returns the scale
# that was chosen before.
function Set-Scale([string]$Label) {
    Start-Process 'ms-settings:display'
    try {
        Wait-Ui { [bool](Get-ScaleBox) } 'the display scale selector' 30
        $scale = Get-ScaleBox
        $before = $scale.GetCurrentPattern([Windows.Automation.SelectionPattern]::Pattern).Current.GetSelection()[0].Current.Name
        if ($Label) {
            [SettingsUi]::SetForegroundWindow([IntPtr](Get-DisplaySettings).Current.NativeWindowHandle) | Out-Null
            $scale.SetFocus()
            $scale.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
            # The list opens with an animation, which can take longer on a busy machine.
            $deadline = [DateTime]::UtcNow.AddSeconds(5)
            do {
                Start-Sleep -Milliseconds 300
                $item = $root.FindAll([Windows.Automation.TreeScope]::Descendants, (Property ([Windows.Automation.AutomationElement]::ControlTypeProperty) ([Windows.Automation.ControlType]::ListItem))) |
                    Where-Object { $_.Current.Name -eq $Label -or $_.Current.Name -like "$Label *" } | Select-Object -First 1
            } while (!$item -and [DateTime]::UtcNow -lt $deadline)
            if (!$item) { throw "Display scale $Label is not offered" }
            $item.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select()
            Start-Sleep -Seconds 2
        }
        $before
    } finally {
        Get-Process SystemSettings -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Sleep -Milliseconds 500
    }
}

$failed = @()
$mode = [CalendarDisplay]::ReadMode(-1)
$large = [CalendarDisplay]::Modes() | Where-Object { $_.Width -ge 1600 -and $_.Height -ge 1200 -and $_.Bits -eq $mode.Bits } |
    Sort-Object { [long]$_.Width * $_.Height } | Select-Object -First 1
if (!$large) { throw 'No display mode large enough for 200% scaling' }
$originalScale = $null
try {
    [CalendarDisplay]::ApplyMode($large)
    Start-Sleep -Seconds 2
    $originalScale = Set-Scale ''
    foreach ($percent in 150, 200) {
        try {
            Set-Scale "$percent%" | Out-Null
            # A new process for each: it reads the screen as it now is.
            & pwsh -NoProfile -File (Join-Path $PSScriptRoot 'test-rust-calendar.ps1') -Executable $exe -Part Scale -Percent $percent -OutputDirectory (Join-Path $output "views-$percent")
            if ($LASTEXITCODE -ne 0) { $failed += "views at $percent%" }
            & pwsh -NoProfile -File (Join-Path $PSScriptRoot 'test-rust-calendar-app.ps1') -Executable $app -Part Clock -Percent $percent -OutputDirectory (Join-Path $output "clock-$percent")
            if ($LASTEXITCODE -ne 0) { $failed += "the clock's calendar at $percent%" }
        } catch {
            $failed += "$percent%: $($_.Exception.Message)"
            Write-Host "::error::Calendar at $percent% stopped: $_"
        }
    }
} finally {
    try { if ($originalScale) { Set-Scale $originalScale | Out-Null } }
    finally { [CalendarDisplay]::ApplyMode($mode) }
}
if ($failed.Count) { throw "Calendar scaling checks failed: $($failed -join '; ')" }
