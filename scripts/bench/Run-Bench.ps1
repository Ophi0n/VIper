<#
.SYNOPSIS
Runs the A/B/A/B benchmark of docs/viper/07-protocole-de-mesure.md, step 4.

.DESCRIPTION
Starts a release package's launcher once per run, -Runs rounds of A and B, with each side's
LARP_* variables set for that run only. You load the save and drive the route.

Within each round the sides run in an order drawn from -Seed (-Order random, the default),
or A then B (-Order fixed); the seed, the round and the position are kept in run.json. Three
rounds can never give an exact rank test below p = 0.10: six is the floor, eight to ten is
better (docs/viper/lab/recherche-mesure.md). -Sides A or -Sides B runs one side only.

A run ends when larp.exe exits, or -Seconds after the world is on screen; the game is then
closed. The source has no log line for "the world is running" ("the title gets its input"
is the menu), so it is taken as the first 5-second frame line of logs\play.log with at
least -MinDraws draws/frame.

Each run leaves <OutDir>\<Label>\<A|B>-<n>\play.log and run.json, for Summarize-Bench.ps1.
In a package this reads bin\larp.exe and logs\play.log and starts the launcher; it writes
only under -OutDir and never opens the game's files.

-CaptureSmokeTarget opts a single run into a short capture check. Pass one hash or a
comma-separated array of hashes. Set LARP_RECORD to the same hashes with :p or :pa per
hash and LARP_RECORD_PACKAGES_DIR to a fresh absolute folder in the run's environment.
For multiple hashes, -CaptureSmokeProbe must name viper-probe.exe with check-package support.
The default menu wait is 480 seconds from launch (-CaptureSmokeMenuTimeoutSeconds).
After the menu gets its input, the first in-world report has 120 seconds
(-CaptureSmokeWorldTimeoutSeconds). The capture window is then 30 seconds. A confirmed written
package with observable outputs ends the run as soon as it is validated. With one target,
an exact -CaptureSmokeStableRefusal can end it after the menu accepts input. With multiple
targets, refusals are recorded and the remaining capture window stays open.
The smoke child logs at info because its menu, frame and capture markers require that level.

.EXAMPLE
.\Run-Bench.ps1 -PackageA C:\larp-dev -PackageB C:\larp-branch -Label loop-exit

.EXAMPLE
.\Run-Bench.ps1 -Package C:\larp-dev -EnvA @{} -EnvB @{ LARP_LOOP_EXIT = 0; LARP_JOIN_EDGES = 0 } -WhatIf
#>
[CmdletBinding(SupportsShouldProcess = $true)]
param(
    [string]$PackageA,
    [string]$PackageB,
    # One package for both sides, told apart by -EnvA and -EnvB.
    [string]$Package,
    [hashtable]$EnvA = @{},
    [hashtable]$EnvB = @{},
    [int]$Runs = 6,
    [ValidateSet('random', 'fixed')]
    [string]$Order = 'random',
    [int]$Seed = (Get-Random -Maximum ([int]::MaxValue)),
    [ValidateSet('AB', 'A', 'B')]
    [string]$Sides = 'AB',
    [int]$Seconds = 180,
    [string]$Label = (Get-Date -Format 'yyyyMMdd-HHmmss'),
    # The package's own start file, as double-clicked: series-s.cmd or series-x.cmd.
    [string]$Launcher = 'series-s.cmd',
    [int]$MinDraws = 2000,
    [string]$OutDir = 'bench',
    [Alias('CaptureSmokeTargets')]
    [ValidatePattern('^[0-9a-fA-F]{16}$')]
    [string[]]$CaptureSmokeTarget = @(),
    [string]$CaptureSmokeProbe,
    [string[]]$CaptureSmokeStableRefusal = @(),
    [ValidateRange(1, 2147483647)]
    [int]$CaptureSmokeMenuTimeoutSeconds = 480,
    [ValidateRange(1, 2147483647)]
    [int]$CaptureSmokeWorldTimeoutSeconds = 120
)

$ErrorActionPreference = 'Stop'
$startupSeconds = 120
$pollSeconds = 5
# crates/larp-gpu/src/host.rs: "{fps:.1} fps, {ms:.1} ms/frame (...), {draws:.0} draws/frame; ..."
$frameLine = 'fps, [\d.]+ ms/frame \(.*\), (\d+) draws/frame'

