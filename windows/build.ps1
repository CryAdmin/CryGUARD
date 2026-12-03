# Сборка CryGUARD для Windows из исходников и архива для Releases.
#   powershell -ExecutionPolicy Bypass -File build.ps1
# Нужен Rust (https://rustup.rs) с инструментами сборки MSVC (Visual Studio Build Tools).
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'сборка не прошла' }
$out = Join-Path $PSScriptRoot 'dist\CryGUARD'
Remove-Item (Join-Path $PSScriptRoot 'dist') -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item target\release\CryGUARD.exe, target\release\cryguard-ctl.exe, install.ps1, uninstall.ps1, emergency-off.ps1 $out
Compress-Archive -Path $out -DestinationPath (Join-Path $PSScriptRoot 'dist\CryGUARD-windows.zip') -Force
Write-Host "Готово: dist\CryGUARD-windows.zip"
