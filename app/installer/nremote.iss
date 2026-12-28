; Built by GitHub: ISCC /DVersion=x /DEngine=rustdesk-….exe nremote.iss
[Setup]
AppId={{8F0B6A53-6C0E-4C52-9B7E-7A1B0E2D51C4}
AppName=Nremote
AppVersion={#Version}
AppPublisher=norAz
DefaultDirName={autopf}\Nremote
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputBaseFilename=Nremote-setup
OutputDir=out
SetupIconFile=..\icon.ico
UninstallDisplayIcon={app}\Nremote.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
RestartApplications=no

[Files]
Source: "Nremote.exe"; DestDir: "{app}"; Flags: ignoreversion
; The window over the other desktop, in Nremote's look.
Source: "desktop\*"; DestDir: "{app}\desktop"; Flags: ignoreversion recursesubdirs
Source: "{#Engine}"; DestDir: "{tmp}"; DestName: "engine.exe"; Flags: deleteafterinstall

[Registry]
; At sign-in, only the icon near the clock.
Root: HKLM; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Nremote"; ValueData: """{app}\Nremote.exe"" tray"; Flags: uninsdeletevalue

[Icons]
Name: "{autoprograms}\Nremote"; Filename: "{app}\Nremote.exe"
Name: "{autodesktop}\Nremote"; Filename: "{app}\Nremote.exe"

[Run]
Filename: "{app}\Nremote.exe"; Description: "Nremote"; Flags: postinstall nowait skipifsilent runasoriginaluser

[UninstallRun]
Filename: "{app}\Nremote.exe"; Parameters: "uninstall"; RunOnceId: "service"; Flags: runhidden waituntilterminated
Filename: "{commonpf64}\RustDesk\rustdesk.exe"; Parameters: "--uninstall"; RunOnceId: "engine"; Flags: runhidden waituntilterminated skipifdoesntexist

[UninstallDelete]
Type: filesandordirs; Name: "{commonappdata}\Nremote"

[Code]
function EngineExe: String;
begin
  Result := ExpandConstant('{commonpf64}\RustDesk\rustdesk.exe');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  R: Integer;
begin
  if FileExists(ExpandConstant('{app}\Nremote.exe')) then begin
    Exec(ExpandConstant('{app}\Nremote.exe'), 'stop', '', SW_HIDE, ewWaitUntilTerminated, R);
    Exec('taskkill', '/F /IM Nremote.exe', '', SW_HIDE, ewWaitUntilTerminated, R);
  end;
  Result := '';
end;

procedure InstallEngine;
var
  V: String;
  I, R: Integer;
begin
  { The engine never talks to the network, not even to its makers: only to Nremote, on this PC. }
  Exec('netsh', 'advfirewall firewall delete rule name="Nremote engine"', '', SW_HIDE, ewWaitUntilTerminated, R);
  Exec('netsh', 'advfirewall firewall add rule name="Nremote engine" dir=out action=block program="' + EngineExe + '"', '', SW_HIDE, ewWaitUntilTerminated, R);
  Exec('netsh', 'advfirewall firewall add rule name="Nremote engine" dir=in action=block program="' + EngineExe + '"', '', SW_HIDE, ewWaitUntilTerminated, R);
  if GetVersionNumbersString(EngineExe, V) and (Pos('{#EngineVersion}', V) = 1) then
    Exit;
  WizardForm.StatusLabel.Caption := 'Se instalează motorul de desktop...';
  Exec(ExpandConstant('{tmp}\engine.exe'), '--silent-install printer=0', '', SW_HIDE, ewNoWait, R);
  { It unpacks itself and goes on in the background. }
  for I := 1 to 90 do begin
    if FileExists(EngineExe) and RegKeyExists(HKLM, 'SYSTEM\CurrentControlSet\Services\RustDesk') then
      Break;
    Sleep(1000);
  end;
  Sleep(3000);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  R: Integer;
  Who: String;
begin
  if CurStep <> ssPostInstall then
    Exit;
  InstallEngine;
  { Our bar and look over the engine's. Its windows hold the old files; what serves this PC runs on. }
  Exec('taskkill', '/F /IM rustdesk.exe /FI "SESSION ne 0"', '', SW_HIDE, ewWaitUntilTerminated, R);
  Exec('robocopy', '"' + ExpandConstant('{app}\desktop') + '" "' + ExpandConstant('{commonpf64}\RustDesk\data') + '" /E /R:15 /W:1', '', SW_HIDE, ewWaitUntilTerminated, R);
  Log('desktop look: ' + IntToStr(R));
  { Only Nremote shows up in Windows. }
  DeleteFile(ExpandConstant('{commondesktop}\RustDesk.lnk'));
  DeleteFile(ExpandConstant('{commonstartup}\RustDesk Tray.lnk'));
  DelTree(ExpandConstant('{commonprograms}\RustDesk'), True, True, True);
  RegWriteDWordValue(HKLM, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\RustDesk', 'SystemComponent', 1);
  WizardForm.StatusLabel.Caption := 'Se pornește Nremote...';
  { An update runs as the system: the user allowed before stays. }
  Who := ExpandConstant('{username}');
  if ExpandConstant('{param:UPDATE|0}') = '1' then
    Who := '-';
  if not Exec(ExpandConstant('{app}\Nremote.exe'), 'install "' + Who + '"', '', SW_HIDE, ewWaitUntilTerminated, R) or (R <> 0) then
    SuppressibleMsgBox('Serviciul Nremote nu a pornit. Repornește PC-ul și instalează din nou.', mbError, MB_OK, IDOK);
end;
