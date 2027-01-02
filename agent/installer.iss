
[Setup]
AppName=Raven
AppVersion=2.0
AppPublisher=Raven
DefaultDirName={autopf}\Raven
DefaultGroupName=Raven
DisableProgramGroupPage=yes
OutputDir=.
OutputBaseFilename=RavenSetup
Compression=lzma
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
UninstallDisplayIcon={app}\raven.ico
SetupIconFile=raven.ico

[Tasks]
Name: "desktopicon"; Description: "Create a desktop icon"; GroupDescription: "Additional icons:"; Flags: checkedonce
Name: "startup"; Description: "Start Raven when Windows starts"; GroupDescription: "Startup:"; Flags: unchecked

[Files]
Source: "raven.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "raven.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Raven"; Filename: "{app}\raven.exe"; IconFilename: "{app}\raven.ico"
Name: "{autodesktop}\Raven"; Filename: "{app}\raven.exe"; IconFilename: "{app}\raven.ico"; Tasks: desktopicon
Name: "{userstartup}\Raven"; Filename: "{app}\raven.exe"; Tasks: startup

[Run]
Filename: "{app}\raven.exe"; Description: "Launch Raven now"; Flags: nowait postinstall skipifsilent
