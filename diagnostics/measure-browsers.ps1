param(
    [int]$LoadSeconds = 20,
    [int]$IdleSeconds = 30,
    [int]$CurrentSeconds = 15,
    [int]$WarmupSeconds = 0,
    [string]$ReuseProfilesRoot = '',
    [switch]$DisableEdgeExtensions,
    [switch]$SkipEdge,
    [string]$MiniExecutablePath = '',
    [string]$SearchUrl = 'https://www.bing.com/search?q=apprendre+Rust'
)

# Measures only the test instances. Existing Edge windows are never navigated or closed.
# Private working set = private physical RAM; private bytes = committed memory, not RAM.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
if (!('BrowserMeasureNative' -as [type])) { Add-Type @'
using System;
using System.Runtime.InteropServices;
public class BrowserMeasureNative {
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr hwnd, int id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool SetWindowText(IntPtr hwnd, string text);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr hwnd, uint message, IntPtr wparam, IntPtr lparam);
}
'@
}

$exe = Join-Path (Split-Path $PSScriptRoot -Parent) 'target\release\SimulNavigator.exe'
if ($MiniExecutablePath) { $exe = (Resolve-Path $MiniExecutablePath).Path }
$edgeExe = @(
    "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe",
    "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (!(Test-Path $exe) -or (!$SkipEdge -and !$edgeExe)) { throw 'Build the release executable and install Edge first.' }

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$tempRoot = if ($ReuseProfilesRoot) {
    $resolved = (Resolve-Path $ReuseProfilesRoot).Path
    if (!$resolved.StartsWith('C:\Windows\Temp\opencode\navigator-benchmark-')) {
        throw 'Only an existing benchmark test profile can be reused.'
    }
    $resolved
} else { Join-Path 'C:\Windows\Temp\opencode' "navigator-benchmark-$stamp" }
$script:miniProfile = Join-Path $tempRoot 'mini-profile'
$script:edgeProfile = Join-Path $tempRoot 'edge-profile'
if (!(Test-Path $tempRoot)) { $null = New-Item -ItemType Directory -Path $tempRoot }
$script:miniProcess = $null
$script:edgeProcess = $null
$script:windowSize = $null
$script:logicalCpus = [int](Get-CimInstance Win32_ComputerSystem).NumberOfLogicalProcessors
$url = $SearchUrl

function Get-Snapshot([string]$Group) {
    $processes = @(Get-CimInstance Win32_Process -Filter "Name='SimulNavigator.exe' OR Name='msedge.exe' OR Name='msedgewebview2.exe'")
    $selected = @{}
    foreach ($process in $processes) {
        $include = switch ($Group) {
            'CurrentEdge' { $process.Name -eq 'msedge.exe' }
            'Mini' {
                ($script:miniProcess -and $process.ProcessId -eq $script:miniProcess.Id) -or
                ($process.CommandLine -and $process.CommandLine.Contains($script:miniProfile))
            }
            'TestEdge' {
                ($script:edgeProcess -and $process.ProcessId -eq $script:edgeProcess.Id) -or
                ($process.CommandLine -and $process.CommandLine.Contains($script:edgeProfile))
            }
        }
        if ($include) { $selected[[int]$process.ProcessId] = $process }
    }
    do {
        $changed = $false
        foreach ($process in $processes) {
            if (!$selected.ContainsKey([int]$process.ProcessId) -and $selected.ContainsKey([int]$process.ParentProcessId)) {
                $selected[[int]$process.ProcessId] = $process
                $changed = $true
            }
        }
    } while ($changed)

    $counters = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process)
    $rows = @($counters | Where-Object { $selected.ContainsKey([int]$_.IDProcess) })
    $cpu = @{}
    foreach ($row in $rows) { $cpu[[int]$row.IDProcess] = [double]$row.PercentProcessorTime }
    $details = @($rows | ForEach-Object {
        $process = $selected[[int]$_.IDProcess]
        $role = if ($process.Name -eq 'SimulNavigator.exe') { 'Rust host' }
            elseif ($process.CommandLine -match '--type=renderer') { 'Renderer' }
            elseif ($process.CommandLine -match '--type=gpu-process') { 'GPU process' }
            elseif ($process.CommandLine -match '--type=utility') { 'Utility' }
            elseif ($process.CommandLine -match '--type=crashpad-handler') { 'Crash handler' }
            else { 'Browser runtime' }
        [PSCustomObject]@{
            PID = [int]$_.IDProcess
            Name = $process.Name
            Role = $role
            PrivateRamMiB = [math]::Round([double]$_.WorkingSetPrivate / 1MB, 2)
            ResidentMiB = [math]::Round([double]$_.WorkingSet / 1MB, 2)
            CommitMiB = [math]::Round([double]$_.PrivateBytes / 1MB, 2)
        }
    })
    return [PSCustomObject]@{
        Timestamp = [double]$counters[0].Timestamp_Sys100NS
        CpuTicks = $cpu
        ProcessCount = $rows.Count
        PrivateRamBytes = [double](($rows | Measure-Object WorkingSetPrivate -Sum).Sum)
        ResidentBytes = [double](($rows | Measure-Object WorkingSet -Sum).Sum)
        CommitBytes = [double](($rows | Measure-Object PrivateBytes -Sum).Sum)
        Details = $details
    }
}

