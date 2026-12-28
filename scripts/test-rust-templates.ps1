# Template-flow smoke test in the real app: the second-instance handoff, saved clocks,
# sharing, a link with a calendar and an optional owned URL handler. Saves/restores
# the current user's preferences, template library and clipboard, and removes the
# one theme file it adds.
param([string]$Executable = 'target/x86_64-pc-windows-msvc/release/elevenclock-rs.exe',
      [string]$OutputDirectory = 'native-evidence/templates')
$ErrorActionPreference = 'Stop'
if (Get-Process elevenclock-rs -ErrorAction SilentlyContinue) { throw 'Exit ElevenClock-rs before the template smoke test' }
. (Join-Path $PSScriptRoot 'rust-settings-ui.ps1')
$work = Join-Path $env:TEMP ('template-smoke-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
$exe = (Copy-Item -LiteralPath $Executable -Destination $work -PassThru).FullName
$data = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs'
New-Item -ItemType Directory -Path $data -Force | Out-Null
$preferences = Join-Path $data 'preferences.dat'
$library = Join-Path $data 'templates.json'
$backups = @{}
foreach ($path in @($preferences, $library)) {
    $backups[$path] = if (Test-Path -LiteralPath $path) { [IO.File]::ReadAllBytes($path) } else { $null }
}
$clipboard = Get-Clipboard -Raw
$protocol = 'HKCU:\Software\Classes\elevenclock'
$protocolWasPresent = Test-Path -LiteralPath $protocol
$ownedCommand = '"' + $exe + '" --template "%1"'
$otherCopy = Join-Path (Split-Path $exe) 'other\elevenclock-rs.exe'
$app = $null
# A theme of this run's own, so that no file of the user's is touched.
$themes = Join-Path $data 'themes'
$themeId = [guid]::NewGuid().ToString('N').Substring(0, 8)
$themeFile = Join-Path $themes "smoke-$themeId.json"
function Count-Themes { @(Get-ChildItem -LiteralPath $themes -Filter '*.json' -ErrorAction SilentlyContinue).Count }
function Assert($value, [string]$message) { if (!$value) { throw $message }; Write-Output "PASS: $message" }
function Click([string]$name) { Click-Element $window $name }
function Field([string]$name) { Get-Field $window $name }
function Says-Text([string]$pattern) { @(Find-Text $window $pattern).Count -gt 0 }
function Launch-Link([string]$link) {
    $sender = Start-Process -FilePath $exe -ArgumentList '--template', ('"' + $link + '"') -PassThru -WindowStyle Hidden
    Assert ($sender.WaitForExit(10000) -and $sender.ExitCode -eq 0) 'second-instance template sender exits successfully'
    Start-Sleep -Milliseconds 700
}
function Wait-For([scriptblock]$condition, [string]$message) {
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    while (!(& $condition) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 100 }
    Assert (& $condition) $message
}
function Read-Handler { if (Test-Path -LiteralPath ($protocol + '\shell\open\command')) { (Get-Item -LiteralPath ($protocol + '\shell\open\command')).GetValue('') } }
# Registers this app's own form for another program, as a copy elsewhere would have.
function Set-Handler([string]$program) {
    New-Item -Path ($protocol + '\shell\open\command') -Force | Out-Null
    Set-Item -LiteralPath $protocol -Value 'URL:ElevenClock-rs template'
    New-ItemProperty -LiteralPath $protocol -Name 'URL Protocol' -Value '' -PropertyType String -Force | Out-Null
    Set-Item -LiteralPath ($protocol + '\shell\open\command') -Value ('"' + $program + '" --template "%1"')
}
# Leaves the General page and opens it again, which reads the registration.
function Show-Links {
    Show-Page $window 'Clock'
    Show-Page $window 'General'
}
try {
    foreach ($path in @($preferences, $library)) {
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
    [IO.File]::WriteAllText($library, '{"version":999,"presets":[]}')
    $first = 'elevenclock://template?v=1&format=%25H%3A%25M&font=9&theme=dark'
    # The window under test must be visible; SW_HIDE would hide its first ShowWindow.
    $app = Start-Process -FilePath $exe -ArgumentList '--template', ('"' + $first + '"') -PassThru
    $window = Wait-Settings $app
    Assert ($window -ne [IntPtr]::Zero) 'template first launch opens Settings'
    Assert (!(Test-Enabled $window 'Save')) 'unreadable template library disables Save'
    Wait-For { (Field 'Template link') -eq 'https://tjorim.github.io/ElevenClock-rs/#template=1&format=%25H%3A%25M&font=9&theme=taskbar' } 'first-launch link is offered for review before any resend'
    [IO.File]::WriteAllText($library, '{"version":1,"presets":[]}')
    Launch-Link $first
    Wait-For { Test-Enabled $window 'Save' } 'a template arriving retries the repaired library without an app restart'
    Assert ((Field 'Format') -eq "%H:%M`n%g%V.%u") 'incoming link leaves the default draft unchanged'
    Click 'Review template'
    Wait-For { (Field 'Format') -eq '%H:%M' -and (Field 'Maximum font size in points') -eq '9' } 'Review stages template presentation'
    Click 'Apply'
    Wait-For { Says-Text 'Settings applied.' } 'template uses the normal Apply path'
    $saved = [IO.File]::ReadAllText($preferences)
    Set-EditText $window 'Name to save this clock under' 'Aardvark smoke'
    Click 'Save'
    Set-EditText $window 'Format' '%d'
    Assert ((Field 'Format') -eq '%d') 'the field accepts an unsaved draft'
    $second = 'elevenclock://template?v=1&format=%25g%25V.%25u&font=11&theme=light'
    Launch-Link $second
    Assert ((Field 'Format') -eq '%d') "second-instance link preserves unsaved edits (found: $(Field 'Format'))"
    Assert ((Field 'Template link') -like '*font=11&theme=taskbar') 'second-instance handoff transfers appearance'
    Click 'Review template'
    Wait-For { (Field 'Format') -eq '%g%V.%u' -and (Field 'Maximum font size in points') -eq '11' } 'second template stages format and font'
    Assert ([IO.File]::ReadAllText($preferences) -eq $saved) 'Review never persists before Apply'
    Set-EditText $window 'Name to save this clock under' 'Template smoke'
    Click 'Save'
    Wait-For { @((Get-Content -LiteralPath $library -Raw | ConvertFrom-Json).presets).Count -eq 2 } 'the second clock is saved'
    $stored = Get-Content -LiteralPath $library -Raw | ConvertFrom-Json
    Assert ($stored.presets[1].name -eq 'Template smoke') 'named presets are saved separately in name order'
    Assert ((Get-Value $window 'Saved clocks') -eq 'Template smoke') 'Save selects the new preset rather than the first entry'
    Click 'Copy share link'
    Wait-For { "$(Get-Clipboard -Raw)".Trim() -eq $stored.presets[1].link } 'sharing copies the saved presentation link'
    Click 'Reset to defaults'
    Wait-For { (Field 'Format') -ne '%g%V.%u' } 'Reset changes the draft'
    Select-Entry $window 'Start from a preset' 'Template smoke'
    Wait-For { (Field 'Format') -eq '%g%V.%u' -and (Field 'Maximum font size in points') -eq '11' } 'saved local preset loads into the draft'
    Remove-SavedClock $window $app.Id $false
    Assert (@((Get-Content -LiteralPath $library -Raw | ConvertFrom-Json).presets).Count -eq 2) 'declining the delete confirmation keeps the preset'
    Remove-SavedClock $window $app.Id $true
    Wait-For { @((Get-Content -LiteralPath $library -Raw | ConvertFrom-Json).presets).Count -eq 1 } 'Delete removes one preset'
    $remaining = @((Get-Content -LiteralPath $library -Raw | ConvertFrom-Json).presets)
    Assert ($remaining[0].name -eq 'Aardvark smoke') 'Delete removes the selected preset and preserves its neighbor'
    if (!$protocolWasPresent) {
        $links = 'Open template links'
        Show-Page $window 'General'
        Click $links
        Wait-For { (Read-Handler) -eq $ownedCommand } 'template protocol is quoted and registered per-user'
        Start-Process -FilePath $first -WindowStyle Hidden
        Wait-For { (Test-Selected $window 'Clock') -and (Field 'Template link') -like '*font=9&theme=taskbar' } 'Windows protocol dispatch delivers a template to the running app'
        $unicode = 'elevenclock://template?v=1&format=%25H%3A%25M%0A%C3%A9%20%26%20%E6%97%A5%20%25%25&font=9&theme=dark'
        Start-Process -FilePath $unicode -WindowStyle Hidden
        Wait-For { (Field 'Template link') -like '*%C3%A9%20%26%20%E6%97%A5%20%25%25*' } 'Windows protocol dispatch preserves Unicode, ampersands and literal percent signs'
        Show-Page $window 'General'
        Click $links
        Wait-For { !(Test-Path -LiteralPath $protocol) } 'disabling template links removes the owned registration'

        $gone = Join-Path (Split-Path $exe) 'gone\elevenclock-rs.exe'
        Set-Handler $gone
        Show-Links
        Wait-For { Says-Text '*a copy that is gone*' } 'Settings reports an entry left by a copy that is gone'
        Click $links
        Wait-For { (Read-Handler) -eq $ownedCommand } 'Enable takes over the entry of a program that is gone'
        Wait-For { (Says-Text 'Template links are on for this copy.') -and (Test-On $window $links) } 'Settings reports links as on'
        Click $links
        Wait-For { !(Test-Path -LiteralPath $protocol) } 'the taken-over registration can be removed'

        New-Item -ItemType Directory -Path (Split-Path $otherCopy) | Out-Null
        Set-Content -LiteralPath $otherCopy -Value 'another copy, never run'
        Set-Handler $otherCopy
        Show-Links
        Wait-For { Says-Text 'Another copy or program owns*' } 'Settings reports another copy'
        Assert (!(Test-Enabled $window $links) -and !(Test-On $window $links)) 'Settings offers no change while the other copy exists'
        Assert ((Read-Handler) -eq ('"' + $otherCopy + '" --template "%1"')) 'the other copy keeps its registration'
        Remove-Item -LiteralPath $protocol -Recurse
    } else { Write-Output 'SKIP: existing URL handler preserved; scratch-key registration tests cover ownership' }
    New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
    Save-Window $window (Join-Path (Resolve-Path $OutputDirectory) 'templates.png')
    Click 'Cancel'
    Wait-For { [SettingsUi]::Settings($app.Id) -eq [IntPtr]::Zero } 'Cancel closes Settings'
    Assert ([IO.File]::ReadAllText($preferences) -eq $saved) 'Cancel discards the imported draft'

    # A version 2 link: the clock and a calendar with colors of its own.
    $design = 'elevenclock://template?v=2&format=%25H%3A%25M&font=10&view=stacked&spacing=compact&hide=today' +
        "&calendar=custom&name=Smoke%20$themeId&background=%230B1D2A&text=%23EEF6FB&muted_text=%239FB6C6" +
        '&week_numbers=%236FD6C9&today=%23FFC15E&selected=%231F4E73&border=%232C4356'
    $count = Count-Themes
    Launch-Link $design
    $window = Wait-Settings $app
    Wait-For { Says-Text "This link would change:*Calendar view:*Calendar theme:*Smoke $themeId*" } 'the changes of a version 2 link are listed before Review'
    Click 'Review template'
    Wait-For { (Field 'Maximum font size in points') -eq '10' } 'Review stages a version 2 link'
    Assert ((Count-Themes) -eq $count) 'Review writes no theme file'
    Click 'Cancel'
    Wait-For { [SettingsUi]::Settings($app.Id) -eq [IntPtr]::Zero } 'Cancel closes Settings'
    Assert ((Count-Themes) -eq $count -and [IO.File]::ReadAllText($preferences) -eq $saved) 'Cancel leaves no theme file and no change'

    Launch-Link $design
    $window = Wait-Settings $app
    Click 'Review template'
    Click 'Apply'
    Wait-For { Says-Text 'Settings applied.' } 'a version 2 link applies'
    Assert ((Test-Path -LiteralPath $themeFile) -and (Count-Themes) -eq ($count + 1)) 'Apply writes one theme file'
    Assert ((Get-Content -LiteralPath $themeFile -Raw | ConvertFrom-Json).name -eq "Smoke $themeId") 'the theme file holds the colors of the link'
    Assert ([IO.File]::ReadAllText($preferences) -like "*file:smoke-$themeId.json*") 'the new theme is selected'

    Launch-Link $design
    Wait-For { Says-Text 'This link changes nothing.' } 'the same link has nothing left to change'
    # Away from that theme, the same link finds its file again.
    Show-Page $window 'Calendar'
    Select-Entry $window 'When you click the clock' 'ElevenClock calendar'
    Assert ((Get-Value $window 'Theme') -eq "Smoke $themeId") 'the theme list shows the new theme'
    Select-Entry $window 'Theme' 'Follow Windows'
    Click 'Apply'
    Wait-For { Says-Text 'Settings applied.' } 'another theme applies'
    Launch-Link $design
    Click 'Review template'
    Click 'Apply'
    Wait-For { [IO.File]::ReadAllText($preferences) -like "*file:smoke-$themeId.json*" } 'the same link selects the theme again'
    Assert ((Count-Themes) -eq ($count + 1)) 'the same link reuses the theme file'

    Click 'Include the calendar'
    Click 'Copy share link'
    Wait-For { "$(Get-Clipboard -Raw)" -like "*#template=2&*&calendar=custom&name=Smoke%20$themeId&*" } 'Include the calendar copies a version 2 link with the colors'
    Click 'Cancel'
    Wait-For { [SettingsUi]::Settings($app.Id) -eq [IntPtr]::Zero } 'Settings closes'
} finally {
    $cleanupFailures = @()
    foreach ($cleanup in @(
        {
            # Only entries this run wrote: every one of them names a program beside the test copy.
            if (!$protocolWasPresent -and "$(Read-Handler)".StartsWith('"' + (Split-Path $exe) + '\')) { Remove-Item -LiteralPath $protocol -Recurse }
        },
        {
            Get-Process elevenclock-rs -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | ForEach-Object {
                Stop-Process -Id $_.Id -Force
                $_.WaitForExit()
            }
        },
        {
            $restoreFailures = @()
            foreach ($path in @($preferences, $library)) {
                try {
                    if ($null -eq $backups[$path]) { if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path } }
                    elseif (!(Test-Path -LiteralPath $path) -or [Convert]::ToBase64String([IO.File]::ReadAllBytes($path)) -ne [Convert]::ToBase64String([byte[]]$backups[$path])) { [IO.File]::WriteAllBytes($path, [byte[]]$backups[$path]) }
                } catch { $restoreFailures += $_ }
            }
            if ($restoreFailures.Count) { throw $restoreFailures[0] }
        },
        { if (Test-Path -LiteralPath $themeFile) { Remove-Item -LiteralPath $themeFile } },
        { if ([string]::IsNullOrEmpty($clipboard)) { [SettingsUi]::ClearClipboard() } else { Set-Clipboard -Value $clipboard } },
        {
            # The disposable executable is removed by exact file path, without recursion.
            Remove-Item -LiteralPath $exe -ErrorAction SilentlyContinue
            Remove-Item -LiteralPath $otherCopy -ErrorAction SilentlyContinue
            Write-Output ('Evidence: ' + $OutputDirectory)
        }
    )) {
        try { & $cleanup } catch { $cleanupFailures += $_ }
    }
    if ($cleanupFailures.Count) { throw $cleanupFailures[0] }
}
