; agentZ's Windows setup (round topic 4 A in design/windows/), after Zed's
; crates/zed/resources/windows/zed.iss: a per-user install with no admin rights into
; %LOCALAPPDATA%\Programs\agentZ, a Start menu entry, an uninstaller in Settings > Apps and the
; option of a desktop icon. tooling/bundle-windows.ps1 builds it with Inno Setup 6, defining
; Version, Arch, SourceDir (agentz.exe and agentz-server.exe) and OutputDir.
;
; ConPTY (topic 11 B) is inside agentz-server.exe, which writes conpty.dll and OpenConsole.exe
; beside itself as it starts, so the setup carries no copies of its own that a running server
; would hold open.
;
; Run again over an installed app, as install.ps1 and the app's own update do with
; /VERYSILENT, it sets the running agentz.exe and agentz-server.exe aside rather than closing
; them: Windows lets a running .exe be renamed, not overwritten. Both go on from their copies
; aside, which the next app and server to start delete.

#define AppName "agentZ"
#define AppExeName "agentz.exe"
#define ServerExeName "agentz-server.exe"
#define AppUserModelId "dev.agentz.agentZ"

[Setup]
AppId={{AFC02152-2CE2-4AC4-802A-8A5E9C83D1E4}
AppName={#AppName}
AppVersion={#Version}
AppVerName={#AppName} {#Version}
AppPublisher=agentZ
AppPublisherURL=https://github.com/ahrorbeksoft/agentZ
AppSupportURL=https://github.com/ahrorbeksoft/agentZ/issues
AppUpdatesURL=https://github.com/ahrorbeksoft/agentZ/releases
VersionInfoVersion={#Version}
; With the lowest privileges, {autopf} is the user's %LOCALAPPDATA%\Programs.
DefaultDirName={autopf}\{#AppName}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableReadyPage=yes
DefaultGroupName={#AppName}
SourceDir={#SourceDir}
OutputDir={#OutputDir}
OutputBaseFilename=agentZ-windows-{#Arch}-setup
SetupIconFile=agentZ.ico
UninstallDisplayIcon={app}\agentZ.ico
UninstallDisplayName={#AppName}
; Quicker to make than lzma2/max, for a slightly larger setup.
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern
; Nothing is closed: the running app and server are set aside instead (PrepareToInstall).
CloseApplications=no
RestartApplications=no
; ConPTY needs Windows 10 1809.
MinVersion=10.0.17763
#if Arch == "aarch64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#ServerExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "agentZ.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\agentZ.ico"; AppUserModelID: "{#AppUserModelId}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\agentZ.ico"; AppUserModelID: "{#AppUserModelId}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; The server runs from {app}, so it's stopped for its files to go, and its Run entry (topic
; 7 B), which would start a binary no longer there, is removed. `service uninstall` does both
; only where the Run entry is installed and does nothing otherwise, so `stop` follows it for
; a server the app started: it waits for the server to exit. The data in ~\.agentz stays.
Filename: "{app}\{#ServerExeName}"; Parameters: "service uninstall"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveRunEntry"
Filename: "{app}\{#ServerExeName}"; Parameters: "stop"; Flags: runhidden waituntilterminated; RunOnceId: "StopServer"

[UninstallDelete]
; What the server writes beside itself, and what updates leave there.
Type: files; Name: "{app}\conpty.dll"
Type: files; Name: "{app}\OpenConsole.exe"
Type: files; Name: "{app}\Microsoft.Windows.Console.ConPTY-LICENSE.txt"
Type: files; Name: "{app}\agentz-server.sha256"
Type: files; Name: "{app}\.agentz.exe.previous"
Type: files; Name: "{app}\.agentz-server.exe.previous"
Type: files; Name: "{app}\.agentz-server.exe.failed"

[Code]
// Renames {app}\Name aside to {app}\.Name.previous, where agentZ deletes it from as it next
// starts. A copy aside from before that's still running stays, and the file is then left for
// the setup to replace as usual.
procedure SetAside(const Name: String);
var
  Path, Previous: String;
begin
  Path := ExpandConstant('{app}\' + Name);
  Previous := ExpandConstant('{app}\.' + Name + '.previous');
  if not FileExists(Path) then
    exit;
  if FileExists(Previous) then
    DeleteFile(Previous);
  if RenameFile(Path, Previous) then
    Log('Set ' + Path + ' aside to ' + Previous)
  else
    Log('Could not set ' + Path + ' aside');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  SetAside('{#AppExeName}');
  SetAside('{#ServerExeName}');
  Result := '';
end;
