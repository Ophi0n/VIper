<#
.SYNOPSIS
UNTESTED. Level-B capture of one translated frame with PIX, then its events timed by pixtool.

.DESCRIPTION
Never run yet: written from PIX's documentation (docs/viper/lab/recherche-capture-rejeu.md,
section 4.2) and the protocol of docs/viper/lab/capture-niveau-c.md, section "Niveau B".

Starts a release package's launcher with LARP_PIX=1 (PIX's capture libraries loaded before
the device, so PIX can attach) and LARP_MARKERS=1 (a marker naming the title's programs before
every draw and dispatch). You drive the game to the point of the route, attach PIX to larp.exe
(GPU Capture), take one frame and save it as <OutDir>\frame.wpix; the script waits for that
file. Then pixtool replays it -Repeats times with --enable-recreate-at-gpuva and saves each
event list with its counters, and pix_events.py sums the GPU time per title program.

The capture holds the title's data: it stays in -OutDir, which must lie outside any git
repository. Only programs.csv (program hashes and numbers) may leave the PC.

.EXAMPLE
.\Capture-PixFrame.ps1 -Package C:\larp-dev -OutDir D:\captures\b-2026-12-10
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Package,
    [Parameter(Mandatory = $true)][string]$OutDir,
    [string]$Launcher = 'series-s.cmd',
    [hashtable]$Env = @{},
    [int]$Repeats = 5,
    [string]$PixTool = "$env:ProgramFiles\Microsoft PIX\*\pixtool.exe",
    [string]$Python = 'python'
)

$ErrorActionPreference = 'Stop'

function Test-InsideRepository([string]$path) {
    $dir = [IO.Path]::GetFullPath($path)
    while ($dir) {
        if (Test-Path -LiteralPath (Join-Path $dir '.git')) { return $true }
        $dir = Split-Path -Parent $dir
    }
    return $false
}

if (Test-InsideRepository $OutDir) { throw "$OutDir lies in a git repository: captures stay outside." }
foreach ($name in $Env.Keys) {
    if ($name -notmatch '^LARP_\w+$') { throw "Not a LARP_* variable: $name" }
}
$pix = Get-Item -Path $PixTool -ErrorAction SilentlyContinue | Sort-Object FullName | Select-Object -Last 1
if (-not $pix) { throw "pixtool.exe not found at $PixTool" }
$launch = Join-Path (Resolve-Path -LiteralPath $Package).Path $Launcher
if (-not (Test-Path -LiteralPath $launch)) { throw "Missing: $launch" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$capture = Join-Path $OutDir 'frame.wpix'
if (Test-Path -LiteralPath $capture) { throw "$capture exists already." }

$variables = @{ LARP_PIX = '1'; LARP_MARKERS = '1' } + $Env
foreach ($name in $variables.Keys) { Set-Item -LiteralPath "Env:\$name" -Value "$($variables[$name])" }
Start-Process -FilePath $launch -WorkingDirectory (Split-Path -Parent $launch) | Out-Null

Write-Host 'Drive the game to the point of the route, with a warm shader cache (no "being made" in'
Write-Host 'the frame line), frame generation, upscalers and overlays off. Attach PIX to larp.exe'
Write-Host "(GPU Capture), take one frame and save it as $capture."
while (-not (Test-Path -LiteralPath $capture)) { Start-Sleep -Seconds 5 }
Start-Sleep -Seconds 5

for ($n = 1; $n -le $Repeats; $n++) {
    $events = Join-Path $OutDir "events-$n.csv"
    & $pix.FullName open-capture $capture --enable-recreate-at-gpuva save-event-list $events '--counters=*'
    if ($LASTEXITCODE -ne 0) { throw "pixtool failed on playback $n ($LASTEXITCODE)" }
}
$script = Join-Path $PSScriptRoot 'pix_events.py'
$lists = @(Get-ChildItem -LiteralPath $OutDir -Filter 'events-*.csv' | ForEach-Object FullName)
& $Python $script @lists | Set-Content -LiteralPath (Join-Path $OutDir 'programs.csv') -Encoding utf8
Write-Host "Per program: $(Join-Path $OutDir 'programs.csv')"
