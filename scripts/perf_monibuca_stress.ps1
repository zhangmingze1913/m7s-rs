param(
    [string]$Binary = "target\release\m7s-rs-perf.exe",
    [string]$Config = "config\perf_stress.toml",
    [int]$Push = 100,
    [int]$Pull = 500,
    [int]$HoldSeconds = 30,
    [string]$PushFile = "data\bench\h264a.flv",
    [int]$ReadyTimeout = 120
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not (Test-Path $Binary)) { throw "$Binary not found" }
if (-not (Test-Path "tools\stress\stress.exe")) { throw "official stress.exe missing under tools\stress" }
$pushFileAbs = (Resolve-Path $PushFile).Path

function Stop-TestProcesses {
    Get-Process m7s-rs*, stress -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 2
}
function Get-StressStatus {
    try { (Invoke-RestMethod -Uri "http://127.0.0.1:8787/api/stress/status" -TimeoutSec 5).data } catch { $null }
}

Stop-TestProcesses
if (Get-NetTCPConnection -LocalPort 8180 -State Listen -ErrorAction SilentlyContinue) {
    throw "8180 busy; clean environment required"
}
netsh int ipv4 set dynamicport tcp start=20000 num=40000 | Out-Null

$pushJson = @{ remoteURL = "rtmp://127.0.0.1:1935/live/stress_%d"; presetFile = $pushFileAbs } | ConvertTo-Json -Compress
$pullJson = @{ remoteURL = "http://127.0.0.1:8180/flv/live/stress_0.flv" } | ConvertTo-Json -Compress
$stressDir = (Resolve-Path "tools\stress").Path
[IO.File]::WriteAllText("$stressDir\push.json", $pushJson, (New-Object System.Text.UTF8Encoding($false)))
[IO.File]::WriteAllText("$stressDir\pull.json", $pullJson, (New-Object System.Text.UTF8Encoding($false)))

$server = $null
$stress = $null
try {
    $server = Start-Process -FilePath $Binary `
        -ArgumentList "--config $Config --duration 600" `
        -PassThru -RedirectStandardOutput "perf-stress-server.out" -RedirectStandardError "perf-stress-server.err"
    Start-Sleep -Seconds 2
    $stress = Start-Process -FilePath "tools\stress\stress.exe" `
        -ArgumentList "--config", "tools\stress\config.yaml", "--listen", "127.0.0.1:8787" `
        -PassThru -RedirectStandardOutput "perf-stress-cli.out" -RedirectStandardError "perf-stress-cli.err"
    Start-Sleep -Seconds 3

    $pushResp = curl.exe -sS -X POST -H "Content-Type: application/json" --data-binary "@tools/stress/push.json" "http://127.0.0.1:8787/api/stress/push/$Push"
    $deadline = (Get-Date).AddSeconds($ReadyTimeout)
    do {
        Start-Sleep -Milliseconds 500
        $st = Get-StressStatus
    } while (-not $st -or $st.push.active -lt $Push -and (Get-Date) -lt $deadline)
    if ($st.push.active -lt $Push) { throw "push ramp timeout: $($st.push.active)/$Push" }

    $pullResp = curl.exe -sS -X POST -H "Content-Type: application/json" --data-binary "@tools/stress/pull.json" "http://127.0.0.1:8787/api/stress/pull/$Pull"
    $deadline = (Get-Date).AddSeconds($ReadyTimeout)
    do {
        Start-Sleep -Milliseconds 500
        $st = Get-StressStatus
    } while (-not $st -or $st.pull.active -lt $Pull -and (Get-Date) -lt $deadline)

    Start-Sleep -Seconds $HoldSeconds
    $p1 = Get-Process -Id $server.Id
    $p1.Refresh()
    $cpu1 = $p1.CPU
    $rss = [math]::Round($p1.WorkingSet64 / 1MB, 1)
    Start-Sleep -Seconds 5
    $p2 = Get-Process -Id $server.Id
    $p2.Refresh()
    $cpu5 = [math]::Round($p2.CPU - $cpu1, 2)
    $st = Get-StressStatus
    $summary = curl.exe -sS "http://127.0.0.1:8180/api/summary"

    [pscustomobject]@{
        commit = (git rev-parse --short HEAD)
        push_target = $Push
        pull_target = $Pull
        push_active = $st.push.active
        pull_active = $st.pull.active
        pull_failed = $st.pull.failed
        push_failed = $st.push.failed
        pull_bitrate_kbps = [math]::Round($st.pull.bitrate_kbps, 1)
        push_bitrate_kbps = [math]::Round($st.push.bitrate_kbps, 1)
        rss_mb = $rss
        server_cpu_5s = $cpu5
        summary = $summary
    } | ConvertTo-Json -Compress
}
finally {
    if ($stress) { Stop-Process -Id $stress.Id -Force -ErrorAction SilentlyContinue }
    if ($server) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
    Get-Process m7s-rs, stress -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    netsh int ipv4 set dynamicport tcp start=49152 num=16384 | Out-Null
}
