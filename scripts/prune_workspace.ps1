param(
    [ValidateSet('Soft', 'Deep')]
    [string]$Mode = 'Soft',
    [double]$MaxTargetGB = 6.0,
    [int]$KeepReleases = 1,
    [switch]$DryRun,
    [switch]$Quiet
)

$ErrorActionPreference = 'Stop'

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$TargetDir = Join-Path $RepoRoot 'target'
$ScratchDir = Join-Path $RepoRoot '.agy\scratch'
$AndroidGenDir = Join-Path $RepoRoot 'src-tauri\gen\android'

function Write-Info([string]$Message) {
    if (-not $Quiet) {
        Write-Host $Message
    }
}

function Get-PathSizeBytes([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) {
        return [int64]0
    }
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    if ($null -eq $item) {
        return [int64]0
    }
    if (-not $item.PSIsContainer) {
        return [int64]$item.Length
    }
    $sum = (Get-ChildItem -LiteralPath $Path -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object -Property Length -Sum).Sum
    if ($null -eq $sum) {
        return [int64]0
    }
    return [int64]$sum
}

function Get-WorkspaceMeasuredBytes {
    $total = [int64]0
    foreach ($p in @(
        $TargetDir,
        $ScratchDir,
        (Join-Path $AndroidGenDir 'app\build'),
        (Join-Path $AndroidGenDir 'build'),
        (Join-Path $AndroidGenDir '.gradle')
    )) {
        $total += Get-PathSizeBytes $p
    }
    return $total
}

function Remove-SafeItem([string]$Path, [string]$Reason = '') {
    $existsAsItem = $false
    $item = $null
    try {
        $item = Get-Item -LiteralPath $Path -Force -ErrorAction Stop
        $existsAsItem = $true
    } catch {
        # Broken symlinks may still be reported by [System.IO.File]::Exists or GetAttributes
        try {
            $attrs = [System.IO.File]::GetAttributes($Path)
            if ($attrs -ne [System.IO.FileAttributes](-1)) {
                $existsAsItem = $true
            }
        } catch {
            return
        }
    }
    if (-not $existsAsItem) {
        return
    }

    $label = if ($Reason) { "$Path ($Reason)" } else { $Path }
    if ($DryRun) {
        $szMB = if ($item) {
            [math]::Round((Get-PathSizeBytes $Path) / 1MB, 2)
        } else {
            0
        }
        Write-Info "[DRY-RUN] Would remove: $label [$szMB MB]"
        return
    }

    try {
        if ($item -and ($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint)) {
            if ($item.PSIsContainer) {
                [System.IO.Directory]::Delete($Path)
            } else {
                [System.IO.File]::Delete($Path)
            }
        } elseif ($null -eq $item) {
            [System.IO.File]::Delete($Path)
        } elseif ($item.PSIsContainer) {
            Remove-Item -LiteralPath $Path -Recurse -Force -ErrorAction Stop
        } else {
            Remove-Item -LiteralPath $Path -Force -ErrorAction Stop
        }
        Write-Info "[REMOVED] $label"
    } catch {
        Write-Info "[WARN] Could not remove $label : $($_.Exception.Message)"
    }
}

function Get-SortedReleaseDirs {
    if (-not (Test-Path -LiteralPath $ScratchDir)) {
        return @()
    }
    $dirs = Get-ChildItem -LiteralPath $ScratchDir -Directory -Force -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -like 'release_v*' }
    if (-not $dirs) {
        return @()
    }
    $annotated = foreach ($d in $dirs) {
        $verObj = [version]'0.0.0'
        if ($d.Name -match '^release_v(\d+\.\d+\.\d+(?:\.\d+)?)$') {
            try {
                $verObj = [version]$Matches[1]
            } catch {
                $verObj = [version]'0.0.0'
            }
        }
        [PSCustomObject]@{
            Dir = $d
            Version = $verObj
            LastWrite = $d.LastWriteTimeUtc
        }
    }
    return ($annotated | Sort-Object -Property @{ Expression = 'Version'; Descending = $true }, @{ Expression = 'LastWrite'; Descending = $true } | ForEach-Object { $_.Dir })
}

