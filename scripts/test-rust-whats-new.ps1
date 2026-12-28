# Development harness for a disposable Windows machine. Never shipped.
# Drives what follows an update with a debug build that has something to announce
# (cargo build -p clock-app --features whats-new-test): the notification, the clock menu
# item, the Settings banner and the button on General, after a quiet restart, in a managed
# copy and under the machine policies. It saves and restores the current user's
# preferences file, writes volatile policy values and opens the default browser.
# -LayoutOnly checks and captures the banner alone, at the current scale and contrast.
param(
    [string]$Executable = 'target/x86_64-pc-windows-msvc/debug/elevenclock-rs.exe',
    [string]$OutputDirectory = 'native-evidence/whats-new',
    [int]$ExpectedDpi = 0,
    [switch]$LayoutOnly,
    [switch]$DisposableMachine
)
$ErrorActionPreference = 'Stop'
if (!$LayoutOnly -and !$DisposableMachine) { throw 'This writes a machine policy and opens a browser. Use only on a disposable machine, with -DisposableMachine' }
function Assert([bool]$Condition, [string]$Message) { if (!$Condition) { throw $Message } }
Assert (!(Get-Process -Name elevenclock-rs, ElevenClock -ErrorAction SilentlyContinue)) 'Exit all Rust and legacy overlay apps before testing'
. (Join-Path $PSScriptRoot 'rust-settings-ui.ps1')
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class ClockMenu {
  delegate bool Callback(IntPtr window, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder name, int max);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern int GetMenuItemCount(IntPtr menu);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetMenuStringW(IntPtr menu, uint item, StringBuilder text, int max, uint flags);
  public static IntPtr Window(int process, string className) {
    IntPtr result = IntPtr.Zero;
    EnumWindows((window, data) => {
      uint pid; GetWindowThreadProcessId(window, out pid);
      var name = new StringBuilder(256); GetClassNameW(window, name, 256);
      if (pid == (uint)process && name.ToString() == className) result = window;
      return true;
    }, IntPtr.Zero);
    return result;
  }
  public static string[] Items(IntPtr menu) {
    var items = new string[Math.Max(0, GetMenuItemCount(menu))];
    for (uint i = 0; i < items.Length; i++) {
      var text = new StringBuilder(256); GetMenuStringW(menu, i, text, 256, 0x400); // MF_BYPOSITION
      items[i] = text.ToString();
    }
    return items;
  }
}
'@
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null

# Preferences as 0.5.0 left them after a completed first run.
$from050 = '{"version":10,"format":"%H:%M\n%g%V.%u","monitors":"primary","font_size_pt":9,"theme":"system","first_run_completed":true,"update_check_enabled":false,"updates":{"last_update_check":null,"last_notified_version":null,"backoff_until":0},"bold":false,"italic":false,"cover_notifications":false}'
$preferences = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs\preferences.dat'
$backup = if (Test-Path -LiteralPath $preferences) { [IO.File]::ReadAllBytes($preferences) } else { $null }
$isolated = Join-Path ([IO.Path]::GetTempPath()) "whats-new-$([guid]::NewGuid().ToString('N'))"
$app = $null
$policy = $null
$machine = $null
$policyPath = 'Software\Policies\ElevenClock-rs'
$browsers = @(Get-Process -Name msedge, chrome, firefox -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })

# Like the shared wait, with the whole message and a longer limit.
function Wait-For([scriptblock]$Condition, [string]$Message) {
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    while (!($met = & $Condition) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 100 }
    Assert $met $Message
}
# A field of the preferences, or nothing while it is absent or the file is being replaced.
function Stored([string]$Name) { try { (Get-Content -LiteralPath $preferences -Raw | ConvertFrom-Json).$Name } catch { } }
function Window { [SettingsUi]::Settings($app.Id) }
$whatsNew = "What$([char]0x2019)s new"
# The banner's button and the one on General share a name; this is General's.
function Page-WhatsNew {
    Get-Elements (Window) | Where-Object { $_.Current.AutomationId -eq "settings.$(72 -shl 16)" } | Select-Object -First 1
}
function Has([string]$Name) { [bool](Find-Element (Window) $Name) }
function Banner-Shown { @(Find-Text (Window) '*was updated to*').Count -gt 0 }
function Click([string]$Name) { Click-Element (Window) $Name }
function Host-Window { [ClockMenu]::Window($app.Id, 'ElevenClock-rs.Runtime.Host') }
# NIN_BALLOONUSERCLICK, as the tray sends it for a click on the notification.
function Click-Notification { [ClockMenu]::PostMessageW((Host-Window), 0x8005, [IntPtr]::Zero, [IntPtr]0x0405) | Out-Null }
# Opens the menu the way the tray icon does, reads its items and closes it.
function Menu {
    $hostWindow = Host-Window
    Assert ($hostWindow -ne [IntPtr]::Zero) 'No host window for the clock menu'
    # The app ignores a request shortly after a menu closed, so ask again until it opens.
    $script:asked = [DateTime]::MinValue
    Wait-For {
        $popup = [ClockMenu]::Window($app.Id, '#32768')
        if ($popup -ne [IntPtr]::Zero -and [SettingsUi]::IsWindowVisible($popup)) { return $true }
        if (([DateTime]::UtcNow - $script:asked).TotalSeconds -ge 1) {
            $script:asked = [DateTime]::UtcNow
            [ClockMenu]::PostMessageW($hostWindow, 0x8005, [IntPtr]0x00640064, [IntPtr]0x007B) | Out-Null # WM_CONTEXTMENU
        }
        $false
    } "The clock menu did not open (called from line $((Get-PSCallStack)[2].ScriptLineNumber), app $(if ($app.HasExited) { "exited with $($app.ExitCode)" } else { 'running' }))"
    $popup = [ClockMenu]::Window($app.Id, '#32768')
    $items = [ClockMenu]::Items([SettingsUi]::SendMessageW($popup, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero)) # MN_GETHMENU
    [SettingsUi]::SendMessageW($hostWindow, 0x001F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_CANCELMODE
    Wait-For { ![SettingsUi]::IsWindowVisible($popup) } 'The clock menu did not close'
    $items
}
function Offered { @(Menu) -contains "What's new in $version" }
function Start-App([switch]$Quiet, [switch]$Keep) {
    if (!$Keep) { [IO.File]::WriteAllText($preferences, $from050) }
    $script:app = if ($Quiet) { Start-Process $exe -ArgumentList '--startup' -PassThru } else { Start-Process $exe -PassThru }
    if ($Quiet) { Wait-For { (Host-Window) -ne [IntPtr]::Zero } 'The app did not start' }
    else { Wait-Settings $script:app | Out-Null }
}
# A second launch shows Settings in the running app.
function Open-Settings {
    $again = Start-Process $exe -PassThru
    Assert ($again.WaitForExit(15000)) 'Second launch did not exit'
    Wait-Settings $app | Out-Null
    Show-InFront (Window)
}
function Exit-App {
    [ClockMenu]::PostMessageW((Host-Window), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_CLOSE
    Assert ($app.WaitForExit(20000)) 'The app did not exit'
}
function Close-Browsers {
    Get-Process -Name msedge, chrome, firefox -ErrorAction SilentlyContinue | Where-Object { $_.Id -notin $browsers } | Stop-Process -Force -ErrorAction SilentlyContinue
}
function Assert-Banner([string]$When) {
    Wait-For { Banner-Shown } "No banner ($When)"
    Assert (@(Find-Text (Window) "ElevenClock-rs was updated to $version.").Count -eq 1) "Banner text ($When)"
    $window = Get-Rect (Window)
    $parts = @((Get-Element (Window) "ElevenClock-rs was updated to $version."), (Get-Element (Window) $whatsNew), (Get-Element (Window) 'Dismiss'))
    $rects = @($parts | ForEach-Object { $_.Current.BoundingRectangle })
    foreach ($r in $rects) {
        Assert ($r.Width -gt 0 -and $r.Left -ge $window.Left -and $r.Top -ge $window.Top -and $r.Right -le $window.Right -and $r.Bottom -le $window.Bottom) "The banner is clipped ($When)"
    }
    Assert ($rects[0].Bottom -le $rects[1].Top -and $rects[1].Right -le $rects[2].Left) "Banner content overlaps ($When)"
}
function Capture([string]$Name) { Save-Window (Window) (Join-Path (Resolve-Path $OutputDirectory) $Name) }

try {
    # A lone copy, so that only this script makes it a managed one.
    New-Item -ItemType Directory -Path $isolated | Out-Null
    $exe = (Copy-Item -LiteralPath $Executable -Destination $isolated -PassThru).FullName
    $version = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
    New-Item -ItemType Directory -Path (Split-Path $preferences) -Force | Out-Null

    # 1. The banner is beside every page, with its buttons before the page list.
    Start-App
    if ($ExpectedDpi -ne 0) { Assert ([SettingsUi]::GetDpiForWindow((Window)) -eq $ExpectedDpi) 'Unexpected window DPI' }
    Show-InFront (Window)
    if (!$LayoutOnly) {
        Assert ((Get-Focused) -eq 'Clock') "The window must still start at the page list, not at $(Get-Focused)"
        Press 'Shift+Tab'; Assert ((Get-Focused) -eq 'Dismiss') "Dismiss must come before the page list, not $(Get-Focused)"
        Press 'Shift+Tab'; Assert ((Get-Focused) -eq $whatsNew) "What's new must come before Dismiss, not $(Get-Focused)"
    }
    foreach ($page in 'Support', 'General', 'Calendar', 'Position', 'Clock') { Show-Page (Window) $page; Assert-Banner $page }
    Capture 'banner.png'
    if ($LayoutOnly) { Exit-App; 'The banner of an update fits'; return }
    Assert (Offered) 'The clock menu lacks What''s new'
    Assert ($null -eq (Stored 'last_seen_version')) 'Showing the announcement must not count as seen'

    # 2. Dismiss ends it without opening anything.
    Show-InFront (Window)
    Click 'Dismiss'
    Wait-For { (Stored 'last_seen_version') -eq $version } 'Dismiss did not store the version'
    Wait-For { !(Banner-Shown) -and (Has 'OK') } 'The banner stayed after Dismiss'
    Assert (!(Offered)) 'The menu item stayed after Dismiss'
    Exit-App
    Start-App -Keep
    Assert ((Has 'OK') -and !(Banner-Shown)) 'A seen update must not be announced again'
    Exit-App

    # 3. The banner's What's new opens the page.
    Start-App
    Click $whatsNew
    Wait-For { @(Find-Text (Window) "Opened What's new*").Count -gt 0 } 'What''s new was not opened'
    Wait-For { (Stored 'last_seen_version') -eq $version -and !(Banner-Shown) } 'Opening did not end the announcement'
    Close-Browsers
    Exit-App

    # 4. A silent update restarts the app quietly: one notification, no window. A click on
    # it opens the page.
    Start-App -Quiet
    Wait-For { (Stored 'last_notified_notes_version') -eq $version } 'No notification after the update'
    Assert ((Window) -eq [IntPtr]::Zero) 'The notification must not open Settings'
    Assert ($null -eq (Stored 'last_seen_version')) 'A notification is not seeing the changes'
    Assert (Offered) 'The menu item must stay after the notification'
    Click-Notification
    Wait-For { (Stored 'last_seen_version') -eq $version } 'A click on the notification did not open the page'
    Assert (!(Offered)) 'The menu item stayed after the notification was used'
    Close-Browsers
    Exit-App

    # 5. The banner also goes when the notification is used while Settings is open.
    Start-App
    Wait-For { (Stored 'last_notified_notes_version') -eq $version } 'No notification with Settings open'
    Click-Notification
    Wait-For { (Has 'OK') -and !(Banner-Shown) } 'The banner stayed after the notification was used'
    Close-Browsers
    Exit-App

    # 6. A missed notification is not repeated; the menu item stays.
    Start-App -Quiet
    Wait-For { (Stored 'last_notified_notes_version') -eq $version } 'No notification'
    Exit-App
    $written = (Get-Item -LiteralPath $preferences).LastWriteTimeUtc
    Start-App -Quiet -Keep
    Wait-For { [SettingsUi]::Clock($app.Id) -ne [IntPtr]::Zero } 'No clock'
    Start-Sleep -Seconds 3
    Click-Notification # none was shown in this run, so nothing to open
    Assert (Offered) 'The menu item must stay until the page is opened'
    Assert ((Get-Item -LiteralPath $preferences).LastWriteTimeUtc -eq $written) 'A later start must write nothing'
    Exit-App

    # 7. A managed copy, with the button on General.
    Set-Content -LiteralPath (Join-Path $isolated 'elevenclock-rs-launcher.exe') -Value 'marks a managed copy, never run'
    Start-App
    Assert-Banner 'managed'
    Show-Page (Window) 'Support'
    Assert ((Has 'Copy diagnostics') -and !(Has 'Check now')) 'This copy should be managed'
    Show-Page (Window) 'General'
    $button = Page-WhatsNew
    Assert ([bool]$button) 'Managed mode must show What''s new'
    $button.SetFocus()
    Start-Sleep -Milliseconds 300
    Press 'Space'
    Wait-For { (Stored 'last_seen_version') -eq $version -and !(Banner-Shown) } 'The General button did not end the announcement'
    Close-Browsers
    Exit-App
    Remove-Item -LiteralPath (Join-Path $isolated 'elevenclock-rs-launcher.exe')

    # 8. The update check policy changes nothing; the notification policy stops only the
    # notification.
    $machine = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', 'Registry64')
    $existing = $machine.OpenSubKey($policyPath)
    if ($existing) { $existing.Dispose(); throw 'This machine already has an ElevenClock-rs policy; it is left alone' }
    $policy = $machine.CreateSubKey($policyPath, $true, [Microsoft.Win32.RegistryOptions]::Volatile)
    $policy.SetValue('DisableUpdateChecks', 1, 'DWord')
    Start-App -Quiet
    Wait-For { (Stored 'last_notified_notes_version') -eq $version } 'The update check policy stopped the notification'
    Exit-App
    $policy.SetValue('DisableWhatsNewNotification', 1, 'DWord')
    Start-App -Quiet
    Wait-For { [SettingsUi]::Clock($app.Id) -ne [IntPtr]::Zero } 'No clock'
    Start-Sleep -Seconds 5
    Assert ($null -eq (Stored 'last_notified_notes_version')) 'The policy did not stop the notification'
    Assert (Offered) 'The policy must leave the menu item'
    Open-Settings
    Assert-Banner 'notification turned off by policy'
    Show-Page (Window) 'General'
    Assert ([bool](Page-WhatsNew)) 'The policy must leave the button on General'
    Exit-App
    'What''s new after an update: banner, Dismiss, links, notification, managed copy and policies passed'
} finally {
    # Every step runs even if an earlier one fails; the policy goes first.
    $failures = @()
    foreach ($cleanup in @(
        { if ($policy) { $policy.Dispose(); $machine.DeleteSubKeyTree($policyPath, $false) } },
        { if ($app -and !$app.HasExited) { $app.Kill(); $app.WaitForExit() } },
        { Close-Browsers },
        {
            if ($null -ne $backup) { [IO.File]::WriteAllBytes($preferences, $backup) }
            elseif (Test-Path -LiteralPath $preferences) { Remove-Item -LiteralPath $preferences -Force }
        },
        { if (Test-Path -LiteralPath $isolated) { Remove-Item -LiteralPath $isolated -Recurse -Force -ErrorAction SilentlyContinue } }
    )) {
        try { & $cleanup } catch { $failures += $_ }
    }
    if ($failures.Count) { throw $failures[0] }
    if ($machine) { $machine.Dispose() }
}
