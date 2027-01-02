[CmdletBinding()]
param(
    [string]$Version = '',
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if ([string]::IsNullOrWhiteSpace($Version)) {
    $manifest = Get-Content -Raw -LiteralPath (Join-Path $repoRoot 'Cargo.toml')
    $match = [regex]::Match($manifest, '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"')
    if (-not $match.Success) { throw 'Unable to read workspace version from Cargo.toml.' }
    $Version = $match.Groups[1].Value
}
if ($Version -notmatch '^[0-9A-Za-z._-]+$') { throw "Unsafe package version: $Version" }

function Resolve-Cargo {
    $command = Get-Command cargo -ErrorAction SilentlyContinue
    if ($null -ne $command) { return $command.Source }
    $fallback = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
    if (Test-Path -LiteralPath $fallback -PathType Leaf) { return $fallback }
    throw 'cargo was not found on PATH.'
}

function Remove-WorkspacePath([string]$Path, [string]$AllowedRoot) {
    if (-not (Test-Path -LiteralPath $Path)) { return }
    $fullPath = [IO.Path]::GetFullPath($Path)
    $fullRoot = [IO.Path]::GetFullPath($AllowedRoot).TrimEnd([IO.Path]::DirectorySeparatorChar)
    $prefix = $fullRoot + [IO.Path]::DirectorySeparatorChar
    if (-not $fullPath.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing to remove path outside allowed root: $fullPath"
    }
    Remove-Item -LiteralPath $fullPath -Recurse -Force
}

if (-not $SkipBuild) {
    $cargo = Resolve-Cargo
    Write-Host 'Building release bicktop_tap.dll'
    & $cargo build --release -p bicktop-tap --locked
    if ($LASTEXITCODE -ne 0) { throw 'bicktop-tap release build failed.' }
    Write-Host 'Building release binary'
    & $cargo build --release -p bicktop --locked
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
}

$exeSource = Join-Path $repoRoot 'target\release\bicktop.exe'
$tapSource = Join-Path $repoRoot 'target\release\bicktop_tap.dll'
$readme = Join-Path $repoRoot 'README.md'
$architecture = Join-Path $repoRoot 'docs\ARCHITECTURE.md'
$notices = Join-Path $repoRoot 'THIRD_PARTY_NOTICES.md'
foreach ($required in @($exeSource, $tapSource, $readme, $architecture, $notices)) {
    if (-not (Test-Path -LiteralPath $required -PathType Leaf)) { throw "Missing release input: $required" }
}

$distRoot = Join-Path $repoRoot 'dist'
New-Item -ItemType Directory -Force -Path $distRoot | Out-Null
$packageName = "bicktop-$Version-win-x64"
$stage = Join-Path $distRoot $packageName
$zipPath = Join-Path $distRoot "$packageName.zip"
$zipHashPath = Join-Path $distRoot "$packageName.zip.sha256"
Remove-WorkspacePath $stage $distRoot
if (Test-Path -LiteralPath $zipPath) { Remove-WorkspacePath $zipPath $distRoot }
if (Test-Path -LiteralPath $zipHashPath) { Remove-WorkspacePath $zipHashPath $distRoot }
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Copy-Item -LiteralPath $exeSource -Destination (Join-Path $stage 'bicktop.exe')
Copy-Item -LiteralPath $tapSource -Destination (Join-Path $stage 'bicktop_tap.dll')
Copy-Item -LiteralPath $readme -Destination (Join-Path $stage 'README.md')
Copy-Item -LiteralPath $notices -Destination (Join-Path $stage 'THIRD_PARTY_NOTICES.md')
Copy-Item -LiteralPath $architecture -Destination (Join-Path $stage 'ARCHITECTURE.md')

$stageExe = Join-Path $stage 'bicktop.exe'
$selfTestPath = Join-Path $stage 'self-test.txt'
try {
    $selfTestProcess = Start-Process -FilePath $stageExe -ArgumentList '--render-png', $selfTestPath, '--scenario', 'desktop', '--size', '320x200', '--scale', '1.0' -PassThru -Wait -WindowStyle Hidden
    if ($selfTestProcess.ExitCode -ne 0) { throw "Packaged PNG self-test failed with exit code $($selfTestProcess.ExitCode)" }
    if (-not (Test-Path -LiteralPath $selfTestPath -PathType Leaf)) { throw 'Packaged PNG self-test produced no file' }
} finally {
    Remove-Item -LiteralPath $selfTestPath -Force -ErrorAction SilentlyContinue
}

$allowed = @('bicktop.exe', 'bicktop_tap.dll', 'README.md', 'THIRD_PARTY_NOTICES.md', 'ARCHITECTURE.md')
$unexpected = Get-ChildItem -LiteralPath $stage -Recurse -File | Where-Object Name -notin $allowed
if ($unexpected) { throw "Unexpected file found in package: $($unexpected.Name -join ', ')" }

$stagePrefix = [IO.Path]::GetFullPath($stage).TrimEnd([IO.Path]::DirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar
$checksumLines = Get-ChildItem -LiteralPath $stage -Recurse -File |
    Where-Object { $_.Name -ne 'SHA256SUMS.txt' } |
    Sort-Object FullName |
    ForEach-Object {
        $relative = [IO.Path]::GetFullPath($_.FullName).Substring($stagePrefix.Length).Replace('\', '/')
        $hash = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $relative"
    }
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[IO.File]::WriteAllLines((Join-Path $stage 'SHA256SUMS.txt'), [string[]]$checksumLines, $utf8NoBom)

Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zipPath -CompressionLevel Optimal
$zipHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText($zipHashPath, "$zipHash  $packageName.zip`n", $utf8NoBom)

[pscustomobject]@{
    Package = $stage
    Executable = $stageExe
    Archive = $zipPath
    ArchiveSha256 = $zipHash
    ExeSha256 = (Get-FileHash -LiteralPath $stageExe -Algorithm SHA256).Hash.ToLowerInvariant()
} | Format-List