function Remove-StaleHashedArtifacts([string]$DepsDir, [int]$SkipRecentMinutes = 10) {
    if (-not (Test-Path -LiteralPath $DepsDir)) {
        return
    }
    $cutoff = (Get-Date).AddMinutes(-$SkipRecentMinutes)
    $files = Get-ChildItem -LiteralPath $DepsDir -File -Force -ErrorAction SilentlyContinue
    if (-not $files) {
        return
    }
    $groups = @{}
    foreach ($f in $files) {
        if ($f.Name -match '^(?<stem>.+)-[0-9a-f]{16}(?<ext>\.[^.]+)$') {
            $key = "$($Matches['stem'])|$($Matches['ext'])"
            if (-not $groups.ContainsKey($key)) {
                $groups[$key] = New-Object System.Collections.Generic.List[System.IO.FileInfo]
            }
            $groups[$key].Add($f)
        }
    }
    foreach ($key in $groups.Keys) {
        $list = $groups[$key]
        if ($list.Count -le 1) {
            continue
        }
        $ordered = $list | Sort-Object LastWriteTimeUtc -Descending
        $toRemove = $ordered | Select-Object -Skip 1
        foreach ($old in $toRemove) {
            if ($old.LastWriteTime -lt $cutoff) {
                Remove-SafeItem $old.FullName 'older hashed artifact'
            }
        }
    }
}

# Abort gracefully if an active build toolchain is running.
$activeBuild = Get-Process -ErrorAction SilentlyContinue |
    Where-Object { $_.ProcessName -match '^(cargo|rustc|rust-lld|gradle)$' }
if ($activeBuild) {
    $names = ($activeBuild | Select-Object -ExpandProperty ProcessName -Unique) -join ', '
    Write-Info "[SKIP] Active build process detected ($names); aborting prune to avoid corrupting build."
    exit 0
}

$beforeBytes = Get-WorkspaceMeasuredBytes
$beforeGB = [math]::Round($beforeBytes / 1GB, 3)
Write-Info "=== TickLite Workspace Prune (Mode=$Mode, MaxTargetGB=$MaxTargetGB, KeepReleases=$KeepReleases, DryRun=$DryRun) ==="
Write-Info "RepoRoot: $RepoRoot"
Write-Info "Measured Before (target + scratch + android build): $beforeGB GB"

# Always prune old release_v* staging dirs beyond KeepReleases.
$keepClamped = [Math]::Max(0, $KeepReleases)
$releaseDirs = @(Get-SortedReleaseDirs)
if ($releaseDirs.Count -gt $keepClamped) {
    $oldReleases = $releaseDirs | Select-Object -Skip $keepClamped
    foreach ($dir in $oldReleases) {
        Remove-SafeItem $dir.FullName 'old release staging'
    }
}

