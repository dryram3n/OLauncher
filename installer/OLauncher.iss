#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

#ifndef SourceExe
  #define SourceExe "..\target\release\olauncher.exe"
#endif

[Setup]
AppId={{B6C2E0F7-4C1A-4E7A-9D5B-2F3A8D3C1E42}
AppName=OLauncher
AppVersion={#AppVersion}
AppVerName=OLauncher {#AppVersion}
AppPublisher=OLauncher
AppPublisherURL=https://github.com/dryram3n/OLauncher
AppSupportURL=https://github.com/dryram3n/OLauncher/issues
AppUpdatesURL=https://github.com/dryram3n/OLauncher/releases
DefaultDirName={localappdata}\Programs\OLauncher
DefaultGroupName=OLauncher
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=OLauncher-Setup-v{#AppVersion}
SetupIconFile=..\assets\olauncher.ico
UninstallDisplayIcon={app}\olauncher.exe
UninstallDisplayName=OLauncher
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no
UsePreviousAppDir=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\OLauncher"; Filename: "{app}\olauncher.exe"
Name: "{autodesktop}\OLauncher"; Filename: "{app}\olauncher.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\OLauncher"; ValueType: string; ValueName: "InstallPath"; ValueData: "{app}"; Flags: uninsdeletekey

[Run]
Filename: "{app}\olauncher.exe"; Description: "Launch OLauncher"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\olauncher.exe.bak"
Type: filesandordirs; Name: "{localappdata}\OLauncher\updates"
