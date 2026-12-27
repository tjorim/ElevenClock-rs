# Development-only hosted harness; never part of the installed app.
#
# The clock follows its taskbar's color without being told. The taskbar is changed
# by switching the Windows mode and telling every window except the app's, so only
# the app's regular check can notice. A wallpaper is then set without announcing it
# to anybody; whether that changes the taskbar depends on the machine's
# transparency effects, so it is judged only when the taskbar really changed.
# Throughout, the overlay windows are watched and must never hide.
# It changes the Windows mode and wallpaper: ephemeral runners only.
param(
    [string]$Executable = 'target/x86_64-pc-windows-msvc/debug/elevenclock-rs.exe',
    [string]$OutputDirectory = 'native-evidence/lifecycle/match',
    [int]$IdleSeconds = 60
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This changes the desktop: ephemeral GitHub runners only' }
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
public static class Match {
    delegate bool EnumProc(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr parameter);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string className, string title);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr wparam, string lparam, uint flags, uint milliseconds, out IntPtr result);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool SystemParametersInfoW(uint action, uint size, string value, uint flags);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);

    public static IntPtr[] Overlays(uint process) {
        var found = new List<IntPtr>();
        EnumWindows((window, parameter) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != process || !IsWindowVisible(window)) return true;
            var text = new StringBuilder(128);
            GetClassNameW(window, text, text.Capacity);
            if (text.ToString() == "ElevenClock-rs.Overlay") found.Add(window);
            return true;
        }, IntPtr.Zero);
        return found.ToArray();
    }
    // How often any of these windows was seen hidden, looking about every
    // millisecond: a hide for one capture lasts far longer than that.
    public static int Hidden(IntPtr[] windows, int milliseconds) {
        int hidden = 0;
        var clock = Stopwatch.StartNew();
        while (clock.ElapsedMilliseconds < milliseconds) {
            foreach (var window in windows) if (!IsWindowVisible(window)) hidden++;
            System.Threading.Thread.Sleep(1);
        }
        return hidden;
    }
    // WM_SETTINGCHANGE as Windows broadcasts it, to everybody but one process.
    public static void Announce(uint except) {
        EnumWindows((window, parameter) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            IntPtr result;
            if (owner != except) SendMessageTimeoutW(window, 0x001A, IntPtr.Zero, "ImmersiveColorSet", 2, 200, out result);
            return true;
        }, IntPtr.Zero);
    }
}
'@
[Match]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
$exe = (Resolve-Path $Executable).Path
$output = (Resolve-Path $OutputDirectory).Path
$results = [ordered]@{ status = 'failed or interrupted'; steps = [ordered]@{} }
$personalize = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
$mode = (Get-ItemProperty -LiteralPath $personalize -ErrorAction SilentlyContinue).SystemUsesLightTheme
$wallpaper = (Get-ItemProperty -LiteralPath 'HKCU:\Control Panel\Desktop').WallPaper

function Pixel([int]$X, [int]$Y) {
    $bitmap = New-Object Drawing.Bitmap 1, 1
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try { $graphics.CopyFromScreen($X, $Y, 0, 0, $bitmap.Size); $bitmap.GetPixel(0, 0) }
    finally { $graphics.Dispose(); $bitmap.Dispose() }
}
function Distance($A, $B) { [Math]::Max([Math]::Max([Math]::Abs($A.R - $B.R), [Math]::Abs($A.G - $B.G)), [Math]::Abs($A.B - $B.B)) }
function Hex($Color) { '#{0:X2}{1:X2}{2:X2}' -f $Color.R, $Color.G, $Color.B }
# A spot of the clock's background and one of the taskbar beside it, both low in
# the band above the text and the icons.
function Colors([IntPtr]$Window) {
    $rect = New-Object Match+Rect
    if (![Match]::GetWindowRect($Window, [ref]$rect)) { throw 'The clock window is gone' }
    $y = $rect.Top + 3
    [pscustomobject]@{ clock = (Pixel ($rect.Left + 2) $y); taskbar = (Pixel ($rect.Left - 12) $y) }
}
# Waits, watching for hides, until the clock has the taskbar's color.
function Wait-Match([IntPtr[]]$Windows, [string]$Step, $Before) {
    $hidden = 0
    $since = [Diagnostics.Stopwatch]::StartNew()
    do {
        $hidden += [Match]::Hidden($Windows, 500)
        $now = Colors $Windows[0]
    } while ($since.ElapsedMilliseconds -lt 30000 -and
        ((Distance $now.clock $now.taskbar) -gt 12 -or (Distance $now.taskbar $Before.taskbar) -le 24))
    $changed = (Distance $now.taskbar $Before.taskbar) -gt 24
    $results.steps[$Step] = [ordered]@{
        taskbarBefore = (Hex $Before.taskbar); taskbar = (Hex $now.taskbar); clock = (Hex $now.clock)
        taskbarChanged = $changed; milliseconds = $since.ElapsedMilliseconds; hiddenSeen = $hidden
    }
    if ($hidden -ne 0) { throw "${Step}: the clock was hidden" }
    if ($changed -and (Distance $now.clock $now.taskbar) -gt 12) { throw "${Step}: the clock is $(Hex $now.clock) beside a taskbar of $(Hex $now.taskbar)" }
    $changed
}

