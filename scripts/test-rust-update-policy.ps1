# Development harness for a disposable Windows machine. Never shipped.
# Sets the real machine policy that turns update checks off (ADR 0003) and drives the real
# Settings window: hidden controls, tab order, synthetic commands, diagnostics, the saved
# automatic-check choice, mistyped values and removing the policy again.
#
# Needs administrator rights. It refuses to run when the policy key already exists, creates
# the key as volatile (Windows drops it at restart even if this script is killed) and
# deletes it when done. It saves and restores the current user's preferences file. No
# update check is made: automatic checks wait three minutes and Check now is only used
# while the policy forbids it.
param(
    [string]$Executable = 'target/x86_64-pc-windows-msvc/release/elevenclock-rs.exe',
    [switch]$DisposableMachine
)
$ErrorActionPreference = 'Stop'
if (!$DisposableMachine) { throw 'This writes a machine policy. Use only on a disposable machine, with -DisposableMachine' }
function Assert([bool]$Condition, [string]$Message) { if (!$Condition) { throw $Message } }
Assert (!(Get-Process -Name elevenclock-rs, ElevenClock -ErrorAction SilentlyContinue)) 'Exit all Rust and legacy overlay apps before testing'

Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class PolicyWindow {
  delegate bool Callback(IntPtr window, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int max);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr window, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageW(IntPtr window, uint msg, int w, StringBuilder text);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr window);
  [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr dialog, int id);
  [DllImport("user32.dll")] static extern IntPtr GetNextDlgTabItem(IntPtr dialog, IntPtr control, bool previous);
  [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr control);
  public static IntPtr Settings(int process) {
    IntPtr result = IntPtr.Zero;
    EnumWindows((window, data) => {
      uint pid; GetWindowThreadProcessId(window, out pid);
      if (pid != (uint)process || !IsWindowVisible(window)) return true;
      var title = new StringBuilder(256); GetWindowTextW(window, title, 256);
      if (title.ToString() == "ElevenClock-rs Settings") result = window;
      return true;
    }, IntPtr.Zero);
    return result;
  }
  // The ids the dialog manager visits with Tab, one full cycle from the page tabs.
  public static int[] TabCycle(IntPtr dialog) {
    var ids = new List<int>(); IntPtr first = GetDlgItem(dialog, 1100), next = first;
    do { ids.Add(GetDlgCtrlID(next)); next = GetNextDlgTabItem(dialog, next, false); }
    while (next != first && next != IntPtr.Zero && ids.Count < 100);
    return ids.ToArray();
  }
  public static string Text(IntPtr control) {
    var text = new StringBuilder(16384); SendMessageW(control, 0x000D, 16384, text); // WM_GETTEXT
    return text.ToString().Replace("\r\n", "\n");
  }
}
'@
$updateControls = 1108, 1109, 1110  # GitHub Releases, Check now, the automatic checkbox
$policyNote = 1111
$whatsNew = 1510
function Item([int]$Id) { [PolicyWindow]::GetDlgItem($window, $Id) }
function Page-Item([int]$Page, [int]$Id) { [PolicyWindow]::GetDlgItem((Item $Page), $Id) }
function Click([IntPtr]$Button) { [PolicyWindow]::SendMessageW($Button, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }  # BM_CLICK
function Command([int]$Id) { [PolicyWindow]::SendMessageW($window, 0x0111, [IntPtr]$Id, [IntPtr]::Zero) | Out-Null }  # WM_COMMAND
function Is-Checked { [PolicyWindow]::SendMessageW((Page-Item 114 1110), 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero).ToInt32() -eq 1 }  # BM_GETCHECK
function Report { [PolicyWindow]::Text((Page-Item 114 1503)) }
function Wait-Until([scriptblock]$Condition, [string]$What) {
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    while ([DateTime]::UtcNow -lt $deadline) {
        # A harmless WM_NULL makes the message loop run its service step now, not at the
        # next clock tick.
        if ($window -ne [IntPtr]::Zero) { [PolicyWindow]::PostMessageW($window, 0, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }
        Start-Sleep -Milliseconds 100
        if (& $Condition) { return }
    }
    throw "Timed out waiting for: $What"
}
# The update controls are on the Support page (tab 3). TCM_SETCURFOCUS selects a tab and
# notifies the dialog.
function Show-Support {
    [PolicyWindow]::SendMessageW((Item 1100), 0x1330, [IntPtr]3, [IntPtr]::Zero) | Out-Null
    Wait-Until { [PolicyWindow]::IsWindowVisible((Page-Item 114 1501)) } 'the Support tab to show'
}
function Assert-Available([string]$When) {
    Show-Support
    Wait-Until { (Report).Contains('Update checks: automatic') } "automatic checks in diagnostics ($When)"
    $cycle = [PolicyWindow]::TabCycle($window)
    foreach ($id in $updateControls) {
        Assert ([PolicyWindow]::IsWindowVisible((Page-Item 114 $id))) "Update control $id must be visible ($When)"
    }
    Assert ([PolicyWindow]::IsWindowVisible((Page-Item 114 $whatsNew))) "What's new must be visible ($When)"
    Assert (($cycle -join ',') -like '*,1506,1510,1108,1109,1110,1003,*') "The update controls must be the last Support tab stops ($When): $($cycle -join ',')"
    Assert (![PolicyWindow]::IsWindowVisible((Page-Item 114 $policyNote))) "The policy note must be hidden ($When)"
}
function Assert-Blocked([string]$When) {
    Show-Support
    Wait-Until { (Report).Contains('Update checks: disabled (policy)') } "the policy in diagnostics ($When)"
    $cycle = [PolicyWindow]::TabCycle($window)
    Assert ($cycle -contains 1003) "The tab cycle must reach Exit ($When): $($cycle -join ',')"
    # What's new does not depend on the update check.
    Assert ([PolicyWindow]::IsWindowVisible((Page-Item 114 $whatsNew))) "What's new must stay visible ($When)"
    Assert ($cycle -contains $whatsNew) "What's new must stay a tab stop ($When): $($cycle -join ',')"
    foreach ($id in $updateControls) {
        Assert (![PolicyWindow]::IsWindowVisible((Page-Item 114 $id))) "The policy must hide update control $id ($When)"
        Assert ($cycle -notcontains $id) "Hidden update control $id must not be a tab stop ($When)"
    }
    Assert ([PolicyWindow]::IsWindowVisible((Page-Item 114 $policyNote))) "The policy note must be visible ($When)"
    Assert ([PolicyWindow]::Text((Page-Item 114 $policyNote)) -eq 'Update checks are turned off by your organization.') 'Unexpected policy note'
}
function Open-Settings {
    # A second launch shows Settings in the running process and exits.
    $again = Start-Process $Executable -PassThru
    if (!$again.WaitForExit(15000)) { $again.Kill(); throw 'Second launch did not exit' }
    $script:window = [IntPtr]::Zero
    Wait-Until { [PolicyWindow]::Settings($app.Id) -ne [IntPtr]::Zero } 'Settings to open again'
    $script:window = [PolicyWindow]::Settings($app.Id)
}

$machine = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', 'Registry64')
$policyPath = 'Software\Policies\ElevenClock-rs'
$existing = $machine.OpenSubKey($policyPath)
if ($existing) { $existing.Dispose(); throw 'This machine already has an ElevenClock-rs policy; it is left alone' }
$preferences = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs\preferences.dat'
$backup = if (Test-Path -LiteralPath $preferences) { [IO.File]::ReadAllBytes($preferences) } else { $null }
$window = [IntPtr]::Zero
$app = $null
$policy = $null
$isolated = Join-Path ([IO.Path]::GetTempPath()) "policy-smoke-$([guid]::NewGuid().ToString('N'))"
try {
    # A lone copy: a launcher beside the executable would make it a managed copy.
    New-Item -ItemType Directory -Path $isolated | Out-Null
    $Executable = (Copy-Item -LiteralPath $Executable -Destination $isolated -PassThru).FullName
    if (Test-Path -LiteralPath $preferences) { Remove-Item -LiteralPath $preferences -Force }
    $app = Start-Process $Executable -PassThru
    Wait-Until { [PolicyWindow]::Settings($app.Id) -ne [IntPtr]::Zero } 'the first launch to open Settings'
    $window = [PolicyWindow]::Settings($app.Id)

    # 1. No policy: the controls are on the Support page only. Turn automatic checks on, so
    # there is a saved choice to keep.
    foreach ($id in $updateControls) {
        Assert (![PolicyWindow]::IsWindowVisible((Page-Item 114 $id))) "Update control $id must be hidden on other tabs"
        Assert ([PolicyWindow]::TabCycle($window) -notcontains $id) "Update control $id must not be a tab stop on other tabs"
    }
    Show-Support
    Click (Page-Item 114 1110)
    Click (Item 1105)
    Wait-Until { (Test-Path -LiteralPath $preferences) -and (Get-Content -LiteralPath $preferences -Raw) -match '"update_check_enabled"\s*:\s*true' } 'the automatic choice to be saved'
    Assert-Available 'no policy'

    # 2. The policy applies to a window that is already open. 0 changes nothing.
    $policy = $machine.CreateSubKey($policyPath, $true, [Microsoft.Win32.RegistryOptions]::Volatile)
    $policy.SetValue('DisableUpdateChecks', 0, 'DWord')
    Assert-Available 'value 0'
    $policy.SetValue('DisableUpdateChecks', 1, 'DWord')
    Assert-Blocked 'value 1, Settings open'

    # 3. Nothing but update checks changes: this is not managed mode.
    Assert ((Report).Contains("`nManaged: no`n")) 'The policy must not report managed mode'
    Assert ([PolicyWindow]::Text((Page-Item 114 1107)) -notlike '*managed*') 'The policy must not change the version note'
    Assert ((Report) -notmatch 'Policies|DisableUpdateChecks|HKLM|HKEY') 'Diagnostics must not contain registry data'

    # 4. Synthetic commands do nothing.
    $status = [PolicyWindow]::Text((Item 1102))
    [PolicyWindow]::SendMessageW((Page-Item 114 1110), 0x00F1, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null  # BM_SETCHECK off
    foreach ($id in $updateControls) { Command $id }
    Start-Sleep -Milliseconds 500
    Assert ([PolicyWindow]::IsWindowEnabled((Page-Item 114 1109))) 'Synthetic Check now must not start a check'
    Assert ([PolicyWindow]::Text((Page-Item 114 1109)) -eq 'Check &now') 'Synthetic Check now must not show progress'
    Assert ([PolicyWindow]::Text((Item 1102)) -eq $status) "Synthetic commands changed the status: $([PolicyWindow]::Text((Item 1102)))"
    Assert (![PolicyWindow]::IsWindowEnabled((Item 1105))) 'The hidden checkbox must not stage a change'
    Assert ((Report).Contains('Last update check: not checked')) 'Synthetic Check now must not run a check'

    # 5. Applying another setting keeps the saved choice, also after Reset to defaults.
    $before = Get-Content -LiteralPath $preferences -Raw
    Click (Item 1104)
    Click (Page-Item 112 1302)  # All displays
    Wait-Until { [PolicyWindow]::IsWindowEnabled((Item 1105)) } 'Apply to enable'
    Click (Item 1105)
    Wait-Until { (Get-Content -LiteralPath $preferences -Raw) -ne $before } 'the other setting to be saved'
    $saved = Get-Content -LiteralPath $preferences -Raw
    Assert ($saved -match '"update_check_enabled"\s*:\s*true') 'Apply under the policy lost the saved automatic choice'
    Assert ($saved -match '"last_update_check"\s*:\s*null') 'A check was attempted under the policy'

    # 6. Settings opened under the policy; mistyped values keep checks off.
    Click (Item 2)
    Wait-Until { [PolicyWindow]::Settings($app.Id) -eq [IntPtr]::Zero } 'Cancel to close Settings'
    Open-Settings
    Assert-Blocked 'Settings opened under the policy'
    foreach ($value in @(@('0', 'String'), @([long]0, 'QWord'), @(2, 'DWord'))) {
        $policy.SetValue('DisableUpdateChecks', 0, 'DWord')
        Assert-Available 'value 0 again'
        $policy.SetValue('DisableUpdateChecks', $value[0], $value[1])
        Assert-Blocked "$($value[1]) $($value[0])"
    }

    # 7. Removing the policy brings back the controls and the saved choice, also when Reset
    # to defaults was used under the policy and not applied yet.
    Click (Item 1104)
    $policy.DeleteValue('DisableUpdateChecks')
    Assert-Available 'policy removed'
    Assert (Is-Checked) 'Removing the policy must restore the saved automatic choice'

    Command 1003
    Assert ($app.WaitForExit(20000)) 'App did not exit through Settings'
    'Update policy: hidden controls, tab order, synthetic commands, diagnostics, saved choice, mistyped values and removal passed'
} finally {
    # Every step runs even if an earlier one fails; the policy goes first.
    $failures = @()
    foreach ($cleanup in @(
        { if ($policy) { $policy.Dispose(); $machine.DeleteSubKeyTree($policyPath, $false) } },
        { if ($app -and !$app.HasExited) { $app.Kill(); $app.WaitForExit() } },
        {
            if ($null -ne $backup) { [IO.File]::WriteAllBytes($preferences, $backup) }
            elseif (Test-Path -LiteralPath $preferences) { Remove-Item -LiteralPath $preferences -Force }
        },
        { if (Test-Path -LiteralPath $isolated) { Remove-Item -LiteralPath $isolated -Recurse -Force -ErrorAction SilentlyContinue } }
    )) {
        try { & $cleanup } catch { $failures += $_ }
    }
    if ($failures.Count) { throw $failures[0] }
    $left = $machine.OpenSubKey($policyPath)
    if ($left) { $left.Dispose(); throw 'The test policy was not removed' }
    $machine.Dispose()
}
