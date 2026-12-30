# Windows-native (physical machine) A/B for /api/streams serialization.
# Alternates baseline v1.36 and candidate binaries in A-B-B-A order on the same
# 8,000-stream RTMP load (no viewers). Results: target/release/ab-windows-results.tsv
param([int]$Iters = 12, [int]$Groups = 80)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$root = (Get-Location).Path
$A = Join-Path $root 'target\release\ab-baseline\v1.36-m7s-rs.exe'
$B = Join-Path $root 'target\release\m7s-rs.exe'
$push = Join-Path $root 'target\release\examples\rtmp_push_load.exe'
$out = Join-Path $root 'target\release\ab-windows-results.tsv'
$logdir = Join-Path $root 'target\release\ab-win-logs'
New-Item -ItemType Directory -Force -Path $logdir | Out-Null
Set-Content -Path $out -Value ''
$env:M7S_HTTP_BIND = '127.0.0.1:18080'
$env:M7S_RTMP_BIND = '127.0.0.1:11935'
$env:M7S_RECORD_ENABLED = '0'
$env:M7S_RTSP_ENABLED = '0'
$env:M7S_SRT_ENABLED = '0'
$env:M7S_GB28181_ENABLED = '0'
$env:M7S_ONVIF_ENABLED = '0'
$env:M7S_BACKLOG = '65535'
function Kill-AbProcesses {
  Get-Process -Name 'rtmp_push_load','flv_pull_load','m7s-rs','v1.36-m7s-rs' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Seconds 2
}
function Run-One([string]$tag, [string]$bin) {
  Write-Host "=== run $tag binary=$bin ==="
  Kill-AbProcesses
  $srvout = Join-Path $logdir "server_$tag.out"
  $srverr = Join-Path $logdir "server_$tag.err"
  $srv = Start-Process -FilePath $bin -WorkingDirectory $root -PassThru -WindowStyle Hidden -RedirectStandardOutput $srvout -RedirectStandardError $srverr
  $ready = $false
  for ($i = 0; $i -lt 20; $i++) {
    Start-Sleep -Seconds 1
    & curl.exe -s --max-time 1 http://127.0.0.1:18080/api/summary *> $null
    if ($LASTEXITCODE -eq 0) { $ready = $true; break }
  }
  if (-not $ready) { throw "server $tag not ready" }
  $pids = @()
  for ($i = 0; $i -lt $Groups; $i++) {
    $p = 'g{0:D2}' -f $i
    $u = "rtmp://127.0.0.1:11935/live/${p}%d"
    $o = Join-Path $logdir "push_${tag}_$i.out"
    $e = Join-Path $logdir "push_${tag}_$i.err"
    $pr = Start-Process -FilePath $push -ArgumentList @($u, '100', '150', '200', '500') -WorkingDirectory $root -PassThru -WindowStyle Hidden -RedirectStandardOutput $o -RedirectStandardError $e
    $pids += $pr
  }
  Start-Sleep -Seconds 10
  $summaryRaw = (& curl.exe -s --max-time 5 http://127.0.0.1:18080/api/summary) -join ''
  $streams = '0'
  if ($summaryRaw -match '"streams":(\d+)') { $streams = $Matches[1] }
  $srv.Refresh()
  $rss = $srv.WorkingSet64
  $cpu = $srv.TotalProcessorTime.Ticks
  Add-Content -Path $out -Value ("meta`t$tag`tbin=$bin`tstreams=$streams`trss=$rss`tcpu_ticks=$cpu")
  Write-Host "  streams=$streams rss=$rss"
  for ($iter = 1; $iter -le $Iters; $iter++) {
    foreach ($q in @('/api/streams', '/api/streams?brief=1', '/api/summary')) {
      $res = & curl.exe -s -o NUL --max-time 15 -w "%{time_total} %{size_download}" "http://127.0.0.1:18080$q"
      $parts = ($res -join '') -split '\s+'
      Add-Content -Path $out -Value ("api`t$tag`t$q`t$iter`t$($parts[0])`t$($parts[1])")
    }
  }
  $srv.Refresh()
  $errs = 0
  if (Test-Path $srverr) { $errs = @(Select-String -Path $srverr -Pattern 'ERROR|WARN|panic' -ErrorAction SilentlyContinue).Count }
  Add-Content -Path $out -Value ("post`t$tag`trss=$($srv.WorkingSet64)`tcpu_ticks=$($srv.TotalProcessorTime.Ticks)`tserver_log_errors=$errs")
  Write-Host "  done errs=$errs"
  foreach ($pr in $pids) { Stop-Process -Id $pr.Id -Force -ErrorAction SilentlyContinue }
  Stop-Process -Id $srv.Id -Force -ErrorAction SilentlyContinue
  Start-Sleep -Seconds 2
  Kill-AbProcesses
}
try {
  Kill-AbProcesses
  Run-One 'A1' $A
  Run-One 'B1' $B
  Run-One 'B2' $B
  Run-One 'A2' $A
  Write-Host "A/B done -> $out"
} finally {
  Kill-AbProcesses
}
