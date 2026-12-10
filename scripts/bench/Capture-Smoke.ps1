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
    [datetimeoffset]$Started
) {
    $root = [IO.Path]::GetFullPath($Packages)
    try { $directory = [IO.Path]::GetFullPath($LogPath) }
    catch [System.ArgumentException] { return }
    catch [System.NotSupportedException] { return }
    $leaf = Split-Path -Leaf $directory
    if ($leaf -notmatch "^$Target-\d+$" -or $directory -ne (Join-Path $root $leaf)) { return }
    $item = Get-Item -LiteralPath $directory -ErrorAction SilentlyContinue
    if (-not $item -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return }
    $file = Get-Item -LiteralPath (Join-Path $directory 'manifest.json') -ErrorAction SilentlyContinue
    if (-not $file -or $file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $file.LastWriteTimeUtc -lt $Started.UtcDateTime) { return }
    try {
        $json = [IO.File]::ReadAllText($file.FullName)
        if (-not $json.EndsWith([string][char]10)) { return }
        $manifest = ConvertFrom-Json -InputObject $json -ErrorAction Stop
    }
    catch { return }
    if ($manifest.program.hash -ne $Target) { return }
    if ($manifest.schema -eq 'viper.dispatch/1' -and $manifest.program.stage -eq 'compute' -and
        @($manifest.dispatch).Count -eq 3) { return $file.FullName }
    if ($manifest.schema -eq 'viper.draw/1' -and $manifest.program.stage -in 'vertex', 'pixel' -and
        $null -ne $manifest.draw) { return $file.FullName }
}

function Get-CaptureSmokeDecision(
    [string[]]$Lines,
    [datetimeoffset]$Started,
    [datetimeoffset]$Now,
    [string]$Target,
    [string]$Packages,
    [string[]]$Refusals,
    [string]$FrameLine,
    [int]$MinDraws,
    [int]$Seconds,
    [int]$MenuTimeoutSeconds,
    [int]$WorldTimeoutSeconds,
    [Nullable[datetimeoffset]]$MenuReady,
    [Nullable[datetimeoffset]]$World
) {
    $result = @{
        MenuReady = $MenuReady
        World = $World
        Ended = $null
        Manifest = $null
        Refusal = $null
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
        if ($line -notmatch '\sprogram="?([a-f0-9]{16})"?(?=\s|$)' -or $Matches[1] -ne $Target) { continue }
        if ($line -match 'dispatch package: written\s+program=\S+\s+dir=(.+)\s+outputs=\d+\s*$') {
            $manifestPath = Find-CaptureSmokeManifest $Matches[1] $Packages $Target $Started
            if ($manifestPath) {
                $result.Ended = 'capture smoke written'
                $result.Manifest = $manifestPath
            }
        }
        elseif ($afterMenu -and $line -match 'dispatch package: not written, (.+?)\s+program=\S+(?:\s+dir=.*)?\s*$') {
            $reason = $Matches[1]
            if ($Refusals -ccontains $reason -or $Refusals -ccontains ($reason -creplace '^slot \d+: ', '')) {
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
