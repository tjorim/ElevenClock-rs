# Resource sampler for the Settings UI experiment.
# Accepts any process name. Reports private working set, private commit, CPU and
# time from launch to the first visible top-level window, observed from outside so
# every candidate is timed the same way. A visible window may not have painted yet.
# Does not start the shipping elevenclock-rs app.
param(
    [int]$Runs = 5,
    [int]$IdleSeconds = 60,
    [int]$IntervalSeconds = 5,
    [string[]]$Only = @('settings-win32', 'settings-gpui'),
    [string]$OutputDirectory = ''
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $OutputDirectory) {
    $OutputDirectory = Join-Path $root 'results'
}
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null

$candidates = @(
    @{ Name = 'settings-win32'; Path = Join-Path $root 'target\release\settings-win32.exe'; Extra = @() },
    @{ Name = 'settings-winui'; Path = Join-Path $root 'target\release\settings-winui.exe'; Extra = @() },
    @{ Name = 'settings-winui-sc'; Path = Join-Path $root 'target\release\settings-winui-sc.exe'; Extra = @() },
    @{ Name = 'settings-gpui'; Path = Join-Path $root 'target\release\settings-gpui.exe'; Extra = @() }
) | Where-Object { $Only -contains $_.Name }

function Get-PrivateWorkingSet([int]$ProcessId) {
    $counter = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $ProcessId" -ErrorAction SilentlyContinue
    if (-not $counter) { return $null }
    return [int64]$counter.WorkingSetPrivate
}

function Measure-Start([string]$Exe, [string[]]$Extra) {
    $ready = Join-Path $env:TEMP ("ec-ready-" + [guid]::NewGuid().ToString() + ".txt")
    if (Test-Path $ready) { Remove-Item $ready -Force }
    $args = @('--ready-file', $ready) + $Extra
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $proc = Start-Process -FilePath $Exe -ArgumentList $args -PassThru
    $deadline = [datetime]::UtcNow.AddSeconds(30)
    while ($proc.MainWindowHandle -eq 0 -and [datetime]::UtcNow -lt $deadline -and -not $proc.HasExited) {
        Start-Sleep -Milliseconds 5
        $proc.Refresh()
    }
    $sw.Stop()
    return [pscustomobject]@{
        Process = $proc
        Milliseconds = $sw.Elapsed.TotalMilliseconds
        Ready = (-not $proc.HasExited -and $proc.MainWindowHandle -ne 0)
        ReadyFile = $ready
        Exited = $proc.HasExited
    }
}

function Stop-Candidate($proc, $readyFile) {
    if ($proc -and -not $proc.HasExited) {
        $proc.CloseMainWindow() | Out-Null
        if (-not $proc.WaitForExit(3000)) {
            Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
            $proc.WaitForExit(3000) | Out-Null
        }
    }
    if ($readyFile -and (Test-Path $readyFile)) { Remove-Item $readyFile -Force -ErrorAction SilentlyContinue }
}

function Stats($values) {
    $sorted = @($values | Where-Object { $_ -ne $null } | Sort-Object)
    if (-not $sorted.Count) { return @{ median = $null; min = $null; max = $null } }
    $mid = [int][math]::Floor(($sorted.Count - 1) / 2)
    if ($sorted.Count % 2 -eq 1) { $median = $sorted[$mid] }
    else { $median = ($sorted[$mid] + $sorted[$mid + 1]) / 2 }
    return @{ median = $median; min = $sorted[0]; max = $sorted[-1] }
}

$os = Get-CimInstance Win32_OperatingSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$gpu = Get-CimInstance Win32_VideoController | Select-Object -First 1
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$meta = [ordered]@{
    captured_at = (Get-Date).ToString('o')
    os = "$($os.Caption) $($os.Version) $($os.OSArchitecture)"
    cpu = $cpu.Name
    logical_processors = [Environment]::ProcessorCount
    ram_mb = [int]($os.TotalVisibleMemorySize / 1024)
    gpu = $gpu.Name
    rustc = (rustc --version)
}
$meta | ConvertTo-Json | Set-Content (Join-Path $OutputDirectory "$stamp-machine.json")

