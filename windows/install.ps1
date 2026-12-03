# Установка CryVPN Guard AI из исходников (обычным людям — установщик CryVpn_Guard_AI.exe из Releases).
#   powershell -ExecutionPolicy Bypass -File install.ps1 [-On]
#
# Один раз спросит права администратора. Ставит то же, что установщик:
#   C:\Program Files\CryGUARD\  — CryVpn_Guard_AI.exe (окно), cryguard-ctl.exe (служба и команды)
#   служба CryGUARD (от SYSTEM, автозапуск), C:\ProgramData\CryGUARD\ — настройки и журнал,
#   автозапуск окна в трее, ярлык в «Пуске». С ключом -On сразу включает защиту.
param([switch]$On)
$ErrorActionPreference = 'Stop'

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    $a = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"")
    if ($On) { $a += '-On' }
    Start-Process powershell.exe -Verb RunAs -ArgumentList $a
    exit
}

$here = $PSScriptRoot
$gui = 'CryVpn_Guard_AI.exe'
$src = @($here, (Join-Path $here 'target\release')) |
    Where-Object { (Test-Path (Join-Path $_ $gui)) -and (Test-Path (Join-Path $_ 'cryguard-ctl.exe')) } |
    Select-Object -First 1
if (-not $src) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Нужен Rust: https://rustup.rs' }
    Push-Location $here
    try { cargo build --release } finally { Pop-Location }
    $src = Join-Path $here 'target\release'
}

$dest = Join-Path $env:ProgramFiles 'CryGUARD'
Get-Process CryVpn_Guard_AI, CryGUARD -ErrorAction SilentlyContinue | Stop-Process -Force
if (Get-Service CryGUARD -ErrorAction SilentlyContinue) { Stop-Service CryGUARD -Force -ErrorAction SilentlyContinue }
Start-Sleep 2

New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item (Join-Path $src $gui), (Join-Path $src 'cryguard-ctl.exe') $dest -Force
Copy-Item (Join-Path $here 'emergency-off.ps1'), (Join-Path $here 'uninstall.ps1') $dest -Force
Remove-Item (Join-Path $dest 'CryGUARD.exe') -ErrorAction SilentlyContinue

$ctl = Join-Path $dest 'cryguard-ctl.exe'
& $ctl install
if ($LASTEXITCODE -ne 0) { throw 'служба не завелась' }
if ($On) { & $ctl on }

Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run' -Name CryGUARD -Value "`"$dest\$gui`" --tray"
$programs = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs'
Remove-Item (Join-Path $programs 'CryGUARD.lnk') -ErrorAction SilentlyContinue
$s = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $programs 'CryVPN Guard AI.lnk'))
$s.TargetPath = "$dest\$gui"
$s.Save()

# Окно — от имени обычного пользователя, а не администратора.
Start-Process explorer.exe "`"$dest\$gui`""
Write-Host 'Готово: CryVPN Guard AI установлен — глаз в трее и в «Пуске».'
Write-Host "Аварийно выключить: `"$ctl`" off   (в терминале администратора)"
