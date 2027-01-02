# Exercise both hosts and the command line they share on a disposable Windows account.
param(
    [Parameter(Mandatory)][string]$Blurt,
    [Parameter(Mandatory)][string]$SlickClock,
    [switch]$DisposableAccount,
    # Use on a Windows desktop where the app can verify the taskbar clock.
    [switch]$VerifyTaskbarOverlay
)
$ErrorActionPreference = 'Stop'
if (!$DisposableAccount) { throw 'Use a disposable account. This test changes the clipboard and writes user settings.' }
if (Get-Process notepad, blurt, slickclock, elevenclock-rs -ErrorAction SilentlyContinue) {
    throw 'Close Notepad and any running clocks or command bars before testing.'
}
$Blurt = (Resolve-Path -LiteralPath $Blurt).Path
$SlickClock = (Resolve-Path -LiteralPath $SlickClock).Path
$oldAppData = $env:APPDATA
$testAppData = Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$processes = [System.Collections.Generic.List[System.Diagnostics.Process]]::new()
. (Join-Path $PSScriptRoot 'rust-settings-ui.ps1')
$settingsKeys['F9'] = 0x78

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class CommandBarSmoke {
    [StructLayout(LayoutKind.Sequential)]
    struct GuiThreadInfo {
        public int Size;
        public uint Flags;
        public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public int Left, Top, Right, Bottom;
    }
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GuiThreadInfo info);
    [DllImport("user32.dll")] static extern bool RegisterHotKey(IntPtr window, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] static extern bool UnregisterHotKey(IntPtr window, int id);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindow(string windowClass, string title);
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    public static IntPtr Window(int process, string windowClass) {
        IntPtr found = FindWindow(windowClass, null);
        int owner;
        GetWindowThreadProcessId(found, out owner);
        return owner == process ? found : IntPtr.Zero;
    }
    public static bool OwnsWindow(int process, string windowClass) {
        return Window(process, windowClass) != IntPtr.Zero;
    }
    public static bool ForegroundTrayMenu(IntPtr host) {
        GuiThreadInfo info = new GuiThreadInfo();
        info.Size = Marshal.SizeOf(typeof(GuiThreadInfo));
        const uint InMenuMode = 0x4;
        return GetGUIThreadInfo(0, ref info) && (info.Flags & InMenuMode) != 0 && info.MenuOwner == host;
    }
    public static bool HotkeyIsFree(uint key) {
        const uint CtrlAlt = 0x0003;
        const int ProbeId = 1;
        if (!RegisterHotKey(IntPtr.Zero, ProbeId, CtrlAlt, key)) return false;
        if (!UnregisterHotKey(IntPtr.Zero, ProbeId)) throw new InvalidOperationException("Could not release the hotkey probe");
        return true;
    }
}
'@

function Wait-Until([string]$What, [scriptblock]$Test) {
    foreach ($i in 1..75) {
        if (& $Test) { Write-Host "ok: $What"; return }
        Start-Sleep -Milliseconds 200
    }
    throw "Failed: $What"
}

function Send-Line([string]$Exe, [string]$Line) {
    $sender = Start-Process $Exe -ArgumentList $Line -PassThru
    $processes.Add($sender)
    if (!$sender.WaitForExit(12000) -or $sender.ExitCode -ne 0) {
        throw "$Exe did not forward command '$Line' successfully"
    }
}

function Test-ClipboardLine([string]$Exe, [string]$Text) {
    Test-CopiedWord $Exe "clip $Text" $Text
}

function Test-CopiedWord([string]$Exe, [string]$Line, [string]$Text) {
    Set-Clipboard 'before'
    Send-Line $Exe $Line
    Wait-Until "'$Line' copies '$Text'" { (Get-Clipboard -Raw) -ceq $Text }
}

function Stop-Bar([string]$Exe, [System.Diagnostics.Process]$App) {
    Send-Line $Exe 'quit'
    Wait-Until 'the host quits on request' { $App.HasExited }
    if ($App.ExitCode -ne 0) { throw "$Exe ended with code $($App.ExitCode)" }
}

function Start-Blurt {
    $startup = [Diagnostics.Stopwatch]::StartNew()
    $app = Start-Process $Blurt -PassThru
    $processes.Add($app)
    Wait-Until 'standalone Blurt shows its bar' {
        $bar = [CommandBarSmoke]::Window($app.Id, 'BlurtBar')
        $bar -ne [IntPtr]::Zero -and [SettingsUi]::IsWindowVisible($bar)
    }
    Write-Host "Blurt bar visible in $($startup.ElapsedMilliseconds) ms"
    $app
}

