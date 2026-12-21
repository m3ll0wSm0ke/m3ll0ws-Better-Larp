<#
Records the PC beside a Better Larp session, once a second, until the game closes.

  powershell -ExecutionPolicy Bypass -File tools\perf\capture.ps1 -Out <folder>

Waits for larp.exe, then writes into <folder>\<start time>\:
  gpu.csv      nvidia-smi: GPU use, memory used/total, clocks, temperature, power, P-state, throttle reasons
  system.csv   typeperf: CPU per core and total, CPU performance (clock as % of base), RAM free, commit,
               pagefile use, hard page faults, disk read/write latency and bytes, larp.exe CPU and private memory
  session.txt  when it started and stopped, tool versions, the PC's GPU/CPU/RAM
The game's own frame timing is in the install's logs\play.log.err (frame lines every 5 s); summarize.ps1
lines the three up by time.

Reads only. Changes nothing on the PC. Stop early with Ctrl+C.
#>
param(
    [Parameter(Mandatory = $true)][string]$Out,
    [int]$WaitSeconds = 1800
)
$ErrorActionPreference = 'Stop'

$deadline = (Get-Date).AddSeconds($WaitSeconds)
while (-not (Get-Process -Name larp -ErrorAction SilentlyContinue)) {
    if ((Get-Date) -gt $deadline) { Write-Output "larp.exe did not start within $WaitSeconds s"; exit 1 }
    Start-Sleep -Seconds 1
}
$game = Get-Process -Name larp | Select-Object -First 1
$dir = Join-Path $Out (Get-Date -Format 'yyyy-MM-dd_HH-mm-ss')
New-Item -ItemType Directory -Force $dir | Out-Null

$smi = (Get-Command nvidia-smi -ErrorAction SilentlyContinue).Source
$info = @(
    "started (local) $(Get-Date -Format o)"
    "started (UTC)   $((Get-Date).ToUniversalTime().ToString('o'))"
    "larp.exe pid    $($game.Id)"
    "nvidia-smi      $(if ($smi) { (& $smi --query-gpu=name,driver_version,memory.total --format=csv,noheader) } else { 'not found' })"
    "CPU             $((Get-CimInstance Win32_Processor | Select-Object -First 1).Name)"
    "RAM             $([math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)) GB"
    "Windows         $((Get-CimInstance Win32_OperatingSystem).Version)"
)
$info | Set-Content -Encoding utf8 (Join-Path $dir 'session.txt')

$jobs = @()
if ($smi) {
    $gpuCsv = Join-Path $dir 'gpu.csv'
    $jobs += Start-Process -FilePath $smi -PassThru -WindowStyle Hidden -ArgumentList @(
        '--query-gpu=timestamp,utilization.gpu,utilization.memory,memory.used,memory.total,clocks.gr,clocks.mem,temperature.gpu,power.draw,pstate,clocks_throttle_reasons.active',
        '--format=csv', '-l', '1', '-f', "`"$gpuCsv`"")
}
$counters = @(
    '\Processor(*)\% Processor Time'
    '\Processor Information(_Total)\% Processor Performance'
    '\Memory\Available MBytes'
    '\Memory\Committed Bytes'
    '\Memory\Pages Input/sec'
    '\Paging File(_Total)\% Usage'
    '\PhysicalDisk(_Total)\Avg. Disk sec/Read'
    '\PhysicalDisk(_Total)\Avg. Disk sec/Write'
    '\PhysicalDisk(_Total)\Disk Read Bytes/sec'
    '\Process(larp)\% Processor Time'
    '\Process(larp)\Private Bytes'
    '\Process(larp)\Working Set'
    '\Process(larp)\Thread Count'
)
$cfg = Join-Path $dir 'counters.txt'
$counters | Set-Content -Encoding ascii $cfg
$jobs += Start-Process -FilePath typeperf -PassThru -WindowStyle Hidden -ArgumentList @(
    '-cf', "`"$cfg`"", '-si', '1', '-f', 'CSV', '-o', "`"$(Join-Path $dir 'system.csv')`"", '-y')

Write-Output "Recording into $dir while larp.exe ($($game.Id)) runs."
try {
    $game.WaitForExit()
} finally {
    foreach ($j in $jobs) { if (-not $j.HasExited) { Stop-Process -Id $j.Id -Force } }
    Add-Content -Encoding utf8 (Join-Path $dir 'session.txt') "stopped (local) $(Get-Date -Format o)"
    Write-Output "Stopped. Files in $dir"
}
