# Development-only harness of Settings in the real app; never part of the installed app.
# Drives the window with real keys and clicks and reads it through UI Automation: the first
# run, keyboard, preview, format errors, Apply persistence, Cancel, close-to-background,
# second-launch focus, the pages' own flows and Exit. What the window looks like, and what
# each of its controls does, is test-rust-settings-window.ps1's. It saves and restores the
# current user's preferences file and calendar themes folder.
param(
    [string]$Executable = 'target/x86_64-pc-windows-msvc/release/elevenclock-rs.exe',
    [string]$OutputDirectory = 'native-evidence',
    [int]$ExpectedDpi = 0,
    [ValidateSet('Window', 'Escape', 'Enter', 'Mnemonic')]
    [string]$CloseGesture = 'Window'
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'rust-settings-ui.ps1')
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
function Assert([bool]$Condition, [string]$Message) { if (-not $Condition) { throw $Message } }
function Capture-Window([IntPtr]$Window, [string]$Name) { Save-Window $Window (Join-Path (Resolve-Path $OutputDirectory) $Name) }
# Everything the window shows, for a failure message.
function Says { @(Get-Elements $window | ForEach-Object { $_.Current.Name }) -join ' | ' }

# --- the current user's preferences are saved and restored around the run ---
$preferences = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs\preferences.dat'
$backup = $null
if (Test-Path $preferences) { $backup = [IO.File]::ReadAllBytes($preferences) }
$templatesFile = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs\templates.json'
$templatesBackup = if (Test-Path -LiteralPath $templatesFile) { [IO.File]::ReadAllBytes($templatesFile) } else { $null }

$themes = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs\themes'
$themesBackup = "$themes.harness-backup"
if (Test-Path -LiteralPath $themesBackup) { throw "A themes backup from an earlier run is still there: $themesBackup" }