$summary = @()
foreach ($candidate in $candidates) {
    if (-not (Test-Path $candidate.Path)) {
        Write-Warning "Missing $($candidate.Path); skip $($candidate.Name)"
        continue
    }
    $starts = @(); $working = @(); $commit = @(); $cpuShares = @(); $afterCloseWs = @(); $afterExit = @(); $readyFails = 0

    for ($run = 1; $run -le $Runs; $run++) {
        Write-Host "$($candidate.Name) run $run/$Runs"
        $start = Measure-Start $candidate.Path $candidate.Extra
        if (-not $start.Ready) { $readyFails++ }
        $starts += $start.Milliseconds
        if ($start.Exited -or -not $start.Ready) {
            Stop-Candidate $start.Process $start.ReadyFile
            Get-Process -Name 'settings-winui','settings-winui-sc' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
            continue
        }
        Start-Sleep -Seconds 2
        $procId = $start.Process.Id
        $wsSamples = @(); $commitSamples = @()
        $cpu0 = (Get-Process -Id $procId).TotalProcessorTime.TotalMilliseconds
        $wall0 = [Diagnostics.Stopwatch]::StartNew()
        $idleDeadline = [datetime]::UtcNow.AddSeconds($IdleSeconds)
        while ([datetime]::UtcNow -lt $idleDeadline -and -not $start.Process.HasExited) {
            $ws = Get-PrivateWorkingSet $procId
            $cm = (Get-Process -Id $procId -ErrorAction SilentlyContinue).PrivateMemorySize64
            if ($null -ne $ws) { $wsSamples += $ws }
            if ($null -ne $cm) { $commitSamples += $cm }
            Start-Sleep -Seconds $IntervalSeconds
            $start.Process.Refresh()
        }
        $wall0.Stop()
        $cpu1 = $cpu0
        try { $cpu1 = (Get-Process -Id $procId).TotalProcessorTime.TotalMilliseconds } catch {}
        $logical = [Environment]::ProcessorCount
        $cpuPct = if ($wall0.Elapsed.TotalMilliseconds -gt 0) {
            (($cpu1 - $cpu0) / ($wall0.Elapsed.TotalMilliseconds * $logical)) * 100
        } else { 0 }
        if ($wsSamples.Count) { $working += ($wsSamples | Measure-Object -Average).Average }
        if ($commitSamples.Count) { $commit += ($commitSamples | Measure-Object -Average).Average }
        $cpuShares += $cpuPct

        $start.Process.CloseMainWindow() | Out-Null
        Start-Sleep -Seconds 2
        $start.Process.Refresh()
        if (-not $start.Process.HasExited) {
            $after = Get-PrivateWorkingSet $procId
            if ($null -ne $after) { $afterCloseWs += $after }
        } else {
            $afterCloseWs += 0
        }
        Stop-Candidate $start.Process $start.ReadyFile
        Start-Sleep -Seconds 1
        $left = @(Get-Process -Name $candidate.Name -ErrorAction SilentlyContinue)
        $afterExit += $left.Count
    }

    $row = [ordered]@{
        candidate = $candidate.Name
        ready_failures = $readyFails
        start_ms = Stats $starts
        private_working_set = Stats $working
        private_commit = Stats $commit
        idle_cpu_percent = Stats $cpuShares
        after_close_working_set = Stats $afterCloseWs
        leftover_processes_after_exit = if ($afterExit.Count) { ($afterExit | Measure-Object -Maximum).Maximum } else { $null }
        exe_bytes = (Get-Item $candidate.Path).Length
    }
    $summary += [pscustomobject]$row
    $row | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $OutputDirectory "$stamp-$($candidate.Name).json")
}

$summary | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $OutputDirectory "$stamp-summary.json")
$summary | ConvertTo-Json -Depth 6
