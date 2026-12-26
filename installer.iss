; Windows installer (Inno Setup 6). Run after "cargo build --release":
;   iscc /DAppVersion=1.2.3 installer.iss
[Setup]
; Never change this: it is how a new version finds the old one.
AppId={{C216FCB3-E38E-4D3E-BD72-06DE2C7436FA}
AppName=RSPaint
AppVersion={#AppVersion}
AppPublisher=RSPaint contributors
AppPublisherURL=https://github.com/JASDA0000/rspaint
DefaultDirName={autopf}\RSPaint
DisableProgramGroupPage=yes
; Installs for the current user, so it needs no administrator.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\icon.ico
OutputDir=.
OutputBaseFilename=RSPaint-windows-x64-setup

[Files]
Source: "target\release\rspaint.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "assets\icon.ico"; DestDir: "{app}"
Source: "LICENSE"; DestDir: "{app}"
Source: "THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Icons]
Name: "{autoprograms}\RSPaint"; Filename: "{app}\rspaint.exe"; IconFilename: "{app}\icon.ico"
Name: "{autodesktop}\RSPaint"; Filename: "{app}\rspaint.exe"; IconFilename: "{app}\icon.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\rspaint.exe"; Description: "{cm:LaunchProgram,RSPaint}"; Flags: nowait postinstall skipifsilent
; When the app updates itself and was asked to come back.
Filename: "{app}\rspaint.exe"; Flags: nowait; Check: Relaunch

[Code]
function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;
