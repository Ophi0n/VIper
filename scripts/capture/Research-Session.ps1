param(
    [Parameter(Mandatory)][string]$Package,
    [Parameter(Mandatory)][string]$Work,
    [string]$Queue,
    [ValidateRange(0, 86400)][int]$CaptureSeconds = 0,
    [switch]$Plan,
    [switch]$Resume,
    [switch]$Measure,
    [switch]$Baseline,
    [switch]$WarpSmoke
)

$ErrorActionPreference = 'Stop'
if (!$Queue) { $Queue = Join-Path $PSScriptRoot 'research-queue.json' }
$Package = [IO.Path]::GetFullPath($Package)
$Work = [IO.Path]::GetFullPath($Work)
for ($dir = [IO.DirectoryInfo]::new($Work); $dir; $dir = $dir.Parent) {
    if ($dir.FullName.TrimEnd('\') -eq $Package.TrimEnd('\') -or
        (Test-Path -LiteralPath (Join-Path $dir.FullName '.git'))) {
        throw 'Keep research data outside the package and Git worktrees.'
    }
}
if ($WarpSmoke -and !$Resume) { throw 'WARP smoke is for offline replay with -Resume.' }

function Read-Json([string]$Path) {
    Get-Content -LiteralPath $Path -Raw | ConvertFrom-Json
}

function Write-Json([string]$Path, $Value) {
    $next = "$Path.new"
    [IO.File]::WriteAllText($next, ($Value | ConvertTo-Json -Depth 24) + "`n")
    Move-Item -LiteralPath $next -Destination $Path -Force
}

function Game-Running {
    [bool](Get-Process -Name 'larp','larp-research','larp-capture-*','game_scarlett_master' -ErrorAction SilentlyContinue)
}

function Device-Lost([string]$Log) {
    (Test-Path -LiteralPath $Log) -and (Select-String -LiteralPath $Log -Pattern 'DXGI_ERROR_DEVICE_REMOVED|DXGI_ERROR_DEVICE_HUNG|device removal:|the submission at the removal|host GPU device removed|GPU failed' -Quiet)
}

function Core-Program([string]$Hash) {
    $queueData.programs | Where-Object shader -EQ $Hash | Select-Object -First 1
}

$queueData = Read-Json $Queue
if ($queueData.schema -ne 'viper.capture-scout/1') { throw 'Unrecognized capture queue.' }
$ranked = @(foreach ($batch in $queueData.batches) { $batch })
if (!$ranked.Count -or @($ranked | Where-Object { $_ -notmatch '^[0-9a-f]{16}$' }).Count) {
    throw 'The capture queue must contain 16-digit program hashes.'
}
$bin = Join-Path $Package 'bin'
$probe = Join-Path $bin 'lab\viper-probe.exe'
$lab = Join-Path $bin 'lab\viper-lab.exe'
$launcher = Join-Path $bin 'launch-research.ps1'
$build = (Get-Content -LiteralPath (Join-Path $Package 'RESEARCH-BUILD.txt') -TotalCount 1).Trim()
$runs = Join-Path $Work 'sessions'
$stop = Join-Path $Work 'gpu-stop.txt'
$options = Join-Path $Package 'options.ini'
$replaced = @{}
$replaceOff = (Test-Path -LiteralPath $options) -and (Select-String -LiteralPath $options -Pattern '^\s*shader_replace\s*=\s*off\s*(?:[;#]|$)' -Quiet)
if (!$replaceOff) {
    foreach ($file in (Get-ChildItem -LiteralPath (Join-Path $bin 'shader-replace') -Filter '*.dxil' -File -ErrorAction SilentlyContinue)) {
        if ($file.Name -match '^([0-9a-f]{16})\.') { $replaced[$Matches[1]] = $true }
    }
}

$sessions = @(Get-ChildItem -LiteralPath $runs -Directory -ErrorAction SilentlyContinue)
$attempts = @{}
$completed = @{}
$quarantined = @{}
foreach ($session in $sessions) {
    $info = Join-Path $session.FullName 'session.json'
    $log = Join-Path $session.FullName 'play.log'
    $attempted = @{}
    if ((Test-Path -LiteralPath $info) -and ($previous = Read-Json $info).build -eq $build) {
        if (Test-Path -LiteralPath $log) {
            foreach ($line in (Select-String -LiteralPath $log -Pattern ' (?<shader>[0-9a-f]{16}) in \d+ frames, [^|;]+; [1-9]\d* plans entered' -AllMatches)) {
                foreach ($match in $line.Matches) { $attempted[$match.Groups['shader'].Value] = $true }
            }
        }
    }
    foreach ($result in (Get-ChildItem -LiteralPath $session.FullName -Recurse -Filter 'feedback.json' -File)) {
        try { $row = Read-Json $result.FullName } catch { Write-Warning "Unreadable feedback $($result.FullName)"; continue }
        if ($row.program -notmatch '^[0-9a-f]{16}$') { continue }
        if ($row.build -eq $build -and $row.status -ne 'WARP smoke') { $attempted[$row.program] = $true }
        $key = "$($row.build)/$($row.program)/$($row.variants -join ';')"
        if ($row.status -in 'measured','replayed') { $completed[$key] = $true }
        if ($row.status -eq 'quarantined' -or ($row.status -eq 'not qualified' -and $row.base_verdict -eq 'nondeterministic')) {
            $quarantined[$row.program] = $true
        }
    }
    foreach ($hash in $attempted.Keys) { $attempts[$hash] = [int]$attempts[$hash] + 1 }
}

function Candidate-Key([string]$Hash) {
    "$build/$Hash/$($queueData.research_variants.$Hash -join ';')"
}

$pending = @(for ($i = 0; $i -lt $ranked.Count; $i++) {
    $hash = [string]$ranked[$i]
    if (!$replaced.ContainsKey($hash) -and !$quarantined.ContainsKey($hash) -and !$completed.ContainsKey((Candidate-Key $hash))) {
        [pscustomobject]@{ hash = $hash; attempts = [int]$attempts[$hash]; rank = $i }
    }
})
$retry = @($queueData.retry_probes | Where-Object {
    $_ -match '^[0-9a-f]{16}$' -and !$replaced.ContainsKey($_) -and !$quarantined.ContainsKey($_) -and
        !$completed.ContainsKey((Candidate-Key $_)) -and [int]$attempts[$_] -eq 0
})
$targets = @($pending | Sort-Object attempts,rank | Select-Object -ExpandProperty hash)
$targets = @($targets + $retry | Select-Object -Unique)
$free = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($Work)).AvailableFreeSpace
$budget = [long][math]::Max(0, [math]::Floor(($free - 512MB) / 1MB))
$packageMiB = [math]::Min(128, $budget)
$performance = if ($Baseline) { '' } else { 'heap-pass,tex-ahead,gpu-upload' }

