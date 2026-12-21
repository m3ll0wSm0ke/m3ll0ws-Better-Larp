<#
Turns a Better Larp game log into a timeline, one row per frame line (every ~5 s), and a short summary.

  powershell -ExecutionPolicy Bypass -File tools\perf\summarize.ps1 -Log <install>\logs\play.log.err [-Out timeline.csv] [-From 06:03:10] [-To 06:09:15]

Columns: UTC time, rendered fps, ms/frame, CPU-side preparing ms, draws/frame, the card's busy % (LARP_CARD_CLOCK=1),
graphics-queue ms (LARP_CARD_TIMES=1), present intervals median/p95/p99/longest of that window, Reflex sleep average
(CPU waiting for the GPU), card memory in use / budget, and the events in the window (DLSS rebuilds, DLSS 5
pause/resume, VRAM tier changes, slow pipeline creations).

What it cannot give: a true 1% low or a global P99. The game logs percentiles per window, not every frame; the
summary's "frames over 33.3 ms" counts whole windows whose median is over the budget. Say so when quoting it.
Frame generation: the fps here is what the game rendered and presented from its own frames; generated frames are
not in these lines.
#>
param(
    [Parameter(Mandatory = $true)][string]$Log,
    [string]$Out,
    [string]$From = '00:00:00',
    [string]$To = '99:99:99'
)
$ErrorActionPreference = 'Stop'

function num($line, $pattern) {
    $m = [regex]::Match($line, $pattern)
    if ($m.Success) { [double]$m.Groups[1].Value } else { $null }
}

$rows = New-Object System.Collections.Generic.List[object]
$row = $null
$events = New-Object System.Collections.Generic.List[string]
$reflex = $null
# Shared read: the launcher keeps the log open while it runs.
$stream = [System.IO.FileStream]::new((Resolve-Path $Log).Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
$reader = [System.IO.StreamReader]::new($stream)
while ($null -ne ($raw = $reader.ReadLine())) {
    $line = $raw -replace "$([char]27)\[[0-9;]*m", ''
    $t = [regex]::Match($line, '^\d{4}-\d\d-\d\dT(\d\d:\d\d:\d\d)')
    if (-not $t.Success) { continue }
    $time = $t.Groups[1].Value
    if ($time -lt $From -or $time -gt $To) { continue }

    if ($line -match 'times between presents over') {
        $pending = @{
            p50 = num $line 'median ([\d.]+),'; p95 = num $line '95th percentile ([\d.]+), 99th'
            p99 = num $line '99th ([\d.]+)'; longest = num $line 'longest ([\d.]+);'
        }
        continue
    }
    if ($line -match ' fps, [\d.]+ ms/frame') {
        $row = [ordered]@{
            utc = $time
            fps = num $line '([\d.]+) fps,'
            ms = num $line 'fps, ([\d.]+) ms/frame'
            prep_ms = num $line '\(([\d.]+) ms preparing'
            draws = num $line '(\d+) draws/frame'
            card_busy_pct = num $line 'the card about ([\d.]+)% busy'
            gpu_ms = num $line 'graphics queue ([\d.]+) ms'
            present_p50 = $pending.p50; present_p95 = $pending.p95; present_p99 = $pending.p99; present_longest = $pending.longest
            reflex_sleep_ms = $null; card_mem = ''; events = ($events -join ' ')
        }
        $pending = @{}
        $rows.Add($row)
        $events.Clear()
        continue
    }
    if ($null -eq $row) { continue }
    if ($line -match 'Reflex: \d+ sleeps') { $row.reflex_sleep_ms = num $line '([\d.]+) ms on average' }
    elseif ($line -match "the card's own in use (\d+) MB of a budget of (\d+) MB") { $row.card_mem = "$($Matches[1])/$($Matches[2])" }
    else {
        $e = $null
        if ($line -match 'DLSS: feature made.*preset="([^"]+)"') { $e = "dlss-rebuild($($Matches[1]))" }
        elseif ($line -match 'neural rendering: paused') { $e = 'dlss5-paused' }
        elseif ($line -match 'neural rendering: resuming') { $e = 'dlss5-resume' }
        elseif ($line -match 'vram trim: tier (\S+) \(was') { $e = "vram-$($Matches[1])" }
        elseif ($line -match 'took over 100 ms in the driver driver_ms=([\d.]+)') { $e = "slow-pipeline($([int][double]$Matches[1])ms)" }
        elseif ($line -match 'thinned to pressure level (\d)') { $e = "thin$($Matches[1])" }
        elseif ($line -match 'the title replaced its placement') { $e = 'targets-replaced' }
        # Printed after the frame line of the window before: it belongs to the next frame line.
        if ($e) { $events.Add($e) }
    }
}

$reader.Dispose()
$table = $rows | ForEach-Object { [pscustomobject]$_ }
if ($Out) { $table | Export-Csv -NoTypeInformation -Encoding utf8 $Out }

# Gameplay windows: drawing a real scene (menus and loading draw a few dozen times a frame).
$play = @($table | Where-Object { $_.draws -ge 500 })
if ($play.Count -eq 0) { Write-Output 'No gameplay windows (draws >= 500) in this range.'; return }
$frames = ($play | ForEach-Object { 5000.0 / $_.ms } | Measure-Object -Sum).Sum
$msSum = ($play | ForEach-Object { 5000.0 } | Measure-Object -Sum).Sum
$fps = $frames / ($msSum / 1000.0)
$sorted = $play | Sort-Object fps
Write-Output ("gameplay windows {0} ({1:N0} s), {2} to {3} UTC" -f $play.Count, ($play.Count * 5), $play[0].utc, $play[-1].utc)
Write-Output ("rendered fps over them (frame-weighted) {0:N1}; slowest window {1:N1} fps at {2}; fastest {3:N1}" -f $fps, $sorted[0].fps, $sorted[0].utc, $sorted[-1].fps)
Write-Output ("windows under 30 fps: {0} of {1}; under 25: {2}; under 20: {3}" -f @($play | Where-Object fps -lt 30).Count, $play.Count, @($play | Where-Object fps -lt 25).Count, @($play | Where-Object fps -lt 20).Count)
$p99 = @($play | Where-Object { $_.present_p99 } | ForEach-Object { $_.present_p99 } | Sort-Object)
if ($p99.Count) { Write-Output ("per-window 99th percentile present interval: median {0} ms, worst {1} ms (window percentiles, not a global P99)" -f $p99[[int]($p99.Count / 2)], $p99[-1]) }
$busy = @($play | Where-Object { $null -ne $_.card_busy_pct })
if ($busy.Count) { Write-Output ("card busy: median {0}% over {1} windows" -f (($busy | Sort-Object card_busy_pct)[[int]($busy.Count / 2)].card_busy_pct), $busy.Count) } else { Write-Output 'card busy: not recorded (set LARP_CARD_CLOCK=1)' }
Write-Output ''
Write-Output 'Windows under 30 fps:'
$play | Where-Object fps -lt 30 | Format-Table utc, fps, ms, prep_ms, draws, card_busy_pct, reflex_sleep_ms, card_mem, events -AutoSize | Out-String -Width 220
