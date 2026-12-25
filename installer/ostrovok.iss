; Установщик островка: ISCC /DAppVersion=1.2.3 installer\ostrovok.iss
; Ставится для одного пользователя, без прав администратора. Обновление запускает его же с ключом /UPDATE.
#ifndef AppVersion
  #error Нужна версия: /DAppVersion=1.2.3
#endif

[Setup]
AppId={{7E0B5C52-6E0C-4C1B-9C1B-0A5D3F1E8B47}
AppName=Островок
AppVersion={#AppVersion}
AppVerName=Островок {#AppVersion}
AppPublisher=Krekish-hub
AppPublisherURL=https://github.com/Krekish-hub/ostrovok
AppSupportURL=https://github.com/Krekish-hub/ostrovok/issues
AppUpdatesURL=https://github.com/Krekish-hub/ostrovok/releases
VersionInfoVersion={#AppVersion}
VersionInfoCompany=Krekish-hub
VersionInfoCopyright=© Krekish-hub
VersionInfoDescription=Установка Островка
DefaultDirName={autopf}\Ostrovok
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableDirPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=no
ChangesAssociations=yes
WizardStyle=modern
; что уходит в интернет, человек видит до установки; при обновлении окон нет
InfoBeforeFile=..\PRIVACY.md
SetupIconFile=..\assets\ostrovok.ico
UninstallDisplayIcon={app}\ostrovok.exe
UninstallDisplayName=Островок
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\target\installer
OutputBaseFilename=ostrovok-setup-{#AppVersion}

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "autostart"; Description: "Запускать островок вместе с Windows"
Name: "desktop"; Description: "Значок на рабочем столе"; Flags: unchecked

[Files]
Source: "..\target\release\ostrovok.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Островок"; Filename: "{app}\ostrovok.exe"
Name: "{autodesktop}\Островок"; Filename: "{app}\ostrovok.exe"; Tasks: desktop

; файл с видом островка открывается двойным щелчком
[Registry]
Root: HKCU; Subkey: "Software\Classes\.ostrov"; ValueType: string; ValueData: "Ostrovok.Look"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Ostrovok.Look"; ValueType: string; ValueData: "Вид островка"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Ostrovok.Look\DefaultIcon"; ValueType: string; ValueData: "{app}\ostrovok.exe,0"
Root: HKCU; Subkey: "Software\Classes\Ostrovok.Look\shell\open\command"; ValueType: string; ValueData: """{app}\ostrovok.exe"" --style ""%1"""

[Run]
Filename: "{app}\ostrovok.exe"; Description: "Открыть островок"; Flags: nowait postinstall skipifsilent
Filename: "{app}\ostrovok.exe"; Flags: nowait; Check: IsUpdate

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\Ostrovok\update"

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  WM_CLOSE = 16;

var
  Placed: Boolean;

function IsUpdate: Boolean;
var I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/UPDATE') = 0 then Result := True;
end;

function FindWindowEx(Parent, After: HWND; ClassName, Title: String): HWND;
  external 'FindWindowExW@user32.dll stdcall';

// Просит открытый островок закрыться и ждёт до 10 секунд. Ищем и по классу: заголовок «Островок»
// бывает и у вкладки браузера, и просьба уходила бы ей.
function IslandClosed: Boolean;
var I: Integer; H: HWND;
begin
  for I := 1 to 50 do
  begin
    if not CheckForMutexes('Local\OstrovokIsland') then
    begin
      Result := True;
      Exit;
    end;
    H := FindWindowEx(0, 0, 'Window Class', 'Островок');
    if (H <> 0) and (I mod 10 = 1) then PostMessage(H, WM_CLOSE, 0, 0);
    Sleep(200);
  end;
  Result := False;
end;

// Окна проводника и диспетчера это тот же файл программы. У обоих мьютекс назван как класс окна.
// Если проводник копирует файлы, он закроется, когда закончит.
function WindowClosed(Name: String): Boolean;
var I: Integer; H: HWND;
begin
  for I := 1 to 50 do
  begin
    if not CheckForMutexes('Local\' + Name) then
    begin
      Result := True;
      Exit;
    end;
    H := FindWindowByClassName(Name);
    if (H <> 0) and (I mod 10 = 1) then PostMessage(H, WM_CLOSE, 0, 0);
    Sleep(200);
  end;
  Result := False;
end;

// PRIVACY.md написан для страницы GitHub: в окне установщика значки разметки ни к чему.
procedure InitializeWizard;
var S: String;
begin
  S := WizardForm.InfoBeforeMemo.Text;
  StringChangeEx(S, '## ', '', True);
  StringChangeEx(S, '# ', '', True);
  StringChangeEx(S, '`', '', True);
  WizardForm.InfoBeforeMemo.Text := S;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not IslandClosed then
    Result := 'Островок сейчас открыт. Закройте его: настройки островка, кнопка «Закрыть». Потом запустите установку снова.'
  else if not WindowClosed('OstrovokManager') then
    Result := 'Диспетчер задач островка сейчас открыт. Закройте его и запустите установку снова.'
  else if not WindowClosed('OstrovokFiles') then
    Result := 'Проводник островка ещё копирует файлы. Дождитесь конца и запустите установку снова.';
end;

// Обновление не встало (файл занят, не дождались проводника), а островок уже закрылся: открываем прежний.
procedure DeinitializeSetup;
var Code: Integer;
begin
  if not IsUpdate or Placed then Exit;
  try
    if FileExists(ExpandConstant('{app}\ostrovok.exe')) then
      Exec(ExpandConstant('{app}\ostrovok.exe'), '', '', SW_SHOWNORMAL, ewNoWait, Code);
  except
  end;
end;

function InitializeUninstall: Boolean;
begin
  Result := IslandClosed and WindowClosed('OstrovokManager') and WindowClosed('OstrovokFiles');
  if not Result and not UninstallSilent then
    MsgBox('Островок, его проводник или диспетчер сейчас открыт. Закройте их и повторите удаление.', mbInformation, MB_OK);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var Exe: String;
begin
  if CurStep <> ssPostInstall then Exit;
  Placed := True;
  Exe := '"' + ExpandConstant('{app}\ostrovok.exe') + '"';
  if IsUpdate then
  begin
    // автозапуск мог быть выключен в самом островке: выбор сохраняем, поправляем только путь
    if RegValueExists(HKCU, RunKey, 'Ostrovok') then RegWriteStringValue(HKCU, RunKey, 'Ostrovok', Exe);
  end
  else if WizardIsTaskSelected('autostart') then
    RegWriteStringValue(HKCU, RunKey, 'Ostrovok', Exe)
  else
    RegDeleteValue(HKCU, RunKey, 'Ostrovok');
end;

// Если вместо диспетчера Windows открывался наш, возвращает прежний. Windows спросит разрешение.
procedure RestoreTaskManager;
var Value: String; Code: Integer;
begin
  if RegQueryStringValue(HKLM64, 'Software\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe', 'Debugger', Value) and (Pos('ostrovok-tm.exe', Lowercase(Value)) > 0) then
    ShellExec('runas', ExpandConstant('{app}\ostrovok.exe'), '--replace off', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var Value: String; Code: Integer;
begin
  if CurUninstallStep = usUninstall then begin
    RestoreTaskManager;
    // папки снова открывает Проводник Windows
    Exec(ExpandConstant('{app}\ostrovok.exe'), '--folders off', '', SW_HIDE, ewWaitUntilTerminated, Code);
  end;
  if CurUninstallStep <> usPostUninstall then Exit;
  if RegQueryStringValue(HKCU, RunKey, 'Ostrovok', Value) and (Pos(Lowercase(ExpandConstant('{app}\')), Lowercase(Value)) > 0) then
    RegDeleteValue(HKCU, RunKey, 'Ostrovok');
  if not UninstallSilent and DirExists(ExpandConstant('{localappdata}\Ostrovok')) then
    if MsgBox('Удалить и настройки островка (выбранные кружки, список полки)? Сами файлы с полки останутся на месте.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      DelTree(ExpandConstant('{localappdata}\Ostrovok'), True, True, True);
end;
