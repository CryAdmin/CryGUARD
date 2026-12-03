# Сборка CryVPN Guard AI для Windows: dist\CryVpn_Guard_AI.exe (установщик).
#   powershell -ExecutionPolicy Bypass -File build.ps1
# Нужны Rust (https://rustup.rs) с инструментами MSVC и Inno Setup 6 (https://jrsoftware.org/isdl.php).
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'сборка не прошла' }

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$iscc = @(
    (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source,
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 7\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 7\ISCC.exe",
    'C:\dev\inno\ISCC.exe',
    'C:\inno\ISCC.exe'
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw 'Не найден Inno Setup 6 (ISCC.exe): https://jrsoftware.org/isdl.php' }

Remove-Item dist -Recurse -Force -ErrorAction SilentlyContinue
& $iscc /Q "/DAppVersion=$version" installer.iss
if ($LASTEXITCODE -ne 0) { throw 'установщик не собрался' }
Write-Host "Готово: dist\CryVpn_Guard_AI.exe ($version)"
