; The Windows setup, built by tools/package/build.py with Inno Setup 6.
; It installs for the current user (no administrator needed) into
; %LOCALAPPDATA%\Programs\GTOpen. What the user makes with GTOpen is in
; %LOCALAPPDATA%\GTOpen: neither this setup nor the uninstaller touches it.

[Setup]
; Never change AppId: it is how a newer setup finds the installed one.
AppId={{5B0C1C0E-7A6C-4F0B-9B3B-6E0F2D7C91A4}
AppName=GTOpen
AppVersion={#Version}
AppVerName=GTOpen {#Version}
AppPublisher=GTOpen contributors
AppPublisherURL=https://github.com/MatthewPDingle/GTOpen
AppUpdatesURL=https://github.com/MatthewPDingle/GTOpen/releases
VersionInfoVersion={#Version}
DefaultDirName={autopf}\GTOpen
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; The running server holds this mark (crates/server/src/quit.rs). Setup and
; uninstaller then ask the user to quit GTOpen; they never end it themselves,
; since it may be solving.
AppMutex=GTOpenServerRunning
CloseApplications=no
SetupIconFile={#Stage}\gtopen.ico
UninstallDisplayIcon={app}\gtopen.ico
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
OutputDir={#Out}
OutputBaseFilename={#Name}

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[InstallDelete]
; Files of the version before that this one no longer has.
Type: filesandordirs; Name: "{app}\app"

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\GTOpen"; Filename: "{app}\GTOpen.exe"; IconFilename: "{app}\gtopen.ico"
Name: "{autodesktop}\GTOpen"; Filename: "{app}\GTOpen.exe"; IconFilename: "{app}\gtopen.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\GTOpen.exe"; Description: "{cm:LaunchProgram,GTOpen}"; Flags: nowait postinstall skipifsilent
