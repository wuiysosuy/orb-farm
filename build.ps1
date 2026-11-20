# Build Orb Farm (Windows, toolchain GNU/MinGW).
# Lưu ý: đường dẫn project có dấu tiếng Việt -> linker ld của MinGW không mở được,
# nên build vào thư mục ASCII rồi copy exe về .\dist.

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:LOCALAPPDATA\orb-tools\mingw64\bin;$env:PATH"
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\orb-farm-target"

Write-Host "==> Đang build (lần đầu sẽ lâu vài phút)..." -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "Build thất bại" }

New-Item -ItemType Directory -Force -Path "$root\dist" | Out-Null
Copy-Item "$env:CARGO_TARGET_DIR\release\orb-farm.exe" "$root\dist\OrbFarm.exe" -Force
Write-Host "==> Xong: $root\dist\OrbFarm.exe" -ForegroundColor Green
