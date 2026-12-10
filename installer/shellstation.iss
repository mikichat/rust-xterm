; Inno Setup 6 script for the Windows installer (published as SimpleXterm).
; Build with build-installer.bat (it runs cargo build --release first and passes
; the version as /DAppVersion=...: the latest GitHub release, or the version given
; on its command line, or Cargo.toml when neither is available).

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

#define AppName "SimpleXterm"
; The installed program file; cargo builds it as shellstation.exe.
#define AppExe "SimpleXterm.exe"
#define SourceExe "shellstation.exe"

[Setup]
; Keep this AppId fixed: upgrades and uninstall find the installed copy by it.
AppId={{FBA4C55B-281A-408C-B5A5-15F9F68C0CF3}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=mikichat
AppPublisherURL=https://github.com/mikichat/rust-xterm
AppSupportURL=https://github.com/mikichat/rust-xterm/issues
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
; Lets the user pick "install for me only" (no admin) or "for all users".
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=SimpleXterm-{#AppVersion}-setup-x64
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
CloseApplications=yes

[Languages]
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[InstallDelete]
; An upgrade from a ShellStation install (same AppId, so the same folder):
; remove the old program file and shortcuts, which now have the new name.
Type: files; Name: "{app}\shellstation.exe"
Type: files; Name: "{autoprograms}\ShellStation.lnk"
Type: files; Name: "{autodesktop}\ShellStation.lnk"

[Files]
Source: "..\target\release\{#SourceExe}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\fonts\README.md"; DestDir: "{app}\licenses"; DestName: "D2Coding-README.md"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; The in-app update runs this installer with /SILENT: start the program again afterwards.
Filename: "{app}\{#AppExe}"; Flags: nowait; Check: WizardSilent

; User data in %APPDATA%\ShellStation (sessions.ini, settings.json,
; known_hosts.json) is left in place on uninstall on purpose.
