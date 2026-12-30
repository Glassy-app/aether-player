# Aether Player — Windows release build & packaging script.
#
# Usage (PowerShell, from the project root):
#   ./scripts/build.ps1              # release exe + dist/AetherPlayer/
#   ./scripts/build.ps1 -Zip         # + dist/AetherPlayer-Portable.zip
#   ./scripts/build.ps1 -Installer   # + installer/Output/AetherPlayer_Setup.exe
#
# Requirements:
#   * rustup with the x86_64-pc-windows-gnu target
#     (rustup target add x86_64-pc-windows-gnu)
#   * llvm-mingw (recommended, extracted to .\toolchain\llvm-mingw) or any
#     mingw-w64 GCC on PATH.
#   * Inno Setup 6 (only for -Installer).

param(
    [switch]$Zip,
    [switch]$Installer,
    [switch]$Fast
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Set-Location $Root

$Target = "x86_64-pc-windows-gnu"
$ProfileName = if ($Fast) { "release-fast" } else { "release" }

Write-Host "== Aether Player build ($Target, $ProfileName) ==" -ForegroundColor Cyan

# --- toolchain discovery ----------------------------------------------------
function Find-Linker {
    $local = Join-Path $Root "toolchain\llvm-mingw\bin\x86_64-w64-mingw32-g++.exe"
    if (Test-Path $local) { return $local }
    $onPath = Get-Command "x86_64-w64-mingw32-g++.exe" -ErrorAction SilentlyContinue
    if ($onPath) { return $onPath.Source }
    $anyGcc = Get-Command "gcc.exe" -ErrorAction SilentlyContinue
    if ($anyGcc) {
        Write-Warning "No mingw cross gcc found; trying plain gcc (must be a mingw build)."
        return $anyGcc.Source
    }
    throw "No mingw-w64 toolchain found. Install llvm-mingw into .\toolchain\llvm-mingw (see docs/BUILDING.md)."
}

$Linker = Find-Linker
Write-Host "linker: $Linker"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $Linker

# Ensure the target is installed.
$targets = & rustup target list --installed
if (-not ($targets -contains $Target)) {
    Write-Host "installing rust target $Target ..."
    & rustup target add $Target
    if ($LASTEXITCODE -ne 0) { throw "rustup target add failed" }
}

# --- build -------------------------------------------------------------------
& cargo build --release --target $Target -p aether-player --profile $ProfileName
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$Exe = Join-Path $Root "target\$Target\$ProfileName\AetherPlayer.exe"
if (-not (Test-Path $Exe)) { throw "built exe not found: $Exe" }

# --- assemble portable layout -------------------------------------------------
$Dist = Join-Path $Root "dist\AetherPlayer"
New-Item -ItemType Directory -Force -Path $Dist | Out-Null
Copy-Item $Exe (Join-Path $Dist "AetherPlayer.exe") -Force

$ThirdParty = Join-Path $Root "third_party\mpv\x86_64-pc-windows"
$Dll = Join-Path $ThirdParty "libmpv-2.dll"
if (Test-Path $Dll) {
    Copy-Item $Dll (Join-Path $Dist "libmpv-2.dll") -Force
} else {
    Write-Warning "third_party libmpv-2.dll missing — download the official libmpv zip (see docs/BUILDING.md) and place libmpv-2.dll in $ThirdParty"
}

foreach ($lic in @("LICENSE.GPL", "LICENSE.LGPL")) {
    $p = Join-Path $ThirdParty $lic
    if (Test-Path $p) { Copy-Item $p (Join-Path $Dist $lic) -Force }
}

$ReadmeTxt = Join-Path $Root "dist\README-portable.txt"
if (Test-Path $ReadmeTxt) { Copy-Item $ReadmeTxt (Join-Path $Dist "README.txt") -Force }

Write-Host "dist layout:" -ForegroundColor Green
Get-ChildItem $Dist | Format-Table Name, Length -AutoSize

# --- optional: portable zip ----------------------------------------------------
if ($Zip) {
    $ZipPath = Join-Path $Root "dist\AetherPlayer-Portable.zip"
    if (Test-Path $ZipPath) { Remove-Item $ZipPath -Force }
    Compress-Archive -Path $Dist -DestinationPath $ZipPath -CompressionLevel Optimal
    Write-Host "wrote $ZipPath" -ForegroundColor Green
}

# --- optional: installer --------------------------------------------------------
if ($Installer) {
    $IsccCandidates = @(
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe"
    )
    $Iscc = $IsccCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $Iscc) {
        $Iscc = (Get-Command "ISCC.exe" -ErrorAction SilentlyContinue).Source
    }
    if (-not $Iscc) { throw "Inno Setup 6 (ISCC.exe) not found; install from https://jrsoftware.org/isinfo.php" }
    & $Iscc (Join-Path $Root "installer\aether-player.iss")
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
    Write-Host "wrote installer/Output/AetherPlayer_Setup.exe" -ForegroundColor Green
}

Write-Host "build complete." -ForegroundColor Cyan
