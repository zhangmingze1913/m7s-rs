param(
    [string]$Binary = "target\release\m7s-rs.exe",
    [int]$Viewers = 10000,
    [int]$Seconds = 10,
    [int]$Duration = 60,
    [int]$RampMs = 10000,
    [string]$PushFile = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not (Test-Path $Binary)) {
    throw "$Binary not found; run cargo build --release"
}

# Clean environment: no stale media server, no listener on the test port.
Get-Process m7s-rs -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Seconds 2
$busy = Get-NetTCPConnection -LocalPort 8180 -State Listen -ErrorAction SilentlyContinue
if ($busy) {
    throw "port 8180 is still busy; perf test must start from a clean environment"
}

$oldPortRange = netsh int ipv4 show dynamicport tcp | Select-String -Pattern 'Start Port|Number of Ports'
netsh int ipv4 set dynamicport tcp start=20000 num=40000 | Out-Null

$outFile = Join-Path $env:TEMP ("perf-clean-{0}.out" -f $PID)
$errFile = Join-Path $env:TEMP ("perf-clean-{0}.err" -f $PID)
$server = Start-Process -FilePath $Binary `
    -ArgumentList "--config config\server.toml --duration $Duration" `
    -PassThru -RedirectStandardOutput $outFile -RedirectStandardError $errFile

$ffmpeg = $null
try {
    Start-Sleep -Seconds 3
    if ($PushFile -ne "") {
        if (-not (Test-Path $PushFile)) { throw "push file not found: $PushFile" }
        $ffmpeg = Start-Process -FilePath "node_modules\ffmpeg-static\ffmpeg.exe" `
            -ArgumentList "-hide_banner","-loglevel","error","-re","-stream_loop","-1","-i","$PushFile","-c","copy","-f","flv","rtmp://127.0.0.1:1935/live/test" `
            -PassThru -RedirectStandardOutput ($outFile + ".ff.out") -RedirectStandardError ($outFile + ".ff.err")
        Start-Sleep -Seconds 4
    }
    $proc = Get-Process -Id $server.Id
    $cpuBefore = $proc.CPU
    $start = Get-Date
    $load = (go run scripts\loadgen.go -n $Viewers -seconds $Seconds `
        -target 127.0.0.1:8180/live -name test -ramp $RampMs 2>&1 | Select-Object -Last 1)
    $elapsed = ((Get-Date) - $start).TotalSeconds
    $proc = Get-Process -Id $server.Id
    $cpu = [math]::Round($proc.CPU - $cpuBefore, 2)
    $rss = [math]::Round($proc.WorkingSet64 / 1MB, 1)
    Start-Sleep -Seconds 8
    $summary = (curl.exe -sS http://127.0.0.1:8180/api/summary | ConvertFrom-Json)
    $streams = (curl.exe -sS http://127.0.0.1:8180/api/streams | ConvertFrom-Json)
    $stream = $streams.data.streams | Select-Object -First 1
    $latencyP99 = if ($stream) { [int64]$stream.latency_p99_us } else { 0 }
    $latencySamples = if ($stream) { [int64]$stream.latency_samples } else { 0 }
    $ok = if ($load -match 'ok=(\d+)') { [int]$Matches[1] } else { 0 }
    [pscustomobject]@{
        commit = (git rev-parse --short HEAD)
        binary = $Binary
        viewers = $Viewers
        ok = $ok
        elapsed_s = [math]::Round($elapsed, 2)
        rss_mb = $rss
        cpu_s = $cpu
        subscribers_left = $summary.data.subscribers
        streams_left = $summary.data.streams
        latency_p99_us = $latencyP99
        latency_samples = $latencySamples
        source = if ($PushFile -ne "") { "push:$PushFile" } else { "demo" }
        start_port = if ($oldPortRange) { ($oldPortRange -join '; ') } else { "" }
    } | ConvertTo-Json -Compress
}
finally {
    if ($ffmpeg) { Stop-Process -Id $ffmpeg.Id -Force -ErrorAction SilentlyContinue }
    Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
    netsh int ipv4 set dynamicport tcp start=49152 num=16384 | Out-Null
    Remove-Item $outFile, $errFile, ($outFile + ".ff.out"), ($outFile + ".ff.err") -Force -ErrorAction SilentlyContinue
}
