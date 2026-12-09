param(
    [string]$Binary = "target\release\m7s-rs.exe",
    [int]$Viewers = 10000,
    [int]$Seconds = 10,
    [int]$RampMs = 10000,
    [int]$Duration = 120,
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
if (Get-NetTCPConnection -LocalPort 8180 -State Listen -ErrorAction SilentlyContinue) {
    throw "port 8180 is still busy; perf test must start from a clean environment"
}

netsh int ipv4 set dynamicport tcp start=20000 num=40000 | Out-Null

$outFile = Join-Path $env:TEMP ("perf-clean-{0}.out" -f $PID)
$errFile = Join-Path $env:TEMP ("perf-clean-{0}.err" -f $PID)
$loadFile = Join-Path $env:TEMP ("perf-load-{0}.out" -f $PID)
$server = Start-Process -FilePath $Binary `
    -ArgumentList "--config config\server.toml --duration $Duration" `
    -PassThru -RedirectStandardOutput $outFile -RedirectStandardError $errFile
$ffmpeg = $null
$load = $null

try {
    Start-Sleep -Seconds 3
    if ($PushFile -ne "") {
        if (-not (Test-Path $PushFile)) { throw "push file not found: $PushFile" }
        $ffmpeg = Start-Process -FilePath "node_modules\ffmpeg-static\ffmpeg.exe" `
            -ArgumentList "-hide_banner","-loglevel","error","-re","-stream_loop","-1","-i","$PushFile","-c","copy","-f","flv","rtmp://127.0.0.1:1935/live/test" `
            -PassThru -RedirectStandardOutput ($outFile + ".ff.out") -RedirectStandardError ($outFile + ".ff.err")
        Start-Sleep -Seconds 4
    }

    $load = Start-Process -FilePath "go" `
        -ArgumentList "run","scripts\loadgen.go","-n","$Viewers","-seconds","$Seconds","-target","127.0.0.1:8180/live","-name","test","-ramp","$RampMs" `
        -PassThru -RedirectStandardOutput $loadFile -RedirectStandardError ($loadFile + ".err")

    # Let the ramp finish, then measure steady state over a 3s window while
    # all viewers are connected (not during teardown).
    Start-Sleep -Milliseconds ($RampMs + 2000)
    $p1 = Get-Process -Id $server.Id
    $p1.Refresh()
    $cpu1 = $p1.CPU
    $rss1 = [math]::Round($p1.WorkingSet64 / 1MB, 1)
    Start-Sleep -Seconds 3
    $p2 = Get-Process -Id $server.Id
    $p2.Refresh()
    $cpu3s = [math]::Round($p2.CPU - $cpu1, 2)
    $rss = [math]::Round($p2.WorkingSet64 / 1MB, 1)
    $summary = (curl.exe -sS http://127.0.0.1:8180/api/summary | ConvertFrom-Json)

    $load.WaitForExit(120000) | Out-Null
    $loadLine = if (Test-Path $loadFile) { Get-Content $loadFile -Tail 1 } else { "" }
    $ok = if ($loadLine -match 'ok=(\d+)') { [int]$Matches[1] } else { 0 }

    [pscustomobject]@{
        commit = (git rev-parse --short HEAD)
        binary = $Binary
        viewers = $Viewers
        ok = $ok
        rss_mb = $rss
        cpu_3s = $cpu3s
        subscribers_steady = $summary.data.subscribers
        streams = $summary.data.streams
        source = if ($PushFile -ne "") { "push:$PushFile" } else { "demo" }
    } | ConvertTo-Json -Compress
}
finally {
    if ($load) { Stop-Process -Id $load.Id -Force -ErrorAction SilentlyContinue }
    if ($ffmpeg) { Stop-Process -Id $ffmpeg.Id -Force -ErrorAction SilentlyContinue }
    Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
    netsh int ipv4 set dynamicport tcp start=49152 num=16384 | Out-Null
    Remove-Item $outFile, $errFile, $loadFile, ($outFile + ".ff.out"), ($outFile + ".ff.err"), ($loadFile + ".err") -Force -ErrorAction SilentlyContinue
}
