; Packs target\release\quayra.exe and the wallpapers into dist\Quayra-Setup-<version>.exe:
;   cargo build --release
;   & "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" scripts\installer.iss
; Installs for the current user, in the same place as install.ps1. No administrator rights needed.

#define Exe "..\target\release\quayra.exe"
#define Version GetStringFileInfo(Exe, "ProductVersion")

[Setup]
AppId=Quayra
AppName=Quayra
AppVersion={#Version}
DefaultDirName={localappdata}\Programs\Quayra
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
; Stopping Quayra needs more care, see StopQuayra.
CloseApplications=no
OutputDir=..\dist
OutputBaseFilename=Quayra-Setup-{#Version}
SetupIconFile=..\assets\ico\icon.ico
UninstallDisplayIcon={app}\quayra.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\wallpapers\*"; DestDir: "{app}\wallpapers"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Quayra"; Filename: "{app}\quayra.exe"; WorkingDir: "{app}"

[Registry]
; Quayra writes this itself when the user turns on "Start with Windows".
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Quayra"; Flags: dontcreatekey uninsdeletevalue
; The name and icon of its notifications.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Quayra"; ValueType: none; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\quayra.exe"; Description: "Start Quayra"; Flags: nowait postinstall

[Code]
{ The watchdog ends by itself after bringing the Windows taskbar back; stopping it would prevent that. }
procedure StopQuayra;
var
  Code: Integer;
begin
  Exec('powershell.exe', '-NoProfile -NonInteractive -Command "' +
    'Get-CimInstance Win32_Process | Where-Object { $_.Name -eq ''quayra.exe'' -and $_.CommandLine -notmatch ''--watch'' } | ' +
    'ForEach-Object { Stop-Process -Id $_.ProcessId }; ' +
    '$end = (Get-Date).AddSeconds(5); ' +
    'while ((Get-Process quayra -ErrorAction SilentlyContinue) -and (Get-Date) -lt $end) { Start-Sleep -Milliseconds 100 }"',
    '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

{ Pictures of an older version. Only the ones it lists as its own; the folder may hold others. }
procedure RemoveOldWallpapers;
var
  Folder, Line: String;
  Lines: TArrayOfString;
  I: Integer;
begin
  Folder := ExpandConstant('{app}\wallpapers\');
  if not LoadStringsFromFile(Folder + 'CREDITS.md', Lines) then
    Exit;
  for I := 0 to GetArrayLength(Lines) - 1 do begin
    Line := Lines[I];
    if Pos('| `', Line) = 1 then begin
      Delete(Line, 1, 3);
      Line := Copy(Line, 1, Pos('`', Line) - 1);
      if (Pos('\', Line) = 0) and (Pos('/', Line) = 0) and (ExtractFileExt(Line) = '.jpg') then
        DeleteFile(Folder + Line);
    end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopQuayra;
  RemoveOldWallpapers;
  Result := '';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then
    StopQuayra;
end;