function Close-BlurtWindow([IntPtr]$Window) {
    if (![SettingsUi]::PostMessageW($Window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)) {
        throw 'Could not close the Blurt window'
    }
    Wait-Until 'the Blurt window closes' { ![SettingsUi]::IsWindowVisible($Window) }
}

function Assert-SharedProfile {
    $settings = Get-Content "$testAppData/SlickClock/settings.json" -Raw | ConvertFrom-Json
    if ($settings.clock -or !$settings.command_bar -or !$settings.options.jot -or
        $settings.options.hotkey -cne 'Ctrl+Alt+F9' -or $settings.options.idle -cne 'shared {time}') {
        throw 'The command-bar host did not preserve the shared settings'
    }
    if ((Get-Content "$testAppData/SlickClock/notes.txt") -cne 'old notes') {
        throw 'The command-bar host changed the shared notes'
    }
    if ([CommandBarSmoke]::HotkeyIsFree(0x78)) { throw 'The running bar did not register the shared hotkey' }
}

function Enter-BarHistory([System.Diagnostics.Process]$App, [string]$Text) {
    Set-Clipboard 'before'
    Press 'Ctrl+Alt+F9'
    Wait-Until 'the shared hotkey activates the running bar' {
        [SettingsUi]::GetForegroundWindow() -eq [CommandBarSmoke]::Window($App.Id, 'BlurtBar')
    }
    Press 'Ctrl+A'
    Type-Text "clip $Text"
    Press 'Enter'
    Wait-Until "the typed command copies '$Text'" { (Get-Clipboard -Raw) -ceq $Text }
}

function Start-SlickClock {
    $app = Start-Process $SlickClock -ArgumentList '--startup' -PassThru
    $processes.Add($app)
    Wait-Until 'SlickClock starts' { [CommandBarSmoke]::OwnsWindow($app.Id, 'SlickClockHost') }
    $app
}

function Use-SlickClockMenu([System.Diagnostics.Process]$App, [string]$Key) {
    $window = [CommandBarSmoke]::Window($App.Id, 'SlickClockHost')
    # Exercise the tray callback with WM_CONTEXTMENU and an anchor at (160, 160).
    if (![SettingsUi]::PostMessageW($window, 0x8001, [IntPtr]0x00A000A0, [IntPtr]0x007B)) {
        throw 'Could not open the SlickClock tray menu'
    }
    Wait-Until 'the SlickClock tray menu owns keyboard input' { [CommandBarSmoke]::ForegroundTrayMenu($window) }
    Press $Key
    Wait-Until "the SlickClock tray processes '$Key'" { ![CommandBarSmoke]::ForegroundTrayMenu($window) }
}

function Assert-SlickClockState([System.Diagnostics.Process]$App, [bool]$Clock, [bool]$Bar) {
    $mode = "clock=$Clock, bar=$Bar"
    Wait-Until "$mode is saved" {
        $saved = Get-Content -LiteralPath $switchSettings -Raw | ConvertFrom-Json
        $saved.clock -eq $Clock -and $saved.command_bar -eq $Bar
    }
    Wait-Until "$mode has the expected runtime windows and hotkeys" {
        if ($App.HasExited) { throw "SlickClock exited with code $($App.ExitCode) while checking $mode" }
        $clockHost = [CommandBarSmoke]::OwnsWindow($App.Id, 'ElevenClock-rs.Runtime.Host')
        $barWindow = [CommandBarSmoke]::Window($App.Id, 'BlurtBar')
        $overlay = [SettingsUi]::Clock($App.Id) -ne [IntPtr]::Zero
        if ($clockHost -ne $Clock -or ($barWindow -ne [IntPtr]::Zero) -ne $Bar) { return $false }
        if ($overlay -ne $Clock -and (!$Clock -or $VerifyTaskbarOverlay)) { return $false }
        # A visible bar has already registered its hotkeys. Probing while it
        # starts could reserve a key just as the bar tries to register it.
        if ($Bar -and ![SettingsUi]::IsWindowVisible($barWindow)) { return $false }
        $barFree = [CommandBarSmoke]::HotkeyIsFree(0x78) # F9
        $notesFree = [CommandBarSmoke]::HotkeyIsFree(0x79) # F10
        $barFree -eq (!$Bar) -and $notesFree -eq (!$Bar)
    }
}

function Stop-SlickClock([System.Diagnostics.Process]$App) {
    Use-SlickClockMenu $App 'Q'
    Wait-Until 'SlickClock exits cleanly' { $App.HasExited -and $App.ExitCode -eq 0 }
}

