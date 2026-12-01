# Build script: compile release build and copy the exe into dist/.
# Usage: .\build.ps1
$ErrorActionPreference = "Stop"

cargo build --release
if ($LASTEXITCODE -ne 0) {
    Write-Error "cargo build --release failed"
    exit $LASTEXITCODE
}

# Only copy the executable; existing content in dist/ (configs etc.) is kept.
New-Item -ItemType Directory -Force -Path "dist" | Out-Null
Copy-Item "target\release\database-gui.exe" "dist\" -Force

Write-Host "Build done: dist\database-gui.exe"
