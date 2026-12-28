#define Product "Merrick's RoExtract"
#define Program "Merrick's RoExtract.exe"
#define Version "1.0.7.1"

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
OutputBaseFilename={#Product} Setup {#Version} x64
Compression=lzma2/fast
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\{#Program},0
UninstallDisplayName={#Product}
VersionInfoDescription={#Product} Setup
VersionInfoProductName={#Product}
VersionInfoProductVersion={#Version}
VersionInfoVersion={#Version}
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

[Icons]
Name: "{userprograms}\{#Product}"; Filename: "{app}\{#Program}"; WorkingDir: "{app}"; IconFilename: "{app}\{#Program}"; Tasks: startmenu
Name: "{userdesktop}\{#Product}"; Filename: "{app}\{#Program}"; WorkingDir: "{app}"; IconFilename: "{app}\{#Program}"; Tasks: desktop

[Run]
Filename: "{app}\{#Program}"; Description: "Launch {#Product}"; WorkingDir: "{app}"; Flags: postinstall nowait skipifsilent
