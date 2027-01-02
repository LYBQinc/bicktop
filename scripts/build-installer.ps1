$ErrorActionPreference = 'Stop'
$env:PATH = "C:\Users\2j\.cargo\bin;$env:PATH"

$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    # Stop running Bicktop instance so target\release\bicktop.exe can be updated.
    Get-Process -Name bicktop -ErrorAction SilentlyContinue | Stop-Process -Force

    Write-Host "[1/3] Building release bicktop_tap.dll ..."
    cargo build --release -p bicktop-tap
    if ($LASTEXITCODE -ne 0) { throw "bicktop-tap release build failed" }
    $tapDll = Join-Path $root "target\release\bicktop_tap.dll"
    if (-not (Test-Path $tapDll)) { throw "Missing $tapDll" }

    Write-Host "[2/3] Building release bicktop.exe ..."
    cargo build --release -p bicktop
    if ($LASTEXITCODE -ne 0) { throw "bicktop release build failed" }
    $bicktopExe = Join-Path $root "target\release\bicktop.exe"
    if (-not (Test-Path $bicktopExe)) { throw "Missing $bicktopExe" }

    Write-Host "[3/3] Building embedded installer bicktop-setup.exe ..."
    $env:BICKTOP_EMBED_EXE = $bicktopExe
    $env:BICKTOP_EMBED_TAP_DLL = $tapDll
    try {
        cargo build --release -p bicktop-installer
        if ($LASTEXITCODE -ne 0) { throw "bicktop-installer release build failed" }
    } finally {
        Remove-Item Env:BICKTOP_EMBED_EXE -ErrorAction SilentlyContinue
        Remove-Item Env:BICKTOP_EMBED_TAP_DLL -ErrorAction SilentlyContinue
    }

    $distDir = Join-Path $root "dist"
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null
    $setupSrc = Join-Path $root "target\release\bicktop-setup.exe"
    $setupDst = Join-Path $distDir "bicktop-setup.exe"
    Copy-Item -Force $setupSrc $setupDst

    $tapSize = (Get-Item $tapDll).Length
    $exeSize = (Get-Item $bicktopExe).Length
    $setupSize = (Get-Item $setupDst).Length
    Write-Host ("Built {0} ({1:N0} bytes)" -f $tapDll, $tapSize)
    Write-Host ("Built {0} ({1:N0} bytes)" -f $bicktopExe, $exeSize)
    Write-Host ("Built {0} ({1:N0} bytes)" -f $setupDst, $setupSize)
    if ($setupSize -lt 262144) {
        throw "Installer payload check failed: bicktop-setup.exe ($setupSize) is unexpectedly small"
    }
    $verifyProc = Start-Process -FilePath $setupDst -ArgumentList '--verify-payload' -Wait -PassThru -WindowStyle Hidden
    if ($verifyProc.ExitCode -ne 0) {
        throw "Installer payload decompression check failed with exit code $($verifyProc.ExitCode)"
    }
    Write-Host "Verified embedded LZMS payloads in $setupDst"
} finally {
    Pop-Location
}
