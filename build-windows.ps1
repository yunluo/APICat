param(
    # Optional target triple. The default builds for the host triple
    # directly, and the artifact is copied to dist\APICat.exe.
    [string]$Target = ""
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root

if ($Target -eq "") {
    Write-Host "[1/3] Compiling: cargo build --release -p bruno-gui"
    Write-Host "---------------------------------------------------------------"
    cargo build --release -p bruno-gui
} else {
    Write-Host "[1/3] Compiling: cargo build --release -p bruno-gui --target $Target"
    Write-Host "---------------------------------------------------------------"
    cargo build --release -p bruno-gui --target $Target
}
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

if ($Target -eq "") {
    $OutDir = Join-Path $Root "target\release"
} else {
    $OutDir = Join-Path $Root "target\$Target\release"
}
$DistDir = Join-Path $Root "dist"
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

$Source = Join-Path $OutDir "apicat.exe"
if (-not (Test-Path $Source)) {
    throw "Missing build artifact: $Source"
}
# The filesystem keeps the old lowercase name on a plain copy, so delete first.
Remove-Item (Join-Path $DistDir "APICat.exe") -Force -ErrorAction SilentlyContinue
Copy-Item $Source (Join-Path $DistDir "APICat.exe") -Force

Write-Host "---------------------------------------------------------------"
Write-Host "[2/3] Packaging: copy apicat.exe into dist\ as APICat.exe"
Write-Host "[3/3] Artifacts written to $DistDir"
Get-ChildItem $DistDir -Filter *.exe | Select-Object Name, Length, LastWriteTime | Format-Table -AutoSize
