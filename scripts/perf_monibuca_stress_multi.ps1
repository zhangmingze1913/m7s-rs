param(
    [string]$Binary = "target\release\m7s-rs-perf.exe",
    [string]$Config = "config\perf_stress.toml",
    [int]$PushProcesses = 5,
    [int]$PushPerProcess = 100,
    [int]$PullProcesses = 5,
    [int]$PullPerProcess = 100,
    [int]$HoldSeconds = 20,
    [string]$PushFile = "data\bench\h264a.flv",
    [int]$ReadyTimeout = 120
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not (Test-Path $Binary)) { throw "$Binary not found" }
if (-not (Test-Path "tools\stress\stress.exe")) { throw "official stress.exe missing" }
$pushFileAbs = (Resolve-Path $PushFile).Path
$stressDir = (Resolve-Path "tools\stress").Path

Get-Process m7s-rs*, stress -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 2
if (Get-NetTCPConnection -LocalPort 8180 -State Listen -ErrorAction SilentlyContinue) {
    throw "8180 busy; clean environment required"
}
netsh int ipv4 set dynamicport tcp start=20000 num=40000 | Out-Null

function Status([int]$port) {
    try { (Invoke-RestMethod -Uri "http://127.0.0.1:$port/api/stress/status" -TimeoutSec 5).data } catch { $null }
}
function WaitActive([int[]]$ports, [string]$kind, [int]$target, [int]$timeout) {
    $deadline = (Get-Date).AddSeconds($timeout)
    do {
        Start-Sleep -Milliseconds 500
        $sum = 0
        foreach ($p in $ports) {
            $st = Status $p
            if ($st) { $sum += $st.$kind.active }
        }
    } while ($sum -lt $target -and (Get-Date) -lt $deadline)
    return $sum
}

$needed = [Math]::Max($PushProcesses, $PullProcesses)
$allPorts = @()
$candidate = 18887
while ($allPorts.Count -lt $needed) {
    if (-not (Get-NetTCPConnection -LocalPort $candidate -State Listen -ErrorAction SilentlyContinue)) {
        $allPorts += $candidate
    }
    $candidate++
}
$pushPorts = @(); for ($i = 0; $i -lt $PushProcesses; $i++) { $pushPorts += $allPorts[$i] }
$pullPorts = @(); for ($i = 0; $i -lt $PullProcesses; $i++) { $pullPorts += $allPorts[$i] }
$procs = @()
$server = $null
try {
    $server = Start-Process -FilePath $Binary -ArgumentList "--config $Config --duration 600" `
        -PassThru -RedirectStandardOutput "perf-multi-server.out" -RedirectStandardError "perf-multi-server.err"
    Start-Sleep -Seconds 2
    foreach ($port in $allPorts) {
        $procs += Start-Process -FilePath "tools\stress\stress.exe" `
            -ArgumentList "--config", "tools\stress\config.yaml", "--listen", "127.0.0.1:$port" `
            -PassThru -RedirectStandardOutput "perf-multi-$port.out" -RedirectStandardError "perf-multi-$port.err"
    }
    Start-Sleep -Seconds 3
    foreach ($port in $allPorts) {
        $deadline = (Get-Date).AddSeconds(20)
        while (-not (Status $port) -and (Get-Date) -lt $deadline) {
            Start-Sleep -Milliseconds 500
        }
        if (-not (Status $port)) { throw "stress UI did not start on port $port" }
    }

    $pushCount = 0
    foreach ($port in $pushPorts) {
        $url = "rtmp://127.0.0.1:1935/live/stress_p${port}_%d"
        $body = @{ remoteURL = $url; presetFile = $pushFileAbs } | ConvertTo-Json -Compress
        $file = "$stressDir\push-$port.json"
        [IO.File]::WriteAllText($file, $body, (New-Object System.Text.UTF8Encoding($false)))
        curl.exe -sS -X POST -H "Content-Type: application/json" --data-binary "@$file" "http://127.0.0.1:$port/api/stress/push/$PushPerProcess" | Out-Null
        $pushCount += $PushPerProcess
    }
    $pushActive = WaitActive $pushPorts "push" $pushCount $ReadyTimeout

    $pullBody = @{ remoteURL = "http://127.0.0.1:8180/flv/live/stress_p$($pushPorts[0])_0.flv" } | ConvertTo-Json -Compress
    $pullFile = "$stressDir\pull-multi.json"
    [IO.File]::WriteAllText($pullFile, $pullBody, (New-Object System.Text.UTF8Encoding($false)))
    $pullCount = $PullProcesses * $PullPerProcess
    foreach ($port in $pullPorts) {
        curl.exe -sS -X POST -H "Content-Type: application/json" --data-binary "@$pullFile" "http://127.0.0.1:$port/api/stress/pull/$PullPerProcess" | Out-Null
    }
    $pullActive = WaitActive $pullPorts "pull" $pullCount $ReadyTimeout

    Start-Sleep -Seconds $HoldSeconds
    $p1 = Get-Process -Id $server.Id
    $p1.Refresh()
    $cpu1 = $p1.CPU
    $rss = [math]::Round($p1.WorkingSet64 / 1MB, 1)
    Start-Sleep -Seconds 5
    $p2 = Get-Process -Id $server.Id
    $p2.Refresh()
    $cpu5 = [math]::Round($p2.CPU - $cpu1, 2)
    $summary = curl.exe -sS "http://127.0.0.1:8180/api/summary"

    $agg = @{ push = 0; pull = 0; push_failed = 0; pull_failed = 0; pull_bitrate = 0.0 }
    foreach ($port in $allPorts) {
        $st = Status $port
        if ($st) {
            $agg.push += $st.push.active
            $agg.pull += $st.pull.active
            $agg.push_failed += $st.push.failed
            $agg.pull_failed += $st.pull.failed
            $agg.pull_bitrate += $st.pull.bitrate_kbps
        }
    }
    [pscustomobject]@{
        commit = (git rev-parse --short HEAD)
        push_target = $pushCount
        pull_target = $pullCount
        push_active = $agg.push
        pull_active = $agg.pull
        push_failed = $agg.push_failed
        pull_failed = $agg.pull_failed
        pull_bitrate_mbps = [math]::Round($agg.pull_bitrate / 1000, 2)
        rss_mb = $rss
        server_cpu_5s = $cpu5
        summary = $summary
    } | ConvertTo-Json -Compress
}
finally {
    $procs | Stop-Process -Force -ErrorAction SilentlyContinue
    if ($server) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
    Get-Process m7s-rs*, stress -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    netsh int ipv4 set dynamicport tcp start=49152 num=16384 | Out-Null
}
