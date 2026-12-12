<#
.SYNOPSIS
Summarizes the play.log files of a bench folder made by Run-Bench.ps1.

.DESCRIPTION
Reads <Path>\<A|B>-<n>\play.log and writes summary.csv and summary.md into <Path>.

Per run, and per side over every sample of its runs: samples, median, mean, 5th and 95th
percentile of each number of the 5-second report, kept where the frame line has at least
-MinDraws draws/frame (menus and loading screens are below). The frame line is one second
of frames, "times between presents" the five seconds before it, and with LARP_CARD_TIMES=1
the card's time by program follows.

A against B: the difference of the two sides' medians beside the run-to-run spread, the
largest gap between the medians of one side's runs. A difference inside the spread is
"not distinguishable from noise".

-SelfTest summarizes the synthetic logs of samples\ into the temporary folder and checks
the numbers.

.EXAMPLE
.\Summarize-Bench.ps1 -Path bench\loop-exit

.EXAMPLE
.\Summarize-Bench.ps1 -SelfTest
#>
[CmdletBinding()]
param(
    [string]$Path,
    [int]$MinDraws = 2000,
    [switch]$SelfTest
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'
$invariant = [cultureinfo]::InvariantCulture

# crates/larp-gpu/src/host.rs, Meter::frame:
# "{fps:.1} fps, {ms:.1} ms/frame ({cpu:.1} ms preparing: copies {copy_ms:.1} ms {copy_mb:.1} MB; {gpu:.1} ms
#  on the GPU; {back_ms:.1} ms copying back {back_mb:.1} MB), {draws:.0} draws/frame; dropped per frame: ..."
$frameRx = '(?<fps>[\d.]+) fps, (?<ms>[\d.]+) ms/frame \((?<prep>[\d.]+) ms preparing: copies (?<copyMs>[\d.]+) ms (?<copyMb>[\d.]+) MB; [\d.]+ ms on the GPU; [\d.]+ ms copying back [\d.]+ MB\), (?<draws>\d+) draws/frame'
# crates/larp-gpu/src/host.rs, Meter::intervals_line:
# "times between presents over {} frames: shortest {:.1} ms, median {:.1}, 95th percentile {:.1}, 99th {:.1}, longest {:.1}; ..."
$presentRx = 'times between presents over \d+ frames: shortest [\d.]+ ms, median (?<p50>[\d.]+), 95th percentile (?<p95>[\d.]+), 99th (?<p99>[\d.]+), longest (?<longest>[\d.]+)'
# crates/larp-gpu/src/cardzones.rs, report:
# "the card's time by what ran (LARP_CARD_TIMES), per frame over {frames:.0} frames: graphics queue {:.2} ms in {} kinds,
#  compute queue {:.2} ms in {} kinds, ... the longest stretch in ms): {name} {ms:.3} ({n:.1}, {longest:.3}); ...;
#  the draws of all pipelines by their last stage's program (...), the heaviest thirty of {} as ms a frame: {name} {ms:.3}; ..."
$cardRx = 'the card''s time by what ran \(LARP_CARD_TIMES\), per frame over \d+ frames: graphics queue (?<graphics>[\d.]+) ms in \d+ kinds, compute queue (?<compute>[\d.]+) ms in \d+ kinds, .* the longest stretch in ms\): (?<heaviest>.*); the draws of all pipelines .* as ms a frame: (?<draws>.*)$'

function Add-Sample($metrics, [string]$name, [string]$text) {
    if (-not $metrics.Contains($name)) { $metrics[$name] = New-Object 'System.Collections.Generic.List[double]' }
    $metrics[$name].Add([double]::Parse($text, $invariant))
}

# One play.log as metric name -> samples.
function Read-PlayLog([string]$log, [int]$least) {
    $metrics = [ordered]@{}
    $present = $null
    $kept = $false
    foreach ($line in @(Get-Content -LiteralPath $log)) {
        if ($line -match $presentRx) {
            $present = $Matches.Clone()
        }
        elseif ($line -match $frameRx) {
            $kept = [int]$Matches['draws'] -ge $least
            if ($kept) {
                Add-Sample $metrics 'fps' $Matches['fps']
                Add-Sample $metrics 'ms/frame' $Matches['ms']
                Add-Sample $metrics 'ms preparing' $Matches['prep']
                Add-Sample $metrics 'copies ms' $Matches['copyMs']
                Add-Sample $metrics 'copies MB' $Matches['copyMb']
                Add-Sample $metrics 'draws/frame' $Matches['draws']
            }
            if ($kept -and $present) {
                Add-Sample $metrics 'present median ms' $present['p50']
                Add-Sample $metrics 'present p95 ms' $present['p95']
                Add-Sample $metrics 'present p99 ms' $present['p99']
                Add-Sample $metrics 'present longest ms' $present['longest']
            }
            $present = $null
        }
        elseif ($kept -and $line -match $cardRx) {
            $heaviest = $Matches['heaviest']
            $draws = $Matches['draws']
            Add-Sample $metrics 'card graphics queue ms' $Matches['graphics']
            Add-Sample $metrics 'card compute queue ms' $Matches['compute']
            foreach ($entry in ($heaviest -split '; ')) {
                $found = [regex]::Match($entry, '^(.+) ([\d.]+) \([\d.]+, [\d.]+\)$')
                if ($found.Success) { Add-Sample $metrics ('card: ' + $found.Groups[1].Value) $found.Groups[2].Value }
            }
            foreach ($entry in ($draws -split '; ')) {
                $found = [regex]::Match($entry, '^(.+) ([\d.]+)$')
                if ($found.Success) { Add-Sample $metrics ('card draws: ' + $found.Groups[1].Value) $found.Groups[2].Value }
            }
        }
    }
    $metrics
}

function Get-Percentile([double[]]$sorted, [double]$share) {
    $at = ($sorted.Length - 1) * $share
    $low = [int][math]::Floor($at)
    $high = [int][math]::Ceiling($at)
    $sorted[$low] + ($sorted[$high] - $sorted[$low]) * ($at - $low)
}

function New-Row([string]$side, [string]$run, [string]$metric, [double[]]$values) {
    $sorted = [double[]]$values.Clone()
    [array]::Sort($sorted)
    $sum = 0.0
    foreach ($value in $sorted) { $sum += $value }
    [pscustomobject]@{
        side    = $side
        run     = $run
        metric  = $metric
        samples = $sorted.Length
        median  = Get-Percentile $sorted 0.5
        mean    = $sum / $sorted.Length
        p5      = Get-Percentile $sorted 0.05
        p95     = Get-Percentile $sorted 0.95
    }
}

# The rows of summary.csv, and one comparison of A and B per metric both have.
function Get-Summary([string]$folder, [int]$least) {
    $rows = @()
    $pooled = @{ A = [ordered]@{}; B = [ordered]@{} }
    $runMedians = @{ A = @{}; B = @{} }
    foreach ($dir in @(Get-ChildItem -LiteralPath $folder -Directory | Sort-Object Name)) {
        $log = Join-Path $dir.FullName 'play.log'
        if ($dir.Name -notmatch '^[AB]-\d+$' -or -not (Test-Path -LiteralPath $log)) { continue }
        $side, $run = $dir.Name.ToUpper() -split '-'
        $metrics = Read-PlayLog $log $least
        if ($metrics.Count -eq 0) { Write-Warning "$($dir.Name): no frame line of $least draws/frame or more." }
        foreach ($metric in $metrics.Keys) {
            $values = $metrics[$metric].ToArray()
            $row = New-Row $side $run $metric $values
            $rows += $row
            if (-not $pooled[$side].Contains($metric)) {
                $pooled[$side][$metric] = @()
                $runMedians[$side][$metric] = @()
            }
            $pooled[$side][$metric] += $values
            $runMedians[$side][$metric] += $row.median
        }
    }
    $sideMedian = @{ A = @{}; B = @{} }
    foreach ($side in 'A', 'B') {
        foreach ($metric in $pooled[$side].Keys) {
            $row = New-Row $side 'all' $metric ($pooled[$side][$metric])
            $rows += $row
            $sideMedian[$side][$metric] = $row.median
        }
    }
    $compared = @()
    foreach ($metric in $pooled['A'].Keys) {
        if (-not $pooled['B'].Contains($metric)) { continue }
        $difference = $sideMedian['B'][$metric] - $sideMedian['A'][$metric]
        $spread = 0.0
        $fewest = [int]::MaxValue
        foreach ($side in 'A', 'B') {
            $medians = $runMedians[$side][$metric] | Measure-Object -Minimum -Maximum
            $spread = [math]::Max($spread, [double]$medians.Maximum - [double]$medians.Minimum)
            $fewest = [math]::Min($fewest, $medians.Count)
        }
        $verdict = 'differs'
        if ($fewest -lt 2) { $verdict = 'one run: no spread' }
        elseif ([math]::Abs($difference) -le $spread) { $verdict = 'not distinguishable from noise' }
        $compared += [pscustomobject]@{
            metric     = $metric
            a          = $sideMedian['A'][$metric]
            b          = $sideMedian['B'][$metric]
            difference = $difference
            spread     = $spread
            verdict    = $verdict
        }
    }
    [pscustomobject]@{ rows = $rows; compared = $compared }
}

function Format-Number($value) {
    ([double]$value).ToString('0.###', $invariant)
}

function Test-CardProgram([string]$metric) {
    $metric.StartsWith('card: ') -or $metric.StartsWith('card draws: ')
}

function ConvertTo-Markdown($summary, [string]$folder, [int]$least) {
    $lines = @("# Bench $(Split-Path -Leaf $folder)", '')
    foreach ($side in 'A', 'B') {
        $json = Join-Path $folder "$side-1\run.json"
        if (Test-Path -LiteralPath $json) {
            $first = Get-Content -LiteralPath $json -Raw | ConvertFrom-Json
            $variables = @($first.env.PSObject.Properties | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ' '
            $lines += "- ${side}: $($first.package), larp.exe $($first.larpSha256.Substring(0, 12)), variables [$variables]"
        }
    }
    $lines += '', "Reports kept: frame lines of $least draws/frame or more. A and B are medians over every kept report of the side; the spread is the largest gap between the medians of one side's runs.", ''
    $lines += '| metric | A | B | B - A | % of A | spread | |', '|---|---:|---:|---:|---:|---:|---|'
    $programs = @($summary.compared | Where-Object { Test-CardProgram $_.metric } | Sort-Object { [math]::Max($_.a, $_.b) } -Descending)
    foreach ($c in @($summary.compared | Where-Object { -not (Test-CardProgram $_.metric) }) + $programs) {
        $percent = ''
        if ($c.a -ne 0) { $percent = Format-Number (100 * $c.difference / $c.a) }
        $lines += "| $($c.metric) | $(Format-Number $c.a) | $(Format-Number $c.b) | $(Format-Number $c.difference) | $percent | $(Format-Number $c.spread) | $($c.verdict) |"
    }
    $columns = 'fps', 'ms/frame', 'ms preparing', 'copies ms', 'copies MB', 'draws/frame', 'present median ms', 'present p95 ms', 'present p99 ms', 'card graphics queue ms'
    $lines += '', 'Medians per run, with the 5th to 95th percentile for fps and ms/frame:', ''
    $lines += "| run | reports | $($columns -join ' | ') |", "|---|---:|$('---:|' * $columns.Length)"
    foreach ($key in @($summary.rows | ForEach-Object { "$($_.side)-$($_.run)" } | Select-Object -Unique)) {
        $ofRun = @($summary.rows | Where-Object { "$($_.side)-$($_.run)" -eq $key })
        $cells = foreach ($column in $columns) {
            $row = $ofRun | Where-Object { $_.metric -eq $column } | Select-Object -First 1
            if (-not $row) { '' }
            elseif ($column -eq 'fps' -or $column -eq 'ms/frame') { "$(Format-Number $row.median) ($(Format-Number $row.p5) to $(Format-Number $row.p95))" }
            else { Format-Number $row.median }
        }
        $lines += "| $key | $($ofRun[0].samples) | $($cells -join ' | ') |"
    }
    $lines
}

function Assert-Row($summary, [string]$side, [string]$run, [string]$metric, [string]$field, [double]$expected) {
    $row = $summary.rows | Where-Object { $_.side -eq $side -and $_.run -eq $run -and $_.metric -eq $metric } | Select-Object -First 1
    if (-not $row) { throw "self-test: no row $side-$run $metric" }
    if ([math]::Abs($row.$field - $expected) -gt 1e-9) { throw "self-test: $side-$run $metric $field is $($row.$field), expected $expected" }
}

function Assert-Compared($summary, [string]$metric, [double]$difference, [double]$spread, [string]$verdict) {
    $c = $summary.compared | Where-Object { $_.metric -eq $metric } | Select-Object -First 1
    if (-not $c) { throw "self-test: $metric is not compared" }
    if ([math]::Abs($c.difference - $difference) -gt 1e-9 -or [math]::Abs($c.spread - $spread) -gt 1e-9 -or $c.verdict -ne $verdict) {
        throw "self-test: $metric is $($c.difference) spread $($c.spread) '$($c.verdict)', expected $difference spread $spread '$verdict'"
    }
}

$source = $Path
$target = $Path
if ($SelfTest) {
    $source = Join-Path $PSScriptRoot 'samples'
    $target = Join-Path ([IO.Path]::GetTempPath()) 'larp-bench-selftest'
    $MinDraws = 2000
    New-Item -ItemType Directory -Force -Path $target | Out-Null
}
if (-not $source) { throw 'Give -Path <bench folder>, or -SelfTest.' }

$summary = Get-Summary $source $MinDraws
if (@($summary.rows).Length -eq 0) { throw "No <A|B>-<n>\play.log with a kept frame line under $source" }

$summary.rows | ForEach-Object {
    [pscustomobject]@{
        side    = $_.side
        run     = $_.run
        metric  = $_.metric
        samples = $_.samples
        median  = Format-Number $_.median
        mean    = Format-Number $_.mean
        p5      = Format-Number $_.p5
        p95     = Format-Number $_.p95
    }
} | Export-Csv -LiteralPath (Join-Path $target 'summary.csv') -NoTypeInformation -Encoding UTF8
$markdown = ConvertTo-Markdown $summary $source $MinDraws
$markdown | Set-Content -LiteralPath (Join-Path $target 'summary.md') -Encoding UTF8
$markdown | Write-Host
foreach ($c in @($summary.compared | Where-Object { $_.verdict -like 'not distinguishable*' -and -not (Test-CardProgram $_.metric) })) {
    Write-Warning "$($c.metric): B - A = $(Format-Number $c.difference) is inside the run-to-run spread of $(Format-Number $c.spread): not distinguishable from noise."
}
Write-Host "Written: $(Join-Path $target 'summary.csv') and summary.md"

if ($SelfTest) {
    # A-1: a menu report of 150 draws/frame (dropped), then fps 30, 32, 34.
    Assert-Row $summary 'A' '1' 'fps' 'samples' 3
    Assert-Row $summary 'A' '1' 'fps' 'median' 32
    Assert-Row $summary 'A' '1' 'fps' 'mean' 32
    Assert-Row $summary 'A' '1' 'fps' 'p5' 30.2
    Assert-Row $summary 'A' '1' 'fps' 'p95' 33.8
    Assert-Row $summary 'A' '1' 'ms/frame' 'median' 31.3
    Assert-Row $summary 'A' '1' 'ms preparing' 'median' 21
    Assert-Row $summary 'A' '1' 'copies MB' 'median' 12.4
    Assert-Row $summary 'A' '1' 'present p95 ms' 'median' 42
    Assert-Row $summary 'A' '1' 'card graphics queue ms' 'median' 28
    Assert-Row $summary 'A' '1' 'card: compute 39f0e9aeb156a61c' 'median' 4.2
    Assert-Row $summary 'A' '1' 'card: compute 6697dff15287e544 (compute queue)' 'samples' 1
    Assert-Row $summary 'A' '1' 'card: between lists: a submission sent and not begun, behind a wait for the copy queue' 'median' 1.1
    Assert-Row $summary 'A' '1' 'card draws: pixel 3333333333333333' 'median' 1.05
    Assert-Row $summary 'A' 'all' 'fps' 'median' 32.5
    Assert-Row $summary 'B' 'all' 'fps' 'median' 38.5
    Assert-Row $summary 'A' 'all' 'draws/frame' 'median' 8025
    Assert-Compared $summary 'fps' 6 1 'differs'
    Assert-Compared $summary 'draws/frame' 25 100 'not distinguishable from noise'
    Assert-Compared $summary 'card graphics queue ms' (-4) 0 'one run: no spread'
    if ($summary.rows | Where-Object { $_.side -eq 'A' -and $_.run -eq '2' -and $_.metric -like 'card*' }) {
        throw 'self-test: A-2 has no card lines, yet card rows'
    }
    Write-Host 'Self-test passed.'
}