function Measure-Group([string]$Group, [string]$Stage, [int]$Seconds, [scriptblock]$Action) {
    Write-Host "Measuring $Group / $Stage for $Seconds seconds..."
    $previous = Get-Snapshot $Group
    $timer = [System.Diagnostics.Stopwatch]::StartNew()
    if ($Action) { & $Action }
    $samples = @()
    while ($timer.Elapsed.TotalSeconds -lt $Seconds -or $samples.Count -eq 0) {
        $current = Get-Snapshot $Group
        $elapsed = ($current.Timestamp - $previous.Timestamp) / 10000000.0
        if ($elapsed -le 0) { Start-Sleep -Milliseconds 100; continue }
        $cpuDelta = 0.0
        foreach ($processId in $current.CpuTicks.Keys) {
            $old = if ($previous.CpuTicks.ContainsKey($processId)) { $previous.CpuTicks[$processId] } else { 0.0 }
            $cpuDelta += [math]::Max(0.0, $current.CpuTicks[$processId] - $old)
        }
        $samples += [PSCustomObject]@{
            Group = $Group
            Stage = $Stage
            ElapsedSeconds = [math]::Round($timer.Elapsed.TotalSeconds, 3)
            IntervalSeconds = $elapsed
            CpuPct = $cpuDelta / 10000000.0 / $elapsed / $script:logicalCpus * 100.0
            PrivateRamMiB = $current.PrivateRamBytes / 1MB
            ResidentMiB = $current.ResidentBytes / 1MB
            CommitMiB = $current.CommitBytes / 1MB
            Processes = $current.ProcessCount
        }
        $previous = $current
        if ($timer.Elapsed.TotalSeconds -lt $Seconds) { Start-Sleep -Milliseconds 1000 }
    }
    $duration = ($samples | Measure-Object IntervalSeconds -Sum).Sum
    $weightedCpu = ($samples | ForEach-Object { $_.CpuPct * $_.IntervalSeconds } | Measure-Object -Sum).Sum / $duration
    return [PSCustomObject]@{
        Group = $Group
        Stage = $Stage
        Seconds = [math]::Round($duration, 2)
        CpuAvgPct = [math]::Round($weightedCpu, 3)
        CpuPeakPct = [math]::Round(($samples | Measure-Object CpuPct -Maximum).Maximum, 3)
        PrivateRamAvgMiB = [math]::Round(($samples | Measure-Object PrivateRamMiB -Average).Average, 2)
        PrivateRamPeakMiB = [math]::Round(($samples | Measure-Object PrivateRamMiB -Maximum).Maximum, 2)
        ResidentAvgMiB = [math]::Round(($samples | Measure-Object ResidentMiB -Average).Average, 2)
        CommitAvgMiB = [math]::Round(($samples | Measure-Object CommitMiB -Average).Average, 2)
        MaxProcesses = ($samples | Measure-Object Processes -Maximum).Maximum
        LastBreakdown = $current.Details
        Samples = $samples
    }
}

