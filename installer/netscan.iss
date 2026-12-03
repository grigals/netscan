; Build: iscc /DAppVersion=0.1.0 installer\netscan.iss   (after cargo build --release)
#ifndef AppVersion
  #error Pass the version: /DAppVersion=x.y.z
#endif

[Setup]
; Never change AppId: it is how an update finds the installed copy.
AppId={{6F1B7A52-3C0E-4E0B-9D55-7A2C41E8B390}
AppName=NetScan
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersion}
; Per user, so updates need no administrator prompt.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\NetScan
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=NetScan-Setup-{#AppVersion}
UninstallDisplayName=NetScan
UninstallDisplayIcon={app}\NetScan.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\app\assets\netscan.ico
CloseApplications=force
RestartApplications=no

[Tasks]
Name: desktopicon; Description: "Create a &desktop shortcut"; Flags: unchecked

[Files]
Source: "..\app\target\release\netscan.exe"; DestDir: "{app}"; DestName: "NetScan.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\NetScan"; Filename: "{app}\NetScan.exe"
Name: "{autodesktop}\NetScan"; Filename: "{app}\NetScan.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\NetScan.exe"; Description: "Start NetScan"; Flags: nowait postinstall skipifsilent
; "Restart to update" in the program passes /relaunch=1.
Filename: "{app}\NetScan.exe"; Flags: nowait; Check: Relaunch

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\NetScan\updates"

[Code]
function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;
