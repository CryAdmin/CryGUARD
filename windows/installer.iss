; Установщик CryVPN Guard AI для Windows — один файл CryVpn_Guard_AI.exe.
; Собирается Inno Setup 6 из build.ps1:  ISCC /DAppVersion=1.1.0 installer.iss
;
; Ставит в C:\Program Files\CryGUARD окно и службу, автозапуск окна в трее,
; ярлык в «Пуске» и открывает окно — остаётся нажать большую красную кнопку, и защита включится.
; Обновление поверх — настройки и состояние (вкл/выкл) сохраняются.
; Удаление — через «Приложения» Windows: защита выключается, служба удаляется.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{8E3C5A21-4F7B-4C2D-9A61-3B5E7D9C1F04}
AppName=CryVPN Guard AI
AppVersion={#AppVersion}
AppVerName=CryVPN Guard AI {#AppVersion}
AppPublisher=CryVPN
AppPublisherURL=https://t.me/CryingVPN_bot
AppSupportURL=https://t.me/CryingVPN_bot
AppUpdatesURL=https://github.com/CryAdmin/CryGUARD/releases
VersionInfoVersion={#AppVersion}
VersionInfoProductName=CryVPN Guard AI
VersionInfoDescription=CryVPN Guard AI — установка
DefaultDirName={autopf}\CryGUARD
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
OutputDir=dist
OutputBaseFilename=CryVpn_Guard_AI
SetupIconFile=res\app.ico
UninstallDisplayIcon={app}\CryVpn_Guard_AI.exe
UninstallDisplayName=CryVPN Guard AI
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=no
RestartApplications=no

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Files]
Source: "target\release\CryVpn_Guard_AI.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\release\cryguard-ctl.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "emergency-off.ps1"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
; Прежняя версия (CryGUARD.exe, установка скриптом).
Type: files; Name: "{app}\CryGUARD.exe"
Type: files; Name: "{app}\uninstall.ps1"
Type: files; Name: "{commonprograms}\CryGUARD.lnk"

[Icons]
Name: "{autoprograms}\CryVPN Guard AI"; Filename: "{app}\CryVpn_Guard_AI.exe"

[Registry]
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "CryGUARD"; \
  ValueData: """{app}\CryVpn_Guard_AI.exe"" --tray"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\cryguard-ctl.exe"; Parameters: "install"; StatusMsg: "Запускаю службу..."; \
  Flags: runhidden waituntilterminated
; Окно — через Проводник: он работает от обычного пользователя, и программа откроется
; без прав администратора. Не runasoriginaluser: тот идёт через второй процесс
; установщика, и его ломают антивирусы («CallSpawnServer: Unexpected response: $0»).
Filename: "{win}\explorer.exe"; Parameters: """{app}\CryVpn_Guard_AI.exe"""; Description: "Открыть CryVPN Guard AI"; \
  Flags: postinstall nowait skipifsilent runascurrentuser

[UninstallDelete]
; Папка программы — даже если в ней что-то осталось после удаления файлов.
Type: dirifempty; Name: "{app}"

[UninstallRun]
Filename: "{app}\cryguard-ctl.exe"; Parameters: "uninstall"; Flags: runhidden waituntilterminated; RunOnceId: "CryGuardUninstall"

[Code]
// Перед заменой файлов: закрыть окно и остановить службу.
// Правила сетевого экрана при этом остаются — защита не прерывается.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  rc: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM CryVpn_Guard_AI.exe /IM CryGUARD.exe', '', SW_HIDE, ewWaitUntilTerminated, rc);
  Exec(ExpandConstant('{sys}\sc.exe'), 'stop CryGUARD', '', SW_HIDE, ewWaitUntilTerminated, rc);
  Sleep(2500);
  Result := '';
end;
