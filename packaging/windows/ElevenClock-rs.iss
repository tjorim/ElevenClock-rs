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
Source: "{#PayloadDir}\elevenclock-rs.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\RUST-COPYRIGHT.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\README.txt"; DestDir: "{app}"; Flags: ignoreversion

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
  ManagedLauncher = 'elevenclock-rs-launcher.exe';
  TemplateKey = 'Software\Classes\elevenclock';
  // HOST_CLASS and STARTUP_MARKER in crates/clock-windows/src/instance.rs.
  HostClass = 'ElevenClock-rs.Runtime.Host';
  StartupMarker = '--startup';
  // Lets a silent setup or uninstall close the running app.
  CloseFlag = '/CLOSEAPP';
  // A normal exit takes a few seconds at most, including the discovery helper.
  ExitPolls = 300;
  ExitPollMs = 100;
  StillRunning = 'ElevenClock-rs is still running. Exit it from Settings or the tray menu, then try again.';
  CloseMessage = $0010;          // WM_CLOSE
  ProcessAccess = $00101000;     // SYNCHRONIZE or PROCESS_QUERY_LIMITED_INFORMATION
  WriteAccess = $40000000;       // GENERIC_WRITE
  OpenExisting = 3;
  SharingViolation = 32;
  MaxPathChars = 32767;

var
  // The copy that setup asked to exit and must start again; empty if none.
  ClosedExe: String;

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

function MayCloseSilently(): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), CloseFlag) = 0 then
      Result := True;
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
  if not IsUninstaller() then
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
    if (RunningExe <> '') and ManagedCopyIn(ExtractFileDir(RunningExe)) then begin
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

procedure RestartClosedApp();
var
  Exe: String;
  ErrorCode: Integer;
begin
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
  Result := not ManagedCopyIn(ExpandConstant('{localappdata}\Programs\ElevenClock-rs'));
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
begin
  // Also covers an installation folder chosen with /DIR.
  if ManagedCopyIn(ExpandConstant('{app}')) then begin
    Log('refused: managed copy present');
    Result := ManagedCopyMessage();
  end
  else
    Result := CloseRunningApp(ExpandConstant('{app}\elevenclock-rs.exe'), WizardSilent());
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    RestartClosedApp();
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