function Set-ProcessVariable([string]$name, $value) {
    if ($null -eq $value -or "$value" -eq '') {
        Remove-Item -LiteralPath "Env:\$name" -ErrorAction SilentlyContinue
    }
    else {
        Set-Item -LiteralPath "Env:\$name" -Value "$value"
    }
}

function Test-WorldRunning([string]$log, [datetime]$since) {
    $file = Get-Item -LiteralPath $log -ErrorAction SilentlyContinue
    if (-not $file -or $file.LastWriteTime -lt $since) { return $false }
    foreach ($line in @(Get-Content -LiteralPath $log -ErrorAction SilentlyContinue)) {
        if ($line -match $frameLine -and [int]$Matches[1] -ge $MinDraws) { return $true }
    }
    return $false
}

function Stop-Game($started) {
    foreach ($larp in @(Get-Process -Name larp -ErrorAction SilentlyContinue)) {
        try {
            [void]$larp.CloseMainWindow()
            if (-not $larp.WaitForExit(20000)) { $larp.Kill() }
        }
        catch { Write-Warning "larp.exe (process $($larp.Id)) was not closed: $_" }
    }
    # A launcher that waits for a key after the game would hold the next run up.
    if ($started -and -not $started.WaitForExit(15000)) { & taskkill.exe /PID $started.Id /T /F | Out-Null }
}

if ($Package) { $PackageA = $Package; $PackageB = $Package }
if (-not $PackageA -or -not $PackageB) { throw 'Give -PackageA and -PackageB, or -Package with -EnvA and -EnvB.' }
if ($Launcher -notmatch '\.(cmd|bat|exe)$') { throw "-Launcher is a .cmd, .bat or .exe of the package, not $Launcher" }
foreach ($name in @($EnvA.Keys) + @($EnvB.Keys)) {
    if ($name -notmatch '^LARP_\w+$') { throw "Not a LARP_* variable: $name" }
}

$chosen = @(
    @(
        @{ Name = 'A'; Package = (Resolve-Path -LiteralPath $PackageA).Path; Env = $EnvA },
        @{ Name = 'B'; Package = (Resolve-Path -LiteralPath $PackageB).Path; Env = $EnvB }
    ) | Where-Object { $Sides.Contains($_.Name) }
)