if ($Plan) {
    [pscustomobject]@{
        build = $build; targets = $targets; package_mib = $packageMiB; budget_mib = $budget; capture_seconds = $CaptureSeconds
        performance = $performance; completed = $completed.Count
        quarantined = @($quarantined.Keys | Sort-Object); replayStopped = (Test-Path $stop)
    }
    return
}

function Process-Session($Session) {
    $metaPath = Join-Path $Session 'session.json'
    if (!(Test-Path -LiteralPath $metaPath)) { return }
    $meta = Read-Json $metaPath
    if ($meta.build -ne $build) { return }
    if (!$WarpSmoke -and (Device-Lost (Join-Path $Session 'play.log'))) {
        [IO.File]::WriteAllText($stop, 'Device loss during gameplay. Inspect the session logs before further captures or replay.')
        return
    }
    $cardTimes = Join-Path $Session 'core\cardtimes.json'
    foreach ($file in (Get-ChildItem -LiteralPath (Join-Path $Session 'packages') -Recurse -Filter 'manifest.json' -File -ErrorAction SilentlyContinue)) {
        if ((Game-Running) -or (Get-Process -Name 'viper-probe' -ErrorAction SilentlyContinue)) { return }
        $capture = $file.Directory.FullName
        try { $manifest = Read-Json $file.FullName } catch { Write-Warning "Unreadable capture manifest $($file.FullName)"; continue }
        $hash = [string]$manifest.program.hash
        if ($hash -notmatch '^[0-9a-f]{16}$') { continue }
        $variants = @($queueData.research_variants.$hash | Where-Object { $_ })
        $key = Candidate-Key $hash
        $replayDir = if ($WarpSmoke) { 'replay-smoke' } else { 'replay' }
        $out = Join-Path $Session "$replayDir\$hash"
        $feedback = Join-Path $out 'feedback.json'
        if ((Test-Path -LiteralPath $feedback) -or $completed.ContainsKey($key) -or $quarantined.ContainsKey($hash)) { continue }
        New-Item -ItemType Directory -Force -Path $out | Out-Null
        $state = [ordered]@{
            build = $build; program = $hash; stage = $manifest.program.stage; variants = $variants
            measured_program_ms = (Core-Program $hash).ms_per_frame_lower_bound
            translation = $manifest.translation.translator; settings_digest = $manifest.translation.settings_digest
            status = 'capture refused'; replay = $null
        }
        & $probe check-package $capture *> (Join-Path $out 'check.log')
        if ($LASTEXITCODE -eq 0) {
            $shader = [string]$manifest.translation.console
            if ($shader -match '^[0-9a-f]{64}$') {
                & $lab console --opcodes --per-program --out $out (Join-Path $capture "blobs\$shader") *> (Join-Path $out 'console.log')
                if ($LASTEXITCODE -eq 0) {
                    & $lab verify catalog --no-probe --usage (Join-Path $out 'opcodes.json') --out (Join-Path $out 'verify') *> (Join-Path $out 'verify.log')
                }
            }
            if (Game-Running) { return }
            $log = Join-Path $out 'autolab.log'
            if ($variants.Count) {
                $arguments = @('autolab','run',$capture,'--probe',$probe,'--out',$out,'--package',$Package,'--mode','restored:4','--block-limit','4')
                foreach ($variant in $variants) { $arguments += @('--variant', $variant) }
                if ($WarpSmoke) { $arguments += @('--adapter','warp','--smoke') }
                & $lab @arguments *> $log
                if ($LASTEXITCODE -eq 0 -and (Test-Path -LiteralPath (Join-Path $out 'autolab.json'))) {
                    $report = Read-Json (Join-Path $out 'autolab.json')
                    $state.replay = $report.packages[0].replay
                }
                $verdicts = Join-Path $out "packages\$($file.Directory.Name)\verdicts.jsonl"
            } else {
                $verdicts = Join-Path $out 'verdicts.jsonl'
                $adapter = if ($WarpSmoke) { 'warp' } else { 'hardware' }
                & $probe replay $capture --adapter $adapter --out $verdicts *> $log
            }
            if (!$WarpSmoke -and (Device-Lost $log)) {
                [IO.File]::WriteAllText($stop, "Replay stopped on $hash. Inspect the session's replay logs.")
                return
            }
            $base = if (Test-Path -LiteralPath $verdicts) {
                Get-Content -LiteralPath $verdicts | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object variant -EQ 'base' | Select-Object -First 1
            }
            $state.base_verdict = $base.verdict
            $state.reason = $base.reason
            $state.status = if ($WarpSmoke) { 'WARP smoke' } elseif ($base.verdict -eq 'nondeterministic') {
                $quarantined[$hash] = $true
                'quarantined'
            } elseif ($base.verdict -eq 'ok' -and !$variants.Count) { 'replayed' } elseif ($state.replay.aa_equivalent) {
                'measured'
            } else { 'not qualified' }
            if ($state.status -eq 'measured') {
                $state.signals = @($state.replay.variants | Where-Object {
                    $_.verdict -eq 'ok' -and $_.processes.Count -ge 2 -and
                        !($_.processes | Where-Object { !$_.ratio -or $_.ratio.estimate -ge 1 })
                } | Select-Object -ExpandProperty settings)
            }
        }
        Write-Json $feedback $state
        if ($state.status -in 'measured','replayed') { $completed[$key] = $true }
    }
    if (Test-Path -LiteralPath $cardTimes) {
        $store = Join-Path $Work 'cardtimes.jsonl'
        & $lab results import cardtimes $cardTimes --variant gameplay-capture --commit $build --out $store | Out-Null
        if ($LASTEXITCODE -eq 0) { & $lab results report $store --out (Join-Path $Work 'core') | Out-Null }
    }
}

