param(
    [int]$Samples = 10,
    [int]$IdleSeconds = 60,
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\shortcutbuddy-r.exe')
)

$ErrorActionPreference = 'Stop'

$exePath = (Resolve-Path $Exe).Path
$root = Join-Path $env:TEMP ("opencode\sb-perf-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root -Force | Out-Null
$log = Join-Path $root 'perf.log'
$app = $null
$previousLocalAppData = $env:LOCALAPPDATA
$previousPerfLog = $env:SHORTCUTBUDDY_PERF_LOG
try {
    $env:LOCALAPPDATA = $root
    $env:SHORTCUTBUDDY_PERF_LOG = $log
    $app = Start-Process -FilePath $exePath -WorkingDirectory (Split-Path $exePath) -PassThru

    $startupUs = $null
    $deadline = (Get-Date).AddSeconds(20)
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 50
        if (Test-Path $log) {
            $line = Get-Content $log | Where-Object { $_ -like 'startup_us*' } | Select-Object -First 1
            if ($line) {
                $startupUs = [double]($line -split "`t")[1]
                break
            }
        }
    }
    if ($null -eq $startupUs) { throw 'startup_us was not recorded within 20 seconds' }

    Start-Sleep -Seconds 8
    $app.Refresh()
    $cpuBefore = $app.TotalProcessorTime.TotalSeconds
    $wallBefore = Get-Date
    Start-Sleep -Seconds $IdleSeconds
    $app.Refresh()
    $cpuAfter = $app.TotalProcessorTime.TotalSeconds
    $wallSeconds = ((Get-Date) - $wallBefore).TotalSeconds
    $idleCpuPercent = ($cpuAfter - $cpuBefore) / $wallSeconds * 100.0
    $workingSetMb = $app.WorkingSet64 / 1MB
    $privateMb = $app.PrivateMemorySize64 / 1MB

    $app.Refresh()
    $cpuBeforeOverlay = $app.TotalProcessorTime.TotalSeconds
    $overlayBefore = Get-Date
    $trigger = "$log.trigger"
    for ($i = 0; $i -lt $Samples; $i++) {
        Set-Content -LiteralPath $trigger -Value 'show'
        Start-Sleep -Milliseconds 850
    }
    $app.Refresh()
    $overlaySeconds = ((Get-Date) - $overlayBefore).TotalSeconds
    $overlayCpuPercent = ($app.TotalProcessorTime.TotalSeconds - $cpuBeforeOverlay) / $overlaySeconds * 100.0

    Start-Sleep -Milliseconds 300
    $overlayUs = @(Get-Content $log | Where-Object { $_ -like 'overlay_us*' } | ForEach-Object { [double](($_ -split "`t")[1]) } | Sort-Object)
    $medianUs = if ($overlayUs.Count -gt 0) { $overlayUs[[int][math]::Floor(($overlayUs.Count - 1) / 2)] } else { $null }
    $result = [ordered]@{
        startup_ms = [math]::Round($startupUs / 1000.0, 1)
        idle_cpu_percent_of_one_core = [math]::Round($idleCpuPercent, 3)
        idle_working_set_mb = [math]::Round($workingSetMb, 1)
        idle_private_mb = [math]::Round($privateMb, 1)
        overlay_samples = $overlayUs.Count
        overlay_median_ms = if ($null -ne $medianUs) { [math]::Round($medianUs / 1000.0, 1) } else { $null }
        overlay_max_ms = if ($overlayUs.Count -gt 0) { [math]::Round($overlayUs[-1] / 1000.0, 1) } else { $null }
        overlay_cpu_percent_of_one_core = [math]::Round($overlayCpuPercent, 3)
    }
    $result | ConvertTo-Json
} finally {
    $env:LOCALAPPDATA = $previousLocalAppData
    $env:SHORTCUTBUDDY_PERF_LOG = $previousPerfLog
    if ($null -ne $app -and -not $app.HasExited) {
        Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
    }
    Start-Sleep -Milliseconds 500
    Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}
