# Development harness for an explicitly disposable Windows account. Never shipped.
# Setup's /REPLACEOTHER: moves an account from the released managed or portable copy to
# the installed copy. Writes real HKCU startup and template-link values, and installs
# and uninstalls the product many times.
param(
    [Parameter(Mandatory)][string]$PreviousManaged,
    [Parameter(Mandatory)][string]$PreviousPortable,
    [string]$PackageDirectory = 'dist/candidate',
    [string]$OutputDirectory = 'native-evidence/replace',
    [switch]$DisposableAccount
)
$ErrorActionPreference = 'Stop'
if (!$DisposableAccount) { throw 'Use only in a disposable account, with -DisposableAccount' }
$packageRoot = (Resolve-Path -LiteralPath $PackageDirectory).Path
$installer = (Get-ChildItem -LiteralPath $packageRoot -Filter '*-setup.exe' | Select-Object -ExpandProperty FullName -First 1)
if (!$installer) { throw 'The package directory needs the setup' }
$install = Join-Path $env:LOCALAPPDATA 'Programs\ElevenClock-rs'
$private = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs'
$exe = Join-Path $install 'elevenclock-rs.exe'
$localLauncher = Join-Path $install 'elevenclock-rs-launcher.exe'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'ElevenClock-rs.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approved = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{97911B67-52D7-4D9B-B833-29303BC540A7}_is1'
$protocol = 'HKCU:\Software\Classes\elevenclock'
$value = 'ElevenClockRust'
$legacy = 'legacy-sentinel-do-not-launch'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$mutexName = "Local\ElevenClock-rs.Instance.$sid"
$fixture = Join-Path $PSScriptRoot '../crates/clock-windows/tests/fixtures/preferences/v7-custom.json'
$replace = @('/CLOSEAPP', '/REPLACEOTHER')
function Assert($condition, [string]$message) { if (!$condition) { throw $message } }
function Read-Run([string]$name = $value) { (Get-ItemProperty -LiteralPath $run -Name $name -ErrorAction SilentlyContinue).$name }
function Read-Approved { (Get-ItemProperty -LiteralPath $approved -Name $value -ErrorAction SilentlyContinue).$value -join ',' }
Assert (!(Test-Path $install) -and !(Test-Path $private) -and !(Test-Path $shortcut)) 'Account already has an installation or private data'
Assert (!(Get-Process -Name elevenclock-rs,elevenclock-rs-launcher,ElevenClock -ErrorAction SilentlyContinue)) 'Exit all Rust and legacy overlay apps before testing'
Assert ($null -eq (Read-Run) -and $null -eq (Read-Run 'elevenClock') -and !(Read-Approved)) 'Account already owns startup registration'
Assert (!(Test-Path $protocol)) 'Account already owns a template link handler'
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
$evidence = (Resolve-Path -LiteralPath $OutputDirectory).Path
$results = [ordered]@{ artifact = (Split-Path $installer -Leaf); status = 'failed or interrupted' }
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class ReplaceWindow {
  delegate bool Callback(IntPtr window, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int max);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr window, uint msg, int w, StringBuilder text);
  [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr dialog, int id);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string className, string title);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint msg, IntPtr w, IntPtr l);
  static IntPtr Host() { return FindWindow("ElevenClock-rs.Runtime.Host", null); }
  public static int ClockProcess() {
    uint pid = 0;
    if (Host() != IntPtr.Zero) GetWindowThreadProcessId(Host(), out pid);
    return (int)pid;
  }
  public static bool CloseClock() { return PostMessage(Host(), 0x10, IntPtr.Zero, IntPtr.Zero); }
  public static IntPtr Settings(int process) {
    IntPtr result = IntPtr.Zero;
    EnumWindows((window, data) => {
      uint pid; GetWindowThreadProcessId(window, out pid);
      var title = new StringBuilder(256); GetWindowText(window, title, 256);
      if (pid == process && title.ToString() == "ElevenClock-rs Settings") result = window;
      return true;
    }, IntPtr.Zero);
    return result;
  }
  // The diagnostics text on the Support page (settings.rc).
  public static string Report(int process) {
    var text = new StringBuilder(16384);
    SendMessage(GetDlgItem(GetDlgItem(Settings(process), 114), 1503), 0x0D, 16384, text); // WM_GETTEXT
    return text.ToString().Replace("\r\n", "\n");
  }
}
'@
function Wait-Until([scriptblock]$condition, [string]$message, [int]$seconds = 20) {
    $deadline = [DateTime]::UtcNow.AddSeconds($seconds)
    while (!(& $condition)) {
        Assert ([DateTime]::UtcNow -lt $deadline) $message
        Start-Sleep -Milliseconds 100
    }
}
function Hash([string]$file) { (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash }
# Every name below a folder, with the contents and time of each file. Windows settles a
# folder's own time some milliseconds after the last change in it, so that is left out.
function Snapshot([string]$folder) {
    (Get-ChildItem -LiteralPath $folder -Recurse -Force | Sort-Object FullName | ForEach-Object {
        "$($_.FullName)|$(if (!$_.PSIsContainer) { "$($_.LastWriteTimeUtc.Ticks)|$(Hash $_.FullName)" })"
    }) -join "`n"
}
function Assert-Portable([string]$after) {
    $changes = Compare-Object ($portableBefore -split "`n") ((Snapshot $portable) -split "`n") | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }
    Assert (!$changes) "The portable folder changed after ${after}:`n$($changes -join "`n")"
}
function Test-Log([string]$label, [string]$text) { [bool](Select-String -LiteralPath "$evidence/$label.log" -SimpleMatch $text -Quiet) }
function Start-Setup([string]$label, [string[]]$extra = @(), [string]$file = $installer) {
    $arguments = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$evidence/$label.log`"") + $extra
    $process = Start-Process -FilePath $file -ArgumentList $arguments -PassThru
    $process.Handle | Out-Null  # Keeps the exit code readable.
    $process
}
function Wait-Setup($process, [string]$label, [int]$expected) {
    Assert ($process.WaitForExit(240000)) "Setup timed out: $label"
    Assert ($process.ExitCode -eq $expected) "Setup $label ended with code $($process.ExitCode), not $expected"
}
function Invoke-Setup([string]$label, [string[]]$extra = @(), [int]$expected = 0) { Wait-Setup (Start-Setup $label $extra) $label $expected }
function Wait-Clock([string]$path) {
    Wait-Until { [ReplaceWindow]::ClockProcess() -ne 0 } "The clock is not running: $path"
    $clock = Get-Process -Id ([ReplaceWindow]::ClockProcess())
    Assert ($clock.Path -eq $path) "The wrong copy is running: $($clock.Path)"
    $clock
}
function Wait-NoProcess {
    Wait-Until { !(Get-Process -Name elevenclock-rs,elevenclock-rs-launcher -ErrorAction SilentlyContinue) } 'A clock, helper or launcher is still running' 40
}
function Stop-Clock {
    Assert ([ReplaceWindow]::CloseClock()) 'No clock to close'
    Wait-NoProcess
}
function Invoke-Launcher([string]$launcher, [int]$expected = 0) {
    $process = Start-Process -FilePath $launcher -ArgumentList '--startup' -PassThru
    $process.Handle | Out-Null
    Assert ($process.WaitForExit(90000)) 'Launcher did not finish'
    Assert ($process.ExitCode -eq $expected) "Launcher ended with code $($process.ExitCode), not $expected"
}
# Startup as Windows and the app store it: on, off, or on but disabled in Windows.
function Set-Startup([string]$state, [string]$program) {
    Remove-ItemProperty -LiteralPath $run -Name $value -ErrorAction SilentlyContinue
    Remove-ItemProperty -LiteralPath $approved -Name $value -ErrorAction SilentlyContinue
    if ($state -eq 'off') { return }
    $flag = if ($state -eq 'on') { 2 } else { 3 }
    New-ItemProperty -LiteralPath $run -Name $value -Value "`"$program`" --startup" -PropertyType String | Out-Null
    New-ItemProperty -LiteralPath $approved -Name $value -PropertyType Binary -Value ([byte[]]($flag,0,0,0,7,0,0,0,0,0,0,0)) | Out-Null
}
function Read-Handler { if (Test-Path "$protocol\shell\open\command") { (Get-Item -LiteralPath "$protocol\shell\open\command").GetValue('') } }
function Set-Handler([string]$command, [string]$description = 'URL:ElevenClock-rs template') {
    New-Item -Path "$protocol\shell\open\command" -Force | Out-Null
    Set-Item -LiteralPath $protocol -Value $description
    New-ItemProperty -LiteralPath $protocol -Name 'URL Protocol' -Value '' -PropertyType String -Force | Out-Null
    Set-Item -LiteralPath "$protocol\shell\open\command" -Value $command
}
function Reset-Preferences {
    New-Item -ItemType Directory -Path "$private\inventory" -Force | Out-Null
    Copy-Item -LiteralPath $fixture -Destination "$private\preferences.dat" -Force
    Set-Content -LiteralPath "$private\inventory\keep.txt" -Value 'keep-inventory'
}
function Assert-Preferences([bool]$migrated) {
    $saved = Get-Content -LiteralPath $fixture -Raw | ConvertFrom-Json
    # The new app rewrites the file in its own version once it has read it.
    if ($migrated) { Wait-Until { (Get-Content -LiteralPath "$private\preferences.dat" -Raw | ConvertFrom-Json).version -gt $saved.version } 'The installed app did not read the preferences' }
    $now = Get-Content -LiteralPath "$private\preferences.dat" -Raw | ConvertFrom-Json
    foreach ($name in 'format', 'monitors', 'font_size_pt', 'theme', 'first_run_completed', 'update_check_enabled') {
        Assert ($now.$name -eq $saved.$name) "The switch changed the preference '$name'"
    }
    Assert ((Get-Content -LiteralPath "$private\inventory\keep.txt") -eq 'keep-inventory') 'The inventory folder changed'
}
# Opens Settings of the installed copy and reads its own view of the switch.
function Assert-Diagnostics([string]$startup) {
    Start-Process -FilePath $exe
    Wait-Until { [ReplaceWindow]::ClockProcess() -ne 0 -and [ReplaceWindow]::Settings([ReplaceWindow]::ClockProcess()) -ne [IntPtr]::Zero } 'Settings did not open'
    $clock = Wait-Clock $exe
    Wait-Until { $script:report = [ReplaceWindow]::Report($clock.Id); $report.Contains('Managed: no') -and $report.Contains("Startup: $startup") } "Diagnostics lack 'Managed: no' or 'Startup: $startup'"
}
function Assert-NoLauncherFiles {
    $left = @(Get-ChildItem -LiteralPath $install -Force | Where-Object { $_.Name -match 'launcher|staged-[0-9a-f]{64}|\.tmp-|^(source|template-links)\.txt$' })
    Assert (!$left) "Launcher files left: $($left.Name -join ', ')"
}
function Assert-Installed {
    Assert ((Hash $exe) -eq $newHash) 'The installed app is not the candidate'
    Assert ((Test-Path $entry) -and (Test-Path $shortcut)) 'The uninstall entry or shortcut is missing'
    Assert-NoLauncherFiles
    Assert ((Read-Handler) -eq "`"$exe`" --template `"%1`"") 'Template links do not open the installed copy'
}
# Reads the folder listing: Test-Path fails with "Access is denied" while Windows is
# still deleting the file.
function Test-Uninstaller([string]$directory) {
    [bool](Get-ChildItem -LiteralPath $directory -Force -ErrorAction SilentlyContinue | Where-Object Name -eq 'unins000.exe')
}
function Uninstall([string]$label) {
    Wait-Setup (Start-Setup $label '/CLOSEAPP' (Join-Path $install 'unins000.exe')) $label 0
    Wait-NoProcess
    Assert (!(Test-Path $entry) -and !(Test-Path $shortcut)) 'Uninstall left its entry or shortcut'
    # The uninstaller's own file goes just after its process has ended.
    Wait-Until { !(Test-Uninstaller $install) } 'Uninstall left its own program'
    $left = @(Get-ChildItem -LiteralPath $install -Force -ErrorAction SilentlyContinue)
    Assert (!$left) "Uninstall left files: $($left.Name -join ', ')"
}
function Assert-StartupRemoved {
    Assert ($null -eq (Read-Run) -and !(Read-Approved)) 'Uninstall left the owned startup entry'
    Assert (!(Test-Path $protocol)) 'Uninstall left the template link handler'
}
function Deploy-Managed([string]$startup = 'off', [bool]$running = $false) {
    Reset-Preferences
    Invoke-Launcher $centralLauncher
    $clock = Wait-Clock $exe
    Assert ((Hash $exe) -eq (Hash "$central\elevenclock-rs.data") -and (Test-Path $localLauncher) -and (Test-Path "$install\source.txt")) 'The released launcher did not deploy'
    Set-Startup $startup $localLauncher
    if (!$running) { Stop-Clock }
    Wait-Until { !(Get-Process -Name elevenclock-rs-launcher -ErrorAction SilentlyContinue) } 'The launcher is still running'
}
function Start-Portable([string]$startup) {
    Reset-Preferences
    Set-Startup $startup $portableExe
    Set-Handler "`"$portableExe`" --template `"%1`""
    Start-Process -FilePath $portableExe -ArgumentList '--startup'
    Wait-Clock $portableExe | Out-Null
}
# Runs the switch from a prepared copy and checks everything the user would notice.
function Test-Switch([string]$label, [string]$startup, [bool]$running) {
    $flag = Read-Approved
    $before = [ReplaceWindow]::ClockProcess()
    Invoke-Setup $label $replace
    Assert (Test-Log $label 'other copy replaced') "Setup did not log the finished switch: $label"
    if ($running) {
        $clock = Wait-Clock $exe
        Assert ($clock.Id -ne $before) 'The old clock is still running'
        Start-Sleep -Seconds 2
        Assert (!$clock.HasExited -and [ReplaceWindow]::Settings($clock.Id) -eq [IntPtr]::Zero) 'The installed clock opened Settings or ended'
    } else {
        Start-Sleep -Seconds 2
        Assert ([ReplaceWindow]::ClockProcess() -eq 0) 'Setup started a clock that was not running'
    }
    Assert-Installed
    if ($startup -eq 'off') { Assert ($null -eq (Read-Run)) 'Setup created a startup entry' }
    else { Assert ((Read-Run) -eq "`"$exe`" --startup") "Startup does not point to the installed copy: $(Read-Run)" }
    Assert ((Read-Approved) -eq $flag) 'The StartupApproved state changed'
    Assert-Diagnostics $(if ($startup -eq 'on') { 'app' } else { 'off' })
    Assert-Preferences $true
}
function Deny-Delete([string]$file) {
    & icacls.exe $file /deny "*${sid}:(DE)" | Out-Null; Assert ($LASTEXITCODE -eq 0) 'icacls failed'
    & icacls.exe $install /deny "*${sid}:(DC)" | Out-Null; Assert ($LASTEXITCODE -eq 0) 'icacls failed'
}
function Allow-Delete([string]$file) {
    foreach ($path in $file, $install) { if (Test-Path -LiteralPath $path) { & icacls.exe $path /remove:d "*$sid" | Out-Null } }
}
# Lets this account read its Run key, but not write to it.
function Set-RunDenied([bool]$denied) {
    $rights = [Security.AccessControl.RegistryRights]'ReadKey, ChangePermissions'
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Run', 'ReadWriteSubTree', $rights)
    try {
        $acl = $key.GetAccessControl('Access')
        $rule = New-Object Security.AccessControl.RegistryAccessRule((New-Object Security.Principal.SecurityIdentifier($sid)), 'SetValue', 'Deny')
        if ($denied) { $acl.AddAccessRule($rule) } else { $acl.RemoveAccessRuleSpecific($rule) }
        $key.SetAccessControl($acl)
    } finally { $key.Dispose() }
}
function Done([string]$name, [string]$text) { $results[$name] = "passed: $text"; Write-Host "passed $name" }
$setup = $null
try {
    $work = Join-Path ([IO.Path]::GetTempPath()) "replace-$([guid]::NewGuid().ToString('N'))"
    Expand-Archive -LiteralPath $PreviousManaged -DestinationPath "$work\share"
    $central = (Get-Item -LiteralPath "$work\share\ElevenClock-rs").FullName
    $centralLauncher = Join-Path $central 'elevenclock-rs-launcher.exe'
    $portable = "$work\my portable $([char]0x00E9)$([char]0x4E2D)"
    Expand-Archive -LiteralPath $PreviousPortable -DestinationPath $portable
    $portable = (Get-Item -LiteralPath $portable).FullName
    $portableExe = Join-Path $portable 'ElevenClock-rs\elevenclock-rs.exe'
    Set-Content -LiteralPath "$portable\ElevenClock-rs\my notes.txt" -Value 'keep-user-file'
    $centralBefore = Snapshot $central
    $portableBefore = Snapshot $portable
    $oldHash = Hash $portableExe
    if (!(Test-Path $run)) { New-Item -Path $run -Force | Out-Null }
    if (!(Test-Path $approved)) { New-Item -Path $approved -Force | Out-Null }
    New-ItemProperty -LiteralPath $run -Name 'elevenClock' -Value $legacy -PropertyType String | Out-Null

    Assert-Portable 'extraction'

    # A normal install with the flag, and the hash of the candidate.
    Reset-Preferences
    Invoke-Setup 'nothing-to-replace' $replace
    $newHash = Hash $exe
    Assert ($newHash -ne $oldHash) 'The candidate must differ from the released app'
    Assert-Installed
    Assert ($null -eq (Read-Run) -and [ReplaceWindow]::ClockProcess() -eq 0) 'Setup created a startup entry or started a clock'
    Uninstall 'uninstall-nothing-to-replace'
    Done 'noOtherCopy' 'the flag gives a normal install'

    # Managed copy: refusals change nothing.
    Deploy-Managed 'on' $true
    $clock = Wait-Clock $exe
    $before = Snapshot $install
    Invoke-Setup 'managed-no-flag' @() 1
    Invoke-Setup 'managed-close-only' '/CLOSEAPP' 1
    foreach ($label in 'managed-no-flag', 'managed-close-only') { Assert (Test-Log $label 'refused: managed copy present') "Managed refusal not logged: $label" }
    Invoke-Setup 'managed-replace-only' '/REPLACEOTHER' 1
    Assert (Test-Log 'managed-replace-only' 'refused: app still running') 'Refusal without /CLOSEAPP not logged'
    Invoke-Setup 'managed-other-folder' ($replace + "/DIR=`"$work\elsewhere`"") 7
    Assert (Test-Log 'managed-other-folder' 'refused: managed copy present') 'Refusal for another folder not logged'
    Assert (!$clock.HasExited -and (Snapshot $install) -eq $before -and !(Test-Path $entry)) 'A refused setup changed the managed copy'
    Assert ((Read-Run) -eq "`"$localLauncher`" --startup") 'A refused setup changed startup'
    Done 'managedRefusal' 'refused without /REPLACEOTHER, without /CLOSEAPP and for another folder'

    # Managed copy, startup on, running (continues from the refusals).
    Test-Switch 'managed-on-running' 'on' $true
    Invoke-Launcher $centralLauncher 3
    Assert-Installed
    Uninstall 'uninstall-managed-on'
    Assert-StartupRemoved
    foreach ($case in @(@('off', $false), @('disabled', $true), @('on', $false), @('off', $true), @('disabled', $false))) {
        $label = "managed-$($case[0])-$(if ($case[1]) { 'running' } else { 'stopped' })"
        Deploy-Managed $case[0] $case[1]
        Test-Switch $label $case[0] $case[1]
        Uninstall "uninstall-$label"
        Assert-StartupRemoved
    }
    Done 'managedSwitch' 'startup on, off and disabled in Windows, each running and not running; uninstall leaves nothing'

    # Leftovers of the launcher go; files that only look similar stay.
    Deploy-Managed
    $digest = 'a' * 64
    $owned = 'elevenclock-rs-launcher.exe.old', "elevenclock-rs.exe.staged-$digest", 'elevenclock-rs.exe.tmp-12-3fa-0',
        'elevenclock-rs-launcher.exe.tmp-12-3fa-0', 'source.txt.tmp-12-3fa-0', 'template-links.txt', "elevenclock-rs.exe.staged-$digest.tmp-12-3fa-1"
    $foreign = 'elevenclock-rs.exe.staged-notes', "elevenclock-rs.exe.staged-$($digest.ToUpperInvariant())1", 'elevenclock-rs.exe.tmp-12-3fa',
        'elevenclock-rs.exe.tmp-x-3fa-0', 'notes.txt.tmp-12-3fa-0', 'my launcher notes.txt'
    foreach ($name in $owned + $foreign) { Set-Content -LiteralPath "$install\$name" -Value 'x' }
    Invoke-Setup 'managed-leftovers' $replace
    foreach ($name in $owned) { Assert (!(Test-Path -LiteralPath "$install\$name")) "Launcher file left: $name" }
    foreach ($name in $foreign) { Assert (Test-Path -LiteralPath "$install\$name") "Unrelated file removed: $name"; Remove-Item -LiteralPath "$install\$name" }
    Uninstall 'uninstall-leftovers'
    Done 'launcherFiles' 'exact launcher names removed, similar names kept'

    # The app file cannot be replaced: the managed copy stays usable and runs again.
    Deploy-Managed 'on' $true
    Deny-Delete $exe
    try {
        $setup = Start-Setup 'managed-early-failure' $replace
        Assert ($setup.WaitForExit(240000)) 'Setup timed out: managed-early-failure'
        Assert ($setup.ExitCode -ne 0) 'Setup reported success although it could not replace the app'
    } finally { Allow-Delete $exe }
    Assert ((Hash $exe) -eq $oldHash -and (Test-Path $localLauncher) -and (Test-Path "$install\source.txt") -and !(Test-Path $entry)) 'An early failure damaged the managed copy'
    Assert ((Read-Run) -eq "`"$localLauncher`" --startup") 'An early failure changed startup'
    Wait-Clock $exe | Out-Null
    Stop-Clock
    Invoke-Launcher $localLauncher
    Wait-Clock $exe | Out-Null
    Done 'earlyFailure' 'managed copy untouched, started again and usable'

    # Another file cannot be replaced: the app itself is still the old one.
    New-Item -ItemType Directory -Path "$install\README.txt" | Out-Null
    $setup = Start-Setup 'managed-other-file-failure' $replace
    Assert ($setup.WaitForExit(240000)) 'Setup timed out: managed-other-file-failure'
    Assert ($setup.ExitCode -ne 0) 'Setup reported success although it could not replace a file'
    Remove-Item -LiteralPath "$install\README.txt"
    Assert ((Hash $exe) -eq $oldHash -and (Test-Path $localLauncher) -and (Test-Path "$install\source.txt") -and !(Test-Path $entry)) 'A failure on another file changed the managed copy'
    Assert ((Read-Run) -eq "`"$localLauncher`" --startup") 'A failure on another file changed startup'
    Wait-Clock $exe | Out-Null
    Done 'otherFileFailure' 'the old app stays and starts again'

    # The launcher cannot be removed: reported, and finished by a second run.
    Deny-Delete $localLauncher
    try {
        Invoke-Setup 'managed-incomplete' $replace 20
        Assert (Test-Log 'managed-incomplete' 'incomplete: a launcher file') 'The incomplete switch was not logged'
        Assert (Test-Log 'managed-incomplete' 'restart withheld: ') 'The withheld restart was not logged'
        Assert ((Test-Path $localLauncher) -and [ReplaceWindow]::ClockProcess() -eq 0) 'The app was started in managed mode'
        Assert ((Read-Run) -eq "`"$exe`" --startup") 'Startup still points to a launcher that refuses'
        Invoke-Setup 'incomplete-no-flag' '/CLOSEAPP' 1
    } finally { Allow-Delete $localLauncher }
    Test-Switch 'managed-incomplete-rerun' 'on' $false
    Uninstall 'uninstall-incomplete-rerun'
    Assert-StartupRemoved
    Done 'incompleteAndRerun' 'exit code 20 while the launcher stays; a rerun finishes'

    # Startup cannot be moved: the launcher stays, so detection does not report success.
    Deploy-Managed 'on' $true
    Set-RunDenied $true
    try {
        Invoke-Setup 'managed-startup-denied' $replace 20
        Assert (Test-Log 'managed-startup-denied' 'startup: could not be moved') 'The failed startup change was not logged'
        Assert (Test-Log 'managed-startup-denied' 'incomplete: startup or template links') 'The incomplete switch was not logged'
        Assert ((Test-Path $localLauncher) -and [ReplaceWindow]::ClockProcess() -eq 0) 'The launcher is gone, or the app was started in managed mode'
        Assert ((Read-Run) -eq "`"$localLauncher`" --startup") 'Startup changed although writing was denied'
    } finally { Set-RunDenied $false }
    Test-Switch 'managed-startup-denied-rerun' 'on' $false
    Uninstall 'uninstall-startup-denied-rerun'
    Assert-StartupRemoved
    Done 'startupDeniedAndRerun' 'exit code 20 and the launcher kept while startup cannot be moved; a rerun finishes'

    # Setup is killed halfway through the switch.
    Deploy-Managed 'on' $true
    Deny-Delete $localLauncher
    try {
        $setup = Start-Setup 'managed-interrupted' $replace
        Wait-Until { (Read-Run) -eq "`"$exe`" --startup" } 'Setup did not reach the switch' 90
        & "$env:SystemRoot\System32\taskkill.exe" /PID $setup.Id /T /F | Out-Null
        Assert ($setup.WaitForExit(10000)) 'Setup survived the interruption'
        Assert ((Test-Path $localLauncher) -and (Test-Path $entry)) 'The interruption came too late'
    } finally { Allow-Delete $localLauncher }
    Test-Switch 'managed-interrupted-rerun' 'on' $false
    Uninstall 'uninstall-interrupted-rerun'
    Assert-StartupRemoved
    Done 'interruptedAndRerun' 'setup killed during the switch; a rerun finishes'

    # Launchers around the switch. The share holds an update, so one that got through
    # would visibly replace the app.
    Deploy-Managed 'on' $false
    $appData = [IO.File]::ReadAllBytes("$central\elevenclock-rs.data")
    $sums = [IO.File]::ReadAllBytes("$central\SHA256SUMS.txt")
    [IO.File]::WriteAllBytes("$central\elevenclock-rs.data", $appData + [byte[]](0))
    $update = Hash "$central\elevenclock-rs.data"
    [IO.File]::WriteAllText("$central\SHA256SUMS.txt", "$($update.ToLowerInvariant())  elevenclock-rs.data`n")
    # 1. One that is updating holds the instance mutex: setup waits for it.
    $mutex = New-Object Threading.Mutex($false, $mutexName)
    $busy = $null
    try {
        $before = Snapshot $install
        $setup = Start-Setup 'managed-launcher-race' $replace
        Start-Sleep -Seconds 6
        Assert (!$setup.HasExited -and (Snapshot $install) -eq $before) 'Setup did not wait for a launcher that is updating'
        # 2. The local launcher is still in use after that: setup keeps waiting.
        $busy = [IO.File]::Open($localLauncher, 'Open', 'Read', 'Read')
        $mutex.Dispose()
        $claimed = $false
        Wait-Until {
            $probe = New-Object Threading.Mutex($false, $mutexName, [ref]$claimed)
            $probe.Dispose()
            !$claimed
        } 'Setup did not claim the app'
        # Launchers that start now may stage the update but not install it.
        Invoke-Launcher $centralLauncher
        Invoke-Launcher $localLauncher
        Assert (Test-Path "$install\elevenclock-rs.exe.staged-$($update.ToLowerInvariant())") 'The launcher did not get far enough for this test'
        Assert (!$setup.HasExited -and (Hash $exe) -eq $oldHash) 'A launcher replaced the app, or setup did not wait for the local launcher'
        Deny-Delete $localLauncher
    } finally {
        $mutex.Dispose()
        if ($busy) { $busy.Dispose() }
    }
    # 3. The new files are in place and the launcher is about to go.
    try {
        Wait-Until { (Read-Run) -eq "`"$exe`" --startup" } 'Setup did not reach the switch' 90
        Invoke-Launcher $centralLauncher 3
        Invoke-Launcher $localLauncher 3
        Assert (!$setup.HasExited -and (Hash $exe) -eq $newHash) 'A launcher changed the new app'
    } finally { Allow-Delete $localLauncher }
    Wait-Setup $setup 'managed-launcher-race' 0
    Assert-Installed
    Invoke-Launcher $centralLauncher 3
    Assert-Installed
    # 4. A local launcher that does not end: nothing changes.
    Uninstall 'uninstall-launcher-race'
    Deploy-Managed 'on' $true
    $before = Hash $exe
    $busy = [IO.File]::Open($localLauncher, 'Open', 'Read', 'Read')
    try {
        Invoke-Setup 'managed-launcher-busy' $replace 7
        Assert (Test-Log 'managed-launcher-busy' 'timed out: the local launcher') 'The busy launcher was not logged'
        Assert ((Hash $exe) -eq $before -and !(Test-Path $entry) -and (Read-Run) -eq "`"$localLauncher`" --startup") 'Setup changed files while the launcher was busy'
    } finally { $busy.Dispose() }
    Wait-Clock $exe | Out-Null
    Test-Switch 'managed-launcher-busy-rerun' 'on' $true
    Uninstall 'uninstall-launcher-busy-rerun'
    Assert-StartupRemoved
    [IO.File]::WriteAllBytes("$central\elevenclock-rs.data", $appData)
    [IO.File]::WriteAllBytes("$central\SHA256SUMS.txt", $sums)
    Done 'launcherRace' 'launchers before, during and after the file changes neither replace the app nor come back'

    # Portable copy without the flag: as before.
    Start-Portable 'on'
    Assert-Portable 'starting it'
    $flag = Read-Approved
    Invoke-Setup 'portable-no-flag' '/CLOSEAPP'
    Wait-Clock $portableExe | Out-Null
    Assert ((Read-Run) -eq "`"$portableExe`" --startup" -and (Read-Approved) -eq $flag) 'Setup without the flag changed portable startup'
    Assert ((Read-Handler) -eq "`"$portableExe`" --template `"%1`"") 'Setup without the flag changed portable template links'
    Stop-Clock
    Uninstall 'uninstall-portable-no-flag'
    Assert-Portable 'portable-no-flag'
    Done 'portableWithoutFlag' 'same portable copy started again, its registrations kept'

    # Setup fails after closing the portable copy: that same copy starts again.
    Start-Portable 'on'
    New-Item -ItemType Directory -Path $exe -Force | Out-Null
    $setup = Start-Setup 'portable-failure' $replace
    Assert ($setup.WaitForExit(240000) -and $setup.ExitCode -ne 0) 'Setup reported success although it could not install the app'
    Wait-Clock $portableExe | Out-Null
    Assert ((Read-Run) -eq "`"$portableExe`" --startup" -and (Read-Handler) -eq "`"$portableExe`" --template `"%1`"") 'A failed setup moved the registrations'
    Stop-Clock
    Remove-Item -LiteralPath $exe
    Done 'portableFailure' 'the same portable copy started again, registrations kept'

    foreach ($case in @(@('on', $true), @('off', $true), @('disabled', $true), @('on', $false), @('off', $false), @('disabled', $false))) {
        $label = "portable-$($case[0])-$(if ($case[1]) { 'running' } else { 'stopped' })"
        Start-Portable $case[0]
        if (!$case[1]) { Stop-Clock }
        Test-Switch $label $case[0] $case[1]
        Uninstall "uninstall-$label"
        Assert-StartupRemoved
        Assert-Portable $label
    }
    Done 'portableSwitch' 'startup on, off and disabled in Windows, running and not running, from a path with spaces and non-ASCII characters'

    # Values this project does not write stay exactly as they are.
    $index = 0
    foreach ($command in 'unrecognised-command', "$portableExe --startup", "`"$portableExe`"", "`"$portableExe`" --startup --more",
        "`"$portable\other.exe`" --startup", "`"$centralLauncher`" --startup", '"elevenclock-rs.exe" --startup', "`"$portableExe`" --template `"%1`"") {
        $index++
        Set-Startup 'disabled' 'x'
        Set-ItemProperty -LiteralPath $run -Name $value -Value $command
        $handler = "`"$portable\other.exe`" --template `"%1`""
        Set-Handler $handler
        $flag = Read-Approved
        Invoke-Setup "unrecognised-$index" $replace
        Assert ((Read-Run) -eq $command -and (Read-Approved) -eq $flag) "An unrecognised startup value was changed: $command"
        Assert ((Read-Handler) -eq $handler) 'Another program''s template link handler was changed'
    }
    Set-Startup 'off'
    Set-Handler "`"$portableExe`" --template `"%1`"" 'Another program'
    Invoke-Setup 'unrecognised-description' $replace
    Assert ((Read-Handler) -eq "`"$portableExe`" --template `"%1`"") 'A handler with another description was changed'
    Remove-Item -LiteralPath $protocol -Recurse
    Uninstall 'uninstall-unrecognised'
    Done 'unrecognisedValues' "$index startup values and two template handlers left alone"

    Assert-Portable 'all cases'
    Assert (((Snapshot $central) -replace '\|\d+\|', '|') -eq ($centralBefore -replace '\|\d+\|', '|')) 'The central share changed'
    Assert ((Read-Run 'elevenClock') -eq $legacy) 'The original ElevenClock startup entry changed'
    Done 'untouched' 'portable folder, central share and the original ElevenClock entry'
    $results.status = 'passed'
} finally {
    if ($setup -and !$setup.HasExited) { & "$env:SystemRoot\System32\taskkill.exe" /PID $setup.Id /T /F | Out-Null }
    Get-Process -Name elevenclock-rs,elevenclock-rs-launcher -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    if (Test-Path "$private\logs") { Copy-Item -LiteralPath "$private\logs" -Destination "$evidence\app-logs" -Recurse -Force -ErrorAction SilentlyContinue }
    if (Test-Path $install) { Get-ChildItem -LiteralPath $install -Force | Out-String | Set-Content -LiteralPath "$evidence\install-folder.txt" }
    foreach ($name in $value, 'elevenClock') { Remove-ItemProperty -LiteralPath $run -Name $name -ErrorAction SilentlyContinue }
    Remove-ItemProperty -LiteralPath $approved -Name $value -ErrorAction SilentlyContinue
    $results | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath "$evidence/results.json" -Encoding UTF8
}