$guard = [Threading.Mutex]::new($false, 'Local\VIperGameplayResearch')
try {
    try { $locked = $guard.WaitOne(0) } catch [Threading.AbandonedMutexException] { $locked = $true }
    if (!$locked -or (Game-Running)) { throw 'A gameplay or research session is already running.' }
    if (!$Resume) {
        New-Item -ItemType Directory -Force -Path $runs | Out-Null
        if ($budget -eq 0 -or (Test-Path -LiteralPath $stop)) { $targets = @() }
        $session = Join-Path $runs ("play-{0}-{1}" -f (Get-Date -Format 'yyyyMMdd-HHmmss'), [guid]::NewGuid().ToString('N').Substring(0,8))
        New-Item -ItemType Directory -Force -Path $session | Out-Null
        $meta = [ordered]@{
            build = $build; targets = $targets; budget_mib = $(if ($targets.Count) { $budget } else { 0 })
            package_mib = $(if ($targets.Count) { $packageMiB } else { 0 }); performance = $performance; capture_seconds = $CaptureSeconds
        }
        Write-Json (Join-Path $session 'session.json') $meta
        $env:VIPER_RESEARCH_RUN = $session
        $env:VIPER_PERFORMANCE = $performance
        $env:LARP_RECORD = ($targets | ForEach-Object { "${_}:p" }) -join ','
        $env:LARP_RECORD_GAMEPLAY = '1'
        $env:LARP_RECORD_DESCRIPTOR_FEEDBACK = '1'
        $env:LARP_RECORD_PACKAGES_DIR = Join-Path $session 'packages'
        $env:LARP_RECORD_SESSION_MB = [string]$budget
        $env:LARP_RECORD_SESSION_SECS = [string]$CaptureSeconds
        $env:LARP_RECORD_PACKAGE_MB = [string]$packageMiB
        $env:LARP_CARD_TIMES = if ($Measure) { '1' } else { '' }
        Write-Host "VIper targets $($targets -join ', ')"
        & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $launcher -SeriesS
        $meta.exit_code = $LASTEXITCODE
        Write-Json (Join-Path $session 'session.json') $meta
        $log = Join-Path $session 'play.log'
        if (Device-Lost $log) {
            [IO.File]::WriteAllText($stop, 'Device loss during gameplay. Inspect the session logs before further captures or replay.')
        }
        if ($Measure -and (Test-Path -LiteralPath $log)) { & $lab cardtimes $log --out (Join-Path $session 'core') | Out-Null }
        $sessions = @([IO.DirectoryInfo]::new($session)) + $sessions
    }
    foreach ($session in $sessions) {
        if (Game-Running) { break }
        if (!$WarpSmoke -and (Test-Path -LiteralPath $stop)) { Write-Warning (Get-Content -LiteralPath $stop -Raw); break }
        Process-Session $session.FullName
    }
} finally {
    if ($locked) { $guard.ReleaseMutex() }
    $guard.Dispose()
}
