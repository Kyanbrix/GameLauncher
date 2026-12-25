; Makes GameLauncherSetup.exe with Inno Setup (https://jrsoftware.org/isinfo.php).
; Run "cargo build --release" first.

#ifndef Program
  #define Program "target\release\GameLauncher.exe"
#endif

[Setup]
; Never change the AppId: it is how an update recognizes the installed launcher.
AppId={{F8DB7C74-0F4B-49CC-8A77-B614CFEB0120}
AppName=Game Launcher
; Comes from Cargo.toml, by way of the program.
AppVersion={#GetStringFileInfo(Program, PRODUCT_VERSION)}
AppPublisher=kyanbrix
DefaultDirName={autopf}\GameLauncher
DisableProgramGroupPage=yes
; Installs for the current user, so no administrator is needed.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\GameLauncher.exe
OutputDir=target\installer
OutputBaseFilename=GameLauncherSetup

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"

[Files]
Source: "{#Program}"; DestDir: "{app}"; DestName: "GameLauncher.exe"; Flags: ignoreversion
; The license of the fonts asks for a copy of it.
Source: "assets\fonts\OFL.txt"; DestDir: "{app}"; DestName: "Font license.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Game Launcher"; Filename: "{app}\GameLauncher.exe"
Name: "{autodesktop}\Game Launcher"; Filename: "{app}\GameLauncher.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\GameLauncher.exe"; Description: "Start Game Launcher"; Flags: postinstall nowait skipifsilent