$smoke = $CaptureSmokeTarget.Count -gt 0
if (-not $smoke -and ($CaptureSmokeStableRefusal.Count -or
    $PSBoundParameters.ContainsKey('CaptureSmokeProbe') -or
    $PSBoundParameters.ContainsKey('CaptureSmokeMenuTimeoutSeconds') -or
    $PSBoundParameters.ContainsKey('CaptureSmokeWorldTimeoutSeconds'))) {
    throw 'Capture smoke options require CaptureSmokeTarget.'
}
if ($smoke) {
    . (Join-Path $PSScriptRoot 'Capture-Smoke.ps1')
    if ($Runs -ne 1 -or $chosen.Count -ne 1) { throw 'A capture smoke test needs -Runs 1 and one side.' }
    if (-not $PSBoundParameters.ContainsKey('Seconds')) { $Seconds = 30 }
    if ($Seconds -lt 1) { throw 'A capture smoke window must be positive.' }
    $pollSeconds = 1
    $smokeSide = $chosen[0].Env
    if (-not (Test-CaptureSmokeWatch $CaptureSmokeTarget $smokeSide['LARP_RECORD'])) {
        $expectedRecord = ($CaptureSmokeTarget | ForEach-Object { "${_}:p" }) -join ','
        throw "Set LARP_RECORD to exactly the selected hashes, for example $expectedRecord. Each can use :pa."
    }
    $validatePackage = $null
    if ($CaptureSmokeProbe) {
        $probe = Get-Item -LiteralPath $CaptureSmokeProbe
        if ($probe.PSIsContainer -or $probe.Extension -ne '.exe') {
            throw 'CaptureSmokeProbe must point to a viper-probe.exe that supports check-package.'
        }
        $probePath = $probe.FullName
        $validatePackage = {
            param([string]$Directory)
            try {
                & $probePath check-package $Directory > $null 2> $null
                return $LASTEXITCODE -eq 0
            }
            catch { return $false }
        }.GetNewClosure()
    }
    elseif ($CaptureSmokeTarget.Count -gt 1) {
        throw 'Multiple capture targets require -CaptureSmokeProbe with check-package support.'
    }
    $packages = [string]$smokeSide['LARP_RECORD_PACKAGES_DIR']
    if (-not $packages -or -not [IO.Path]::IsPathRooted($packages)) {
        throw 'Set LARP_RECORD_PACKAGES_DIR to an absolute, fresh folder.'
    }
    $packages = [IO.Path]::GetFullPath($packages)
    $packageDir = Get-Item -LiteralPath $packages -Force -ErrorAction SilentlyContinue
    if ($packageDir -and (-not $packageDir.PSIsContainer -or
        ($packageDir.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        (Get-ChildItem -LiteralPath $packages -Force | Select-Object -First 1))) {
        throw 'A capture smoke test needs a fresh package output folder.'
    }
}
$root = Join-Path $OutDir $Label
if (Test-Path -LiteralPath $root) { throw "$root exists already: give another -Label." }
$draw = [System.Random]::new($Seed)
Write-Host "Order $Order, seed $Seed, $Runs rounds of $Sides"

for ($n = 1; $n -le $Runs; $n++) {
    $round = @($chosen)
    if ($Order -eq 'random') { $round = @($round | Sort-Object { $draw.Next() }) }
    $position = 0
    foreach ($side in $round) {
        $position++
        $dir = $side.Package
        $exe = Join-Path $dir 'bin\larp.exe'
        $launch = Join-Path $dir $Launcher
        $log = Join-Path $dir 'logs\play.log'
        $info = Join-Path $dir 'bin\BUILD-INFO.txt'
        $dest = Join-Path $root "$($side.Name)-$n"
        foreach ($needed in $exe, $launch) {
            if (-not (Test-Path -LiteralPath $needed)) { throw "Missing: $needed" }
        }
        $variables = @($side.Env.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join ' '
        $what = "start $launch with [$variables], measure $Seconds s of the world, copy $log"
        if ($smoke) {
            $what = "start $launch, check capture $($CaptureSmokeTarget -join ', ') with $CaptureSmokeMenuTimeoutSeconds s for the menu, $CaptureSmokeWorldTimeoutSeconds s to enter the world and $Seconds s in-world, copy $log"
        }
        if (-not $PSCmdlet.ShouldProcess($dest, $what)) { continue }
        if (Get-Process -Name larp -ErrorAction SilentlyContinue) { throw 'larp.exe is running already: close it first.' }
        Write-Host "[$($side.Name)-$n] $what"

        $runEnv = $side.Env.Clone()
        if ($smoke) {
            $runEnv['LARP_LOG'] = 'info'
            $runEnv['RUST_LOG'] = 'info'
        }
        $saved = @{}
        foreach ($name in $runEnv.Keys) {
            $saved[$name] = [Environment]::GetEnvironmentVariable($name)
            Set-ProcessVariable $name ($runEnv[$name])
        }
        $start = Get-Date
        $menuReady = $null
        $world = $null
        $started = $null
        $seen = $false
        $gone = 0
        $ended = 'larp.exe exited'
        $captureGame = $null
        $smokeResult = $null
        $smokeEndedAt = $null
        try {
            $started = Start-Process -FilePath $launch -WorkingDirectory $dir -PassThru
            if ($smoke) { $null = $started.Handle }
            while ($true) {
                Start-Sleep -Seconds $pollSeconds
                if ($smoke) {
                    if (-not $captureGame) { $captureGame = Find-CaptureSmokeGame $started $exe }
                    $lines = @()
                    if ($captureGame) { $lines = @(Read-CaptureSmokeLog $log $start) }
                    $smokeResult = Get-CaptureSmokeDecision $lines $start (Get-Date) $CaptureSmokeTarget $packages `
                        $CaptureSmokeStableRefusal $frameLine $MinDraws $Seconds $CaptureSmokeMenuTimeoutSeconds `
                        $CaptureSmokeWorldTimeoutSeconds $menuReady $world $validatePackage
                    if (-not $menuReady -and $smokeResult.MenuReady) {
                        Write-Host "  the menu is ready: waiting up to $CaptureSmokeWorldTimeoutSeconds s to enter the world"
                    }
                    $menuReady = $smokeResult.MenuReady
                    if (-not $world -and $smokeResult.World) {
                        Write-Host "  the world is running: checking capture for up to $Seconds s"
                    }
                    $world = $smokeResult.World
                    if ($smokeResult.Ended) {
                        $ended = $smokeResult.Ended
                        $smokeEndedAt = Get-Date
                        break
                    }
                    $running = $captureGame -and -not $captureGame.HasExited
                } else {
                    $running = @(Get-Process -Name larp -ErrorAction SilentlyContinue).Count -gt 0
                }
                # A launcher may run larp.exe for a moment before the game: two polls without one end the run.
                if ($running) { $seen = $true; $gone = 0 }
                elseif ($seen) { $gone++; if ($gone -ge 2) { break } }
                elseif ((Get-Date) -gt $start.AddSeconds($startupSeconds)) {
                    throw "larp.exe did not start within $startupSeconds s of $launch"
                }
                if ($smoke) { continue }
                if (-not $world -and (Test-WorldRunning $log $start)) {
                    $world = Get-Date
                    Write-Host "  the world is running: measuring for $Seconds s"
                }
                if ($world -and (Get-Date) -ge $world.AddSeconds($Seconds)) { $ended = 'window elapsed'; break }
            }
        }
        finally {
            try {
                if ($smoke) { Stop-CaptureSmoke $captureGame $started }
                else { Stop-Game $started }
            }
            finally {
                foreach ($name in $saved.Keys) { Set-ProcessVariable $name ($saved[$name]) }
            }
        }
        $finished = Get-Date

        New-Item -ItemType Directory -Force -Path $dest | Out-Null
        $written = Get-Item -LiteralPath $log -ErrorAction SilentlyContinue
        if ($written -and $written.LastWriteTime -ge $start) {
            Copy-Item -LiteralPath $log -Destination (Join-Path $dest 'play.log')
        }
        else {
            Write-Warning "$log was not written by this run: nothing copied."
        }
        if (-not $world -and $ended -ne 'capture smoke written') {
            Write-Warning "No frame line of $MinDraws draws/frame or more: the world never ran."
        }
        $record = [ordered]@{
            label        = $Label
            side         = $side.Name
            run          = $n
            position     = $position
            order        = $Order
            seed         = $Seed
            package      = $dir
            launcher     = $Launcher
            env          = $runEnv
            larpSha256   = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
            buildInfo    = $(if (Test-Path -LiteralPath $info) { [IO.File]::ReadAllText($info) })
            started      = $start.ToUniversalTime().ToString('o')
            worldRunning = $(if ($world) { $world.ToUniversalTime().ToString('o') })
            finished     = $finished.ToUniversalTime().ToString('o')
            seconds      = $Seconds
            minDraws     = $MinDraws
            ended        = $ended
        }
        if ($smoke) {
            $record['menuReady'] = if ($menuReady) { $menuReady.ToUniversalTime().ToString('o') }
            $record['captureSmoke'] = @{
                target = $(if ($CaptureSmokeTarget.Count -eq 1) { $CaptureSmokeTarget[0] })
                targets = $CaptureSmokeTarget
                menuTimeoutSeconds = $CaptureSmokeMenuTimeoutSeconds
                worldTimeoutSeconds = $CaptureSmokeWorldTimeoutSeconds
                launchToMenuSeconds = $(if ($menuReady) { [math]::Round(($menuReady - [datetimeoffset]$start).TotalSeconds, 3) })
                menuToWorldSeconds = $(if ($world) { [math]::Round(($world - $menuReady).TotalSeconds, 3) })
                checkEndedAt = $(if ($smokeEndedAt) { $smokeEndedAt.ToUniversalTime().ToString('o') })
                manifest = $smokeResult.Manifest
                program = $smokeResult.Program
                outputs = $smokeResult.Outputs
                refusal = $smokeResult.Refusal
                refusals = $smokeResult.Refusals
            }
            Write-Host "  $ended"
        }
        $record | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $dest 'run.json') -Encoding UTF8
    }
}
Write-Host "Done: $root. Next: .\Summarize-Bench.ps1 -Path $root"
