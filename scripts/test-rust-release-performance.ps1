# Compares release executables on one disposable Windows desktop.
param(
    [Parameter(Mandatory)][string]$Clock,
    [Parameter(Mandatory)][string]$Blurt,
    [Parameter(Mandatory)][string]$SlickClock,
    [ValidateRange(10, 3600)][int]$IdleSeconds = 30,
    [string]$OutputDirectory = 'native-evidence/release-performance',
    [switch]$DisposableAccount
)
$ErrorActionPreference = 'Stop'
if (!$DisposableAccount) { throw 'Use this benchmark only in a disposable Windows account' }
if (Get-Process -Name elevenclock-rs, blurt, slickclock -ErrorAction SilentlyContinue) {
    throw 'Close all clock and command-bar processes before benchmarking'
}
. (Join-Path $PSScriptRoot 'rust-settings-ui.ps1')
New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null
$output = (Resolve-Path -LiteralPath $OutputDirectory).Path
$summary = Join-Path $output 'results.json'
$previousAppData = $env:APPDATA
$tempProfile = Join-Path ([IO.Path]::GetTempPath()) "release-performance-$([guid]::NewGuid().ToString('N'))"
$clockHostClass = 'ElevenClock-rs.Runtime.Host'
$slickHostClass = 'SlickClockHost'
$barClass = 'BlurtBar'
$clockArgs = @{
    Exe = (Resolve-Path -LiteralPath $Clock).Path; Profile = 'release'; Startup = $true
    Clock = $true; Bar = $false; HostClass = $clockHostClass
}
$blurtArgs = @{
    Exe = (Resolve-Path -LiteralPath $Blurt).Path; Profile = 'small'; Startup = $false
    Clock = $false; Bar = $true; HostClass = $barClass
}
$slickArgs = @{
    Exe = (Resolve-Path -LiteralPath $SlickClock).Path; Profile = 'small'; Startup = $true
    HostClass = $slickHostClass
}
$cases = @(
    ($clockArgs + @{ Label = 'elevenclock-rs' }),
    ($blurtArgs + @{ Label = 'blurt' }),
    ($slickArgs + @{ Label = 'slickclock-clock'; Clock = $true; Bar = $false }),
    ($slickArgs + @{ Label = 'slickclock-bar'; Clock = $false; Bar = $true }),
    ($slickArgs + @{ Label = 'slickclock-both'; Clock = $true; Bar = $true }),
    ($slickArgs + @{ Label = 'slickclock-neither'; Clock = $false; Bar = $false })
)
$results = [Collections.Generic.List[object]]::new()
$failed = [Collections.Generic.List[string]]::new()
$commit = (& git rev-parse HEAD).Trim()

function Get-HostWindow([Diagnostics.Process]$App, [string]$Class) {
    $window = [SettingsUi]::FindWindowW($Class, [NullString]::Value)
    if ($window -ne [IntPtr]::Zero) {
        $owner = [uint32]0
        [void][SettingsUi]::GetWindowThreadProcessId($window, [ref]$owner)
        if ($owner -eq $App.Id) { return $window }
    }
    [IntPtr]::Zero
}

function Wait-Startup([Diagnostics.Process]$App, $Case, [Diagnostics.Stopwatch]$Timer) {
    do {
        if ($App.HasExited) { throw "Process exited during startup with code $($App.ExitCode)" }
        $hostWindow = Get-HostWindow $App $Case.HostClass
        $clockReady = !$Case.Clock -or [SettingsUi]::Clock($App.Id) -ne [IntPtr]::Zero
        $barReady = !$Case.Bar -or [SettingsUi]::WindowOfClass($App.Id, $barClass) -ne [IntPtr]::Zero
        if ($hostWindow -ne [IntPtr]::Zero -and $clockReady -and $barReady) { return $hostWindow }
        Start-Sleep -Milliseconds 5
    } while ($Timer.Elapsed.TotalSeconds -lt 20)
    throw "Startup timed out waiting for $($Case.Label). Host found: $($hostWindow -ne [IntPtr]::Zero). Clock ready: $clockReady. Bar ready: $barReady."
}

function Assert-DisabledComponents([Diagnostics.Process]$App, $Case) {
    if (!$Case.Clock -and (Get-HostWindow $App $clockHostClass) -ne [IntPtr]::Zero) {
        throw 'A disabled clock created its runtime host'
    }
    if (!$Case.Bar -and (Get-HostWindow $App $barClass) -ne [IntPtr]::Zero) {
        throw 'A disabled command bar created a window'
    }
}