$app = $null
try {
    if (Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue) { throw 'Exit the running clock first' }
    $app = Start-Process $exe -ArgumentList '--startup' -PassThru
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    do { Start-Sleep -Milliseconds 500; $windows = [Match]::Overlays([uint32]$app.Id) }
    while ($windows.Count -eq 0 -and [DateTime]::UtcNow -lt $deadline)
    if ($windows.Count -eq 0) { throw 'No clock appeared' }
    Start-Sleep -Seconds 5

    # Longer than two checks with nothing changing: never hidden.
    $steady = [Match]::Hidden($windows, 25000)
    $start = Colors $windows[0]
    $results.steps.steady = [ordered]@{ hiddenSeen = $steady; clock = (Hex $start.clock); taskbar = (Hex $start.taskbar) }
    if ($steady -ne 0) { throw 'The regular check hid the clock' }
    if ((Distance $start.clock $start.taskbar) -gt 12) { throw "The clock does not match at the start: $(Hex $start.clock) beside $(Hex $start.taskbar)" }

    # The taskbar changes color and the app is not told.
    $light = if ($mode -eq 0) { 1 } else { 0 }
    Set-ItemProperty -LiteralPath $personalize -Name SystemUsesLightTheme -Value $light -Type DWord
    [Match]::Announce([uint32]$app.Id)
    if (!(Wait-Match $windows 'taskbarColor' $start)) { throw 'The taskbar did not change color, so nothing was tested' }

    # A wallpaper nobody is told about (SPIF_UPDATEINIFILE only).
    $picture = Join-Path $output 'wallpaper.bmp'
    $bitmap = New-Object Drawing.Bitmap 64, 64
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.Clear([Drawing.Color]::FromArgb(200, 30, 60)); $graphics.Dispose()
    $bitmap.Save($picture, [Drawing.Imaging.ImageFormat]::Bmp); $bitmap.Dispose()
    $before = Colors $windows[0]
    if (![Match]::SystemParametersInfoW(20, 0, $picture, 1)) { throw 'The wallpaper could not be set' }
    Wait-Match $windows 'wallpaper' $before | Out-Null

    # Idle use with the regular check running.
    $app.Refresh(); $cpu = $app.TotalProcessorTime
    Start-Sleep -Seconds $IdleSeconds
    $app.Refresh()
    $results.steps.idle = [ordered]@{ seconds = $IdleSeconds; cpuMilliseconds = [int]($app.TotalProcessorTime - $cpu).TotalMilliseconds }
    $results.status = 'passed'
} finally {
    if ($app -and !$app.HasExited) {
        [Match]::PostMessageW([Match]::FindWindowW('ElevenClock-rs.Runtime.Host', [NullString]::Value), 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        if (!$app.WaitForExit(15000)) { $app.Kill() }
    }
    if ($null -ne $mode) { Set-ItemProperty -LiteralPath $personalize -Name SystemUsesLightTheme -Value $mode -Type DWord }
    else { Remove-ItemProperty -LiteralPath $personalize -Name SystemUsesLightTheme -ErrorAction SilentlyContinue }
    [Match]::Announce(0)
    [Match]::SystemParametersInfoW(20, 0, "$wallpaper", 3) | Out-Null
    $results | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 (Join-Path $output 'taskbar-match.json')
    $results | ConvertTo-Json -Depth 6 | Write-Host
}
