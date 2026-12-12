$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'Capture-Smoke.ps1')

function Assert-Ended($Decision, [string]$Expected) {
    if ([string]$Decision.Ended -ne $Expected) {
        throw "Expected '$Expected', got '$($Decision.Ended)'."
    }
}

$start = [datetimeoffset]::Parse('2026-01-01T10:00:00Z')
$hash = '1234567890abcdef'
$other = 'fedcba0987654321'
$frame = 'INFO larp_gpu::host: 30.0 fps, 33.3 ms/frame (2.0 ms preparing), 5000 draws/frame'
$frameLine = 'fps, [\d.]+ ms/frame \(.*\), (\d+) draws/frame'
$refusal = 'its registry texture has no supported capture copy state (mip handle)'
$temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$root = Join-Path $temp ('larp-smoke-test-' + [guid]::NewGuid().ToString('N'))
$packages = Join-Path $root 'capture output'
$dir = Join-Path $packages "$hash-1"
$manifest = Join-Path $dir 'manifest.json'
$otherDir = Join-Path $packages "$other-2"
$otherManifest = Join-Path $otherDir 'manifest.json'
$menuMessage = 'INFO larp_gpu::pipeline::make: pipelines: every queued one is made, the title gets its input made=95239 held_ms=15000'
$menu = "2026-01-01T10:00:15Z $menuMessage"
$world = "2026-01-01T10:00:20Z $frame"
$written = "2026-01-01T10:00:22Z  INFO larp_gpu::passrec::package: dispatch package: written program=" +
    ('"{0}" dir={1} outputs=1' -f $hash, $dir)
$refused = "2026-01-01T10:00:23Z  WARN larp_gpu::passrec::package: dispatch package: not written, $refusal program=" +
    ('"{0}"' -f $hash)

function Decide(
    [string[]]$Lines, [int]$Elapsed = 25, [int]$MenuTimeout = 480, [int]$WorldTimeout = 120,
    [string[]]$Targets = @($hash), [scriptblock]$ValidatePackage
) {
    Get-CaptureSmokeDecision $Lines $start $start.AddSeconds($Elapsed) $Targets $packages @($refusal) $frameLine 2000 30 $MenuTimeout $WorldTimeout $null $null $ValidatePackage
}