if ($Mode -eq 'Soft') {
    # 1. Prune incremental dirs: drop >24h old, and keep only newest per crate prefix.
    $incDir = Join-Path $TargetDir 'debug\incremental'
    if (Test-Path -LiteralPath $incDir) {
        $cutoff24h = (Get-Date).AddHours(-24)
        $incSubs = Get-ChildItem -LiteralPath $incDir -Directory -Force -ErrorAction SilentlyContinue
        if ($incSubs) {
            $byCrate = $incSubs | Group-Object {
                $idx = $_.Name.LastIndexOf('-')
                if ($idx -gt 0) { $_.Name.Substring(0, $idx) } else { $_.Name }
            }
            foreach ($grp in $byCrate) {
                $sorted = $grp.Group | Sort-Object LastWriteTimeUtc -Descending
                $newest = $sorted | Select-Object -First 1
                foreach ($d in $sorted) {
                    if ($d.FullName -ne $newest.FullName) {
                        Remove-SafeItem $d.FullName 'superseded incremental cache'
                    } elseif ($d.LastWriteTime -lt $cutoff24h) {
                        Remove-SafeItem $d.FullName 'incremental cache >24h'
                    }
                }
            }
        }
    }

    # 2. Remove stale scratch intermediates.
    Remove-SafeItem (Join-Path $ScratchDir 'ticklite-aligned.apk') 'intermediate APK'
    Remove-SafeItem (Join-Path $ScratchDir 'win_tauri_build.log') 'build log'
    if (Test-Path -LiteralPath $ScratchDir) {
        Get-ChildItem -LiteralPath $ScratchDir -Directory -Force -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -like 'stage_*' } |
            ForEach-Object { Remove-SafeItem $_.FullName 'staging dir' }
    }
    $winRelTarget = Join-Path $ScratchDir 'win_rel_target'
    if (Test-Path -LiteralPath $winRelTarget) {
        $wrtItem = Get-Item -LiteralPath $winRelTarget -Force -ErrorAction SilentlyContinue
        $latestWrite = (Get-ChildItem -LiteralPath $winRelTarget -Recurse -File -Force -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1).LastWriteTime
        if (-not $latestWrite) { $latestWrite = $wrtItem.LastWriteTime }
        if ($latestWrite -lt (Get-Date).AddMinutes(-60)) {
            Remove-SafeItem $winRelTarget 'stale isolated win_rel_target >60m'
        }
    }

    # 3. If target/ still exceeds MaxTargetGB, trim hashed deps and unused staticlib.
    $targetGB = (Get-PathSizeBytes $TargetDir) / 1GB
    if ($targetGB -gt $MaxTargetGB) {
        Write-Info ("target/ is {0:N2} GB (> {1:N2} GB); trimming stale deps artifacts..." -f $targetGB, $MaxTargetGB)
        Remove-StaleHashedArtifacts (Join-Path $TargetDir 'debug\deps') 10
        Remove-StaleHashedArtifacts (Join-Path $TargetDir 'release\deps') 10
        foreach ($libPath in @(
            (Join-Path $TargetDir 'debug\deps\ticklite_lib.lib'),
            (Join-Path $TargetDir 'debug\ticklite_lib.lib'),
            (Join-Path $TargetDir 'release\deps\ticklite_lib.lib'),
            (Join-Path $TargetDir 'release\ticklite_lib.lib')
        )) {
            Remove-SafeItem $libPath 'unused staticlib archive'
        }
        $targetGB = (Get-PathSizeBytes $TargetDir) / 1GB
    }

    # 4. If still over MaxTargetGB, wipe incremental cache and stale android intermediates.
    if ($targetGB -gt $MaxTargetGB) {
        Write-Info ("target/ still {0:N2} GB (> {1:N2} GB); clearing debug/incremental and stale Android intermediates..." -f $targetGB, $MaxTargetGB)
        Remove-SafeItem (Join-Path $TargetDir 'debug\incremental') 'over MaxTargetGB'
        $androidIntermediates = Join-Path $AndroidGenDir 'app\build\intermediates'
        if (Test-Path -LiteralPath $androidIntermediates) {
            $aiItem = Get-Item -LiteralPath $androidIntermediates -Force -ErrorAction SilentlyContinue
            if ($aiItem -and $aiItem.LastWriteTime -lt (Get-Date).AddHours(-24)) {
                Remove-SafeItem $androidIntermediates 'stale Android intermediates >24h'
            }
        }
    }
} elseif ($Mode -eq 'Deep') {
    # 1. Remove debug and cross-compile targets completely.
    Remove-SafeItem (Join-Path $TargetDir 'debug') 'debug target cache'
    Remove-SafeItem (Join-Path $TargetDir 'aarch64-linux-android') 'android cross-compile cache'
    Remove-SafeItem (Join-Path $TargetDir 'x86_64-unknown-linux-musl') 'linux musl cross-compile cache'

    # 2. Surgically clean target/release while preserving running binaries & DLL.
    $preserveReleaseNames = @(
        'ticklite.exe',
        'ticklite-cli.exe',
        'ticklite-sync-server.exe',
        'ticklite_lib.dll'
    )
    $releaseDir = Join-Path $TargetDir 'release'
    if (Test-Path -LiteralPath $releaseDir) {
        foreach ($subDir in @('deps', 'build', '.fingerprint', 'incremental', 'examples')) {
            Remove-SafeItem (Join-Path $releaseDir $subDir) 'release build cache'
        }
        Get-ChildItem -LiteralPath $releaseDir -File -Force -ErrorAction SilentlyContinue | ForEach-Object {
            $name = $_.Name
            if ($preserveReleaseNames -contains $name -or $name -like '.cargo-*') {
                return
            }
            if ($_.Extension -in @('.lib', '.rlib', '.pdb', '.d')) {
                Remove-SafeItem $_.FullName 'release intermediate file'
            }
        }
    }

    # 3. Clean dangling symlink at jniLibs if its target no longer exists.
    $jniSo = Join-Path $AndroidGenDir 'app\src\main\jniLibs\arm64-v8a\libticklite_lib.so'
    $jniItem = Get-Item -LiteralPath $jniSo -Force -ErrorAction SilentlyContinue
    if ($jniItem -and ($jniItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint)) {
        $targets = @($jniItem.Target)
        $targetMissing = $true
        foreach ($t in $targets) {
            if ($t -and (Test-Path -LiteralPath $t)) {
                $targetMissing = $false
                break
            }
        }
        # In DryRun mode, target may still exist because we didn't delete aarch64-linux-android yet.
        $willDeleteAndroidTarget = $DryRun -and ($targets | Where-Object { $_ -like '*\target\aarch64-linux-android\*' })
        if ($targetMissing -or $willDeleteAndroidTarget) {
            Remove-SafeItem $jniSo 'dangling jniLibs symlink'
        }
    }

    # 4. Remove Android Gradle build caches (gitignored).
    Remove-SafeItem (Join-Path $AndroidGenDir 'app\build') 'Android app build outputs'
    Remove-SafeItem (Join-Path $AndroidGenDir 'build') 'Android root build cache'
    Remove-SafeItem (Join-Path $AndroidGenDir '.gradle') 'Android Gradle cache'

    # 5. Clean .agy/scratch temporary caches/recordings while keeping backups, scripts, linux server bin, and KeepReleases.
    foreach ($relScratch in @(
        'win_rel_target',
        'ticklite-aligned.apk',
        'win_tauri_build.log',
        'op12_v070',
        'op12_v080',
        'ux_recordings',
        'ux_audit_v080',
        '__pycache__'
    )) {
        Remove-SafeItem (Join-Path $ScratchDir $relScratch) 'scratch temp artifact'
    }
    if (Test-Path -LiteralPath $ScratchDir) {
        Get-ChildItem -LiteralPath $ScratchDir -Directory -Force -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -like 'stage_*' } |
            ForEach-Object { Remove-SafeItem $_.FullName 'staging dir' }
    }
}

$afterBytes = Get-WorkspaceMeasuredBytes
$afterGB = [math]::Round($afterBytes / 1GB, 3)
$freedGB = [math]::Round(($beforeBytes - $afterBytes) / 1GB, 3)

Write-Info "Measured After  (target + scratch + android build): $afterGB GB"
Write-Info "Freed: $freedGB GB"

# Preserved items health check.
if (-not $Quiet) {
    Write-Info '--- Preserved Items Check ---'
    $checks = @(
        (Join-Path $TargetDir 'release\ticklite.exe'),
        (Join-Path $TargetDir 'release\ticklite-cli.exe'),
        (Join-Path $TargetDir 'release\ticklite-sync-server.exe'),
        (Join-Path $TargetDir 'release\ticklite_lib.dll'),
        (Join-Path $RepoRoot '.tools\android-user-home\ticklite-release.jks'),
        (Join-Path $RepoRoot 'dist\ticklite-arm64.apk'),
        (Join-Path $RepoRoot 'ui\node_modules'),
        (Join-Path $RepoRoot 'graphify-out')
    )
    foreach ($c in $checks) {
        $status = if (Test-Path -LiteralPath $c) { 'OK' } else { 'MISSING' }
        Write-Info "  [$status] $c"
    }
}
