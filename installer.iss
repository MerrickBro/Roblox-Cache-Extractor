#define Product "Merrick's RoExtract"
#define Program "Merrick's RoExtract.exe"
#ifndef Version
#define Version "1.0.11"
#endif

[Setup]
AppId=MerrickBro.RoExtract
AppName={#Product}
AppVersion={#Version}
AppVerName={#Product} {#Version}
AppPublisher=MerrickBro
AppCopyright=Based on RoExtract (c) 2024 AeEn123, MIT License
DefaultDirName={localappdata}\Programs\{#Product}
DefaultGroupName={#Product}
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
MinVersion=10.0.19041
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=release
OutputBaseFilename=Roblox-Cache-Extractor-Setup-x64
Compression=lzma2/fast
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\{#Program},0
UninstallDisplayName={#Product}
VersionInfoDescription={#Product} Setup
VersionInfoProductName={#Product}
VersionInfoProductVersion={#Version}.0
VersionInfoVersion={#Version}.0
VersionInfoCompany=MerrickBro
WizardStyle=modern dark polar
WizardImageFile=installer\mark-128.png
WizardImageStretch=no
WizardImageBackColor=$0D0803
WizardSmallImageFile=assets\glyph.png
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
SetupLogging=no
UsePreviousTasks=yes
Uninstallable=yes

[Tasks]
Name: "startmenu"; Description: "Add a Start menu shortcut"
Name: "desktop"; Description: "Add a desktop shortcut"

[Files]
Source: "target\release\RoExtract.exe"; DestName: "{#Program}"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestName: "RoExtract-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "assets\3270-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion

Source: "assets\texture2ddecoder-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#Product}"; Filename: "{app}\{#Program}"; WorkingDir: "{app}"; IconFilename: "{app}\{#Program}"; Tasks: startmenu
Name: "{userdesktop}\{#Product}"; Filename: "{app}\{#Program}"; WorkingDir: "{app}"; IconFilename: "{app}\{#Program}"; Tasks: desktop

[Run]
Filename: "{app}\{#Program}"; WorkingDir: "{app}"; Flags: nowait; Check: ReopenApp
Filename: "{app}\{#Program}"; Description: "Launch {#Product}"; WorkingDir: "{app}"; Flags: postinstall nowait skipifsilent

[Code]

function WaitForExit(Handle: THandle; Milliseconds: Cardinal): Cardinal;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function OpenParent(Access: Cardinal; Inherit: Integer; Pid: Cardinal): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function CloseParent(Handle: THandle): Integer;
  external 'CloseHandle@kernel32.dll stdcall';

function WaitForClient: Boolean;
var
  Pid: Integer;
  Parent: THandle;
begin
  Result := True;
  Pid := StrToIntDef(ExpandConstant('{param:UPDATEPID|0}'), 0);
  if Pid <= 0 then exit;
  Parent := OpenParent($00100000, 0, Pid);
  if Parent = 0 then exit;
  Result := WaitForExit(Parent, 30000) = 0;
  CloseParent(Parent);
end;

function ReopenApp: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:REOPEN|0}') = '1');
end;

function InitializeSetup(): Boolean;
begin
  Result := WaitForClient;
end;
