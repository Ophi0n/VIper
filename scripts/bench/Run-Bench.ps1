<#
.SYNOPSIS
Runs the A/B/A/B benchmark of docs/viper/07-protocole-de-mesure.md, step 4.

.DESCRIPTION
Starts a release package's launcher once per run, A then B, -Runs times, with each side's
LARP_* variables set for that run only. You load the save and drive the route.

A run ends when larp.exe exits, or -Seconds after the world is on screen; the game is then
closed. The source has no log line for "the world is running" ("the title gets its input"
is the menu), so it is taken as the first 5-second frame line of logs\play.log with at
least -MinDraws draws/frame.

Each run leaves <OutDir>\<Label>\<A|B>-<n>\play.log and run.json, for Summarize-Bench.ps1.
In a package this reads bin\larp.exe and logs\play.log and starts the launcher; it writes
only under -OutDir and never opens the game's files.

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
    [int]$Runs = 3,
    [int]$Seconds = 180,
    [string]$Label = (Get-Date -Format 'yyyyMMdd-HHmmss'),
    # The package's own start file, as double-clicked: series-s.cmd or series-x.cmd.
    [string]$Launcher = 'series-s.cmd',
    [int]$MinDraws = 2000,
    [string]$OutDir = 'bench'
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

$sides = @(
    @{ Name = 'A'; Package = (Resolve-Path -LiteralPath $PackageA).Path; Env = $EnvA },
    @{ Name = 'B'; Package = (Resolve-Path -LiteralPath $PackageB).Path; Env = $EnvB }
)
$root = Join-Path $OutDir $Label
if (Test-Path -LiteralPath $root) { throw "$root exists already: give another -Label." }

for ($n = 1; $n -le $Runs; $n++) {
    foreach ($side in $sides) {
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
        if (-not $PSCmdlet.ShouldProcess($dest, $what)) { continue }
        if (Get-Process -Name larp -ErrorAction SilentlyContinue) { throw 'larp.exe is running already: close it first.' }
        Write-Host "[$($side.Name)-$n] $what"

        $saved = @{}
        foreach ($name in $side.Env.Keys) {
            $saved[$name] = [Environment]::GetEnvironmentVariable($name)
            Set-ProcessVariable $name ($side.Env[$name])
        }
        $start = Get-Date
        $world = $null
        $started = $null
        $seen = $false
        $gone = 0
        $ended = 'larp.exe exited'
        try {
            $started = Start-Process -FilePath $launch -WorkingDirectory $dir -PassThru
            while ($true) {
                Start-Sleep -Seconds $pollSeconds
                # A launcher may run larp.exe for a moment before the game: two polls without one end the run.
                if (Get-Process -Name larp -ErrorAction SilentlyContinue) { $seen = $true; $gone = 0 }
                elseif ($seen) { $gone++; if ($gone -ge 2) { break } }
                elseif ((Get-Date) -gt $start.AddSeconds($startupSeconds)) {
                    throw "larp.exe did not start within $startupSeconds s of $launch"
                }
                if (-not $world -and (Test-WorldRunning $log $start)) {
                    $world = Get-Date
                    Write-Host "  the world is running: measuring for $Seconds s"
                }
                if ($world -and (Get-Date) -ge $world.AddSeconds($Seconds)) { $ended = 'window elapsed'; break }
            }
        }
        finally {
            Stop-Game $started
            foreach ($name in $saved.Keys) { Set-ProcessVariable $name ($saved[$name]) }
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
        if (-not $world) { Write-Warning "No frame line of $MinDraws draws/frame or more: the world never ran." }
        [ordered]@{
            label        = $Label
            side         = $side.Name
            run          = $n
            package      = $dir
            launcher     = $Launcher
            env          = $side.Env
            larpSha256   = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
            buildInfo    = $(if (Test-Path -LiteralPath $info) { [IO.File]::ReadAllText($info) })
            started      = $start.ToUniversalTime().ToString('o')
            worldRunning = $(if ($world) { $world.ToUniversalTime().ToString('o') })
            finished     = $finished.ToUniversalTime().ToString('o')
            seconds      = $Seconds
            minDraws     = $MinDraws
            ended        = $ended
        } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $dest 'run.json') -Encoding UTF8
    }
}
Write-Host "Done: $root. Next: .\Summarize-Bench.ps1 -Path $root"
