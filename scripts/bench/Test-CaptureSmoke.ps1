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
$refusal = 'the texture needs a stable unsupported mode'
$temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$root = Join-Path $temp ('larp-smoke-test-' + [guid]::NewGuid().ToString('N'))
$packages = Join-Path $root 'capture output'
$dir = Join-Path $packages "$hash-1"
$manifest = Join-Path $dir 'manifest.json'
$world = "2026-01-01T10:00:20Z $frame"
$written = "2026-01-01T10:00:22Z  INFO larp_gpu::passrec::package: dispatch package: written program=" +
    ('"{0}" dir={1} outputs=1' -f $hash, $dir)
$refused = "2026-01-01T10:00:23Z  WARN larp_gpu::passrec::package: dispatch package: not written, $refusal program=" +
    ('"{0}"' -f $hash)

function Decide([string[]]$Lines, [int]$Elapsed = 25, [int]$WorldTimeout = 480) {
    Get-CaptureSmokeDecision $Lines $start $start.AddSeconds($Elapsed) $hash $packages @($refusal) $frameLine 2000 30 $WorldTimeout $null
}

try {
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    Assert-Ended (Decide @($refused, $written) 99) ''
    Assert-Ended (Decide @("2026-01-01T09:59:59Z $frame", $refused) 99) ''
    Assert-Ended (Decide @($world, $written)) ''

    Set-Content -LiteralPath $manifest -NoNewline -Value '{"schema":"viper.draw/1","program":'
    Assert-Ended (Decide @($world, $written)) ''
    $valid = '{"schema":"viper.draw/1","program":{"hash":"' + $hash + '","stage":"pixel"},"draw":{"call":{}}}'
    Set-Content -LiteralPath $manifest -NoNewline -Value $valid
    Assert-Ended (Decide @($world, $written)) ''
    Set-Content -LiteralPath $manifest -Value ($valid.Replace($hash, $other))
    Assert-Ended (Decide @($world, $written)) ''
    Set-Content -LiteralPath $manifest -Value $valid
    (Get-Item -LiteralPath $manifest).LastWriteTimeUtc = $start.UtcDateTime.AddSeconds(-1)
    Assert-Ended (Decide @($world, $written)) ''
    (Get-Item -LiteralPath $manifest).LastWriteTimeUtc = $start.UtcDateTime.AddSeconds(22)

    $done = Decide @($world, $written)
    Assert-Ended $done 'capture smoke written'
    if ($done.Manifest -ne $manifest -or $done.World -ne $start.AddSeconds(20)) {
        throw 'Wrong manifest or world time.'
    }
    $early = $written.Replace('10:00:22Z', '10:00:12Z')
    $beforeWorld = Decide @($early, $world) 25
    Assert-Ended $beforeWorld 'capture smoke written'
    if ($beforeWorld.World -or $beforeWorld.Manifest -ne $manifest) {
        throw 'A confirmed capture eight seconds before the world must end the run on its own.'
    }
    Assert-Ended (Decide @($early) 480) 'capture smoke written'
    Assert-Ended (Decide @($early.Replace('10:00:12Z', '09:59:59Z'), $world) 50) 'capture smoke window elapsed'
    Assert-Ended (Decide @($early.Replace('10:00:12Z', '10:08:01Z')) 481) 'capture smoke world wait elapsed'
    Assert-Ended (Decide @($world, $written.Replace($hash, $other))) ''
    Assert-Ended (Decide @($world, $written.Replace($dir, (Join-Path $root "$hash-1")))) ''
    Assert-Ended (Decide @($world, $refused.Replace($refusal, 'its list has not run yet'))) ''
    Assert-Ended (Decide @($world, $refused.Replace($hash, $other))) ''
    Assert-Ended (Decide @($refused.Replace('10:00:23Z', '10:00:19Z'), $world)) ''
    $stop = Decide @($world, $refused)
    Assert-Ended $stop 'capture smoke refused'
    if ($stop.Refusal -ne $refusal) { throw 'Wrong refusal.' }
    $slotReason = "slot 927: $refusal"
    $bySlot = $refused.Replace($refusal, $slotReason)
    $stop = Decide @($world, $bySlot)
    Assert-Ended $stop 'capture smoke refused'
    if ($stop.Refusal -ne $slotReason) { throw 'A matched refusal must keep its raw slot prefix.' }
    Assert-Ended (Decide @($bySlot.Replace('10:00:23Z', '10:00:19Z'), $world)) ''

    Assert-Ended (Decide @($world, $written, $refused)) 'capture smoke written'
    Assert-Ended (Decide @($world, $refused.Replace('10:00:23Z', '10:00:21Z'), $written)) 'capture smoke refused'
    Assert-Ended (Decide @($world, $written, '2026-01-01T10:00:24Z ERROR larp_gpu::host: device removal: lost')) 'capture smoke device removal'
    Assert-Ended (Decide @('2026-01-01T10:00:10Z ERROR larp_gpu::host: the submission at the removal, list 1')) 'capture smoke device removal'
    Assert-Ended (Decide @($world, $written) 51) 'capture smoke written'
    Assert-Ended (Decide @($world, $written.Replace('10:00:22Z', '10:00:51Z')) 51) 'capture smoke window elapsed'
    Assert-Ended (Decide @($world) 49) ''
    Assert-Ended (Decide @($world) 50) 'capture smoke window elapsed'
    Assert-Ended (Decide @() 479) ''
    Assert-Ended (Decide @() 480) 'capture smoke world wait elapsed'
    Assert-Ended (Decide @($world) 25 15) 'capture smoke world wait elapsed'
    Assert-Ended (Decide @("2026-01-01T10:08:01Z $frame") 481) 'capture smoke world wait elapsed'
    Assert-Ended (Decide @("2026-01-01T10:08:00Z $frame") 509) ''
    Assert-Ended (Decide @("2026-01-01T10:08:00Z $frame") 510) 'capture smoke window elapsed'

    $log = Join-Path $root 'play.log'
    [IO.File]::WriteAllText($log, $world + [char]10 + $written)
    $snapshot = @(Read-CaptureSmokeLog $log $start)
    if ($snapshot.Count -ne 1 -or $snapshot[0] -ne $world) { throw 'Partial log lines must not be consumed.' }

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
