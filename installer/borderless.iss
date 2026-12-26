; Per-user installer (no administrator prompt). Built by the release workflow:
;   ISCC /DAppVersion=0.2.0 installer\borderless.iss
#ifndef AppVersion
  #error Pass /DAppVersion=x.y.z
#endif

[Setup]
AppId={{5B0B1E55-3C1D-4B0E-9C57-7D6E3A2F9B10}
AppName=Borderless
AppVersion={#AppVersion}
AppPublisher=Situation3412
AppPublisherURL=https://github.com/Situation3412/borderless-anything
AppSupportURL=https://github.com/Situation3412/borderless-anything/issues
AppCopyright=Copyright (c) 2026 Situation3412
VersionInfoVersion={#AppVersion}
VersionInfoDescription=Borderless setup
; Program Files when installing for all users, else the user's own Programs folder.
DefaultDirName={autopf}\Borderless
DisableProgramGroupPage=yes
DisableDirPage=yes
; Setup asks: just me (no administrator rights) or all users. Only the latter
; can start as administrator at sign-in, because other programs can't replace it.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
UsedUserAreasWarning=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SourceDir=..
OutputDir=dist
OutputBaseFilename=borderless-{#AppVersion}-setup
SetupIconFile=crates\app\res\borderless.ico
UninstallDisplayIcon={app}\borderless.exe
LicenseFile=LICENSE
WizardStyle=modern
Compression=lzma2
SolidCompression=yes

[Files]
Source: "package\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Borderless"; Filename: "{app}\borderless.exe"

[Run]
Filename: "{app}\borderless.exe"; Description: "Start Borderless"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\borderless.exe"; Parameters: "--quit"; RunOnceId: "Quit"; Flags: runhidden
; The administrator startup task, if there is one (asks for permission).
Filename: "{app}\borderless.exe"; Parameters: "--remove-task"; RunOnceId: "Task"; Flags: runhidden; Check: IsAdminInstallMode

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Borderless"; Flags: uninsdeletevalue

[Code]
{ A running copy would lock the exe: ask it to quit (it restores windows). }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\borderless.exe')) then
  begin
    Exec(ExpandConstant('{app}\borderless.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Sleep(1500);
  end;
  Result := '';
end;