try {
    foreach ($case in $cases) {
        $app = $null
        $name = [IO.Path]::GetFileNameWithoutExtension($case.Exe)
        $item = Get-Item -LiteralPath $case.Exe
        $row = [ordered]@{
            application = $case.Label; profile = $case.Profile; executableBytes = $item.Length
            sha256 = (Get-FileHash -LiteralPath $case.Exe -Algorithm SHA256).Hash
            startupMs = $null; idleCpuPercentOfMachine = $null; privateMiBMax = $null
            idleProcessesStarted = $null; exitCode = $null; failure = $null
        }
        try {
            $env:APPDATA = Join-Path $tempProfile $case.Label
            if ($case.HostClass -eq $slickHostClass) {
                $profile = Join-Path $env:APPDATA 'SlickClock'
                New-Item -ItemType Directory -Path $profile -Force | Out-Null
                $settings = @{
                    version = 1; clock = $case.Clock; command_bar = $case.Bar; welcomed = $true
                    options = @{ auto_hide = $false }
                } | ConvertTo-Json
                [IO.File]::WriteAllText((Join-Path $profile 'settings.json'), $settings)
            }
            $start = @{ FilePath = $case.Exe; PassThru = $true }
            if ($case.Startup) { $start.ArgumentList = '--startup' }
            $timer = [Diagnostics.Stopwatch]::StartNew()
            $app = Start-Process @start
            $hostWindow = Wait-Startup $app $case $timer
            $row.startupMs = [math]::Round($timer.Elapsed.TotalMilliseconds, 1)
            Assert-DisabledComponents $app $case

            Start-Sleep -Seconds 3 # Let the initial window paints and process counters settle.
            $idle = & "$PSScriptRoot/measure-rust-resources.ps1" -ProcessName $name -Label $case.Label `
                -Workload 'Idle after startup' -DurationSeconds $IdleSeconds -IntervalSeconds 5 -OutputDirectory $output |
                ConvertFrom-Json
            $row.idleCpuPercentOfMachine = $idle.cpuPercentOfMachine
            $row.privateMiBMax = $idle.privateMiBMax
            $row.idleProcessesStarted = $idle.processesStarted
            if (!$idle.complete -or $app.HasExited) { throw 'The app or resource sampler stopped during the idle window' }
            Assert-DisabledComponents $app $case
            if (!$case.Clock -and !$case.Bar -and $idle.processesStarted -ne 0) {
                throw 'SlickClock started a process with both components off'
            }

            # The normal close request exercises teardown before the next case.
            if (![SettingsUi]::PostMessageW($hostWindow, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) -or
                !$app.WaitForExit(20000) -or $app.ExitCode -ne 0) {
                throw 'The app did not exit cleanly after the idle sample'
            }
            Wait-Ui { !(Get-Process -Name $name -ErrorAction SilentlyContinue) } "cleanup of $name helpers"
        } catch {
            $row.failure = "$_"
            $failed.Add($case.Label)
        } finally {
            if ($app) {
                if ($app.HasExited) { $row.exitCode = $app.ExitCode }
                else {
                    $app.Kill($true)
                    [void]$app.WaitForExit(5000)
                }
                $app.Dispose()
            }
            $results.Add([pscustomobject]$row)
            Write-Host ($row | ConvertTo-Json -Compress)
        }
    }
} finally {
    $env:APPDATA = $previousAppData
    Remove-Item -LiteralPath $tempProfile -Recurse -Force -ErrorAction SilentlyContinue
    [ordered]@{ commit = $commit; idleSeconds = $IdleSeconds; measurements = $results } |
        ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $summary -Encoding utf8
    if ($env:GITHUB_STEP_SUMMARY) {
        @(
            '## Windows release performance'
            ''
            "| Application | Startup (ms) | Idle CPU (% of machine) | Peak private MiB | EXE bytes | Result |"
            "| --- | ---: | ---: | ---: | ---: | --- |"
            foreach ($row in $results) {
                $status = if ($row.failure) { 'Failed' } else { 'Complete' }
                "| $($row.application) | $($row.startupMs) | $($row.idleCpuPercentOfMachine) | $($row.privateMiBMax) | $($row.executableBytes) | $status |"
            }
        ) | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY
    }
}
if ($failed.Count) { throw "Release performance measurement failed for $($failed -join ', ')" }
