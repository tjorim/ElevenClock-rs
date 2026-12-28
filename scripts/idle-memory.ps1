# Experiment: memory of each build in versions/, idle, with Settings open and closed again.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms
. (Join-Path $PSScriptRoot 'rust-settings-ui.ps1')
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Mem {
    [StructLayout(LayoutKind.Sequential)] struct Info { public IntPtr Base, AllocBase; public uint AllocProtect; public ushort Partition; public IntPtr Size; public uint State, Protect, Type; }
    [DllImport("kernel32.dll")] static extern IntPtr VirtualQueryEx(IntPtr process, IntPtr address, out Info info, IntPtr size);
    // Committed MiB by kind, and the largest private allocations.
    public static string Regions(IntPtr process) {
        long at = 0; double priv = 0, mapped = 0, image = 0; Info i;
        var allocations = new Dictionary<long, long>();
        while (VirtualQueryEx(process, (IntPtr)at, out i, (IntPtr)Marshal.SizeOf(typeof(Info))) != IntPtr.Zero) {
            long size = (long)i.Size; if (size <= 0) break;
            if (i.State == 0x1000) {
                if (i.Type == 0x20000) { priv += size; long had; allocations.TryGetValue((long)i.AllocBase, out had); allocations[(long)i.AllocBase] = had + size; }
                else if (i.Type == 0x40000) mapped += size; else image += size;
            }
            at = (long)i.Base + size; if (at < 0) break;
        }
        var sizes = new List<long>(allocations.Values); sizes.Sort(); sizes.Reverse();
        var text = new StringBuilder(string.Format("private {0:N1} mapped {1:N1} image {2:N1}; largest private:", priv / 1048576, mapped / 1048576, image / 1048576));
        for (int n = 0; n < Math.Min(8, sizes.Count); n++) text.AppendFormat(" {0:N1}", sizes[n] / 1048576.0);
        return text.ToString();
    }
    delegate bool EnumProc(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr parameter);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    public static int Clocks(uint process) {
        int count = 0;
        EnumWindows((window, p) => { uint owner; GetWindowThreadProcessId(window, out owner); var t = new StringBuilder(128);
            if (owner == process && IsWindowVisible(window) && GetClassNameW(window, t, 128) > 0 && t.ToString() == "ElevenClock-rs.Overlay") count++; return true; }, IntPtr.Zero);
        return count;
    }
}
'@
$out = 'native-evidence/idle-memory'; New-Item -ItemType Directory $out -Force | Out-Null
$rows = @()
function Sample([string]$Version, [string]$State, $Process) {
    $Process.Refresh()
    $private = (Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess = $($Process.Id)").WorkingSetPrivate
    $row = [ordered]@{ version = $Version; state = $State; privateWS = [math]::Round($private / 1MB, 1); totalWS = [math]::Round($Process.WorkingSet64 / 1MB, 1)
        cpuMs = [int]$Process.TotalProcessorTime.TotalMilliseconds; commit = [math]::Round($Process.PrivateMemorySize64 / 1MB, 1); threads = $Process.Threads.Count; handles = $Process.HandleCount
        clocks = [Mem]::Clocks($Process.Id); modules = $Process.Modules.Count; regions = [Mem]::Regions($Process.Handle) }
    $script:rows += [pscustomobject]$row
    Write-Host ($row | ConvertTo-Json -Compress)
    $Process.Modules | Sort-Object ModuleName | ForEach-Object { "$($_.ModuleName) $([math]::Round($_.ModuleMemorySize / 1MB, 1))" } | Set-Content "$out/$Version-$State.modules.txt"
}
$data = Join-Path $env:LOCALAPPDATA 'ElevenClock-rs'
foreach ($round in 1, 2) {
    foreach ($folder in Get-ChildItem versions | Sort-Object Name) {
        Remove-Item (Join-Path $data 'preferences.dat') -ErrorAction SilentlyContinue
        $process = Start-Process (Join-Path $folder.FullName 'elevenclock-rs.exe') -ArgumentList '--startup' -PassThru
        try {
            Wait-Ui { [SettingsUi]::FindWindowW('ElevenClock-rs.Runtime.Host', [NullString]::Value) -ne [IntPtr]::Zero } 'the app' 30
            $hostWindow = [SettingsUi]::FindWindowW('ElevenClock-rs.Runtime.Host', [NullString]::Value)
            $name = "$($folder.Name)-r$round"
            Start-Sleep 10; Sample $name '1-idle10' $process
            Start-Sleep 20; Sample $name '2-idle30' $process
            [SettingsUi]::PostMessageW($hostWindow, 0x8002, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
            Wait-Ui { [SettingsUi]::Settings($process.Id) -ne [IntPtr]::Zero } 'Settings' 30
            Start-Sleep 4; Sample $name '3-settings' $process
            [SettingsUi]::PostMessageW([SettingsUi]::Settings($process.Id), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
            Wait-Ui { [SettingsUi]::Settings($process.Id) -eq [IntPtr]::Zero } 'Settings to close'
            Start-Sleep 4; Sample $name '4-closed4' $process
            Start-Sleep 26; Sample $name '5-closed30' $process
        } catch { Write-Host "$($folder.Name): $_" } finally {
            Get-Process elevenclock-rs -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
        }
    }
}
$rows | Export-Csv "$out/memory.csv" -NoTypeInformation
$rows | Format-Table version, state, privateWS, totalWS, cpuMs, commit, threads, handles, clocks, modules -AutoSize | Out-String -Width 200 | Write-Host
