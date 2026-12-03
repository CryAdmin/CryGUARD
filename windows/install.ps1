# Установка CryGUARD для Windows.
#   Правый клик по файлу → «Выполнить с помощью PowerShell»
#   или:  powershell -ExecutionPolicy Bypass -File install.ps1 [-On]
#
# Один раз спросит права администратора. Ставит:
#   C:\Program Files\CryGUARD\        — CryGUARD.exe (окно), cryguard-ctl.exe (служба и команды),
#                                       emergency-off.ps1, uninstall.ps1
#   служба CryGUARD (от SYSTEM, автозапуск) — держит правила после перезагрузки
#   C:\ProgramData\CryGUARD\          — состояние, allow.txt, журнал
#   автозапуск окна в трее при входе любого пользователя, ярлык в «Пуске».
#
# Что блокируется: по умолчанию только Claude и VS Code (их программы и адреса Anthropic),
# остальной интернет работает и без VPN. Весь интернет: cryguard-ctl mode all.
#
# Защиту сам НЕ включает: сначала подключи VPN в incy, потом нажми кнопку.
# С ключом -On включает сразу.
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
$src = @($here, (Join-Path $here 'target\release')) |
    Where-Object { (Test-Path (Join-Path $_ 'CryGUARD.exe')) -and (Test-Path (Join-Path $_ 'cryguard-ctl.exe')) } |
    Select-Object -First 1
if (-not $src) {
    if (Get-Command cargo -ErrorAction SilentlyContinue) {
        Write-Host 'Собираю из исходников (cargo build --release)...'
        Push-Location $here
        try { cargo build --release } finally { Pop-Location }
        $src = Join-Path $here 'target\release'
    } else {
        throw 'Не найдены CryGUARD.exe и cryguard-ctl.exe. Скачай архив CryGUARD-windows.zip из Releases и запусти install.ps1 из него (или поставь Rust: https://rustup.rs).'
    }
}

$dest = Join-Path $env:ProgramFiles 'CryGUARD'
$data = Join-Path $env:ProgramData 'CryGUARD'

# Старая версия: закрыть окно и остановить службу (правила при этом остаются).
Get-Process CryGUARD -ErrorAction SilentlyContinue | Stop-Process -Force
if (Get-Service CryGUARD -ErrorAction SilentlyContinue) { Stop-Service CryGUARD -Force -ErrorAction SilentlyContinue }

New-Item -ItemType Directory -Force $dest, $data | Out-Null
Copy-Item (Join-Path $src 'CryGUARD.exe'), (Join-Path $src 'cryguard-ctl.exe') $dest -Force
foreach ($f in 'emergency-off.ps1', 'uninstall.ps1') {
    if (Test-Path (Join-Path $here $f)) { Copy-Item (Join-Path $here $f) $dest -Force }
}

# Папка состояния: менять — только SYSTEM и администраторы, остальным — читать.
icacls $data /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-32-545:(OI)(CI)RX' | Out-Null

$allow = Join-Path $data 'allow.txt'
if (-not (Test-Path $allow)) {
    @'
# Программы, которым можно в интернет мимо VPN, когда CryGUARD включён.
# Полный путь к .exe, по одной на строку. Ядро incy (incy-worker.exe) находится само.
# После правки служба подхватит список в течение 5 секунд.
#
# Например:
# C:\Program Files\INCY\incy.exe
# C:\Program Files\Tailscale\tailscaled.exe
'@ | Set-Content -Encoding UTF8 $allow
}

$protect = Join-Path $data 'protect.txt'
if (-not (Test-Path $protect)) {
    @'
# Режим «Claude и VS Code» (по умолчанию): ещё программы, которым нельзя в интернет без VPN.
# Claude для Windows, Claude Code, VS Code и адреса Anthropic закрыты и так.
# Полный путь к .exe, по одной на строку. Служба подхватит список в течение 5 секунд.
#
# Например:
# C:\Program Files\Google\Chrome\Application\chrome.exe
'@ | Set-Content -Encoding UTF8 $protect
}

$bin = "`"$dest\cryguard-ctl.exe`" service"
if (Get-Service CryGUARD -ErrorAction SilentlyContinue) {
    sc.exe config CryGUARD binPath= $bin start= auto obj= LocalSystem | Out-Null
} else {
    New-Service -Name CryGUARD -BinaryPathName $bin -DisplayName 'CryGUARD' -StartupType Automatic `
        -Description 'Блокировка интернета без VPN: держит правила сетевого экрана' | Out-Null
}
sc.exe failure CryGUARD reset= 86400 actions= restart/5000/restart/5000/restart/30000 | Out-Null
Start-Service CryGUARD

Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run' -Name CryGUARD -Value "`"$dest\CryGUARD.exe`" --tray"

$lnk = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\CryGUARD.lnk'
$sh = New-Object -ComObject WScript.Shell
$s = $sh.CreateShortcut($lnk)
$s.TargetPath = "$dest\CryGUARD.exe"
$s.Description = 'Блокировка интернета без VPN'
$s.Save()

if ($On) { & "$dest\cryguard-ctl.exe" on }

# Окно — от имени обычного пользователя, а не администратора.
Start-Process explorer.exe "`"$dest\CryGUARD.exe`""

Write-Host ''
Write-Host 'Готово. CryGUARD установлен — глаз в трее и в «Пуске».'
if ($On) {
    Write-Host 'Защита ВКЛЮЧЕНА: Claude и VS Code работают только через VPN, в том числе после перезагрузки.'
} else {
    Write-Host 'Защита пока выключена: подключи VPN в incy и нажми кнопку в окне CryGUARD.'
}
Write-Host "Аварийно выключить: `"$dest\cryguard-ctl.exe`" off   (в терминале администратора)"
