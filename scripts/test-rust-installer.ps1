# Development harness for an explicitly disposable Windows account. Never shipped.
# This writes real HKCU startup values and installs/uninstalls the product.
param(
    [string]$PackageDirectory = 'dist/candidate',
    [string]$OutputDirectory = 'native-evidence/packaging',
    [string]$PreviousInstaller = '',
    [switch]$DisposableAccount
)
$ErrorActionPreference = 'Stop'
if (!$DisposableAccount) { throw 'Use only in a disposable account, with -DisposableAccount' }
$packageRoot = (Resolve-Path -LiteralPath $PackageDirectory).Path
$package = Get-Content -LiteralPath "$packageRoot/package.json" -Raw | ConvertFrom-Json
$installer = Join-Path $packageRoot "$($package.name)-setup.exe"
$install = Join-Path $env:LOCALAPPDATA 'Programs/ElevenClock-rs'
$private = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'ElevenClock-rs.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approved = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$value = 'ElevenClockRust'
$entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{97911B67-52D7-4D9B-B833-29303BC540A7}_is1'
. (Join-Path $PSScriptRoot 'rust-settings-ui.ps1')
function Assert($condition, [string]$message) { if (!$condition) { throw $message } }
function Read-Run([string]$name) { (Get-ItemProperty -LiteralPath $run -Name $name -ErrorAction SilentlyContinue).$name }
Assert (!(Test-Path $install) -and !(Test-Path $private) -and !(Test-Path $shortcut)) 'Account already has an installation or private data'
Assert (!(Get-Process -Name elevenclock-rs,ElevenClock -ErrorAction SilentlyContinue)) 'Exit all Rust and legacy overlay apps before testing'
Assert ($null -eq (Read-Run $value) -and $null -eq (Read-Run 'elevenClock')) 'Account already owns startup registration'
Assert ($null -eq (Get-ItemProperty -LiteralPath $approved -Name $value -ErrorAction SilentlyContinue)) 'Account already owns StartupApproved state'
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
$evidence = (Resolve-Path -LiteralPath $OutputDirectory).Path
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$results = [ordered]@{
    os = [Environment]::OSVersion.Version.ToString()
    artifact = $package.name
    # WindowsIdentity.Groups omits deny-only SIDs, so an administrator running with
    # a UAC-filtered token would look like a standard user there; whoami lists both.
    administratorGroup = [bool]@(whoami /groups /fo csv | ConvertFrom-Csv | Where-Object { $_.SID -eq 'S-1-5-32-544' }).Count
    elevated = ([Security.Principal.WindowsPrincipal]::new($identity)).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    cleanRuntimeMachine = $false  # Hosted images have developer runtimes installed.
    previousReleaseRollback = 'not run: no earlier installer supplied'
    status = 'failed or interrupted; inspect installer logs'
}
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class PackageWindow {
  delegate bool Callback(IntPtr window, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int max);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr window, uint msg, IntPtr w, IntPtr l);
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

  // The hidden host window of a running clock (HOST_CLASS in instance.rs).
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string className, string title);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint msg, IntPtr w, IntPtr l);
  public static int ClockProcess() {
    uint pid = 0;
    IntPtr host = FindWindow("ElevenClock-rs.Runtime.Host", null);
    if (host != IntPtr.Zero) GetWindowThreadProcessId(host, out pid);
    return (int)pid;
  }
  public static bool CloseClock() {
    return PostMessage(FindWindow("ElevenClock-rs.Runtime.Host", null), 0x10, IntPtr.Zero, IntPtr.Zero);
  }

  // A suspended process stands in for an app that does not respond.
  [DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr process);
  [DllImport("ntdll.dll")] public static extern int NtResumeProcess(IntPtr process);

  // Drives the visible windows of Setup and Uninstall: finds a control by its text.
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Callback callback, IntPtr data);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr window);
  [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr window);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window, uint kind);
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr window);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int max);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr window, uint msg, IntPtr w, StringBuilder l, uint flags, uint milliseconds, out IntPtr result);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr window, uint msg, IntPtr w, IntPtr l, uint flags, uint milliseconds, out IntPtr result);
  static string Title(IntPtr window) {
    var title = new StringBuilder(256); GetWindowText(window, title, 256);
    return title.ToString();
  }
  static bool IsSetup(IntPtr window) {
    return IsWindowVisible(window) && (Title(window).Contains("Setup") || Title(window).Contains("Uninstall"));
  }
  static string Caption(IntPtr control) {
    IntPtr ignored;
    var buffer = new StringBuilder(4096);
    SendMessageTimeout(control, 0x0D, (IntPtr)4096, buffer, 2, 1000, out ignored); // WM_GETTEXT
    return buffer.ToString().Replace("&", "");
  }
  static IntPtr SetupControl(string text, bool exact) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((window, data) => {
      if (!IsSetup(window) || !IsWindowEnabled(window)) return true;
      EnumChildWindows(window, (child, more) => {
        if (!IsWindowVisible(child) || !IsWindowEnabled(child)) return true;
        var caption = Caption(child);
        if (exact ? caption == text : caption.Contains(text)) found = child;
        return found == IntPtr.Zero;
      }, IntPtr.Zero);
      return found == IntPtr.Zero;
    }, IntPtr.Zero);
    return found;
  }
  public static bool Shows(string text) { return SetupControl(text, false) != IntPtr.Zero; }
  public static bool CanPress(string caption) { return SetupControl(caption, true) != IntPtr.Zero; }
  public static bool Press(string caption) {
    IntPtr button = SetupControl(caption, true), ignored;
    if (button == IntPtr.Zero) return false;
    var kind = new StringBuilder(256); GetClassName(button, kind, 256);
    // Bounded: pressing Install only returns after a prompt it shows is answered.
    if (kind.ToString().Contains("Radio")) {
      // Selects it as a real click does. BM_CLICK needs an active window.
      SetForegroundWindow(GetAncestor(button, 2));
      SendMessageTimeout(button, 0xF5, IntPtr.Zero, IntPtr.Zero, 0, 2000, out ignored);
    } else {
      // WM_COMMAND, BN_CLICKED. Setup's buttons have their window handle as ID; only
      // its low word belongs here, the high word is the notification code (0).
      SendMessageTimeout(GetParent(button), 0x111, (IntPtr)(GetDlgCtrlID(button) & 0xFFFF), button, 0, 2000, out ignored);
    }
    return true;
  }
  // What Setup and Uninstall show now, for a failure message.
  public static string Describe() {
    var text = new StringBuilder("foreground: '" + Title(GetForegroundWindow()) + "'");
    EnumWindows((window, data) => {
      if (!IsSetup(window)) return true;
      text.Append("\nwindow '" + Title(window) + "'" + (IsWindowEnabled(window) ? "" : " (disabled)"));
      EnumChildWindows(window, (child, more) => {
        if (!IsWindowVisible(child)) return true;
        var name = new StringBuilder(256); GetClassName(child, name, 256);
        var caption = Caption(child).Replace("\r", " ").Replace("\n", " ");
        if (caption.Length > 120) caption = caption.Substring(0, 120) + "...";
        IntPtr state = IntPtr.Zero;
        if (name.ToString().Contains("Radio")) SendMessageTimeout(child, 0xF0, IntPtr.Zero, IntPtr.Zero, 2, 1000, out state); // BM_GETCHECK
        if (caption != "") text.Append("\n  " + name + " '" + caption + "'" + (IsWindowEnabled(child) ? "" : " (disabled)") + (state != IntPtr.Zero ? " (selected)" : ""));
        return true;
      }, IntPtr.Zero);
      return true;
    }, IntPtr.Zero);
    return text.ToString();
  }
}
'@
# Runs a command as the same user on the same desktop, but at medium integrity, as an
# unelevated start would. The harness itself is elevated on a hosted runner.
Add-Type @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
public static class Integrity {
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct StartupInfo {
    public int Size; public string Reserved, Desktop, Title;
    public int X, Y, XSize, YSize, XChars, YChars, Fill, Flags; public short Show, Reserved2;
    public IntPtr Reserved3, Input, Output, Error;
  }
  [StructLayout(LayoutKind.Sequential)] struct ProcessInfo { public IntPtr Process, Thread; public int Pid, Tid; }
  [StructLayout(LayoutKind.Sequential)] struct Label { public IntPtr Sid; public int Attributes; }
  [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
  [DllImport("kernel32.dll", SetLastError=true)] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
  [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr memory);
  [DllImport("kernel32.dll")] static extern uint ResumeThread(IntPtr thread);
  [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);
  [DllImport("kernel32.dll", SetLastError=true)] static extern bool GetExitCodeProcess(IntPtr process, out int code);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool DuplicateTokenEx(IntPtr token, uint access, IntPtr attributes, int level, int type, out IntPtr copy);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool SetTokenInformation(IntPtr token, int kind, ref Label value, int length);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool GetTokenInformation(IntPtr token, int kind, IntPtr value, int length, out int needed);
  [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthority(IntPtr sid, uint index);
  [DllImport("advapi32.dll", SetLastError=true, CharSet=CharSet.Unicode)] static extern bool ConvertStringSidToSid(string text, out IntPtr sid);
  [DllImport("advapi32.dll", SetLastError=true, CharSet=CharSet.Unicode)] static extern bool CreateProcessWithTokenW(IntPtr token, uint logon, string app, StringBuilder command, uint flags, IntPtr environment, string folder, ref StartupInfo startup, out ProcessInfo info);
  static void Check(bool ok, string call) {
    int error = Marshal.GetLastWin32Error();
    if (!ok) throw new Win32Exception(error, call + ": " + new Win32Exception(error).Message);
  }
  // 8192 is medium, 12288 is high.
  public static int Level(int pid) {
    IntPtr process = OpenProcess(0x1000, false, pid), token; // PROCESS_QUERY_LIMITED_INFORMATION
    Check(process != IntPtr.Zero, "OpenProcess");
    try {
      Check(OpenProcessToken(process, 8, out token), "OpenProcessToken"); // TOKEN_QUERY
      IntPtr buffer = Marshal.AllocHGlobal(256);
      try {
        int needed;
        Check(GetTokenInformation(token, 25, buffer, 256, out needed), "GetTokenInformation"); // TokenIntegrityLevel
        return Marshal.ReadInt32(GetSidSubAuthority(Marshal.ReadIntPtr(buffer), 0));
      } finally { Marshal.FreeHGlobal(buffer); CloseHandle(token); }
    } finally { CloseHandle(process); }
  }
  // Returns the exit code; level is what the new process really has.
  public static int RunMedium(string command, string folder, uint milliseconds, out int level) {
    IntPtr token, copy, sid;
    Check(OpenProcessToken(GetCurrentProcess(), 0xF01FF, out token), "OpenProcessToken");
    Check(DuplicateTokenEx(token, 0xF01FF, IntPtr.Zero, 2, 1, out copy), "DuplicateTokenEx");
    CloseHandle(token);
    Check(ConvertStringSidToSid("S-1-16-8192", out sid), "ConvertStringSidToSid");
    try {
      var label = new Label { Sid = sid, Attributes = 0x20 }; // SE_GROUP_INTEGRITY
      Check(SetTokenInformation(copy, 25, ref label, Marshal.SizeOf(typeof(Label)) + 12), "SetTokenInformation");
      var startup = new StartupInfo { Desktop = "winsta0\\default" };
      startup.Size = Marshal.SizeOf(typeof(StartupInfo));
      ProcessInfo info;
      // Suspended, so the level is read before a short process ends.
      Check(CreateProcessWithTokenW(copy, 0, null, new StringBuilder(command), 4, IntPtr.Zero, folder, ref startup, out info), "CreateProcessWithTokenW");
      try {
        level = Level(info.Pid);
        ResumeThread(info.Thread);
        if (WaitForSingleObject(info.Process, milliseconds) != 0) throw new TimeoutException("Medium process did not end: " + command);
        int code;
        Check(GetExitCodeProcess(info.Process, out code), "GetExitCodeProcess");
        return code;
      } finally { CloseHandle(info.Thread); CloseHandle(info.Process); }
    } finally { LocalFree(sid); CloseHandle(copy); }
  }
}
'@
# A separate program, so it can run at another integrity level than the harness.
$postCloseSource = @'
using System;
using System.Runtime.InteropServices;
public static class PostClose {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string className, string title);
  [DllImport("user32.dll", SetLastError=true)] static extern bool PostMessage(IntPtr window, uint msg, IntPtr w, IntPtr l);
  // 0 if WM_CLOSE was accepted, else the Windows error; -1 without a clock.
  public static int Main() {
    IntPtr host = FindWindow("ElevenClock-rs.Runtime.Host", null);
    if (host == IntPtr.Zero) return -1;
    return PostMessage(host, 0x10, IntPtr.Zero, IntPtr.Zero) ? 0 : Marshal.GetLastWin32Error();
  }
}
'@
function Run-Setup([string]$file, [string]$label, [string[]]$extra = @()) {
    $arguments = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$evidence/$label.log`"") + $extra
    $p = Start-Process -FilePath $file -ArgumentList $arguments -PassThru
    # Not Start-Process -Wait: that also waits for the clock setup starts again.
    Assert ($p.WaitForExit(120000)) "Installer timed out: $label"
    $p.ExitCode
}
function Invoke-Setup([string]$file, [string]$label, [string]$directory = '', [string[]]$extra = @()) {
    if ($directory) { $extra += "/DIR=`"$directory`"" }
    $code = Run-Setup $file $label $extra
    Assert ($code -eq 0) "Installer failed: $label ($code)"
}
# Reads the folder listing: Test-Path fails with "Access is denied" while Windows is
# still deleting the file.
function Test-Uninstaller([string]$directory) {
    [bool](Get-ChildItem -LiteralPath $directory -Force -ErrorAction SilentlyContinue | Where-Object Name -eq 'unins000.exe')
}
function Uninstall([string]$directory, [string]$label, [string[]]$extra = @()) {
    Invoke-Setup (Join-Path $directory 'unins000.exe') $label -extra $extra
    Assert (!(Test-Path (Join-Path $directory 'elevenclock-rs.exe'))) 'Uninstall left the executable'
    Assert (!(Test-Path $shortcut)) 'Uninstall left the Start menu shortcut'
    # The uninstaller deletes itself just after this process returns. A setup started
    # before that would name its own uninstaller unins001.exe.
    Wait-Until { !(Test-Uninstaller $directory) } 'Uninstall left its own executable'
}
function Wait-App {
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        $apps = @(Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | Where-Object { [PackageWindow]::Settings($_.Id) -ne [IntPtr]::Zero })
        if ($apps.Count -eq 1) { return $apps[0] }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    throw 'Interactive launch did not open one Settings window'
}
function Exit-App($app) {
    $window = [PackageWindow]::Settings($app.Id)
    Assert ($window -ne [IntPtr]::Zero) 'No Settings window for Exit'
    # An earlier release still has the dialog, whose Exit button is control 1003.
    if ([SettingsUi]::GetDlgItem($window, 1003) -ne [IntPtr]::Zero) { [PackageWindow]::SendMessage($window, 0x111, [IntPtr]1003, [IntPtr]::Zero) | Out-Null }
    else {
        Start-Sleep -Milliseconds 700
        Click-Element $window 'Exit ElevenClock-rs'
    }
    Assert ($app.WaitForExit(20000)) 'App did not exit through Settings'
}
function Test-Log([string]$label, [string]$text) { [bool](Select-String -LiteralPath "$evidence/$label.log" -SimpleMatch $text -Quiet) }
function Wait-Until([scriptblock]$condition, [string]$message, [int]$seconds = 20) {
    $deadline = [DateTime]::UtcNow.AddSeconds($seconds)
    while (!(& $condition)) {
        Assert ([DateTime]::UtcNow -lt $deadline) $message
        Start-Sleep -Milliseconds 100
    }
}
function Wait-Clock([string]$path) {
    Wait-Until { [PackageWindow]::ClockProcess() -ne 0 } 'The clock is not running'
    $clock = Get-Process -Id ([PackageWindow]::ClockProcess())
    Assert ($clock.Path -eq (Get-Item -LiteralPath $path).FullName) "The wrong copy is running: $($clock.Path)"
    $clock
}
function Start-Clock([string]$path) {
    Start-Process -FilePath $path -ArgumentList '--startup'
    Wait-Clock $path
}
function Assert-SameClock($clock, [string]$message) {
    Assert (!$clock.HasExited -and [PackageWindow]::ClockProcess() -eq $clock.Id) $message
}
function Assert-Restarted($clock, [string]$path) {
    Assert ($clock.WaitForExit(1000)) 'Setup did not close the clock'
    $new = Wait-Clock $path
    Assert ($new.Id -ne $clock.Id) 'The clock was not started again'
    Start-Sleep -Seconds 2
    Assert (!$new.HasExited -and [PackageWindow]::Settings($new.Id) -eq [IntPtr]::Zero) 'The restarted clock opened Settings or ended'
    $new
}
function Assert-NoClock([string]$message) {
    Start-Sleep -Seconds 2
    Assert (!(Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue)) $message
}
function Stop-Clock($clock) {
    Assert ([PackageWindow]::CloseClock()) 'No clock to close'
    Assert ($clock.WaitForExit(20000)) 'The clock did not exit on WM_CLOSE'
    Wait-Until { !(Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue) } 'The discovery helper outlived the clock'
}
# Interactive runs. The pages are recognised by a text only they show (Default.isl
# and the prompts in ElevenClock-rs.iss). Setup removes the arrow that Default.isl
# has in "Next >".
$PageText = @{
    License = 'You must accept the terms of this agreement'
    Information = 'When you are ready to continue with Setup, click Next.'
    Ready = 'Setup is now ready to begin installing'
    Refused = 'ElevenClock-rs is still running'
    Finished = 'Completing the ElevenClock-rs Setup Wizard'
    ConfirmUninstall = 'Are you sure you want to completely remove'
    ClosePrompt = 'Close it now?'
    Uninstalled = 'was successfully removed from your computer'
}
$interactive = $null
function Write-Step([string]$text) { Add-Content -LiteralPath "$evidence/interactive-steps.log" -Value "$([DateTime]::UtcNow.ToString('HH:mm:ss.fff')) $text" }
function Press-Setup([string]$caption) {
    Write-Step "press '$caption': $([PackageWindow]::Press($caption))"
}
# Acts only while $onPage shows and repeats until $done holds, so a lost press is
# tried again and none can land on another page.
function Step-Setup([string]$onPage, [scriptblock]$act, [scriptblock]$done, [int]$seconds = 20) {
    $deadline = [DateTime]::UtcNow.AddSeconds($seconds)
    while (!(& $done)) {
        if ([DateTime]::UtcNow -ge $deadline) {
            $shown = [PackageWindow]::Describe()
            Write-Step "gave up on '$onPage'`n$shown"
            throw "Interactive step did not finish on page '$onPage': {$done}`n$shown"
        }
        if ([PackageWindow]::Shows($onPage)) { & $act }
        Start-Sleep -Milliseconds 200
    }
    Write-Step "done with '$onPage'"
}
function Start-Interactive([string]$file, [string]$label) {
    Write-Step "start $label"
    $script:interactive = Start-Process -FilePath $file -ArgumentList '/SP-', '/NORESTART', "/LOG=`"$evidence/$label.log`"" -PassThru
}
function Assert-InteractiveExit([int]$expected, [string]$label) {
    Assert ($interactive.WaitForExit(1000)) "Interactive run did not end: $label"
    Assert ($interactive.ExitCode -eq $expected) "Unexpected exit code for ${label}: $($interactive.ExitCode)"
}
# Goes through the wizard up to the question about the running clock.
function Start-Wizard([string]$label) {
    Start-Interactive $installer $label
    # "I do not accept" is the default, and Next stays disabled until that changes.
    Step-Setup $PageText.License {
        if ([PackageWindow]::CanPress('Next')) { Press-Setup 'Next' }
        else { Press-Setup 'I accept the agreement' }
    } { [PackageWindow]::Shows($PageText.Information) }
    Step-Setup $PageText.Information { Press-Setup 'Next' } { [PackageWindow]::Shows($PageText.Ready) }
    Assert ([PackageWindow]::ClockProcess() -ne 0) 'The clock was closed before the last wizard step'
    Step-Setup $PageText.Ready { Press-Setup 'Install' } { [PackageWindow]::Shows($PageText.ClosePrompt) }
}
# Path, time and hash of everything in the installation folder.
function Get-InstalledFiles {
    @(Get-ChildItem -LiteralPath $install -Recurse -File | ForEach-Object {
        "$($_.FullName) $($_.LastWriteTimeUtc.Ticks) $((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash)"
    }) -join "`n"
}
# Closes a wizard or clock that a failed case left open. Every one is ours: the harness
# starts without any. A wizard is a loader plus a child process.
function Close-Leftovers {
    if ($interactive -and !$interactive.HasExited) { & "$env:SystemRoot/System32/taskkill.exe" /PID $interactive.Id /T /F | Out-Null }
    Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue
}
# Independent cases: each prepares its own start, so one failure does not hide the
# next. The run still fails at the end.
$failures = @()
function Invoke-Case([string]$caseName, [string]$passed, [scriptblock]$body) {
    try {
        & $body
        $results[$caseName] = "passed: $passed"
    } catch {
        $results[$caseName] = "FAILED: $_"
        $script:failures += "${caseName}: $_`n$($_.ScriptStackTrace)"
    } finally { Close-Leftovers }
    Write-Host "Case ${caseName}: $($results[$caseName])"
}
# The candidate installed, and no clock running.
function Reset-Candidate([string]$label) {
    Invoke-Setup $installer "prepare-$label"
    Assert ((Get-FileHash $exe -Algorithm SHA256).Hash -eq $installedHash) 'Preparation did not install the candidate'
}
try {
    # Verify every downloaded artifact before any installation/launch.
    foreach ($line in Get-Content "$packageRoot/SHA256SUMS.txt") {
        $hash, $relative = $line -split '  ', 2
        Assert ((Get-FileHash -LiteralPath (Join-Path $packageRoot $relative) -Algorithm SHA256).Hash.ToLowerInvariant() -eq $hash) "Checksum mismatch: $relative"
    }
    $results.checksums = 'passed'
    New-Item -Path $run -Force | Out-Null
    New-Item -Path $approved -Force | Out-Null
    New-ItemProperty -Path $run -Name 'elevenClock' -Value 'legacy-sentinel-do-not-launch' -PropertyType String | Out-Null
    Invoke-Setup $installer 'install'
    $exe = Join-Path $install 'elevenclock-rs.exe'
    Assert (Test-Path $exe) 'Default per-user executable missing'
    Assert ((Get-ItemProperty -LiteralPath $entry).DisplayVersion -eq $package.version) 'The uninstall entry does not report the candidate version'
    Assert ([version](Get-Item -LiteralPath $exe).VersionInfo.FileVersion -ge [version]$package.version) 'The deployment file-version check does not detect the candidate'
    $results.detection = 'passed: HKCU uninstall entry and file version'
    Assert ($null -eq (Read-Run $value)) 'Installer enabled startup'
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    Assert ($link.TargetPath -eq $exe -and !$link.Arguments) 'Wrong Start menu target or arguments'
    Start-Process -FilePath $shortcut
    $app = Wait-App
    Exit-App $app
    $results.startMenuLaunch = 'passed: Settings opens and Exit completes'
    # Exercise the existing complete real Settings/Support/startup journey.
    & "$PSScriptRoot/test-rust-settings.ps1" -Executable $exe -OutputDirectory "$evidence/settings"
    $results.settingsSupportJourney = 'passed'
    $installedHash = (Get-FileHash $exe -Algorithm SHA256).Hash
    New-Item -ItemType Directory -Path $private -Force | Out-Null
    $sentinel = Join-Path $private 'packaging-preserve-sentinel.txt'
    Set-Content $sentinel 'keep-private-data'
    $unowned = Join-Path $install 'unowned-sentinel.txt'
    Set-Content $unowned 'keep-unowned-file'
    Invoke-Setup $installer 'reinstall'
    Assert ((Get-FileHash $exe -Algorithm SHA256).Hash -eq $installedHash) 'Reinstall changed the candidate'
    $results.reinstall = 'passed (same candidate; not version-update evidence)'
    # Only the installed executable owns the registration deleted on uninstall.
    Set-ItemProperty $run $value ('"' + $exe + '" --startup')
    New-ItemProperty $approved $value -PropertyType Binary -Value ([byte[]](3,0,0,0,0,0,0,0,0,0,0,0)) -Force | Out-Null
    $protocol = 'HKCU:\Software\Classes\elevenclock'
    $protocolCommand = $protocol + '\shell\open\command'
    Assert ((Get-Item -LiteralPath $protocolCommand).GetValue('') -eq ('"' + $exe + '" --template "%1"')) 'Installer template registration missing'
    New-ItemProperty -LiteralPath $protocol -Name 'HarnessNeighbor' -Value 'keep-root-value' -PropertyType String -Force | Out-Null
    New-ItemProperty -LiteralPath $protocolCommand -Name 'HarnessNeighbor' -Value 'keep-command-value' -PropertyType String -Force | Out-Null
    $neighborVerb = $protocol + '\shell\harness-neighbor\command'
    New-Item -Path $neighborVerb -Force | Out-Null
    Set-Item -LiteralPath $neighborVerb -Value 'keep-other-verb'
    Uninstall $install 'uninstall-owned'
    Assert (!(Test-Path -LiteralPath $entry)) 'Uninstall left the deployment detection entry'
    Assert ($null -eq (Get-Item -LiteralPath $protocolCommand).GetValue('', $null)) 'Owned template command survived uninstall'
    Assert ($null -eq (Get-Item -LiteralPath $protocol).GetValue('URL Protocol', $null)) 'Owned URL Protocol marker survived uninstall'
    Assert ((Get-Item -LiteralPath $protocol).GetValue('HarnessNeighbor') -eq 'keep-root-value') 'Unrelated protocol root value removed'
    Assert ((Get-Item -LiteralPath $protocolCommand).GetValue('HarnessNeighbor') -eq 'keep-command-value') 'Unrelated protocol command value removed'
    Assert ((Get-Item -LiteralPath $neighborVerb).GetValue('') -eq 'keep-other-verb') 'Unrelated protocol verb removed'
    Assert ($null -eq (Read-Run $value)) 'Owned startup value survived uninstall'
    Assert ($null -eq (Get-ItemProperty $approved -Name $value -ErrorAction SilentlyContinue)) 'Owned approval survived uninstall'
    Assert ((Get-Content $sentinel) -eq 'keep-private-data') 'Private data removed'
    Assert ((Get-Content $unowned) -eq 'keep-unowned-file') 'Unowned installation file removed'
    Assert ((Read-Run 'elevenClock') -eq 'legacy-sentinel-do-not-launch') 'Legacy startup changed'
    $results.uninstallOwnership = 'passed: private/unowned files and legacy startup preserved'
    # Quoted non-ASCII path plus portable startup ownership and its Windows flag.
    $testSuffix = [char]0x00E9
    $spacedInstall = Join-Path $env:LOCALAPPDATA "Programs/ElevenClock-rs test $testSuffix"
    Invoke-Setup $installer 'install-unicode' $spacedInstall
    $portable = Join-Path $packageRoot "portable smoke $testSuffix"
    Expand-Archive -LiteralPath "$packageRoot/$($package.name)-portable.zip" -DestinationPath $portable
    $portableExe = Join-Path $portable 'ElevenClock-rs/elevenclock-rs.exe'
    Assert (Test-Path $portableExe) 'Portable ZIP does not extract into one ElevenClock-rs folder'
    Assert (@(Get-ChildItem -LiteralPath $portable).Count -eq 1) 'Portable ZIP spilled files outside its folder'
    Set-ItemProperty $run $value ('"' + $portableExe + '" --startup')
    New-ItemProperty $approved $value -PropertyType Binary -Value ([byte[]](3,0,0,0,0,0,0,0,0,0,0,0)) -Force | Out-Null
    Uninstall $spacedInstall 'uninstall-portable-owner'
    Assert ((Read-Run $value) -eq ('"' + $portableExe + '" --startup')) 'Portable startup was removed'
    Assert ($null -ne (Get-ItemProperty $approved -Name $value -ErrorAction SilentlyContinue)) 'Portable approval flag removed'
    Remove-ItemProperty $run $value
    Remove-ItemProperty $approved $value
    Start-Process -FilePath $portableExe
    $app = Wait-App
    Exit-App $app
    $quiet = Start-Process -FilePath $portableExe -ArgumentList '--startup' -PassThru
    Start-Sleep -Seconds 3
    Assert (!$quiet.HasExited -and [PackageWindow]::Settings($quiet.Id) -eq [IntPtr]::Zero) 'Startup launch opened Settings or failed'
    Start-Process -FilePath $portableExe
    $app = Wait-App
    Exit-App $app
    $results.portableAndQuietLaunch = 'passed (marker launch; actual Windows logon not tested)'
    $results.quotedUnicodePath = 'passed'
    Invoke-Setup $installer 'install-malformed-startup'
    Set-ItemProperty $run $value 'unrecognised-command'
    New-ItemProperty $approved $value -PropertyType Binary -Value ([byte[]](3,0,0,0,0,0,0,0,0,0,0,0)) -Force | Out-Null
    Uninstall $install 'uninstall-malformed-startup'
    Assert ((Read-Run $value) -eq 'unrecognised-command') 'Malformed startup value was removed'
    Assert ($null -ne (Get-ItemProperty $approved -Name $value -ErrorAction SilentlyContinue)) 'Unowned approval flag removed'
    Remove-ItemProperty $run $value
    Remove-ItemProperty $approved $value
    $results.malformedStartupOwnership = 'passed'
    # Setup and uninstall while the clock runs (/CLOSEAPP and the prompts).
    Invoke-Case 'closeAndRestart' 'refused without /CLOSEAPP; closed and restarted with it; not started when it was not running' {
        Reset-Candidate 'close'
        Invoke-Setup $installer 'close-not-running' -extra '/CLOSEAPP'
        Assert-NoClock 'Setup started a clock that was not running'
        Assert (!(Test-Log 'close-not-running' 'restarted: ')) 'Setup logged a restart without a running clock'
        $clock = Start-Clock $exe
        $code = Run-Setup $installer 'running-without-flag'
        Assert ($code -eq 1) "Silent setup without /CLOSEAPP must refuse with code 1, not $code"
        Assert (Test-Log 'running-without-flag' 'refused: app still running') 'Refusal without /CLOSEAPP was not logged'
        Assert-SameClock $clock 'Setup without /CLOSEAPP disturbed the clock'
        Invoke-Setup $installer 'running-with-flag' -extra '/CLOSEAPP'
        foreach ($line in 'closing: ', 'closed: ', 'restarted: ') { Assert (Test-Log 'running-with-flag' $line) "Log lacks '$line'" }
        $clock = Assert-Restarted $clock $exe
        Assert ($null -eq (Read-Run $value)) 'Closing and restarting registered startup'
    }
    # No file changes, no termination. The request stays queued, so the clock exits
    # once it responds again.
    Invoke-Case 'unresponsiveClock' 'setup refused with code 7 and changed nothing; the clock was not terminated' {
        Reset-Candidate 'unresponsive'
        $before = Get-InstalledFiles
        $clock = Start-Clock $exe
        Assert ([PackageWindow]::NtSuspendProcess($clock.Handle) -eq 0) 'Could not suspend the clock'
        try {
            $code = Run-Setup $installer 'close-timeout' '/CLOSEAPP'
            Assert ($code -eq 7) "Setup must stop with code 7 when the clock does not exit, not $code"
            Assert (Test-Log 'close-timeout' 'timed out: ') 'Timeout was not logged'
            Assert (!(Test-Log 'close-timeout' 'restarted: ')) 'Setup started a second clock beside the unresponsive one'
            Assert (Test-Log 'close-timeout' 'restart skipped: ') 'The skipped restart was not logged'
            Assert-SameClock $clock 'Setup terminated an unresponsive clock'
        } finally { [PackageWindow]::NtResumeProcess($clock.Handle) | Out-Null }
        Assert ($clock.WaitForExit(20000)) 'The resumed clock ignored the close request'
        Assert ((Get-InstalledFiles) -eq $before) 'A refused setup changed installed files'
    }
    # The app exits but its helper does not: the file is still in use, so setup
    # refuses and starts the untouched copy again.
    Invoke-Case 'lingeringHelper' 'setup refused with code 7, changed nothing and started the closed clock again' {
        Reset-Candidate 'helper'
        $before = Get-InstalledFiles
        $clock = Start-Clock $exe
        $info = New-Object Diagnostics.ProcessStartInfo $exe, '--elevenclock-rs-discovery-helper 1'
        $info.UseShellExecute = $false
        $info.RedirectStandardInput = $true  # It waits here for a handshake.
        $helper = [Diagnostics.Process]::Start($info)
        try {
            $code = Run-Setup $installer 'helper-timeout' '/CLOSEAPP'
            Assert (!$helper.HasExited) 'Setup terminated the helper, or it never waited'
            Assert ($code -eq 7) "Setup must stop with code 7 while a helper runs, not $code"
            Assert (Test-Log 'helper-timeout' 'timed out: ') 'Helper timeout was not logged'
            $clock = Assert-Restarted $clock $exe
            Assert (Test-Log 'helper-timeout' 'restarted: ') 'Restart after a failed setup was not logged'
        } finally {
            $helper.StandardInput.Close()
            Assert ($helper.WaitForExit(10000)) 'The test helper did not exit'
        }
        Assert ((Get-InstalledFiles) -eq $before) 'A refused setup changed installed files'
    }
    # An elevated clock and an unelevated setup of the same user: Windows does not
    # deliver the request to exit, so setup refuses. First show that this is so here.
    if ([Integrity]::Level($PID) -lt 12288) {
        $results.elevatedClock = 'not run: the harness is not elevated, so the clock is not either'
    } else {
        Invoke-Case 'elevatedClock' 'setup at medium integrity refused with code 7; clock and files untouched' {
            Reset-Candidate 'elevated'
            $before = Get-InstalledFiles
            $clock = Start-Clock $exe
            $lua = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System').EnableLUA
            $clockLevel = [Integrity]::Level($clock.Id)
            # Compiled here: Add-Type cannot start its compiler from a lowered process.
            $poster = Join-Path $evidence 'post-close.exe'
            Add-Type -OutputType ConsoleApplication -OutputAssembly $poster -TypeDefinition $postCloseSource
            $level = 0
            $posted = [Integrity]::RunMedium("`"$poster`"", $env:SystemRoot, 30000, [ref]$level)
            $measured = "EnableLUA $lua; clock integrity $clockLevel; sender integrity $level; PostMessage error $posted"
            Assert ($clockLevel -eq 12288 -and $level -eq 8192 -and $posted -eq 5) "Windows does not separate the two here: $measured"
            Assert-SameClock $clock 'The blocked request still closed the clock'
            $command = '"{0}" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPP /LOG="{1}/elevated-clock.log"' -f $installer, $evidence
            $code = [Integrity]::RunMedium($command, $env:SystemRoot, 120000, [ref]$level)
            Assert ($level -eq 8192) "Setup ran at integrity $level, not medium"
            Assert ($code -eq 7) "Setup must stop with code 7 when it may not close the clock, not $code"
            $refusal = (Select-String -LiteralPath "$evidence/elevated-clock.log" -SimpleMatch 'refused: ' | Select-Object -First 1).Line
            Assert ($refusal -like '*refused: app still running*elevated*') "The refusal was not logged: $refusal"
            foreach ($line in 'closing: ', 'restarted: ') { Assert (!(Test-Log 'elevated-clock' $line)) "Setup logged '$line' for a clock it may not close" }
            Assert-SameClock $clock 'Setup disturbed an elevated clock'
            Assert ((Get-InstalledFiles) -eq $before) 'A refused setup changed installed files'
            Write-Host "Elevated clock: $measured; setup integrity $level, exit code $code, log: $refusal"
        }
    }
    # The wizard asks. No changes nothing; Yes closes, installs and restarts.
    Invoke-Case 'interactiveDecline' 'the clock kept running, no file changed, exit code 7' {
        Reset-Candidate 'interactive-decline'
        $before = Get-InstalledFiles
        $clock = Start-Clock $exe
        Start-Wizard 'interactive-decline'
        Step-Setup $PageText.ClosePrompt { Press-Setup 'No' } { [PackageWindow]::Shows($PageText.Refused) }
        Assert-SameClock $clock 'Declining the prompt disturbed the clock'
        Step-Setup $PageText.Refused { Press-Setup 'Cancel' } { $interactive.HasExited }
        Assert-InteractiveExit 7 'interactive-decline'
        Assert-SameClock $clock 'Cancelling after declining disturbed the clock'
        Assert ((Get-InstalledFiles) -eq $before) 'A declined setup changed installed files'
    }
    Invoke-Case 'interactiveAccept' 'the clock was closed, setup installed and started it again' {
        Reset-Candidate 'interactive-accept'
        $clock = Start-Clock $exe
        Start-Wizard 'interactive-accept'
        Step-Setup $PageText.ClosePrompt { Press-Setup 'Yes' } { [PackageWindow]::Shows($PageText.Finished) } 60
        $clock = Assert-Restarted $clock $exe
        Step-Setup $PageText.Finished { Press-Setup 'Finish' } { $interactive.HasExited }
        Assert-InteractiveExit 0 'interactive-accept'
    }
    # Uninstall: the same rules, without a restart.
    Invoke-Case 'uninstallDecline' 'the clock and the installation were kept' {
        Reset-Candidate 'uninstall-decline'
        $before = Get-InstalledFiles
        $clock = Start-Clock $exe
        Start-Interactive (Join-Path $install 'unins000.exe') 'uninstall-decline'
        Step-Setup $PageText.ConfirmUninstall { Press-Setup 'Yes' } { [PackageWindow]::Shows($PageText.ClosePrompt) }
        Step-Setup $PageText.ClosePrompt { Press-Setup 'No' } { $interactive.HasExited }
        Assert-InteractiveExit 1 'uninstall-decline'
        Assert-SameClock $clock 'Declining the uninstall prompt disturbed the clock'
        Assert ((Get-InstalledFiles) -eq $before -and (Test-Path $shortcut)) 'Declined uninstall changed files'
    }
    Invoke-Case 'uninstallAccept' 'the clock was closed and the app removed, no restart' {
        Reset-Candidate 'uninstall-accept'
        $clock = Start-Clock $exe
        Start-Interactive (Join-Path $install 'unins000.exe') 'uninstall-accept'
        Step-Setup $PageText.ConfirmUninstall { Press-Setup 'Yes' } { [PackageWindow]::Shows($PageText.ClosePrompt) }
        Step-Setup $PageText.ClosePrompt { Press-Setup 'Yes' } { [PackageWindow]::Shows($PageText.Uninstalled) } 60
        Step-Setup $PageText.Uninstalled { Press-Setup 'OK' } { $interactive.HasExited }
        Assert-InteractiveExit 0 'uninstall-accept'
        Assert ($clock.WaitForExit(1000)) 'Uninstall did not close the clock'
        Assert (Test-Log 'uninstall-accept' 'closed: ') 'Uninstall did not log the closed clock'
        Assert (!(Test-Path $exe) -and !(Test-Path $shortcut)) 'Accepted uninstall left files'
        Wait-Until { !(Test-Uninstaller $install) } 'Uninstall left its own executable'
        Assert-NoClock 'A clock runs after uninstall'
    }
    Invoke-Case 'uninstallSilent' 'refused without /CLOSEAPP; closed and removed with it, no restart' {
        Reset-Candidate 'uninstall-silent'
        $before = Get-InstalledFiles
        $clock = Start-Clock $exe
        $code = Run-Setup (Join-Path $install 'unins000.exe') 'uninstall-without-flag'
        Assert ($code -ne 0) 'Silent uninstall without /CLOSEAPP must refuse'
        Assert (Test-Log 'uninstall-without-flag' 'refused: app still running') 'Uninstall refusal was not logged'
        Assert-SameClock $clock 'Refused uninstall disturbed the clock'
        Assert ((Get-InstalledFiles) -eq $before -and (Test-Path $shortcut)) 'Refused uninstall changed files'
        Uninstall $install 'uninstall-with-flag' '/CLOSEAPP'
        Assert ($clock.WaitForExit(1000)) 'Uninstall did not close the clock'
        Assert (Test-Log 'uninstall-with-flag' 'closed: ') 'Uninstall did not log the closed clock'
        Assert-NoClock 'A clock runs after uninstall'
    }
    # A portable copy is closed too, and that same copy is started again.
    Invoke-Case 'portableWhileRunning' 'the portable copy, not the installed one, was restarted' {
        Reset-Candidate 'portable'
        $clock = Start-Clock $portableExe
        Invoke-Setup $installer 'running-portable' -extra '/CLOSEAPP'
        $clock = Assert-Restarted $clock $portableExe
        Stop-Clock $clock
    }
    if ($PreviousInstaller) {
        $previous = (Resolve-Path $PreviousInstaller).Path
        Invoke-Case 'previousReleaseRollback' 'earlier hash restored and Settings/Exit works' {
            Reset-Candidate 'rollback'
            Uninstall $install 'remove-before-previous'
            Invoke-Setup $previous 'previous-install'
            $oldHash = (Get-FileHash $exe -Algorithm SHA256).Hash
            Assert ($oldHash -ne $installedHash) 'Previous installer must contain a different executable'
            Invoke-Setup $installer 'update-from-previous'
            Assert ((Get-FileHash $exe -Algorithm SHA256).Hash -eq $installedHash) 'Update did not install candidate'
            Uninstall $install 'remove-before-rollback'
            Invoke-Setup $previous 'rollback'
            Assert ((Get-FileHash $exe -Algorithm SHA256).Hash -eq $oldHash) 'Rollback did not restore earlier executable'
            Start-Process -FilePath $shortcut
            $app = Wait-App
            Exit-App $app
            Uninstall $install 'remove-rollback'
        }
        # Update while the earlier release runs, with its preferences and startup.
        Invoke-Case 'updateWhileRunning' 'earlier release closed, replaced and restarted; preferences and startup kept' {
            Reset-Candidate 'update'
            Uninstall $install 'remove-before-update'
            Invoke-Setup $previous 'previous-install-running'
            $oldHash = (Get-FileHash $exe -Algorithm SHA256).Hash
            Assert ($oldHash -ne $installedHash) 'Previous installer must contain a different executable'
            New-Item -ItemType Directory -Path $private -Force | Out-Null
            $preferences = Join-Path $private 'preferences.dat'
            Copy-Item -LiteralPath "$PSScriptRoot/../crates/clock-windows/tests/fixtures/preferences/v7-custom.json" -Destination $preferences -Force
            $saved = Get-Content -LiteralPath $preferences -Raw | ConvertFrom-Json
            $startup = '"' + $exe + '" --startup'
            $enabled = [byte[]](2,0,0,0,0,0,0,0,0,0,0,0)
            Set-ItemProperty $run $value $startup
            New-ItemProperty $approved $value -PropertyType Binary -Value $enabled -Force | Out-Null
            $clock = Start-Clock $exe
            Invoke-Setup $installer 'update-while-running' -extra '/CLOSEAPP'
            $clock = Assert-Restarted $clock $exe
            Assert ((Get-FileHash $exe -Algorithm SHA256).Hash -eq $installedHash) 'Update while running did not install the candidate'
            Assert ((Read-Run $value) -eq $startup) 'Update while running changed startup'
            Assert (!(Compare-Object $enabled (Get-ItemProperty -LiteralPath $approved -Name $value).$value)) 'Update while running changed the startup approval'
            # The new app rewrites the file in its own version once it has read it.
            Wait-Until { (Get-Content -LiteralPath $preferences -Raw | ConvertFrom-Json).version -gt $saved.version } 'The updated app did not migrate the preferences'
            $migrated = Get-Content -LiteralPath $preferences -Raw | ConvertFrom-Json
            foreach ($name in 'format', 'monitors', 'font_size_pt', 'first_run_completed', 'update_check_enabled') {
                Assert ($migrated.$name -eq $saved.$name) "Update while running lost the preference '$name'"
            }
            Uninstall $install 'uninstall-updated' '/CLOSEAPP'
            Assert-NoClock 'A clock runs after uninstalling the update'
        }
        Invoke-Case 'portableNewerThanInstaller' 'older defaults notice, original preferences kept, and format recovered' {
            Reset-Candidate 'portable-newer'
            Uninstall $install 'remove-before-portable-newer'
            $preferences = Join-Path $private 'preferences.dat'
            $fixture = Join-Path $PSScriptRoot '../crates/clock-windows/tests/fixtures/preferences/v7-custom.json'
            $saved = Get-Content -LiteralPath $fixture -Raw | ConvertFrom-Json
            Copy-Item -LiteralPath $fixture -Destination $preferences -Force
            $clock = Start-Clock $portableExe
            Wait-Until { (Get-Content -LiteralPath $preferences -Raw | ConvertFrom-Json).version -gt $saved.version } 'The candidate portable did not write its preference version'
            Stop-Clock $clock
            $portablePreferences = (Get-FileHash -LiteralPath $preferences -Algorithm SHA256).Hash

            Invoke-Setup $previous 'older-installer-after-portable'
            Start-Process -FilePath $shortcut
            $app = Wait-App
            Assert ($app.Path -eq $exe) 'The older installer did not start its own copy'
            $window = Wait-Settings $app
            # The pinned 0.4.0 dialog exposes its notice and Apply controls by these IDs.
            $notice = [SettingsUi]::GetDlgItem($window, 1102)
            $apply = [SettingsUi]::GetDlgItem($window, 1105)
            Assert ($notice -ne [IntPtr]::Zero -and $apply -ne [IntPtr]::Zero) 'The older Settings controls are missing'
            Assert (([SettingsUi]::Text($notice)) -like '*Defaults are in use; saving is disabled*') 'The older app did not explain the fallback'
            Assert (![SettingsUi]::IsWindowEnabled($apply)) 'The older app let users save over newer preferences'
            Exit-App $app
            Uninstall $install 'remove-older-installer-after-portable'
            Assert ((Get-FileHash -LiteralPath $preferences -Algorithm SHA256).Hash -eq $portablePreferences) 'The older app changed the portable preferences'

            Invoke-Setup $installer 'restore-newer-installer'
            Start-Process -FilePath $shortcut
            $app = Wait-App
            $window = Wait-Settings $app
            Show-Page $window 'Clock'
            Assert ((Get-Field $window 'Format') -eq $saved.format) 'The newer installer did not recover the saved format'
            Exit-App $app
            Uninstall $install 'uninstall-restored-newer'
        }
    }
    if ($failures) {
        $results.status = "failed: $($failures.Count) case(s)"
        throw "$($failures.Count) case(s) failed:`n$($failures -join "`n`n")"
    }
    $results.status = 'passed automated cases; see unverified clean-machine/account/rollback gates'
} finally {
    Close-Leftovers
    # On failure keep installation and logs for diagnosis; delete only test-owned
    # startup values so this disposable account cannot log into a stale command.
    foreach ($name in @($value, 'elevenClock')) {
        Remove-ItemProperty -LiteralPath $run -Name $name -ErrorAction SilentlyContinue
    }
    Remove-ItemProperty -LiteralPath $approved -Name $value -ErrorAction SilentlyContinue
    $results | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath "$evidence/results.json" -Encoding UTF8
}
