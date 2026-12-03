# Удаление CryGUARD: powershell -ExecutionPolicy Bypass -File uninstall.ps1
# Выключает защиту, удаляет службу, программу, автозапуск и папку с настройками.
$ErrorActionPreference = 'Continue'

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    Start-Process powershell.exe -Verb RunAs -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"")
    exit
}

$dest = Join-Path $env:ProgramFiles 'CryGUARD'
$data = Join-Path $env:ProgramData 'CryGUARD'
$ctl = Join-Path $dest 'cryguard-ctl.exe'

if (Test-Path $ctl) { & $ctl off }
Get-Process CryGUARD -ErrorAction SilentlyContinue | Stop-Process -Force
if (Get-Service CryGUARD -ErrorAction SilentlyContinue) {
    Stop-Service CryGUARD -Force -ErrorAction SilentlyContinue
    sc.exe delete CryGUARD | Out-Null
}

# На случай, если программы уже нет: снимаем правила напрямую.
$em = @((Join-Path $PSScriptRoot 'emergency-off.ps1'), (Join-Path $dest 'emergency-off.ps1')) |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if ($em) { & $em }

Remove-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run' -Name CryGUARD -ErrorAction SilentlyContinue
Remove-Item (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\CryGUARD.lnk') -ErrorAction SilentlyContinue
Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue

Write-Host 'CryGUARD удалён, интернет работает как обычно.'
