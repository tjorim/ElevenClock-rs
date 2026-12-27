; Compile only through scripts/package-rust-release.ps1. This is a new identity;
; never reuse the legacy ElevenClock AppId or its uninstall/reset actions.
#ifndef PayloadDir
  #error PayloadDir is required
#endif
#ifndef PackageVersion
  #error PackageVersion is required
#endif
#ifndef ArtifactName
  #error ArtifactName is required
#endif
#ifndef ArtifactDir
  #error ArtifactDir is required
#endif

; Lets /REPLACEOTHER check that the installed app is still this one.
#define AppHash GetSHA256OfFile(PayloadDir + "\elevenclock-rs.exe")

[Setup]
AppId={{97911B67-52D7-4D9B-B833-29303BC540A7}
AppName=ElevenClock-rs
AppVersion={#PackageVersion}
AppPublisher=ElevenClock-rs contributors
AppSupportURL=https://github.com/tjorim/ElevenClock-rs/issues
DefaultDirName={localappdata}\Programs\ElevenClock-rs
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.22000
OutputDir={#ArtifactDir}
OutputBaseFilename={#ArtifactName}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\elevenclock-rs.exe
LicenseFile={#PayloadDir}\LICENSE.txt
InfoBeforeFile={#PayloadDir}\README.txt
CloseApplications=no
RestartApplications=no
SetupMutex=ElevenClock-rs.Setup
SignedUninstaller=no
ChangesAssociations=yes

[Files]
; An explicit allowlist: no probes, scripts, PDBs, Python or Qt.
Source: "{#PayloadDir}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\RUST-COPYRIGHT.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\README.txt"; DestDir: "{app}"; Flags: ignoreversion
; Last: Inno does not promise to restore a replaced file, so a failure on any other file
; must leave the old app in place.
Source: "{#PayloadDir}\elevenclock-rs.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\ElevenClock-rs"; Filename: "{app}\elevenclock-rs.exe"; WorkingDir: "{app}"; AppUserModelID: "tjorim.ElevenClockRs"

[Registry]
; Per-user template handler; preserve a handler owned by another copy/program.
; Removal below checks the exact command again rather than blindly deleting keys.
Root: HKCU; Subkey: "Software\Classes\elevenclock"; ValueType: string; ValueName: ""; ValueData: "URL:ElevenClock-rs template"; Check: CanRegisterTemplateLinks
Root: HKCU; Subkey: "Software\Classes\elevenclock"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Check: CanRegisterTemplateLinks
Root: HKCU; Subkey: "Software\Classes\elevenclock\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\elevenclock-rs.exe"" --template ""%1"""; Check: CanRegisterTemplateLinks

[Run]
Filename: "{app}\elevenclock-rs.exe"; Description: "Open ElevenClock-rs Settings"; Flags: nowait postinstall skipifsilent unchecked

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  ApprovedKey = 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run';
  StartupValue = 'ElevenClockRust';
  AppExe = 'elevenclock-rs.exe';
  // The managed launcher's files: crates/clock-launcher/src/source.rs and fsops.rs.
  ManagedLauncher = 'elevenclock-rs-launcher.exe';
  ManagedLauncherOld = 'elevenclock-rs-launcher.exe.old';
  ManagedState = 'source.txt';
  ManagedLinks = 'template-links.txt';
  StagedUpdatePrefix = 'elevenclock-rs.exe.staged-';
  TemporaryMark = '.tmp-';
  TemplateKey = 'Software\Classes\elevenclock';
  // HOST_CLASS and STARTUP_MARKER in crates/clock-windows/src/instance.rs.
  HostClass = 'ElevenClock-rs.Runtime.Host';
  StartupMarker = '--startup';
  // Lets a silent setup or uninstall close the running app.
  CloseFlag = '/CLOSEAPP';
  // Moves a managed or portable copy's place to the installed copy.
  ReplaceFlag = '/REPLACEOTHER';
  // Setup finished, but another copy was not fully replaced. Not an Inno code.
  ReplaceIncompleteCode = 20;
  // A launcher that is reading a slow share needs up to about 50 seconds.
  LauncherPolls = 600;
  CloseAttempts = 3;
  // A normal exit takes a few seconds at most, including the discovery helper.
  ExitPolls = 300;
  ExitPollMs = 100;
  LauncherStillRunning = 'The ElevenClock-rs launcher is still running. Wait a minute, then try again.';
  ReplaceIncomplete = 'ElevenClock-rs was installed, but the other copy could not be replaced completely. Run setup again.';
  StillRunning = 'ElevenClock-rs is still running. Exit it from Settings or the tray menu, then try again.';
  CloseMessage = $0010;          // WM_CLOSE
  ProcessAccess = $00101000;     // SYNCHRONIZE or PROCESS_QUERY_LIMITED_INFORMATION
  WriteAccess = $40000000;       // GENERIC_WRITE
  OpenExisting = 3;
  SharingViolation = 32;
  MaxPathChars = 32767;
  AlreadyExists = 183;           // ERROR_ALREADY_EXISTS
  TokenQuery = $0008;
  TokenUserClass = 1;
  SnapProcess = $00000002;       // TH32CS_SNAPPROCESS

type
  // TOKEN_USER of a 32-bit process, with room for the SID that Sid points to.
  TTokenUser = record
    Sid: LongInt;
    Attributes: DWORD;
    Data: array[0..19] of DWORD;
  end;
  // PROCESSENTRY32W of a 32-bit process.
  TProcessEntry = record
    Size, Usage, ProcessId: DWORD;
    HeapId: LongInt;
    ModuleId, Threads, ParentId: DWORD;
    Priority: LongInt;
    Flags: DWORD;
    ExeFile: array[0..259] of Char;
  end;

var
  // The copy that setup asked to exit and must start again; empty if none.
  ClosedExe: String;
  // Held during /REPLACEOTHER so neither the app nor a launcher's update can run.
  InstanceMutex: LongInt;
  ReplaceFailed: Boolean;

// Setup and Uninstall are 32-bit processes, so handles fit in a LongInt.
function GetWindowThreadProcessId(Wnd: HWND; var ProcessId: DWORD): DWORD;
  external 'GetWindowThreadProcessId@user32.dll stdcall';
function PostMessageW(Wnd: HWND; Msg: DWORD; WParam, LParam: LongInt): BOOL;
  external 'PostMessageW@user32.dll stdcall';
function OpenProcess(Access: DWORD; Inherit: BOOL; ProcessId: DWORD): LongInt;
  external 'OpenProcess@kernel32.dll stdcall';
function QueryFullProcessImageNameW(Process: LongInt; Flags: DWORD; Name: String; var Size: DWORD): BOOL;
  external 'QueryFullProcessImageNameW@kernel32.dll stdcall';
function WaitForSingleObject(Handle: LongInt; Milliseconds: DWORD): LongInt;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CreateFileW(Name: String; Access, Share, Security, Disposition, Flags: DWORD; Template: LongInt): LongInt;
  external 'CreateFileW@kernel32.dll stdcall';
function CloseHandle(Handle: LongInt): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';
function GetCurrentProcess(): LongInt;
  external 'GetCurrentProcess@kernel32.dll stdcall';
function GetCurrentProcessId(): DWORD;
  external 'GetCurrentProcessId@kernel32.dll stdcall';
function ProcessIdToSessionId(ProcessId: DWORD; var SessionId: DWORD): BOOL;
  external 'ProcessIdToSessionId@kernel32.dll stdcall';
function CreateToolhelp32Snapshot(Flags, ProcessId: DWORD): LongInt;
  external 'CreateToolhelp32Snapshot@kernel32.dll stdcall';
function Process32FirstW(Snapshot: LongInt; var Entry: TProcessEntry): BOOL;
  external 'Process32FirstW@kernel32.dll stdcall';
function Process32NextW(Snapshot: LongInt; var Entry: TProcessEntry): BOOL;
  external 'Process32NextW@kernel32.dll stdcall';
function CreateMutexW(Security: LongInt; InitialOwner: BOOL; Name: String): LongInt;
  external 'CreateMutexW@kernel32.dll stdcall';
function OpenProcessToken(Process: LongInt; Access: DWORD; var Token: LongInt): BOOL;
  external 'OpenProcessToken@advapi32.dll stdcall';
function GetTokenInformation(Token, InfoClass: LongInt; var Info: TTokenUser; Size: DWORD; var Needed: DWORD): BOOL;
  external 'GetTokenInformation@advapi32.dll stdcall';
function ConvertSidToStringSidW(Sid: LongInt; var Text: LongInt): BOOL;
  external 'ConvertSidToStringSidW@advapi32.dll stdcall';
function lstrcpynW(Target: String; Source, MaxChars: LongInt): LongInt;
  external 'lstrcpynW@kernel32.dll stdcall';
function lstrlenW(Text: LongInt): LongInt;
  external 'lstrlenW@kernel32.dll stdcall';
function LocalFree(Memory: LongInt): LongInt;
  external 'LocalFree@kernel32.dll stdcall';

function TemplateCommand(): String;
begin
  Result := '"' + ExpandConstant('{app}\elevenclock-rs.exe') + '" --template "%1"';
end;

function TemplateValueAvailable(Key, Name, Expected: String): Boolean;
var
  Value: String;
begin
  Result := not RegValueExists(HKCU, Key, Name);
  if not Result then
    if RegQueryStringValue(HKCU, Key, Name, Value) then
      Result := Value = Expected;
end;

function CanRegisterTemplateLinks(): Boolean;
begin
  Result := TemplateValueAvailable(TemplateKey, '', 'URL:ElevenClock-rs template') and
    TemplateValueAvailable(TemplateKey, 'URL Protocol', '') and
    TemplateValueAvailable(TemplateKey + '\shell\open\command', '', TemplateCommand());
end;

function ManagedCopyMessage(): String;
begin
  Result := 'A copy managed by your organization is installed for this account. ' +
    'Setup will not change it.';
end;

// The managed launcher (ADR 0004) deploys its copy into this same folder. A copy
// managed by the organization is never overwritten or uninstalled from here.
function ManagedCopyIn(Folder: String): Boolean;
begin
  Result := FileExists(AddBackslash(Folder) + ManagedLauncher);
end;

function AppIsRunning(): Boolean;
begin
  Result := FindWindowByClassName(HostClass) <> 0;
end;

function HasFlag(Flag: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), Flag) = 0 then
      Result := True;
end;

function MayCloseSilently(): Boolean;
begin
  Result := HasFlag(CloseFlag);
end;

function ReplacesOther(): Boolean;
begin
  Result := not IsUninstaller() and HasFlag(ReplaceFlag);
end;

// The only folder the managed launcher deploys to.
function ManagedFolder(): String;
begin
  Result := ExpandConstant('{localappdata}\Programs\ElevenClock-rs');
end;

function SameFolder(A, B: String): Boolean;
begin
  Result := CompareText(RemoveBackslash(A), RemoveBackslash(B)) = 0;
end;

// Whether /REPLACEOTHER turns a managed copy in Folder into the installed copy. A
// launcher anywhere else, such as the central one, is never touched.
function MayConvert(Folder: String): Boolean;
begin
  Result := ReplacesOther() and SameFolder(Folder, ManagedFolder()) and
    SameFolder(ExpandConstant('{app}'), ManagedFolder());
end;

// Windows refuses write access to the file of a running program. Opening it
// changes nothing. Any other error is left for the file copy to report.
function FileInUse(Path: String): Boolean;
var
  Handle: LongInt;
begin
  Handle := CreateFileW(Path, WriteAccess, 0, 0, OpenExisting, 0, 0);
  if Handle = -1 then
    Result := DLLGetLastError() = SharingViolation
  else begin
    CloseHandle(Handle);
    Result := False;
  end;
end;

// The discovery helper is a second process of the same executable, so a closed
// window and an ended app process do not prove yet that the file can be replaced.
function WaitForExit(Process: LongInt; RunningExe, InstalledExe: String): Boolean;
var
  Poll: Integer;
begin
  Result := False;
  for Poll := 1 to ExitPolls do begin
    if not AppIsRunning() then
      if (Process = 0) or (WaitForSingleObject(Process, 0) = 0) then
        if not FileInUse(RunningExe) and not FileInUse(InstalledExe) then begin
          Result := True;
          Exit;
        end;
    Sleep(ExitPollMs);
  end;
end;

function ProcessPath(Process: LongInt): String;
var
  Path: String;
  Size: DWORD;
begin
  Result := '';
  Size := MaxPathChars;
  SetLength(Path, Size);
  if QueryFullProcessImageNameW(Process, 0, Path, Size) then
    Result := Copy(Path, 1, Size);
end;

function ConfirmClose(RunningExe, InstalledExe: String): Boolean;
var
  Prompt: String;
begin
  Prompt := 'ElevenClock-rs is running. Close it now?' + #13#10#13#10 +
    'Changes in Settings that you have not applied will be lost.';
  if CompareText(RunningExe, InstalledExe) <> 0 then
    Prompt := Prompt + #13#10#13#10 + 'It is running from another folder:' + #13#10 + RunningExe;
  if ReplacesOther() then
    Prompt := Prompt + #13#10#13#10 + 'Setup starts the installed copy when it is done.'
  else if not IsUninstaller() then
    Prompt := Prompt + #13#10#13#10 + 'Setup starts the same copy again when it is done.';
  Result := SuppressibleMsgBox(Prompt, mbConfirmation, MB_YESNO, IDNO) = IDYES;
end;

// Asks a running app to exit and waits until it has, without ever terminating
// it. Returns an empty string if the files can be changed, else what to tell the
// user. The app may be another copy (portable), and that copy is what
// RestartClosedApp starts again.
function CloseRunningApp(InstalledExe: String; Silent: Boolean): String;
var
  Wnd: HWND;
  ProcessId: DWORD;
  Process: LongInt;
  RunningExe: String;
begin
  Result := StillRunning;
  Wnd := FindWindowByClassName(HostClass);
  if Wnd = 0 then begin
    // It may still be exiting, or run in another session of this user.
    if WaitForExit(0, InstalledExe, InstalledExe) then
      Result := ''
    else
      Log('timed out: ' + InstalledExe + ' is still in use');
    Exit;
  end;

  Process := 0;
  RunningExe := '';
  if GetWindowThreadProcessId(Wnd, ProcessId) <> 0 then
    Process := OpenProcess(ProcessAccess, False, ProcessId);
  if Process <> 0 then
    RunningExe := ProcessPath(Process);
  try
    if (RunningExe <> '') and ManagedCopyIn(ExtractFileDir(RunningExe)) and
       not MayConvert(ExtractFileDir(RunningExe)) then begin
      Log('refused: managed copy is running');
      Result := 'A copy managed by your organization is running. Exit it from Settings or the tray menu, then try again.';
      Exit;
    end;
    if Silent and not MayCloseSilently() then begin
      Log('refused: app still running; exit ElevenClock-rs first, or use ' + CloseFlag);
      Exit;
    end;
    if RunningExe = '' then begin
      Log('refused: app still running, and its process cannot be opened (it may be elevated)');
      Exit;
    end;
    if not Silent then
      if not ConfirmClose(RunningExe, InstalledExe) then begin
        Log('refused: app still running; the user chose not to close it');
        // Setup shows the result on its wizard page; Uninstall just stops.
        if IsUninstaller() then
          Abort;
        Exit;
      end;
    // Nothing to close, or to start again, if the user exited it meanwhile.
    if AppIsRunning() then begin
      if not PostMessageW(Wnd, CloseMessage, 0, 0) then begin
        Log('refused: app still running, and it cannot be asked to close (it may be elevated): ' +
          SysErrorMessage(DLLGetLastError()));
        Exit;
      end;
      Log('closing: ' + RunningExe);
      if not IsUninstaller() then
        ClosedExe := RunningExe;
    end;
    if WaitForExit(Process, RunningExe, InstalledExe) then begin
      Log('closed: ' + RunningExe);
      Result := '';
    end
    else
      Log('timed out: app or its discovery helper is still running; no files were changed');
  finally
    if Process <> 0 then
      CloseHandle(Process);
  end;
end;

// The mutex of InstanceNames::for_user in crates/clock-windows/src/instance.rs, or
// an empty string.
function InstanceMutexName(): String;
var
  Token, Text: LongInt;
  Info: TTokenUser;
  Needed: DWORD;
  Sid: String;
begin
  Result := '';
  if not OpenProcessToken(GetCurrentProcess(), TokenQuery, Token) then
    Exit;
  try
    if GetTokenInformation(Token, TokenUserClass, Info, SizeOf(Info), Needed) then
      if ConvertSidToStringSidW(Info.Sid, Text) then begin
        SetLength(Sid, lstrlenW(Text) + 1);
        lstrcpynW(Sid, Text, Length(Sid));
        Result := 'Local\ElevenClock-rs.Instance.' + Copy(Sid, 1, Length(Sid) - 1);
        LocalFree(Text);
      end;
  finally
    CloseHandle(Token);
  end;
end;

procedure ReleaseInstance();
begin
  if InstanceMutex <> 0 then
    CloseHandle(InstanceMutex);
  InstanceMutex := 0;
end;

// Takes the app's single-instance mutex. A launcher holds it while it replaces
// files, and one that finds it taken leaves the app's file alone; that is true of
// the released launchers too. Gives up early when an app starts instead.
function ClaimInstance(): Boolean;
var
  Name: String;
  Poll: Integer;
begin
  Result := False;
  Name := InstanceMutexName();
  if Name = '' then begin
    Log('claim failed: no user SID');
    Exit;
  end;
  for Poll := 1 to LauncherPolls do begin
    InstanceMutex := CreateMutexW(0, False, Name);
    if (InstanceMutex <> 0) and (DLLGetLastError() <> AlreadyExists) then begin
      Result := True;
      Exit;
    end;
    ReleaseInstance();
    if AppIsRunning() then
      Exit;
    Sleep(ExitPollMs);
  end;
end;

// Any launcher in this session, also one started from the central share.
function LauncherIsRunning(): Boolean;
var
  Snapshot: LongInt;
  Entry: TProcessEntry;
  Own, Session: DWORD;
  Name: String;
  I: Integer;
  More: Boolean;
begin
  Result := False;
  if not ProcessIdToSessionId(GetCurrentProcessId(), Own) then
    Exit;
  Snapshot := CreateToolhelp32Snapshot(SnapProcess, 0);
  if Snapshot = -1 then
    Exit;
  try
    Entry.Size := SizeOf(Entry);
    More := Process32FirstW(Snapshot, Entry);
    while More and not Result do begin
      Name := '';
      I := 0;
      while (I < 260) and (Length(Name) = I) do begin
        if Entry.ExeFile[I] <> #0 then
          Name := Name + Entry.ExeFile[I];
        I := I + 1;
      end;
      if CompareText(Name, ManagedLauncher) = 0 then
        if ProcessIdToSessionId(Entry.ProcessId, Session) then
          Result := Session = Own;
      More := Process32NextW(Snapshot, Entry);
    end;
  finally
    CloseHandle(Snapshot);
  end;
end;

// /REPLACEOTHER: closes the app like any setup, then keeps apps and launchers from
// changing the folder. Returns an empty string if the files can be changed.
function CloseAndClaim(InstalledExe: String): String;
var
  Attempt, Poll: Integer;
  Launcher: String;
begin
  Launcher := AddBackslash(ExtractFileDir(InstalledExe)) + ManagedLauncher;
  // A launcher that was already updating the app starts it afterwards.
  for Attempt := 1 to CloseAttempts do begin
    Result := CloseRunningApp(InstalledExe, WizardSilent());
    if Result <> '' then
      Exit;
    if ClaimInstance() then
      Break;
  end;
  if InstanceMutex = 0 then begin
    Log('timed out: another copy or a launcher keeps the app claimed; no files were changed');
    Result := StillRunning;
    Exit;
  end;
  for Poll := 1 to LauncherPolls do begin
    if not LauncherIsRunning() and not FileInUse(Launcher) and not FileInUse(InstalledExe) then
      Exit;
    Sleep(ExitPollMs);
  end;
  // One that runs from the share can no longer harm: it finds the app claimed.
  if FileInUse(Launcher) or FileInUse(InstalledExe) then begin
    Log('timed out: the local launcher or app is still in use; no files were changed');
    Result := LauncherStillRunning;
    ReleaseInstance();
  end;
end;

// Text is one or more of the characters in Allowed.
function ConsistsOf(Text, Allowed: String): Boolean;
var
  I: Integer;
begin
  Result := Text <> '';
  for I := 1 to Length(Text) do
    if Pos(Text[I], Allowed) = 0 then
      Result := False;
end;

// elevenclock-rs.exe.staged-<sha-256>, as staged_update_digest in fsops.rs.
function IsStagedUpdate(Name: String): Boolean;
var
  Digest: String;
begin
  Digest := Copy(Name, Length(StagedUpdatePrefix) + 1, Length(Name));
  Result := (Copy(Name, 1, Length(StagedUpdatePrefix)) = StagedUpdatePrefix) and
    (Length(Digest) = 64) and ConsistsOf(Digest, '0123456789abcdef');
end;

// <target>.tmp-<pid>-<hex>-<n>, as create_temporary in fsops.rs.
function IsLauncherTemporary(Name: String): Boolean;
var
  Mark, Dash: Integer;
  Target, Rest, Pid, Nanos: String;
begin
  Result := False;
  Mark := Pos(TemporaryMark, Name);
  if Mark = 0 then
    Exit;
  Target := Copy(Name, 1, Mark - 1);
  Rest := Copy(Name, Mark + Length(TemporaryMark), Length(Name));
  Dash := Pos('-', Rest);
  Pid := Copy(Rest, 1, Dash - 1);
  Rest := Copy(Rest, Dash + 1, Length(Rest));
  Dash := Pos('-', Rest);
  Nanos := Copy(Rest, 1, Dash - 1);
  Rest := Copy(Rest, Dash + 1, Length(Rest));
  Result := ConsistsOf(Pid, '0123456789') and ConsistsOf(Nanos, '0123456789abcdef') and
    ConsistsOf(Rest, '0123456789') and
    ((Target = AppExe) or (Target = ManagedLauncher) or (Target = ManagedState) or IsStagedUpdate(Target));
end;

function RemoveLauncherFile(Path: String): Boolean;
begin
  Result := not FileExists(Path);
  if not Result then begin
    Result := DeleteFile(Path);
    if Result then
      Log('launcher file removed: ' + ExtractFileName(Path));
  end;
end;

// Only the launcher's known files, never a wildcard. True when none is left.
function RemoveLauncherFiles(Folder: String): Boolean;
var
  Found: TFindRec;
begin
  Folder := AddBackslash(Folder);
  Result := RemoveLauncherFile(Folder + ManagedLauncher);
  Result := RemoveLauncherFile(Folder + ManagedLauncherOld) and Result;
  Result := RemoveLauncherFile(Folder + ManagedState) and Result;
  Result := RemoveLauncherFile(Folder + ManagedLinks) and Result;
  if FindFirst(Folder + '*', Found) then
    try
      repeat
        // Regular files only; a link or folder with such a name is not the launcher's.
        if Found.Attributes and (FILE_ATTRIBUTE_DIRECTORY or FILE_ATTRIBUTE_REPARSE_POINT) = 0 then
          if IsStagedUpdate(Found.Name) or IsLauncherTemporary(Found.Name) then
            Result := RemoveLauncherFile(Folder + Found.Name) and Result;
      until not FindNext(Found);
    finally
      FindClose(Found);
    end;
end;

// A launcher that started before the uninstall entry existed may still save an
// update or run its inventory helper, so wait for it too. Later ones refuse.
function RemoveLauncher(Folder: String): Boolean;
var
  Poll: Integer;
begin
  for Poll := 1 to LauncherPolls do begin
    Result := RemoveLauncherFiles(Folder);
    if Result and not LauncherIsRunning() then
      Break;
    Sleep(ExitPollMs);
  end;
  Result := RemoveLauncherFiles(Folder);
end;

// The program of a command that is exactly '"<full path>" <Arguments>', else empty.
function CommandProgram(Command, Arguments: String): String;
var
  Tail: String;
begin
  Result := '';
  Command := Trim(Command);
  Tail := '" ' + Arguments;
  if (Copy(Command, 1, 1) <> '"') or (Length(Command) <= Length(Tail) + 1) then
    Exit;
  if Copy(Command, Length(Command) - Length(Tail) + 1, Length(Tail)) <> Tail then
    Exit;
  Command := Copy(Command, 2, Length(Command) - Length(Tail) - 1);
  if (Pos('"', Command) = 0) and ((Copy(Command, 2, 2) = ':\') or (Copy(Command, 1, 2) = '\\')) then
    Result := Command;
end;

// Changes an existing startup command of another copy to the installed app's. The
// StartupApproved flag stays, so an entry turned off in Windows stays off.
function MoveStartup(InstalledExe: String): Boolean;
var
  Command, Exe: String;
begin
  Result := True;
  if not RegQueryStringValue(HKCU, RunKey, StartupValue, Command) then begin
    Log('startup: no entry to move');
    Exit;
  end;
  Exe := CommandProgram(Command, StartupMarker);
  if CompareText(Exe, InstalledExe) = 0 then
    Log('startup: already the installed copy')
  else if (CompareText(ExtractFileName(Exe), AppExe) = 0) or
     (CompareText(Exe, AddBackslash(ManagedFolder()) + ManagedLauncher) = 0) then begin
    Result := RegWriteStringValue(HKCU, RunKey, StartupValue, '"' + InstalledExe + '" ' + StartupMarker);
    if Result then
      Log('startup: moved to the installed copy')
    else
      Log('startup: could not be moved');
  end
  else
    Log('startup: entry not recognised, left alone');
end;

// The same for template links. Without another copy's command there is nothing to
// do: the [Registry] entries have handled that.
function MoveTemplateLinks(): Boolean;
var
  Command, Exe: String;
begin
  Result := True;
  if not RegQueryStringValue(HKCU, TemplateKey + '\shell\open\command', '', Command) then
    Exit;
  if Command = TemplateCommand() then
    Exit;
  Exe := CommandProgram(Command, '--template "%1"');
  if (CompareText(ExtractFileName(Exe), AppExe) = 0) and
     TemplateValueAvailable(TemplateKey, '', 'URL:ElevenClock-rs template') and
     TemplateValueAvailable(TemplateKey, 'URL Protocol', '') then begin
    Result := RegWriteStringValue(HKCU, TemplateKey, '', 'URL:ElevenClock-rs template') and
      RegWriteStringValue(HKCU, TemplateKey, 'URL Protocol', '') and
      RegWriteStringValue(HKCU, TemplateKey + '\shell\open\command', '', TemplateCommand());
    if Result then
      Log('template links: moved to the installed copy')
    else
      Log('template links: could not be moved');
  end
  else
    Log('template links: handler not recognised, left alone');
end;

function InstalledAppIsOurs(InstalledExe: String): Boolean;
begin
  try
    Result := CompareText(GetSHA256OfFile(InstalledExe), '{#AppHash}') = 0;
  except
    Result := False;
  end;
end;

// The app files and the uninstall entry are in place, so every launcher that starts
// from now on refuses. Startup moves first: should setup be interrupted after it,
// the next sign-in starts the app instead of a launcher that refuses.
// The launcher goes last, and only if the rest was moved: while it is there, deployment
// tools can see that the switch is not complete.
procedure ReplaceOther();
var
  Exe, Folder: String;
begin
  Folder := ExpandConstant('{app}');
  Exe := AddBackslash(Folder) + AppExe;
  if not MoveStartup(Exe) then
    ReplaceFailed := True;
  if not MoveTemplateLinks() then
    ReplaceFailed := True;
  if ReplaceFailed then
    Log('incomplete: startup or template links could not be moved; run setup again')
  else if SameFolder(Folder, ManagedFolder()) then begin
    if not RemoveLauncher(Folder) then begin
      Log('incomplete: a launcher file could not be removed; run setup again');
      ReplaceFailed := True;
    end;
    if not InstalledAppIsOurs(Exe) then begin
      Log('incomplete: the installed app was changed during setup; run setup again');
      ReplaceFailed := True;
      if ClosedExe <> '' then
        Log('restart withheld: the installed app is not the one from this setup');
      ClosedExe := '';
    end;
  end;
  if ClosedExe <> '' then
    if ManagedCopyIn(Folder) then begin
      // It would run as a managed copy.
      Log('restart withheld: the launcher is still there');
      ClosedExe := '';
    end
    else
      ClosedExe := Exe;
  if ReplaceFailed then
    SuppressibleMsgBox(ReplaceIncomplete, mbError, MB_OK, IDOK)
  else
    Log('other copy replaced');
end;

// Only called when setup otherwise succeeded.
function GetCustomSetupExitCode(): Integer;
begin
  Result := 0;
  if ReplaceFailed then
    Result := ReplaceIncompleteCode;
end;

procedure RestartClosedApp();
var
  Exe: String;
  ErrorCode: Integer;
begin
  ReleaseInstance();
  Exe := ClosedExe;
  ClosedExe := '';
  if Exe = '' then
    Exit;
  if AppIsRunning() then
    Log('restart skipped: app is still or already running')
  else if Exec(Exe, StartupMarker, '', SW_SHOWNORMAL, ewNoWait, ErrorCode) then
    Log('restarted: ' + Exe)
  else
    Log('restart failed: ' + Exe + ': ' + SysErrorMessage(ErrorCode));
end;

function InitializeSetup(): Boolean;
begin
  Result := ReplacesOther() or not ManagedCopyIn(ManagedFolder());
  if not Result then begin
    Log('refused: managed copy present');
    SuppressibleMsgBox(ManagedCopyMessage(), mbError, MB_OK, IDOK);
  end
  else if WizardSilent() and AppIsRunning() and not MayCloseSilently() then begin
    Log('refused: app still running; exit ElevenClock-rs first, or use ' + CloseFlag);
    SuppressibleMsgBox(StillRunning, mbInformation, MB_OK, IDOK);
    Result := False;
  end;
end;

// The last step before files change, so cancelling the wizard earlier leaves the
// clock running.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Managed: Boolean;
begin
  // Also covers an installation folder chosen with /DIR.
  Managed := ManagedCopyIn(ExpandConstant('{app}'));
  if ReplacesOther() then
    Managed := (Managed or ManagedCopyIn(ManagedFolder())) and not MayConvert(ManagedFolder());
  if Managed then begin
    Log('refused: managed copy present');
    Result := ManagedCopyMessage();
  end
  else if ReplacesOther() then
    Result := CloseAndClaim(ExpandConstant('{app}\elevenclock-rs.exe'))
  else
    Result := CloseRunningApp(ExpandConstant('{app}\elevenclock-rs.exe'), WizardSilent());
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then begin
    if ReplacesOther() then
      ReplaceOther();
    RestartClosedApp();
  end;
end;

// Also runs when setup refused, failed or was cancelled after closing the app.
procedure DeinitializeSetup();
begin
  RestartClosedApp();
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Command, OwnedCommand, Refusal: String;
begin
  // After the user confirmed the uninstall and before anything is removed.
  if CurUninstallStep = usAppMutexCheck then begin
    Refusal := CloseRunningApp(ExpandConstant('{app}\elevenclock-rs.exe'), UninstallSilent());
    if Refusal <> '' then begin
      SuppressibleMsgBox(Refusal, mbInformation, MB_OK, IDOK);
      Abort;
    end;
  end;
  if CurUninstallStep = usUninstall then begin
    if RegQueryStringValue(HKCU, TemplateKey + '\shell\open\command', '', Command) then
      if (Command = TemplateCommand()) and CanRegisterTemplateLinks() then begin
        RegDeleteValue(HKCU, TemplateKey + '\shell\open\command', '');
        RegDeleteValue(HKCU, TemplateKey, 'URL Protocol');
        RegDeleteValue(HKCU, TemplateKey, '');
        RegDeleteKeyIfEmpty(HKCU, TemplateKey + '\shell\open\command');
        RegDeleteKeyIfEmpty(HKCU, TemplateKey + '\shell\open');
        RegDeleteKeyIfEmpty(HKCU, TemplateKey + '\shell');
        RegDeleteKeyIfEmpty(HKCU, TemplateKey);
      end;
    OwnedCommand := '"' + ExpandConstant('{app}\elevenclock-rs.exe') + '" --startup';
    if RegQueryStringValue(HKCU, RunKey, StartupValue, Command) then
      if CompareText(Trim(Command), OwnedCommand) = 0 then begin
        RegDeleteValue(HKCU, RunKey, StartupValue);
        RegDeleteValue(HKCU, ApprovedKey, StartupValue);
      end;
  end;
  // No wildcard deletion, no preferences/log removal, no legacy actions.
end;
