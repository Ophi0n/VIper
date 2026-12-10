function Read-CaptureSmokeLog([string]$Log, [datetimeoffset]$Started) {
    $file = Get-Item -LiteralPath $Log -ErrorAction SilentlyContinue
    if (-not $file -or $file.LastWriteTimeUtc -lt $Started.UtcDateTime) { return }
    try {
        $raw = Get-Content -LiteralPath $Log -Raw -Encoding UTF8 -ErrorAction Stop
    }
    catch [System.IO.IOException] { return }
    if (-not $raw) { return }
    # The writer can still be appending the last line.
    $last = $raw.LastIndexOf([char]10)
    if ($last -ge 0) { $raw.Substring(0, $last) -split '\r?\n' }
}

function Find-CaptureSmokeManifest(
    [string]$LogPath,
    [string]$Packages,
    [string]$Target,
    [datetimeoffset]$Started,
    [int]$OutputCount,
    [scriptblock]$ValidatePackage
) {
    if ($OutputCount -lt 1) { return }
    $root = [IO.Path]::GetFullPath($Packages)
    try { $directory = [IO.Path]::GetFullPath($LogPath) }
    catch [System.ArgumentException] { return }
    catch [System.NotSupportedException] { return }
    $leaf = Split-Path -Leaf $directory
    if ($leaf -notmatch "^$Target-\d+$" -or $directory -ne (Join-Path $root $leaf)) { return }
    $item = Get-Item -LiteralPath $directory -ErrorAction SilentlyContinue
    if (-not $item -or -not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return }
    $file = Get-Item -LiteralPath (Join-Path $directory 'manifest.json') -ErrorAction SilentlyContinue
    if (-not $file -or $file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $file.LastWriteTimeUtc -lt $Started.UtcDateTime) { return }
    try {
        $json = [IO.File]::ReadAllText($file.FullName)
        if (-not $json.EndsWith([string][char]10)) { return }
        $manifest = ConvertFrom-Json -InputObject $json -ErrorAction Stop
    }
    catch { return }
    if ($manifest.program.hash -cne $Target -or $manifest.outputs -isnot [array] -or
        $manifest.outputs.Count -ne $OutputCount -or $manifest.resources -isnot [array]) { return }
    if ($manifest.schema -ceq 'viper.dispatch/1') {
        if ($manifest.program.stage -cne 'compute' -or $null -ne $manifest.draw -or
            $manifest.dispatch -isnot [array] -or $manifest.dispatch.Count -ne 3) { return }
        foreach ($group in $manifest.dispatch) {
            if (($group -isnot [int] -and $group -isnot [long]) -or $group -lt 1 -or $group -gt 65535) { return }
        }
    }
    elseif ($manifest.schema -ceq 'viper.draw/1') {
        if ($manifest.program.stage -cnotin 'vertex', 'pixel' -or $null -ne $manifest.dispatch -or
            $null -eq $manifest.draw.call) { return }
    }
    else { return }
    $seen = [Collections.Generic.HashSet[long]]::new()
    foreach ($output in $manifest.outputs) {
        $resource = $output.resource
        if (($resource -isnot [int] -and $resource -isnot [long]) -or
            $resource -lt 0 -or $resource -ge $manifest.resources.Count -or
            $output.hash -cnotmatch '^[0-9a-f]{64}$' -or -not $seen.Add($resource)) { return }
    }
    if ($ValidatePackage -and -not (& $ValidatePackage $directory)) { return }
    return $file.FullName
}

# Keep the supervisor and the recorder on the same set of complete program hashes.
function Test-CaptureSmokeWatch([string[]]$Targets, [string]$Record) {
    $expected = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($target in $Targets) {
        if ($target -notmatch '^[0-9a-f]{16}$' -or -not $expected.Add($target)) { return $false }
    }
    foreach ($entry in $Record.Split(',')) {
        if ($entry -cnotmatch '^([0-9a-fA-F]{16}):pa?$' -or -not $expected.Remove($Matches[1])) { return $false }
    }
    return $expected.Count -eq 0
}