function Start-MiniSearch {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $exe
    $info.UseShellExecute = $false
    $info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER'] = $script:miniProfile
    $script:miniProcess = [System.Diagnostics.Process]::Start($info)
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    $address = $null
    $nativeAddress = [IntPtr]::Zero
    do {
        $script:miniProcess.Refresh()
        if ($script:miniProcess.HasExited) { throw 'The mini browser exited unexpectedly.' }
        if ($script:miniProcess.MainWindowHandle -ne 0) {
            $root = [System.Windows.Automation.AutomationElement]::FromHandle($script:miniProcess.MainWindowHandle)
            $nativeAddress = [BrowserMeasureNative]::GetDlgItem($script:miniProcess.MainWindowHandle, 1001)
            $condition = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty, 'Recherche ou adresse web')
            $address = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
        }
        if (!$address -and $nativeAddress -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 100 }
    } while (!$address -and $nativeAddress -eq [IntPtr]::Zero -and [DateTime]::UtcNow -lt $deadline)
    if ($nativeAddress -ne [IntPtr]::Zero) {
        $null = [BrowserMeasureNative]::SetWindowText($nativeAddress, $url)
        $button = [BrowserMeasureNative]::GetDlgItem($script:miniProcess.MainWindowHandle, 1003)
        $null = [BrowserMeasureNative]::SendMessage($button, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero)
    } elseif ($address) {
        $address.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($url)
        $condition = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty, 'Rechercher')
        $button = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
        $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    } else { throw 'Cannot find the mini browser search field.' }
    $bounds = $root.Current.BoundingRectangle
    $script:windowSize = @($bounds.Width, $bounds.Height)
}

function Stop-TestInstance([string]$Group, $Process) {
    if (!$Process) { return }
    $startedAt = $Process.StartTime
    $owned = (Get-Snapshot $Group).Details
    $Process.Refresh()
    if (!$Process.HasExited) {
        $null = $Process.CloseMainWindow()
        if (!$Process.WaitForExit(10000)) { Stop-Process -Id $Process.Id -ErrorAction SilentlyContinue }
    }
    # Only children of our isolated test instance, not the user's existing browser.
    foreach ($entry in $owned) {
        $leftover = Get-Process -Id $entry.PID -ErrorAction SilentlyContinue
        if ($leftover -and $leftover.StartTime -ge $startedAt) {
            Stop-Process -Id $entry.PID -ErrorAction SilentlyContinue
        }
    }
}

