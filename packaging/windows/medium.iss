; Copyright © 2026 StackBase Inc. All rights reserved.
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
DefaultDirName={autopf}\Medium
DisableProgramGroupPage=yes
; For the current user, without administrator rights.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19045
; Tells Explorer to read the file types again.
ChangesAssociations=yes
SetupIconFile=..\..\assets\medium.ico
UninstallDisplayIcon={app}\medium.exe
OutputDir=..\..\target\package
OutputBaseFilename=Medium-{#Version}-setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "{#Folder}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Medium"; Filename: "{app}\medium.exe"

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
; Only the user can choose a default app, so this opens the page of Windows for it.
Filename: "ms-settings:defaultapps?registeredAppUser=Medium"; Description: "Choose the files that Medium opens"; Flags: shellexec postinstall skipifsilent unchecked

#include Types