function Get-CaptureSmokeDecision(
    [string[]]$Lines,
    [datetimeoffset]$Started,
    [datetimeoffset]$Now,
    [string[]]$Targets,
    [string]$Packages,
    [string[]]$Refusals,
    [string]$FrameLine,
    [int]$MinDraws,
    [int]$Seconds,
    [int]$MenuTimeoutSeconds,
    [int]$WorldTimeoutSeconds,
    [Nullable[datetimeoffset]]$MenuReady,
    [Nullable[datetimeoffset]]$World,
    [scriptblock]$ValidatePackage
) {
    $result = @{
        MenuReady = $MenuReady
        World = $World
        Ended = $null
        Manifest = $null
        Program = $null
        Outputs = $null
        Refusal = $null
        Refusals = @{}
    }
    $menuLimit = $Started.AddSeconds($MenuTimeoutSeconds)
    $menuLine = '^\S+\s+INFO\s+larp_gpu::pipeline::make:\s+pipelines: (?:every queued one is made, the title gets its input|those drawn and dispatched before are made, the title gets its input \(LARP_PIPELINE_HOLD=drawn\))(?=\s+\w+=|\s*$)'
    foreach ($line in $Lines) {
        if ($line -notmatch '^(\S+)\s+') { continue }
        $instant = [datetimeoffset]::MinValue
        if (-not [datetimeoffset]::TryParse(
            $Matches[1], [cultureinfo]::InvariantCulture,
            [Globalization.DateTimeStyles]::None, [ref]$instant
        ) -or $instant -lt $Started) { continue }

        if ($line -match 'device removal:|the submission at the removal|host GPU device removed') {
            $result.Ended = 'capture smoke device removal'
            $result.Manifest = $null
            $result.Program = $null
            $result.Outputs = $null
            $result.Refusal = $null
            return $result
        }
        if ($result.Ended) { continue }
        if (-not $result.MenuReady -and $instant -le $menuLimit -and $line -match $menuLine) {
            $result.MenuReady = $instant
        }
        $afterMenu = $result.MenuReady -and $instant -ge $result.MenuReady
        $limit = $menuLimit
        if ($afterMenu) {
            $limit = $result.MenuReady.AddSeconds($WorldTimeoutSeconds)
            if (-not $result.World -and $instant -le $limit -and
                $line -match $FrameLine -and [int]$Matches[1] -ge $MinDraws) {
                $result.World = $instant
            }
        }
        $inWorld = $result.World -and $instant -ge $result.World
        if ($inWorld) { $limit = $result.World.AddSeconds($Seconds) }
        if ($instant -gt $limit) { continue }
        if ($line -notmatch '\sprogram="?([a-f0-9]{16})"?(?=\s|$)' -or $Targets -notcontains $Matches[1]) { continue }
        $program = $Matches[1].ToLowerInvariant()
        if ($line -match '^\S+\s+INFO\s+larp_gpu::passrec::package:\s+dispatch package: written\s+program=\S+\s+dir=(.+)\s+outputs=(\d{1,9})\s*$') {
            $outputs = [int]$Matches[2]
            $manifestPath = Find-CaptureSmokeManifest $Matches[1] $Packages $program $Started $outputs $ValidatePackage
            if ($manifestPath) {
                $result.Ended = 'capture smoke written'
                $result.Manifest = $manifestPath
                $result.Program = $program
                $result.Outputs = $outputs
            }
        }
        elseif ($afterMenu -and $line -match 'dispatch package: not written, (.+?)\s+program=\S+(?:\s+dir=.*)?\s*$') {
            $reason = $Matches[1]
            $result.Refusals[$program] = $reason
            if ($Targets.Count -eq 1 -and ($Refusals -ccontains $reason -or
                $Refusals -ccontains ($reason -creplace '^slot \d+: ', ''))) {
                $result.Ended = 'capture smoke refused'
                $result.Refusal = $reason
            }
        }
    }
    if (-not $result.Ended) {
        if ($result.World) {
            if ($Now -ge $result.World.AddSeconds($Seconds)) { $result.Ended = 'capture smoke window elapsed' }
        }
        elseif ($result.MenuReady) {
            if ($Now -ge $result.MenuReady.AddSeconds($WorldTimeoutSeconds)) {
                $result.Ended = 'capture smoke world wait elapsed'
            }
        }
        elseif ($Now -ge $menuLimit) {
            $result.Ended = 'capture smoke menu wait elapsed'
        }
    }
    return $result
}

function Find-CaptureSmokeGame([Diagnostics.Process]$LauncherProcess, [string]$Executable) {
    if ($LauncherProcess.HasExited) { return }
    $found = @(Get-CimInstance Win32_Process -Filter "Name='larp.exe'" |
        Where-Object { $_.ExecutablePath -eq $Executable })
    foreach ($candidate in $found) {
        $child = $candidate
        $visited = @{}
        while ($child -and $child.ProcessId -ne $LauncherProcess.Id) {
            if ($visited.ContainsKey($child.ProcessId)) { break }
            $visited[$child.ProcessId] = $true
            $parent = Get-CimInstance Win32_Process -Filter "ProcessId=$($child.ParentProcessId)"
            if (-not $parent -or $parent.CreationDate -gt $child.CreationDate) { break }
            $child = $parent
        }
        if ($child.ProcessId -ne $LauncherProcess.Id -or $LauncherProcess.HasExited) { continue }
        try {
            $game = Get-Process -Id $candidate.ProcessId -ErrorAction Stop
            $null = $game.Handle
            if ($game.Path -eq $Executable -and -not $game.HasExited -and
                [math]::Abs(($game.StartTime - $candidate.CreationDate).TotalMilliseconds) -lt 100) {
                return $game
            }
        }
        catch { continue }
    }
}

function Stop-CaptureSmoke([Diagnostics.Process]$Game, [Diagnostics.Process]$LauncherProcess) {
    if ($Game -and -not $Game.HasExited) {
        try {
            [void]$Game.CloseMainWindow()
            if (-not $Game.WaitForExit(20000)) { $Game.Kill() }
        }
        catch {
            if (-not $Game.HasExited) { Write-Warning 'The owned capture process could not be closed.' }
        }
    }
    if ($LauncherProcess -and -not $LauncherProcess.WaitForExit(15000)) { $LauncherProcess.Kill() }
}