function Start-SlickClockAndRetry(
    [string]$MutexName, [string]$RetryKey, [string]$WorkingClass, [string]$BlockedClass
) {
    # Keep one feature's single-instance object alive until SlickClock reports
    # the conflict, then release it and retry from the tray.
    $created = $false
    $blocker = [Threading.Mutex]::new($false, $MutexName, [ref]$created)
    try {
        if (!$created) { throw "The smoke account already owns '$MutexName'" }
        $app = Start-SlickClock
        Wait-Until "$BlockedClass reports its startup conflict" {
            [SettingsUi]::Dialog($app.Id) -ne [IntPtr]::Zero
        }
        Wait-Until "$WorkingClass starts despite the conflict" {
            [CommandBarSmoke]::OwnsWindow($app.Id, $WorkingClass)
        }
        if ([CommandBarSmoke]::OwnsWindow($app.Id, $BlockedClass)) {
            throw "$BlockedClass started while its single-instance object was held"
        }
        $working = [CommandBarSmoke]::Window($app.Id, $WorkingClass)
        $dialog = [SettingsUi]::Dialog($app.Id)
    } finally {
        $blocker.Dispose()
    }

    if (![SettingsUi]::PostMessageW($dialog, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)) {
        throw 'Could not dismiss the SlickClock startup message'
    }
    Wait-Until 'the startup message closes' { ![SettingsUi]::IsWindowVisible($dialog) }
    Use-SlickClockMenu $app $RetryKey
    Assert-SlickClockState $app $true $true
    if ([CommandBarSmoke]::Window($app.Id, $WorkingClass) -ne $working) {
        throw "Retrying $BlockedClass restarted $WorkingClass"
    }
    $app
}

