# Development harness for a disposable Windows machine. Never shipped.
# Sets the real machine policy that turns update checks off (ADR 0003) and drives the real
# Settings window: removed controls, diagnostics, the saved
# automatic-check choice, mistyped values and removing the policy again.
#
# Needs administrator rights. It refuses to run when the policy key already exists, creates
# the key as volatile (Windows drops it at restart even if this script is killed) and
# deletes it when done. It saves and restores the current user's preferences file. No
# update check is made: automatic checks wait three minutes and Check now is never
# pressed.
param(
    [string]$Executable = 'target/x86_64-pc-windows-msvc/release/elevenclock-rs.exe',
    [switch]$DisposableMachine
)
$ErrorActionPreference = 'Stop'
if (!$DisposableMachine) { throw 'This writes a machine policy. Use only on a disposable machine, with -DisposableMachine' }
function Assert([bool]$Condition, [string]$Message) { if (!$Condition) { throw $Message } }
Assert (!(Get-Process -Name elevenclock-rs, ElevenClock -ErrorAction SilentlyContinue)) 'Exit all Rust and legacy overlay apps before testing'

. (Join-Path $PSScriptRoot 'rust-settings-ui.ps1')
$automatic = 'Check for updates automatically'
$whatsNew = "What$([char]0x2019)s new"
$note = 'Update checks are turned off by your organization.'
function Click([string]$Name) { Click-Element $window $Name }
# The report is on the Support page.
function Report { Get-Field $window 'Report text' }
# Not named $Condition: the block below runs inside Wait-Ui, which has its own.
function Wait-Served([scriptblock]$Served, [string]$What) {
    Wait-Ui {
        # A harmless WM_NULL makes the message loop run its service step now, not at the
        # next clock tick.
        if ($window -ne [IntPtr]::Zero) { [SettingsUi]::PostMessageW($window, 0, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }
        & $Served
    } $What
}
# The update controls: Check now and GitHub Releases on Support, the automatic switch and
# What's new on General. A control that the policy hides is not in the window at all, so
# neither Tab nor an access key reaches it.
function Assert-Available([string]$When) {
    Show-Page $window 'Support'
    Wait-Served { (Report).Contains('Update checks: automatic') } "automatic checks in diagnostics ($When)"
    Wait-Served { (Find-Element $window 'Check now') -and (Find-Element $window 'GitHub Releases') } "the update buttons ($When)"
    Assert (!(Find-Element $window $note)) "The policy note must be hidden ($When)"
    Show-Page $window 'General'
    Assert ([bool](Find-Element $window $whatsNew)) "What's new must be offered ($When)"
    Assert ([bool](Find-Element $window $automatic)) "The automatic switch must be offered ($When)"
    Assert (!(Find-Element $window $note)) "The policy note must be hidden ($When)"
}
function Assert-Blocked([string]$When) {
    Show-Page $window 'Support'
    Wait-Served { (Report).Contains('Update checks: disabled (policy)') } "the policy in diagnostics ($When)"
    Wait-Served { !(Find-Element $window 'Check now') -and !(Find-Element $window 'GitHub Releases') } "the policy to remove the update buttons ($When)"
    Assert ([bool](Find-Element $window $note)) "The policy note must be visible ($When)"
    Show-Page $window 'General'
    # What's new does not depend on the update check.
    Assert ([bool](Find-Element $window $whatsNew)) "What's new must stay ($When)"
    Assert (!(Find-Element $window $automatic)) "The policy must remove the automatic switch ($When)"
    Assert ([bool](Find-Element $window $note)) "The policy note must be visible ($When)"
}
function Open-Settings {
    # A second launch shows Settings in the running process and exits.
    $again = Start-Process $Executable -PassThru
    if (!$again.WaitForExit(15000)) { $again.Kill(); throw 'Second launch did not exit' }
    $script:window = Wait-Settings $app
    Show-InFront $script:window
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
    $window = Wait-Settings $app
    Show-InFront $window

    # 1. No policy. Turn automatic checks on, so there is a saved choice to keep.
    Show-Page $window 'General'
    Click $automatic
    Click 'Apply'
    Wait-Served { (Test-Path -LiteralPath $preferences) -and (Get-Content -LiteralPath $preferences -Raw) -match '"update_check_enabled"\s*:\s*true' } 'the automatic choice to be saved'
    Assert-Available 'no policy'

    # 2. The policy applies to a window that is already open. 0 changes nothing.
    $policy = $machine.CreateSubKey($policyPath, $true, [Microsoft.Win32.RegistryOptions]::Volatile)
    $policy.SetValue('DisableUpdateChecks', 0, 'DWord')
    Assert-Available 'value 0'
    $policy.SetValue('DisableUpdateChecks', 1, 'DWord')
    Assert-Blocked 'value 1, Settings open'

    # 3. Nothing but update checks changes: this is not managed mode.
    Show-Page $window 'Support'
    Assert ((Report).Contains("`nManaged: no`n")) 'The policy must not report managed mode'
    Assert (@(Find-Text $window '*managed by your organization*').Count -eq 0) 'The policy must not change the version note'
    Assert ((Report) -notmatch 'Policies|DisableUpdateChecks|HKLM|HKEY') 'Diagnostics must not contain registry data'
    Assert ((Report).Contains('Last update check: not checked')) 'No check may run under the policy'

    # 4. Applying another setting keeps the saved choice, also after Reset to defaults.
    $before = Get-Content -LiteralPath $preferences -Raw
    Click 'Reset to defaults'
    Show-Page $window 'Position'
    Select-Entry $window 'Displays' 'All displays'
    Wait-Served { Test-Enabled $window 'Apply' } 'Apply to enable'
    Click 'Apply'
    Wait-Served { (Get-Content -LiteralPath $preferences -Raw) -ne $before } 'the other setting to be saved'
    $saved = Get-Content -LiteralPath $preferences -Raw
    Assert ($saved -match '"update_check_enabled"\s*:\s*true') 'Apply under the policy lost the saved automatic choice'
    Assert ($saved -match '"last_update_check"\s*:\s*null') 'A check was attempted under the policy'

    # 5. Settings opened under the policy; mistyped values keep checks off.
    Click 'Cancel'
    Wait-Served { [SettingsUi]::Settings($app.Id) -eq [IntPtr]::Zero } 'Cancel to close Settings'
    $window = [IntPtr]::Zero
    Open-Settings
    Assert-Blocked 'Settings opened under the policy'
    foreach ($value in @(@('0', 'String'), @([long]0, 'QWord'), @(2, 'DWord'))) {
        $policy.SetValue('DisableUpdateChecks', 0, 'DWord')
        Assert-Available 'value 0 again'
        $policy.SetValue('DisableUpdateChecks', $value[0], $value[1])
        Assert-Blocked "$($value[1]) $($value[0])"
    }

    # 6. Removing the policy brings back the controls and the saved choice, also when Reset
    # to defaults was used under the policy and not applied yet.
    Click 'Reset to defaults'
    $policy.DeleteValue('DisableUpdateChecks')
    Assert-Available 'policy removed'
    Assert (Test-On $window $automatic) 'Removing the policy must restore the saved automatic choice'

    Click 'Exit ElevenClock-rs'
    Assert ($app.WaitForExit(20000)) 'App did not exit through Settings'
    'Update policy: removed controls, diagnostics, saved choice, mistyped values and removal passed'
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