try {
    if (-not (Test-CaptureSmokeWatch @($hash) "${hash}:p") -or
        -not (Test-CaptureSmokeWatch @($hash) "${hash}:pa") -or
        -not (Test-CaptureSmokeWatch @($hash.ToUpperInvariant(), $other) "${other}:pa,${hash}:p") -or
        (Test-CaptureSmokeWatch @($hash, $other) "${hash}:p") -or
        (Test-CaptureSmokeWatch @($hash) "${hash}:p,${other}:p") -or
        (Test-CaptureSmokeWatch @($hash) "${hash}:p,${hash}:pa") -or
        (Test-CaptureSmokeWatch @($hash, $hash) "${hash}:p") -or
        (Test-CaptureSmokeWatch @($hash) "${hash}:a")) {
        throw 'The recorder must watch exactly the selected complete hashes in capture modes.'
    }

    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    Assert-Ended (Decide @($refused, $written) 99) ''
    Assert-Ended (Decide @("2026-01-01T09:59:59Z $frame", $refused) 99) ''
    Assert-Ended (Decide @($menu, $world, $written)) ''

    Set-Content -LiteralPath $manifest -NoNewline -Value '{"schema":"viper.draw/1","program":'
    Assert-Ended (Decide @($menu, $world, $written)) ''
    $valid = '{"schema":"viper.draw/1","program":{"hash":"' + $hash + '","stage":"pixel"},"draw":{"call":{}}' +
        ',"resources":[{"kind":"buffer"}],"outputs":[{"resource":0,"hash":"' + ('e' * 64) + '"}]}'
    Set-Content -LiteralPath $manifest -NoNewline -Value $valid
    Assert-Ended (Decide @($menu, $world, $written)) ''
    Set-Content -LiteralPath $manifest -Value ($valid.Replace($hash, $other))
    Assert-Ended (Decide @($menu, $world, $written)) ''
    Set-Content -LiteralPath $manifest -Value $valid
    (Get-Item -LiteralPath $manifest).LastWriteTimeUtc = $start.UtcDateTime.AddSeconds(-1)
    Assert-Ended (Decide @($menu, $world, $written)) ''
    (Get-Item -LiteralPath $manifest).LastWriteTimeUtc = $start.UtcDateTime.AddSeconds(22)

    Assert-Ended (Decide @($menu, $world, $written.Replace('outputs=1', 'outputs=0'))) ''
    Assert-Ended (Decide @($menu, $world, $written.Replace('outputs=1', 'outputs=2'))) ''
    Assert-Ended (Decide @($menu, $world, $written.Replace('larp_gpu::passrec::package:', 'launcher:'))) ''
    Set-Content -LiteralPath $manifest -Value ($valid.Replace('"resource":0', '"resource":1'))
    Assert-Ended (Decide @($menu, $world, $written)) ''
    Set-Content -LiteralPath $manifest -Value ($valid.Replace(('e' * 64), 'invalid'))
    Assert-Ended (Decide @($menu, $world, $written)) ''
    Set-Content -LiteralPath $manifest -Value $valid

    $done = Decide @($menu, $world, $written)
    Assert-Ended $done 'capture smoke written'
    if ($done.Manifest -ne $manifest -or $done.MenuReady -ne $start.AddSeconds(15) -or $done.World -ne $start.AddSeconds(20)) {
        throw 'Wrong manifest or world time.'
    }

    New-Item -ItemType Directory -Path $otherDir | Out-Null
    $dispatch = $valid.Replace($hash, $other).Replace('viper.draw/1', 'viper.dispatch/1').
        Replace('"stage":"pixel"', '"stage":"compute"').Replace('"draw":{"call":{}}', '"dispatch":[1,2,3]')
    $otherWritten = $written.Replace($hash, $other).Replace("$other-1", "$other-2").
        Replace('10:00:22Z', '10:00:24Z')
    Set-Content -LiteralPath $otherManifest -Value ($dispatch.Replace('[1,2,3]', '[0,2,3]'))
    Assert-Ended (Decide @($menu, $world, $otherWritten) -Targets @($hash, $other)) ''
    Set-Content -LiteralPath $otherManifest -Value $dispatch
    $checked = [Collections.Generic.List[string]]::new()
    $validator = {
        param($directory)
        $checked.Add($directory)
        return $directory -eq $otherDir
    }.GetNewClosure()
    $multi = Decide @($menu, $world, $written, $refused, $otherWritten) -Targets @($hash, $other) -ValidatePackage $validator
    Assert-Ended $multi 'capture smoke written'
    if ($multi.Program -ne $other -or $multi.Manifest -ne $otherManifest -or $multi.Outputs -ne 1 -or
        $multi.Refusals[$hash] -ne $refusal -or $multi.Refusal -or
        $checked.Count -ne 2 -or $checked[0] -ne $dir -or $checked[1] -ne $otherDir) {
        throw 'A rejected validation or a stable refusal must not prevent the next shader from winning.'
    }
    Assert-Ended (Decide @($menu, $world, $refused, $refused.Replace($hash, $other)) 50 -Targets @($hash, $other)) 'capture smoke window elapsed'
    $beforeWorldMulti = $otherWritten.Replace('10:00:24Z', '10:00:10Z')
    $multi = Decide @($beforeWorldMulti, $menu, $world, $written) -Targets @($hash, $other)
    if ($multi.Program -ne $other -or $multi.MenuReady -or $multi.World) {
        throw 'The first accepted package can end a multi-target capture before the world.'
    }
    $multi = Decide @($menu, $world, $written, $otherWritten) -Targets @($hash.ToUpperInvariant(), $other)
    if ($multi.Program -ne $hash -or $multi.Manifest -ne $manifest) { throw 'The first accepted package must win.' }
    $early = $written.Replace('10:00:22Z', '10:00:12Z')
    $beforeWorld = Decide @($early, $menu, $world) 25
    Assert-Ended $beforeWorld 'capture smoke written'
    if ($beforeWorld.MenuReady -or $beforeWorld.World -or $beforeWorld.Manifest -ne $manifest) {
        throw 'A confirmed capture eight seconds before the world must end the run on its own.'
    }
    Assert-Ended (Decide @($early) 480) 'capture smoke written'
    Assert-Ended (Decide @($early.Replace('10:00:12Z', '09:59:59Z'), $menu, $world) 50) 'capture smoke window elapsed'
    Assert-Ended (Decide @($early.Replace('10:00:12Z', '10:08:01Z')) 481) 'capture smoke menu wait elapsed'
    Assert-Ended (Decide @($menu, $world, $written.Replace($hash, $other))) ''
    Assert-Ended (Decide @($menu, $world, $written.Replace($dir, (Join-Path $root "$hash-1")))) ''
    Assert-Ended (Decide @($menu, $world, $refused.Replace($refusal, 'its list has not run yet'))) ''
    Assert-Ended (Decide @($menu, $world, $refused.Replace($hash, $other))) ''
    Assert-Ended (Decide @($refused.Replace('10:00:23Z', '10:00:14Z'), $menu, $world)) ''
    $stop = Decide @($menu, $world, $refused)
    Assert-Ended $stop 'capture smoke refused'
    if ($stop.Refusal -ne $refusal) { throw 'Wrong refusal.' }
    $slotReason = "slot 927: $refusal"
    $bySlot = $refused.Replace($refusal, $slotReason)
    $stop = Decide @($menu, $world, $bySlot)
    Assert-Ended $stop 'capture smoke refused'
    if ($stop.Refusal -ne $slotReason) { throw 'A matched refusal must keep its raw slot prefix.' }
    $loadingRefusal = $bySlot.Replace('10:00:23Z', '10:00:19Z')
    $stop = Decide @($menu, $loadingRefusal, $world)
    Assert-Ended $stop 'capture smoke refused'
    if ($stop.Refusal -ne $slotReason -or $stop.MenuReady -ne $start.AddSeconds(15) -or $stop.World) {
        throw 'A stable refusal during scene loading must retain its raw reason and the menu timestamp.'
    }
    Assert-Ended (Decide @($loadingRefusal.Replace('10:00:19Z', '09:59:59Z'), $menu, $world)) ''
    Assert-Ended (Decide @($loadingRefusal.Replace('10:00:19Z', '10:00:14Z'), $menu, $world)) ''
    Assert-Ended (Decide @($menu, $loadingRefusal.Replace($refusal, 'its list has not run yet'), $world)) ''

    Assert-Ended (Decide @($menu, $world, $written, $refused)) 'capture smoke written'
    Assert-Ended (Decide @($menu, $world, $refused.Replace('10:00:23Z', '10:00:21Z'), $written)) 'capture smoke refused'
    Assert-Ended (Decide @($menu, $world, $written, '2026-01-01T10:00:24Z ERROR larp_gpu::host: device removal: lost')) 'capture smoke device removal'
    Assert-Ended (Decide @('2026-01-01T10:00:10Z ERROR larp_gpu::host: the submission at the removal, list 1')) 'capture smoke device removal'
    Assert-Ended (Decide @($menu, $world, $written) 51) 'capture smoke written'
    Assert-Ended (Decide @($menu, $world, $written.Replace('10:00:22Z', '10:00:51Z')) 51) 'capture smoke window elapsed'
    Assert-Ended (Decide @($menu, $world) 49) ''
    Assert-Ended (Decide @($menu, $world) 50) 'capture smoke window elapsed'
    Assert-Ended (Decide @() 479) ''
    Assert-Ended (Decide @() 480) 'capture smoke menu wait elapsed'
    Assert-Ended (Decide @($menu, $world) 25 14) 'capture smoke menu wait elapsed'
    Assert-Ended (Decide @($menu, $world) 20 480 4) 'capture smoke world wait elapsed'
    Assert-Ended (Decide @("$($start.AddSeconds(481).ToString('o')) $menuMessage", "2026-01-01T10:08:02Z $frame") 482) 'capture smoke menu wait elapsed'
    Assert-Ended (Decide @("2026-01-01T09:59:59Z $menuMessage", $world) 480) 'capture smoke menu wait elapsed'
    Assert-Ended (Decide @("2026-01-01T10:00:14Z INFO launcher: announcement $menuMessage", $world) 480) 'capture smoke menu wait elapsed'

    $lateMenu = "2026-01-01T10:07:20Z $menuMessage"
    $insideGrace = "2026-01-01T10:09:19Z $frame"
    $outsideGrace = "2026-01-01T10:09:21Z $frame"
    $grace = Decide @($lateMenu) 480
    Assert-Ended $grace ''
    if ($grace.MenuReady -ne $start.AddSeconds(440) -or $grace.World) {
        throw 'A menu ready at 440 s must have its own full grace period.'
    }
    Assert-Ended (Decide @($lateMenu) 559) ''
    Assert-Ended (Decide @($lateMenu) 560) 'capture smoke world wait elapsed'
    Assert-Ended (Decide @($lateMenu, $outsideGrace) 561) 'capture smoke world wait elapsed'
    Assert-Ended (Decide @($lateMenu, $loadingRefusal.Replace('10:00:19Z', '10:09:19Z')) 561) 'capture smoke refused'
    Assert-Ended (Decide @($lateMenu, $loadingRefusal.Replace('10:00:19Z', '10:09:21Z')) 561) 'capture smoke world wait elapsed'
    Assert-Ended (Decide @($menu, $world, $bySlot.Replace('10:00:23Z', '10:00:50Z')) 51) 'capture smoke refused'
    Assert-Ended (Decide @($menu, $world, $bySlot.Replace('10:00:23Z', '10:00:51Z')) 51) 'capture smoke window elapsed'
    $worldCheck = Decide @($lateMenu, $insideGrace) 588
    Assert-Ended $worldCheck ''
    if ($worldCheck.World -ne $start.AddSeconds(559)) { throw 'Wrong world timestamp inside grace.' }
    Assert-Ended (Decide @($lateMenu, $insideGrace) 589) 'capture smoke window elapsed'
    $drawn = '2026-01-01T10:07:20Z  INFO larp_gpu::pipeline::make: pipelines: those drawn and dispatched before are made, the title gets its input (LARP_PIPELINE_HOLD=drawn) made=18234 held_ms=440000'
    if ((Decide @($drawn) 480).MenuReady -ne $start.AddSeconds(440)) {
        throw 'Drawn-mode release must start the menu grace period.'
    }

    $log = Join-Path $root 'play.log'
    [IO.File]::WriteAllText($log, $world + [char]10 + $written)
    $snapshot = @(Read-CaptureSmokeLog $log $start)
    if ($snapshot.Count -ne 1 -or $snapshot[0] -ne $world) { throw 'Partial log lines must not be consumed.' }

    $fakePackage = Join-Path $root 'pilot package'
    $bin = Join-Path $fakePackage 'bin'
    New-Item -ItemType Directory -Path $bin -Force | Out-Null
    New-Item -ItemType File -Path (Join-Path $bin 'larp.exe'), (Join-Path $fakePackage 'series-s.cmd') | Out-Null
    $bench = Join-Path $PSScriptRoot 'Run-Bench.ps1'
    $launchOptions = @{
        Package = $fakePackage
        Sides = 'A'
        Runs = 1
        Label = 'cli-smoke'
        OutDir = $root
        WhatIf = $true
        EnvA = @{
            LARP_RECORD = "${hash}:p"
            LARP_RECORD_PACKAGES_DIR = Join-Path $root 'fresh captures'
        }
    }
    & $bench @launchOptions -CaptureSmokeTarget $hash
    $launchOptions.EnvA.LARP_RECORD = "${other}:pa,${hash}:p"
    try {
        & $bench @launchOptions -CaptureSmokeTarget $hash, $other
        throw 'Multiple targets were accepted without a validator.'
    }
    catch {
        if ($_.Exception.Message -notlike 'Multiple capture targets require *') { throw }
    }
    $testExecutable = [Diagnostics.Process]::GetCurrentProcess().Path
    & $bench @launchOptions -CaptureSmokeTargets $hash, $other -CaptureSmokeProbe $testExecutable
    if (Test-Path -LiteralPath (Join-Path $root 'cli-smoke')) { throw 'WhatIf must never launch a pilot.' }

    & {
        $launcher = [Diagnostics.Process]::GetCurrentProcess()
        $exe = Join-Path $root 'larp.exe'
        $otherExe = Join-Path $root 'other\larp.exe'
        $before = $launcher.StartTime.AddSeconds(-1)
        $after = $launcher.StartTime.AddSeconds(1)
        $launcherInfo = @{ ProcessId = $launcher.Id; CreationDate = $launcher.StartTime }
        $tree = @(
            @{ ProcessId = 999901; ParentProcessId = 0; ExecutablePath = $exe; CreationDate = $after }
            @{ ProcessId = 999902; ParentProcessId = $launcher.Id; ExecutablePath = $otherExe; CreationDate = $after }
            @{ ProcessId = 999903; ParentProcessId = $launcher.Id; ExecutablePath = $exe; CreationDate = $before }
            @{ ProcessId = 999904; ParentProcessId = $launcher.Id; ExecutablePath = $exe; CreationDate = $after }
        )
        function Get-CimInstance($ClassName, $Filter) {
            if ($Filter -eq "Name='larp.exe'") { return $tree }
            if ($Filter -eq "ProcessId=$($launcher.Id)") { return $launcherInfo }
        }
        function Get-Process($Id) {
            if ($Id -ne 999904) { throw "Tried to open unrelated PID $Id." }
            return @{ Id = $Id; Handle = 0; HasExited = $false; Path = $exe; StartTime = $after }
        }
        $owned = Find-CaptureSmokeGame $launcher $exe
        if ($owned.Id -ne 999904) { throw 'Failed to identify the owned process.' }
    }
    Write-Host 'Capture smoke self-test passed.'
}
finally {
    if ((Split-Path -Parent ([IO.Path]::GetFullPath($root))).TrimEnd('\') -ne $temp.TrimEnd('\') -or
        (Split-Path -Leaf $root) -notmatch '^larp-smoke-test-[0-9a-f]{32}$') {
        throw 'Unexpected synthetic temporary directory.'
    }
    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force }
}
