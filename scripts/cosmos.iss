; Compile via package.ps1 after the x64 release build.
[Setup]
AppId=kenwaytis.Cosmos
AppName=Cosmos
AppVersion={#Version}
VersionInfoVersion={#Version}.0
AppPublisher=Cosmos
AppPublisherURL=https://github.com/kenwaytis/cosmos
DefaultDirName={localappdata}\Programs\Cosmos
DisableDirPage=no
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
SetupIconFile=..\assets\cosmos.ico
UninstallDisplayIcon={app}\cosmos-desktop.exe
OutputBaseFilename=cosmos-windows-x64-setup
Compression=lzma2
SolidCompression=yes
ChangesEnvironment=yes
CloseApplications=no

[Tasks]
Name: desktopicon; Description: "Create a &desktop shortcut"; Flags: unchecked
Name: addpath; Description: "Add Cosmos CLI to my &PATH"; Flags: unchecked

[Files]
Source: "{#Bin}\cosmos.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bin}\cosmos-desktop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\LICENSE-LUCIDE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\config.example.toml"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Cosmos"; Filename: "{app}\cosmos-desktop.exe"; WorkingDir: "{%USERPROFILE}"
Name: "{userdesktop}\Cosmos"; Filename: "{app}\cosmos-desktop.exe"; WorkingDir: "{%USERPROFILE}"; Tasks: desktopicon

[Code]
const
  OwnerKey = 'Software\kenwaytis\CosmosSetup';

// Keep the unexpanded user PATH intact, including quoted and empty entries.
// Never take ownership of an existing user-provided path.
function FindEntry(Value, Dir: String; var First, Count: Integer): Boolean;
var
  Stop: Integer;
begin
  Result := False;
  First := 1;
  while First <= Length(Value) do begin
    Stop := First;
    while (Stop <= Length(Value)) and (Value[Stop] <> ';') do Stop := Stop + 1;
    Count := Stop - First;
    if CompareText(RemoveBackslashUnlessRoot(RemoveQuotes(Trim(Copy(Value, First, Count)))), Dir) = 0 then begin
      Result := True;
      exit;
    end;
    First := Stop + 1;
  end;
end;

procedure RemoveOwnedPath;
var
  Dir, Value: String;
  First, Count: Integer;
begin
  if not RegQueryStringValue(HKCU, OwnerKey, 'Path', Dir) then exit;
  if RegQueryStringValue(HKCU, 'Environment', 'Path', Value) and FindEntry(Value, Dir, First, Count) then begin
    if First > 1 then First := First - 1;
    Delete(Value, First, Count + 1);
    if not RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Value) then exit;
  end;
  RegDeleteValue(HKCU, OwnerKey, 'Path');
  RegDeleteKeyIfEmpty(HKCU, OwnerKey);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Dir, Value: String;
  First, Count: Integer;
begin
  if CurStep <> ssPostInstall then exit;
  RemoveOwnedPath;
  if not WizardIsTaskSelected('addpath') then exit;
  Dir := ExpandConstant('{app}');
  Value := '';
  RegQueryStringValue(HKCU, 'Environment', 'Path', Value);
  if FindEntry(Value, Dir, First, Count) then exit;
  if Value <> '' then Value := Value + ';';
  if RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Value + Dir) then
    RegWriteStringValue(HKCU, OwnerKey, 'Path', Dir);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then RemoveOwnedPath;
end;
