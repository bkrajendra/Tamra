; SPDX-License-Identifier: GPL-3.0-or-later
; The installer for Windows, for one user and without administrator rights:
;   iscc /DVersion=0.1.0 /DSource=<folder with tamra.exe and the licences> /O<out> packaging\windows.iss

[Setup]
; crates/tamra/src/update.rs knows this id too.
AppId={{7E0B6D52-3C1B-4B0E-9C55-6B1F0E6C5A41}
AppName=Tamra
AppVersion={#Version}
AppVerName=Tamra {#Version}
AppPublisher=Tamra
AppPublisherURL=https://github.com/bkrajendra/Tamra
AppSupportURL=https://github.com/bkrajendra/Tamra/issues
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\Tamra
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile={#Source}\LICENSE
SetupIconFile=icon.ico
UninstallDisplayIcon={app}\tamra.exe
OutputBaseFilename=tamra-v{#Version}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesEnvironment=yes

[Tasks]
Name: desktop; Description: "Put an icon on the desktop"; Flags: unchecked
Name: path; Description: "Let terminals find the tamra command (PATH)"

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Tamra"; Filename: "{app}\tamra.exe"; Comment: "Viewer and AI editor for KiCad projects"
Name: "{userdesktop}\Tamra"; Filename: "{app}\tamra.exe"; Tasks: desktop

[Registry]
Root: HKCU; Subkey: Environment; ValueType: expandsz; ValueName: Path; ValueData: "{olddata};{app}"; Tasks: path; Check: NotInPath

[Run]
Filename: "{app}\tamra.exe"; Description: "Start Tamra"; Flags: nowait postinstall skipifsilent runminimized

[UninstallRun]
Filename: "{app}\tamra.exe"; Parameters: quit; Flags: runhidden; RunOnceId: Quit

[UninstallDelete]
Type: files; Name: "{app}\.tamra.exe.old"

[Code]
function UserPath: String;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Result) then
    Result := '';
end;

function NotInPath: Boolean;
begin
  Result := Pos(';' + Uppercase(ExpandConstant('{app}')) + ';', ';' + Uppercase(UserPath) + ';') = 0;
end;

{ A Tamra in the background would keep its file from being replaced. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\tamra.exe')) then
  begin
    Exec(ExpandConstant('{app}\tamra.exe'), 'quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    { Windows needs a moment to let go of the file. }
    Sleep(500);
  end;
  Result := '';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Path: String;
  At: Integer;
begin
  if Step <> usPostUninstall then
    exit;
  Path := ';' + UserPath + ';';
  At := Pos(';' + Uppercase(ExpandConstant('{app}')) + ';', Uppercase(Path));
  if At = 0 then
    exit;
  Delete(Path, At, Length(ExpandConstant('{app}')) + 1);
  RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Copy(Path, 2, Length(Path) - 2));
end;
