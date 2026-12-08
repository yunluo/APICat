param(
    [string]$Target = "x86_64-pc-windows-msvc"
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root

Write-Host "Building Bruno for $Target (release)..."
cargo build --release --workspace --target $Target
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$OutDir = Join-Path $Root "target\$Target\release"
$DistDir = Join-Path $Root "dist"
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

foreach ($Name in @("bru.exe", "bruno.exe")) {
    $Source = Join-Path $OutDir $Name
    if (-not (Test-Path $Source)) {
        throw "Missing build artifact: $Source"
    }
    Copy-Item $Source (Join-Path $DistDir $Name) -Force
}

Write-Host ""
Write-Host "Artifacts written to $DistDir"
Get-ChildItem $DistDir -Filter *.exe | Select-Object Name, Length, LastWriteTime | Format-Table -AutoSize
