; Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only
;
; The Windows installer. build.ps1 next to this file collects the program, writes the file types
; and compiles it. It passes Version, Folder (the collected program) and Types.

[Setup]
; Never change this: Windows knows an installed Medium by it.
AppId={{7B0E4C52-9D1A-4F6B-A3E8-2C5D91F04B17}
AppName=Medium
AppVersion={#Version}
; The list of installed apps shows the name alone; the version has its own column there.
AppVerName=Medium
UninstallDisplayName=Medium
AppPublisher=StackBase, Inc.
AppPublisherURL=https://joshiminh.github.io/Medium/
AppSupportURL=https://github.com/JoshiMinh/Medium/issues
AppUpdatesURL=https://github.com/JoshiMinh/Medium/releases/latest
AppCopyright=Copyright © 2026 StackBase Inc. GPL-3.0-only.
; What Windows shows in the properties of the setup file.
VersionInfoVersion={#Version}
VersionInfoCompany=StackBase, Inc.
VersionInfoDescription=Medium Setup
VersionInfoProductName=Medium
VersionInfoProductTextVersion={#Version}
DefaultDirName={autopf}\Medium
DisableProgramGroupPage=yes
; For the current user, without administrator rights.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19045
; Tells Explorer to read the file types again.
ChangesAssociations=yes
; Tells open programs that PATH changed.
ChangesEnvironment=yes
SetupIconFile=..\..\assets\medium.ico
UninstallDisplayIcon={app}\medium.exe
OutputDir=..\..\target\package
OutputBaseFilename=Medium-{#Version}-setup
Compression=lzma2/ultra64
SolidCompression=yes
; From Inno Setup 6.6 the setup is dark where Windows is.
#if Ver >= EncodeVer(6, 6, 0)
WizardStyle=modern dynamic
#else
WizardStyle=modern
#endif
; The first page says what will be installed. assets\build-icons.ps1 makes the images.
DisableWelcomePage=no
WizardImageFile=images\wizard-164.bmp,images\wizard-246.bmp,images\wizard-328.bmp
WizardSmallImageFile=images\wizard-small-55.bmp,images\wizard-small-82.bmp,images\wizard-small-110.bmp

[Tasks]
Name: "desktop"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
; medium.com is what a terminal runs and waits for. Without it, nothing changes in terminals.
Name: "cli"; Description: "Command-line tool: type ""medium"" in a terminal (adds Medium to PATH)"; Flags: unchecked

[InstallDelete]
; An update without the tool takes the one of before away.
Type: files; Name: "{app}\medium.com"

[Files]
Source: "{#Folder}\*"; DestDir: "{app}"; Excludes: "\medium.com"; Flags: ignoreversion recursesubdirs
Source: "{#Folder}\medium.com"; DestDir: "{app}"; Flags: ignoreversion; Tasks: cli

[Icons]
Name: "{autoprograms}\Medium"; Filename: "{app}\medium.exe"
Name: "{autodesktop}\Medium"; Filename: "{app}\medium.exe"; Tasks: desktop

[Registry]
; "Quick preview" in the menu of videos, music and pictures: a small window that Escape closes.
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\video\shell\Medium.Preview"; ValueType: string; ValueData: "Quick preview"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\video\shell\Medium.Preview"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\medium.exe"
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\video\shell\Medium.Preview\command"; ValueType: string; ValueData: """{app}\medium.exe"" --preview ""%1"""
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\audio\shell\Medium.Preview"; ValueType: string; ValueData: "Quick preview"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\audio\shell\Medium.Preview"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\medium.exe"
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\audio\shell\Medium.Preview\command"; ValueType: string; ValueData: """{app}\medium.exe"" --preview ""%1"""
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\image\shell\Medium.Preview"; ValueType: string; ValueData: "Quick preview"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\image\shell\Medium.Preview"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\medium.exe"
Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\image\shell\Medium.Preview\command"; ValueType: string; ValueData: """{app}\medium.exe"" --preview ""%1"""

[Run]
; An update that Medium runs by itself (crates\platform\src\windows\updates.rs) may ask to start
; it again.
Filename: "{app}\medium.exe"; Flags: nowait; Check: WantsRelaunch
Filename: "{app}\medium.exe"; Description: "Start Medium"; Flags: nowait postinstall skipifsilent
; Only the user can choose a default app, so this opens the page of Windows for it.
Filename: "ms-settings:defaultapps?registeredAppUser=Medium"; Description: "Choose the files that Medium opens"; Flags: shellexec postinstall skipifsilent unchecked

#include Types

[Code]
function WantsRelaunch: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;

// Puts the folder of Medium into the PATH of the user, or takes it out.
procedure ChangePath(Wanted: Boolean);
var
  Paths, Wrapped, Folder: String;
  Place: Integer;
begin
  Folder := ExpandConstant('{app}');
  Paths := '';
  // What can't be read must not be overwritten.
  if RegValueExists(HKEY_CURRENT_USER, 'Environment', 'Path') then
    if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Paths) then
      exit;
  // With a semicolon on both sides, only a whole entry matches.
  Wrapped := ';' + Paths + ';';
  Place := Pos(';' + Uppercase(Folder) + ';', Uppercase(Wrapped));
  if Wanted = (Place > 0) then
    exit;
  if not Wanted then
  begin
    Delete(Wrapped, Place, Length(Folder) + 1);
    Paths := Copy(Wrapped, 2, Length(Wrapped) - 2);
  end
  else if (Paths = '') or (Paths[Length(Paths)] = ';') then
    Paths := Paths + Folder
  else
    Paths := Paths + ';' + Folder;
  RegWriteExpandStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Paths);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    ChangePath(WizardIsTaskSelected('cli'));
end;

// What Medium remembers stays for a later install, unless the user says otherwise. A silent
// removal does not ask, so it keeps it.
procedure RemoveData;
var
  Settings, History: String;
begin
  if UninstallSilent then
    exit;
  // The two folders of crates\platform\src\windows.rs.
  Settings := ExpandConstant('{userappdata}\Medium');
  History := ExpandConstant('{localappdata}\Medium');
  if not DirExists(Settings) and not DirExists(History) then
    exit;
  if MsgBox('Delete your settings, history and bookmarks too?' + #13#10#13#10 +
    'Choose No to keep them for a later install.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
  begin
    DelTree(Settings, True, True, True);
    DelTree(History, True, True, True);
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    ChangePath(False);
    RemoveData;
  end;
end;