$machine = Get-CimInstance Win32_ComputerSystem
$processor = Get-CimInstance Win32_Processor | Select-Object -First 1
$os = Get-CimInstance Win32_OperatingSystem
$results = @()
$titles = @{}
try {
    if ($CurrentSeconds -gt 0 -and @(Get-Process msedge -ErrorAction SilentlyContinue).Count -gt 0) {
        $results += Measure-Group 'CurrentEdge' 'Existing session, idle' $CurrentSeconds
    }
    $results += Measure-Group 'Mini' 'Startup and page loading' $LoadSeconds { Start-MiniSearch }
    $script:miniProcess.Refresh()
    $titles['Mini'] = $script:miniProcess.MainWindowTitle
    if ($titles['Mini'] -like 'Accueil*') { throw 'The test page did not open in the mini browser.' }
    if ($WarmupSeconds -gt 0) { Start-Sleep -Seconds $WarmupSeconds }
    $results += Measure-Group 'Mini' 'Page loaded, idle' $IdleSeconds
    Stop-TestInstance 'Mini' $script:miniProcess

    if (!$SkipEdge) {
    $results += Measure-Group 'TestEdge' 'Startup and page loading' $LoadSeconds {
        $info = New-Object System.Diagnostics.ProcessStartInfo
        $info.FileName = $edgeExe
        $info.UseShellExecute = $false
        $extensionFlag = if ($DisableEdgeExtensions) { ' --disable-extensions' } else { '' }
        $info.Arguments = "--user-data-dir=`"$script:edgeProfile`" --no-first-run --no-default-browser-check --new-window --window-size=1100,760$extensionFlag `"$url`""
        $script:edgeProcess = [System.Diagnostics.Process]::Start($info)
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        do {
            $script:edgeProcess.Refresh()
            if ($script:edgeProcess.MainWindowHandle -ne 0) { break }
            Start-Sleep -Milliseconds 100
        } while ([DateTime]::UtcNow -lt $deadline)
        if ($script:edgeProcess.MainWindowHandle -ne 0 -and $script:windowSize) {
            $root = [System.Windows.Automation.AutomationElement]::FromHandle($script:edgeProcess.MainWindowHandle)
            $transform = $root.GetCurrentPattern([System.Windows.Automation.TransformPattern]::Pattern)
            if ($transform.Current.CanResize) { $transform.Resize($script:windowSize[0], $script:windowSize[1]) }
        }
    }
    $script:edgeProcess.Refresh()
    $titles['TestEdge'] = $script:edgeProcess.MainWindowTitle
    if ($WarmupSeconds -gt 0) { Start-Sleep -Seconds $WarmupSeconds }
    $script:edgeProcess.Refresh()
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($script:edgeProcess.MainWindowHandle)
    $condition = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::TabItem)
    $edgeTabs = @($root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $condition) | ForEach-Object { $_.Current.Name })
    $results += Measure-Group 'TestEdge' 'Page loaded, idle' $IdleSeconds
    $edgeTabsAfter = @($root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $condition) | ForEach-Object { $_.Current.Name })
    Stop-TestInstance 'TestEdge' $script:edgeProcess
    }

    $report = [PSCustomObject]@{
        MeasuredAt = (Get-Date).ToString('o')
        Processor = $processor.Name.Trim()
        LogicalProcessors = $script:logicalCpus
        TotalRamMiB = [math]::Round([double]$machine.TotalPhysicalMemory / 1MB, 2)
        AvailableRamBeforeMiB = [math]::Round([double]$os.FreePhysicalMemory / 1024, 2)
        EdgeVersion = if ($edgeExe) { (Get-Item $edgeExe).VersionInfo.ProductVersion } else { $null }
        WebView2Version = (Get-ChildItem "${env:ProgramFiles(x86)}\Microsoft\EdgeWebView\Application" -Directory | Where-Object Name -Match '^\d+\.' | Sort-Object LastWriteTime -Descending | Select-Object -First 1).Name
        Page = $url
        MiniExecutable = $exe
        Titles = $titles
        TestProfiles = $tempRoot
        ProfilesAlreadyInitialized = [bool]$ReuseProfilesRoot
        ExtraWarmupSeconds = $WarmupSeconds
        WindowSize = $script:windowSize
        EdgeTabItems = $edgeTabs
        EdgeTabItemsAfter = $edgeTabsAfter
        EdgeExtensionsDisabled = [bool]$DisableEdgeExtensions
        SingleTabComparisonValid = if ($SkipEdge) { $null } else { $edgeTabs.Count -eq 1 -and $edgeTabsAfter.Count -eq 1 }
        Method = 'Sequential isolated-profile tests. CPU is a percentage of the whole machine. Private working set excludes shared pages. Sampling roughly 1 second, startup first interval includes UI setup. One run; not a statistically conclusive benchmark. Existing Edge windows are not modified.'
        Results = $results
    }
    $report | ConvertTo-Json -Depth 8 | Set-Content (Join-Path $PSScriptRoot "ram-cpu-results-$stamp.json") -Encoding UTF8
    $results | ForEach-Object { $_.Samples } | Export-Csv (Join-Path $PSScriptRoot "ram-cpu-samples-$stamp.csv") -NoTypeInformation -Encoding UTF8
    $results | Select-Object Group, Stage, Seconds, PrivateRamAvgMiB, PrivateRamPeakMiB, CpuAvgPct, CpuPeakPct, MaxProcesses | Format-Table -AutoSize
    if (!$SkipEdge -and !$report.SingleTabComparisonValid) {
        Write-Warning 'Edge had more than one tab, or tab counting was unavailable. Do not treat this run as a valid single-tab comparison.'
    }
    Write-Host "Result files: $PSScriptRoot"
} finally {
    foreach ($test in @(@('Mini', $script:miniProcess), @('TestEdge', $script:edgeProcess))) {
        if ($test[1] -and !$test[1].HasExited) { Stop-TestInstance $test[0] $test[1] }
    }
}
