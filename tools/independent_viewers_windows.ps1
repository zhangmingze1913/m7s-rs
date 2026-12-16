param(
    [int]$Dests = 7,
    [int]$Per = 15000,
    [int]$Secs = 90,
    [string]$BaseIp = '172.30.144.59'
)
# Independent load generator: run flv_pull_load.exe on the Windows host against
# the Kiri (WSL2) server. Each destination IP gets its own Windows ephemeral
# port pool; WSL adds 172.30.144.60+ aliases (see independent_viewers_kiri_server.sh).
$exe = Join-Path $PSScriptRoot '..\target\release\examples\flv_pull_load.exe'
if (-not (Test-Path $exe)) { throw "missing $exe" }
$parts = $BaseIp.Split('.')
$prefix = "$($parts[0]).$($parts[1]).$($parts[2])."
$start = [int]$parts[3]
$procs = @()
$outs = @()
for ($i = 0; $i -lt $Dests; $i++) {
    $ip = "$prefix$($start + $i)"
    $out = Join-Path $env:TEMP "indep_client_$i.out"
    $err = Join-Path $env:TEMP "indep_client_$i.err"
    Remove-Item $out,$err -ErrorAction SilentlyContinue
    $url = "http://${ip}:18080/flv/live/chain%d.flv"
    $p = Start-Process -FilePath $exe -ArgumentList @($url, $Per, $Secs) -RedirectStandardOutput $out -RedirectStandardError $err -PassThru -WindowStyle Hidden
    $procs += $p
    $outs += $out
}
foreach ($p in $procs) { $p.WaitForExit() | Out-Null }
$sum = @{ viewers = 0; connected = 0; failed = 0; headers = 0; bytes = [double]0; read_errors = 0 }
for ($i = 0; $i -lt $Dests; $i++) {
    $line = (Get-Content $outs[$i] -ErrorAction SilentlyContinue | Select-Object -Last 1)
    Write-Output "dest$i=[$line]"
    if ($line -match 'viewers=(\d+) connected=(\d+) failed=(\d+) headers=(\d+) bytes=(\d+) read_errors=(\d+)') {
        $sum.viewers += [int]$Matches[1]; $sum.connected += [int]$Matches[2]; $sum.failed += [int]$Matches[3]
        $sum.headers += [int]$Matches[4]; $sum.bytes += [double]$Matches[5]; $sum.read_errors += [int]$Matches[6]
    }
}
Write-Output ("sum=[viewers={0} connected={1} failed={2} headers={3} bytes={4} read_errors={5}]" -f $sum.viewers,$sum.connected,$sum.failed,$sum.headers,$sum.bytes,$sum.read_errors)