try {
    # First launch against a genuinely empty profile, before migrating any old files.
    $env:APPDATA = Join-Path $testAppData 'fresh'
    $slickRun = Join-Path $env:APPDATA 'SlickRun'
    New-Item -ItemType Directory -Path $slickRun -Force | Out-Null
    $pack = Join-Path $slickRun 'smoke.srl'
    @'
[smokelong]
Filename="@copy@"
Params="long word"
[smoke]
Filename="@copy@"
Params="exact word"
'@ | Set-Content -LiteralPath $pack -Encoding ascii

    $app = Start-Blurt
    $settings = Get-Content "$env:APPDATA/SlickClock/settings.json" -Raw | ConvertFrom-Json
    if ($settings.options.auto_hide -or !$settings.options.jot) {
        throw 'A fresh standalone profile must open a visible bar with Notes enabled'
    }
    Send-Line $Blurt 'np'
    Wait-Until 'runs a starter word' { Get-Process notepad -ErrorAction SilentlyContinue }
    Get-Process notepad | Stop-Process -Force

    $windows = @(
        @{ Line = 'add'; Class = 'BlurtWords' },
        @{ Line = 'setup'; Class = 'BlurtOptions' },
        @{ Line = 'jot'; Class = 'BlurtNotes' },
        @{ Line = 'cal'; Class = 'BlurtCalendar' },
        @{ Line = 'help'; Class = '#32770' }
    )
    foreach ($case in $windows) {
        Send-Line $Blurt $case.Line
        Wait-Until "'$($case.Line)' opens the standalone Blurt window" {
            [SettingsUi]::WindowOfClass($app.Id, $case.Class) -ne [IntPtr]::Zero
        }
        Close-BlurtWindow ([SettingsUi]::WindowOfClass($app.Id, $case.Class))
    }
    foreach ($class in 'SlickClockHost', 'ElevenClock-rs.Runtime.Host', 'ElevenClock-rs.Settings') {
        if ([CommandBarSmoke]::OwnsWindow($app.Id, $class)) { throw "Standalone Blurt opened '$class'" }
    }

    Send-Line $Blurt 'import'
    Wait-Until 'Blurt opens the file picker for a SlickRun library' {
        [SettingsUi]::Dialog($app.Id) -ne [IntPtr]::Zero
    }
    Show-InFront ([SettingsUi]::Dialog($app.Id))
    Press 'Alt+N'
    Press 'Ctrl+A'
    Type-Text $pack
    Press 'Enter'
    $importedWords = "$env:APPDATA/SlickClock/words.json"
    Wait-Until 'Blurt saved the imported word library' { Test-Path -LiteralPath $importedWords }
    foreach ($case in @(@{ Word = 'smoke'; Text = 'exact word' }, @{ Word = 'smokelong'; Text = 'long word' })) {
        Test-CopiedWord $Blurt $case.Word $case.Text
    }
    Stop-Bar $Blurt $app

    $env:APPDATA = $testAppData
    New-Item -ItemType Directory "$testAppData/Blurt", "$testAppData/SlickClock" -Force | Out-Null
    Set-Content "$testAppData/Blurt/jot.txt" 'old notes'
    Set-Content "$testAppData/SlickClock/slickclock.ini" 'clock=off'
    Set-Content "$testAppData/Blurt/blurt.ini" @('hotkey=Ctrl+Alt+F9', 'idle=shared {time}')
    Copy-Item -LiteralPath $importedWords "$testAppData/SlickClock/words.json"

    Wait-Until 'the shared hotkey is available' { [CommandBarSmoke]::HotkeyIsFree(0x78) }
    $app = Start-Blurt
    Assert-SharedProfile
    Test-ClipboardLine $Blurt 'from a second standalone Blurt'
    Enter-BarHistory $app 'typed in standalone Blurt'
    Stop-Bar $Blurt $app

    # A host change should reuse the migrated files even if the old ones changed.
    Set-Content "$testAppData/Blurt/jot.txt" 'changed legacy notes'
    $app = Start-Process $SlickClock -ArgumentList '--startup' -PassThru
    $processes.Add($app)
    Wait-Until 'SlickClock shows the bar with its clock off' {
        $bar = [CommandBarSmoke]::Window($app.Id, 'BlurtBar')
        $bar -ne [IntPtr]::Zero -and [SettingsUi]::IsWindowVisible($bar)
    }
    Assert-SharedProfile
    Test-CopiedWord $SlickClock 'smoke' 'exact word'
    Test-ClipboardLine $SlickClock 'from another SlickClock invocation'
    Test-ClipboardLine $Blurt 'from Blurt with "a path and 日本語"'
    Enter-BarHistory $app 'typed in SlickClock'
    Send-Line $Blurt 'setup'
    Wait-Until 'the hosted bar opens the shared settings window' {
        [CommandBarSmoke]::OwnsWindow($app.Id, 'ElevenClock-rs.Settings')
    }
    Send-Line $Blurt 'jot'
    Wait-Until 'the hosted bar opens notes' { [CommandBarSmoke]::OwnsWindow($app.Id, 'BlurtNotes') }
    Stop-Bar $Blurt $app

    $app = Start-Blurt
    Assert-SharedProfile
    Test-CopiedWord $Blurt 'smokelong' 'long word'
    Test-ClipboardLine $Blurt 'from Blurt after switching back'
    Enter-BarHistory $app 'typed after switching back'
    Stop-Bar $Blurt $app
    $history = Get-Content "$testAppData/SlickClock/history.txt"
    foreach ($line in 'clip typed in standalone Blurt', 'clip typed in SlickClock', 'clip typed after switching back') {
        if ($history -cnotcontains $line) { throw "The shared history lost '$line'" }
    }

    $switchSettings = Join-Path $testAppData 'SlickClock/settings.json'
    $words = Join-Path $testAppData 'SlickClock/words.json'
    $notes = Join-Path $testAppData 'SlickClock/notes.txt'
    $fixture = @{
        version = 1; clock = $true; command_bar = $true; welcomed = $true
        options = @{ hotkey = 'Ctrl+Alt+F9'; jot_hotkey = 'Ctrl+Alt+F10'; jot = $true }
    } | ConvertTo-Json
    [IO.File]::WriteAllText($switchSettings, $fixture)
    # This profile replaces the starter word list, so include its clipboard command.
    $wordFixture = @{
        version = 1
        words = @(
            @{ name = 'clip'; target = '@copy@'; params = '$I$' },
            @{ name = 'switchword'; target = 'notepad.exe' }
        )
    } | ConvertTo-Json
    [IO.File]::WriteAllText($words, $wordFixture)
    Wait-Until 'the test hotkeys are available before SlickClock starts' {
        [CommandBarSmoke]::HotkeyIsFree(0x78) -and [CommandBarSmoke]::HotkeyIsFree(0x79)
    }

    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $clockClass = 'ElevenClock-rs.Runtime.Host'
    $app = Start-SlickClockAndRetry "Local\ElevenClock-rs.Instance.$sid" 'C' 'BlurtBar' $clockClass
    Test-ClipboardLine $SlickClock 'bar still works after retrying the clock'
    Stop-SlickClock $app
    $app = Start-SlickClockAndRetry 'BlurtSingleInstance' 'B' $clockClass 'BlurtBar'
    Test-ClipboardLine $SlickClock 'retried command bar is available'

    $shortcut = 'Open the command bar when I click the clock'

    # Each transition must save the new state and apply it before a restart.
    # The final transition returns to both on, so every state is tested on restart.
    foreach ($state in @(
        @{ Key = 'C'; Clock = $false; Bar = $true },
        @{ Key = 'B'; Clock = $false; Bar = $false },
        @{ Key = 'C'; Clock = $true; Bar = $false },
        @{ Key = 'B'; Clock = $true; Bar = $true }
    )) {
        Use-SlickClockMenu $app $state.Key
        Assert-SlickClockState $app $state.Clock $state.Bar
        if (!$state.Clock -and $state.Bar) {
            Test-ClipboardLine $SlickClock 'bar still works with the clock off'
        }
        Stop-SlickClock $app
        $app = Start-SlickClock
        Assert-SlickClockState $app $state.Clock $state.Bar

        if (!$state.Clock -and $state.Bar) {
            # Start from a fresh host with no clock thread or Settings window.
            Send-Line $SlickClock 'clocksettings'
            Wait-Until 'clocksettings opens Settings while the clock is off' {
                [CommandBarSmoke]::OwnsWindow($app.Id, 'ElevenClock-rs.Settings')
            }
            $settingsWindow = [CommandBarSmoke]::Window($app.Id, 'ElevenClock-rs.Settings')
            Wait-Text $settingsWindow $shortcut 'the Clock page'
            if (Test-On $settingsWindow $shortcut) { throw 'The clock shortcut should default to off' }
            $toggle = (Get-Element $settingsWindow $shortcut).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
            $toggle.Toggle()
            Wait-Until 'the clock click shortcut is saved' {
                (Get-Content -LiteralPath $switchSettings -Raw | ConvertFrom-Json).clock_opens_bar -eq $true
            }
            Close-BlurtWindow $settingsWindow
            Assert-SlickClockState $app $false $true
        }

        if (!$state.Clock -and !$state.Bar) {
            Use-SlickClockMenu $app 'S'
            Wait-Until 'Settings opens with both components off' {
                [CommandBarSmoke]::OwnsWindow($app.Id, 'ElevenClock-rs.Settings')
            }
            if ([SettingsUi]::Clock($app.Id) -ne [IntPtr]::Zero) { throw 'Settings showed a disabled clock' }
            $settingsWindow = [CommandBarSmoke]::Window($app.Id, 'ElevenClock-rs.Settings')
            if (![SettingsUi]::PostMessageW($settingsWindow, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)) {
                throw 'Could not close the SlickClock Settings window'
            }
            Assert-SlickClockState $app $false $false
        }
    }

    if ($VerifyTaskbarOverlay) {
        $overlay = [SettingsUi]::Clock($app.Id)
        $element = [Windows.Automation.AutomationElement]::FromHandle($overlay)
        Wait-Until 'the taskbar clock describes the shortcut after restart' {
            $element.Current.HelpText -eq 'Opens the command bar'
        }
        $bounds = Get-Rect $overlay
        [SettingsUi]::SetCursorPos([int](($bounds.Left + $bounds.Right) / 2), [int](($bounds.Top + $bounds.Bottom) / 2)) | Out-Null
        [SettingsUi]::Click()
        Wait-Until 'clicking the taskbar clock activates the command bar' {
            [SettingsUi]::GetForegroundWindow() -eq [CommandBarSmoke]::Window($app.Id, 'BlurtBar')
        }
    }
    Use-SlickClockMenu $app 'B'
    Assert-SlickClockState $app $true $false
    Use-SlickClockMenu $app 'B'
    Assert-SlickClockState $app $true $true
    Send-Line $SlickClock 'switchword'
    Wait-Until 'the restored bar runs the saved word' { Get-Process notepad -ErrorAction SilentlyContinue }
    Get-Process notepad | Stop-Process -Force
    Send-Line $SlickClock 'jot'
    Wait-Until 'the restored bar opens Notes' { [CommandBarSmoke]::OwnsWindow($app.Id, 'BlurtNotes') }
    if ((Get-Content -LiteralPath $notes -Raw).TrimEnd() -cne 'old notes') {
        throw 'Disabling the bar changed the saved notes'
    }
    Stop-SlickClock $app
} finally {
    foreach ($process in $processes) {
        if (!$process.HasExited) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
        $process.Dispose()
    }
    Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    $env:APPDATA = $oldAppData
    Remove-Item -LiteralPath $testAppData -Recurse -Force -ErrorAction SilentlyContinue
}
