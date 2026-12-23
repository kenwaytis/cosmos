; Compile via package.ps1 after the x64 release build.
#define DesktopID "io.github.kenwaytis.Cosmos"
; A new cache key only when artwork changes. Keep earlier installed ICOs for
; existing pinned links; Setup tracks and removes these files on uninstall.
#define DesktopIcon "cosmos-" + GetSHA256OfFile(SourcePath + "..\assets\cosmos.ico") + ".ico"
[Setup]
AppId=kenwaytis.Cosmos
AppName=Cosmos
AppVersion={#Version}
VersionInfoVersion={#NumericVersion}
VersionInfoProductVersion={#NumericVersion}
VersionInfoTextVersion={#Version}
VersionInfoProductTextVersion={#Version}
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
Source: "..\assets\cosmos.ico"; DestDir: "{app}"; DestName: "{#DesktopIcon}"; Flags: ignoreversion
Source: "{#Bin}\cosmos.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bin}\cosmos-desktop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\LICENSE-LUCIDE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\LICENSE-BLOBATAR"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\config.example.toml"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Cosmos"; Filename: "{app}\cosmos-desktop.exe"; WorkingDir: "{%USERPROFILE}"; AppUserModelID: "{#DesktopID}"; IconFilename: "{app}\{#DesktopIcon}"
Name: "{userdesktop}\Cosmos"; Filename: "{app}\cosmos-desktop.exe"; WorkingDir: "{%USERPROFILE}"; AppUserModelID: "{#DesktopID}"; IconFilename: "{app}\{#DesktopIcon}"; Tasks: desktopicon

[Code]
const
  OwnerKey = 'Software\kenwaytis\CosmosSetup';
  DesktopOpen = 10;
  HostBusy = 11;
  HostUnresponsive = 12;

function TextForUI(English, Chinese: String): String;
begin
  if (GetUILanguage and $3FF) = 4 then Result := Chinese else Result := English;
end;

function ConfirmForce(ForceLabel: String): Boolean;
begin
  Result := TaskDialogMsgBox(TextForUI('Interrupt local tasks and close Cosmos?', '中断本地任务并关闭 Cosmos？'),
    TextForUI('Save any unsent text first. Desktop will close. Cosmos will try to stop local tasks, then forcibly end the Host if it does not exit within 10 seconds. File writes may be incomplete and child processes may keep running.',
      '请先保存未发送的内容。桌面应用将关闭。安装程序会尝试停止本地任务，若 Host 在 10 秒内未退出，将强制结束该进程。文件可能未写完，子进程也可能继续运行。'),
    mbConfirmation, MB_YESNO, [TextForUI('Go back', '返回'), ForceLabel], 0) = IDNO;
end;

// Run outside {app}: neither setup nor uninstall may lock the file it replaces.
function PrepareCosmos(Uninstalling, Silent: Boolean): Boolean;
var
  Helper, Action, ForceLabel, Heading, Dir: String;
  Code, Choice: Integer;
begin
  Result := False;
  Dir := ExpandConstant('{app}');
  if not FileExists(Dir + '\cosmos.exe') and not FileExists(Dir + '\cosmos-desktop.exe') then begin
    Result := True;
    exit;
  end;
  Helper := ExpandConstant('{tmp}\cosmos.exe');
  if Uninstalling then begin
    ForceLabel := TextForUI('Force uninstall', '强制卸载');
    if not CopyFile(Dir + '\cosmos.exe', Helper, False) or
       (CompareText(GetSHA256OfFile(Helper), '{#GetSHA256OfFile(Bin + "\cosmos.exe")}') <> 0) then begin
      Log('Cannot verify the installed Cosmos maintenance helper.');
      if not Silent then MsgBox(TextForUI('Reinstall Cosmos to repair the missing or changed CLI before uninstalling.',
        '请重新安装 Cosmos 以修复缺失或已更改的 CLI，然后再卸载。'), mbError, MB_OK);
      exit;
    end;
  end else begin
    ForceLabel := TextForUI('Force upgrade', '强制升级');
    ExtractTemporaryFile('cosmos.exe');
  end;
  Action := 'prepare';
  repeat
    if not Exec(Helper, '__maintenance ' + Action + ' "' + Dir + '"', ExpandConstant('{tmp}'),
                SW_HIDE, ewWaitUntilTerminated, Code) then Code := -1;
    Log(Format('Cosmos maintenance %s: %d', [Action, Code]));
    if Code = 0 then begin
      Result := True;
      exit;
    end;
    // Unattended runs must never consent to losing drafts or cancelling work.
    if Silent then exit;
    Action := 'prepare';
    case Code of
      DesktopOpen: begin
        if TaskDialogMsgBox(TextForUI('Cosmos Desktop is open', 'Cosmos 桌面应用正在运行'),
          TextForUI('Save any unsent text before continuing. Desktop and the idle local Host will close.',
            '请先保存未发送的内容。继续后将关闭桌面应用和空闲的本地 Host。'),
          mbConfirmation, MB_OKCANCEL, [TextForUI('Close and continue', '关闭并继续')], 0) <> IDOK then exit;
        Action := 'close';
      end;
      HostBusy, HostUnresponsive: begin
        if Code = HostBusy then Heading := TextForUI('Local tasks are still running', '本地任务仍在运行')
        else Heading := TextForUI('The local Host is not responding', '本地 Host 未响应');
        Choice := TaskDialogMsgBox(Heading,
          TextForUI('Wait for tasks to finish or answer pending questions, then retry. Forcing will interrupt local work.',
            '请等待任务结束或回答待处理的问题，然后重试。强制继续将中断本地任务。'),
          mbConfirmation, MB_YESNOCANCEL, [TextForUI('Retry', '重试'), ForceLabel], 0);
        if (Choice <> IDYES) and (Choice <> IDNO) then exit;
        if (Choice = IDNO) and ConfirmForce(ForceLabel) then Action := 'force';
      end;
    else
      if MsgBox(TextForUI('Cosmos files are still in use or their owner could not be verified. Close other CLI windows and Hosts using this folder (including other profiles), then retry.',
        'Cosmos 文件仍被占用，或无法确认占用进程的身份。请关闭使用此目录的其他 CLI 和 Host（包括其他配置目录下的实例），然后重试。'),
        mbError, MB_RETRYCANCEL) <> IDRETRY then exit;
    end;
  until False;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if not PrepareCosmos(False, WizardSilent) then
    Result := TextForUI('Cosmos is still in use. Retry when ready or cancel setup.',
      'Cosmos 仍在使用中。准备好后请重试或取消安装。');
end;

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

procedure SHChangeNotify(Event: Integer; Flags: Cardinal; Item: String; Unused: Integer);
  external 'SHChangeNotify@shell32.dll stdcall';

procedure RefreshIcon(Path: String);
begin
  if FileExists(Path) then
    // SHCNE_UPDATEITEM, SHCNF_PATHW | SHCNF_FLUSHNOWAIT. No global cache reset.
    SHChangeNotify($2000, $3005, Path, 0);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Dir, Value: String;
  First, Count: Integer;
begin
  if CurStep <> ssPostInstall then exit;
  RefreshIcon(ExpandConstant('{app}\cosmos-desktop.exe'));
  RefreshIcon(ExpandConstant('{userprograms}\Cosmos.lnk'));
  if WizardIsTaskSelected('desktopicon') then RefreshIcon(ExpandConstant('{userdesktop}\Cosmos.lnk'));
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
  if CurUninstallStep = usUninstall then begin
    if not PrepareCosmos(True, UninstallSilent) then Abort;
    RemoveOwnedPath;
  end;
end;