# Processes of this executable that exist before the run (other tests, helpers).
$baseline = @(Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
# --- Startup: the real per-user startup registration is saved, cleared and restored ---
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approvedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$startupName = 'ElevenClockRust'
$neighbour = 'ElevenClockRustHarnessNeighbour'
function Get-Registered { (Get-ItemProperty -Path $runKey -Name $startupName -ErrorAction SilentlyContinue).$startupName }
function Get-Approved { (Get-ItemProperty -Path $approvedKey -Name $startupName -ErrorAction SilentlyContinue).$startupName }
function Clear-Startup {
    Remove-ItemProperty -Path $runKey -Name $startupName -ErrorAction SilentlyContinue
    Remove-ItemProperty -Path $approvedKey -Name $startupName -ErrorAction SilentlyContinue
}
$startupBackup = @{ Run = Get-Registered; Approved = Get-Approved }
$app = $null
$isolated = $null
$themesTouched = $false
$startupTouched = $false
try {
    if (Test-Path -LiteralPath $preferences) { Remove-Item -LiteralPath $preferences -Force }
    if (Test-Path -LiteralPath $templatesFile) { Remove-Item -LiteralPath $templatesFile }
    if (Test-Path -LiteralPath $themes) { Move-Item -LiteralPath $themes -Destination $themesBackup }
    $themesTouched = $true
    $startupTouched = $true
    Clear-Startup
    # A launcher beside the executable makes it a managed copy (ADR 0004), which registers
    # the launcher for startup. This harness covers the plain app, so a build folder that
    # also holds the launcher is tested through a lone copy of the executable.
    $sibling = Join-Path (Split-Path (Resolve-Path -LiteralPath $Executable).Path) 'elevenclock-rs-launcher.exe'
    if (Test-Path -LiteralPath $sibling) {
        $isolated = Join-Path ([IO.Path]::GetTempPath()) "settings-smoke-$([guid]::NewGuid().ToString('N'))"
        New-Item -ItemType Directory -Path $isolated | Out-Null
        $Executable = Copy-Item -LiteralPath $Executable -Destination $isolated -PassThru | Select-Object -ExpandProperty FullName
    }
    $app = Start-Process $Executable -PassThru
    function Wait-Closed([string]$What) {
        Wait-Ui {
            $app.Refresh()
            if ($app.HasExited) { throw "Application exited while waiting for: $What" }
            [SettingsUi]::Settings($app.Id) -eq [IntPtr]::Zero
        } $What 15
    }
    # A second launch shows Settings in the running app and exits.
    function Open-Settings([string]$What) {
        $again = Start-Process $Executable -PassThru
        if (!$again.WaitForExit(15000)) { $again.Kill(); throw "Second launch did not exit: $What" }
        Assert ($again.ExitCode -eq 0) "Second launch exit code $($again.ExitCode): $What"
        Wait-Settings $app
    }
    # Apply is handled after the click returns, and saving can be slow on a busy machine.
    # What the window says is part of the failure, to tell a refusal from a lost change.
    function Assert-Saved([string]$Pattern, [string]$Message) {
        $deadline = [DateTime]::UtcNow.AddSeconds(5)
        do {
            $text = if (Test-Path $preferences) { Get-Content $preferences -Raw -ErrorAction SilentlyContinue }
            $saved = $text -match $Pattern
            if (!$saved) { Start-Sleep -Milliseconds 100 }
        } while (!$saved -and [DateTime]::UtcNow -lt $deadline)
        Assert $saved "$Message; Settings says '$(Says)'"
    }
    # The same wait for any other result of a click.
    function Assert-Soon([scriptblock]$Condition, [string]$Message) {
        $deadline = [DateTime]::UtcNow.AddSeconds(5)
        while (!($met = & $Condition) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 100 }
        Assert $met "$Message; Settings says '$(Says)'"
    }
    function Click([string]$Name) { Click-Element $window $Name }
    function Field([string]$Name) { Get-Field $window $Name }
    function Says-Text([string]$Pattern) { @(Find-Text $window $Pattern).Count -gt 0 }
    function Focus-Element([string]$Name) {
        Show-InFront $window
        (Get-Element $window $Name).SetFocus()
        Assert-Soon { (Get-Focused) -eq $Name } "'$Name' did not take the keyboard"
    }
    # The saved presets, or nothing while the file is being replaced.
    function Read-Library { try { [IO.File]::ReadAllText($templatesFile) | ConvertFrom-Json } catch { } }
    $steps = [ordered]@{}
    $window = Wait-Settings $app
    $dpi = [SettingsUi]::GetDpiForWindow($window)
    if ($ExpectedDpi -ne 0 -and $dpi -ne $ExpectedDpi) { throw "Actual window DPI $dpi differs from requested $ExpectedDpi" }
    Show-InFront $window

    # 1. First run: welcome text, and nothing is written until the user acts.
    Assert (Says-Text 'Welcome to ElevenClock-rs*') "First launch must show the welcome text: $(Says)"
    $steps.firstRun = 'Welcome text shown on the first launch'

    # 2. The clean window: nothing to apply, the version of this executable, and no
    #    automatic update checks without consent.
    Assert (-not (Test-Enabled $window 'Apply')) 'Apply must be disabled while nothing changed'
    $fileVersion = $app.MainModule.FileVersionInfo.ProductVersion
    Show-Page $window 'Support'
    Assert (Says-Text "ElevenClock-rs $fileVersion") "Settings version must match the executable product version: $(Says)"
    Show-Page $window 'General'
    Assert (-not (Test-On $window 'Check for updates automatically')) 'Automatic checks must default to off'
    Show-Page $window 'Clock'
    $steps.clean = 'Apply disabled when clean; executable version shown; automatic checks off'

    # 3. The app's message loop gives the window its keys.
    Focus-Element 'Clock'
    Press 'Tab'; Assert ((Get-Focused) -ne 'Clock') 'Tab must move the keyboard'
    Press 'Shift+Tab'; Assert ((Get-Focused) -eq 'Clock') "Shift+Tab must go back, not to $(Get-Focused)"
    Press 'Alt+F'; Assert ((Get-Focused) -eq 'Format') "Alt+F must focus the format editor, not $(Get-Focused)"
    $steps.keyboard = 'Tab, Shift+Tab and Alt+F passed in the app'

    # 4. The preview and the preset follow what is typed.
    Set-EditText $window 'Format' '%y%V.%u'
    Assert-Soon { @(@(Find-Text $window 'Preview: *') -match '^Preview: \d{4}\.\d(\. Tooltip: .+)?$').Count -gt 0 } 'The preview did not follow the format'
    Assert ((Get-Value $window 'Start from a preset') -like '*Calendar year*') "Typing a preset's format must select that preset, not $(Get-Value $window 'Start from a preset')"
    Assert (Test-Enabled $window 'Apply') 'Apply must enable after an edit'
    $steps.preview = 'The preview and the preset followed the typed format'

    # 5. An invalid token is explained beside the editor and is not applied.
    Set-EditText $window 'Format' '%Q'
    Assert-Soon { Says-Text '*not a supported token*' } 'Format error not shown'
    Press 'Alt+A'
    Assert-Soon { Says-Text '*not applied*' } 'Applying an invalid format must say it was not applied'
    Assert (-not (Test-Path $preferences)) 'An invalid format must not write preferences'
    $steps.invalidFormat = 'Error shown; Apply refused and nothing was written'

    # 6. A valid edit is applied and persisted.
    Set-EditText $window 'Format' '%y%V.%u'
    Click 'Apply'
    Assert-Soon { Says-Text 'Settings applied*' } 'Apply did not report success'
    Assert-Saved ([regex]::Escape('%y%V.%u')) 'Applied format was not persisted'
    Assert (-not (Test-Enabled $window 'Apply')) 'Apply must disable again once applied'
    $steps.apply = 'Apply reported success and persisted the format without a restart'

    # 7. Font bounds are reported.
    Set-EditText $window 'Maximum font size in points' '30'
    Assert-Soon { Says-Text '*between 6 and 24*' } 'Font bound error not shown'
    $steps.fontBounds = 'Out-of-range size explained'

    # 8. Cancel discards; closing keeps the clock running; a second launch shows
    #    Settings again with the saved values, never the discarded ones.
    Click 'Cancel'
    Wait-Closed 'Cancel to close Settings'
    $app.Refresh(); Assert (-not $app.HasExited) 'Cancel must leave the clock running'
    $window = Open-Settings 'after Cancel'
    Assert ((Field 'Maximum font size in points') -eq '9') 'Cancelled font size must not return'
    Assert ((Field 'Format') -eq '%y%V.%u') 'Saved format must be shown after reopening'
    Assert (-not (Says-Text 'Welcome to ElevenClock-rs*')) 'Welcome text must only show once'
    Assert-Soon { [SettingsUi]::GetForegroundWindow() -eq $window } 'The second launch must bring Settings to the front'
    # A new installation starts at its own version and announces nothing.
    Assert-Saved ('"last_seen_version"\s*:\s*"' + [regex]::Escape($fileVersion) + '"') 'The first run did not store the running version'
    Assert (-not (Says-Text '*was updated to*')) 'A new installation must not show the banner of an update'
    $steps.cancel = 'Cancel discarded the draft, the clock kept running and a second launch refocused Settings'

    # 8-theme. The calendar theme: a theme file can be chosen, a broken one is named
    #     and does not block, and the button creates and opens the folder.
    function Theme { Get-Value $window 'Theme' }
    function Restart-Settings {
        Click 'Cancel'
        Wait-Closed 'Cancel to close Settings'
        $script:window = Open-Settings 'to read the themes again'
        Show-Page $script:window 'Calendar'
    }
    $good = [ordered]@{
        version = 1; name = 'Harness theme'; background = '#102030'; text = '#FFFFFF'
        muted_text = '#B0B8C0'; week_numbers = '#90E0C0'; today = '#FFC060'
        selected = '#406080'; border = '#506070'; corner_radius = 10
    } | ConvertTo-Json
    New-Item -ItemType Directory -Path $themes | Out-Null
    $goodFile = Join-Path $themes 'harness-good.json'
    [IO.File]::WriteAllText($goodFile, $good)
    [IO.File]::WriteAllText((Join-Path $themes 'harness-broken.json'), '{ "version": 1')

    Show-Page $window 'Calendar'
    $calendarControls = 'View', 'Spacing', 'Theme', 'Show week numbers', 'Show Today button', 'Show selected day and Copy'
    foreach ($name in $calendarControls) { Assert (-not (Test-Enabled $window $name)) "'$name' must be disabled for the Windows calendar" }
    Select-Entry $window 'When you click the clock' 'ElevenClock calendar'
    foreach ($name in $calendarControls) { Assert-Soon { Test-Enabled $window $name } "The ElevenClock calendar must enable '$name'" }
    Assert ((Theme) -eq 'Follow Windows') "The theme shows as '$(Theme)'"
    Assert-Soon { Says-Text 'harness-broken.json cannot be used:*' } 'The broken file is not named'
    Click 'Theme'
    Assert-Soon { @(Get-Entries $window).Count -eq 6 -and @(Get-Entries $window) -contains 'Harness theme' } "The theme file was not listed: $(@(Get-Entries $window) -join ', ')"
    Press 'Escape'
    Select-Entry $window 'Theme' 'Harness theme'
    Assert-Soon { (Theme) -eq 'Harness theme' } "The list chose '$(Theme)'"
    Capture-Window $window 'theme.png'
    Click 'Apply'
    Assert-Saved '"calendar_theme"\s*:\s*"file:harness-good\.json"' 'The theme file choice was not persisted'

    # Reopened, so that nothing remembers the earlier reading: the chosen file is
    # now broken, and Settings says so.
    [IO.File]::WriteAllText($goodFile, '{ "version": 1, "name": "Harness theme" }')
    Restart-Settings
    Assert ((Theme) -eq 'harness-good.json (cannot be used)') "The broken choice shows as '$(Theme)'"
    Assert-Soon { Says-Text 'This theme cannot be used:*follows Windows.' } 'Problem not named'
    Capture-Window $window 'theme-broken.png'
    Select-Entry $window 'Theme' 'Harbor'
    Click 'Apply'
    Assert-Saved '"calendar_theme"\s*:\s*"harbor"' 'The built-in theme was not persisted'

    # The layout: one comfortable month with every part shown at first, saved when changed,
    # shown again after reopening, and left out of the file when changed back. The closed
    # lists are stepped with the keyboard.
    function Layout {
        $boxes = @('Show week numbers', 'Show Today button', 'Show selected day and Copy' | ForEach-Object { [int](Test-On $window $_) }) -join ''
        "$(Get-Value $window 'Spacing')/$(Get-Value $window 'View')/$boxes"
    }
    function Toggle-Parts { foreach ($name in 'Show week numbers', 'Show Today button', 'Show selected day and Copy') { Click $name } }
    function Step-List([string]$Access, [string]$Name, [string]$Key, [string]$Expected) {
        Show-InFront $window
        Press $Access
        Assert-Soon { (Get-Focused) -eq $Name } "$Access focused $(Get-Focused), not $Name"
        Press $Key
        Assert-Soon { (Get-Value $window $Name) -eq $Expected } "$Key chose '$(Get-Value $window $Name)', not $Expected"
    }
    Assert ((Layout) -eq 'Comfortable/One month/111') "The default layout shows as $(Layout)"
    Step-List 'Alt+P' 'Spacing' 'End' 'Large'
    Step-List 'Alt+V' 'View' 'End' 'Months, side by side'
    Toggle-Parts
    Click 'Apply'
    Assert-Saved '"calendar_spacing"\s*:\s*"large"' 'Large spacing was not persisted'
    Assert-Saved '"calendar_view"\s*:\s*"side_by_side"' 'The view was not persisted'
    foreach ($field in 'calendar_hide_week_numbers', 'calendar_hide_today', 'calendar_hide_selected_day') {
        Assert-Saved "`"$field`"\s*:\s*true" "$field was not persisted"
    }
    Restart-Settings
    Assert ((Layout) -eq 'Large/Months, side by side/000') "The saved layout shows as $(Layout)"
    Capture-Window $window 'calendar-layout.png'
    Step-List 'Alt+P' 'Spacing' 'Home' 'Compact'
    Step-List 'Alt+V' 'View' 'Up' 'Months, stacked'
    Click 'Apply'
    Assert-Saved '"calendar_spacing"\s*:\s*"compact"' 'Compact spacing was not persisted'
    Assert-Saved '"calendar_view"\s*:\s*"stacked"' 'The stacked view was not persisted'
    Restart-Settings
    Assert ((Layout) -eq 'Compact/Months, stacked/000') "The saved layout shows as $(Layout)"
    Step-List 'Alt+P' 'Spacing' 'Down' 'Comfortable'
    Step-List 'Alt+V' 'View' 'Home' 'One month'
    Toggle-Parts
    Click 'Apply'
    Assert-Soon { (Get-Content $preferences -Raw) -notmatch 'calendar_spacing|calendar_view|calendar_hide' } 'The default layout was not saved'

    # The button creates a missing folder and shows it.
    Remove-Item -LiteralPath $themes -Recurse -Force
    $shell = New-Object -ComObject Shell.Application
    function Themes-Windows {
        @($shell.Windows() | Where-Object { try { $_.Document.Folder.Self.Path -eq $themes } catch { $false } })
    }
    Click 'Open themes folder'
    Wait-Ui { Test-Path -LiteralPath $themes -PathType Container } 'the themes folder to be created' 15
    Wait-Ui { @(Themes-Windows).Count -gt 0 } 'the themes folder to open' 15
    Themes-Windows | ForEach-Object { $_.Quit() }

    # Back to the defaults for the steps that follow.
    Select-Entry $window 'Theme' 'Follow Windows'
    Select-Entry $window 'When you click the clock' 'Windows calendar'
    Click 'Apply'
    Assert-Soon { (Get-Content $preferences -Raw) -notmatch 'calendar_theme|app_calendar' } 'The default calendar was not saved'
    Show-Page $window 'Clock'
    $steps.calendarTheme = 'Theme file and built-in choice, broken files named, layout choices by keyboard and the folder button passed'

    # 8-background. The clock's custom background: chosen in the Windows color
    #     dialog like the text color, saved, and seen on the real clock.
    # Turns a color on, which opens the color dialog, and answers it: $null cancels.
    function Pick-Color([string]$Name, $Color) {
        Click $Name
        Wait-Ui { [SettingsUi]::Dialog($app.Id) -ne [IntPtr]::Zero } "the color dialog of '$Name'"
        $picker = [SettingsUi]::Dialog($app.Id)
        if ($null -eq $Color) { [SettingsUi]::SendMessageW([SettingsUi]::GetDlgItem($picker, 2), 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null } # BM_CLICK
        else {
            foreach ($channel in 0..2) { [SettingsUi]::SetText([SettingsUi]::GetDlgItem($picker, 706 + $channel), "$($Color[$channel])") }
            [SettingsUi]::SendMessageW([SettingsUi]::GetDlgItem($picker, 1), 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        }
        Wait-Ui { [SettingsUi]::Dialog($app.Id) -eq [IntPtr]::Zero } 'the color dialog to close'
        Start-Sleep -Milliseconds 300
    }
    # The share of the visible clock's pixels on screen that have this color.
    function Clock-Share($Color, [string]$Save) {
        $clock = [SettingsUi]::Clock($app.Id)
        $rect = New-Object SettingsUi+Rect
        if ($clock -eq [IntPtr]::Zero -or ![SettingsUi]::GetWindowRect($clock, [ref]$rect)) { return -1 }
        $bitmap = [Drawing.Bitmap]::new(($rect.Right - $rect.Left), ($rect.Bottom - $rect.Top))
        try {
            $graphics = [Drawing.Graphics]::FromImage($bitmap)
            try { $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size) } finally { $graphics.Dispose() }
            if ($Save) { $bitmap.Save((Join-Path (Resolve-Path $OutputDirectory) $Save), [Drawing.Imaging.ImageFormat]::Png) }
            $same = 0
            for ($x = 0; $x -lt $bitmap.Width; $x++) {
                for ($y = 0; $y -lt $bitmap.Height; $y++) {
                    $pixel = $bitmap.GetPixel($x, $y)
                    if ([Math]::Abs($pixel.R - $Color[0]) -le 2 -and [Math]::Abs($pixel.G - $Color[1]) -le 2 -and [Math]::Abs($pixel.B - $Color[2]) -le 2) { $same++ }
                }
            }
            $same / ($bitmap.Width * $bitmap.Height)
        } finally { $bitmap.Dispose() }
    }
    $background = 90, 0, 120
    Assert (-not (Test-On $window 'Custom background')) 'The custom background must be off by default'
    Pick-Color 'Custom background' $null
    Assert-Soon { -not (Test-On $window 'Custom background') } 'Cancelling the color dialog must leave the background off'
    Pick-Color 'Custom background' $background
    Assert-Soon { (Test-On $window 'Custom background') -and (Test-Enabled $window 'Apply') } 'The chosen background was not staged'
    Assert ((Get-SwatchName $window 'background') -like '*now #5a0078') "The background swatch is named '$(Get-SwatchName $window 'background')'"
    Click 'Apply'
    Assert-Saved '"background_color"\s*:\s*\[\s*90\s*,\s*0\s*,\s*120\s*\]' 'The background was not persisted'
    if ([Windows.Forms.SystemInformation]::HighContrast) {
        # High contrast decides the colors, so the chosen one must not appear.
        Start-Sleep -Seconds 2
        $share = Clock-Share $background
        Assert ($share -ge 0 -and $share -lt 0.1) "High contrast must override the chosen background (share $share)"
    } else {
        Wait-Ui { (Clock-Share $background) -gt 0.5 } 'the clock on the taskbar to show the chosen background' 15
    }
    Clock-Share $background 'background-clock.png' | Out-Null

    # Two chosen colors that are hard to read together are named, not blocked.
    Assert (-not (Says-Text '*hard to read*')) 'No warning without a chosen text color'
    Pick-Color 'Custom text color' (100, 0, 130)
    Assert-Soon { Says-Text '*hard to read*' } 'The unreadable colors were not named'
    Assert (Test-Enabled $window 'Apply') 'The color warning must not block Apply'
    Capture-Window $window 'appearance-colors.png'
    Click 'Custom text color'
    Assert-Soon { -not (Says-Text '*hard to read*') -and -not (Test-On $window 'Custom text color') } 'The warning stayed without a chosen text color'

    Click 'Custom background'
    Click 'Apply'
    Assert-Soon { (Get-Content $preferences -Raw) -notmatch 'background_color' } 'Turning the background off was not persisted'
    Wait-Ui { $share = Clock-Share $background; $share -ge 0 -and $share -lt 0.1 } 'the clock to drop the custom background' 15
    $steps.background = 'Picker, cancel, persistence, the color on the real clock and the contrast warning passed'

    # 8-names. Day and month names of the regional format: the switch is turned on through
    #     UI Automation, applied and saved. Then the regional format of this user becomes
    #     Dutch while the app runs, which Settings and the clock must follow, and is put back.
    $namesSwitch = 'Use day and month names from Windows'
    $formatBefore = Field 'Format'
    Assert (-not (Test-On $window $namesSwitch)) 'Names of Windows must be off by default'
    Set-EditText $window 'Format' '%a %d %b'
    Click $namesSwitch
    Assert-Soon { Test-On $window $namesSwitch } 'Clicking the switch must turn it on'
    Click 'Apply'
    Assert-Saved '"windows_date_names"\s*:\s*true' 'The switch was not persisted'
    function Send-RegionChange {
        $hostWindow = [SettingsUi]::FindWindowW('ElevenClock-rs.Runtime.Host', [NullString]::Value)
        Assert ($hostWindow -ne [IntPtr]::Zero) 'The window that hears of setting changes was not found'
        $text = [Runtime.InteropServices.Marshal]::StringToHGlobalUni('intl')
        try { [SettingsUi]::SendMessageW($hostWindow, 0x001A, [IntPtr]::Zero, $text) | Out-Null } # WM_SETTINGCHANGE
        finally { [Runtime.InteropServices.Marshal]::FreeHGlobal($text) }
    }
    function Clock-Text {
        $clock = [SettingsUi]::Clock($app.Id)
        if ($clock -ne [IntPtr]::Zero) { [Windows.Automation.AutomationElement]::FromHandle($clock).Current.Name }
    }
    $international = Join-Path ([IO.Path]::GetTempPath()) "international-$([guid]::NewGuid().ToString('N')).reg"
    reg.exe export 'HKCU\Control Panel\International' $international /y | Out-Null
    Assert ($LASTEXITCODE -eq 0) 'The regional format could not be saved, so it is not changed'
    try {
        Set-Culture nl-NL
        Send-RegionChange
        $weekday = '(ma|di|wo|do|vr|za|zo)\b'
        Wait-Ui { (Clock-Text) -cmatch "^$weekday" } 'the clock to show Dutch names' 15
        Assert-Soon { @(@(Find-Text $window 'Preview: *') -cmatch "^Preview: $weekday").Count -gt 0 } 'The preview did not follow the regional format'
        $steps.regionalClock = "After the change to nl-NL the clock reads '$(Clock-Text)'"
        Clock-Share (0, 0, 0) 'regional-names-clock.png' | Out-Null
        Capture-Window $window 'regional-names.png'
    } finally {
        # Through cmd: reg reports success on the error stream, which stops this script.
        cmd.exe /c "reg.exe import ""$international"" >nul 2>&1"
        $restored = $LASTEXITCODE -eq 0
        Remove-Item -LiteralPath $international -ErrorAction SilentlyContinue
        Send-RegionChange
    }
    Assert $restored 'The regional format was not put back'
    Click $namesSwitch
    Set-EditText $window 'Format' $formatBefore
    Click 'Apply'
    Assert-Soon { (Get-Content $preferences -Raw) -notmatch 'windows_date_names' } 'Turning the names off was not persisted'
    $steps.regionalNames = 'The switch was saved, the clock and preview followed a change of regional format, and it was turned off again'

    # 8-consent. Automatic update checks are opt-in: enabling one is applied, persisted
    #     and shown again after reopening; it is switched back off so the run makes no
    #     further update traffic.
    $automatic = 'Check for updates automatically'
    Show-Page $window 'General'
    Assert (-not (Test-On $window $automatic)) 'Automatic checks must still be off after Cancel'
    Click $automatic
    Assert-Soon { Test-On $window $automatic } 'Clicking the automatic switch must turn it on'
    Click 'Apply'
    Assert-Saved '"update_check_enabled"\s*:\s*true' 'Enabled consent was not persisted'
    Click 'Cancel'
    Wait-Closed 'Cancel to close Settings after enabling checks'
    $window = Open-Settings 'after enabling checks'
    Show-Page $window 'General'
    Assert (Test-On $window $automatic) 'Enabled consent must be on after reopening Settings'
    # Its access key toggles it, on and off, without applying.
    Press 'Alt+M'
    Assert-Soon { -not (Test-On $window $automatic) -and (Get-Focused) -eq $automatic } 'Alt+M must toggle automatic checks'
    Press 'Alt+M'
    Assert-Soon { Test-On $window $automatic } 'Alt+M must toggle automatic checks back'
    Click $automatic
    Click 'Apply'
    Assert-Saved '"update_check_enabled"\s*:\s*false' 'Disabled consent was not persisted'
    $steps.consent = 'Automatic-check consent persisted when enabled, survived a reopen and was switched back off'

    # 8a. Startup: the switch is the real HKCU Run registration, read back from
    #     Windows after every action. Off by default; only the dedicated value changes.
    $exe = $app.MainModule.FileName
    $expectedCommand = '"' + $exe + '" --startup'
    function Startup-On { Test-On $window 'Start with Windows' }
    function Show-Startup-Page {  # leave and re-enter the page: it is read from Windows each time
        Show-Page $window 'Clock'
        Show-Page $window 'General'
    }
    Show-Startup-Page
    Assert ($null -eq (Get-Registered)) 'Startup must default to off: nothing registered'
    Assert (-not (Startup-On)) 'The startup switch must start off'
    Assert (Says-Text 'ElevenClock-rs does not start when you sign in*') "Off status was: $(Says)"
    Assert (-not (Find-Element $window 'Repair')) 'Repair must not be offered when nothing is stale'
    Assert (Test-Enabled $window 'Start with Windows') 'The startup switch must be usable'
    # A fresh account may have no login-startup values, so Windows need not have
    # created the Run key yet. The harness writes its neighbour before the app does.
    if (-not (Test-Path $runKey)) { New-Item -Path $runKey -Force | Out-Null }
    Set-ItemProperty -Path $runKey -Name $neighbour -Value '"C:\Neighbour\app.exe" /quiet'
    Focus-Element 'Start with Windows'
    Press 'Space'
    Assert-Soon { (Get-Registered) -eq $expectedCommand } "Enabling must register exactly the quoted executable and marker; found: $(Get-Registered)"
    Assert-Soon { Startup-On } 'The switch must show the registration'
    Assert (Says-Text 'ElevenClock-rs starts when you sign in*') "On status was: $(Says)"
    Assert (Says-Text 'Start with Windows is turned on.') "Enable feedback was: $(Says)"
    Assert ((Get-ItemProperty -Path $runKey -Name $neighbour).$neighbour -eq '"C:\Neighbour\app.exe" /quiet') 'Enabling must leave other Run values untouched'
    Assert ([SettingsUi]::GetForegroundWindow() -eq $window) 'Changing startup must not move the window'
    # What Windows would run at logon: the registered command, while the app already runs.
    $logon = Start-Process -FilePath $exe -ArgumentList '--startup' -PassThru
    if (!$logon.WaitForExit(15000)) { $logon.Kill(); throw 'The logon-style launch did not exit while the app was running' }
    Assert ($logon.ExitCode -eq 0) "Logon-style launch exit code $($logon.ExitCode)"
    # The running app starts a short-lived helper from the same executable for each look at
    # the taskbar, so its children come and go. Nothing else may be left.
    Assert (!$app.HasExited) 'A logon-style launch must not end the running app'
    $others = @(Get-CimInstance Win32_Process -Filter "Name = 'elevenclock-rs.exe'" |
        Where-Object { $_.ProcessId -notin $app.Id, $logon.Id -and $_.ParentProcessId -ne $app.Id })
    Assert ($others.Count -eq 0) "A logon-style launch must not leave a second instance; found $(@($others | ForEach-Object { "$($_.ProcessId) from $($_.ParentProcessId)" }) -join ', ')"
    Assert ((@(Get-Process -Name elevenclock-rs | Where-Object { [SettingsUi]::Settings($_.Id) -ne [IntPtr]::Zero })).Count -eq 1) 'A logon-style launch must not open another Settings window'
    # Disable: only the dedicated value goes away; the neighbour stays.
    Focus-Element 'Start with Windows'
    Press 'Space'
    Assert-Soon { $null -eq (Get-Registered) } 'Disabling must remove the registration'
    Assert-Soon { -not (Startup-On) } 'The switch must show it is off'
    Assert ((Get-ItemProperty -Path $runKey -Name $neighbour).$neighbour -eq '"C:\Neighbour\app.exe" /quiet') 'Disabling must leave other Run values untouched'
    Assert (Says-Text 'Start with Windows is turned off.') "Disable feedback was: $(Says)"
    $steps.startupToggle = 'Startup defaults off; Space enables exactly the quoted executable + --startup, a logon-style launch leaves one instance, disabling removes only that value'
    # A moved portable copy: reported, never silently rewritten, repaired only on request.
    Set-ItemProperty -Path $runKey -Name $startupName -Value '"C:\Gone Away\Eleven Clock\elevenclock-rs.exe" --startup'
    Show-Startup-Page
    Assert ([bool](Find-Element $window 'Repair')) 'Repair must be offered for a stale entry'
    Assert (Says-Text '*no longer exists*C:\Gone Away\Eleven Clock\elevenclock-rs.exe*') "Stale status was: $(Says)"
    Assert ((Get-Registered) -like '*Gone Away*') 'Showing the page must not repair the entry'
    Click 'Repair'
    Assert-Soon { (Get-Registered) -eq $expectedCommand } 'Repair must point the entry at this executable'
    Assert-Soon { (Says-Text 'ElevenClock-rs starts when you sign in*') -and -not (Find-Element $window 'Repair') } 'Repair must go away once it worked'
    # The button is gone: the keyboard moves to the switch it belonged to.
    Assert-Soon { (Get-Focused) -eq 'Start with Windows' } "Keyboard focus after Repair was on $(Get-Focused)"
    # Windows' own startup list can switch the entry off; the page says so and can undo it.
    if (-not (Test-Path $approvedKey)) { New-Item -Path $approvedKey -Force | Out-Null }  # absent on a clean account
    Set-ItemProperty -Path $approvedKey -Name $startupName -Type Binary -Value ([byte[]](3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0))
    Show-Startup-Page
    Assert (-not (Startup-On)) 'An entry Windows switched off must not show as on'
    Assert (Says-Text '*Windows has it turned off*') "Disabled-in-Windows status was: $(Says)"
    Click 'Start with Windows'
    Assert-Soon { Startup-On } 'The switch must turn the entry back on'
    Assert ($null -eq (Get-Approved)) 'Turning it back on must clear the Windows flag of this value'
    Assert ((Get-Registered) -eq $expectedCommand) 'The registration must still be the exact command'
    Capture-Window $window 'startup.png'
    Click 'Start with Windows'
    Assert-Soon { $null -eq (Get-Registered) } 'Startup must end the check switched off'
    Remove-ItemProperty -Path $runKey -Name $neighbour -ErrorAction SilentlyContinue
    $steps.startupRepair = 'A stale entry is reported and repaired only on request; an entry switched off in Windows is shown as off and turned back on by the switch'

    # 8b. Support: status, a bounded Refresh status, the previewed report, Copy
    #     diagnostics to the real clipboard, redaction and the bounded local log.
    Show-Page $window 'Support'
    $status = Field 'Status'
    Assert ($status -like 'ElevenClock-rs version *') "Support status must lead with the version: $status"
    Assert ($status -match 'Windows 10\.0\.\d+') "Support status must show the Windows build: $status"
    Assert ($status -match 'Status: ') "Support status must say where replacement stands: $status"
    $report = Field 'Report text'
    Assert ($report -like 'ElevenClock-rs diagnostics*') "Report preview missing: $report"
    foreach ($field in 'App version:', 'App commit:', 'Windows:', 'Architecture:', 'Clock replacement:', 'Taskbar discovery:', 'Discovery helpers:', 'Taskbars:', 'Recent log') {
        Assert ($report.Contains($field)) "Report is missing '$field'"
    }
    foreach ($private in @($env:USERNAME, $env:USERPROFILE, 'C:\Users')) {
        Assert (-not $report.ToLowerInvariant().Contains($private.ToLowerInvariant())) "Report leaks '$private'"
    }
    # Refresh status answers within the bound and never leaves the window busy. Alt+F presses it.
    Watch-Announcements $window
    Show-InFront $window
    $announced = [SettingsUi]::Announcements
    Press 'Alt+F'
    Wait-Ui { Says-Text 'Status refreshed.' } 'Refresh status to finish' 15
    Start-Sleep -Milliseconds 500
    # Once when the check starts and once when it ends.
    Assert (([SettingsUi]::Announcements - $announced) -ge 2) "Refresh status must announce that it started and finished ($([SettingsUi]::Announcements - $announced))"
    # Copy diagnostics writes exactly the previewed text, only because it was clicked.
    $clipboardBefore = Get-Clipboard -Raw
    $sentinel = "Support sentinel $([Guid]::NewGuid())"
    Set-Clipboard -Value $sentinel
    Start-Sleep -Milliseconds 300
    Assert ((Get-Clipboard -Raw).Trim() -eq $sentinel) 'Opening and refreshing Support must not touch the clipboard'
    # Contention: a separate process holds the clipboard open. Copy must fail quickly
    # with an accessible message, leave the old contents alone and keep the window alive.
    $flag = Join-Path $env:TEMP "r11-clipboard-held-$([Guid]::NewGuid()).flag"
    $holderScript = Join-Path $env:TEMP "r11-clipboard-holder-$([Guid]::NewGuid()).ps1"
    Set-Content -Path $holderScript -Encoding UTF8 -Value @'
param([string]$Flag)
Add-Type -MemberDefinition '[DllImport("user32.dll")] public static extern bool OpenClipboard(IntPtr owner); [DllImport("user32.dll")] public static extern bool CloseClipboard();' -Name Clip -Namespace Holder
# Another process (a clipboard viewer, or the Set/Get-Clipboard just above) may still
# have it open for a moment; OpenClipboard fails rather than waits, so retry briefly.
$deadline = [DateTime]::UtcNow.AddSeconds(5)
while (-not [Holder.Clip]::OpenClipboard([IntPtr]::Zero)) {
    if ([DateTime]::UtcNow -ge $deadline) { exit 2 }
    Start-Sleep -Milliseconds 50
}
try {
    Set-Content -Path $Flag -Value 'held'
    # Keep ownership until the parent finishes its assertions, with a bounded fallback
    # if the parent exits unexpectedly.
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    while ((Test-Path $Flag) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 50 }
} finally {
    [Holder.Clip]::CloseClipboard() | Out-Null
}
'@
    $holder = Start-Process powershell -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $holderScript, $flag -PassThru -WindowStyle Hidden
    try {
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        while (-not (Test-Path $flag) -and -not $holder.HasExited -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 100 }
        $holderExit = if ($holder.HasExited) { "exit code $($holder.ExitCode)" } else { 'still running' }
        Assert (Test-Path $flag) "The clipboard holder did not take the clipboard ($holderExit)"
        # Starting the holder can deactivate Settings.
        Show-InFront $window
        Assert (-not $holder.HasExited) 'The clipboard holder exited before Copy'
        $held = [Diagnostics.Stopwatch]::StartNew()
        Click 'Copy diagnostics'   # includes a settle
        Assert-Soon { Says-Text 'Diagnostics were not copied. Another program is using the clipboard*' } 'A held clipboard must be reported'
        Assert (Says-Text '*Your clipboard was not changed.') "A held clipboard must not be cleared: $(Says)"
        Assert ($held.Elapsed.TotalSeconds -lt 5) 'Copy blocked the window while the clipboard was held'
        Assert (Test-Enabled $window 'Copy diagnostics') 'The window must stay usable while the clipboard is held'
        Remove-Item $flag -Force
        Assert ($holder.WaitForExit(15000)) 'The clipboard holder did not release the clipboard'
        Assert ((Get-Clipboard -Raw).Trim() -eq $sentinel) 'The old clipboard contents must survive a failed copy'
    } finally {
        if (-not $holder.HasExited) { $holder.Kill() }
        $holder.Dispose()
        Remove-Item $flag, $holderScript -Force -ErrorAction SilentlyContinue
    }
    # Runtime discovery may update the report while it is copied: retry only if it
    # did; a stable failed copy still fails.
    $copyDeadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        $report = Field 'Report text'
        $announced = [SettingsUi]::Announcements
        Click 'Copy diagnostics'
        $copied = (Get-Clipboard -Raw).Replace("`r`n", "`n")
        $reportChanged = (Field 'Report text') -ne $report
    } while ($reportChanged -and [DateTime]::UtcNow -lt $copyDeadline)
    Assert (-not $reportChanged) 'The diagnostics report did not stabilize during the bounded Copy check'
    Assert-Soon { Says-Text 'Diagnostics copied to the clipboard.' } 'Copy did not report success'
    Assert (([SettingsUi]::Announcements - $announced) -ge 1) 'The copy result must be announced'
    Assert ($copied.TrimEnd() -eq $report.TrimEnd()) 'The clipboard must hold exactly the previewed report'
    if ([string]::IsNullOrEmpty($clipboardBefore)) { [SettingsUi]::ClearClipboard() } else { Set-Clipboard -Value $clipboardBefore }
    # The bounded local log exists, names the start and holds no personal data.
    $log = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs\logs\elevenclock-rs.log'
    Assert (Test-Path $log) 'The local log was not created'
    $logText = Get-Content $log -Raw
    Assert ($logText -like '*ElevenClock-rs * started*') 'The log must record the start'
    Assert (-not $logText.ToLowerInvariant().Contains($env:USERNAME.ToLowerInvariant())) 'The log must not contain the user name'
    Assert ((Get-ChildItem (Split-Path $log) -Filter 'elevenclock-rs*.log' | Measure-Object -Property Length -Maximum).Maximum -le 1MB) 'A log file exceeds 1 MiB'
    Capture-Window $window 'support.png'
    [IO.File]::WriteAllText((Join-Path (Resolve-Path $OutputDirectory) 'support-report.txt'), $report)
    $steps.support = 'Support status, previewed report (no user name or paths), bounded Refresh status, exact clipboard copy and bounded log verified'

    # Template import is delivered to this same window and preserves an open draft.
    Show-Page $window 'Clock'
    $draftBefore = Field 'Format'
    $preferencesBefore = [IO.File]::ReadAllText($preferences)
    $link = 'elevenclock://template?v=1&format=%25H%3A%25M&font=11&theme=dark'
    Show-Page $window 'Support'
    $sender = Start-Process $Executable -ArgumentList '--template', ('"' + $link + '"') -PassThru
    Assert ($sender.WaitForExit(10000) -and $sender.ExitCode -eq 0) 'Template second launch did not finish successfully'
    Assert-Soon { (Test-Selected $window 'Clock') -and (Get-Focused) -eq 'Review template' } "Template arrival must show and focus its Review action, not $(Get-Focused)"
    Assert ([SettingsUi]::Settings($app.Id) -eq $window) 'Template must reuse the existing Settings window'
    Assert ((Field 'Format') -eq $draftBefore) 'Receiving a template replaced unsaved edits'
    Assert ((Field 'Template link') -like 'https://tjorim.github.io/ElevenClock-rs/#template=1*font=11*theme=taskbar') 'Template payload did not reach Settings'
    Capture-Window $window 'templates-received.png'
    Click 'Review template'
    Assert-Soon { (Field 'Format') -eq '%H:%M' } 'Review did not stage the format'
    Assert ((Field 'Maximum font size in points') -eq '11') 'Review did not stage the font size'
    Assert ([IO.File]::ReadAllText($preferences) -eq $preferencesBefore) 'Review saved before Apply'
    $presetName = 'HarnessTemplate' + [guid]::NewGuid().ToString('N').Substring(0,16)
    Set-EditText $window 'Name to save this clock under' $presetName
    Click 'Save'
    Assert-Soon { $saved = Read-Library; $saved -and @($saved.presets).Count -eq 1 -and $saved.presets[0].name -eq $presetName } 'Named preset was not saved'
    $library = Read-Library
    $templateClipboard = Get-Clipboard -Raw
    try {
        Click 'Copy share link'
        Assert-Soon { "$(Get-Clipboard -Raw)".Trim() -eq $library.presets[0].link } 'Shared template must match the saved presentation'
    } finally { if ([string]::IsNullOrEmpty($templateClipboard)) { [SettingsUi]::ClearClipboard() } else { Set-Clipboard -Value $templateClipboard } }
    Click 'Reset to defaults'
    Assert-Soon { (Field 'Format') -ne '%H:%M' } 'Reset did not change the draft'
    Select-Entry $window 'Start from a preset' $presetName
    Assert-Soon { (Field 'Format') -eq '%H:%M' } 'Saved preset did not load into the draft'
    Remove-SavedClock $window $app.Id $false
    Assert (@((Get-Content -LiteralPath $templatesFile -Raw | ConvertFrom-Json).presets).Count -eq 1) 'Declining the delete confirmation must keep the preset'
    Remove-SavedClock $window $app.Id $true
    Assert-Soon { $saved = Read-Library; $saved -and @($saved.presets).Count -eq 0 } 'Delete did not remove the named preset'
    Assert ([IO.File]::ReadAllText($preferences) -eq $preferencesBefore) 'Template library actions wrote active preferences'
    $steps.templates = 'Second-instance link delivery, draft preservation, review, font/theme, save/load/delete and share clipboard passed'

    # 9. Reset stages defaults; nothing is saved until Apply.
    Click 'Reset to defaults'
    Assert-Soon { (Field 'Format') -eq ('%H:%M' + "`n" + '%g%V.%u') } 'Reset must stage the default format'
    Assert ((Get-Content $preferences -Raw) -like '*%y%V.%u*') 'Reset must not write preferences'
    Assert (Test-Enabled $window 'Apply') 'Reset must leave Apply available'
    $steps.reset = 'Reset staged the defaults without saving'

    # 10. Capture, then close with the requested gesture.
    Capture-Window $window 'settings.png'
    $os = Get-CimInstance Win32_OperatingSystem
    [ordered]@{
        os = $os.Caption
        version = $os.Version
        build = $os.BuildNumber
        dpi = $dpi
        title = 'ElevenClock-rs Settings'
        steps = $steps
        closeGesture = $CloseGesture
        capture = 'PrintWindow of the window in the app'
        interactiveWindows11Acceptance = 'not performed by this CI harness'
        commit = $env:GITHUB_SHA
    } | ConvertTo-Json -Depth 4 | Tee-Object -FilePath (Join-Path $OutputDirectory 'context.json')
    Show-InFront $window
    switch ($CloseGesture) {
        'Window' { [SettingsUi]::PostMessageW($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null } # WM_CLOSE
        'Escape' { Press 'Escape' }
        'Enter' { Focus-Element 'Clock'; Press 'Enter' } # OK: it applies the staged reset, then closes
        'Mnemonic' { Press 'Alt+C' } # Cancel
    }
    # Closing Settings closes only the window: the clock keeps running.
    Wait-Closed 'Settings to close'
    Start-Sleep -Milliseconds 500
    $app.Refresh()
    if ($app.HasExited) { throw 'Closing Settings stopped the application; it must keep running' }
    $saved = Get-Content $preferences -Raw
    if ($CloseGesture -eq 'Enter') {
        Assert (($saved -like '*%g%V.%u*') -and ($saved -notlike '*%y%V.%u*')) 'OK must apply the staged reset before closing'
    } else {
        Assert ($saved -like '*%y%V.%u*') 'Closing without OK must discard the staged reset'
    }

    # 11. A second launch signals the existing process, shows Settings there and exits.
    $window = Open-Settings 'after closing'
    $windows = @(Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | Where-Object { [SettingsUi]::Settings($_.Id) -ne [IntPtr]::Zero })
    if ($windows.Count -ne 1) { throw "Expected one Settings window, found $($windows.Count)" }

    # 12. Exit stops the application and releases everything it started.
    Click 'Exit ElevenClock-rs'
    if (!$app.WaitForExit(10000)) { throw 'Exit did not stop the application' }
    if ($app.ExitCode -ne 0) { throw 'Application reported failure on Exit' }
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        Start-Sleep -Milliseconds 100
        $left = @(Get-Process -Name elevenclock-rs -ErrorAction SilentlyContinue | Where-Object { $_.Id -notin $baseline })
    } while ($left.Count -gt 0 -and [DateTime]::UtcNow -lt $deadline)
    if ($left.Count -gt 0) { throw "Processes remained after Exit: $($left.Id -join ',')" }
} finally {
    # One failed cleanup must never skip restoration of the other saved data.
    $cleanupFailures = @()
    foreach ($cleanup in @(
        {
            if ($app) {
                $app.Refresh()
                if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
                $app.Dispose()
            }
        },
        {
            if ($isolated) {
                $resolvedIsolated = [IO.Path]::GetFullPath($isolated)
                $tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\') + '\'
                if (!$resolvedIsolated.StartsWith($tempRoot, [StringComparison]::OrdinalIgnoreCase) -or (Split-Path $resolvedIsolated -Leaf) -notlike 'settings-smoke-*') { throw 'Unexpected isolated test directory' }
                Remove-Item -LiteralPath $resolvedIsolated -Recurse -Force -ErrorAction SilentlyContinue
            }
        },
        {
            if ($startupTouched) {
                Remove-ItemProperty -Path $runKey -Name $neighbour -ErrorAction SilentlyContinue
                Clear-Startup
                if ($null -ne $startupBackup.Run) { Set-ItemProperty -Path $runKey -Name $startupName -Value $startupBackup.Run }
                if ($null -ne $startupBackup.Approved) {
                    if (-not (Test-Path $approvedKey)) { New-Item -Path $approvedKey -Force | Out-Null }
                    Set-ItemProperty -Path $approvedKey -Name $startupName -Type Binary -Value ([byte[]]$startupBackup.Approved)
                }
            }
        },
        {
            if ($null -ne $backup) {
                New-Item -ItemType Directory -Path (Split-Path $preferences) -Force | Out-Null
                [IO.File]::WriteAllBytes($preferences, $backup)
            } elseif (Test-Path -LiteralPath $preferences) { Remove-Item -LiteralPath $preferences -Force }
        },
        {
            if ($null -ne $templatesBackup) {
                if (!(Test-Path -LiteralPath $templatesFile) -or [Convert]::ToBase64String([IO.File]::ReadAllBytes($templatesFile)) -ne [Convert]::ToBase64String($templatesBackup)) { [IO.File]::WriteAllBytes($templatesFile, $templatesBackup) }
            }
            elseif (Test-Path -LiteralPath $templatesFile) { Remove-Item -LiteralPath $templatesFile }
        },
        {
            if ($themesTouched) {
                if (Test-Path -LiteralPath $themes) { Remove-Item -LiteralPath $themes -Recurse -Force }
                if (Test-Path -LiteralPath $themesBackup) { Move-Item -LiteralPath $themesBackup -Destination $themes }
            }
        }
    )) {
        try { & $cleanup } catch { $cleanupFailures += $_ }
    }
    if ($cleanupFailures.Count) { throw $cleanupFailures[0] }
}
