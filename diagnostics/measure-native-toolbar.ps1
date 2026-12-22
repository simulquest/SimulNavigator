param(
    [string]$BeforeExecutable = 'C:\Windows\Temp\opencode\native-toolbar-before\mini-navigator.exe',
    [int]$Port = 8766,
    [int]$IdleSeconds = 30
)

# Comparaison séquentielle A/B/B/A, avec profils neufs et page locale identique.
# Ne modifie ni ne ferme le navigateur habituel de l'utilisateur.
$ErrorActionPreference = 'Stop'
$before = (Resolve-Path $BeforeExecutable).Path
$after = (Resolve-Path (Join-Path $PSScriptRoot '..\target\release\SimulNavigator.exe')).Path
$serverFile = Join-Path $PSScriptRoot 'serve-test-page.ps1'
$server = Start-Process (Join-Path $PSHOME 'powershell.exe') -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$serverFile`" -Port $Port -DurationSeconds 1800" -WindowStyle Hidden -PassThru
$url = "http://127.0.0.1:$Port/a"
$runs = @()
try {
    $ready = $false
    for ($attempt = 0; $attempt -lt 30; $attempt++) {
        try { $ready = (Invoke-WebRequest $url -UseBasicParsing -TimeoutSec 2).StatusCode -eq 200 } catch { }
        if ($ready) { break }
        Start-Sleep -Seconds 1
    }
    if (!$ready) { throw 'Le serveur de test local ne répond pas.' }
    & (Join-Path $PSScriptRoot 'test-native-toolbar.ps1') -BaseUrl "http://127.0.0.1:$Port" -SkipKeyboard
    foreach ($version in @('Before', 'After', 'After', 'Before')) {
        $exe = if ($version -eq 'Before') { $before } else { $after }
        $existing = @(Get-ChildItem $PSScriptRoot -Filter 'ram-cpu-results-*.json' | ForEach-Object FullName)
        & (Join-Path $PSScriptRoot 'measure-browsers.ps1') -SkipEdge -CurrentSeconds 0 -MiniExecutablePath $exe -SearchUrl $url -LoadSeconds 20 -WarmupSeconds 10 -IdleSeconds $IdleSeconds
        $file = Get-ChildItem $PSScriptRoot -Filter 'ram-cpu-results-*.json' | Where-Object { $_.FullName -notin $existing } | Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if (!$file) { throw 'Aucun résultat de mesure créé.' }
        $data = Get-Content $file.FullName -Raw | ConvertFrom-Json
        if ($data.Titles.Mini -notlike 'Test A*') { throw 'La page identique attendue ne figure pas dans le titre.' }
        $idle = $data.Results | Where-Object { $_.Group -eq 'Mini' -and $_.Stage -eq 'Page loaded, idle' }
        if (@($idle.Samples).Count -lt 10) { throw 'Échantillonnage insuffisant : la machine est trop lente pour une mesure fiable.' }
        $runs += [PSCustomObject]@{
            Version=$version
            File=$file.Name
            PrivateRamAvgMiB=$idle.PrivateRamAvgMiB
            CpuAvgPct=$idle.CpuAvgPct
            Renderers=@($idle.LastBreakdown | Where-Object Role -eq 'Renderer').Count
            Processes=$idle.MaxProcesses
        }
    }
    $beforeRam = ($runs | Where-Object Version -eq 'Before' | Measure-Object PrivateRamAvgMiB -Average).Average
    $afterRam = ($runs | Where-Object Version -eq 'After' | Measure-Object PrivateRamAvgMiB -Average).Average
    $summary = [PSCustomObject]@{
        MeasuredAt=(Get-Date).ToString('o')
        Page=$url
        Method='Sequential A/B/B/A, fresh isolated profiles, same static page, all WebView2 children included. Two runs per version; indicative, not statistically conclusive.'
        BeforePrivateRamMiB=[math]::Round($beforeRam,2)
        AfterPrivateRamMiB=[math]::Round($afterRam,2)
        SavedMiB=[math]::Round($beforeRam-$afterRam,2)
        SavedPercent=[math]::Round(100*($beforeRam-$afterRam)/$beforeRam,2)
        Runs=$runs
    }
    $summary | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $PSScriptRoot 'native-toolbar-ram-comparison.json') -Encoding UTF8
    $runs | Format-Table -AutoSize
    $summary | Select-Object BeforePrivateRamMiB,AfterPrivateRamMiB,SavedMiB,SavedPercent | Format-List
} finally {
    try { $null = Invoke-WebRequest "http://127.0.0.1:$Port/stop" -UseBasicParsing -TimeoutSec 2 } catch { }
    if (!$server.HasExited -and !$server.WaitForExit(5000)) { Stop-Process -Id $server.Id -ErrorAction SilentlyContinue }
}
